use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use crate::tools::data::parse_json;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, Ipv6Addr};
use uuid::Uuid;

const CONFIG_DIFF_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "yaml-diff", description: "Compare two YAML documents structurally", preset_params: &[("left_format", "yaml"), ("right_format", "yaml")] },
    ToolAlias { id: "toml-diff", description: "Compare two TOML documents structurally", preset_params: &[("left_format", "toml"), ("right_format", "toml")] },
];

pub struct JsonSchemaTool;

impl Tool for JsonSchemaTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "json-schema",
            name: "JSON Schema Validator",
            category: ToolCategory::Data,
            description: "Validate JSON payloads against JSON Schema (Draft-07 / 2020-12: type, required, properties, pattern, bounds, enum, formats, $ref, combinators).",
            keywords: &["json", "schema", "validate", "draft7", "2020-12", "contract", "api"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "{\n  \"id\": \"550e8400-e29b-41d4-a716-446655440000\",\n  \"email\": \"alice@ferriskit.dev\",\n  \"age\": 29,\n  \"roles\": [\"admin\", \"maintainer\"]\n}",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new(
                "schema",
                "JSON Schema",
                "JSON Schema definition to validate the input payload against",
                FieldKind::Code { language: "json".into() },
                true,
                Some("{\n  \"type\": \"object\",\n  \"required\": [\"id\", \"email\", \"age\"],\n  \"properties\": {\n    \"id\": { \"type\": \"string\", \"format\": \"uuid\" },\n    \"email\": { \"type\": \"string\", \"format\": \"email\" },\n    \"age\": { \"type\": \"integer\", \"minimum\": 18, \"maximum\": 120 },\n    \"roles\": { \"type\": \"array\", \"items\": { \"type\": \"string\" }, \"minItems\": 1, \"uniqueItems\": true }\n  },\n  \"additionalProperties\": false\n}"),
            )],
            outputs: vec![FieldSpec::new("text", "Validation Report", "Pass/fail status with JSON Pointer error paths", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let data_raw = input.text.as_deref().unwrap_or_default();
        let schema_raw = input.param("schema").unwrap_or("");
        if data_raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("JSON data input is empty".into()));
        }
        if schema_raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("JSON Schema cannot be empty".into()));
        }
        let instance = parse_json(data_raw)?;
        let root_schema = parse_json(schema_raw)?;
        let mut errors = Vec::new();
        validate_schema(&root_schema, &root_schema, &instance, "#", &mut errors);

        if errors.is_empty() {
            Ok(ToolOutput::text_only("✓ VALID — JSON payload satisfies all schema constraints.")
                .with_meta("valid", "true")
                .with_meta("errors", "0"))
        } else {
            let body = format!(
                "✗ INVALID — Found {} validation error(s):\n\n{}",
                errors.len(),
                errors.iter().enumerate().map(|(i, e)| format!("{}. {e}", i + 1)).collect::<Vec<_>>().join("\n")
            );
            Ok(ToolOutput::text_only(body)
                .with_meta("valid", "false")
                .with_meta("errors", errors.len().to_string()))
        }
    }
}

