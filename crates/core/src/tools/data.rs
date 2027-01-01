use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolCategory, ToolError, ToolInput,
    ToolMetadata, ToolOutput, ToolSchema,
};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::Serialize;
use jsonpath_rust::JsonPath;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const URL_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const DATA_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "json-to-yaml", description: "Convert JSON input to formatted YAML", preset_params: &[("from", "json"), ("to", "yaml")] },
    ToolAlias { id: "yaml-to-json", description: "Convert YAML input to formatted JSON", preset_params: &[("from", "yaml"), ("to", "json")] },
    ToolAlias { id: "json-to-toml", description: "Convert JSON object input to TOML", preset_params: &[("from", "json"), ("to", "toml")] },
    ToolAlias { id: "toml-to-json", description: "Convert TOML input to formatted JSON", preset_params: &[("from", "toml"), ("to", "json")] },
    ToolAlias { id: "yaml-to-toml", description: "Convert YAML mapping input to TOML", preset_params: &[("from", "yaml"), ("to", "toml")] },
    ToolAlias { id: "toml-to-yaml", description: "Convert TOML input to YAML", preset_params: &[("from", "toml"), ("to", "yaml")] },
    ToolAlias { id: "json-format", description: "Validate, beautify, or minify JSON", preset_params: &[("from", "json"), ("to", "json")] },
];

const CSV_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "csv-to-json", description: "Convert CSV rows to a JSON array of objects", preset_params: &[("mode", "csv-to-json")] },
    ToolAlias { id: "json-to-csv", description: "Convert a JSON array of objects to CSV", preset_params: &[("mode", "json-to-csv")] },
    ToolAlias { id: "csv-to-tsv", description: "Convert comma-separated CSV to tab-separated TSV", preset_params: &[("mode", "csv-to-tsv")] },
];

const BASE64_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "base64-encode", description: "Encode text or file to Base64", preset_params: &[("mode", "encode")] },
    ToolAlias { id: "base64-decode", description: "Decode Base64 string to text or binary", preset_params: &[("mode", "decode")] },
];

const URL_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "url-decode", description: "Decode percent-encoded URL string", preset_params: &[("mode", "decode")] },
    ToolAlias { id: "url-parse", description: "Parse URL query parameters into formatted JSON", preset_params: &[("mode", "parse")] },
];

pub struct DataConvertTool;

impl Tool for DataConvertTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "data-convert",
            name: "JSON / YAML / TOML",
            category: ToolCategory::Data,
            description: "Convert, validate, beautify, and minify between JSON, YAML, and TOML with live document metrics.",
            keywords: &["json", "yaml", "toml", "format", "convert", "pretty", "minify"],
            aliases: DATA_ALIASES,
            supports_stdin: true,
            heavy_native: false,
            sample_input: "{\n  \"name\": \"ferriskit\",\n  \"binary\": \"fk\",\n  \"targets\": [\"wasm32\", \"tauri-v2\", \"cli\"],\n  \"offline\": true\n}",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("from", "Input Format", "Source format (auto, json, yaml, toml)", FieldKind::Select { options: vec!["auto".into(), "json".into(), "yaml".into(), "toml".into()] }, false, Some("auto")),
                FieldSpec::new("to", "Target Format", "Output format (json, yaml, toml)", FieldKind::Select { options: vec!["json".into(), "yaml".into(), "toml".into()] }, false, Some("yaml")),
                FieldSpec::new("indent", "Indent Spaces", "Indentation width for JSON output (2 or 4)", FieldKind::Select { options: vec!["2".into(), "4".into()] }, false, Some("2")),
                FieldSpec::new("minify", "Minify JSON", "Emit compact single-line JSON output", FieldKind::Bool, false, Some("false")),
                FieldSpec::new("sort_keys", "Sort Keys", "Recursively sort object keys alphabetically", FieldKind::Bool, false, Some("false")),
            ],
            outputs: vec![FieldSpec::new("text", "Converted Output", "Formatted output payload", FieldKind::Code { language: "yaml".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default();
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input payload is empty".into()));
        }
        let from = input.param("from").unwrap_or("auto").to_ascii_lowercase();
        let to = input.param("to").unwrap_or("yaml").to_ascii_lowercase();
        let indent = input.param_usize("indent", 2)?;
        if indent != 2 && indent != 4 {
            return Err(ToolError::InvalidInput("indent must be either 2 or 4 spaces".into()));
        }
        let minify = input.param_bool("minify", false);
        let sort_keys = input.param_bool("sort_keys", false);

        let (detected_from, mut value) = match from.as_str() {
            "json" => ("json", parse_json(raw)?),
            "yaml" | "yml" => ("yaml", parse_yaml(raw)?),
            "toml" => ("toml", parse_toml(raw)?),
            "auto" => auto_parse(raw)?,
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported input format `{other}`"))),
        };
        if sort_keys {
            value = sort_json_value(value);
        }
        let metrics = compute_metrics(&value);
        let formatted = match to.as_str() {
            "json" => format_json(&value, indent, minify)?,
            "yaml" | "yml" => serde_yaml::to_string(&value).map_err(|e| ToolError::ProcessingError(format!("YAML serialization failed: {e}")))?,
            "toml" => format_toml(&value)?,
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported target format `{other}`"))),
        };

        Ok(ToolOutput::text_only(formatted.clone())
            .with_meta("input_format", detected_from)
            .with_meta("output_format", to)
            .with_meta("input_bytes", raw.len().to_string())
            .with_meta("output_bytes", formatted.len().to_string())
            .with_meta("depth", metrics.depth.to_string())
            .with_meta("keys", metrics.keys.to_string())
            .with_meta("objects", metrics.objects.to_string())
            .with_meta("arrays", metrics.arrays.to_string()))
    }
}

