use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata, ToolOutput,
    ToolSchema,
};
use regex::RegexBuilder;
use std::net::Ipv4Addr;

pub struct RegexTestTool;

impl Tool for RegexTestTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "regex-test",
            name: "Regex Tester & Replacer",
            category: ToolCategory::Developer,
            description: "Test regular expressions with match positions, capture groups, flags, and replacement preview via Rust `regex`.",
            keywords: &["regex", "regexp", "match", "replace", "pattern", "capture"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "Order #1042 shipped to alice@example.com\nOrder #2089 shipped to bob@ferriskit.dev",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("pattern", "Regex Pattern", "Regular expression pattern", FieldKind::Text, true, Some(r"#(\d+)\s+shipped to\s+([\w.@]+)")),
                FieldSpec::new("replacement", "Replacement (optional)", "If set, replaces all matches (supports $1, $2)", FieldKind::Text, false, None),
                FieldSpec::new("case_insensitive", "Case Insensitive (i)", "Ignore ASCII/Unicode case", FieldKind::Bool, false, Some("false")),
                FieldSpec::new("multi_line", "Multi-Line (m)", "^ and $ match start/end of each line", FieldKind::Bool, false, Some("true")),
            ],
            outputs: vec![FieldSpec::new("text", "Match Report / Replaced Output", "Matches with spans & groups or replaced text", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let pattern = input.param("pattern").unwrap_or("");
        if pattern.is_empty() {
            return Err(ToolError::InvalidInput("regex pattern cannot be empty".into()));
        }
        let text = input.text.as_deref().unwrap_or_default();
        let re = RegexBuilder::new(pattern)
            .case_insensitive(input.param_bool("case_insensitive", false))
            .multi_line(input.param_bool("multi_line", true))
            .build()
            .map_err(|e| ToolError::ParseError { message: e.to_string(), line: None, column: None })?;

        let replacement = input.param("replacement").unwrap_or("");
        let match_count = re.find_iter(text).count();
        if !replacement.is_empty() {
            let replaced = re.replace_all(text, replacement).into_owned();
            return Ok(ToolOutput::text_only(replaced)
                .with_meta("mode", "replace")
                .with_meta("matches", match_count.to_string()));
        }

        let mut lines = Vec::new();
        for (idx, caps) in re.captures_iter(text).enumerate() {
            let full = caps.get(0).unwrap();
            let mut row = format!("Match #{}: {:?} [{}..{}]", idx + 1, full.as_str(), full.start(), full.end());
            if caps.len() > 1 {
                let groups: Vec<String> = (1..caps.len())
                    .map(|g| format!("${g}={:?}", caps.get(g).map(|m| m.as_str()).unwrap_or("")))
                    .collect();
                row.push_str("  |  ");
                row.push_str(&groups.join(", "));
            }
            lines.push(row);
        }
        let out = if lines.is_empty() {
            "No matches found.".to_string()
        } else {
            lines.join("\n")
        };
        Ok(ToolOutput::text_only(out)
            .with_meta("matches", match_count.to_string())
            .with_meta("capture_groups", re.captures_len().saturating_sub(1).to_string()))
    }
}

pub struct CronExplainTool;