fn validate_schema(root: &Value, schema: &Value, val: &Value, path: &str, errors: &mut Vec<String>) {
    if let Some(b) = schema.as_bool() {
        if !b {
            errors.push(format!("{path}: disallowed by `false` schema"));
        }
        return;
    }
    let Some(obj) = schema.as_object() else { return; };

    // Resolve internal $ref (`#/definitions/...` or `#/$defs/...`)
    if let Some(ref_str) = obj.get("$ref").and_then(Value::as_str) {
        if let Some(target) = resolve_json_pointer(root, ref_str) {
            validate_schema(root, target, val, path, errors);
        } else {
            errors.push(format!("{path}: unresolved $ref `{ref_str}`"));
        }
    }

    // type check
    if let Some(t) = obj.get("type") {
        let allowed: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(arr) => arr.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if !allowed.is_empty() && !allowed.iter().any(|ty| matches_json_type(val, ty)) {
            errors.push(format!("{path}: expected type {}, got {}", allowed.join(" | "), json_type_name(val)));
            return;
        }
    }

    // const & enum
    if let Some(c) = obj.get("const") {
        if val != c {
            errors.push(format!("{path}: expected constant value {c}"));
        }
    }
    if let Some(en) = obj.get("enum").and_then(Value::as_array) {
        if !en.iter().any(|e| e == val) {
            errors.push(format!("{path}: value {val} is not one of allowed enum values"));
        }
    }

    // String constraints
    if let Some(s) = val.as_str() {
        let char_len = s.chars().count();
        if let Some(min) = obj.get("minLength").and_then(Value::as_u64) {
            if (char_len as u64) < min {
                errors.push(format!("{path}: string length {char_len} < minLength {min}"));
            }
        }
        if let Some(max) = obj.get("maxLength").and_then(Value::as_u64) {
            if (char_len as u64) > max {
                errors.push(format!("{path}: string length {char_len} > maxLength {max}"));
            }
        }
        if let Some(pat) = obj.get("pattern").and_then(Value::as_str) {
            match Regex::new(pat) {
                Ok(re) if !re.is_match(s) => errors.push(format!("{path}: string does not match pattern `{pat}`")),
                Err(e) => errors.push(format!("{path}: invalid schema regex `{pat}`: {e}")),
                _ => {}
            }
        }
        if let Some(fmt) = obj.get("format").and_then(Value::as_str) {
            if !check_string_format(s, fmt) {
                errors.push(format!("{path}: string `{s}` does not match format `{fmt}`"));
            }
        }
    }

    // Numeric constraints
    if let Some(n) = val.as_f64() {
        if let Some(min) = obj.get("minimum").and_then(Value::as_f64) {
            if n < min {
                errors.push(format!("{path}: value {n} < minimum {min}"));
            }
        }
        if let Some(max) = obj.get("maximum").and_then(Value::as_f64) {
            if n > max {
                errors.push(format!("{path}: value {n} > maximum {max}"));
            }
        }
        if let Some(ex_min) = obj.get("exclusiveMinimum").and_then(Value::as_f64) {
            if n <= ex_min {
                errors.push(format!("{path}: value {n} <= exclusiveMinimum {ex_min}"));
            }
        }
        if let Some(ex_max) = obj.get("exclusiveMaximum").and_then(Value::as_f64) {
            if n >= ex_max {
                errors.push(format!("{path}: value {n} >= exclusiveMaximum {ex_max}"));
            }
        }
        if let Some(mult) = obj.get("multipleOf").and_then(Value::as_f64) {
            if mult > 0.0 && ((n / mult) - (n / mult).round()).abs() > 1e-9 {
                errors.push(format!("{path}: value {n} is not a multiple of {mult}"));
            }
        }
    }

    // Object constraints
    if let Some(map) = val.as_object() {
        if let Some(req) = obj.get("required").and_then(Value::as_array) {
            for r in req.iter().filter_map(Value::as_str) {
                if !map.contains_key(r) {
                    errors.push(format!("{path}: missing required property `{r}`"));
                }
            }
        }
        let props = obj.get("properties").and_then(Value::as_object);
        if let Some(props) = props {
            for (k, sub_schema) in props {
                if let Some(child) = map.get(k) {
                    validate_schema(root, sub_schema, child, &format!("{path}/{k}"), errors);
                }
            }
        }
        if let Some(add_prop) = obj.get("additionalProperties") {
            for (k, child) in map {
                let is_defined = props.is_some_and(|p| p.contains_key(k));
                if !is_defined {
                    if add_prop == &Value::Bool(false) {
                        errors.push(format!("{path}/{k}: additional property `{k}` is not allowed"));
                    } else if add_prop.is_object() {
                        validate_schema(root, add_prop, child, &format!("{path}/{k}"), errors);
                    }
                }
            }
        }
    }

    // Array constraints
    if let Some(arr) = val.as_array() {
        if let Some(min) = obj.get("minItems").and_then(Value::as_u64) {
            if (arr.len() as u64) < min {
                errors.push(format!("{path}: array length {} < minItems {min}", arr.len()));
            }
        }
        if let Some(max) = obj.get("maxItems").and_then(Value::as_u64) {
            if (arr.len() as u64) > max {
                errors.push(format!("{path}: array length {} > maxItems {max}", arr.len()));
            }
        }
        if obj.get("uniqueItems").and_then(Value::as_bool) == Some(true) {
            let mut seen = BTreeSet::new();
            for item in arr {
                let key = item.to_string();
                if !seen.insert(key) {
                    errors.push(format!("{path}: duplicate array item {item} violates uniqueItems"));
                    break;
                }
            }
        }
        if let Some(item_schema) = obj.get("items") {
            for (i, item) in arr.iter().enumerate() {
                validate_schema(root, item_schema, item, &format!("{path}/{i}"), errors);
            }
        }
    }

    // Combinators: allOf, anyOf, oneOf, not
    if let Some(all_of) = obj.get("allOf").and_then(Value::as_array) {
        for sub in all_of {
            validate_schema(root, sub, val, path, errors);
        }
    }
    if let Some(any_of) = obj.get("anyOf").and_then(Value::as_array) {
        let matched = any_of.iter().any(|sub| {
            let mut sub_errs = Vec::new();
            validate_schema(root, sub, val, path, &mut sub_errs);
            sub_errs.is_empty()
        });
        if !matched {
            errors.push(format!("{path}: value did not satisfy any schema in `anyOf`"));
        }
    }
    if let Some(one_of) = obj.get("oneOf").and_then(Value::as_array) {
        let count = one_of.iter().filter(|sub| {
            let mut sub_errs = Vec::new();
            validate_schema(root, sub, val, path, &mut sub_errs);
            sub_errs.is_empty()
        }).count();
        if count != 1 {
            errors.push(format!("{path}: value matched {count} schemas in `oneOf` (expected exactly 1)"));
        }
    }
    if let Some(not_schema) = obj.get("not") {
        let mut sub_errs = Vec::new();
        validate_schema(root, not_schema, val, path, &mut sub_errs);
        if sub_errs.is_empty() {
            errors.push(format!("{path}: value must NOT match `not` schema"));
        }
    }
}

