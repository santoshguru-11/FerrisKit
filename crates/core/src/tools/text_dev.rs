//! Small text and developer helpers, and searchable reference lists.
use super::text_ext::{strip_accents, words};
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

tool! {
    RepeatedPhrasesTool, Text, "repeated-phrases", "Repeated Phrase Finder",
    "Find phrases you use more than once, to tighten an essay or spot key terms.",
    keywords: ["phrase", "repeated", "n-gram", "overused", "writing", "keyword density"],
    aliases: [],
    sample: "At the end of the day we ship. At the end of the day we rest, and we rest at the end of the week.",
    inputs: [
        number("words", "Words in a Phrase", "2 to 10", Some("3")),
        number("min", "Times Used", "Fewest repeats to list, 2 or more", Some("2")),
    ],
    output: MultilineText "Phrases",
    run: repeated_phrases,
}

fn repeated_phrases(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let (size, min) = (int(input, "words", 3, 2, 10)? as usize, int(input, "min", 2, 2, 1_000_000)? as usize);
    let all: Vec<(usize, String)> = words(text).into_iter().map(|(at, w)| (at, w.to_lowercase())).collect();
    let mut counts: HashMap<Vec<&str>, (usize, usize)> = HashMap::new();
    for window in all.windows(size) {
        // A phrase does not run across the end of a sentence.
        if text[window[0].0..window[size - 1].0].contains(['.', '!', '?', ';', ':']) {
            continue;
        }
        counts.entry(window.iter().map(|w| w.1.as_str()).collect()).or_insert((0, window[0].0)).0 += 1;
    }
    let mut found: Vec<(String, usize, usize)> = counts.into_iter().filter(|(_, (n, _))| *n >= min).map(|(p, (n, at))| (p.join(" "), n, at)).collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    let lines: Vec<String> = found.iter().take(500).map(|(p, n, _)| format!("{n:>4}  {p}")).collect();
    Ok(ToolOutput::text_only(if lines.is_empty() { "No repeated phrases found.".into() } else { lines.join("\n") }).with_meta("phrases", found.len().to_string()))
}

tool! {
    ShowWhitespaceTool, Text, "show-whitespace", "Whitespace Visualizer",
    "Make spaces, tabs, line endings, and invisible characters visible, and count trailing spaces.",
    keywords: ["whitespace", "invisible", "tabs", "spaces", "trailing", "line endings", "zero width"],
    aliases: [],
    sample: "two  spaces\tand a tab \nno-break\u{a0}space",
    inputs: [],
    output: MultilineText "Visible Text",
    run: show_whitespace,
}

fn show_whitespace(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = input.text.as_deref().filter(|t| !t.is_empty()).ok_or_else(|| err("input is empty"))?;
    let (mut out, mut hidden) = (String::new(), 0);
    for c in text.chars() {
        match c {
            ' ' => out.push('·'),
            '\t' => out.push_str("→\t"),
            '\r' => out.push('␍'),
            '\n' => out.push_str("¶\n"),
            c if c.is_whitespace() || c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}') => {
                hidden += 1;
                out.push_str(&format!("[U+{:04X}]", c as u32));
            }
            c => out.push(c),
        }
    }
    let trailing = text.lines().filter(|l| l.ends_with([' ', '\t'])).count();
    let indents = match (text.lines().any(|l| l.starts_with('\t')), text.lines().any(|l| l.starts_with(' '))) { (true, true) => "tabs and spaces", (true, _) => "tabs", (_, true) => "spaces", _ => "none" };
    let crlf = text.matches("\r\n").count();
    let endings = match (crlf, text.matches('\n').count() - crlf) { (0, 0) => "none", (0, _) => "LF", (_, 0) => "CRLF", _ => "mixed" };
    Ok(ToolOutput::text_only(out).with_meta("trailing_space_lines", trailing.to_string()).with_meta("other_invisible", hidden.to_string()).with_meta("indents", indents).with_meta("line_endings", endings))
}

tool! {
    RegexSplitTool, Developer, "regex-split", "Regex Splitter",
    "Split text wherever a regular expression matches, one piece per line.",
    keywords: ["regex", "split", "separator", "pattern", "tokenize"],
    aliases: [],
    sample: "apple, banana;cherry | date",
    inputs: [
        text_field("pattern", "Pattern", "Regular expression for the separator", Some(r"\s*[,;|]\s*")),
        choice("empty", "Empty Pieces", "Keep or drop pieces with no text", &["drop", "keep"]),
        choice("separators", "Separators", "`keep` lists the matched text too", &["drop", "keep"]),
    ],
    output: MultilineText "Pieces",
    run: regex_split,
}

fn regex_split(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let pattern = input.param("pattern").filter(|p| !p.is_empty()).unwrap_or(r"\s*[,;|]\s*");
    let re = Regex::new(pattern).map_err(|e| err(format!("the pattern is not valid: {e}")))?;
    let (keep_empty, keep_marks) = (pick(input, "empty", "drop") == "keep", pick(input, "separators", "drop") == "keep");
    let (mut pieces, mut last) = (Vec::new(), 0);
    for m in re.find_iter(text) {
        pieces.push(&text[last..m.start()]);
        if keep_marks {
            pieces.push(m.as_str());
        }
        last = m.end();
    }
    pieces.push(&text[last..]);
    pieces.retain(|p| keep_empty || !p.trim().is_empty());
    Ok(ToolOutput::text_only(pieces.join("\n")).with_meta("pieces", pieces.len().to_string()))
}

