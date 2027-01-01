mod mcp;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Arg, ArgAction, ArgMatches, Command};
use ferriskit_core::{FieldKind, FieldSpec, FilePayload, Tool, ToolInput, ToolOutput, ToolRegistry, ToolSchema};
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

fn main() -> Result<()> {
    let registry = ToolRegistry::new();
    let app = build_cli(&registry);
    let matches = app.get_matches();
    dispatch(&registry, &matches)
}

fn build_cli(registry: &ToolRegistry) -> Command {
    let mut cmd = Command::new("fk")
        .version(env!("CARGO_PKG_VERSION"))
        .about("FerrisKit (fk) — Local-first developer & media utility suite in pure Rust")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("list")
                .about("List all registered FerrisKit tools and preset aliases")
                .arg(
                    Arg::new("json")
                        .long("json")
                        .action(ArgAction::SetTrue)
                        .help("Output tool catalog as JSON"),
                )
                .arg(
                    Arg::new("markdown")
                        .long("markdown")
                        .action(ArgAction::SetTrue)
                        .conflicts_with("json")
                        .help("Output the guide for AI agents that the website serves as llms.txt"),
                ),
        )
        .subcommand(Command::new("mcp").about("Let AI agents use every tool, as an MCP server on stdin and stdout"))
        .subcommand(Command::new("run-json").hide(true).about("Run one tool from a JSON request on stdin. Used by the Python package"));

    for tool in registry.all() {
        let meta = tool.metadata();
        cmd = cmd.subcommand(build_tool_subcommand(meta.id, meta.description, tool.as_ref()));
        for alias in meta.aliases {
            cmd = cmd.subcommand(build_tool_subcommand(
                alias.id,
                alias.description,
                tool.as_ref(),
            ));
        }
    }

    cmd
}

/// The second text of a two-text tool. PDF margin tools also have a `right` field, but it is a number.
fn is_second_text(field: &FieldSpec) -> bool {
    field.name == "right" && matches!(field.kind, FieldKind::MultilineText | FieldKind::Code { .. })
}

fn takes_second_text(schema: &ToolSchema) -> bool {
    schema.inputs.iter().any(is_second_text)
}

fn build_tool_subcommand(name: &'static str, about: &'static str, tool: &dyn Tool) -> Command {
    let schema = tool.schema();
    let takes_second_file = takes_second_text(&schema);

    let mut sub = Command::new(name)
        .about(about)
        .arg(
            Arg::new("input")
                .short('i')
                .long("input")
                .value_name("PATH")
                .action(ArgAction::Append)
                .help("Input file path (may be repeated for multi-file tools)"),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .value_name("PATH")
                .help("Output file path (or directory for multi-file outputs like pdf-split --mode burst)"),
        )
        .arg(
            Arg::new("text")
                .short('t')
                .long("text")
                .value_name("TEXT")
                .allow_hyphen_values(true)
                .help("Inline text input (alternatively pipe via stdin or pass file paths)"),
        )
        .arg(
            Arg::new("meta")
                .long("meta")
                .action(ArgAction::SetTrue)
                .help("Print execution metadata summary to stderr"),
        )
        .arg(
            Arg::new("files")
                .value_name("FILES")
                .num_args(0..)
                .help("Optional positional input file path(s)"),
        );

    // Dynamically register CLI options from the tool's declarative schema.
    for field in schema.inputs {
        if matches!(
            field.name.as_str(),
            "text" | "files" | "input" | "output" | "meta"
        ) {
            continue;
        }
        let flag_name = field.name.replace('_', "-");
        let id = field.name.clone();
        let help = field.description.clone();
        let kind = field.kind;
        let arg = {
            {
                let mut a = Arg::new(id).long(flag_name).help(help);
                a = if kind == FieldKind::Bool {
                    // `--flag` turns it on, `--flag=false` turns off one that is on by default.
                    a.value_name("true|false").num_args(0..=1).require_equals(true).default_missing_value("true").value_parser(["true", "false"])
                } else {
                    a.value_name("VALUE").allow_hyphen_values(true)
                };
                if let Some(default) = field.default {
                    a = a.default_value(default);
                }
                a
            }
        };
        sub = sub.arg(arg);
    }

    // Add ergonomic secondary file input for diffing two files directly.
    if takes_second_file {
        sub = sub.arg(
            Arg::new("right_file")
                .long("right-file")
                .value_name("PATH")
                .help("Path to the second file (or pass it as the second positional file)"),
        );
    }

    sub
}