fn resolve_json_pointer<'a>(root: &'a Value, ptr: &str) -> Option<&'a Value> {
    let stripped = ptr.strip_prefix("#/")?;
    let mut cur = root;
    for seg in stripped.split('/') {
        let key = seg.replace("~1", "/").replace("~0", "~");
        cur = cur.get(&key)?;
    }
    Some(cur)
}

fn matches_json_type(val: &Value, expected: &str) -> bool {
    match expected {
        "null" => val.is_null(),
        "boolean" => val.is_boolean(),
        "string" => val.is_string(),
        "array" => val.is_array(),
        "object" => val.is_object(),
        "number" => val.is_number(),
        "integer" => val.as_i64().is_some() || val.as_u64().is_some() || val.as_f64().is_some_and(|f| f.fract() == 0.0),
        _ => true,
    }
}

fn json_type_name(val: &Value) -> &'static str {
    match val {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn check_string_format(s: &str, fmt: &str) -> bool {
    match fmt {
        "uuid" => Uuid::parse_str(s).is_ok(),
        "ipv4" => s.parse::<Ipv4Addr>().is_ok(),
        "ipv6" => s.parse::<Ipv6Addr>().is_ok(),
        "email" => Regex::new(r"^[^@\s]+@[^@\s]+\.[^@\s]+$").unwrap().is_match(s),
        "uri" | "url" => s.starts_with("http://") || s.starts_with("https://"),
        "date" => Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(s),
        "date-time" => Regex::new(r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}").unwrap().is_match(s),
        _ => true,
    }
}

pub struct ConfigDiffTool;

impl Tool for ConfigDiffTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "config-diff",
            name: "TOML / YAML Structural Diff",
            category: ToolCategory::Data,
            description: "Compare any two TOML, YAML, or JSON config files structurally by key path — even across different formats.",
            keywords: &["toml", "yaml", "diff", "config", "compare", "delta"],
            aliases: CONFIG_DIFF_ALIASES,
            supports_stdin: true,
            heavy_native: false,
            sample_input: "[server]\nhost = \"127.0.0.1\"\nport = 8080\ntls = false\n",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("left_format", "Original Format", "auto, toml, yaml, or json", FieldKind::Select { options: vec!["auto".into(), "toml".into(), "yaml".into(), "json".into()] }, false, Some("auto")),
                FieldSpec::new("right_format", "Modified Format", "auto, toml, yaml, or json", FieldKind::Select { options: vec!["auto".into(), "toml".into(), "yaml".into(), "json".into()] }, false, Some("auto")),
                FieldSpec::new("right", "Modified Config (TOML / YAML / JSON)", "Second config document to compare against", FieldKind::Code { language: "yaml".into() }, true, Some("server:\n  host: 0.0.0.0\n  port: 8080\n  tls: true\n  workers: 4\n")),
            ],
            outputs: vec![FieldSpec::new("text", "Structural Diff", "Added, removed, and modified keys", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let left_raw = input.text.as_deref().unwrap_or_default();
        let right_raw = input.secondary_text.as_deref().or_else(|| input.param("right")).unwrap_or_default();
        if left_raw.trim().is_empty() || right_raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("provide both original and modified TOML/YAML/JSON documents".into()));
        }
        let lf_mode = input.param("left_format").unwrap_or("auto");
        let rf_mode = input.param("right_format").unwrap_or("auto");
        let (l_fmt, l_val) = parse_any_config(left_raw, lf_mode)?;
        let (r_fmt, r_val) = parse_any_config(right_raw, rf_mode)?;

        let mut lf = Map::new();
        let mut rf = Map::new();
        flatten_val(&l_val, String::new(), &mut lf);
        flatten_val(&r_val, String::new(), &mut rf);

        let keys: BTreeSet<String> = lf.keys().chain(rf.keys()).cloned().collect();
        let mut lines = Vec::new();
        let (mut added, mut removed, mut modified) = (0usize, 0usize, 0usize);
        for k in keys {
            match (lf.get(&k), rf.get(&k)) {
                (None, Some(v)) => { added += 1; lines.push(format!("+ {k} = {v}")); }
                (Some(v), None) => { removed += 1; lines.push(format!("- {k} = {v}")); }
                (Some(a), Some(b)) if a != b => { modified += 1; lines.push(format!("~ {k}: {a} -> {b}")); }
                _ => {}
            }
        }
        let body = if lines.is_empty() {
            format!("Configs are structurally identical ({l_fmt} == {r_fmt}).")
        } else {
            format!("Compared {l_fmt} vs {r_fmt} (+{added} added, -{removed} removed, ~{modified} modified):\n\n{}", lines.join("\n"))
        };
        Ok(ToolOutput::text_only(body)
            .with_meta("left_format", l_fmt)
            .with_meta("right_format", r_fmt)
            .with_meta("added", added.to_string())
            .with_meta("removed", removed.to_string())
            .with_meta("modified", modified.to_string()))
    }
}

