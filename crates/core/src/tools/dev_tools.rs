//! Code generation, encoding, network, and container tools for developers.
use super::security_ext::decode_base32;
use super::util::*;
use crate::tool::{FilePayload, ToolError, ToolInput, ToolOutput};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use unicode_segmentation::UnicodeSegmentation;

tool! {
    JsonToTypescriptTool, Developer, "json-to-typescript", "JSON to TypeScript",
    "Turn example JSON into TypeScript types. Items in a list are merged, so missing fields become optional and mixed values become unions.",
    keywords: ["json", "typescript", "interface", "types", "generate", "ts"],
    aliases: [("json-to-ts", "Turn example JSON into TypeScript types", [])],
    sample: "{\n  \"id\": 1,\n  \"name\": \"Ana\",\n  \"orders\": [{\"total\": 9.5, \"note\": null}, {\"total\": 12, \"note\": \"gift\", \"paid\": true}]\n}",
    inputs: [
        text_field("name", "Root Type Name", "Name of the outermost type", Some("Root")),
        choice("style", "Style", "How to declare each type", &["interface", "type"]),
    ],
    output: MultilineText "TypeScript",
    run: json_to_typescript,
}

/// `order_items` becomes `OrderItems`.
fn pascal(raw: &str) -> String {
    let name: String = raw
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| {
            let mut chars = w.chars();
            chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        })
        .collect();
    if name.starts_with(|c: char| c.is_alphabetic()) { name } else { format!("Type{name}") }
}

struct TypeWriter {
    types: Vec<(String, String)>,
    used: HashSet<String>,
}