tool! {
    GithubUrlTool, Developer, "github-url", "GitHub URL Parser",
    "Break a GitHub link or remote into owner, repository, branch, and file, and get its clone, raw, and download links.",
    keywords: ["github", "url", "repository", "raw", "clone", "ssh", "git remote"],
    aliases: [],
    sample: "https://github.com/rust-lang/rust/blob/master/src/version#L1",
    inputs: [],
    output: MultilineText "Parts",
    run: github_url,
}

fn github_url(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let url = text(input)?.trim();
    let bad = || err("this is not a GitHub link; try https://github.com/owner/repo or git@github.com:owner/repo.git");
    let (body, line) = url.split_once('#').unwrap_or((url, ""));
    let body = body.split('?').next().unwrap_or(body);
    let bare = ["https://", "http://", "ssh://", "git://", "git+"].iter().fold(body, |s, p| s.strip_prefix(p).unwrap_or(s));
    let bare = bare.strip_prefix("git@").or(bare.strip_prefix("www.")).unwrap_or(bare);
    let (raw, path) = if let Some(p) = bare.strip_prefix("github.com/").or(bare.strip_prefix("github.com:")) { (false, p) } else { (true, bare.strip_prefix("raw.githubusercontent.com/").ok_or_else(bad)?) };
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let [owner, repo, rest @ ..] = &parts[..] else { return Err(bad()) };
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let safe = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !safe(owner) || !safe(repo) {
        return Err(bad());
    }
    let home = format!("https://github.com/{owner}/{repo}");
    let mut rows = vec![("Owner", owner.to_string()), ("Repository", repo.to_string())];
    let (branch, file) = match rest {
        ["refs", "heads", branch, file @ ..] if raw => (Some(*branch), file),
        [branch, file @ ..] if raw => (Some(*branch), file),
        ["tree" | "blob" | "raw" | "blame" | "edit" | "commits", branch, file @ ..] => (Some(*branch), file),
        ["pull", n, ..] => { rows.push(("Pull request", n.to_string())); (None, &[][..]) }
        ["issues", n] => { rows.push(("Issue", n.to_string())); (None, &[][..]) }
        ["commit", sha, ..] => { rows.push(("Commit", sha.to_string())); (None, &[][..]) }
        ["releases", "tag", tag] => { rows.push(("Release", tag.to_string())); (None, &[][..]) }
        _ => (None, &[][..]),
    };
    if let Some(branch) = branch {
        rows.push(("Branch or tag", branch.to_string()));
        if !file.is_empty() {
            rows.push(("Path", file.join("/")));
        }
    }
    if let Some(n) = line.strip_prefix('L') {
        rows.push(("Lines", n.replace("-L", "-")));
    }
    rows.push(("HTTPS clone", format!("{home}.git")));
    rows.push(("SSH clone", format!("git@github.com:{owner}/{repo}.git")));
    if let Some(branch) = branch {
        if !file.is_empty() && !matches!(rest.first(), Some(&"tree")) {
            rows.push(("Raw file", format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{}", file.join("/"))));
        }
    }
    rows.push(("ZIP download", format!("{home}/archive/{}.zip", branch.unwrap_or("HEAD"))));
    let out = ToolOutput::text_only(report(&rows)).with_meta("repo", format!("{owner}/{repo}"));
    // GitHub's links do not show where a branch name such as `feat/x` ends.
    Ok(if file.len() > 1 || rest.len() > 2 && matches!(rest[0], "tree") { out.with_meta("note", "if the branch name contains a slash, part of it is shown in the path") } else { out })
}

tool! {
    IpConvertTool, Developer, "ip-convert", "IP Address Converter",
    "Convert an IP address between dotted, decimal, hexadecimal, and binary form, and see what kind of address it is.",
    keywords: ["ip", "ipv4", "ipv6", "decimal", "hex", "binary", "integer", "reverse dns"],
    aliases: [],
    sample: "192.168.1.10",
    inputs: [],
    output: MultilineText "Forms",
    run: ip_convert,
}

fn ip_convert(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let raw = text(input)?.trim();
    let digits: String = raw.chars().filter(|c| *c != '_').collect();
    let number = if let Some(h) = digits.strip_prefix("0x") { u128::from_str_radix(h, 16).ok() } else if let Some(b) = digits.strip_prefix("0b") { u128::from_str_radix(b, 2).ok() } else { digits.parse().ok() };
    let ip: IpAddr = match raw.parse() {
        Ok(ip) => ip,
        Err(_) => match number {
            Some(n) => u32::try_from(n).map_or_else(|_| IpAddr::V6(Ipv6Addr::from(n)), |n| IpAddr::V4(Ipv4Addr::from(n))),
            None => return Err(err(format!("`{raw}` is not an IP address; use a form such as 192.168.1.10, 3232235786, 0xC0A8010A, or 2001:db8::1"))),
        },
    };
    let rows = match ip {
        IpAddr::V4(v4) => {
            let (n, o) = (u32::from(v4), v4.octets());
            let kind = if v4.is_loopback() { "loopback (this device)" } else if v4.is_private() { "private network" } else if v4.is_link_local() { "link-local" } else if v4.is_multicast() { "multicast" } else if v4.is_broadcast() { "broadcast" } else if v4.is_documentation() { "documentation example" } else if v4.is_unspecified() { "unspecified" } else if o[0] == 100 && (64..128).contains(&o[1]) { "carrier-grade NAT" } else if o[0] >= 240 || o[0] == 0 { "reserved" } else { "public" };
            vec![
                ("Address", v4.to_string()),
                ("Decimal", n.to_string()),
                ("Hexadecimal", format!("0x{n:08X}")),
                ("Binary", o.map(|b| format!("{b:08b}")).join(".")),
                ("IPv6 form", format!("::ffff:{v4}")),
                ("Reverse DNS", format!("{}.{}.{}.{}.in-addr.arpa", o[3], o[2], o[1], o[0])),
                ("Kind", kind.into()),
            ]
        }
        IpAddr::V6(v6) => {
            let (n, s) = (u128::from(v6), v6.segments());
            let kind = if v6.is_loopback() { "loopback (this device)" } else if v6.is_unspecified() { "unspecified" } else if v6.is_multicast() { "multicast" } else if s[0] & 0xffc0 == 0xfe80 { "link-local" } else if s[0] & 0xfe00 == 0xfc00 { "private (unique local)" } else if s[0] == 0x2001 && s[1] == 0xdb8 { "documentation example" } else if v6.to_ipv4_mapped().is_some() { "IPv4-mapped" } else if s[0] & 0xe000 == 0x2000 { "public" } else { "reserved" };
            let mut rows = vec![
                ("Address", v6.to_string()),
                ("Full form", s.map(|p| format!("{p:04x}")).join(":")),
                ("Decimal", n.to_string()),
                ("Hexadecimal", format!("0x{n:032X}")),
                ("Reverse DNS", format!("{}.ip6.arpa", format!("{n:032x}").chars().rev().map(String::from).collect::<Vec<_>>().join("."))),
                ("Kind", kind.into()),
            ];
            if let Some(v4) = v6.to_ipv4_mapped() {
                rows.push(("IPv4 form", v4.to_string()));
            }
            rows
        }
    };
    Ok(ToolOutput::text_only(report(&rows)))
}

tool! {
    QueryStringTool, Developer, "query-string", "Query String Builder",
    "Turn names and values, or a flat JSON object, into a safely encoded query string. Use URL Encoder to take one apart.",
    keywords: ["query string", "url", "parameters", "encode", "builder"],
    aliases: [],
    sample: "q: rust & wasm\npage: 2\ntag: web\ntag: cli",
    inputs: [
        text_field("url", "Base URL", "Optional address to add the query to", Some("https://example.com/search")),
        choice("space", "Spaces", "HTML forms use +", &["%20", "+"]),
    ],
    output: MultilineText "URL",
    run: query_string,
}

fn query_string(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const SAFE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');
    let text = text(input)?;
    let mut pairs: Vec<(String, String)> = Vec::new();
    if text.trim_start().starts_with('{') {
        let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).map_err(|e| err(format!("the JSON is not valid: {e}")))?;
        for (name, value) in object {
            let values = match value { serde_json::Value::Array(all) => all, one => vec![one] };
            for v in values {
                pairs.push((name.clone(), match v {
                    serde_json::Value::String(s) => s,
                    serde_json::Value::Null => String::new(),
                    v if v.is_object() || v.is_array() => return Err(err(format!("`{name}` holds nested data, which has no standard query string form"))),
                    v => v.to_string(),
                }));
            }
        }
    } else {
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (name, value) = line.split_once([':', '=']).unwrap_or((line, ""));
            pairs.push((name.trim().into(), value.trim().into()));
        }
    }
    let plus = match pick(input, "space", "%20") { "%20" => false, "+" => true, other => return unsupported("space", other) };
    let code = |s: &str| { let out = utf8_percent_encode(s, SAFE).to_string(); if plus { out.replace("%20", "+") } else { out } };
    let query = pairs.iter().map(|(n, v)| format!("{}={}", code(n), code(v))).collect::<Vec<_>>().join("&");
    let base = param(input, "url");
    let (front, fragment) = base.split_once('#').map_or((base, String::new()), |(f, h)| (f, format!("#{h}")));
    let joint = if front.is_empty() { "" } else if !front.contains('?') { "?" } else if front.ends_with(['?', '&']) { "" } else { "&" };
    Ok(ToolOutput::text_only(format!("{front}{joint}{query}{fragment}")).with_meta("parameters", pairs.len().to_string()))
}