fn parse_any_config(raw: &str, mode: &str) -> Result<(&'static str, Value), ToolError> {
    let try_toml = |s: &str| -> Result<Value, ToolError> {
        let tv: toml::Value = toml::from_str(s).map_err(|e| ToolError::ParseError { message: e.message().to_string(), line: None, column: None })?;
        serde_json::to_value(tv).map_err(|e| ToolError::ProcessingError(e.to_string()))
    };
    let try_yaml = |s: &str| -> Result<Value, ToolError> {
        serde_yaml::from_str(s).map_err(|e| ToolError::ParseError { message: e.to_string(), line: None, column: None })
    };
    match mode.to_ascii_lowercase().as_str() {
        "json" => Ok(("json", parse_json(raw)?)),
        "toml" => Ok(("toml", try_toml(raw)?)),
        "yaml" | "yml" => Ok(("yaml", try_yaml(raw)?)),
        _ => {
            if let Ok(v) = parse_json(raw) { return Ok(("json", v)); }
            if raw.contains('=') {
                if let Ok(v) = try_toml(raw) { return Ok(("toml", v)); }
            }
            Ok(("yaml", try_yaml(raw)?))
        }
    }
}

fn flatten_val(val: &Value, prefix: String, out: &mut Map<String, Value>) {
    match val {
        Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                let next = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten_val(v, next, out);
            }
        }
        Value::Array(arr) if !arr.is_empty() => {
            for (i, v) in arr.iter().enumerate() {
                flatten_val(v, format!("{prefix}[{i}]"), out);
            }
        }
        other => {
            out.insert(if prefix.is_empty() { "$".into() } else { prefix }, other.clone());
        }
    }
}

pub struct Ipv6CalcTool;

