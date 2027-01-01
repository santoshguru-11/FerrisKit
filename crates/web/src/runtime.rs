use crate::engine;
use ferriskit_core::{FilePayload, ToolInput, ToolOutput};
use js_sys::{Array, Object, Reflect, Uint8Array};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, BlobPropertyBag, File, HtmlAnchorElement, Url};

/// Detects whether the UI is running inside a Tauri v2 desktop WebView.
pub fn is_tauri_desktop() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    Reflect::get(&win, &JsValue::from_str("__TAURI_INTERNALS__"))
        .map(|v| !v.is_undefined() && !v.is_null())
        .unwrap_or(false)
}

/// Waits without blocking the page.
pub async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(win) = web_sys::window() {
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = JsFuture::from(promise).await;
}

/// Runs a tool: heavy jobs on desktop go to native Rust, everything else to the background worker.
pub async fn execute_tool_smart(tool_id: &str, input: ToolInput, heavy_native: bool) -> Result<ToolOutput, String> {
    if heavy_native && is_tauri_desktop() {
        if let Ok(out) = invoke_tauri_execute(tool_id, &input).await {
            return Ok(out);
        }
    }
    engine::run(tool_id, input).await
}

/// Keeps a result up to date with the signals `request` reads. Only the newest request waits while one
/// is running, so fast typing does not build up a queue. `None` until the first result, or when
/// `request` gives nothing to run.
pub fn live_tool_when(tool_id: &str, request: impl Fn() -> Option<ToolInput> + 'static) -> RwSignal<Option<Result<ToolOutput, String>>> {
    let tool_id = tool_id.to_string();
    let out = RwSignal::new(None);
    let next = StoredValue::new(None::<ToolInput>);
    let running = StoredValue::new(false);
    Effect::new(move |_| {
        let Some(input) = request() else { return };
        next.set_value(Some(input));
        if running.get_value() {
            return;
        }
        running.set_value(true);
        let tool_id = tool_id.clone();
        wasm_bindgen_futures::spawn_local(async move {
            // The values are gone once the user leaves the tool, which ends the loop.
            while let Some(Some(input)) = next.try_update_value(Option::take) {
                let result = engine::run(&tool_id, input).await;
                out.try_set(Some(result));
            }
            running.try_set_value(false);
        });
    });
    out
}

/// Like [`live_tool_when`], with a placeholder until the first result.
pub fn live_tool(tool_id: &str, request: impl Fn() -> ToolInput + 'static) -> Signal<Result<ToolOutput, String>> {
    let out = live_tool_when(tool_id, move || Some(request()));
    Signal::derive(move || out.get().unwrap_or_else(|| Ok(ToolOutput::text_only("Loading tools...").with_meta("loading", "1"))))
}

pub fn is_loading(out: &ToolOutput) -> bool {
    out.metadata.contains_key("loading")
}

pub async fn invoke_tauri_execute(tool_id: &str, input: &ToolInput) -> Result<ToolOutput, String> {
    let win = web_sys::window().ok_or("no window")?;
    let internals = Reflect::get(&win, &JsValue::from_str("__TAURI_INTERNALS__"))
        .map_err(|_| "no __TAURI_INTERNALS__")?;
    let invoke_fn = Reflect::get(&internals, &JsValue::from_str("invoke"))
        .map_err(|_| "no invoke")?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "invoke is not a function")?;

    let args = Object::new();
    Reflect::set(&args, &JsValue::from_str("toolId"), &JsValue::from_str(tool_id))
        .map_err(|_| "set toolId failed")?;
    let input_json = serde_json::to_string(input).map_err(|e| e.to_string())?;
    let input_js = js_sys::JSON::parse(&input_json).map_err(|_| "JSON.parse failed")?;
    Reflect::set(&args, &JsValue::from_str("input"), &input_js).map_err(|_| "set input failed")?;

    let promise = invoke_fn
        .call2(
            &internals,
            &JsValue::from_str("execute_tool_native"),
            &args.into(),
        )
        .map_err(|_| "tauri invoke call failed")?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "tauri invoke did not return Promise")?;

    let result = JsFuture::from(promise)
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))?;
    let result_json = js_sys::JSON::stringify(&result)
        .map_err(|_| "JSON.stringify failed")?
        .as_string()
        .ok_or("non-string result")?;
    serde_json::from_str(&result_json).map_err(|e| e.to_string())
}

/// Copies text to the browser clipboard if available.
pub fn copy_to_clipboard(text: String) {
    if let Some(win) = web_sys::window() {
        let clipboard = win.navigator().clipboard();
        let _ = clipboard.write_text(&text);
    }
}

/// Triggers an instant local file download from in-memory bytes without touching any server.
pub fn download_file(file: &FilePayload) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let Some(doc) = win.document() else {
        return;
    };

    let uint8 = Uint8Array::from(file.bytes.as_slice());
    let parts = Array::new();
    parts.push(&uint8.buffer());

    let props = BlobPropertyBag::new();
    props.set_type(&file.mime);

    if let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(&parts, &props) {
        if let Ok(url) = Url::create_object_url_with_blob(&blob) {
            if let Ok(el) = doc.create_element("a") {
                if let Ok(anchor) = el.dyn_into::<HtmlAnchorElement>() {
                    anchor.set_href(&url);
                    anchor.set_download(&file.name);
                    anchor.click();
                }
            }
            let _ = Url::revoke_object_url(&url);
        }
    }
}

/// Reads every picked file. Also returns what to tell the user about any that could not be read.
pub async fn read_web_files(picked: Vec<web_sys::File>) -> (Vec<FilePayload>, Option<String>) {
    let (mut loaded, mut failed) = (Vec::new(), Vec::new());
    for file in picked {
        let name = file.name();
        match read_web_file(file).await {
            Ok(payload) => loaded.push(payload),
            Err(_) => failed.push(name),
        }
    }
    let problem = (!failed.is_empty()).then(|| format!("Could not read {}", failed.join(", ")));
    (loaded, problem)
}

/// Reads a browser `web_sys::File` into a `FilePayload` using `File::array_buffer()`.
pub async fn read_web_file(file: File) -> Result<FilePayload, String> {
    let name = file.name();
    let mime = {
        let t = file.type_();
        if t.is_empty() {
            "application/octet-stream".to_string()
        } else {
            t
        }
    };
    let buf = JsFuture::from(file.array_buffer())
        .await
        .map_err(|e| format!("failed reading `{name}`: {e:?}"))?;
    let bytes = Uint8Array::new(&buf).to_vec();
    Ok(FilePayload { name, mime, bytes })
}
