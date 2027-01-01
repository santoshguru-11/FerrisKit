//! `fk mcp`: lets AI agents find and run the tools, over the Model Context Protocol.
//! Three general tools instead of 254, because an agent pays to read every tool it is offered.
use crate::{build_tool_subcommand, run_tool_command};
use anyhow::{anyhow, bail, Result};
use ferriskit_core::{FieldKind, ToolCategory, ToolOutput, ToolRegistry};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const INSTRUCTIONS: &str = "FerrisKit has 254 offline tools for PDFs, images, data, text, security, money and more. Everything runs on this computer. \
Use find_tools to get a tool's name, tool_help to see its options, then run_tool. Pass files by path, never by content.";
/// More text than this is saved to a file instead of filling up the agent's context.
const MAX_TEXT: usize = 50_000;

pub fn serve(registry: &ToolRegistry) -> Result<()> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => answer(registry, &message),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(reply) = reply {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// The reply to one message. Notifications get none.
fn answer(registry: &ToolRegistry, message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            json!({
                "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "ferriskit", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => tool_list(),
        "tools/call" => {
            let args = &params["arguments"];
            // A tool that crashes on a strange file must not take the server down with it.
            let result = catch_unwind(AssertUnwindSafe(|| match params["name"].as_str().unwrap_or_default() {
                "find_tools" => find(registry, args),
                "tool_help" => help(registry, args),
                "run_tool" => run(registry, args),
                other => Err(anyhow!("unknown tool `{other}`")),
            }))
            .unwrap_or_else(|_| Err(anyhow!("the tool crashed on that input")));
            let (text, failed) = match result {
                Ok(text) => (text, false),
                Err(e) => (format!("{e:#}"), true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        other => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("unknown method `{other}`") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn tool_list() -> Value {
    let tool = json!({ "type": "string", "description": "Tool name from find_tools, such as pdf-merge" });
    json!({ "tools": [
        {
            "name": "find_tools",
            "description": "Search the FerrisKit tools by what you want to do, such as `merge pdf` or `resize image`.",
            "inputSchema": { "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        },
        {
            "name": "tool_help",
            "description": "Show what a tool does, the input it takes, and its options with their defaults.",
            "inputSchema": { "type": "object", "properties": { "tool": tool }, "required": ["tool"] },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        },
        {
            "name": "run_tool",
            "description": "Run a tool on this computer. Returns its text, and the paths of any files it made.",
            "inputSchema": { "type": "object", "properties": {
                "tool": tool,
                "text": { "type": "string", "description": "Text input" },
                "files": { "type": "array", "items": { "type": "string" }, "description": "Paths of the input files, in order. Prefer absolute paths" },
                "options": { "type": "object", "additionalProperties": { "type": ["string", "number", "boolean"] }, "description": "Options from tool_help" },
                "output_path": { "type": "string", "description": "Where to save the result: a file, or a folder when there are several. Left out, files go to a new temporary folder" },
                "overwrite": { "type": "boolean", "description": "Allow replacing what is already at output_path. Default false" },
            }, "required": ["tool"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "openWorldHint": false },
        },
    ] })
}

fn find(registry: &ToolRegistry, args: &Value) -> Result<String> {
    let query = args["query"].as_str().unwrap_or_default();
    // Tools that match more of the words come first, and a word in the name counts twice.
    let mut scores = vec![0; registry.all().len()];
    for word in query.split_whitespace().map(|w| w.trim_end_matches('s')).filter(|w| w.len() > 1) {
        let found: Vec<_> = registry.search(word).iter().map(|t| t.metadata().id).collect();
        for (score, tool) in scores.iter_mut().zip(registry.all()) {
            let meta = tool.metadata();
            let named = meta.id.contains(&word.to_lowercase()) || meta.aliases.iter().any(|a| a.id.contains(&word.to_lowercase()));
            *score += found.contains(&meta.id) as u32 + named as u32;
        }
    }
    let mut ranked: Vec<_> = scores.into_iter().zip(registry.all()).filter(|(score, _)| *score > 0).collect();
    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    if ranked.is_empty() {
        let topics: Vec<_> = ToolCategory::ALL.iter().map(|c| c.label()).collect();
        bail!("no tool matches `{query}`. Try other words. Topics: {}", topics.join(", "));
    }
    Ok(ranked.into_iter().take(12).map(|(_, tool)| line(&tool.metadata())).collect())
}

/// One tool as a list item, with its shortcuts.
fn line(meta: &ferriskit_core::ToolMetadata) -> String {
    let aliases: Vec<_> = meta.aliases.iter().map(|a| a.id).collect();
    let also = if aliases.is_empty() { String::new() } else { format!(" (also: {})", aliases.join(", ")) };
    format!("- {}: {}{also}\n", meta.id, meta.description)
}

fn help(registry: &ToolRegistry, args: &Value) -> Result<String> {
    let name = args["tool"].as_str().unwrap_or_default();
    let (tool, alias) = registry.resolve(name).ok_or_else(|| anyhow!("unknown tool `{name}`. Use find_tools"))?;
    let meta = tool.metadata();
    let mut out = format!("{name}: {}\n", alias.as_ref().map_or(meta.description, |a| a.description));
    for (key, value) in alias.iter().flat_map(|a| a.preset_params) {
        writeln!(out, "Already set: {key} = {value}")?;
    }
    for field in tool.schema().inputs {
        let kind = match &field.kind {
            FieldKind::File { accept } => format!("one path in `files` ({})", accept.join(" ")),
            FieldKind::FileList { accept } => format!("paths in `files` ({})", accept.join(" ")),
            _ if field.name == "text" => "the `text` value, or one path in `files`".into(),
            FieldKind::Select { options } => format!("option, one of: {}", options.join(", ")),
            FieldKind::Bool => "option, true or false".into(),
            FieldKind::Number => "option, number".into(),
            _ => "option, text".into(),
        };
        let required = if field.required { ", required" } else { "" };
        let default = field.default.filter(|d| !d.is_empty() && field.name != "text").map(|d| format!(" Default: {d}")).unwrap_or_default();
        writeln!(out, "- {}: {kind}{required}. {}{default}", field.name, field.description)?;
    }
    Ok(out)
}

/// What a tool made.
struct Done {
    output: ToolOutput,
    /// What a person would see in the terminal.
    shown: String,
    log: String,
    files: Vec<PathBuf>,
}

/// Runs one request from stdin and prints the result, for the Python package.
pub fn run_json(registry: &ToolRegistry) -> Result<()> {
    let request: Value = serde_json::from_reader(io::stdin().lock())?;
    let reply = match perform(registry, &request) {
        Ok(done) => json!({ "text": done.output.text, "files": done.files, "info": done.output.metadata }),
        Err(e) => json!({ "error": format!("{e:#}") }),
    };
    println!("{reply}");
    Ok(())
}

fn run(registry: &ToolRegistry, args: &Value) -> Result<String> {
    let mut done = perform(registry, args)?;
    let mut reply: String = done.shown.chars().take(MAX_TEXT).collect();
    if reply.len() < done.shown.len() {
        let whole = new_folder()?.join("output.txt");
        fs::write(&whole, &done.shown)?;
        done.files.push(whole);
        reply.push_str("\n[Cut short. The whole text is in output.txt below]\n");
    }
    reply.push_str(&done.log);
    for file in done.files {
        writeln!(reply, "File: {}", file.display())?;
    }
    Ok(reply)
}

fn perform(registry: &ToolRegistry, args: &Value) -> Result<Done> {
    let name = args["tool"].as_str().unwrap_or_default();
    let (tool, alias) = registry.resolve(name).ok_or_else(|| anyhow!("unknown tool `{name}`. Use find_tools"))?;
    let id = alias.map_or(tool.metadata().id, |a| a.id);

    // The same arguments a person would type, so both behave alike.
    let mut argv = vec![id.to_string(), "--meta".into()];
    let files = match &args["files"] {
        Value::Null => Vec::new(),
        Value::Array(list) => list.iter().map(|f| f.as_str().map(PathBuf::from)).collect::<Option<Vec<_>>>().ok_or_else(|| anyhow!("`files` must hold paths as text"))?,
        _ => bail!("`files` must be a list of paths"),
    };
    for file in &files {
        argv.push(format!("--input={}", std::path::absolute(file)?.display()));
    }
    // Never left out without files: the tool would then wait for the agent's next message as its input.
    match args["text"].as_str() {
        Some(text) => argv.push(format!("--text={text}")),
        None if files.is_empty() => argv.push("--text=".into()),
        None => {}
    }
    let schema = tool.schema();
    let is_option = |name: &str| name != "text" && schema.inputs.iter().any(|f| f.name == name && !matches!(f.kind, FieldKind::File { .. } | FieldKind::FileList { .. }));
    for (key, value) in args["options"].as_object().into_iter().flatten() {
        let key = key.replace('-', "_");
        if !is_option(&key) {
            bail!("`{id}` has no option `{key}`. Use tool_help");
        }
        let value = value.as_str().map_or_else(|| value.to_string(), str::to_string);
        argv.push(format!("--{}={value}", key.replace('_', "-")));
    }

    let output = args["output_path"].as_str().map(std::path::absolute).transpose()?;
    if let Some(path) = &output {
        let in_use = path.exists() && !fs::read_dir(path).is_ok_and(|mut d| d.next().is_none());
        if in_use && args["overwrite"] != true {
            bail!("{} already exists. Choose another output_path, or set overwrite to true", path.display());
        }
        argv.push(format!("--output={}", path.display()));
    }

    let matches = build_tool_subcommand(id, "", tool).try_get_matches_from(argv).map_err(|e| anyhow!("{}", e.render()))?;
    let temp = new_folder()?;
    let before = std::env::current_dir().ok();
    std::env::set_current_dir(&temp)?;
    let (mut text, mut log) = (Vec::new(), Vec::new());
    let done = catch_unwind(AssertUnwindSafe(|| run_tool_command(registry, id, &matches, &mut text, &mut log)));
    std::env::set_current_dir(before.as_deref().unwrap_or(Path::new("/")))?;

    let result = done.unwrap_or_else(|_| Err(anyhow!("the tool crashed on that input"))).map(|(output, files)| Done {
        output,
        shown: String::from_utf8_lossy(&text).into_owned(),
        log: String::from_utf8_lossy(&log).into_owned(),
        files: files.into_iter().map(|f| temp.join(f)).collect(),
    });
    // Only goes when empty, so results stay.
    let _ = fs::remove_dir(&temp);
    result
}

fn new_folder() -> Result<PathBuf> {
    let base = std::env::temp_dir();
    for n in 0.. {
        let dir = base.join(format!("ferriskit-{}-{n}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}

/// The website's `llms.txt`.
pub fn guide(registry: &ToolRegistry) -> String {
    let mut out = format!(include_str!("guide.md"), count = registry.all().len());
    for category in ToolCategory::ALL {
        let _ = writeln!(out, "\n### {}\n", category.label());
        for tool in registry.by_category(*category) {
            out.push_str(&line(&tool.metadata()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> (String, bool) {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
        let reply = answer(&ToolRegistry::new(), &message).unwrap();
        (reply["result"]["content"][0]["text"].as_str().unwrap().into(), reply["result"]["isError"] == true)
    }

    #[test]
    fn finds_the_right_tool_first() {
        for (query, id) in [("merge pdfs", "pdf-merge"), ("compress image", "image-compress"), ("json to yaml", "data-convert"), ("qr code", "qr-code"), ("split pdf", "pdf-split")] {
            let found = call("find_tools", json!({ "query": query })).0;
            assert!(found.starts_with(&format!("- {id}:")), "{query}: {found}");
        }
        assert!(call("find_tools", json!({ "query": "zzzz" })).1);
    }

    #[test]
    fn runs_tools_and_protects_files() {
        let (text, failed) = call("run_tool", json!({ "tool": "json-to-yaml", "text": "{\"b\":1,\"a\":2}", "options": { "sort_keys": true } }));
        assert!(!failed && text.starts_with("a: 2\nb: 1"), "{text}");
        assert!(call("run_tool", json!({ "tool": "json-to-yaml", "options": { "nope": 1 } })).0.contains("no option `nope`"));

        // Without an output path, a result must not land next to, or on top of, the original.
        let dir = new_folder().unwrap();
        let source = dir.join("a.txt");
        fs::write(&source, "hello").unwrap();
        let (text, failed) = call("run_tool", json!({ "tool": "zip-create", "files": [source] }));
        assert!(!failed, "{text}");
        let made = PathBuf::from(text.lines().find_map(|l| l.strip_prefix("File: ")).expect("a file"));
        assert!(made.is_file() && made.parent() != Some(&dir), "{text}");
        fs::remove_dir_all(made.parent().unwrap()).unwrap();

        let (text, failed) = call("run_tool", json!({ "tool": "zip-create", "files": [source], "output_path": source }));
        assert!(failed && text.contains("already exists"), "{text}");
        assert_eq!(fs::read_to_string(&source).unwrap(), "hello");
        fs::remove_dir_all(dir).unwrap();
    }

    /// The Python package gives these words their own meaning.
    #[test]
    fn no_option_uses_a_reserved_name() {
        for tool in ToolRegistry::new().all() {
            for field in tool.schema().inputs {
                assert!(!["tool", "output", "output_path", "overwrite", "input", "meta"].contains(&field.name.as_str()), "{}: {}", tool.metadata().id, field.name);
                assert!(!field.name.ends_with('_'));
            }
        }
    }

    #[test]
    fn speaks_the_protocol() {
        let registry = ToolRegistry::new();
        let ask = |m: Value| answer(&registry, &m);
        let hello = ask(json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).unwrap();
        assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
        assert!(ask(json!({ "method": "notifications/initialized" })).is_none());
        assert_eq!(ask(json!({ "id": 2, "method": "nope" })).unwrap()["error"]["code"], -32601);
    }

    #[test]
    fn website_guide_is_current() {
        let saved = include_str!("../../web/static/llms.txt").replace('\r', "");
        assert!(saved == guide(&ToolRegistry::new()), "run: cargo run -p ferriskit-cli -- list --markdown > crates/web/static/llms.txt");
    }
}