pub struct CsvJsonTool;

impl Tool for CsvJsonTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "csv-json",
            name: "CSV ↔ JSON / TSV",
            category: ToolCategory::Data,
            description: "Convert between CSV, JSON arrays, and TSV tables locally with automatic header mapping.",
            keywords: &["csv", "tsv", "json", "spreadsheet", "table", "excel"],
            aliases: CSV_ALIASES,
            supports_stdin: true,
            heavy_native: false,
            sample_input: "id,name,role,active\n1,Ferris,Mascot,true\n2,Alice,Engineer,true\n3,Bob,Designer,false",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Conversion Mode", "Direction of conversion", FieldKind::Select { options: vec!["csv-to-json".into(), "json-to-csv".into(), "csv-to-tsv".into(), "tsv-to-csv".into()] }, false, Some("csv-to-json")),
                FieldSpec::new("delimiter", "CSV Delimiter", "Single-character delimiter (default `,`)", FieldKind::Select { options: vec![",".into(), ";".into(), "|".into()] }, false, Some(",")),
            ],
            outputs: vec![FieldSpec::new("text", "Converted Data", "Resulting JSON, CSV, or TSV", FieldKind::Code { language: "json".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default();
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input payload is empty".into()));
        }
        let mode = input.param("mode").unwrap_or("csv-to-json").to_ascii_lowercase();
        let delim = input.param("delimiter").and_then(|s| s.bytes().next()).unwrap_or(b',');

        match mode.as_str() {
            "csv-to-json" => {
                let mut rdr = csv::ReaderBuilder::new().delimiter(delim).from_reader(raw.as_bytes());
                let headers = rdr.headers().map_err(|e| ToolError::ParseError { message: e.to_string(), line: None, column: None })?.clone();
                let mut rows = Vec::new();
                for rec in rdr.records() {
                    let record = rec.map_err(|e| ToolError::ParseError { message: e.to_string(), line: None, column: None })?;
                    let mut obj = Map::new();
                    for (h, val) in headers.iter().zip(record.iter()) {
                        let v = if val == "true" {
                            Value::Bool(true)
                        } else if val == "false" {
                            Value::Bool(false)
                        } else if let Ok(n) = val.parse::<i64>() {
                            Value::Number(n.into())
                        } else if let Ok(f) = val.parse::<f64>() {
                            serde_json::Number::from_f64(f).map(Value::Number).unwrap_or_else(|| Value::String(val.to_string()))
                        } else {
                            Value::String(val.to_string())
                        };
                        obj.insert(h.to_string(), v);
                    }
                    rows.push(Value::Object(obj));
                }
                let json = serde_json::to_string_pretty(&rows).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                Ok(ToolOutput::text_only(json)
                    .with_meta("rows", rows.len().to_string())
                    .with_meta("columns", headers.len().to_string()))
            }
            "json-to-csv" => {
                let val: Value = parse_json(raw)?;
                let arr = val.as_array().ok_or_else(|| ToolError::InvalidInput("JSON root must be an array of objects".into()))?;
                let mut col_set = BTreeSet::new();
                for item in arr {
                    let obj = item.as_object().ok_or_else(|| ToolError::InvalidInput("every array item must be a JSON object".into()))?;
                    for k in obj.keys() {
                        col_set.insert(k.clone());
                    }
                }
                let cols: Vec<String> = col_set.into_iter().collect();
                let mut wtr = csv::WriterBuilder::new().delimiter(delim).from_writer(Vec::new());
                wtr.write_record(&cols).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                for item in arr {
                    let obj = item.as_object().unwrap();
                    let row: Vec<String> = cols
                        .iter()
                        .map(|c| match obj.get(c) {
                            None | Some(Value::Null) => String::new(),
                            Some(Value::String(s)) => s.clone(),
                            Some(other) => other.to_string(),
                        })
                        .collect();
                    wtr.write_record(&row).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                }
                let data = wtr.into_inner().map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                let text = String::from_utf8(data).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                Ok(ToolOutput::text_only(text)
                    .with_meta("rows", arr.len().to_string())
                    .with_meta("columns", cols.len().to_string()))
            }
            "csv-to-tsv" | "tsv-to-csv" => {
                let (in_d, out_d) = if mode == "csv-to-tsv" { (delim, b'\t') } else { (b'\t', delim) };
                let mut rdr = csv::ReaderBuilder::new().has_headers(false).delimiter(in_d).from_reader(raw.as_bytes());
                let mut wtr = csv::WriterBuilder::new().delimiter(out_d).from_writer(Vec::new());
                let mut count = 0usize;
                for rec in rdr.records() {
                    let record = rec.map_err(|e| ToolError::ParseError { message: e.to_string(), line: None, column: None })?;
                    wtr.write_record(&record).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                    count += 1;
                }
                let data = wtr.into_inner().map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                let text = String::from_utf8(data).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                Ok(ToolOutput::text_only(text).with_meta("rows", count.to_string()))
            }
            other => Err(ToolError::UnsupportedFormat(format!("unsupported csv-json mode `{other}`"))),
        }
    }
}