impl Tool for CronExplainTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "cron-explain",
            name: "Cron Expression Parser",
            category: ToolCategory::Developer,
            description: "Validate 5-field cron schedules and translate them into clear human-readable English.",
            keywords: &["cron", "schedule", "crontab", "timer", "interval"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "*/15 9-17 * * 1-5",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "Cron Expression", "Standard 5-field crontab (min hour dom month dow)", FieldKind::Text, true, Some("*/15 9-17 * * 1-5"))],
            outputs: vec![FieldSpec::new("text", "Schedule Explanation", "Human-readable breakdown", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let expr = input.text.as_deref().unwrap_or_default().trim();
        if expr.is_empty() {
            return Err(ToolError::InvalidInput("cron expression is empty".into()));
        }
        let expanded = match expr {
            "@yearly" | "@annually" => "0 0 1 1 *",
            "@monthly" => "0 0 1 * *",
            "@weekly" => "0 0 * * 0",
            "@daily" | "@midnight" => "0 0 * * *",
            "@hourly" => "0 * * * *",
            other => other,
        };
        let fields: Vec<&str> = expanded.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(ToolError::ParseError {
                message: format!("expected 5 cron fields (minute hour day-of-month month day-of-week), got {}", fields.len()),
                line: None,
                column: None,
            });
        }
        let specs = [
            ("Minute", fields[0], 0u32, 59u32),
            ("Hour", fields[1], 0, 23),
            ("Day of Month", fields[2], 1, 31),
            ("Month", fields[3], 1, 12),
            ("Day of Week", fields[4], 0, 7),
        ];
        let mut breakdown = Vec::new();
        for (name, raw, min, max) in specs {
            let desc = describe_cron_field(name, raw, min, max)?;
            breakdown.push(format!("{name:<14}: {raw:<10} -> {desc}"));
        }
        let summary = format!(
            "Summary: Runs at minute ({}), hour ({}), day-of-month ({}), month ({}), day-of-week ({}).\n\n{}",
            fields[0],
            fields[1],
            fields[2],
            fields[3],
            fields[4],
            breakdown.join("\n")
        );
        Ok(ToolOutput::text_only(summary).with_meta("fields", "5").with_meta("valid", "true"))
    }
}

fn describe_cron_field(label: &str, raw: &str, min: u32, max: u32) -> Result<String, ToolError> {
    if raw == "*" {
        return Ok(format!("every {}", label.to_ascii_lowercase()));
    }
    if let Some(step) = raw.strip_prefix("*/") {
        let n: u32 = step.parse().map_err(|_| ToolError::ParseError { message: format!("invalid step `{raw}` in {label}"), line: None, column: None })?;
        if n == 0 || n > max {
            return Err(ToolError::InvalidInput(format!("step `{n}` out of range for {label}")));
        }
        return Ok(format!("every {n} {}(s)", label.to_ascii_lowercase()));
    }
    for part in raw.split(',') {
        let base = part.split('/').next().unwrap_or(part);
        if let Some((a, b)) = base.split_once('-') {
            let s: u32 = a.parse().map_err(|_| ToolError::ParseError { message: format!("invalid start `{a}` in {label}"), line: None, column: None })?;
            let e: u32 = b.parse().map_err(|_| ToolError::ParseError { message: format!("invalid end `{b}` in {label}"), line: None, column: None })?;
            if s < min || e > max || s > e {
                return Err(ToolError::InvalidInput(format!("range `{part}` out of bounds ({min}..={max}) for {label}")));
            }
        } else if base != "*" {
            let v: u32 = base.parse().map_err(|_| ToolError::ParseError { message: format!("invalid value `{base}` in {label}"), line: None, column: None })?;
            if v < min || v > max {
                return Err(ToolError::InvalidInput(format!("value `{v}` out of bounds ({min}..={max}) for {label}")));
            }
        }
    }
    Ok(format!("matching `{raw}`"))
}

pub struct SqlFormatTool;