fn dispatch(registry: &ToolRegistry, matches: &ArgMatches) -> Result<()> {
    match matches.subcommand() {
        Some(("list", sub)) => {
            if sub.get_flag("markdown") {
                print!("{}", mcp::guide(registry));
            } else if sub.get_flag("json") {
                let json = serde_json::to_string_pretty(&registry.metadata_list())?;
                println!("{json}");
            } else {
                println!("{:<18} {:<18} {}", "COMMAND", "CATEGORY", "DESCRIPTION");
                println!("{}", "-".repeat(78));
                for tool in registry.all() {
                    let m = tool.metadata();
                    println!(
                        "{:<18} {:<18} {}",
                        m.id,
                        m.category.short_label(),
                        m.description
                    );
                    for a in m.aliases {
                        println!(
                            "  {:<16} {:<18} {} (alias of {})",
                            a.id,
                            m.category.short_label(),
                            a.description,
                            m.id
                        );
                    }
                }
            }
            Ok(())
        }
        Some(("mcp", _)) => mcp::serve(registry),
        Some(("run-json", _)) => mcp::run_json(registry),
        Some((sub_name, sub_matches)) => run_tool_command(registry, sub_name, sub_matches, &mut io::stdout().lock(), &mut io::stderr().lock()).map(|_| ()),
        None => Err(anyhow!("no subcommand provided")),
    }
}