pub struct JsonQueryTool;

impl Tool for JsonQueryTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "json-query",
            name: "JSON Path & Flattener",
            category: ToolCategory::Data,
            description: "Query nested JSON with simple paths (`users[0].name`) or standard JSONPath filters, flatten it to dotted keys, or rebuild it from them.",
            keywords: &["json", "path", "query", "jq", "jsonpath", "flatten", "unflatten", "extract"],
            aliases: &[
                ToolAlias { id: "jsonpath", description: "Query JSON with a standard JSONPath expression", preset_params: &[("mode", "jsonpath")] },
                ToolAlias { id: "json-flatten", description: "Flatten nested JSON to dotted keys", preset_params: &[("mode", "flatten")] },
                ToolAlias { id: "json-unflatten", description: "Rebuild nested JSON from dotted keys", preset_params: &[("mode", "unflatten")] },
            ],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "{\n  \"project\": \"FerrisKit\",\n  \"users\": [\n    {\"name\": \"Alice\", \"role\": \"maintainer\"},\n    {\"name\": \"Bob\", \"role\": \"contributor\"}\n  ]\n}",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Operation", "Query by path, query with JSONPath, flatten, or unflatten", FieldKind::Select { options: vec!["query".into(), "jsonpath".into(), "flatten".into(), "unflatten".into()] }, false, Some("query")),
                FieldSpec::new("path", "Path", "Example: `users[0].name`, or with JSONPath `$.users[?@.role == 'maintainer'].name`", FieldKind::Text, false, Some("users[0].name")),
            ],
            outputs: vec![FieldSpec::new("text", "Query Result", "Extracted value or flattened JSON", FieldKind::Code { language: "json".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default();
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("JSON input is empty".into()));
        }
        let val = parse_json(raw)?;
        let mode = input.param("mode").unwrap_or("query").to_ascii_lowercase();
        if mode == "flatten" {
            let mut flat = Map::new();
            flatten_json(&val, String::new(), &mut flat);
            let out = serde_json::to_string_pretty(&Value::Object(flat.clone()))
                .map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            return Ok(ToolOutput::text_only(out).with_meta("flattened_keys", flat.len().to_string()));
        }

        let path = input.param("path").unwrap_or("").trim();
        if mode == "unflatten" {
            let out = serde_json::to_string_pretty(&unflatten_json(&val)?).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            return Ok(ToolOutput::text_only(out));
        }
        if mode == "jsonpath" {
            if path.len() > 1000 {
                return Err(ToolError::InvalidInput("the JSONPath expression is too long".into()));
            }
            let path = if path.starts_with('$') { path.to_string() } else { format!("$.{path}") };
            let found = val.query(&path).map_err(|e| ToolError::InvalidInput(format!("invalid JSONPath: {e}")))?;
            let out = serde_json::to_string_pretty(&found).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            return Ok(ToolOutput::text_only(out).with_meta("matches", found.len().to_string()));
        }
        let found = resolve_json_path(&val, path)?;
        let out = serde_json::to_string_pretty(found)
            .map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        Ok(ToolOutput::text_only(out).with_meta("path", path))
    }
}