impl Tool for SqlFormatTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "sql-format",
            name: "SQL Formatter & Minifier",
            category: ToolCategory::Developer,
            description: "Format SQL queries with uppercase keywords and clean clause line breaks, or minify to a single line.",
            keywords: &["sql", "query", "format", "minify", "postgres", "sqlite"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "select u.id, u.email, count(o.id) as orders from users u left join orders o on o.user_id = u.id where u.active = true group by u.id, u.email order by orders desc limit 20;",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "Format or minify SQL", FieldKind::Select { options: vec!["beautify".into(), "minify".into()] }, false, Some("beautify")),
                FieldSpec::new("uppercase", "Uppercase Keywords", "Convert SQL keywords to UPPERCASE", FieldKind::Bool, false, Some("true")),
            ],
            outputs: vec![FieldSpec::new("text", "Formatted SQL", "Beautified or minified SQL query", FieldKind::Code { language: "sql".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("SQL input is empty".into()));
        }
        let mode = input.param("mode").unwrap_or("beautify");
        let upper = input.param_bool("uppercase", true);

        let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if mode == "minify" {
            return Ok(ToolOutput::text_only(collapsed.clone()).with_meta("output_bytes", collapsed.len().to_string()));
        }

        const KEYWORDS: &[&str] = &[
            "SELECT", "FROM", "WHERE", "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "JOIN",
            "ON", "AND", "OR", "GROUP", "BY", "HAVING", "ORDER", "LIMIT", "OFFSET", "INSERT",
            "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE", "AS", "DISTINCT",
            "UNION", "ALL", "CASE", "WHEN", "THEN", "ELSE", "END", "DESC", "ASC", "IN", "NOT",
            "NULL", "IS", "TRUE", "FALSE", "COUNT", "SUM", "AVG", "MIN", "MAX",
        ];
        const BREAK_BEFORE: &[&str] = &["SELECT", "FROM", "WHERE", "LEFT", "RIGHT", "INNER", "JOIN", "GROUP", "HAVING", "ORDER", "LIMIT", "OFFSET", "SET", "VALUES", "UNION"];

        let mut out = String::new();
        let mut prev_join_prefix = false;
        for (i, tok) in collapsed.split_whitespace().enumerate() {
            let clean = tok.trim_end_matches(&[',', ';', '(', ')'][..]);
            let up = clean.to_ascii_uppercase();
            let is_kw = KEYWORDS.contains(&up.as_str());
            let emitted = if upper && is_kw {
                tok.to_ascii_uppercase()
            } else {
                tok.to_string()
            };
            let should_break = i > 0
                && BREAK_BEFORE.contains(&up.as_str())
                && !(up == "JOIN" && prev_join_prefix);

            if should_break {
                out.push('\n');
            } else if i > 0 {
                out.push(' ');
            }
            out.push_str(&emitted);
            prev_join_prefix = matches!(up.as_str(), "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS");
        }

        Ok(ToolOutput::text_only(out.clone()).with_meta("output_bytes", out.len().to_string()))
    }
}

pub struct HtmlEntitiesTool;

impl Tool for HtmlEntitiesTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "html-entities",
            name: "HTML Entity Codec",
            category: ToolCategory::Developer,
            description: "Escape HTML special characters (`<`, `>`, `&`, `\"`, `'`) or decode HTML entities back to plain text.",
            keywords: &["html", "entity", "escape", "unescape", "xss"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "<div class=\"card\">FerrisKit &amp; Rust > Bloat</div>",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("mode", "Mode", "Encode or decode HTML entities", FieldKind::Select { options: vec!["encode".into(), "decode".into()] }, false, Some("encode"))],
            outputs: vec![FieldSpec::new("text", "Result", "Escaped or unescaped text", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default();
        let mode = input.param("mode").unwrap_or("encode");
        let out = match mode {
            "encode" => raw
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&#39;"),
            "decode" => raw
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&apos;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&nbsp;", " ")
                .replace("&amp;", "&"),
            other => return Err(ToolError::InvalidInput(format!("unsupported mode `{other}`"))),
        };
        Ok(ToolOutput::text_only(out.clone()).with_meta("output_chars", out.chars().count().to_string()))
    }
}

pub struct CodeMinifyTool;