const TYPES: &[&str] = &["feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert"];

tool! {
    CommitMessageTool, Developer, "commit-message", "Conventional Commit Builder",
    "Write a commit message in the Conventional Commits format, with checks for length and wording.",
    keywords: ["git", "commit", "conventional commits", "semantic", "changelog"],
    aliases: [],
    sample: "add CSV chart maker",
    inputs: [
        choice("type", "Type", "`feat` adds a feature, `fix` mends a bug", TYPES),
        text_field("scope", "Scope", "Optional part of the code, such as `api`", None),
        area("body", "Details", "Optional: what changed and why. Long lines are wrapped", None),
        text_field("breaking", "Breaking Change", "Optional: what users must change", None),
        text_field("issues", "Closes", "Optional issue numbers such as `12, 40`", None),
    ],
    output: MultilineText "Commit Message",
    run: commit_message,
}

fn commit_message(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let subject = text(input)?.trim();
    if subject.contains('\n') {
        return Err(err("the summary must be one line; put the rest in the details"));
    }
    let kind = pick(input, "type", "feat");
    if !TYPES.contains(&kind) {
        return unsupported("type", kind);
    }
    let (scope, breaking) = (param(input, "scope"), param(input, "breaking"));
    if scope.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ':')) {
        return Err(err("the scope must be one word"));
    }
    let header = format!("{kind}{}{}: {}", if scope.is_empty() { String::new() } else { format!("({scope})") }, if breaking.is_empty() { "" } else { "!" }, subject.trim_end_matches('.'));
    let mut parts = vec![header.clone()];
    let body = param(input, "body");
    if !body.is_empty() {
        parts.push(body.lines().map(|l| wrap(l, 72)).collect::<Vec<_>>().join("\n"));
    }
    let mut footer = Vec::new();
    if !breaking.is_empty() {
        footer.push(format!("BREAKING CHANGE: {breaking}"));
    }
    for issue in param(input, "issues").split(',').map(|i| i.trim().trim_start_matches('#')).filter(|i| !i.is_empty()) {
        issue.parse::<u64>().map_err(|_| err(format!("`{issue}` is not an issue number")))?;
        footer.push(format!("Closes #{issue}"));
    }
    if !footer.is_empty() {
        parts.push(footer.join("\n"));
    }
    let length = header.chars().count();
    let out = ToolOutput::text_only(parts.join("\n\n")).with_meta("summary_length", length.to_string());
    let first = subject.split_whitespace().next().unwrap_or("").to_lowercase();
    Ok(if length > 72 {
        out.with_meta("warning", "the first line is over 72 characters, so many tools will cut it off")
    } else if ["added", "fixed", "changed", "updated", "removed", "adds", "fixes", "adding", "fixing"].contains(&first.as_str()) {
        out.with_meta("warning", format!("start with a command, such as `add` instead of `{first}`"))
    } else {
        out
    })
}

