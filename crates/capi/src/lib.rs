//! The C library behind `cpp/include/ferriskit.h`, which explains each function.
#![allow(clippy::missing_safety_doc)]
use ferriskit_core::{FilePayload, ToolInput, ToolOutput, ToolRegistry};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::OnceLock;

/// Text or bytes owned by the library.
#[repr(C)]
pub struct View {
    data: *const u8,
    size: usize,
}

impl View {
    fn new(bytes: &[u8]) -> Self {
        View { data: bytes.as_ptr(), size: bytes.len() }
    }
    const EMPTY: View = View { data: ptr::null(), size: 0 };
}

#[derive(Default)]
pub struct Input {
    text: Option<Vec<u8>>,
    files: Vec<FilePayload>,
    options: BTreeMap<String, String>,
}

pub struct Output {
    error: Option<String>,
    output: ToolOutput,
}

fn registry() -> &'static ToolRegistry {
    static REGISTRY: OnceLock<ToolRegistry> = OnceLock::new();
    REGISTRY.get_or_init(ToolRegistry::new)
}

unsafe fn string(text: *const c_char) -> String {
    if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() }
}

unsafe fn bytes(data: *const u8, size: usize) -> Vec<u8> {
    if data.is_null() || size == 0 { Vec::new() } else { std::slice::from_raw_parts(data, size).to_vec() }
}

#[no_mangle]
pub extern "C" fn ferriskit_input_new() -> *mut Input {
    Box::into_raw(Box::default())
}

#[no_mangle]
pub unsafe extern "C" fn ferriskit_input_free(input: *mut Input) {
    if !input.is_null() {
        drop(Box::from_raw(input));
    }
}

#[no_mangle]
pub unsafe extern "C" fn ferriskit_input_text(input: &mut Input, text: *const u8, size: usize) {
    input.text = Some(bytes(text, size));
}

#[no_mangle]
pub unsafe extern "C" fn ferriskit_input_file(input: &mut Input, name: *const c_char, data: *const u8, size: usize) {
    let name = string(name);
    // Only the image types that the tools don't recognise from the contents.
    let mime = match name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "svg" => "image/svg+xml",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        _ => "",
    };
    input.files.push(FilePayload { name, mime: mime.into(), bytes: bytes(data, size) });
}

#[no_mangle]
pub unsafe extern "C" fn ferriskit_input_option(input: &mut Input, name: *const c_char, value: *const c_char) {
    input.options.insert(string(name), string(value));
}

fn run(name: &str, input: &Input) -> Result<ToolOutput, String> {
    let (tool, _) = registry().resolve(name).ok_or_else(|| format!("unknown tool `{name}`"))?;
    let fields = tool.schema().inputs;
    for option in input.options.keys() {
        if option == "text" || option == "files" || !fields.iter().any(|f| f.name == *option) {
            return Err(format!("`{name}` has no option `{option}`"));
        }
    }
    let takes_files = fields.iter().any(|f| f.name == "files");
    let text = match &input.text {
        None if !takes_files => input.files.first().map(|f| &f.bytes),
        text => text.as_ref(),
    };
    // A file given to a tool such as `hash` need not be text. The tool then reads the file itself.
    let text = match (text, &input.text) {
        (Some(text), Some(_)) => Some(String::from_utf8(text.clone()).map_err(|_| "the text is not valid UTF-8")?),
        (Some(text), None) => Some(String::from_utf8_lossy(text).into_owned()),
        (None, _) => None,
    };
    let input = ToolInput { text, files: input.files.clone(), params: input.options.clone(), ..Default::default() };
    registry().execute(name, input).map_err(|e| e.to_string())
}

#[no_mangle]
pub unsafe extern "C" fn ferriskit_run(tool: *const c_char, input: *const Input) -> *mut Output {
    let empty = Input::default();
    let (tool, input) = (string(tool), input.as_ref().unwrap_or(&empty));
    let done = catch_unwind(AssertUnwindSafe(|| run(&tool, input))).unwrap_or_else(|_| Err("the tool crashed on that input".into()));
    let (output, error) = match done {
        Ok(output) => (output, None),
        Err(error) => (ToolOutput::default(), Some(error)),
    };
    Box::into_raw(Box::new(Output { error, output }))
}

#[no_mangle]
pub unsafe extern "C" fn ferriskit_output_free(output: *mut Output) {
    if !output.is_null() {
        drop(Box::from_raw(output));
    }
}

fn optional(text: &Option<String>) -> View {
    text.as_ref().map_or(View::EMPTY, |t| View::new(t.as_bytes()))
}

#[no_mangle]
pub extern "C" fn ferriskit_output_error(output: &Output) -> View {
    optional(&output.error)
}

#[no_mangle]
pub extern "C" fn ferriskit_output_text(output: &Output) -> View {
    optional(&output.output.text)
}

#[no_mangle]
pub extern "C" fn ferriskit_output_html(output: &Output) -> View {
    optional(&output.output.html)
}

#[no_mangle]
pub extern "C" fn ferriskit_output_file_count(output: &Output) -> usize {
    output.output.files.len()
}

#[no_mangle]
pub extern "C" fn ferriskit_output_file_name(output: &Output, index: usize) -> View {
    output.output.files.get(index).map_or(View::EMPTY, |f| View::new(f.name.as_bytes()))
}

#[no_mangle]
pub extern "C" fn ferriskit_output_file_data(output: &Output, index: usize) -> View {
    output.output.files.get(index).map_or(View::EMPTY, |f| View::new(&f.bytes))
}

#[no_mangle]
pub extern "C" fn ferriskit_output_info_count(output: &Output) -> usize {
    output.output.metadata.len()
}

#[no_mangle]
pub extern "C" fn ferriskit_output_info_name(output: &Output, index: usize) -> View {
    output.output.metadata.iter().nth(index).map_or(View::EMPTY, |(k, _)| View::new(k.as_bytes()))
}

#[no_mangle]
pub extern "C" fn ferriskit_output_info_value(output: &Output, index: usize) -> View {
    output.output.metadata.iter().nth(index).map_or(View::EMPTY, |(_, v)| View::new(v.as_bytes()))
}

#[no_mangle]
pub extern "C" fn ferriskit_tools_json() -> View {
    static JSON: OnceLock<String> = OnceLock::new();
    View::new(JSON.get_or_init(|| {
        let list = registry().all().iter().map(|tool| {
            let mut entry = json!(tool.metadata());
            entry["inputs"] = json!(tool.schema().inputs);
            entry
        });
        Value::from_iter(list).to_string()
    }).as_bytes())
}