impl TypeWriter {
    fn describe(&mut self, values: &[&Value], name: &str) -> String {
        let mut kinds: Vec<String> = Vec::new();
        let items: Vec<&Value> = values.iter().filter_map(|v| v.as_array()).flatten().collect();
        let objects: Vec<_> = values.iter().filter_map(|v| v.as_object()).collect();
        for value in values {
            let kind = match value {
                Value::Bool(_) => "boolean".into(),
                Value::Number(_) => "number".into(),
                Value::String(_) => "string".into(),
                Value::Array(_) if items.is_empty() => "unknown[]".into(),
                Value::Array(_) => {
                    // A list called `orders` holds an `Order`.
                    let single = name.strip_suffix("ies").map(|s| format!("{s}y")).or_else(|| name.strip_suffix('s').filter(|s| s.len() > 1 && !s.ends_with('s')).map(String::from));
                    let item = if kinds.iter().any(|k| k.ends_with("[]")) { continue } else { self.describe(&items, &single.unwrap_or_else(|| format!("{name}Item"))) };
                    if item.contains(" | ") { format!("({item})[]") } else { format!("{item}[]") }
                }
                Value::Object(_) if objects.iter().all(|o| o.is_empty()) => "Record<string, unknown>".into(),
                Value::Object(_) => continue,
                Value::Null => continue,
            };
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        if objects.iter().any(|o| !o.is_empty()) {
            kinds.push(self.object(&objects, name));
        }
        if values.iter().any(|v| v.is_null()) {
            kinds.push("null".into());
        }
        if kinds.is_empty() { "unknown".into() } else { kinds.join(" | ") }
    }

    fn object(&mut self, objects: &[&serde_json::Map<String, Value>], name: &str) -> String {
        let mut seen = HashSet::new();
        let keys: Vec<&String> = objects.iter().flat_map(|o| o.keys()).filter(|k| seen.insert(k.as_str())).collect();
        let mut body = String::new();
        for key in keys {
            let found: Vec<&Value> = objects.iter().filter_map(|o| o.get(key)).collect();
            let kind = self.describe(&found, &pascal(key));
            let plain = !key.is_empty() && !key.starts_with(|c: char| c.is_ascii_digit()) && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
            let label = if plain { key.clone() } else { Value::from(key.as_str()).to_string() };
            body.push_str(&format!("  {label}{}: {kind};\n", if found.len() < objects.len() { "?" } else { "" }));
        }
        if let Some((same, _)) = self.types.iter().find(|(_, b)| *b == body) {
            return same.clone();
        }
        let mut unique = name.to_string();
        let mut n = 1;
        while !self.used.insert(unique.clone()) {
            n += 1;
            unique = format!("{name}{n}");
        }
        self.types.push((unique.clone(), body));
        unique
    }
}

fn json_to_typescript(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let value: Value = serde_json::from_str(text(input)?).map_err(|e| err(format!("invalid JSON: {e}")))?;
    let interface = pick(input, "style", "interface") == "interface";
    let name = pascal(pick(input, "name", "Root"));
    // Names TypeScript already uses would clash with the built-in types.
    let used = ["Array", "Boolean", "Date", "Error", "Function", "Map", "Number", "Object", "Promise", "Record", "RegExp", "Set", "String", "Symbol"];
    let mut writer = TypeWriter { types: Vec::new(), used: used.iter().map(|s| s.to_string()).collect() };
    let is_object = value.as_object().is_some_and(|o| !o.is_empty());
    if !is_object {
        writer.used.insert(name.clone());
    }
    let root = writer.describe(&[&value], &if is_object { name.clone() } else { format!("{name}Item") });
    let mut out: Vec<String> = Vec::new();
    if !is_object {
        out.push(format!("export type {name} = {root};"));
    }
    out.extend(writer.types.iter().rev().map(|(n, body)| if interface { format!("export interface {n} {{\n{body}}}") } else { format!("export type {n} = {{\n{body}}};") }));
    Ok(ToolOutput::text_only(out.join("\n\n")).with_meta("types", out.len().to_string()))
}

/// Splits a command the way a POSIX shell does. A `$` the shell would keep as is becomes `literal_dollar`.
fn shell_words(command: &str, literal_dollar: &str) -> Result<Vec<String>, ToolError> {
    let (mut words, mut word, mut open) = (Vec::new(), String::new(), false);
    let mut chars = command.trim().chars().peekable();
    let unclosed = || err("a quote is not closed");
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\n') => {}
                Some('\r') => {
                    chars.next_if_eq(&'\n');
                }
                Some('$') => word.push_str(literal_dollar),
                Some(next) => {
                    word.push(next);
                    open = true;
                }
                None => {}
            },
            '\'' => {
                open = true;
                loop {
                    match chars.next().ok_or_else(unclosed)? {
                        '\'' => break,
                        '$' => word.push_str(literal_dollar),
                        c => word.push(c),
                    }
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                chars.next();
                open = true;
                let mut raw = String::new();
                loop {
                    match chars.next().ok_or_else(unclosed)? {
                        '\'' => break,
                        '\\' => raw.extend(['\\', chars.next().ok_or_else(unclosed)?]),
                        c => raw.push(c),
                    }
                }
                word.push_str(&c_unescape(&raw)?.replace('$', literal_dollar));
            }
            '"' => {
                open = true;
                loop {
                    match chars.next().ok_or_else(unclosed)? {
                        '"' => break,
                        '\\' => match chars.next().ok_or_else(unclosed)? {
                            '$' => word.push_str(literal_dollar),
                            c @ ('"' | '\\' | '`') => word.push(c),
                            '\n' => {}
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            '#' if !open && word.is_empty() => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            c if c.is_whitespace() => {
                if open || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                open = false;
            }
            '|' | ';' | '<' | '>' | '&' => return Err(err(format!("`{c}` outside quotes joins commands or files; paste a single command, with quotes around its URL"))),
            c => word.push(c),
        }
    }
    if open || !word.is_empty() {
        words.push(word);
    }
    Ok(words)
}

/// Backslash escapes shared by JavaScript, Python, C, and the shell's `$'...'`.
fn c_unescape(raw: &str) -> Result<String, ToolError> {
    let mut units: Vec<u16> = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        let mut push = |c: char| units.extend(c.encode_utf16(&mut [0; 2]).iter());
        if c != '\\' {
            push(c);
            continue;
        }
        let kind = chars.next().ok_or_else(|| err("the text ends with a lone backslash"))?;
        let digits = match kind {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        if digits > 0 {
            let braced = kind == 'u' && chars.next_if_eq(&'{').is_some();
            let mut code = String::new();
            while code.len() < if braced { 6 } else { digits } {
                match chars.next_if(|c| c.is_ascii_hexdigit()) {
                    Some(c) => code.push(c),
                    None => break,
                }
            }
            let complete = if braced { !code.is_empty() && chars.next_if_eq(&'}').is_some() } else { code.len() == digits };
            let value = u32::from_str_radix(&code, 16).ok().filter(|_| complete).ok_or_else(|| err(format!("`\\{kind}{code}` is not a complete escape")))?;
            // Two halves of a surrogate pair join up when the text is decoded at the end.
            match char::from_u32(value) {
                Some(c) => push(c),
                None if (0xD800..0xE000).contains(&value) => units.push(value as u16),
                None => return Err(err(format!("`\\{kind}{code}` is not a Unicode character"))),
            }
            continue;
        }
        match kind {
            'n' => push('\n'),
            't' => push('\t'),
            'r' => push('\r'),
            'b' => push('\u{8}'),
            'f' => push('\u{c}'),
            'v' => push('\u{b}'),
            'a' => push('\u{7}'),
            '0' => push('\0'),
            '\n' => {}
            other => push(other),
        }
    }
    String::from_utf16(&units).map_err(|_| err("the text contains half of a surrogate pair"))
}

tool! {
    CurlConvertTool, Developer, "curl-convert", "cURL to Code",
    "Turn a cURL command, such as one copied from your browser's network panel, into Python, JavaScript, or Go.",
    keywords: ["curl", "python", "requests", "fetch", "javascript", "go", "http", "convert"],
    aliases: [
        ("curl-to-python", "Turn a cURL command into Python", [("language", "python")]),
        ("curl-to-fetch", "Turn a cURL command into JavaScript", [("language", "javascript")]),
    ],
    sample: "curl 'https://api.example.com/v1/items?limit=5' \\\n  -H 'Authorization: Bearer TOKEN' \\\n  --json '{\"name\": \"mug\"}'",
    inputs: [choice("language", "Language", "Python uses requests, JavaScript uses fetch, Go its standard library", &["python", "javascript", "go"])],
    output: MultilineText "Code",
    run: curl_convert,
}

#[derive(Default)]
struct Request {
    method: Option<String>,
    url: Option<String>,
    headers: Vec<(String, String)>,
    data: Vec<String>,
    file: Option<String>,
    form: Vec<(String, String)>,
    user: Option<String>,
    get: bool,
    insecure: bool,
    follow: bool,
}

fn parse_curl(command: &str) -> Result<Request, ToolError> {
    let words = shell_words(command, "$")?;
    let mut words = words.into_iter().skip_while(|w| w == "$").peekable();
    if words.next().is_none_or(|w| w.rsplit('/').next() != Some("curl")) {
        return Err(err("paste a command that starts with curl"));
    }
    let mut r = Request::default();
    let mut json = false;
    let mut only_urls = false;
    while let Some(word) = words.next() {
        if only_urls || !word.starts_with('-') || word == "-" {
            if r.url.replace(word).is_some() {
                return Err(err("the command has more than one URL; convert one request at a time"));
            }
            continue;
        }
        if word == "--" {
            only_urls = true;
            continue;
        }
        // Short options can be joined, as in `-sSLX POST` or `-XPOST`.
        let mut queue: Vec<(String, Option<String>)> = Vec::new();
        if word.starts_with("--") {
            queue.push((word, None));
        } else {
            let letters: Vec<char> = word[1..].chars().collect();
            for (i, c) in letters.iter().enumerate() {
                let rest: String = letters[i + 1..].iter().collect();
                let takes_value = "XHdFuAebomxTwcKEyYzCtPQUDr".contains(*c);
                queue.push((format!("-{c}"), (takes_value && !rest.is_empty()).then_some(rest)));
                if takes_value {
                    break;
                }
            }
        }
        for (option, attached) in queue {
            let mut value = || attached.clone().or_else(|| words.next()).ok_or_else(|| err(format!("`{option}` needs a value")));
            match option.as_str() {
                "-X" | "--request" => r.method = Some(value()?.to_uppercase()),
                "--url" => r.url = Some(value()?),
                "-H" | "--header" => {
                    let header = value()?;
                    // `Name;` sends an empty header and `Name:` removes one.
                    if let Some((name, content)) = header.split_once(':').filter(|(_, v)| !v.trim().is_empty()) {
                        r.headers.push((name.trim().into(), content.trim().into()));
                    }
                }
                "-d" | "--data" | "--data-ascii" | "--data-binary" => {
                    let data = value()?;
                    match data.strip_prefix('@') {
                        Some(path) => r.file = Some(path.into()),
                        None => r.data.push(data),
                    }
                }
                "--data-raw" => r.data.push(value()?),
                "--data-urlencode" => {
                    let data = value()?;
                    let encode = |s: &str| percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string();
                    r.data.push(match data.split_once('=') {
                        Some(("", content)) => encode(content),
                        Some((name, content)) => format!("{name}={}", encode(content)),
                        None => encode(&data),
                    });
                }
                "--json" => {
                    r.data.push(value()?);
                    json = true;
                }
                "-F" | "--form" | "--form-string" => {
                    let field = value()?;
                    let (name, content) = field.split_once('=').ok_or_else(|| err(format!("form field `{field}` has no `=`")))?;
                    r.form.push((name.into(), content.into()));
                }
                "-u" | "--user" => r.user = Some(value()?),
                "-A" | "--user-agent" => r.headers.push(("User-Agent".into(), value()?)),
                "-e" | "--referer" => r.headers.push(("Referer".into(), value()?)),
                "-b" | "--cookie" => r.headers.push(("Cookie".into(), value()?)),
                "--oauth2-bearer" => r.headers.push(("Authorization".into(), format!("Bearer {}", value()?))),
                "-G" | "--get" => r.get = true,
                "-I" | "--head" => r.method = Some("HEAD".into()),
                "-k" | "--insecure" => r.insecure = true,
                "-L" | "--location" => r.follow = true,
                // These change what curl prints, not the request.
                "-o" | "--output" | "-w" | "--write-out" | "-m" | "--max-time" | "--connect-timeout" | "--retry" | "-c" | "--cookie-jar" => drop(value()?),
                "-s" | "--silent" | "-S" | "--show-error" | "-v" | "--verbose" | "-i" | "--include" | "-f" | "--fail" | "-O" | "--remote-name" | "--compressed" | "-g" | "--globoff" | "-N" | "--no-buffer" | "-#"
                | "--progress-bar" | "--http1.1" | "--http2" | "--http3" | "-4" | "-6" | "--fail-with-body" => {}
                other => return Err(err(format!("the curl option `{other}` is not supported; remove it and try again"))),
            }
        }
    }
    if json {
        let has = |r: &Request, name: &str| r.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
        for name in ["Content-Type", "Accept"] {
            if !has(&r, name) {
                r.headers.push((name.into(), "application/json".into()));
            }
        }
    }
    Ok(r)
}

fn curl_convert(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut r = parse_curl(text(input)?)?;
    let language = pick(input, "language", "python");
    let mut url = r.url.take().ok_or_else(|| err("the command has no URL"))?;
    if !url.contains("://") {
        url = format!("http://{url}");
    }
    if r.file.is_some() && !r.data.is_empty() || !r.form.is_empty() && (r.file.is_some() || !r.data.is_empty()) {
        return Err(err("the command mixes different kinds of request body"));
    }
    if r.get && !r.data.is_empty() {
        let (base, fragment) = url.split_once('#').map_or((url.as_str(), String::new()), |(b, f)| (b, format!("#{f}")));
        url = format!("{base}{}{}{fragment}", if base.contains('?') { '&' } else { '?' }, r.data.join("&"));
        r.data.clear();
    }
    let has_body = !r.data.is_empty() || r.file.is_some() || !r.form.is_empty();
    let method = r.method.clone().unwrap_or_else(|| if has_body { "POST" } else { "GET" }.into());
    let typed = r.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("content-type"));
    if (!r.data.is_empty() || r.file.is_some()) && !typed {
        r.headers.push(("Content-Type".into(), "application/x-www-form-urlencoded".into()));
    }
    if let Some(user) = &r.user {
        r.headers.push(("Authorization".into(), format!("Basic {}", STANDARD.encode(if user.contains(':') { user.clone() } else { format!("{user}:") }))));
    }
    // JSON string syntax is also valid in all three languages.
    let q = |s: &str| Value::from(s).to_string();
    let data = r.data.join("&");
    let code = match language {
        "python" => {
            let mut args = vec![q(&method), q(&url)];
            if !r.headers.is_empty() {
                args.push(format!("headers={{\n{}    }}", r.headers.iter().map(|(n, v)| format!("        {}: {},\n", q(n), q(v))).collect::<String>()));
            }
            if let Some(path) = &r.file {
                args.push(format!("data=open({}, \"rb\")", q(path)));
            } else if !data.is_empty() {
                args.push(format!("data={}.encode()", q(&data)));
            }
            if !r.form.is_empty() {
                let fields: String = r.form.iter().map(|(n, v)| match v.strip_prefix('@') {
                    Some(path) => format!("        ({}, open({}, \"rb\")),\n", q(n), q(path.split(';').next().unwrap_or(path))),
                    None => format!("        ({}, (None, {})),\n", q(n), q(v)),
                }).collect();
                args.push(format!("files=[\n{fields}    ]"));
            }
            if r.insecure {
                args.push("verify=False".into());
            }
            if !r.follow {
                args.push("allow_redirects=False".into());
            }
            format!("import requests\n\nresponse = requests.request(\n{})\nprint(response.status_code)\nprint(response.text)", args.iter().map(|a| format!("    {a},\n")).collect::<String>())
        }
        "javascript" => {
            let mut before = String::new();
            let mut options = vec![format!("method: {}", q(&method))];
            if !r.headers.is_empty() {
                options.push(format!("headers: {{\n{}  }}", r.headers.iter().map(|(n, v)| format!("    {}: {},\n", q(n), q(v))).collect::<String>()));
            }
            if !r.form.is_empty() {
                before.push_str("const form = new FormData();\n");
                for (n, v) in &r.form {
                    before.push_str(&match v.strip_prefix('@') {
                        Some(path) => format!("form.append({}, await openAsBlob({1}), {1});\n", q(n), q(path.split(';').next().unwrap_or(path))),
                        None => format!("form.append({}, {});\n", q(n), q(v)),
                    });
                }
                before.push('\n');
                options.push("body: form".into());
            } else if let Some(path) = &r.file {
                options.push(format!("body: await openAsBlob({})", q(path)));
            } else if !data.is_empty() {
                options.push(format!("body: {}", q(&data)));
            }
            if !r.follow {
                options.push("redirect: \"manual\"".into());
            }
            let import = if before.contains("openAsBlob") || r.file.is_some() { "import { openAsBlob } from \"node:fs\";\n\n" } else { "" };
            let note = if r.insecure { "// fetch cannot skip certificate checks the way curl -k does.\n" } else { "" };
            format!("{import}{before}{note}const response = await fetch({}, {{\n{}}});\nconsole.log(response.status);\nconsole.log(await response.text());", q(&url), options.iter().map(|o| format!("  {o},\n")).collect::<String>())
        }
        "go" => {
            if !r.form.is_empty() {
                return Err(err("multipart forms (-F) are not supported for Go; choose Python or JavaScript"));
            }
            let mut imports = BTreeSet::from(["fmt", "io", "log", "net/http"]);
            let (mut before, mut body) = (String::new(), "nil");
            if let Some(path) = &r.file {
                imports.insert("os");
                before = format!("\tbody, err := os.Open({})\n\tif err != nil {{\n\t\tlog.Fatal(err)\n\t}}\n\tdefer body.Close()\n", q(path));
                body = "body";
            } else if !data.is_empty() {
                imports.insert("strings");
                before = format!("\tbody := strings.NewReader({})\n", q(&data));
                body = "body";
            }
            let headers: String = r.headers.iter().map(|(n, v)| if n.eq_ignore_ascii_case("host") { format!("\treq.Host = {}\n", q(v)) } else { format!("\treq.Header.Set({}, {})\n", q(n), q(v)) }).collect();
            let mut fields = String::new();
            if r.insecure {
                imports.insert("crypto/tls");
                fields.push_str("\t\tTransport: &http.Transport{TLSClientConfig: &tls.Config{InsecureSkipVerify: true}},\n");
            }
            if !r.follow {
                fields.push_str("\t\tCheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },\n");
            }
            let client = if fields.is_empty() { "\tclient := &http.Client{}\n".into() } else { format!("\tclient := &http.Client{{\n{fields}\t}}\n") };
            format!(
                "package main\n\nimport (\n{})\n\nfunc main() {{\n{before}\treq, err := http.NewRequest({}, {}, {body})\n\tif err != nil {{\n\t\tlog.Fatal(err)\n\t}}\n{headers}{client}\tresp, err := client.Do(req)\n\tif err != nil {{\n\t\tlog.Fatal(err)\n\t}}\n\tdefer resp.Body.Close()\n\ttext, err := io.ReadAll(resp.Body)\n\tif err != nil {{\n\t\tlog.Fatal(err)\n\t}}\n\tfmt.Println(resp.Status)\n\tfmt.Println(string(text))\n}}",
                imports.iter().map(|i| format!("\t\"{i}\"\n")).collect::<String>(), q(&method), q(&url)
            )
        }
        other => return unsupported("language", other),
    };
    Ok(ToolOutput::text_only(code).with_meta("method", method))
}

tool! {
    BaseCodecTool, Developer, "base-codec", "Base32, Base58, Hex & Binary Codec",
    "Convert text to Base32, Base58, hexadecimal, or binary digits, and back. For Base64, use the Base64 tool.",
    keywords: ["base32", "base58", "hex", "binary", "encode", "decode", "bitcoin"],
    aliases: [
        ("base32-encode", "Encode text as Base32", [("encoding", "base32")]),
        ("base32-decode", "Decode Base32", [("encoding", "base32"), ("mode", "decode")]),
        ("base58-encode", "Encode text as Base58", [("encoding", "base58")]),
        ("base58-decode", "Decode Base58", [("encoding", "base58"), ("mode", "decode")]),
        ("text-to-hex", "Convert text to hexadecimal", [("encoding", "hex")]),
        ("hex-to-text", "Convert hexadecimal to text", [("encoding", "hex"), ("mode", "decode")]),
        ("text-to-binary", "Convert text to binary digits", [("encoding", "binary")]),
        ("binary-to-text", "Convert binary digits to text", [("encoding", "binary"), ("mode", "decode")]),
    ],
    sample: "Hello",
    inputs: [
        choice("mode", "Mode", "Direction", &["encode", "decode"]),
        choice("encoding", "Encoding", "Base58 uses the Bitcoin alphabet", &["base32", "base58", "hex", "binary"]),
    ],
    output: MultilineText "Result",
    run: base_codec,
}

const BASE58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// Rewrites a big-endian number in another base, keeping leading zeros.
fn rebase(digits: &[u8], from: u32, to: u32) -> Vec<u8> {
    let zeros = digits.iter().take_while(|d| **d == 0).count();
    let mut out: Vec<u8> = Vec::new();
    for digit in &digits[zeros..] {
        let mut carry = u32::from(*digit);
        for d in out.iter_mut() {
            carry += u32::from(*d) * from;
            *d = (carry % to) as u8;
            carry /= to;
        }
        while carry > 0 {
            out.push((carry % to) as u8);
            carry /= to;
        }
    }
    out.extend(std::iter::repeat_n(0, zeros));
    out.reverse();
    out
}

fn base_codec(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let encoding = pick(input, "encoding", "base32");
    if encoding == "base58" && text.len() > 20_000 {
        return Err(err("Base58 is meant for short values such as keys; the limit is 20,000 characters"));
    }
    let bytes = text.as_bytes();
    if pick(input, "mode", "encode") == "encode" {
        return Ok(ToolOutput::text_only(match encoding {
            "base32" => {
                let encode = |chunk: &[u8]| {
                    let mut block = [0u8; 8];
                    block[3..3 + chunk.len()].copy_from_slice(chunk);
                    let bits = u64::from_be_bytes(block);
                    let used = (chunk.len() * 8).div_ceil(5);
                    (0..8).map(|i| if i < used { b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[(bits >> (35 - 5 * i) & 31) as usize] as char } else { '=' }).collect::<String>()
                };
                bytes.chunks(5).map(encode).collect()
            }
            "base58" => rebase(bytes, 256, 58).iter().map(|d| BASE58[*d as usize] as char).collect(),
            "hex" => bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
            "binary" => bytes.iter().map(|b| format!("{b:08b}")).collect::<Vec<_>>().join(" "),
            other => return unsupported("encoding", other),
        }));
    }
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = match encoding {
        "base32" => decode_base32(&compact)?,
        "base58" => {
            let digits: Vec<u8> = compact.bytes().map(|b| BASE58.iter().position(|a| *a == b).map(|p| p as u8).ok_or_else(|| err("Base58 has no 0, O, I, l, or punctuation"))).collect::<Result<_, _>>()?;
            rebase(&digits, 58, 256)
        }
        "hex" => {
            let clean = compact.replace("0x", "").replace("\\x", "").replace([':', ',', '-'], "");
            hex::decode(clean).map_err(|e| err(format!("invalid hexadecimal: {e}")))?
        }
        "binary" => {
            if compact.len() % 8 != 0 || !compact.bytes().all(|b| matches!(b, b'0' | b'1')) {
                return Err(err("binary text must be groups of eight 0s and 1s"));
            }
            compact.as_bytes().chunks(8).map(|c| c.iter().fold(0, |n, b| n << 1 | (b - b'0'))).collect()
        }
        other => return unsupported("encoding", other),
    };
    Ok(match String::from_utf8(decoded) {
        Ok(text) => ToolOutput::text_only(text),
        Err(e) => {
            let bytes = e.into_bytes();
            ToolOutput::text_only(format!("This decodes to {} bytes that are not text. In hex: {}", bytes.len(), hex::encode(&bytes[..bytes.len().min(64)]))).with_file(FilePayload { name: "decoded.bin".into(), mime: "application/octet-stream".into(), bytes })
        }
    })
}

tool! {
    StringEscapeTool, Developer, "string-escape", "String Escape & Unescape",
    "Escape text so it can sit safely inside JSON, JavaScript, Python, SQL, a shell command, a regular expression, XML, or CSV, and undo it again.",
    keywords: ["escape", "unescape", "string", "quote", "json", "sql", "shell", "regex"],
    aliases: [("string-unescape", "Remove escaping from a string", [("mode", "unescape")])],
    sample: "It's \"quoted\"\n\tand 100% $afe?",
    inputs: [
        choice("mode", "Mode", "Direction", &["escape", "unescape"]),
        choice("format", "Format", "For SQL values, parameters in your database library are safer than escaping", &["json", "javascript", "python", "sql", "shell", "regex", "xml", "csv"]),
    ],
    output: MultilineText "Result",
    run: string_escape,
}

fn string_escape(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = input.text.as_deref().filter(|t| !t.is_empty()).ok_or_else(|| err("input is empty"))?;
    let format = pick(input, "format", "json");
    let quoted = |text: &str| { let q = Value::from(text).to_string(); q[1..q.len() - 1].to_string() };
    // Quotes around the whole text are part of the literal, not of its content.
    let bare = |quotes: &[char]| quotes.iter().find_map(|q| text.trim().strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(text).to_string();
    let out = match (pick(input, "mode", "escape"), format) {
        ("escape", "json") => quoted(text),
        ("escape", "javascript") => quoted(text).replace('\'', "\\'").replace('`', "\\`").replace("${", "\\${").replace("</", "<\\/").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029"),
        ("escape", "python") => quoted(text).replace('\'', "\\'"),
        ("escape", "sql") => text.replace('\'', "''"),
        ("escape", "shell") => format!("'{}'", text.replace('\'', "'\\''")),
        ("escape", "regex") => regex::escape(text).replace('\n', "\\n").replace('\t', "\\t").replace('\r', "\\r"),
        ("escape", "xml") => escape_html(text),
        ("escape", "csv") => if text.contains([',', '"', '\n', '\r', ';', '\t']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.into() },
        ("unescape", "json") => serde_json::from_str::<String>(&format!("\"{}\"", bare(&['"']))).map_err(|e| err(format!("invalid JSON string: {e}")))?,
        ("unescape", "javascript" | "python") => c_unescape(&bare(&['"', '\'', '`']))?,
        ("unescape", "sql") => bare(&['\'']).replace("''", "'"),
        ("unescape", "shell") => shell_words(text, "$")?.join(" "),
        ("unescape", "regex") => {
            let mut chars = text.chars();
            let mut out = String::new();
            while let Some(c) = chars.next() {
                match if c == '\\' { chars.next() } else { None } {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some(next) if next.is_alphanumeric() => return Err(err(format!("`\\{next}` is a pattern, not an escaped character"))),
                    Some(next) => out.push(next),
                    None => out.push(c),
                }
            }
            out
        }
        ("unescape", "xml") => quick_xml::escape::unescape(text).map_err(|e| err(format!("invalid XML text: {e}")))?.into_owned(),
        ("unescape", "csv") => text.trim().strip_prefix('"').and_then(|t| t.strip_suffix('"')).map_or_else(|| text.to_string(), |t| t.replace("\"\"", "\"")),
        ("escape" | "unescape", other) => return unsupported("format", other),
        (other, _) => return unsupported("mode", other),
    };
    Ok(ToolOutput::text_only(out))
}

tool! {
    UnicodeInspectTool, Developer, "unicode-inspect", "Unicode Inspector",
    "See the name, code point, and bytes of every character, and uncover invisible characters, text-direction tricks, and look-alike letters from other alphabets.",
    keywords: ["unicode", "character", "code point", "utf-8", "invisible", "zero width", "homoglyph", "emoji"],
    aliases: [],
    sample: "P\u{430}ypal\u{200b} 👩\u{200d}💻 é",
    inputs: [],
    output: MultilineText "Characters",
    run: unicode_inspect,
}

fn hidden_kind(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{61c}' => "changes text direction",
        '\u{200b}' | '\u{2060}' | '\u{feff}' | '\u{ad}' | '\u{180e}' | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' | '\u{2061}'..='\u{2064}' => "invisible",
        '\u{200c}' | '\u{200d}' => "invisible joiner",
        '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' => "variation selector",
        '\u{e0000}'..='\u{e007f}' => "invisible tag",
        '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => "unusual space",
        '\t' | '\n' | '\r' => return None,
        c if c.is_control() => "control character",
        _ => return None,
    })
}

fn unicode_inspect(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const LIMIT: usize = 1000;
    let text = input.text.as_deref().filter(|t| !t.is_empty()).ok_or_else(|| err("input is empty"))?;
    let count = text.chars().count();
    let mut out = report(&[
        ("Visible characters", text.graphemes(true).count().to_string()),
        ("Code points", count.to_string()),
        ("UTF-8 bytes", text.len().to_string()),
        ("UTF-16 units", text.encode_utf16().count().to_string()),
    ]);
    let hidden = text.chars().filter(|c| hidden_kind(*c).is_some()).count();
    if hidden > 0 {
        out.push_str(&format!("\n\nFound {hidden} hidden or unusual character{}, marked below.", if hidden == 1 { "" } else { "s" }));
    }
    let scripts = [Regex::new(r"\p{Latin}"), Regex::new(r"\p{Cyrillic}"), Regex::new(r"\p{Greek}")];
    let mixed: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| scripts.iter().flatten().filter(|s| s.is_match(w)).count() > 1).take(10).collect();
    if !mixed.is_empty() {
        out.push_str(&format!("\n\nThese words mix alphabets, which can disguise a fake name: {}", mixed.join(", ")));
    }
    out.push_str("\n\n");
    for c in text.chars().take(LIMIT) {
        let note = hidden_kind(c);
        let shown = if c.is_control() || note.is_some() || c.is_whitespace() { ' ' } else { c };
        let name = unicode_names2::name(c).map(|n| n.to_string()).unwrap_or_else(|| match c {
            '\t' => "TAB".into(),
            '\n' => "LINE FEED".into(),
            '\r' => "CARRIAGE RETURN".into(),
            c if c.is_control() => "CONTROL".into(),
            _ => "UNNAMED".into(),
        });
        let bytes = c.to_string().bytes().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
        out.push_str(&format!("{shown}  U+{:04X}  {bytes:<11}  {name}{}\n", c as u32, note.map(|n| format!("  <-- {n}")).unwrap_or_default()));
    }
    if count > LIMIT {
        out.push_str(&format!("... and {} more", count - LIMIT));
    }
    Ok(ToolOutput::text_only(out.trim_end()).with_meta("code_points", count.to_string()).with_meta("hidden", hidden.to_string()))
}