/// Breaks a line at spaces; a list item's later lines keep its indent.
fn wrap(line: &str, width: usize) -> String {
    let lead: String = line.chars().take_while(|c| *c == ' ').collect();
    let hang = if line.trim_start().starts_with(['-', '*']) { format!("{lead}  ") } else { lead.clone() };
    let (mut out, mut used) = (lead.clone(), lead.len());
    let mut empty = true;
    for word in line.split_whitespace() {
        let n = word.chars().count();
        if !empty && used + 1 + n > width {
            out.push('\n');
            out.push_str(&hang);
            used = hang.len();
        } else if !empty {
            out.push(' ');
            used += 1;
        }
        out.push_str(word);
        used += n;
        empty = false;
    }
    out
}

tool! {
    BranchNameTool, Developer, "branch-name", "Git Branch Name Generator",
    "Turn a task title into a clean, valid Git branch name.",
    keywords: ["git", "branch", "slug", "name", "ticket"],
    aliases: [],
    sample: "Fix: login button doesn't work on Safari (iOS)",
    inputs: [
        choice("prefix", "Prefix", "Kind of work", &["feature", "fix", "chore", "docs", "hotfix", "release", "none"]),
        text_field("ticket", "Ticket", "Optional, such as `APP-123`", None),
        number("max", "Longest Name", "20 to 200 characters", Some("60")),
    ],
    output: MultilineText "Branch Name",
    run: branch_name,
}

fn branch_name(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let title = strip_accents(text(input)?).replace(['\'', '’'], "").to_lowercase();
    let clean = |s: &str| s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let words = clean(&title);
    if words.is_empty() {
        return Err(err("the title needs at least one letter or digit"));
    }
    let max = int(input, "max", 60, 20, 200)? as usize;
    let prefix = pick(input, "prefix", "feature");
    if !["feature", "fix", "chore", "docs", "hotfix", "release", "none"].contains(&prefix) {
        return unsupported("prefix", prefix);
    }
    let mut name = if prefix == "none" { String::new() } else { format!("{prefix}/") };
    let ticket = clean(param(input, "ticket")).join("-");
    if !ticket.is_empty() {
        name.push_str(&ticket);
        name.push('-');
    }
    let start = name.len();
    for word in &words {
        let gap = if name.len() > start { "-" } else { "" };
        if name.len() + gap.len() + word.len() > max {
            if name.len() == start { name.push_str(&word[..word.len().min(max.saturating_sub(start).max(1))]) }
            break;
        }
        name.push_str(gap);
        name.push_str(word);
    }
    Ok(ToolOutput::text_only(format!("{name}\n\ngit switch -c {name}")).with_meta("name", name))
}