fn flatten_json(val: &Value, prefix: String, out: &mut Map<String, Value>) {
    match val {
        Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                let next = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten_json(v, next, out);
            }
        }
        Value::Array(arr) if !arr.is_empty() => {
            for (i, v) in arr.iter().enumerate() {
                let next = format!("{prefix}[{i}]");
                flatten_json(v, next, out);
            }
        }
        other => {
            let key = if prefix.is_empty() { "$".into() } else { prefix };
            out.insert(key, other.clone());
        }
    }
}

/// Inverse of `flatten_json`.
fn unflatten_json(flat: &Value) -> Result<Value, ToolError> {
    let bad = |m: String| ToolError::InvalidInput(m);
    let map = flat.as_object().ok_or_else(|| bad("unflatten needs an object of dotted keys".into()))?;
    let mut root = Value::Null;
    for (path, value) in map {
        let mut cur = &mut root;
        let keys = path.replace('[', ".[");
        let keys = keys.strip_prefix('.').unwrap_or(&keys);
        if keys.split('.').count() > 100 {
            return Err(bad(format!("`{path}` is nested too deeply")));
        }
        for key in keys.split('.').filter(|k| *k != "$") {
            let clash = || bad(format!("`{path}` conflicts with another key"));
            if let Some(index) = key.strip_prefix('[').and_then(|k| k.strip_suffix(']')) {
                let index: usize = index.parse().map_err(|_| bad(format!("invalid array index in `{path}`")))?;
                if cur.is_null() {
                    *cur = Value::Array(Vec::new());
                }
                let list = cur.as_array_mut().ok_or_else(clash)?;
                // Flattened arrays list every index, so a far larger one is a mistake.
                if index > map.len() {
                    return Err(bad(format!("array index {index} in `{path}` is out of range")));
                }
                if list.len() <= index {
                    list.resize(index + 1, Value::Null);
                }
                cur = &mut list[index];
            } else {
                if cur.is_null() {
                    *cur = Value::Object(Map::new());
                }
                cur = cur.as_object_mut().ok_or_else(clash)?.entry(key).or_insert(Value::Null);
            }
        }
        if !cur.is_null() {
            return Err(bad(format!("`{path}` conflicts with another key")));
        }
        *cur = value.clone();
    }
    Ok(root)
}

fn resolve_json_path<'a>(root: &'a Value, path: &str) -> Result<&'a Value, ToolError> {
    let cleaned = path.trim().trim_start_matches('$').trim_start_matches('.');
    if cleaned.is_empty() {
        return Ok(root);
    }
    let mut cur = root;
    for part in cleaned.split('.') {
        if part.is_empty() {
            continue;
        }
        let mut rest = part;
        if let Some(bracket) = rest.find('[') {
            let key = &rest[..bracket];
            if !key.is_empty() {
                cur = cur.get(key).ok_or_else(|| ToolError::InvalidInput(format!("key `{key}` not found")))?;
            }
            rest = &rest[bracket..];
            while rest.starts_with('[') {
                let end = rest.find(']').ok_or_else(|| ToolError::InvalidInput(format!("unclosed `[` in `{part}`")))?;
                let idx_str = &rest[1..end];
                let idx: usize = idx_str.parse().map_err(|_| ToolError::InvalidInput(format!("invalid array index `{idx_str}`")))?;
                cur = cur.get(idx).ok_or_else(|| ToolError::InvalidInput(format!("array index {idx} out of bounds")))?;
                rest = &rest[end + 1..];
            }
        } else {
            cur = cur.get(rest).ok_or_else(|| ToolError::InvalidInput(format!("key `{rest}` not found")))?;
        }
    }
    Ok(cur)
}

pub struct JsonDiffTool;