const GITIGNORE: &[(&str, &str, &str)] = &[
    ("android", "Android", "*.apk\n*.aab\n*.ap_\n*.dex\n.gradle/\nbuild/\nlocal.properties\ncaptures/\n.externalNativeBuild/\n.cxx/\n*.keystore\n*.jks"),
    ("c", "C and C++", "*.o\n*.obj\n*.a\n*.lib\n*.so\n*.so.*\n*.dylib\n*.dll\n*.exe\n*.out\n*.d\n*.gch\n*.pch\nbuild/\ncmake-build-*/\nCMakeFiles/\nCMakeCache.txt"),
    ("dotnet", ".NET", "bin/\nobj/\n.vs/\n*.user\n*.suo\n*.nupkg\nartifacts/\nTestResults/\nproject.lock.json"),
    ("env", "Secrets", ".env\n.env.*\n!.env.example\n*.pem\n*.key\n*.p12"),
    ("go", "Go", "*.exe\n*.test\n*.out\ncoverage.*\ngo.work\ngo.work.sum"),
    ("java", "Java", "*.class\n*.jar\n*.war\n!gradle/wrapper/gradle-wrapper.jar\ntarget/\nbuild/\n.gradle/\nhs_err_pid*"),
    ("jetbrains", "JetBrains IDEs", ".idea/\n*.iml\n*.iws\nout/"),
    ("latex", "LaTeX", "*.aux\n*.bbl\n*.bcf\n*.blg\n*.fdb_latexmk\n*.fls\n*.lof\n*.log\n*.lot\n*.out\n*.run.xml\n*.synctex.gz\n*.toc"),
    ("linux", "Linux", "*~\n.directory\n.Trash-*\n.nfs*"),
    ("macos", "macOS", ".DS_Store\n.AppleDouble\n._*\n.Spotlight-V100\n.Trashes"),
    ("node", "Node.js", "node_modules/\ndist/\nbuild/\ncoverage/\n.npm/\n.eslintcache\n*.tsbuildinfo\n.next/\n.nuxt/\n.svelte-kit/\n.parcel-cache/\n.yarn/*\n!.yarn/patches\n!.yarn/plugins\n!.yarn/releases\nnpm-debug.log*\nyarn-debug.log*\nyarn-error.log*\n.pnpm-debug.log*"),
    ("php", "PHP", "/vendor/\n.phpunit.result.cache\n.phpunit.cache\n.php-cs-fixer.cache"),
    ("python", "Python", "__pycache__/\n*.py[cod]\n*.so\n.venv/\nvenv/\nbuild/\ndist/\n*.egg-info/\n.pytest_cache/\n.mypy_cache/\n.ruff_cache/\n.coverage\nhtmlcov/\n.tox/\n.ipynb_checkpoints/"),
    ("ruby", "Ruby", "*.gem\n.bundle/\nvendor/bundle/\ncoverage/\nlog/*.log\ntmp/"),
    ("rust", "Rust", "target/\n**/*.rs.bk\n*.pdb"),
    ("swift", "Swift and Xcode", ".build/\nDerivedData/\nxcuserdata/\n*.xcuserstate\n*.ipa\n*.dSYM.zip\nPods/"),
    ("terraform", "Terraform", ".terraform/\n*.tfstate\n*.tfstate.*\n*.tfvars\n*.tfvars.json\ncrash.log\noverride.tf\n*_override.tf"),
    ("unity", "Unity", "[Ll]ibrary/\n[Tt]emp/\n[Oo]bj/\n[Bb]uild/\n[Bb]uilds/\n[Ll]ogs/\n[Uu]ser[Ss]ettings/\n*.csproj\n*.sln\n*.unitypackage"),
    ("vim", "Vim", "[._]*.sw[a-p]\nSession.vim\n.netrwhist\n*~"),
    ("vscode", "VS Code", ".vscode/*\n!.vscode/settings.json\n!.vscode/tasks.json\n!.vscode/launch.json\n!.vscode/extensions.json\n*.code-workspace"),
    ("windows", "Windows", "Thumbs.db\nehthumbs.db\nDesktop.ini\n$RECYCLE.BIN/\n*.lnk"),
];