impl Tool for CodeMinifyTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "code-minify",
            name: "CSS / HTML / JS Minifier",
            category: ToolCategory::Developer,
            description: "Strip comments and redundant whitespace from CSS, HTML, or JavaScript locally with byte-savings metrics.",
            keywords: &["minify", "css", "html", "js", "compress", "whitespace"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "/* Primary button */\n.btn {\n  display: flex;\n  padding: 8px 16px;\n  color: #ffffff;\n}\n",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("language", "Language", "css, html, or js", FieldKind::Select { options: vec!["css".into(), "html".into(), "js".into()] }, false, Some("css"))],
            outputs: vec![FieldSpec::new("text", "Minified Output", "Compact code output", FieldKind::Code { language: "css".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default();
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("code input is empty".into()));
        }
        let lang = input.param("language").unwrap_or("css");
        let stripped = match lang {
            "html" => strip_between(raw, "<!--", "-->"),
            "css" | "js" => strip_between(raw, "/*", "*/"),
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported language `{other}`"))),
        };
        let mut minified = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
        if lang == "css" {
            for pat in [" {", "{ ", " }", "} ", ": ", " :", "; ", " ;", ", "] {
                minified = minified.replace(pat, pat.trim());
            }
        } else if lang == "html" {
            minified = minified.replace("> <", "><");
        }
        let saved = raw.len().saturating_sub(minified.len());
        let pct = if raw.is_empty() { 0.0 } else { (saved as f64 / raw.len() as f64) * 100.0 };
        Ok(ToolOutput::text_only(minified.clone())
            .with_meta("input_bytes", raw.len().to_string())
            .with_meta("output_bytes", minified.len().to_string())
            .with_meta("saved", format!("{saved} B ({pct:.1}%)")))
    }
}

fn strip_between(s: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find(open) {
        out.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        if let Some(end) = after.find(close) {
            rest = &after[end + close.len()..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

pub struct ChmodCalcTool;

impl Tool for ChmodCalcTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "chmod-calc",
            name: "Unix Chmod Calculator",
            category: ToolCategory::Developer,
            description: "Convert Unix file permissions between octal (`755`) and symbolic (`rwxr-xr-x`) notation.",
            keywords: &["chmod", "unix", "linux", "permissions", "octal", "rwx"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "755",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "Octal or Symbolic Mode", "Example: `755`, `0644`, or `rwxr-xr-x`", FieldKind::Text, true, Some("755"))],
            outputs: vec![FieldSpec::new("text", "Permission Breakdown", "Octal, symbolic, and owner/group/other breakdown", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("enter an octal mode (e.g. 755) or 9-char symbolic mode (e.g. rwxr-xr-x)".into()));
        }
        let bits: u16 = if raw.chars().all(|c| ('0'..='7').contains(&c)) && (3..=4).contains(&raw.len()) {
            u16::from_str_radix(raw, 8).map_err(|_| ToolError::InvalidInput("invalid octal permission".into()))?
        } else if raw.len() == 9 {
            let mut b = 0u16;
            let expected = ['r', 'w', 'x', 'r', 'w', 'x', 'r', 'w', 'x'];
            for (i, (ch, exp)) in raw.chars().zip(expected).enumerate() {
                if ch == exp {
                    b |= 1 << (8 - i);
                } else if ch != '-' {
                    return Err(ToolError::InvalidInput(format!("unexpected character `{ch}` at position {}", i + 1)));
                }
            }
            b
        } else {
            return Err(ToolError::InvalidInput("expected 3-4 octal digits (e.g. 755) or 9 symbolic chars (e.g. rwxr-xr-x)".into()));
        };

        let triad = |shift: u16| -> (u16, String) {
            let v = (bits >> shift) & 0b111;
            let s = format!(
                "{}{}{}",
                if v & 4 != 0 { 'r' } else { '-' },
                if v & 2 != 0 { 'w' } else { '-' },
                if v & 1 != 0 { 'x' } else { '-' }
            );
            (v, s)
        };
        let (u, us) = triad(6);
        let (g, gs) = triad(3);
        let (o, os) = triad(0);
        let octal = format!("{u}{g}{o}");
        let sym = format!("{us}{gs}{os}");
        let out = format!(
            "Octal:    {octal}\nSymbolic: {sym}\nCommand:  chmod {octal} <file>\n\nOwner : {us} ({u})\nGroup : {gs} ({g})\nOthers: {os} ({o})"
        );
        Ok(ToolOutput::text_only(out).with_meta("octal", octal).with_meta("symbolic", sym))
    }
}

pub struct CidrCalcTool;

impl Tool for CidrCalcTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "cidr-calc",
            name: "IPv4 CIDR Subnet Calculator",
            category: ToolCategory::Developer,
            description: "Calculate IPv4 network address, broadcast, subnet mask, wildcard mask, and usable host range from CIDR notation.",
            keywords: &["cidr", "subnet", "ip", "ipv4", "network", "netmask"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "192.168.10.42/24",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "CIDR Block", "Example: `192.168.10.42/24` or `10.0.0.0/16`", FieldKind::Text, true, Some("192.168.10.42/24"))],
            outputs: vec![FieldSpec::new("text", "Subnet Details", "Calculated IPv4 CIDR fields", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        let (ip_s, prefix_s) = raw.split_once('/').ok_or_else(|| {
            ToolError::InvalidInput("expected IPv4/prefix format, e.g. `192.168.1.0/24`".into())
        })?;
        let ip: Ipv4Addr = ip_s.trim().parse().map_err(|_| ToolError::ParseError { message: format!("invalid IPv4 address `{ip_s}`"), line: None, column: None })?;
        let prefix: u32 = prefix_s.trim().parse().map_err(|_| ToolError::ParseError { message: format!("invalid prefix `{prefix_s}`"), line: None, column: None })?;
        if prefix > 32 {
            return Err(ToolError::InvalidInput("CIDR prefix must be between 0 and 32".into()));
        }
        let ip_u = u32::from(ip);
        let mask_u = if prefix == 0 { 0 } else { !0u32 << (32 - prefix) };
        let wildcard_u = !mask_u;
        let network_u = ip_u & mask_u;
        let broadcast_u = network_u | wildcard_u;
        let total_ips: u64 = 1u64 << (32 - prefix);
        let usable_hosts = if prefix >= 31 { total_ips } else { total_ips.saturating_sub(2) };
        let first_host = if prefix >= 31 { network_u } else { network_u.saturating_add(1) };
        let last_host = if prefix >= 31 { broadcast_u } else { broadcast_u.saturating_sub(1) };

        let out = format!(
            "CIDR          : {}/{prefix}\nNetwork       : {}\nBroadcast     : {}\nSubnet Mask   : {}\nWildcard Mask : {}\nFirst Usable  : {}\nLast Usable   : {}\nTotal IPs     : {total_ips}\nUsable Hosts  : {usable_hosts}",
            Ipv4Addr::from(network_u),
            Ipv4Addr::from(network_u),
            Ipv4Addr::from(broadcast_u),
            Ipv4Addr::from(mask_u),
            Ipv4Addr::from(wildcard_u),
            Ipv4Addr::from(first_host),
            Ipv4Addr::from(last_host),
        );
        Ok(ToolOutput::text_only(out)
            .with_meta("network", Ipv4Addr::from(network_u).to_string())
            .with_meta("usable_hosts", usable_hosts.to_string()))
    }
}