/// Rows of a reference list that contain every word of the search.
fn lookup(input: &ToolInput, rows: &[[String; 2]]) -> Result<ToolOutput, ToolError> {
    let query = param(input, "query").to_lowercase();
    let found: Vec<(&str, String)> = rows.iter().filter(|r| { let all = format!("{} {}", r[0], r[1]).to_lowercase(); query.split_whitespace().all(|w| all.contains(w)) }).map(|r| (r[0].as_str(), r[1].clone())).collect();
    if found.is_empty() {
        return Err(err(format!("nothing matches `{query}`; clear the search to see everything")));
    }
    Ok(ToolOutput::text_only(report(&found)).with_meta("shown", found.len().to_string()))
}

fn table(rows: &[(&str, &str)]) -> Vec<[String; 2]> {
    rows.iter().map(|(a, b)| [a.to_string(), b.to_string()]).collect()
}

tool! {
    HttpHeaderInfoTool, Developer, "http-header-info", "HTTP Headers Reference",
    "Look up what common HTTP request and response headers do.",
    keywords: ["http", "headers", "reference", "cors", "cache", "security"],
    aliases: [],
    sample: "",
    inputs: [text_field("query", "Search", "Part of a name or purpose, such as `cache`. Blank lists all", None)],
    output: MultilineText "Headers",
    run: http_header_info,
}

fn http_header_info(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    lookup(input, &table(&[
        ("Accept", "Content types the client can read"),
        ("Accept-Encoding", "Compression the client can read, such as gzip or br"),
        ("Accept-Language", "Languages the reader prefers"),
        ("Access-Control-Allow-Credentials", "CORS: lets a page send cookies to another site"),
        ("Access-Control-Allow-Headers", "CORS: request headers another site may send"),
        ("Access-Control-Allow-Methods", "CORS: methods another site may use"),
        ("Access-Control-Allow-Origin", "CORS: which site may read the response"),
        ("Access-Control-Max-Age", "CORS: how long a browser may cache a preflight answer"),
        ("Age", "Seconds a cached response has spent in a proxy"),
        ("Allow", "Methods a resource supports, sent with status 405"),
        ("Authorization", "Credentials, such as a Bearer token or Basic login"),
        ("Cache-Control", "Cache rules, such as no-store or max-age=3600"),
        ("Connection", "Keeps the connection open or closes it (HTTP/1.1 only)"),
        ("Content-Disposition", "Shows content in the page or downloads it under a file name"),
        ("Content-Encoding", "Compression used on the body"),
        ("Content-Length", "Size of the body in bytes"),
        ("Content-Security-Policy", "Security: where scripts, styles, and images may load from"),
        ("Content-Type", "Media type and character set of the body"),
        ("Cookie", "Cookies the browser sends back to the site"),
        ("Cross-Origin-Embedder-Policy", "Security: requires permission for resources from other sites"),
        ("Cross-Origin-Opener-Policy", "Security: separates a page from windows of other sites"),
        ("Cross-Origin-Resource-Policy", "Security: which sites may load this resource"),
        ("Date", "When the response was made"),
        ("ETag", "Version label of a resource, used to check a cache"),
        ("Expires", "Date after which a cached copy is old; Cache-Control overrides it"),
        ("Host", "Domain name the client wants"),
        ("If-Match", "Applies a change only if the ETag still matches"),
        ("If-Modified-Since", "Asks for the body only if it changed after a date"),
        ("If-None-Match", "Asks for the body only if the cached ETag is old"),
        ("Last-Modified", "When the resource last changed"),
        ("Link", "Related resources, such as preloads or next pages"),
        ("Location", "Address to go to after a redirect or a 201"),
        ("Origin", "Site that started the request"),
        ("Permissions-Policy", "Security: browser features a page may use, such as the camera"),
        ("Range", "Asks for part of a file, such as bytes=0-999"),
        ("Referer", "Page that linked to this request"),
        ("Referrer-Policy", "Security: how much of the address Referer shares"),
        ("Retry-After", "How long to wait after a 429 or 503"),
        ("Server", "Software that answered"),
        ("Set-Cookie", "Stores a cookie; add Secure, HttpOnly, and SameSite"),
        ("Strict-Transport-Security", "Security: tells browsers to use only HTTPS"),
        ("Transfer-Encoding", "Sends the body in chunks (HTTP/1.1 only)"),
        ("Upgrade", "Switches protocol, such as to WebSocket"),
        ("User-Agent", "Browser or program making the request"),
        ("Vary", "Request headers that change the response, so caches keep each version"),
        ("WWW-Authenticate", "How to log in, sent with status 401"),
        ("X-Content-Type-Options", "Security: nosniff stops browsers guessing the type"),
        ("X-Forwarded-For", "Client address added by proxies; clients can fake it"),
        ("X-Forwarded-Proto", "Whether the client used http or https before the proxy"),
        ("X-Frame-Options", "Security: blocks framing; frame-ancestors in CSP replaces it"),
    ]))
}

tool! {
    GitCommandsTool, Developer, "git-commands", "Git Command Finder",
    "Search everyday Git commands by what you want to do.",
    keywords: ["git", "commands", "cheat sheet", "undo", "branch", "reference"],
    aliases: [],
    sample: "",
    inputs: [text_field("query", "Search", "What you want to do, such as `undo commit`. Blank lists all", None)],
    output: MultilineText "Commands",
    run: git_commands,
}

