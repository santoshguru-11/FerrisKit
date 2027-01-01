use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolCategory, ToolError, ToolInput,
    ToolMetadata, ToolOutput, ToolSchema,
};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// RFC 3986 unreserved characters (`-`, `_`, `.`, `~`) remain unescaped during URL encoding.
const URL_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const DATA_ALIASES: &[ToolAlias] = &[
    ToolAlias {
        id: "json-to-yaml",
        description: "Convert JSON input to formatted YAML",
        preset_params: &[("from", "json"), ("to", "yaml")],
    },
    ToolAlias {
        id: "yaml-to-json",
        description: "Convert YAML input to formatted JSON",
        preset_params: &[("from", "yaml"), ("to", "json")],
    },
    ToolAlias {
        id: "json-to-toml",
        description: "Convert JSON object input to TOML",
        preset_params: &[("from", "json"), ("to", "toml")],
    },
    ToolAlias {
        id: "toml-to-json",
        description: "Convert TOML input to formatted JSON",
        preset_params: &[("from", "toml"), ("to", "json")],
    },
    ToolAlias {
        id: "yaml-to-toml",
        description: "Convert YAML mapping input to TOML",
        preset_params: &[("from", "yaml"), ("to", "toml")],
    },
    ToolAlias {
        id: "toml-to-yaml",
        description: "Convert TOML input to YAML",
        preset_params: &[("from", "toml"), ("to", "yaml")],
    },
    ToolAlias {
        id: "json-format",
        description: "Validate, beautify, or minify JSON",
        preset_params: &[("from", "json"), ("to", "json")],
    },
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
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new(
                    "from",
                    "Input Format",
                    "Source format (auto, json, yaml, toml)",
                    FieldKind::Select {
                        options: vec!["auto".into(), "json".into(), "yaml".into(), "toml".into()],
                    },
                    false,
                    Some("auto"),
                ),
                FieldSpec::new(
                    "to",
                    "Target Format",
                    "Output format (json, yaml, toml)",
                    FieldKind::Select {
                        options: vec!["json".into(), "yaml".into(), "toml".into()],
                    },
                    false,
                    Some("yaml"),
                ),
                FieldSpec::new(
                    "indent",
                    "Indent Spaces",
                    "Indentation width for JSON output (2 or 4)",
                    FieldKind::Select {
                        options: vec!["2".into(), "4".into()],
                    },
                    false,
                    Some("2"),
                ),
                FieldSpec::new(
                    "minify",
                    "Minify JSON",
                    "Emit compact single-line JSON output",
                    FieldKind::Bool,
                    false,
                    Some("false"),
                ),
                FieldSpec::new(
                    "sort_keys",
                    "Sort Keys",
                    "Recursively sort object keys alphabetically",
                    FieldKind::Bool,
                    false,
                    Some("false"),
                ),
            ],
            outputs: vec![FieldSpec::new(
                "text",
                "Converted Output",
                "Formatted output payload",
                FieldKind::Code {
                    language: "yaml".into(),
                },
                true,
                None,
            )],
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
            return Err(ToolError::InvalidInput(
                "indent must be either 2 or 4 spaces".into(),
            ));
        }
        let minify = input.param_bool("minify", false);
        let sort_keys = input.param_bool("sort_keys", false);

        let (detected_from, mut value) = match from.as_str() {
            "json" => ("json", parse_json(raw)?),
            "yaml" | "yml" => ("yaml", parse_yaml(raw)?),
            "toml" => ("toml", parse_toml(raw)?),
            "auto" => auto_parse(raw)?,
            other => {
                return Err(ToolError::UnsupportedFormat(format!(
                    "unsupported input format `{other}` (expected auto, json, yaml, or toml)"
                )))
            }
        };

        if sort_keys {
            value = sort_json_value(value);
        }

        let metrics = compute_metrics(&value);

        let formatted = match to.as_str() {
            "json" => format_json(&value, indent, minify)?,
            "yaml" | "yml" => serde_yaml::to_string(&value)
                .map_err(|e| ToolError::ProcessingError(format!("YAML serialization failed: {e}")))?,
            "toml" => format_toml(&value)?,
            other => {
                return Err(ToolError::UnsupportedFormat(format!(
                    "unsupported target format `{other}` (expected json, yaml, or toml)"
                )))
            }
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

fn parse_json(raw: &str) -> Result<Value, ToolError> {
    serde_json::from_str(raw).map_err(|e| ToolError::ParseError {
        message: e.to_string(),
        line: Some(e.line()),
        column: Some(e.column()),
    })
}

fn parse_yaml(raw: &str) -> Result<Value, ToolError> {
    serde_yaml::from_str(raw).map_err(|e| {
        let loc = e.location();
        ToolError::ParseError {
            message: e.to_string(),
            line: loc.as_ref().map(|l| l.line()),
            column: loc.as_ref().map(|l| l.column()),
        }
    })
}

fn parse_toml(raw: &str) -> Result<Value, ToolError> {
    let toml_val: toml::Value = toml::from_str(raw).map_err(|e| ToolError::ParseError {
        message: e.message().to_string(),
        line: None,
        column: None,
    })?;
    serde_json::to_value(toml_val)
        .map_err(|e| ToolError::ProcessingError(format!("TOML conversion failed: {e}")))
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
            let sorted: BTreeMap<String, Value> = map
                .into_iter()
                .map(|(k, v)| (k, sort_json_value(v)))
                .collect();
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
        return serde_json::to_string(value)
            .map_err(|e| ToolError::ProcessingError(format!("JSON serialization failed: {e}")));
    }
    let indent_bytes = if indent == 4 { b"    ".as_slice() } else { b"  ".as_slice() };
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent_bytes);
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    value
        .serialize(&mut ser)
        .map_err(|e| ToolError::ProcessingError(format!("JSON serialization failed: {e}")))?;
    String::from_utf8(buf)
        .map_err(|e| ToolError::ProcessingError(format!("UTF-8 encoding failed: {e}")))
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
        return Err(ToolError::UnsupportedFormat(
            "TOML requires a top-level object/table (arrays and scalar roots cannot be serialized directly to TOML)".into(),
        ));
    }
    if contains_null(value) {
        return Err(ToolError::UnsupportedFormat(
            "TOML does not support `null` values; remove or replace null fields before converting to TOML".into(),
        ));
    }
    toml::to_string_pretty(value)
        .map_err(|e| ToolError::ProcessingError(format!("TOML serialization failed: {e}")))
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

