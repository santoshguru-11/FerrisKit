//! Runs tools for the web app and the npm package. Called by `crates/web/static/worker.js` and `npm/index.js`.
use ferriskit_core::{ToolInput, ToolRegistry};
use js_sys::{Array, Uint8Array};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// Runs one tool and returns `[output as JSON, file contents]`. File contents travel next to the JSON,
/// in the same order as its `files`, because JSON would make them several times larger.
#[wasm_bindgen]
pub fn run(tool: &str, input: &str, contents: Vec<Uint8Array>) -> Result<Array, JsValue> {
    let fail = |e: serde_json::Error| JsValue::from_str(&e.to_string());
    let mut input: ToolInput = serde_json::from_str(input).map_err(fail)?;
    for (file, bytes) in input.files.iter_mut().zip(contents) {
        file.bytes = bytes.to_vec();
    }
    let mut output = ToolRegistry::new().execute(tool, input).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let contents: Array = output.files.iter_mut().map(|f| Uint8Array::from(std::mem::take(&mut f.bytes).as_slice())).collect();
    Ok(Array::of2(&serde_json::to_string(&output).map_err(fail)?.into(), &contents))
}

/// Every tool with its options, as JSON, for the npm package.
#[wasm_bindgen]
pub fn tools() -> String {
    let list = ToolRegistry::new().all().iter().map(|tool| {
        let mut entry = serde_json::json!(tool.metadata());
        entry["inputs"] = serde_json::json!(tool.schema().inputs);
        entry
    }).collect::<Vec<_>>();
    serde_json::Value::from(list).to_string()
}