tool! {
    GitignoreGenTool, Developer, "gitignore-gen", ".gitignore Generator",
    "Build a .gitignore from ready-made lists for your languages, editors, and operating systems.",
    keywords: ["gitignore", "git", "ignore", "template", "node", "python", "rust"],
    aliases: [],
    sample: "node, macos, vscode, env",
    inputs: [],
    output: MultilineText ".gitignore",
    run: gitignore_gen,
}

fn gitignore_gen(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut seen = HashSet::new();
    let mut lines = HashSet::new();
    let mut sections = Vec::new();
    for raw in text(input)?.split([',', '\n', ' ']).map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
        let name = match raw.as_str() {
            "c++" | "cpp" | "cmake" => "c",
            "c#" | "csharp" | ".net" | "visualstudio" => "dotnet",
            "nodejs" | "node.js" | "javascript" | "typescript" | "react" | "nextjs" => "node",
            "kotlin" | "gradle" | "maven" => "java",
            "intellij" | "idea" | "pycharm" | "webstorm" => "jetbrains",
            "xcode" | "ios" => "swift",
            "mac" | "osx" => "macos",
            "rails" => "ruby",
            "laravel" | "composer" => "php",
            "secrets" | "dotenv" => "env",
            "tex" => "latex",
            other => other,
        };
        let (_, title, rules) = GITIGNORE.iter().find(|t| t.0 == name).ok_or_else(|| err(format!("no list for `{raw}`. Available: {}", GITIGNORE.iter().map(|t| t.0).collect::<Vec<_>>().join(", "))))?;
        if seen.insert(name.to_string()) {
            let fresh: Vec<&str> = rules.lines().filter(|l| lines.insert(*l)).collect();
            if !fresh.is_empty() {
                sections.push(format!("# {title}\n{}", fresh.join("\n")));
            }
        }
    }
    if sections.is_empty() {
        return Err(err("name at least one language, editor, or system"));
    }
    Ok(ToolOutput::text_only(sections.join("\n\n")).with_meta("lists", sections.len().to_string()))
}