pub struct Base64Tool;

impl Tool for Base64Tool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "base64",
            name: "Base64 Codec",
            category: ToolCategory::Data,
            description: "Encode and decode standard or URL-safe Base64 strings and binary files.",
            keywords: &["base64", "b64", "encode", "decode", "url-safe"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new(
                    "mode",
                    "Mode",
                    "Choose encode or decode",
                    FieldKind::Select {
                        options: vec!["encode".into(), "decode".into()],
                    },
                    false,
                    Some("encode"),
                ),
                FieldSpec::new(
                    "url_safe",
                    "URL-Safe Alphabet",
                    "Use `-` and `_` instead of `+` and `/`",
                    FieldKind::Bool,
                    false,
                    Some("false"),
                ),
                FieldSpec::new(
                    "no_pad",
                    "Omit Padding",
                    "Omit trailing `=` padding characters when encoding",
                    FieldKind::Bool,
                    false,
                    Some("false"),
                ),
            ],
            outputs: vec![FieldSpec::new(
                "text",
                "Result",
                "Encoded or decoded text",
                FieldKind::MultilineText,
                true,
                None,
            )],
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
                    return Ok(ToolOutput::text_only("")
                        .with_meta("mode", "decode")
                        .with_meta("output_bytes", "0"));
                }

                let decoded = if url_safe {
                    URL_SAFE
                        .decode(&compact)
                        .or_else(|_| URL_SAFE_NO_PAD.decode(&compact))
                } else {
                    STANDARD
                        .decode(&compact)
                        .or_else(|_| STANDARD_NO_PAD.decode(&compact))
                }
                .map_err(|e| ToolError::ParseError {
                    message: format!("invalid Base64 input: {e}"),
                    line: None,
                    column: None,
                })?;

                let byte_len = decoded.len();
                match String::from_utf8(decoded.clone()) {
                    Ok(utf8) => Ok(ToolOutput::text_only(utf8)
                        .with_meta("mode", "decode")
                        .with_meta("output_bytes", byte_len.to_string())
                        .with_meta("utf8", "true")),
                    Err(_) => {
                        let hex_preview = hex::encode(&decoded);
                        let mut out = ToolOutput::text_only(hex_preview)
                            .with_meta("mode", "decode")
                            .with_meta("output_bytes", byte_len.to_string())
                            .with_meta("utf8", "false");
                        out.files.push(FilePayload {
                            name: "decoded.bin".into(),
                            mime: "application/octet-stream".into(),
                            bytes: decoded,
                        });
                        Ok(out)
                    }
                }
            }
            other => Err(ToolError::InvalidInput(format!(
                "unsupported base64 mode `{other}` (expected encode or decode)"
            ))),
        }
    }
}

pub struct UrlEncodeTool;

impl Tool for UrlEncodeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "url-encode",
            name: "URL Encoder",
            category: ToolCategory::Data,
            description: "Percent-encode and decode query parameters, paths, and full URL strings.",
            keywords: &["url", "uri", "percent", "encode", "decode", "query"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new(
                "mode",
                "Mode",
                "Choose encode or decode",
                FieldKind::Select {
                    options: vec!["encode".into(), "decode".into()],
                },
                false,
                Some("encode"),
            )],
            outputs: vec![FieldSpec::new(
                "text",
                "Result",
                "URL-encoded or decoded text",
                FieldKind::MultilineText,
                true,
                None,
            )],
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
                    .with_meta("input_chars", raw.chars().count().to_string())
                    .with_meta("output_chars", encoded.chars().count().to_string()))
            }
            "decode" => {
                validate_percent_escapes(&raw)?;
                let decoded = percent_decode_str(&raw)
                    .decode_utf8()
                    .map_err(|e| ToolError::ParseError {
                        message: format!("decoded bytes are not valid UTF-8: {e}"),
                        line: None,
                        column: None,
                    })?
                    .into_owned();
                Ok(ToolOutput::text_only(decoded.clone())
                    .with_meta("mode", "decode")
                    .with_meta("output_chars", decoded.chars().count().to_string()))
            }
            other => Err(ToolError::InvalidInput(format!(
                "unsupported url-encode mode `{other}` (expected encode or decode)"
            ))),
        }
    }
}