pub struct SemverCheckTool;

impl Tool for SemverCheckTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "semver-check",
            name: "SemVer Parser & Comparator",
            category: ToolCategory::Developer,
            description: "Parse Semantic Versions (`MAJOR.MINOR.PATCH`), compute next bumps, and compare two versions.",
            keywords: &["semver", "version", "compare", "bump", "release"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "1.4.2-beta.1",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("compare", "Compare Against (optional)", "Optional second SemVer to compare with", FieldKind::Text, false, Some("1.5.0"))],
            outputs: vec![FieldSpec::new("text", "SemVer Report", "Parsed components, bumps, and ordering", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        let a = parse_semver(raw)?;
        let mut out = format!(
            "Version     : {raw}\nMajor       : {}\nMinor       : {}\nPatch       : {}\nPre-release : {}\nBuild       : {}\n\nNext Patch  : {}.{}.{}\nNext Minor  : {}.{}.0\nNext Major  : {}.0.0",
            a.major,
            a.minor,
            a.patch,
            a.pre.as_deref().unwrap_or("none"),
            a.build.as_deref().unwrap_or("none"),
            a.major, a.minor, a.patch + 1,
            a.major, a.minor + 1,
            a.major + 1
        );
        let cmp = input.param("compare").unwrap_or("").trim();
        if !cmp.is_empty() {
            let b = parse_semver(cmp)?;
            let rel = match compare_semver(&a, &b) {
                std::cmp::Ordering::Less => "<",
                std::cmp::Ordering::Equal => "==",
                std::cmp::Ordering::Greater => ">",
            };
            out.push_str(&format!("\n\nComparison  : {raw} {rel} {cmp}"));
        }
        Ok(ToolOutput::text_only(out).with_meta("valid", "true"))
    }
}

struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
    build: Option<String>,
}

fn parse_semver(raw: &str) -> Result<SemVer, ToolError> {
    let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    if s.is_empty() {
        return Err(ToolError::InvalidInput("SemVer string is empty".into()));
    }
    let (core_pre, build) = match s.split_once('+') {
        Some((a, b)) => (a, Some(b.to_string())),
        None => (s, None),
    };
    let (core, pre) = match core_pre.split_once('-') {
        Some((a, b)) => (a, Some(b.to_string())),
        None => (core_pre, None),
    };
    let nums: Vec<&str> = core.split('.').collect();
    if nums.len() != 3 {
        return Err(ToolError::ParseError { message: format!("expected MAJOR.MINOR.PATCH in `{raw}`"), line: None, column: None });
    }
    let major = nums[0].parse().map_err(|_| ToolError::ParseError { message: "invalid MAJOR number".into(), line: None, column: None })?;
    let minor = nums[1].parse().map_err(|_| ToolError::ParseError { message: "invalid MINOR number".into(), line: None, column: None })?;
    let patch = nums[2].parse().map_err(|_| ToolError::ParseError { message: "invalid PATCH number".into(), line: None, column: None })?;
    Ok(SemVer { major, minor, patch, pre, build })
}

fn compare_semver(a: &SemVer, b: &SemVer) -> std::cmp::Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| match (&a.pre, &b.pre) {
            (None, None) => std::cmp::Ordering::Equal,
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(x), Some(y)) => x.cmp(y),
        })
}

pub struct HttpSnippetTool;