tool! {
    CidrSplitTool, Developer, "cidr-split", "CIDR Splitter & IP Range to CIDR",
    "Divide an IPv4 or IPv6 network into equal subnets, or find the smallest set of CIDR blocks that covers a range of addresses.",
    keywords: ["cidr", "subnet", "split", "ip range", "network", "ipv4", "ipv6", "vpc"],
    aliases: [("ip-range-to-cidr", "Turn a range of IP addresses into CIDR blocks", [])],
    sample: "10.0.0.0/22",
    inputs: [number("prefix", "New Prefix", "Size of each subnet, such as 24. Not used for a range", Some("24"))],
    output: MultilineText "Networks",
    run: cidr_split,
}

fn ip_number(ip: IpAddr) -> (u128, u32) {
    match ip {
        IpAddr::V4(ip) => (u32::from(ip).into(), 32),
        IpAddr::V6(ip) => (ip.into(), 128),
    }
}

fn ip_text(n: u128, bits: u32) -> String {
    if bits == 32 { Ipv4Addr::from(n as u32).to_string() } else { Ipv6Addr::from(n).to_string() }
}

fn cidr_split(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const LIMIT: u128 = 65_536;
    let text = text(input)?.trim();
    let address = |raw: &str| raw.trim().parse::<IpAddr>().map(ip_number).map_err(|_| err(format!("`{}` is not an IP address", raw.trim())));
    if let Some((from, to)) = text.split_once('-').or_else(|| text.split_once('–')) {
        let ((mut start, bits), (end, end_bits)) = (address(from)?, address(to)?);
        if bits != end_bits || start > end {
            return Err(err("the range must go from a lower to a higher address of the same kind"));
        }
        let mut blocks = Vec::new();
        loop {
            // The largest block that starts here and stays inside the range.
            let aligned = if start == 0 { bits } else { start.trailing_zeros().min(bits) };
            let left = end - start;
            let fits = left.checked_add(1).map_or(128, u128::ilog2);
            let size = aligned.min(fits);
            blocks.push(format!("{}/{}", ip_text(start, bits), bits - size));
            let covered = 1u128.checked_shl(size).map_or(u128::MAX, |s| s - 1);
            if covered >= left {
                break;
            }
            start += covered + 1;
        }
        return Ok(ToolOutput::text_only(blocks.join("\n")).with_meta("blocks", blocks.len().to_string()));
    }
    let (ip, old) = text.split_once('/').ok_or_else(|| err("enter a network such as 10.0.0.0/22 or a range such as 10.0.0.5-10.0.0.90"))?;
    let (ip, bits) = address(ip)?;
    let old: u32 = old.trim().parse().ok().filter(|p| *p <= bits).ok_or_else(|| err(format!("the prefix must be from 0 to {bits}")))?;
    let new = int(input, "prefix", i64::from(old) + 1, 0, bits.into())? as u32;
    if new < old {
        return Err(err(format!("/{new} is larger than the /{old} network; the new prefix must be {old} or more")));
    }
    let count = 1u128.checked_shl(new - old).filter(|c| *c <= LIMIT).ok_or_else(|| err(format!("that would list more than {LIMIT} subnets; choose a smaller prefix")))?;
    let network = if old == 0 { 0 } else { ip >> (bits - old) << (bits - old) };
    let size = 1u128.checked_shl(bits - new).unwrap_or(0);
    let lines: Vec<String> = (0..count)
        .map(|i| {
            let first = network + i * size;
            format!("{}/{new}  {} - {}", ip_text(first, bits), ip_text(first, bits), ip_text(first + size.wrapping_sub(1), bits))
        })
        .collect();
    Ok(ToolOutput::text_only(lines.join("\n")).with_meta("subnets", count.to_string()).with_meta("addresses_each", if size == 0 { "2^128".into() } else { size.to_string() }))
}