fn validate_percent_escapes(s: &str) -> Result<(), ToolError> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len()
                || !bytes[i + 1].is_ascii_hexdigit()
                || !bytes[i + 2].is_ascii_hexdigit()
            {
                return Err(ToolError::ParseError {
                    message: format!("malformed percent-escape sequence at byte offset {i}"),
                    line: None,
                    column: Some(i + 1),
                });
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
    fn data_convert_json_yaml_toml_roundtrip() {
        let tool = DataConvertTool;
        let json = r#"{"b": 2, "a": "hello", "nested": {"ok": true}}"#;

        let yaml_out = tool
            .execute(
                ToolInput::from_text(json)
                    .with_param("from", "json")
                    .with_param("to", "yaml")
                    .with_param("sort_keys", "true"),
            )
            .expect("json->yaml");
        let yaml_text = yaml_out.text.unwrap();
        assert!(yaml_text.find("a:").unwrap() < yaml_text.find("b:").unwrap());

        let toml_out = tool
            .execute(
                ToolInput::from_text(&yaml_text)
                    .with_param("from", "yaml")
                    .with_param("to", "toml"),
            )
            .expect("yaml->toml");
        let toml_text = toml_out.text.unwrap();
        assert!(toml_text.contains("a = \"hello\""));
        assert!(toml_text.contains("[nested]"));

        let json_back = tool
            .execute(
                ToolInput::from_text(&toml_text)
                    .with_param("from", "toml")
                    .with_param("to", "json")
                    .with_param("minify", "true"),
            )
            .expect("toml->json");
        let parsed: Value = serde_json::from_str(&json_back.text.unwrap()).unwrap();
        assert_eq!(parsed["b"], 2);
        assert_eq!(parsed["nested"]["ok"], true);
    }

    #[test]
    fn data_convert_rejects_empty_and_malformed_inputs() {
        let tool = DataConvertTool;
        assert!(matches!(
            tool.execute(ToolInput::from_text("   \n  ")),
            Err(ToolError::InvalidInput(_))
        ));
        assert!(matches!(
            tool.execute(
                ToolInput::from_text("{not valid json")
                    .with_param("from", "json")
                    .with_param("to", "yaml")
            ),
            Err(ToolError::ParseError { line: Some(1), .. })
        ));
        assert!(matches!(
            tool.execute(
                ToolInput::from_text(r#"{"x": null}"#)
                    .with_param("from", "json")
                    .with_param("to", "toml")
            ),
            Err(ToolError::UnsupportedFormat(_))
        ));
        assert!(matches!(
            tool.execute(
                ToolInput::from_text("[1, 2, 3]")
                    .with_param("from", "json")
                    .with_param("to", "toml")
            ),
            Err(ToolError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn base64_encode_decode_and_edge_cases() {
        let tool = Base64Tool;
        let enc = tool
            .execute(ToolInput::from_text("FerrisKit 🦀").with_param("mode", "encode"))
            .unwrap();
        let dec = tool
            .execute(ToolInput::from_text(enc.text.unwrap()).with_param("mode", "decode"))
            .unwrap();
        assert_eq!(dec.text.unwrap(), "FerrisKit 🦀");

        // Empty payload
        let empty = tool
            .execute(ToolInput::from_text("").with_param("mode", "decode"))
            .unwrap();
        assert_eq!(empty.text.unwrap(), "");

        // Malformed Base64
        assert!(matches!(
            tool.execute(ToolInput::from_text("%%%not_base64%%%").with_param("mode", "decode")),
            Err(ToolError::ParseError { .. })
        ));
    }

    #[test]
    fn url_encode_decode_and_edge_cases() {
        let tool = UrlEncodeTool;
        let enc = tool
            .execute(ToolInput::from_text("hello world & rust=100%").with_param("mode", "encode"))
            .unwrap();
        assert_eq!(enc.text.as_deref(), Some("hello%20world%20%26%20rust%3D100%25"));

        let dec = tool
            .execute(ToolInput::from_text(enc.text.unwrap()).with_param("mode", "decode"))
            .unwrap();
        assert_eq!(dec.text.as_deref(), Some("hello world & rust=100%"));

        // Malformed percent escape
        assert!(matches!(
            tool.execute(ToolInput::from_text("bad%2").with_param("mode", "decode")),
            Err(ToolError::ParseError { .. })
        ));
        // Invalid UTF-8 bytes
        assert!(matches!(
            tool.execute(ToolInput::from_text("%FF%FE").with_param("mode", "decode")),
            Err(ToolError::ParseError { .. })
        ));
    }
}