impl Tool for JsonDiffTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "json-diff",
            name: "JSON Structural Diff",
            category: ToolCategory::Data,
            description: "Compare two JSON documents structurally by key path, highlighting added, removed, and modified fields.",
            keywords: &["json", "diff", "compare", "patch", "delta"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "{\n  \"version\": \"1.0\",\n  \"debug\": true,\n  \"port\": 8080\n}",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new(
                "right",
                "Modified JSON",
                "Second JSON document to compare against",
                FieldKind::Code { language: "json".into() },
                false,
                Some("{\n  \"version\": \"1.1\",\n  \"port\": 8080,\n  \"tls\": true\n}"),
            )],
            outputs: vec![FieldSpec::new("text", "Structural Diff", "JSON path differences", FieldKind::Code { language: "json".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let left_raw = input.text.as_deref().unwrap_or_default();
        let right_raw = input.secondary_text.as_deref().or_else(|| input.param("right")).unwrap_or_default();
        if left_raw.trim().is_empty() || right_raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("provide both original and modified JSON documents".into()));
        }
        let l = parse_json(left_raw)?;
        let r = parse_json(right_raw)?;
        let mut lf = Map::new();
        let mut rf = Map::new();
        flatten_json(&l, String::new(), &mut lf);
        flatten_json(&r, String::new(), &mut rf);

        let all_keys: BTreeSet<String> = lf.keys().chain(rf.keys()).cloned().collect();
        let mut changes = Vec::new();
        let (mut added, mut removed, mut modified) = (0usize, 0usize, 0usize);
        for k in all_keys {
            match (lf.get(&k), rf.get(&k)) {
                (None, Some(v)) => {
                    added += 1;
                    changes.push(serde_json::json!({ "path": k, "change": "added", "after": v }));
                }
                (Some(v), None) => {
                    removed += 1;
                    changes.push(serde_json::json!({ "path": k, "change": "removed", "before": v }));
                }
                (Some(a), Some(b)) if a != b => {
                    modified += 1;
                    changes.push(serde_json::json!({ "path": k, "change": "modified", "before": a, "after": b }));
                }
                _ => {}
            }
        }
        let out = if changes.is_empty() {
            "Documents are structurally identical.".to_string()
        } else {
            serde_json::to_string_pretty(&changes).map_err(|e| ToolError::ProcessingError(e.to_string()))?
        };
        Ok(ToolOutput::text_only(out)
            .with_meta("added", added.to_string())
            .with_meta("removed", removed.to_string())
            .with_meta("modified", modified.to_string()))
    }
}

pub struct XmlFormatTool;

impl Tool for XmlFormatTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "xml-format",
            name: "XML Formatter & Minifier",
            category: ToolCategory::Data,
            description: "Pretty-print, indent, or minify XML and SVG markup locally with tag nesting validation.",
            keywords: &["xml", "svg", "format", "pretty", "minify", "indent"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "<toolkit><name>FerrisKit</name><targets><target>wasm</target><target>cli</target></targets></toolkit>",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "Beautify or minify XML", FieldKind::Select { options: vec!["beautify".into(), "minify".into()] }, false, Some("beautify")),
                FieldSpec::new("indent", "Indent Spaces", "Spaces per indentation level", FieldKind::Select { options: vec!["2".into(), "4".into()] }, false, Some("2")),
            ],
            outputs: vec![FieldSpec::new("text", "Formatted XML", "Resulting XML markup", FieldKind::Code { language: "xml".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("XML input is empty".into()));
        }
        let mode = input.param("mode").unwrap_or("beautify");
        let indent_w = input.param_usize("indent", 2)?;

        let tokens = tokenize_xml(raw)?;
        if mode == "minify" {
            let minified: String = tokens.into_iter().map(|t| t.trim().to_string()).filter(|s| !s.is_empty()).collect();
            return Ok(ToolOutput::text_only(minified.clone()).with_meta("output_bytes", minified.len().to_string()));
        }

        let mut out = String::new();
        let mut depth = 0usize;
        let mut i = 0;
        while i < tokens.len() {
            let tok = tokens[i].trim();
            if tok.is_empty() {
                i += 1;
                continue;
            }
            if tok.starts_with("</") {
                depth = depth.saturating_sub(1);
                out.push_str(&" ".repeat(depth * indent_w));
                out.push_str(tok);
                out.push('\n');
            } else if tok.starts_with("<?") || tok.starts_with("<!") || tok.ends_with("/>") {
                out.push_str(&" ".repeat(depth * indent_w));
                out.push_str(tok);
                out.push('\n');
            } else if tok.starts_with('<') {
                // Keep `<tag>text</tag>` on one line when next is text + closing tag.
                if i + 2 < tokens.len() && !tokens[i + 1].trim().starts_with('<') && tokens[i + 2].trim().starts_with("</") {
                    out.push_str(&" ".repeat(depth * indent_w));
                    out.push_str(tok);
                    out.push_str(tokens[i + 1].trim());
                    out.push_str(tokens[i + 2].trim());
                    out.push('\n');
                    i += 3;
                    continue;
                }
                out.push_str(&" ".repeat(depth * indent_w));
                out.push_str(tok);
                out.push('\n');
                depth += 1;
            } else {
                out.push_str(&" ".repeat(depth * indent_w));
                out.push_str(tok);
                out.push('\n');
            }
            i += 1;
        }

        Ok(ToolOutput::text_only(out.trim_end().to_string()).with_meta("output_bytes", out.len().to_string()))
    }
}