tool! {
    UserAgentTool, Developer, "user-agent", "User Agent Parser",
    "Read the browser, version, operating system, device, and engine from a user agent string, and spot bots. Browsers now hide some details, and any program can send any string.",
    keywords: ["user agent", "browser", "parser", "device", "os", "bot", "ua"],
    aliases: [],
    sample: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1",
    inputs: [],
    output: MultilineText "Details",
    run: user_agent,
}

fn user_agent(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let ua = text(input)?.trim();
    let ua = ua.get(..11).filter(|p| p.eq_ignore_ascii_case("user-agent:")).map_or(ua, |_| ua[11..].trim());
    // The version that follows a marker such as `Chrome/`.
    let after = |marker: &str| -> Option<String> {
        let rest = &ua[ua.find(marker)? + marker.len()..];
        Some(rest.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '_')).collect::<String>().replace('_', ".").trim_end_matches('.').into())
    };
    let has = |marker: &str| ua.contains(marker);
    let lower = ua.to_lowercase();
    // Order matters: most browsers also name Chrome and Safari.
    const BROWSERS: &[(&str, &str)] = &[
        ("EdgiOS/", "Edge"), ("EdgA/", "Edge"), ("Edg/", "Edge"), ("Edge/", "Edge (old)"), ("OPR/", "Opera"), ("OPiOS/", "Opera"), ("Opera/", "Opera"), ("SamsungBrowser/", "Samsung Internet"), ("Vivaldi/", "Vivaldi"),
        ("YaBrowser/", "Yandex Browser"), ("UCBrowser/", "UC Browser"), ("DuckDuckGo/", "DuckDuckGo"), ("Ddg/", "DuckDuckGo"), ("GSA/", "Google app"), ("FBAV/", "Facebook app"), ("Instagram ", "Instagram app"), ("Electron/", "Electron app"),
        ("FxiOS/", "Firefox"), ("Firefox/", "Firefox"), ("CriOS/", "Chrome"), ("HeadlessChrome/", "Headless Chrome"), ("Chrome/", "Chrome"), ("MSIE ", "Internet Explorer"),
        ("curl/", "curl"), ("Wget/", "Wget"), ("python-requests/", "Python requests"), ("PostmanRuntime/", "Postman"), ("okhttp/", "OkHttp"), ("Go-http-client/", "Go HTTP client"), ("axios/", "axios"),
    ];
    let browser = if has("Trident/7") {
        ("Internet Explorer", "11".into())
    } else if let Some((marker, name)) = BROWSERS.iter().find(|(m, _)| has(m)) {
        (*name, after(marker).unwrap_or_default())
    } else if has("Safari/") && has("Version/") {
        (if has("Android") { "Android Browser" } else { "Safari" }, after("Version/").unwrap_or_default())
    } else {
        ("unknown", String::new())
    };
    let system = if has("Windows NT ") {
        let version = after("Windows NT ").unwrap_or_default();
        match version.as_str() { "10.0" => "Windows 10 or 11".into(), "6.3" => "Windows 8.1".into(), "6.2" => "Windows 8".into(), "6.1" => "Windows 7".into(), v => format!("Windows NT {v}") }
    } else if has("iPhone OS ") || has("CPU OS ") {
        format!("{} {}", if has("iPad") { "iPadOS" } else { "iOS" }, after("iPhone OS ").or_else(|| after("CPU OS ")).unwrap_or_default())
    } else if has("Android") {
        format!("Android {}", after("Android ").unwrap_or_default())
    } else if has("Mac OS X") {
        match after("Mac OS X ").unwrap_or_default().as_str() { "10.15.7" | "10.15" => "macOS 10.15 or later".into(), v => format!("macOS {v}") }
    } else if has("CrOS") {
        "ChromeOS".into()
    } else if has("Linux") || has("X11") {
        "Linux".into()
    } else {
        "unknown".into()
    };
    let bot = ["bot", "crawler", "spider", "slurp", "facebookexternalhit", "headless", "lighthouse", "claude-user", "chatgpt-user"].iter().any(|m| lower.contains(m)) && !lower.contains("cubot");
    let device = if bot {
        "bot or automated browser"
    } else if has("iPad") || has("Tablet") || (has("Android") && !has("Mobile")) {
        "tablet"
    } else if has("Mobi") || has("iPhone") {
        "phone"
    } else if system == "unknown" {
        "unknown"
    } else {
        "computer"
    };
    let engine = if has("iPhone") || has("iPad") || (browser.0 == "Safari") {
        "WebKit"
    } else if has("Chrome/") {
        "Blink"
    } else if has("Gecko/") {
        "Gecko"
    } else if has("Trident/") || has("MSIE") {
        "Trident"
    } else {
        "unknown"
    };
    let rows = [("Browser", format!("{} {}", browser.0, browser.1).trim().to_string()), ("System", system.trim().to_string()), ("Device", device.into()), ("Engine", engine.into())];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("bot", bot.to_string()))
}

tool! {
    DockerToComposeTool, Developer, "docker-to-compose", "docker run to Compose",
    "Turn a docker run command into a compose.yaml file, with its ports, volumes, networks, environment, and limits.",
    keywords: ["docker", "compose", "docker run", "yaml", "container", "podman"],
    aliases: [],
    sample: "docker run -d --name web -p 8080:80 -v html:/usr/share/nginx/html:ro -e TZ=UTC --restart unless-stopped nginx:1.27",
    inputs: [],
    output: MultilineText "compose.yaml",
    run: docker_to_compose,
}

/// Quotes a YAML value unless it is plainly a string.
fn yaml(value: &str) -> String {
    let word = value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '.') && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'));
    if word && !["true", "false", "yes", "no", "on", "off", "null", "y", "n", ".inf", ".nan"].contains(&value.to_lowercase().as_str()) { value.into() } else { Value::from(value).to_string() }
}

