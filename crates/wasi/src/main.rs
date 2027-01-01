//! Runs one tool for the Go package, `go/ferriskit.go`.
//!
//! Without arguments it prints every tool as JSON. With a tool's name it reads the input as one line of JSON, then the
//! contents of its files one after another. It answers the same way, with the sizes of the files in `sizes`.
use ferriskit_core::{ToolInput, ToolRegistry};
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

fn main() -> io::Result<()> {
    let registry = ToolRegistry::new();
    let mut out = io::stdout().lock();
    let Some(tool) = std::env::args().nth(1) else {
        let list = registry.all().iter().map(|tool| {
            let mut entry = json!(tool.metadata());
            entry["inputs"] = json!(tool.schema().inputs);
            entry
        });
        return writeln!(out, "{}", Value::from_iter(list));
    };

    let mut stdin = io::stdin().lock();
    let mut line = String::new();
    stdin.read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line)?;
    let mut input: ToolInput = serde_json::from_value(request["input"].clone())?;
    for (file, size) in input.files.iter_mut().zip(request["sizes"].as_array().into_iter().flatten()) {
        file.bytes = vec![0; size.as_u64().unwrap_or_default() as usize];
        stdin.read_exact(&mut file.bytes)?;
    }

    let mut output = match registry.execute(&tool, input) {
        Ok(output) => output,
        Err(e) => return writeln!(out, "{}", json!({ "error": e.to_string() })),
    };
    let contents: Vec<_> = output.files.iter_mut().map(|f| std::mem::take(&mut f.bytes)).collect();
    let sizes: Vec<_> = contents.iter().map(Vec::len).collect();
    writeln!(out, "{}", json!({ "output": output, "sizes": sizes }))?;
    contents.iter().try_for_each(|bytes| out.write_all(bytes))
}