impl Tool for Ipv6CalcTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "ipv6-calc",
            name: "IPv6 Subnet Calculator",
            category: ToolCategory::Developer,
            description: "Calculate IPv6 CIDR network prefix, full expanded notation, last address, scope classification, and `/64` subnet counts.",
            keywords: &["ipv6", "cidr", "subnet", "network", "ip", "prefix", "mask"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "2001:db8:85a3::8a2e:370:7334/48",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "IPv6 CIDR", "Example: `2001:db8::/48` or `fe80::1/64`", FieldKind::Text, true, Some("2001:db8:85a3::8a2e:370:7334/48"))],
            outputs: vec![FieldSpec::new("text", "IPv6 Subnet Breakdown", "Network, range, expanded form, and scope", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        let (addr_s, prefix_s) = raw.split_once('/').unwrap_or((raw, "128"));
        let addr: Ipv6Addr = addr_s.trim().parse().map_err(|_| ToolError::ParseError { message: format!("invalid IPv6 address `{addr_s}`"), line: None, column: None })?;
        let prefix: u32 = prefix_s.trim().parse().map_err(|_| ToolError::ParseError { message: format!("invalid IPv6 prefix `{prefix_s}`"), line: None, column: None })?;
        if prefix > 128 {
            return Err(ToolError::InvalidInput("IPv6 prefix must be between 0 and 128".into()));
        }

        let ip_u = u128::from(addr);
        let mask_u = if prefix == 0 { 0u128 } else { !0u128 << (128 - prefix) };
        let inv_u = !mask_u;
        let net_u = ip_u & mask_u;
        let last_u = net_u | inv_u;

        let net_addr = Ipv6Addr::from(net_u);
        let last_addr = Ipv6Addr::from(last_u);
        let mask_addr = Ipv6Addr::from(mask_u);

        let host_bits = 128 - prefix;
        let total_str = if host_bits == 128 {
            "2^128 (~3.40 × 10^38)".to_string()
        } else if host_bits <= 63 {
            format!("{}", 1u128 << host_bits)
        } else {
            format!("2^{host_bits}")
        };
        let slash64_count = if prefix <= 64 {
            let diff = 64 - prefix;
            if diff <= 63 { format!("{}", 1u64 << diff) } else { format!("2^{diff}") }
        } else {
            "0 (smaller than /64)".into()
        };
        let scope = classify_ipv6(addr);

        let out = format!(
            "Compressed      : {addr}/{prefix}\n\
             Expanded        : {}\n\
             Network Prefix  : {net_addr}/{prefix}\n\
             First Address   : {net_addr}\n\
             Last Address    : {last_addr}\n\
             Prefix Mask     : {mask_addr}\n\
             Address Scope   : {scope}\n\
             Total Addresses : {total_str}\n\
             /64 Subnets     : {slash64_count}",
            expand_ipv6(addr)
        );
        Ok(ToolOutput::text_only(out)
            .with_meta("network", format!("{net_addr}/{prefix}"))
            .with_meta("scope", scope))
    }
}

fn expand_ipv6(addr: Ipv6Addr) -> String {
    addr.segments().iter().map(|s| format!("{s:04x}")).collect::<Vec<_>>().join(":")
}

fn classify_ipv6(addr: Ipv6Addr) -> &'static str {
    let segs = addr.segments();
    if addr.is_unspecified() { "Unspecified (::)" }
    else if addr.is_loopback() { "Loopback (::1)" }
    else if addr.is_multicast() { "Multicast (ff00::/8)" }
    else if (segs[0] & 0xffc0) == 0xfe80 { "Link-Local Unicast (fe80::/10)" }
    else if (segs[0] & 0xfe00) == 0xfc00 { "Unique Local Address / ULA (fc00::/7)" }
    else if segs[0] == 0x2001 && segs[1] == 0x0db8 { "Documentation (2001:db8::/32)" }
    else if segs[0] == 0 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 && segs[4] == 0 && segs[5] == 0xffff { "IPv4-Mapped IPv6 (::ffff:0:0/96)" }
    else if (segs[0] & 0xe000) == 0x2000 { "Global Unicast (2000::/3)" }
    else { "Reserved / Special-Purpose" }
}

pub struct GraphqlFormatTool;