fn docker_to_compose(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    // Compose expands `$` itself, so a dollar sign the shell would have kept is doubled.
    let words = shell_words(text(input)?, "$$")?;
    let start = words.iter().position(|w| w == "run").filter(|i| *i <= 4 && words[..*i].iter().any(|w| w == "docker" || w == "podman")).ok_or_else(|| err("paste a command that starts with docker run"))?;
    // Options that take a value: name, then the Compose key, where `[]` marks a list.
    const OPTIONS: &[(&str, &str)] = &[
        ("-p", "ports[]"), ("--publish", "ports[]"), ("-v", "volumes[]"), ("--volume", "volumes[]"), ("-e", "environment[]"), ("--env", "environment[]"), ("--env-file", "env_file[]"), ("--name", "container_name"),
        ("--restart", "restart"), ("-w", "working_dir"), ("--workdir", "working_dir"), ("-u", "user"), ("--user", "user"), ("-h", "hostname"), ("--hostname", "hostname"), ("-l", "labels[]"), ("--label", "labels[]"),
        ("--entrypoint", "entrypoint"), ("--add-host", "extra_hosts[]"), ("--cap-add", "cap_add[]"), ("--cap-drop", "cap_drop[]"), ("--device", "devices[]"), ("--dns", "dns[]"), ("--expose", "expose[]"), ("--link", "links[]"),
        ("--tmpfs", "tmpfs[]"), ("--security-opt", "security_opt[]"), ("--group-add", "group_add[]"), ("--sysctl", "sysctls[]"), ("--shm-size", "shm_size"), ("-m", "mem_limit"), ("--memory", "mem_limit"), ("--memory-swap", "memswap_limit"),
        ("--memory-reservation", "mem_reservation"), ("--cpus", "cpus"), ("-c", "cpu_shares"), ("--cpu-shares", "cpu_shares"), ("--cpuset-cpus", "cpuset"), ("--pids-limit", "pids_limit"), ("--platform", "platform"), ("--pull", "pull_policy"),
        ("--pid", "pid"), ("--ipc", "ipc"), ("--uts", "uts"), ("--userns", "userns_mode"), ("--runtime", "runtime"), ("--stop-signal", "stop_signal"), ("--gpus", "gpus"), ("--mac-address", "mac_address"),
        ("--network", "network"), ("--net", "network"), ("--mount", "mount"), ("--log-driver", "log-driver"), ("--log-opt", "log-opt"), ("--stop-timeout", "stop_timeout"), ("--network-alias", "alias"),
        ("--health-cmd", "test"), ("--health-interval", "interval"), ("--health-timeout", "timeout"), ("--health-retries", "retries"), ("--health-start-period", "start_period"),
    ];
    const SWITCHES: &[(&str, &str)] = &[("-i", "stdin_open"), ("--interactive", "stdin_open"), ("-t", "tty"), ("--tty", "tty"), ("--privileged", "privileged"), ("--init", "init"), ("--read-only", "read_only"), ("-d", ""), ("--detach", ""), ("--rm", ""), ("-q", ""), ("--quiet", "")];
    let mut plain: Vec<(String, Vec<String>)> = Vec::new();
    let mut set = |key: &str, value: String| match plain.iter_mut().find(|(k, _)| k == key) {
        // A repeated single value replaces the earlier one, as docker does.
        Some((k, list)) => { if !k.ends_with("[]") { list.clear(); } list.push(value) }
        None => plain.push((key.into(), vec![value])),
    };
    let (mut networks, mut aliases, mut logging, mut health, mut named) = (Vec::new(), Vec::new(), (String::new(), Vec::new()), Vec::new(), BTreeSet::new());
    let mut rest = words.into_iter().skip(start + 1);
    let mut image = None;
    while let Some(word) = rest.next() {
        if !word.starts_with('-') {
            image = Some(word);
            break;
        }
        let mut queue: Vec<(String, Option<String>)> = Vec::new();
        if word.starts_with("--") {
            queue.push(word.split_once('=').map_or((word.clone(), None), |(n, v)| (n.into(), Some(v.into()))));
        } else {
            let letters: Vec<char> = word[1..].chars().collect();
            for (i, c) in letters.iter().enumerate() {
                let name = format!("-{c}");
                if OPTIONS.iter().any(|(o, _)| *o == name) {
                    let attached: String = letters[i + 1..].iter().collect();
                    queue.push((name, Some(attached.trim_start_matches('=').to_string()).filter(|v| !v.is_empty())));
                    break;
                }
                queue.push((name, None));
            }
        }
        for (name, attached) in queue {
            if let Some((_, key)) = SWITCHES.iter().find(|(o, _)| *o == name) {
                if !key.is_empty() && attached.as_deref() != Some("false") {
                    set(key, "true".into());
                }
                continue;
            }
            let (_, key) = OPTIONS.iter().find(|(o, _)| *o == name).ok_or_else(|| err(format!("the docker option `{name}` is not supported; remove it and add it to the file by hand")))?;
            let value = attached.or_else(|| rest.next()).ok_or_else(|| err(format!("`{name}` needs a value")))?;
            let mut volume = |value: String| {
                // `data:/path` names a volume, while `./data:/path` is a folder.
                if let Some((source, _)) = value.split_once(':').filter(|(s, _)| s.len() > 1 && !s.starts_with(['/', '.', '~', '$', '\\'])) {
                    named.insert(source.to_string());
                }
                value
            };
            match *key {
                "network" if ["host", "none", "bridge"].contains(&value.as_str()) || value.starts_with("container:") => set("network_mode", value),
                "network" => networks.push(value),
                "alias" => aliases.push(value),
                "volumes[]" => set(key, volume(value)),
                "mount" => {
                    let field = |names: &[&str]| value.split(',').find_map(|p| p.split_once('=').filter(|(k, _)| names.contains(k)).map(|(_, v)| v.to_string()));
                    let target = field(&["target", "dst", "destination"]).ok_or_else(|| err(format!("`--mount {value}` has no target")))?;
                    if field(&["type"]).as_deref() == Some("tmpfs") {
                        set("tmpfs[]", target);
                        continue;
                    }
                    let read_only = value.split(',').any(|p| matches!(p, "readonly" | "ro" | "readonly=true" | "ro=true"));
                    let source = field(&["source", "src"]).map(|s| format!("{s}:")).unwrap_or_default();
                    set("volumes[]", volume(format!("{source}{target}{}", if read_only { ":ro" } else { "" })));
                }
                "log-driver" => logging.0 = value,
                "log-opt" => logging.1.push(value),
                "test" | "interval" | "timeout" | "retries" | "start_period" => health.push((*key, value)),
                "stop_timeout" => set("stop_grace_period", format!("{value}s")),
                _ => set(key, value),
            }
        }
    }
    let image = image.ok_or_else(|| err("the command names no image"))?;
    let command: Vec<String> = rest.collect();
    let service = plain.iter().find(|(k, _)| k == "container_name").map(|(_, v)| v[0].clone()).unwrap_or_else(|| image.rsplit('/').next().unwrap_or("app").split([':', '@']).next().unwrap_or("app").to_string());
    let service: String = service.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    let service = if service.is_empty() { "app".into() } else { service };
    let mut out = format!("services:\n  {}:\n    image: {}\n", yaml(&service), yaml(&image));
    for (key, values) in &plain {
        match key.strip_suffix("[]") {
            Some(key) => out.push_str(&format!("    {key}:\n{}", values.iter().map(|v| format!("      - {}\n", yaml(v))).collect::<String>())),
            // Booleans and plain numbers keep their type; everything else is a string.
            None => out.push_str(&format!("    {key}: {}\n", if values[0] == "true" || matches!(key.as_str(), "cpu_shares" | "pids_limit") && values[0].parse::<i64>().is_ok() { values[0].clone() } else { yaml(&values[0]) })),
        }
    }
    if !command.is_empty() {
        out.push_str(&format!("    command: [{}]\n", command.iter().map(|c| Value::from(c.as_str()).to_string()).collect::<Vec<_>>().join(", ")));
    }
    if !logging.0.is_empty() || !logging.1.is_empty() {
        out.push_str("    logging:\n");
        if !logging.0.is_empty() {
            out.push_str(&format!("      driver: {}\n", yaml(&logging.0)));
        }
        if !logging.1.is_empty() {
            out.push_str("      options:\n");
            for (k, v) in logging.1.iter().filter_map(|o| o.split_once('=')) {
                out.push_str(&format!("        {}: {}\n", yaml(k), yaml(v)));
            }
        }
    }
    if !health.is_empty() {
        out.push_str("    healthcheck:\n");
        for (k, v) in &health {
            out.push_str(&match *k {
                "test" => format!("      test: [\"CMD-SHELL\", {}]\n", Value::from(v.as_str())),
                "retries" if v.parse::<u32>().is_ok() => format!("      retries: {v}\n"),
                _ => format!("      {k}: {}\n", yaml(v)),
            });
        }
    }
    if !networks.is_empty() {
        out.push_str("    networks:\n");
        for n in &networks {
            out.push_str(&if aliases.is_empty() { format!("      - {}\n", yaml(n)) } else { format!("      {}:\n        aliases:\n{}", yaml(n), aliases.iter().map(|a| format!("          - {}\n", yaml(a))).collect::<String>()) });
        }
    }
    if !named.is_empty() {
        out.push_str(&format!("\n# Add `external: true` under a volume to reuse one that docker run created.\nvolumes:\n{}", named.iter().map(|v| format!("  {}:\n", yaml(v))).collect::<String>()));
    }
    if !networks.is_empty() {
        out.push_str(&format!("\nnetworks:\n{}", networks.iter().map(|n| format!("  {}:\n    external: true\n", yaml(n))).collect::<String>()));
    }
    Ok(ToolOutput::text_only(out.trim_end()).with_meta("service", service))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn typescript() {
        let ts = out("json-to-ts", r#"{"id":1,"my-key":null,"orders":[{"t":1,"x":null},{"t":"a","x":2,"p":true}],"e":[],"home":{"zip":"1"},"work":{"zip":"2"}}"#, &[]);
        assert_eq!(ts, "export interface Root {\n  id: number;\n  \"my-key\": null;\n  orders: Order[];\n  e: unknown[];\n  home: Home;\n  work: Home;\n}\n\nexport interface Home {\n  zip: string;\n}\n\nexport interface Order {\n  t: number | string;\n  x: number | null;\n  p?: boolean;\n}");
        assert_eq!(out("json-to-typescript", "[1,\"a\",[true]]", &[("name", "list")]), "export type List = (number | string | boolean[])[];");
        has("json-to-typescript", r#"{"date":{"a":1}}"#, &[], &["date: Date2"]);
        bad("json-to-typescript", "{", &[]);
    }

    #[test]
    fn curl() {
        let command = "curl -sSLX PUT 'https://a.example/x?y=1' \\\n -H 'Accept: */*' -u me:pw --data-raw $'{\"n\":\"it\\'s\\u0021\"}' --compressed";
        has("curl-to-python", command, &[], &["\"PUT\"", r#"data="{\"n\":\"it's!\"}".encode()"#, "Basic bWU6cHc=", "application/x-www-form-urlencoded"]);
        has("curl-to-fetch", "curl a.example --json '{}' -k", &[], &["fetch(\"http://a.example\"", "\"Accept\": \"application/json\"", "redirect: \"manual\"", "certificate"]);
        has("curl-to-fetch", "curl https://a.example -F f=@a.png -F n=1", &[], &["openAsBlob(\"a.png\")", "form.append(\"n\", \"1\")"]);
        has("curl-convert", "curl -G https://a.example --data-urlencode 'q=a b' -d z=1", &[("language", "go")], &["https://a.example?q=a%20b&z=1", "\"GET\"", ", nil)"]);
        for broken in ["wget x", "curl", "curl 'a", "curl a b", "curl a --wat", "curl a | sh", "curl a -H"] {
            bad("curl-convert", broken, &[]);
        }
    }

    #[test]
    fn codecs() {
        // RFC 4648 and the Base58 draft's own examples.
        for (text, code) in [("f", "MY======"), ("fo", "MZXQ===="), ("foo", "MZXW6==="), ("foob", "MZXW6YQ="), ("foobar", "MZXW6YTBOI======")] {
            assert_eq!(out("base32-encode", text, &[]), code);
            assert_eq!(out("base32-decode", code, &[]), text);
        }
        assert_eq!(out("base58-encode", "Hello World!", &[]), "2NEpo7TZRRrLZSi2U");
        assert_eq!(out("base58-decode", "2NEpo7TZRRrLZSi2U", &[]), "Hello World!");
        assert_eq!(out("text-to-hex", "é", &[]), "c3 a9");
        assert_eq!(out("hex-to-text", "0x48:69", &[]), "Hi");
        assert_eq!(out("binary-to-text", &out("text-to-binary", "Hi", &[]), &[]), "Hi");
        assert_eq!(call("base58-decode", "11z", &[]).unwrap().text.unwrap(), "\0\09");
        has("hex-to-text", "ff00", &[], &["2 bytes", "ff00"]);
        bad("base58-decode", "0OIl", &[]);
        bad("hex-to-text", "abc", &[]);
        bad("binary-to-text", "0102", &[]);
        bad("base32-decode", "1", &[]);
    }

    #[test]
    fn escapes_round_trip() {
        let text = "It's \"q\"\\\n\t${x} </b> é😀 a,b.*";
        for format in ["json", "javascript", "python", "sql", "shell", "regex", "xml", "csv"] {
            let escaped = out("string-escape", text, &[("format", format)]);
            assert_eq!(out("string-unescape", &escaped, &[("format", format)]), text, "{format}: {escaped}");
        }
        assert_eq!(out("string-unescape", "'\\ud83d\\ude00\\x41'", &[("format", "javascript")]), "😀A");
        bad("string-unescape", "\\ud83d", &[("format", "javascript")]);
        bad("string-unescape", "\\q", &[]);
        bad("string-unescape", "\\d", &[("format", "regex")]);
        bad("string-escape", "", &[]);
    }

    #[test]
    fn unicode_and_user_agents() {
        has("unicode-inspect", "P\u{430}y\u{200b}é", &[], &["U+0430", "CYRILLIC SMALL LETTER A", "ZERO WIDTH SPACE  <-- invisible", "mix alphabets", "C3 A9"]);
        bad("unicode-inspect", "", &[]);
        let cases = [
            ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0", ["Edge 140.0.0.0", "Windows 10 or 11", "computer", "Blink"]),
            ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1", ["Safari 18.5", "iOS 18.5", "phone", "WebKit"]),
            ("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0", ["Firefox 140.0", "Linux", "computer", "Gecko"]),
            ("User-Agent: Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)", ["unknown", "unknown", "bot", "unknown"]),
        ];
        for (ua, parts) in cases {
            has("user-agent", ua, &[], &parts);
        }
        bad("user-agent", "", &[]);
        has("gitignore-gen", "rust, Python, rust", &[], &["# Rust\ntarget/", "# Python\n__pycache__/"]);
        bad("gitignore-gen", "cobol", &[]);
    }

    #[test]
    fn networks() {
        assert_eq!(out("cidr-split", "10.0.1.7/23", &[]), "10.0.0.0/24  10.0.0.0 - 10.0.0.255\n10.0.1.0/24  10.0.1.0 - 10.0.1.255");
        has("cidr-split", "2001:db8::/32", &[("prefix", "33")], &["2001:db8:8000::/33"]);
        has("cidr-split", "::/0", &[("prefix", "0")], &["::/0  :: - ffff:"]);
        assert_eq!(out("ip-range-to-cidr", "10.0.0.5 - 10.0.0.18", &[]), "10.0.0.5/32\n10.0.0.6/31\n10.0.0.8/29\n10.0.0.16/31\n10.0.0.18/32");
        assert_eq!(out("ip-range-to-cidr", "0.0.0.0-255.255.255.255", &[]), "0.0.0.0/0");
        assert_eq!(out("ip-range-to-cidr", "::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff", &[]), "::/0");
        for (broken, prefix) in [("10.0.0.0/33", "33"), ("10.0.0.0/24", "20"), ("::/0", "64"), ("10.0.0.9-10.0.0.1", "24"), ("10.0.0.1-::1", "24"), ("x", "24")] {
            bad("cidr-split", broken, &[("prefix", prefix)]);
        }
    }

    #[test]
    fn compose() {
        let command = "sudo docker run -dit --name=web -p 8080:80 -p53:53/udp -v data:/d -v ./x:/x:ro -e 'P=a$b' -e H=$HOME --network app --restart=always --health-cmd 'curl -f localhost' --health-retries 3 --cpus 1.5 -m 512m nginx:1 nginx -g 'daemon off;'";
        let yaml = out("docker-to-compose", command, &[]);
        let value: serde_json::Value = serde_yaml::from_str(&yaml).unwrap();
        let web = &value["services"]["web"];
        assert_eq!(web["ports"], serde_json::json!(["8080:80", "53:53/udp"]));
        assert_eq!(web["environment"], serde_json::json!(["P=a$$b", "H=$HOME"]));
        assert_eq!(web["command"], serde_json::json!(["nginx", "-g", "daemon off;"]));
        assert_eq!((&web["tty"], &web["healthcheck"]["retries"], &web["cpus"]), (&true.into(), &3.into(), &"1.5".into()));
        assert!(value["volumes"].as_object().unwrap().keys().eq(["data"]) && value["networks"]["app"]["external"] == true);
        for broken in ["docker ps", "docker run", "docker run --wat x y", "docker run -p"] {
            bad("docker-to-compose", broken, &[]);
        }
    }
}