fn tokenize_xml(s: &str) -> Result<Vec<String>, ToolError> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => {
                if !cur.trim().is_empty() {
                    tokens.push(cur.clone());
                }
                cur.clear();
                cur.push('<');
                in_tag = true;
            }
            '>' => {
                if !in_tag {
                    return Err(ToolError::ParseError { message: "unexpected `>` outside tag".into(), line: None, column: None });
                }
                cur.push('>');
                tokens.push(cur.clone());
                cur.clear();
                in_tag = false;
            }
            _ => cur.push(ch),
        }
    }
    if in_tag {
        return Err(ToolError::ParseError { message: "unclosed XML tag `<`".into(), line: None, column: None });
    }
    if !cur.trim().is_empty() {
        tokens.push(cur);
    }
    Ok(tokens)
}

pub struct Base64Tool;

impl Tool for Base64Tool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "base64",
            name: "Base64 Codec",
            category: ToolCategory::Data,
            description: "Encode and decode standard or URL-safe Base64 strings and binary files.",
            keywords: &["base64", "b64", "encode", "decode", "url-safe"],
            aliases: BASE64_ALIASES,
            supports_stdin: true,
            heavy_native: false,
            sample_input: "FerrisKit runs 100% locally in Rust!",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "Choose encode or decode", FieldKind::Select { options: vec!["encode".into(), "decode".into()] }, false, Some("encode")),
                FieldSpec::new("url_safe", "URL-Safe Alphabet", "Use `-` and `_` instead of `+` and `/`", FieldKind::Bool, false, Some("false")),
                FieldSpec::new("no_pad", "Omit Padding", "Omit trailing `=` padding characters when encoding", FieldKind::Bool, false, Some("false")),
            ],
            outputs: vec![FieldSpec::new("text", "Result", "Encoded or decoded text", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let mode = input.param("mode").unwrap_or("encode").to_ascii_lowercase();
        let url_safe = input.param_bool("url_safe", false);
        let no_pad = input.param_bool("no_pad", false);

        match mode.as_str() {
            "encode" => {
                let bytes: Vec<u8> = if let Some(file) = input.files.first() {
                    file.bytes.clone()
                } else {
                    input.text.unwrap_or_default().into_bytes()
                };
                let encoded = match (url_safe, no_pad) {
                    (false, false) => STANDARD.encode(&bytes),
                    (false, true) => STANDARD_NO_PAD.encode(&bytes),
                    (true, false) => URL_SAFE.encode(&bytes),
                    (true, true) => URL_SAFE_NO_PAD.encode(&bytes),
                };
                Ok(ToolOutput::text_only(encoded.clone())
                    .with_meta("mode", "encode")
                    .with_meta("input_bytes", bytes.len().to_string())
                    .with_meta("output_chars", encoded.len().to_string()))
            }
            "decode" => {
                let raw = input.text.unwrap_or_default();
                let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
                if compact.is_empty() {
                    return Ok(ToolOutput::text_only("").with_meta("mode", "decode").with_meta("output_bytes", "0"));
                }
                let decoded = if url_safe {
                    URL_SAFE.decode(&compact).or_else(|_| URL_SAFE_NO_PAD.decode(&compact))
                } else {
                    STANDARD.decode(&compact).or_else(|_| STANDARD_NO_PAD.decode(&compact))
                }
                .map_err(|e| ToolError::ParseError { message: format!("invalid Base64 input: {e}"), line: None, column: None })?;
                let byte_len = decoded.len();
                match String::from_utf8(decoded.clone()) {
                    Ok(utf8) => Ok(ToolOutput::text_only(utf8).with_meta("mode", "decode").with_meta("output_bytes", byte_len.to_string()).with_meta("utf8", "true")),
                    Err(_) => {
                        let hex_preview = hex::encode(&decoded);
                        Ok(ToolOutput::text_only(hex_preview)
                            .with_meta("mode", "decode")
                            .with_meta("output_bytes", byte_len.to_string())
                            .with_meta("utf8", "false")
                            .with_file(FilePayload { name: "decoded.bin".into(), mime: "application/octet-stream".into(), bytes: decoded }))
                    }
                }
            }
            other => Err(ToolError::InvalidInput(format!("unsupported base64 mode `{other}`"))),
        }
    }
}