impl Tool for GraphqlFormatTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "graphql-format",
            name: "GraphQL Formatter & Minifier",
            category: ToolCategory::Developer,
            description: "Beautify or minify GraphQL queries, mutations, fragments, and SDL schemas locally with brace validation.",
            keywords: &["graphql", "gql", "query", "schema", "sdl", "format", "minify"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "query GetUser($id:ID!,$withPosts:Boolean!=true){user(id:$id){id name email posts @include(if:$withPosts){id title createdAt}}}",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "beautify or minify", FieldKind::Select { options: vec!["beautify".into(), "minify".into()] }, false, Some("beautify")),
                FieldSpec::new("indent", "Indent Spaces", "2 or 4 spaces", FieldKind::Select { options: vec!["2".into(), "4".into()] }, false, Some("2")),
            ],
            outputs: vec![FieldSpec::new("text", "Formatted GraphQL", "Beautified or minified GraphQL document", FieldKind::Code { language: "graphql".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("GraphQL input is empty".into()));
        }
        let mode = input.param("mode").unwrap_or("beautify");
        let indent_w = input.param_usize("indent", 2)?;
        let tokens = tokenize_graphql(raw)?;

        // Check balanced braces/parens.
        let (mut braces, mut parens) = (0i32, 0i32);
        for t in &tokens {
            match t.as_str() {
                "{" => braces += 1,
                "}" => { braces -= 1; if braces < 0 { return Err(ToolError::ParseError { message: "unexpected `}`".into(), line: None, column: None }); } }
                "(" => parens += 1,
                ")" => { parens -= 1; if parens < 0 { return Err(ToolError::ParseError { message: "unexpected `)`".into(), line: None, column: None }); } }
                _ => {}
            }
        }
        if braces != 0 || parens != 0 {
            return Err(ToolError::ParseError { message: "unbalanced `{}` or `()` in GraphQL document".into(), line: None, column: None });
        }

        if mode == "minify" {
            let mut out = String::new();
            let mut prev_word = false;
            for tok in &tokens {
                if tok.starts_with('#') {
                    continue;
                }
                let is_word = tok.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '@' || c == '"');
                if prev_word && is_word {
                    out.push(' ');
                }
                out.push_str(tok);
                prev_word = is_word;
            }
            return Ok(ToolOutput::text_only(out.clone()).with_meta("output_bytes", out.len().to_string()));
        }

        let formatted = format_graphql_tokens(&tokens, indent_w);
        Ok(ToolOutput::text_only(formatted.clone())
            .with_meta("tokens", tokens.len().to_string())
            .with_meta("output_bytes", formatted.len().to_string()))
    }
}

fn tokenize_graphql(src: &str) -> Result<Vec<String>, ToolError> {
    let chars: Vec<char> = src.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
            continue;
        }
        if c == '#' {
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        if c == '"' {
            if i + 2 < chars.len() && chars[i + 1] == '"' && chars[i + 2] == '"' {
                let start = i;
                i += 3;
                while i + 2 < chars.len() && !(chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"') {
                    i += 1;
                }
                if i + 2 >= chars.len() {
                    return Err(ToolError::ParseError { message: "unterminated GraphQL block string".into(), line: None, column: None });
                }
                i += 3;
                tokens.push(chars[start..i].iter().collect());
            } else {
                let start = i;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' { i += 1; }
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(ToolError::ParseError { message: "unterminated GraphQL string".into(), line: None, column: None });
                }
                i += 1;
                tokens.push(chars[start..i].iter().collect());
            }
            continue;
        }
        if c == '.' && i + 2 < chars.len() && chars[i + 1] == '.' && chars[i + 2] == '.' {
            tokens.push("...".into());
            i += 3;
            continue;
        }
        if matches!(c, '{' | '}' | '(' | ')' | '[' | ']' | ':' | '=' | '!' | '|') {
            tokens.push(c.to_string());
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len()
            && !chars[i].is_whitespace()
            && !matches!(chars[i], ',' | '{' | '}' | '(' | ')' | '[' | ']' | ':' | '=' | '!' | '|' | '#' | '"')
        {
            i += 1;
        }
        tokens.push(chars[start..i].iter().collect());
    }
    Ok(tokens)
}