impl Tool for HttpSnippetTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "http-snippet",
            name: "HTTP Request & Status Helper",
            category: ToolCategory::Developer,
            description: "Generate ready-to-run `curl`, `fetch`, `axios`, and `HTTPie` snippets or look up any HTTP status code (e.g. `429`).",
            keywords: &["http", "curl", "fetch", "axios", "httpie", "status", "api", "rest"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "https://api.example.com/v1/items",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("method", "HTTP Method", "GET, POST, PUT, PATCH, DELETE", FieldKind::Select { options: vec!["GET".into(), "POST".into(), "PUT".into(), "PATCH".into(), "DELETE".into()] }, false, Some("POST")),
                FieldSpec::new("body", "JSON Body (optional)", "Optional request body", FieldKind::Text, false, Some(r#"{"name":"ferriskit"}"#)),
                FieldSpec::new("status_code", "Lookup HTTP Status (optional)", "Enter e.g. 429 or 201 to inspect status meaning", FieldKind::Text, false, None),
            ],
            outputs: vec![FieldSpec::new("text", "Generated Snippets", "cURL, Fetch, and HTTPie commands", FieldKind::Code { language: "bash".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let code_str = input.param("status_code").unwrap_or("").trim();
        if !code_str.is_empty() {
            let code: u16 = code_str.parse().map_err(|_| ToolError::InvalidInput("status_code must be a number (e.g. 200, 404, 429)".into()))?;
            let (name, meaning) = http_status_info(code);
            return Ok(ToolOutput::text_only(format!("HTTP {code} {name}\n\n{meaning}")).with_meta("status", code.to_string()));
        }

        let url = input.text.as_deref().unwrap_or_default().trim();
        if url.is_empty() {
            return Err(ToolError::InvalidInput("enter a target URL or an HTTP status code".into()));
        }
        let method = input.param("method").unwrap_or("GET").to_ascii_uppercase();
        let body = input.param("body").unwrap_or("").trim();
        let has_body = !body.is_empty() && method != "GET";

        let curl = if has_body {
            format!("curl -X {method} '{url}' \\\n  -H 'Content-Type: application/json' \\\n  -d '{body}'")
        } else {
            format!("curl -X {method} '{url}'")
        };
        let fetch = if has_body {
            format!("await fetch('{url}', {{\n  method: '{method}',\n  headers: {{ 'Content-Type': 'application/json' }},\n  body: JSON.stringify({body})\n}});")
        } else {
            format!("await fetch('{url}', {{ method: '{method}' }});")
        };
        let httpie = if has_body {
            format!("echo '{body}' | http {method} '{url}'")
        } else {
            format!("http {method} '{url}'")
        };

        let axios = format!("await axios({{ method: '{}', url: '{url}'{} }});", method.to_lowercase(), if has_body { format!(", data: {body}") } else { String::new() });
        let out = format!("# cURL\n{curl}\n\n# JavaScript fetch\n{fetch}\n\n# JavaScript axios\n{axios}\n\n# HTTPie\n{httpie}");
        Ok(ToolOutput::text_only(out).with_meta("method", method))
    }
}

fn http_status_info(code: u16) -> (&'static str, &'static str) {
    match code {
        200 => ("OK", "Request succeeded."),
        201 => ("Created", "Request succeeded and a new resource was created."),
        204 => ("No Content", "Request succeeded with no response body."),
        301 => ("Moved Permanently", "Resource permanently moved to a new URL."),
        302 => ("Found", "Temporary redirect to another URL."),
        304 => ("Not Modified", "Cached version is still valid."),
        400 => ("Bad Request", "Server could not understand the request due to malformed syntax."),
        401 => ("Unauthorized", "Authentication is required and has failed or not been provided."),
        403 => ("Forbidden", "Authenticated client does not have permission to access the resource."),
        404 => ("Not Found", "Requested resource could not be found."),
        409 => ("Conflict", "Request conflicts with the current state of the target resource."),
        422 => ("Unprocessable Entity", "Syntax is valid but semantic validation failed."),
        429 => ("Too Many Requests", "Client has exceeded the rate limit."),
        500 => ("Internal Server Error", "Unexpected server-side error."),
        502 => ("Bad Gateway", "Upstream server returned an invalid response."),
        503 => ("Service Unavailable", "Server is temporarily overloaded or down for maintenance."),
        504 => ("Gateway Timeout", "Upstream server did not respond in time."),
        _ => ("HTTP Status", "Custom or less-common HTTP status code."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn developer_tools_work_and_validate() {
        let re = RegexTestTool.execute(ToolInput::from_text("id=42").with_param("pattern", r"id=(\d+)")).unwrap();
        assert_eq!(re.metadata.get("matches").map(String::as_str), Some("1"));

        let cron = CronExplainTool.execute(ToolInput::from_text("*/5 * * * *")).unwrap();
        assert!(cron.text.unwrap().contains("every 5 minute"));
        assert!(CronExplainTool.execute(ToolInput::from_text("bad cron")).is_err());

        let sql = SqlFormatTool.execute(ToolInput::from_text("select * from users where id = 1")).unwrap();
        assert!(sql.text.unwrap().contains("SELECT *\nFROM users\nWHERE id = 1"));

        let chmod = ChmodCalcTool.execute(ToolInput::from_text("755")).unwrap();
        assert_eq!(chmod.metadata.get("symbolic").map(String::as_str), Some("rwxr-xr-x"));

        let cidr = CidrCalcTool.execute(ToolInput::from_text("192.168.1.10/24")).unwrap();
        assert_eq!(cidr.metadata.get("network").map(String::as_str), Some("192.168.1.0"));
        assert_eq!(cidr.metadata.get("usable_hosts").map(String::as_str), Some("254"));

        let sv = SemverCheckTool.execute(ToolInput::from_text("1.2.3").with_param("compare", "2.0.0")).unwrap();
        assert!(sv.text.unwrap().contains("1.2.3 < 2.0.0"));
    }
}