fn git_commands(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    lookup(input, &table(&[
        ("git init", "Start a repository in this folder"),
        ("git clone <url>", "Copy a remote repository"),
        ("git status", "See changed and staged files"),
        ("git add -p", "Choose which changes to stage"),
        ("git commit -m \"<message>\"", "Commit the staged changes"),
        ("git commit --amend", "Edit the last commit (rewrites it; avoid after pushing)"),
        ("git diff", "See changes that are not staged"),
        ("git diff --staged", "See changes that are staged"),
        ("git log --oneline --graph --all", "See history as a compact graph"),
        ("git log -p -- <file>", "See every change to a file"),
        ("git blame <file>", "See who last changed each line"),
        ("git show <commit>", "See what a commit changed"),
        ("git switch <branch>", "Change to a branch"),
        ("git switch -c <branch>", "Create a branch and change to it"),
        ("git branch -d <branch>", "Delete a merged local branch"),
        ("git branch -m <name>", "Rename the current branch"),
        ("git push origin --delete <branch>", "Delete a remote branch"),
        ("git merge <branch>", "Merge a branch into the current one"),
        ("git merge --abort", "Cancel a merge that has conflicts"),
        ("git rebase <branch>", "Replay your commits on another branch (rewrites them)"),
        ("git rebase -i HEAD~<n>", "Edit, join, or reorder the last n commits (rewrites them)"),
        ("git cherry-pick <commit>", "Copy one commit to this branch"),
        ("git fetch --prune", "Update remote branches and forget deleted ones"),
        ("git pull --ff-only", "Update this branch only if no merge is needed"),
        ("git push -u origin HEAD", "Push this branch for the first time"),
        ("git push --force-with-lease", "Overwrite the remote branch unless someone else pushed"),
        ("git stash -u", "Put changes aside, new files included"),
        ("git stash pop", "Bring back the last stashed changes"),
        ("git restore <file>", "Undo unstaged changes in a file (they are lost)"),
        ("git restore --staged <file>", "Unstage a file and keep its changes"),
        ("git reset --soft HEAD~1", "Undo the last commit and keep its changes staged"),
        ("git reset --hard HEAD~1", "Undo the last commit and delete its changes"),
        ("git revert <commit>", "Undo a pushed commit with a new commit"),
        ("git reflog", "Find lost commits and earlier branch positions"),
        ("git clean -nd", "List untracked files that a clean would delete"),
        ("git tag -a <name> -m \"<message>\"", "Mark a release with a tag"),
        ("git push origin <tag>", "Push a tag"),
        ("git remote -v", "See remote addresses"),
        ("git bisect start", "Search history for the commit that broke something"),
        ("git worktree add <path> <branch>", "Check out a second branch in another folder"),
    ]))
}