fn format_graphql_tokens(tokens: &[String], indent_w: usize) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut paren_depth = 0usize;
    let mut line_start = true;

    let push_indent = |out: &mut String, d: usize, w: usize| {
        for _ in 0..(d * w) {
            out.push(' ');
        }
    };

    for (idx, tok) in tokens.iter().enumerate() {
        let prev = idx.checked_sub(1).map(|p| tokens[p].as_str());
        let next = tokens.get(idx + 1).map(String::as_str);

        if tok == "}" {
            depth = depth.saturating_sub(1);
            if !out.ends_with('\n') {
                out.push('\n');
            }
            push_indent(&mut out, depth, indent_w);
            out.push('}');
            if next.is_some() && next != Some("}") {
                out.push('\n');
                line_start = true;
            } else {
                line_start = false;
            }
            continue;
        }

        if tok == "{" {
            if !out.ends_with(' ') && !out.ends_with('\n') && !out.is_empty() {
                out.push(' ');
            }
            out.push_str("{\n");
            depth += 1;
            line_start = true;
            continue;
        }

        if tok == "(" {
            paren_depth += 1;
            out.push('(');
            line_start = false;
            continue;
        }
        if tok == ")" {
            paren_depth = paren_depth.saturating_sub(1);
            out.push(')');
            if next.is_some_and(|n| n != "{" && n != ")" && !n.starts_with('@')) && depth > 0 && paren_depth == 0 {
                out.push('\n');
                line_start = true;
            } else {
                line_start = false;
            }
            continue;
        }

        if line_start {
            push_indent(&mut out, depth, indent_w);
            line_start = false;
        } else if paren_depth > 0 {
            let need_comma = matches!(prev, Some(p) if p != "(" && p != ":" && p != "=" && p != "[" && !p.starts_with('@'))
                && !matches!(tok.as_str(), ":" | "=" | "!" | "]" | ")");
            if need_comma {
                out.push_str(", ");
            } else if matches!(prev, Some(":" | "=")) || tok == "=" {
                out.push(' ');
            }
        } else {
            let inline_after = matches!(
                prev,
                Some("query" | "mutation" | "subscription" | "fragment" | "on" | "type" | "input" | "interface" | "enum" | "union" | "scalar" | "implements" | "..." | ":" | "=" | "|" | "[")
            ) || tok == ":"
                || tok == "="
                || tok == "!"
                || tok.starts_with('@');

            if inline_after {
                if !matches!(tok.as_str(), ":" | "!" | "]") && prev != Some("[") {
                    out.push(' ');
                }
            } else if depth > 0 {
                out.push('\n');
                push_indent(&mut out, depth, indent_w);
            } else {
                out.push(' ');
            }
        }

        out.push_str(tok);
        if tok.starts_with('#') {
            out.push('\n');
            line_start = true;
        }
    }

    out.trim_end().to_string()
}

pub struct HttpHeaderParserTool;