/// Runs one tool. Results go to `out`, and notes such as where files were written go to `log`.
/// Also returns the result, and the files it wrote.
fn run_tool_command(registry: &ToolRegistry, sub_name: &str, matches: &ArgMatches, out: &mut dyn Write, log: &mut dyn Write) -> Result<(ToolOutput, Vec<PathBuf>)> {
    let (tool, alias) = registry
        .resolve(sub_name)
        .ok_or_else(|| anyhow!("unknown tool `{sub_name}`"))?;
    let meta = tool.metadata();
    let schema = tool.schema();

    let mut input = ToolInput::default();

    // Apply alias preset parameters first, then allow explicit CLI flags to override them.
    if let Some(ref alias) = alias {
        for (k, v) in alias.preset_params {
            input.params.insert((*k).to_string(), (*v).to_string());
        }
    }

    for field in &schema.inputs {
        if matches!(
            field.name.as_str(),
            "text" | "files" | "input" | "output" | "meta"
        ) {
            continue;
        }
        {
            {
                if let Some(val) = matches.get_one::<String>(&field.name) {
                    let is_explicit = matches.value_source(&field.name)
                        == Some(clap::parser::ValueSource::CommandLine);
                    // Never compare a real document with the sample shown in the web form.
                    let is_sample = is_second_text(field) && !is_explicit;
                    if !is_sample && (is_explicit || !input.params.contains_key(&field.name)) {
                        input.params.insert(field.name.clone(), val.clone());
                    }
                }
            }
        }
    }

    // Collect file paths from -i/--input and positional FILES.
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(vals) = matches.get_many::<String>("input") {
        paths.extend(vals.map(PathBuf::from));
    }
    if let Some(vals) = matches.get_many::<String>("files") {
        paths.extend(vals.map(PathBuf::from));
    }

    let has_required_file = schema.inputs.iter().any(|f| {
        f.required && matches!(f.kind, FieldKind::File { .. } | FieldKind::FileList { .. })
    });
    let has_optional_file = schema.inputs.iter().any(|f| {
        matches!(f.kind, FieldKind::File { .. } | FieldKind::FileList { .. })
    });
    let is_binary_tool = has_required_file || (has_optional_file && !paths.is_empty());

    if takes_second_text(&schema) {
        if let Some(text) = matches.get_one::<String>("text") {
            input.text = Some(text.clone());
        } else if let Some(first) = paths.first() {
            input.text = Some(
                fs::read_to_string(first)
                    .with_context(|| format!("failed reading `{}`", first.display()))?,
            );
        } else if !io::stdin().is_terminal() {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf)?;
            input.text = Some(buf);
        }

        if let Some(right_file) = matches.get_one::<String>("right_file") {
            input.secondary_text = Some(
                fs::read_to_string(right_file)
                    .with_context(|| format!("failed reading `{right_file}`"))?,
            );
        } else if let Some(second) = paths.get(1) {
            input.secondary_text = Some(
                fs::read_to_string(second)
                    .with_context(|| format!("failed reading `{}`", second.display()))?,
            );
        }
    } else if is_binary_tool || (meta.id == "hash" && !paths.is_empty()) || (meta.id == "base64" && !paths.is_empty() && input.param("mode").unwrap_or("encode") == "encode") {
        // Files of the same name from different folders keep their folders, so results can tell them apart.
        let mut seen = std::collections::HashSet::new();
        let repeated = !paths.iter().all(|p| seen.insert(p.file_name()));
        for p in &paths {
            let bytes = fs::read(p).with_context(|| format!("failed reading `{}`", p.display()))?;
            let normal: Vec<_> = p
                .components()
                .filter_map(|c| match c {
                    std::path::Component::Normal(n) => Some(n.to_string_lossy()),
                    _ => None,
                })
                .collect();
            let name = match normal.last() {
                Some(_) if repeated => normal.join("/"),
                Some(name) => name.to_string(),
                None => "input.bin".into(),
            };
            input.files.push(FilePayload {
                name,
                mime: guess_mime(p).into(),
                bytes,
            });
        }
        if input.files.is_empty() {
            if let Some(text) = matches.get_one::<String>("text") {
                input.text = Some(text.clone());
            } else if !io::stdin().is_terminal() {
                let mut bytes = Vec::new();
                io::stdin().read_to_end(&mut bytes)?;
                if is_binary_tool {
                    input.files.push(FilePayload {
                        name: "stdin.bin".into(),
                        mime: "application/octet-stream".into(),
                        bytes,
                    });
                } else {
                    input.text = Some(String::from_utf8_lossy(&bytes).into_owned());
                }
            }
        }
    } else {
        if let Some(text) = matches.get_one::<String>("text") {
            input.text = Some(text.clone());
        } else if let Some(first) = paths.first() {
            input.text = Some(
                fs::read_to_string(first)
                    .with_context(|| format!("failed reading `{}`", first.display()))?,
            );
        } else if meta.supports_stdin && !io::stdin().is_terminal() {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf)?;
            input.text = Some(buf);
        }
    }

    let output = tool
        .execute(input)
        .map_err(|e| anyhow!("{e}"))?;

    if matches.get_flag("meta") {
        for (k, v) in &output.metadata {
            if k != "lines_json" {
                writeln!(log, "{k}: {v}")?;
            }
        }
    }

    let out_path = matches.get_one::<String>("output").map(PathBuf::from);
    let mut written = Vec::new();
    if !output.files.is_empty() {
        // Archives unpack into a folder of their own, so they never replace files that are already there.
        let out_path = match output.metadata.get("folder") {
            Some(folder) => {
                let dir = out_path.unwrap_or_else(|| {
                    std::iter::once(folder.clone())
                        .chain((2..).map(|n| format!("{folder}-{n}")))
                        .map(PathBuf::from)
                        .find(|p| !p.exists())
                        .unwrap_or_else(|| folder.into())
                });
                fs::create_dir_all(&dir)?;
                Some(dir)
            }
            None => out_path,
        };
        written = write_file_outputs(&output.files, out_path.as_deref(), output.text.as_deref(), log)?;
    } else if let Some(text) = &output.text {
        if let Some(path) = out_path {
            fs::write(&path, text.as_bytes())
                .with_context(|| format!("failed writing `{}`", path.display()))?;
            written.push(path);
        } else {
            out.write_all(text.as_bytes())?;
            if !text.ends_with('\n') {
                out.write_all(b"\n")?;
            }
        }
    }

    Ok((output, written))
}