pub struct UrlEncodeTool;

impl Tool for UrlEncodeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "url-encode",
            name: "URL Encoder & Parser",
            category: ToolCategory::Data,
            description: "Percent-encode, decode, or parse query parameters from URLs and URIs.",
            keywords: &["url", "uri", "percent", "encode", "decode", "query", "parse"],
            aliases: URL_ALIASES,
            supports_stdin: true,
            heavy_native: false,
            sample_input: "https://ferriskit.local/search?q=rust+wasm&lang=en&offline=true",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("mode", "Mode", "Encode, decode, or parse query string", FieldKind::Select { options: vec!["encode".into(), "decode".into(), "parse".into()] }, false, Some("encode"))],
            outputs: vec![FieldSpec::new("text", "Result", "URL-encoded, decoded, or parsed output", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let mode = input.param("mode").unwrap_or("encode").to_ascii_lowercase();
        let raw = input.text.unwrap_or_default();

        match mode.as_str() {
            "encode" => {
                let encoded = utf8_percent_encode(&raw, URL_ENCODE_SET).to_string();
                Ok(ToolOutput::text_only(encoded.clone())
                    .with_meta("mode", "encode")
                    .with_meta("output_chars", encoded.chars().count().to_string()))
            }
            "decode" => {
                validate_percent_escapes(&raw)?;
                let decoded = percent_decode_str(&raw)
                    .decode_utf8()
                    .map_err(|e| ToolError::ParseError { message: format!("decoded bytes are not valid UTF-8: {e}"), line: None, column: None })?
                    .into_owned();
                Ok(ToolOutput::text_only(decoded.clone()).with_meta("mode", "decode").with_meta("output_chars", decoded.chars().count().to_string()))
            }
            "parse" => {
                let query = raw.split_once('?').map(|(_, q)| q).unwrap_or(raw.as_str());
                let query = query.split_once('#').map(|(q, _)| q).unwrap_or(query);
                let mut map = Map::new();
                for pair in query.split('&').filter(|p| !p.is_empty()) {
                    let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                    let dk = percent_decode_str(&k.replace('+', " ")).decode_utf8_lossy().into_owned();
                    let dv = percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy().into_owned();
                    map.insert(dk, Value::String(dv));
                }
                let out = serde_json::to_string_pretty(&Value::Object(map.clone())).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                Ok(ToolOutput::text_only(out).with_meta("params", map.len().to_string()))
            }
            other => Err(ToolError::InvalidInput(format!("unsupported url-encode mode `{other}`"))),
        }
    }
}

pub(crate) fn parse_json(raw: &str) -> Result<Value, ToolError> {
    serde_json::from_str(raw).map_err(|e| ToolError::ParseError { message: e.to_string(), line: Some(e.line()), column: Some(e.column()) })
}

fn parse_yaml(raw: &str) -> Result<Value, ToolError> {
    serde_yaml::from_str(raw).map_err(|e| {
        let loc = e.location();
        ToolError::ParseError { message: e.to_string(), line: loc.as_ref().map(|l| l.line()), column: loc.as_ref().map(|l| l.column()) }
    })
}

fn parse_toml(raw: &str) -> Result<Value, ToolError> {
    let toml_val: toml::Value = toml::from_str(raw).map_err(|e| ToolError::ParseError { message: e.message().to_string(), line: None, column: None })?;
    serde_json::to_value(toml_val).map_err(|e| ToolError::ProcessingError(format!("TOML conversion failed: {e}")))
}

fn auto_parse(raw: &str) -> Result<(&'static str, Value), ToolError> {
    let trimmed = raw.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(v) = parse_json(raw) {
            return Ok(("json", v));
        }
    }
    if let Ok(v) = parse_json(raw) {
        return Ok(("json", v));
    }
    if raw.contains('=') {
        if let Ok(v) = parse_toml(raw) {
            return Ok(("toml", v));
        }
    }
    parse_yaml(raw).map(|v| ("yaml", v))
}