impl Tool for HttpHeaderParserTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "http-headers",
            name: "HTTP Header Parser & Auditor",
            category: ToolCategory::Developer,
            description: "Parse raw HTTP request/response header blocks into structured JSON and audit security headers (HSTS, CSP, cookies, frame/content options).",
            keywords: &["http", "headers", "parse", "security", "csp", "hsts", "cors", "audit"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "HTTP/2 200 OK\ncontent-type: application/json; charset=utf-8\ncache-control: public, max-age=3600\nstrict-transport-security: max-age=63072000; includeSubDomains; preload\nx-content-type-options: nosniff\nset-cookie: session=abc123; Path=/; HttpOnly; Secure; SameSite=Lax",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("audit", "Include Security Audit", "Grade HSTS, CSP, X-Frame-Options, X-Content-Type-Options, Referrer-Policy", FieldKind::Bool, false, Some("true"))],
            outputs: vec![FieldSpec::new("text", "Parsed Headers & Audit", "Structured JSON headers + security checklist", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("paste raw HTTP headers to parse".into()));
        }
        let run_audit = input.param_bool("audit", true);
        let mut start_line: Option<String> = None;
        let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for (idx, line) in raw.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if idx == 0 && !trimmed.contains(':') && (trimmed.starts_with("HTTP/") || trimmed.contains(" HTTP/")) {
                start_line = Some(trimmed.to_string());
                continue;
            }
            let (k, v) = trimmed.split_once(':').ok_or_else(|| ToolError::ParseError {
                message: format!("malformed header `{trimmed}` (expected `Name: Value`)"),
                line: Some(idx + 1),
                column: None,
            })?;
            headers
                .entry(k.trim().to_ascii_lowercase())
                .or_default()
                .push(v.trim().to_string());
        }

        let json_obj = serde_json::json!({
            "start_line": start_line,
            "header_count": headers.len(),
            "headers": headers,
        });
        let mut out = serde_json::to_string_pretty(&json_obj).map_err(|e| ToolError::ProcessingError(e.to_string()))?;

        let mut score = 0usize;
        let checks = [
            ("strict-transport-security", "HSTS enforces HTTPS"),
            ("content-security-policy", "CSP mitigates XSS/injection"),
            ("x-content-type-options", "Prevents MIME sniffing (`nosniff`)"),
            ("x-frame-options", "Prevents clickjacking"),
            ("referrer-policy", "Controls Referer leakage"),
            ("permissions-policy", "Restricts browser APIs"),
        ];

        if run_audit {
            let mut audit_lines = vec!["\n\n=== Security Header Audit ===".to_string()];
            for (h, desc) in checks {
                if let Some(vals) = headers.get(h) {
                    score += 1;
                    audit_lines.push(format!("[PASS] {h}: {} ({desc})", vals.join("; ")));
                } else {
                    audit_lines.push(format!("[MISS] {h} — {desc}"));
                }
            }
            if let Some(cookies) = headers.get("set-cookie") {
                for c in cookies {
                    let lc = c.to_ascii_lowercase();
                    let ok = lc.contains("httponly") && lc.contains("secure") && lc.contains("samesite");
                    audit_lines.push(format!(
                        "[{}] set-cookie flags (HttpOnly/Secure/SameSite): {c}",
                        if ok { "PASS" } else { "WARN" }
                    ));
                }
            }
            let grade = match score {
                6 => "A+",
                5 => "A",
                4 => "B",
                2..=3 => "C",
                _ => "D",
            };
            audit_lines.push(format!("Score: {score}/{} (Grade {grade})", checks.len()));
            out.push_str(&audit_lines.join("\n"));
            return Ok(ToolOutput::text_only(out)
                .with_meta("headers", headers.len().to_string())
                .with_meta("security_grade", grade));
        }

        Ok(ToolOutput::text_only(out).with_meta("headers", headers.len().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_schema_validates_pass_and_fail() {
        let schema = r#"{"type":"object","required":["email","age"],"properties":{"email":{"type":"string","format":"email"},"age":{"type":"integer","minimum":18}}}"#;
        let ok = JsonSchemaTool.execute(ToolInput::from_text(r#"{"email":"a@b.com","age":21}"#).with_param("schema", schema)).unwrap();
        assert_eq!(ok.metadata.get("valid").map(String::as_str), Some("true"));

        let bad = JsonSchemaTool.execute(ToolInput::from_text(r#"{"email":"nope","age":12}"#).with_param("schema", schema)).unwrap();
        assert_eq!(bad.metadata.get("valid").map(String::as_str), Some("false"));
        assert_eq!(bad.metadata.get("errors").map(String::as_str), Some("2"));
    }

    #[test]
    fn ipv6_config_diff_graphql_and_http_headers() {
        let v6 = Ipv6CalcTool.execute(ToolInput::from_text("2001:db8:85a3::8a2e:370:7334/48")).unwrap();
        assert_eq!(v6.metadata.get("network").map(String::as_str), Some("2001:db8:85a3::/48"));
        assert!(v6.text.unwrap().contains("Documentation"));

        let diff = ConfigDiffTool
            .execute(ToolInput::from_text("port = 8080\ntls = false").with_secondary_text("port: 8080\ntls: true\nworkers: 4"))
            .unwrap();
        assert_eq!(diff.metadata.get("added").map(String::as_str), Some("1"));
        assert_eq!(diff.metadata.get("modified").map(String::as_str), Some("1"));

        let gql = GraphqlFormatTool.execute(ToolInput::from_text("query{user(id:1){id name}}")).unwrap();
        assert!(gql.text.unwrap().contains("  user(id: 1) {"));

        let hdr = HttpHeaderParserTool
            .execute(ToolInput::from_text("HTTP/2 200 OK\nContent-Type: text/html\nStrict-Transport-Security: max-age=31536000"))
            .unwrap();
        assert_eq!(hdr.metadata.get("headers").map(String::as_str), Some("2"));
    }
}