fn write_file_outputs(
    files: &[FilePayload],
    out_path: Option<&Path>,
    summary: Option<&str>,
    log: &mut dyn Write,
) -> Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    // Names can come from an archive someone else made.
    for f in files {
        if f.name.is_empty() || !Path::new(&f.name).components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            bail!("refusing to write to the unsafe path `{}`", f.name);
        }
    }
    if files.len() == 1 {
        let f = &files[0];
        let dest = match out_path {
            Some(p) if p.is_dir() => p.join(&f.name),
            Some(p) => p.to_path_buf(),
            None => PathBuf::from(&f.name),
        };
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&dest, &f.bytes)
            .with_context(|| format!("failed writing `{}`", dest.display()))?;
        if let Some(msg) = summary {
            writeln!(log, "{msg} -> {}", dest.display())?;
        } else {
            writeln!(log, "Wrote {} ({} bytes)", dest.display(), f.bytes.len())?;
        }
        written.push(dest);
    } else {
        let dir = out_path.unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(dir)?;
        for f in files {
            let dest = dir.join(&f.name);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&dest, &f.bytes)
                .with_context(|| format!("failed writing `{}`", dest.display()))?;
            written.push(dest);
        }
        if let Some(msg) = summary {
            writeln!(log, "{msg} -> {}", dir.display())?;
        }
    }
    Ok(written)
}

fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("tif") | Some("tiff") => "image/tiff",
        Some("pdf") => "application/pdf",
        Some("json") => "application/json",
        Some("yaml") | Some("yml") => "application/yaml",
        Some("toml") => "application/toml",
        Some("md") => "text/markdown",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_registers_all_tools_and_preset_aliases() {
        let reg = ToolRegistry::new();
        let cmd = build_cli(&reg);
        let names: Vec<&str> = cmd.get_subcommands().map(Command::get_name).collect();
        assert!(names.contains(&"list"));
        assert!(names.contains(&"data-convert"));
        assert!(names.contains(&"json-to-yaml"));
        assert!(names.contains(&"pdf-merge"));
        assert!(names.contains(&"hash"));
        assert!(names.contains(&"image-convert"));
    }

    #[test]
    fn cli_parses_json_to_yaml_and_hash_flags() {
        let reg = ToolRegistry::new();
        let cmd = build_cli(&reg);
        let m = cmd
            .try_get_matches_from(["fk", "json-to-yaml", "--sort-keys", "-t", r#"{"b":1,"a":2}"#])
            .expect("valid json-to-yaml invocation");
        assert_eq!(m.subcommand_name(), Some("json-to-yaml"));
    }

    #[test]
    fn only_text_tools_take_a_second_text() {
        let registry = ToolRegistry::new();
        let taking: Vec<_> = registry.all().iter().filter(|t| takes_second_text(&t.schema())).map(|t| t.metadata().id).collect();
        assert!(["text-diff", "csv-diff"].iter().all(|id| taking.contains(id)), "{taking:?}");
        assert!(!taking.iter().any(|id| id.starts_with("pdf-")), "{taking:?}");
    }

    #[test]
    fn output_names_stay_in_their_folder() {
        let file = |name: &str| FilePayload { name: name.into(), mime: String::new(), bytes: vec![1] };
        let dir = std::env::temp_dir().join(format!("fk-test-{}", std::process::id()));
        for name in ["../up", "/tmp/fk-absolute", ""] {
            assert!(write_file_outputs(&[file(name), file("ok")], Some(&dir), None, &mut io::sink()).is_err());
        }
        write_file_outputs(&[file("a/b.txt"), file("c.txt")], Some(&dir), None, &mut io::sink()).unwrap();
        assert!(dir.join("a/b.txt").is_file() && dir.join("c.txt").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }
}