fn sort_json_value(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> = map.into_iter().map(|(k, v)| (k, sort_json_value(v))).collect();
            let mut out = Map::new();
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sort_json_value).collect()),
        other => other,
    }
}

fn format_json(value: &Value, indent: usize, minify: bool) -> Result<String, ToolError> {
    if minify {
        return serde_json::to_string(value).map_err(|e| ToolError::ProcessingError(e.to_string()));
    }
    let indent_bytes = if indent == 4 { b"    ".as_slice() } else { b"  ".as_slice() };
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent_bytes);
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    value.serialize(&mut ser).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
    String::from_utf8(buf).map_err(|e| ToolError::ProcessingError(e.to_string()))
}

fn contains_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(arr) => arr.iter().any(contains_null),
        Value::Object(map) => map.values().any(contains_null),
        _ => false,
    }
}

fn format_toml(value: &Value) -> Result<String, ToolError> {
    if !value.is_object() {
        return Err(ToolError::UnsupportedFormat("TOML requires a top-level object/table".into()));
    }
    if contains_null(value) {
        return Err(ToolError::UnsupportedFormat("TOML does not support `null` values".into()));
    }
    toml::to_string_pretty(value).map_err(|e| ToolError::ProcessingError(e.to_string()))
}

#[derive(Default)]
struct DocMetrics {
    depth: usize,
    keys: usize,
    objects: usize,
    arrays: usize,
}

fn compute_metrics(value: &Value) -> DocMetrics {
    fn walk(v: &Value, current_depth: usize, m: &mut DocMetrics) {
        if current_depth > m.depth {
            m.depth = current_depth;
        }
        match v {
            Value::Object(map) => {
                m.objects += 1;
                m.keys += map.len();
                for child in map.values() {
                    walk(child, current_depth + 1, m);
                }
            }
            Value::Array(arr) => {
                m.arrays += 1;
                for child in arr {
                    walk(child, current_depth + 1, m);
                }
            }
            _ => {}
        }
    }
    let mut m = DocMetrics::default();
    walk(value, 1, &mut m);
    m
}

fn validate_percent_escapes(s: &str) -> Result<(), ToolError> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() || !bytes[i + 1].is_ascii_hexdigit() || !bytes[i + 2].is_ascii_hexdigit() {
                return Err(ToolError::ParseError { message: format!("malformed percent-escape sequence at byte offset {i}"), line: None, column: Some(i + 1) });
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_convert_and_csv_and_query_and_xml() {
        let conv = DataConvertTool;
        let yaml = conv.execute(ToolInput::from_text(r#"{"b":2,"a":1}"#).with_param("to", "yaml").with_param("sort_keys", "true")).unwrap();
        assert!(yaml.text.unwrap().starts_with("a: 1"));

        let csv_t = CsvJsonTool;
        let j = csv_t.execute(ToolInput::from_text("k,v\na,1\nb,2")).unwrap();
        assert!(j.text.as_deref().unwrap().contains("\"k\": \"a\""));
        let back = csv_t.execute(ToolInput::from_text(j.text.unwrap()).with_param("mode", "json-to-csv")).unwrap();
        assert!(back.text.unwrap().contains("k,v"));

        let q = JsonQueryTool;
        let val = q.execute(ToolInput::from_text(r#"{"a":{"b":[10,20]}}"#).with_param("path", "a.b[1]")).unwrap();
        assert_eq!(val.text.as_deref(), Some("20"));

        let diff = JsonDiffTool;
        let d = diff.execute(ToolInput::from_text(r#"{"a":1}"#).with_secondary_text(r#"{"a":2,"b":3}"#)).unwrap();
        assert_eq!(d.metadata.get("added").map(String::as_str), Some("1"));
        assert_eq!(d.metadata.get("modified").map(String::as_str), Some("1"));

        let xml = XmlFormatTool;
        let x = xml.execute(ToolInput::from_text("<a><b>1</b></a>")).unwrap();
        assert!(x.text.unwrap().contains("  <b>1</b>"));
    }

    #[test]
    fn data_edge_cases() {
        assert!(DataConvertTool.execute(ToolInput::from_text("  ")).is_err());
        assert!(Base64Tool.execute(ToolInput::from_text("%%%").with_param("mode", "decode")).is_err());
        assert!(UrlEncodeTool.execute(ToolInput::from_text("bad%2").with_param("mode", "decode")).is_err());
        assert!(XmlFormatTool.execute(ToolInput::from_text("<unclosed")).is_err());
    }
}