/// Name, pattern, text that matches, and text that does not.
const PATTERNS: &[(&str, &str, &str, &str)] = &[
    ("Email (simple)", r"^[^\s@]+@[^\s@]+\.[^\s@]+$", "ana@example.com", "ana@example"),
    ("URL", r"^https?://[^\s/$.?#][^\s]*$", "https://example.com/a?b=1", "example.com"),
    ("Domain name", r"^(?:[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}$", "sub.example.com", "-bad.com"),
    ("IPv4 address", r"^(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.|$)){4}$", "192.168.1.1", "256.1.1.1"),
    ("CIDR range", r"^(?:\d{1,3}\.){3}\d{1,3}/(?:3[0-2]|[12]?\d)$", "10.0.0.0/8", "10.0.0.0/33"),
    ("MAC address", r"^(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}$", "00:1A:2b:3c:4D:5e", "00:1A:2b:3c:4D"),
    ("UUID", r"^[0-9a-fA-F]{8}-(?:[0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}$", "123e4567-e89b-12d3-a456-426614174000", "123e4567"),
    ("Date YYYY-MM-DD", r"^\d{4}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12]\d|3[01])$", "2027-01-31", "2027-13-01"),
    ("Time 24-hour", r"^(?:[01]\d|2[0-3]):[0-5]\d(?::[0-5]\d)?$", "23:59", "24:00"),
    ("ISO 8601 date and time", r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$", "2027-01-01T09:30:00Z", "2027-01-01 09:30"),
    ("Hex colour", r"^#(?:[0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$", "#EA580C", "#EA580"),
    ("Slug", r"^[a-z0-9]+(?:-[a-z0-9]+)*$", "my-first-post", "My Post"),
    ("Phone (E.164)", r"^\+[1-9]\d{6,14}$", "+447911123456", "07911 123456"),
    ("Whole number", r"^[+-]?\d+$", "-42", "4.2"),
    ("Decimal number", r"^[+-]?(?:\d+\.?\d*|\.\d+)$", "-3.14", "3,14"),
    ("Number with thousands", r"^\d{1,3}(?:,\d{3})*(?:\.\d+)?$", "1,234,567.89", "12,34"),
    ("Semantic version", r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$", "1.2.3-beta.1", "1.2"),
    ("HTML tag", r"<[a-zA-Z][^>]*>", "<p class=\"a\">", "a < b"),
    ("Trailing spaces", r"(?m)[ \t]+$", "end  ", "end"),
    ("Blank lines", r"(?m)^\s*$", "", "text"),
    ("US ZIP code", r"^\d{5}(?:-\d{4})?$", "90210-1234", "9021"),
    ("UK postcode", r"^[A-Z]{1,2}\d[A-Z\d]? ?\d[A-Z]{2}$", "SW1A 1AA", "SW1A"),
    ("Hashtag", r"#\w+", "#rust", "rust"),
    ("Quoted text", r#""(?:[^"\\]|\\.)*""#, r#"say "hi""#, "say hi"),
];

tool! {
    RegexLibraryTool, Developer, "regex-library", "Regex Library",
    "Find tested regular expressions for common formats, each with an example that matches.",
    keywords: ["regex", "library", "patterns", "email", "url", "date", "validation"],
    aliases: [],
    sample: "",
    inputs: [text_field("query", "Search", "Such as `email` or `date`. Blank lists all", None)],
    output: MultilineText "Patterns",
    run: regex_library,
}

fn regex_library(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let query = param(input, "query").to_lowercase();
    let found: Vec<String> = PATTERNS.iter().filter(|p| query.split_whitespace().all(|w| p.0.to_lowercase().contains(w))).map(|(name, pattern, yes, no)| format!("{name}\n  {pattern}\n  matches `{yes}`, not `{no}`")).collect();
    if found.is_empty() {
        return Err(err(format!("nothing matches `{query}`; clear the search to see everything")));
    }
    Ok(ToolOutput::text_only(found.join("\n\n")).with_meta("shown", found.len().to_string()))
}

tool! {
    AsciiTableTool, Developer, "ascii-table", "ASCII Table",
    "See every ASCII character with its decimal, hexadecimal, and octal code, or search for one.",
    keywords: ["ascii", "table", "character codes", "control characters", "hex", "octal"],
    aliases: [],
    sample: "",
    inputs: [text_field("query", "Find", "A character, a code such as 65 or 0x41, or a name such as `escape`. Blank lists all", None)],
    output: MultilineText "Table",
    run: ascii_table,
}

fn ascii_table(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const CONTROL: [&str; 32] = [
        "NUL null", "SOH start of heading", "STX start of text", "ETX end of text", "EOT end of transmission", "ENQ enquiry", "ACK acknowledge", "BEL bell \\a",
        "BS backspace \\b", "HT tab \\t", "LF line feed \\n", "VT vertical tab \\v", "FF form feed \\f", "CR carriage return \\r", "SO shift out", "SI shift in",
        "DLE data link escape", "DC1 XON", "DC2 device control 2", "DC3 XOFF", "DC4 device control 4", "NAK negative acknowledge", "SYN synchronous idle", "ETB end of block",
        "CAN cancel", "EM end of medium", "SUB substitute", "ESC escape \\e", "FS file separator", "GS group separator", "RS record separator", "US unit separator",
    ];
    let name = |c: u8| match c { 0..=31 => CONTROL[c as usize].to_string(), 32 => "space".into(), 127 => "DEL delete".into(), _ => (c as char).to_string() };
    let raw = input.param("query").unwrap_or("");
    let query = if raw == " " { raw } else { raw.trim() };
    let code = query.strip_prefix("0x").map_or_else(|| query.parse().ok().filter(|_| query.len() > 1), |h| u8::from_str_radix(h, 16).ok());
    let lines: Vec<String> = (0..128u8)
        .filter(|c| query.is_empty() || Some(*c) == code || query.len() == 1 && query.as_bytes()[0] == *c || query.len() > 1 && code.is_none() && name(*c).to_lowercase().contains(&query.to_lowercase()))
        .map(|c| format!("{c:>3}  0x{c:02X}  {c:03o}  {}", name(c)))
        .collect();
    if lines.is_empty() {
        return Err(err(format!("`{query}` is not in the ASCII table")));
    }
    Ok(ToolOutput::text_only(format!("Dec  Hex   Oct  Character\n{}", lines.join("\n"))).with_meta("shown", lines.len().to_string()))
}

tool! {
    CaptionFormatTool, Social, "caption-format", "Caption & Line Break Formatter",
    "Tidy a caption and keep its blank lines where apps such as Instagram remove them, by adding an invisible character to each.",
    keywords: ["caption", "instagram", "line break", "spacing", "hashtags", "bio"],
    aliases: [("line-breaks", "Keep blank lines in a social caption", [])],
    sample: "New recipe is up!  \n\nLink in bio.\n\n\n#baking #bread #baking",
    inputs: [
        choice("breaks", "Blank Lines", "`invisible` adds a hidden character, `dot` a visible one, `plain` leaves them empty", &["invisible", "dot", "plain"]),
        choice("hashtags", "Hashtags", "`end` moves them below the text and drops repeats", &["keep", "end", "remove"]),
    ],
    output: MultilineText "Caption",
    run: caption_format,
}

fn caption_format(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let blank = match pick(input, "breaks", "invisible") { "invisible" => "\u{2800}", "dot" => ".", "plain" => "", other => return unsupported("breaks", other) };
    let mode = pick(input, "hashtags", "keep");
    let mut text = text(input)?.to_string();
    let (mut tags, mut seen) = (Vec::new(), HashSet::new());
    if mode != "keep" {
        let tag = Regex::new(r"(^|\s)(#[\p{L}\p{M}\p{N}_]+)").map_err(failed)?;
        text = tag.replace_all(&text, |c: &regex::Captures| { if seen.insert(c[2].to_lowercase()) { tags.push(c[2].to_string()) } c[1].to_string() }).into_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) { continue }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) { lines.pop(); }
    match mode {
        "end" if !tags.is_empty() => lines.extend([String::new(), tags.join(" ")]),
        "keep" | "end" | "remove" => {}
        other => return unsupported("hashtags", other),
    }
    let out = lines.iter().map(|l| if l.is_empty() { blank } else { l }).collect::<Vec<_>>().join("\n");
    let count = out.chars().count();
    let result = ToolOutput::text_only(out).with_meta("characters", count.to_string());
    Ok(if count > 2200 { result.with_meta("warning", "Instagram allows 2,200 characters in a caption") } else { result })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::util::testing::*;

    #[test]
    fn text_helpers() {
        has("repeated-phrases", "At the end we ship. At THE end we rest. end we.", &[], &["   2  at the end\n   2  the end we"]);
        has("repeated-phrases", "one two. three one two three", &[("words", "2")], &["2  one two"]);
        bad("repeated-phrases", "a b", &[("words", "1")]);
        let o = call("show-whitespace", "a b\t \r\n\u{200b}", &[]).unwrap();
        assert_eq!(o.text.unwrap(), "a·b→\t·␍¶\n[U+200B]");
        assert_eq!((&*o.metadata["line_endings"], &*o.metadata["trailing_space_lines"]), ("CRLF", "1"));
        assert_eq!(out("caption-format", "\nHi  there \n\n\n#a x #A\n", &[("hashtags", "end")]), "Hi there\n\u{2800}\nx\n\u{2800}\n#a");
        bad("caption-format", "x", &[("hashtags", "no")]);
    }

    #[test]
    fn developer_helpers() {
        assert_eq!(out("regex-split", "a, b;c,,d", &[]), "a\nb\nc\nd");
        assert_eq!(out("regex-split", "a1b2", &[("pattern", r"\d"), ("separators", "keep")]), "a\n1\nb\n2");
        bad("regex-split", "a", &[("pattern", "(")]);
        has("github-url", "https://github.com/rust-lang/rust/blob/master/src/version#L1-L3", &[], &["raw.githubusercontent.com/rust-lang/rust/master/src/version", ": 1-3", "git@github.com:rust-lang/rust.git"]);
        has("github-url", "git@github.com:a/b.c.git", &[], &["Repository   : b.c\n"]);
        has("github-url", "https://github.com/a/b/pull/12/files", &[], &["Pull request : 12"]);
        bad("github-url", "https://gitlab.com/a/b", &[]);
        bad("github-url", "https://github.com/a", &[]);
        has("ip-convert", "3232235786", &[], &["192.168.1.10", "0xC0A8010A", "11000000.10101000.00000001.00001010", "10.1.168.192.in-addr.arpa", "private"]);
        has("ip-convert", "0xC0A8010A", &[], &["192.168.1.10"]);
        has("ip-convert", "2001:db8::1", &[], &["2001:0db8:0000", "documentation", "42540766411282592856903984951653826561"]);
        bad("ip-convert", "256.1.1.1", &[]);
        assert_eq!(out("query-string", "q: a & b\ntag: é", &[("url", "https://x.y/?p=1#top")]), "https://x.y/?p=1&q=a%20%26%20b&tag=%C3%A9#top");
        assert_eq!(out("query-string", r#"{"a":[1,true],"b":"x y","c":null}"#, &[("space", "+")]), "a=1&a=true&b=x+y&c=");
        bad("query-string", r#"{"a":{"b":1}}"#, &[]);
        assert_eq!(out("commit-message", "add charts.", &[("scope", "web"), ("breaking", "old API gone"), ("issues", "#4, 5"), ("body", "- a b")]), "feat(web)!: add charts\n\n- a b\n\nBREAKING CHANGE: old API gone\nCloses #4\nCloses #5");
        assert!(call("commit-message", "added x", &[]).unwrap().metadata.contains_key("warning"));
        bad("commit-message", "x", &[("issues", "abc")]);
        assert_eq!(call("branch-name", "Fix: café doesn't work (iOS)", &[("prefix", "fix"), ("ticket", "APP-12")]).unwrap().metadata["name"], "fix/APP-12-fix-cafe-doesnt-work-ios");
        assert_eq!(call("branch-name", "one two three four", &[("max", "20")]).unwrap().metadata["name"], "feature/one-two");
        bad("branch-name", "!!!", &[]);
    }

    #[test]
    fn references() {
        has("http-header-info", "", &[("query", "cors origin")], &["Access-Control-Allow-Origin"]);
        has("git-commands", "", &[("query", "undo commit")], &["git revert"]);
        bad("git-commands", "", &[("query", "zzz")]);
        for (name, pattern, yes, no) in PATTERNS {
            let re = Regex::new(pattern).unwrap();
            assert!(re.is_match(yes), "{name} should match {yes}");
            assert!(!re.is_match(no), "{name} should not match {no}");
        }
        assert_eq!(out("ascii-table", "", &[]).lines().count(), 129);
        has("ascii-table", "", &[("query", "0x41")], &[" 65  0x41  101  A"]);
        has("ascii-table", "", &[("query", "escape")], &["0x1B"]);
        bad("ascii-table", "", &[("query", "é")]);
    }
}
