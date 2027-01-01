//! Talks to the background worker that holds the tools (`static/worker.js`).
use crate::runtime::{invoke_tauri_execute, is_tauri_desktop};
use ferriskit_core::{ToolInput, ToolOutput};
use js_sys::{Array, Function, Promise, Uint8Array};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{ErrorEvent, MessageEvent, Worker};

#[derive(Default)]
struct Engine {
    worker: Option<Worker>,
    last_id: u32,
    /// Jobs in progress, with how to finish each one.
    waiting: HashMap<u32, (Function, Function)>,
}

thread_local!(static ENGINE: RefCell<Engine> = RefCell::default());

/// What a job ends with when the tools could not be loaded at all.
const UNAVAILABLE: &str = "The tools could not be loaded. Check your connection and try again.";

/// Starts loading the tools, unless they are loaded already.
pub fn start() {
    ENGINE.with_borrow_mut(|e| {
        if e.worker.is_some() {
            return;
        }
        let Ok(worker) = Worker::new(concat!("./worker.js?v=", env!("FERRISKIT_BUILD"))) else { return };
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(|ev: MessageEvent| received(&ev.data().unchecked_into()));
        worker.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        on_message.forget();
        let on_error = Closure::<dyn FnMut(ErrorEvent)>::new(|_| stop(UNAVAILABLE));
        worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();
        e.worker = Some(worker);
    });
}

/// Drops the worker and ends its jobs. The next job starts a new one.
fn stop(reason: &str) {
    let jobs = ENGINE.with_borrow_mut(|e| {
        if let Some(worker) = e.worker.take() {
            worker.terminate();
        }
        std::mem::take(&mut e.waiting)
    });
    for (_, reject) in jobs.into_values() {
        let _ = reject.call1(&JsValue::NULL, &reason.into());
    }
}

fn received(message: &Array) {
    let text = |i| message.get(i).as_string().unwrap_or_default();
    match text(0).as_str() {
        "broken" => stop(UNAVAILABLE),
        "crashed" => stop("This tool crashed on that input. Try a smaller or different one."),
        kind @ ("done" | "failed") => {
            let id = message.get(1).as_f64().unwrap_or_default() as u32;
            let Some((resolve, reject)) = ENGINE.with_borrow_mut(|e| e.waiting.remove(&id)) else { return };
            let _ = if kind == "done" { resolve.call1(&JsValue::NULL, message) } else { reject.call1(&JsValue::NULL, &message.get(2)) };
        }
        _ => {}
    }
}

pub async fn run(tool_id: &str, mut input: ToolInput) -> Result<ToolOutput, String> {
    start();
    // File contents are sent next to the JSON, which would make them several times larger.
    let contents: Array = input.files.iter_mut().map(|f| Uint8Array::from(std::mem::take(&mut f.bytes).as_slice())).collect();
    let json = serde_json::to_string(&input).map_err(|e| e.to_string())?;
    let done = Promise::new(&mut |resolve, reject| {
        ENGINE.with_borrow_mut(|e| {
            e.last_id += 1;
            let message = Array::of4(&e.last_id.into(), &tool_id.into(), &json.as_str().into(), &contents);
            if e.worker.as_ref().is_some_and(|w| w.post_message(&message).is_ok()) {
                e.waiting.insert(e.last_id, (resolve, reject));
            } else {
                let _ = reject.call1(&JsValue::NULL, &UNAVAILABLE.into());
            }
        });
    });
    match JsFuture::from(done).await {
        Ok(message) => {
            let message: Array = message.unchecked_into();
            let mut output: ToolOutput = serde_json::from_str(&message.get(2).as_string().unwrap_or_default()).map_err(|e| e.to_string())?;
            for (file, bytes) in output.files.iter_mut().zip(message.get(3).unchecked_into::<Array>().iter()) {
                file.bytes = Uint8Array::new(&bytes).to_vec();
            }
            Ok(output)
        }
        Err(e) => {
            let reason = e.as_string().unwrap_or_else(|| format!("{e:?}"));
            if reason == UNAVAILABLE && is_tauri_desktop() {
                for (file, bytes) in input.files.iter_mut().zip(contents.iter()) {
                    file.bytes = Uint8Array::new(&bytes).to_vec();
                }
                return invoke_tauri_execute(tool_id, &input).await;
            }
            Err(reason)
        }
    }
}
