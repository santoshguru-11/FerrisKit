//! Text editing, extraction, conversion, and cipher tools.
use super::data_ext::{read_table, DELIMITERS};
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};
use htmd::node::Node;
use htmd::options::{NestingDepthLimit, Options as HtmlOptions};
use htmd::HtmlToMarkdown;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use regex::{Regex, RegexBuilder};
use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

tool! {
    FindReplaceTool, Text, "find-replace", "Find & Replace",
    "Replace text everywhere, by exact match or regular expression with capture groups ($1), optional case and whole-word matching.",
    keywords: ["find", "replace", "search", "substitute", "regex", "sed"],
    aliases: [],
    sample: "The colour of the harbour. Colour matters.",
    inputs: [
        text_field("find", "Find", "Text or pattern to look for", Some("colour")),
        text_field("replace", "Replace With", "Leave blank to delete matches. In regex mode, $1 inserts a group and \\n a line break", Some("color")),
        choice("mode", "Mode", "Exact text or a regular expression", &["text", "regex"]),
        choice("case", "Case", "Whether capital letters must match", &["match", "ignore"]),
        choice("whole_word", "Whole Words", "Skip matches inside longer words", &["no", "yes"]),
    ],
    output: MultilineText "Result",
    run: find_replace,
}

fn find_replace(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let find = input.param("find").unwrap_or("");
    if find.is_empty() {
        return Err(err("enter the text to find"));
    }
    let regex_mode = param(input, "mode") == "regex";
    let replace = input.param("replace").unwrap_or("");
    let replace = if regex_mode { unescape(replace) } else { replace.to_string() };
    let pattern = if regex_mode { find.to_string() } else { regex::escape(find) };
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(param(input, "case") == "ignore")
        .multi_line(true)
        .build()
        .map_err(|e| err(format!("invalid pattern: {e}")))?;
    let whole = param(input, "whole_word") == "yes";
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');

    let (mut out, mut last, mut count) = (String::new(), 0, 0usize);
    for caps in re.captures_iter(text) {
        let Some(m) = caps.get(0) else { continue };
        if whole && (is_word(text[..m.start()].chars().next_back()) || is_word(text[m.end()..].chars().next())) {
            continue;
        }
        out.push_str(&text[last..m.start()]);
        if regex_mode { caps.expand(&replace, &mut out) } else { out.push_str(&replace) }
        last = m.end();
        count += 1;
    }
    out.push_str(&text[last..]);
    Ok(ToolOutput::text_only(out).with_meta("replacements", count.to_string()))
}

tool! {
    TextExtractTool, Text, "text-extract", "Extract Emails, URLs & Numbers",
    "Pull every email address, link, phone-like number, number, hashtag, or @mention out of any text, one per line.",
    keywords: ["extract", "email", "url", "link", "phone", "number", "scrape"],
    aliases: [
        ("extract-emails", "List the email addresses in a text", [("kind", "emails")]),
        ("extract-urls", "List the links in a text", [("kind", "urls")]),
        ("extract-phones", "List the phone-like numbers in a text", [("kind", "phones")]),
        ("extract-numbers", "List the numbers in a text", [("kind", "numbers")]),
        ("extract-hashtags", "List the hashtags in a text", [("kind", "hashtags")]),
        ("extract-mentions", "List the @mentions in a text", [("kind", "mentions")]),
    ],
    sample: "Write to ana@example.com or call +1 (555) 010-2000. Details: https://example.com/a?b=1. Price: 1,299.50",
    inputs: [
        choice("kind", "Extract", "What to look for", &["emails", "urls", "phones", "numbers", "hashtags", "mentions"]),
        choice("unique", "Remove Duplicates", "List each value once", &["yes", "no"]),
    ],
    output: MultilineText "Matches",
    run: text_extract,
}

fn text_extract(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let kind = pick(input, "kind", "emails");
    let pattern = match kind {
        "emails" => r"(?i)[a-z0-9._%+\-]+@[a-z0-9](?:[a-z0-9\-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9\-]*[a-z0-9])?)*\.[a-z]{2,}",
        "urls" => r#"(?i)(?:https?://|www\.)[^\s<>"`{}|\\^]+"#,
        "phones" => r"\+?\(?\d[\d ().\-]{5,}\d",
        "numbers" => r"[-+]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?(?:[eE][-+]?\d+)?",
        "hashtags" => r"#[\p{L}\p{N}_]*[\p{L}_][\p{L}\p{M}\p{N}_]*",
        "mentions" => r"@[A-Za-z0-9_](?:[A-Za-z0-9_.\-]*[A-Za-z0-9_])?",
        other => return unsupported("kind", other),
    };
    let re = Regex::new(pattern).map_err(failed)?;
    let unique = pick(input, "unique", "yes") == "yes";
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for m in re.find_iter(text) {
        let mut value = m.as_str();
        match kind {
            "urls" => value = trim_url(value),
            "phones" if !looks_like_phone(value) => continue,
            // Skips addresses such as a@b.com and links such as /page#part.
            "hashtags" | "mentions" if text[..m.start()].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '/' | '&' | '.' | '_' | '-' | '=' | '?')) => continue,
            // `2024-01` is two numbers, not 2024 and -1.
            "numbers" if value.starts_with(['-', '+']) && text[..m.start()].ends_with(|c: char| c.is_alphanumeric()) => value = &value[1..],
            _ => {}
        }
        if !unique || seen.insert(value) {
            found.push(value);
        }
    }
    Ok(ToolOutput::text_only(found.join("\n")).with_meta("found", found.len().to_string()))
}

/// Drops sentence punctuation after a link, keeping brackets that belong to it.
fn trim_url(mut url: &str) -> &str {
    while let Some(c) = url.chars().next_back() {
        let unmatched = |open: char, close: char| c == close && url.matches(close).count() > url.matches(open).count();
        if matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_') || unmatched('(', ')') || unmatched('[', ']') {
            url = &url[..url.len() - c.len_utf8()];
        } else {
            break;
        }
    }
    url
}

fn looks_like_phone(value: &str) -> bool {
    let digits = value.chars().filter(char::is_ascii_digit).count();
    let parts: Vec<&str> = value.split(['.', '-']).collect();
    let date = parts.len() == 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) && (parts[0].len() == 4 || parts[2].len() == 4) && parts[1].len() <= 2;
    let decimal = value.matches('.').count() == 1 && value.chars().all(|c| c.is_ascii_digit() || c == '.');
    let ip = value.parse::<std::net::Ipv4Addr>().is_ok();
    (7..=15).contains(&digits) && !date && !decimal && !ip && (digits >= 10 || value.chars().any(|c| !c.is_ascii_digit()))
}

tool! {
    TextCleanTool, Text, "text-clean", "Text Cleaner",
    "Clean pasted text: remove invisible characters, straighten curly quotes and dashes, tidy spaces and blank lines, or strip accents.",
    keywords: ["clean", "invisible", "zero-width", "smart quotes", "whitespace", "accents", "diacritics"],
    aliases: [("remove-accents", "Turn accented letters into plain ones (é to e)", [("mode", "accents")])],
    sample: "“Smart quotes”  and\u{a0}odd   spaces…\n\n\n\nZero\u{200b}width — gone.",
    inputs: [choice("mode", "Clean", "`all` does everything except accents", &["all", "invisible", "quotes", "spaces", "accents"])],
    output: MultilineText "Cleaned Text",
    run: text_clean,
}

fn text_clean(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let mode = pick(input, "mode", "all");
    let out = match mode {
        "all" => tidy_spaces(&straighten(&strip_invisible(text))),
        "invisible" => strip_invisible(text),
        "quotes" => straighten(text),
        "spaces" => tidy_spaces(text),
        "accents" => strip_accents(text),
        other => return unsupported("mode", other),
    };
    let (before, after) = (text.chars().count(), out.chars().count());
    Ok(ToolOutput::text_only(out).with_meta("characters_before", before.to_string()).with_meta("characters_after", after.to_string()))
}

/// Keeps the zero-width joiners, which emoji and several scripts need.
fn strip_invisible(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'))
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect()
}

fn straighten(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '“' | '”' | '„' | '‟' | '«' | '»' => out.push('"'),
            '‘' | '’' | '‚' | '‛' | '‹' | '›' => out.push('\''),
            '–' | '—' | '‒' | '―' | '‐' | '‑' => out.push('-'),
            '…' => out.push_str("..."),
            _ => out.push(c),
        }
    }
    out
}

fn tidy_spaces(s: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in s.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !(line.is_empty() && out.last().is_none_or(String::is_empty)) {
            out.push(line);
        }
    }
    out.join("\n").trim_end().to_string()
}

/// Only removes Latin-style accents, so Indic and other scripts stay readable.
pub fn strip_accents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfd().filter(|c| !matches!(c, '\u{300}'..='\u{36f}')) {
        match c {
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'Æ' => out.push_str("AE"),
            'œ' => out.push_str("oe"),
            'Œ' => out.push_str("OE"),
            'þ' => out.push_str("th"),
            'Þ' => out.push_str("Th"),
            'ø' => out.push('o'),
            'Ø' => out.push('O'),
            'đ' | 'ð' => out.push('d'),
            'Đ' | 'Ð' => out.push('D'),
            'ł' => out.push('l'),
            'Ł' => out.push('L'),
            'ı' => out.push('i'),
            _ => out.push(c),
        }
    }
    out.nfc().collect()
}

tool! {
    LineJoinTool, Text, "line-join", "Join & Split Lines",
    "Join lines into one with any separator and optional quotes, or split text into lines. Handy for SQL lists and CSV rows.",
    keywords: ["join", "split", "lines", "separator", "comma", "list"],
    aliases: [("line-split", "Split text into lines at a separator", [("mode", "split")])],
    sample: "apple\nbanana\ncherry",
    inputs: [
        choice("mode", "Mode", "Join lines or split text", &["join", "split"]),
        text_field("separator", "Separator", "Text between items. \\t is a tab and \\n a line break", Some(", ")),
        choice("quote", "Quote Items", "Wrap every item in quotes", &["none", "single", "double"]),
    ],
    output: MultilineText "Result",
    run: line_join,
}

fn line_join(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let separator = unescape(input.param("separator").unwrap_or(", "));
    let split = param(input, "mode") == "split";
    let items: Vec<&str> = if split {
        // `a,b` should split on the default `, ` too.
        match separator.trim() {
            "" if separator.contains(['\n', '\t']) => text.split(separator.as_str()).collect(),
            "" => text.split_whitespace().collect(),
            sep => text.split(sep).collect(),
        }
    } else {
        text.lines().collect()
    };
    let items: Vec<String> = items
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| match param(input, "quote") {
            "single" => format!("'{}'", s.replace('\'', "''")),
            "double" => format!("\"{}\"", s.replace('"', "\"\"")),
            _ => s.to_string(),
        })
        .collect();
    Ok(ToolOutput::text_only(items.join(if split { "\n" } else { &separator })).with_meta("items", items.len().to_string()))
}

tool! {
    HtmlToMarkdownTool, Text, "html-to-markdown", "HTML to Markdown",
    "Convert HTML to clean Markdown, or strip all tags and keep only the readable text. Scripts and styles are dropped.",
    keywords: ["html", "markdown", "convert", "strip", "tags", "plain text"],
    aliases: [("strip-html", "Remove HTML tags and keep the text", [("mode", "text")])],
    sample: "<h1>Hello</h1><p>A <strong>bold</strong> <a href=\"https://example.com\">link</a> &amp; a list:</p><ul><li>One</li><li>Two</li></ul>",
    inputs: [choice("mode", "Output", "Markdown or plain text", &["markdown", "text"])],
    output: MultilineText "Result",
    run: html_to_markdown,
}

const HTML_DEPTH: usize = 200;

/// The HTML parser takes quadratic time on deep nesting, so this rejects it before parsing.
/// Tags that HTML closes by itself, such as `<p>` and `<li>`, are not counted.
fn check_nesting(html: &str) -> Result<(), ToolError> {
    const SELF_CLOSING: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr", "p", "li", "dt", "dd", "tr", "td", "th", "tbody",
        "thead", "tfoot", "option", "optgroup", "colgroup", "rt", "rp",
    ];
    let (mut open, mut depth) = (HashMap::new(), 0);
    for tag in html.split('<').skip(1) {
        let (closing, rest) = tag.strip_prefix('/').map_or((false, tag), |r| (true, r));
        let name: String = rest.chars().take_while(char::is_ascii_alphanumeric).take(20).collect::<String>().to_ascii_lowercase();
        if name.is_empty() || SELF_CLOSING.contains(&name.as_str()) {
            continue;
        }
        let count = open.entry(name).or_insert(0u32);
        if !closing {
            *count += 1;
            depth += 1;
        } else if *count > 0 {
            *count -= 1;
            depth -= 1;
        }
        if depth > 2000 {
            return Err(err("the HTML is nested too deeply"));
        }
    }
    Ok(())
}

fn html_to_markdown(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let html = text(input)?;
    check_nesting(html)?;
    let options = HtmlOptions { nesting_depth_limit: NestingDepthLimit::Error(HTML_DEPTH as _), ..Default::default() };
    let converter = HtmlToMarkdown::builder().options(options).skip_tags(vec!["script", "style", "head", "noscript", "template"]).build();
    let tree = converter.html_to_tree(html).map_err(failed)?;
    let markdown = converter.convert(&tree).map_err(|e| err(format!("HTML is nested too deeply: {e}")))?;
    let out = match pick(input, "mode", "markdown") {
        "markdown" => markdown,
        "text" => {
            let mut out = String::new();
            plain_text(&tree.root(), 0, false, &mut out);
            out.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_string()
        }
        other => return unsupported("mode", other),
    };
    Ok(ToolOutput::text_only(out.clone()).with_meta("characters", out.chars().count().to_string()))
}

fn plain_text(node: &Node, depth: usize, pre: bool, out: &mut String) {
    if depth > HTML_DEPTH + 2 {
        return;
    }
    if let Some(text) = node.text() {
        let text: &str = &text;
        if pre {
            out.push_str(text);
            return;
        }
        if text.starts_with(char::is_whitespace) && !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(&text.split_whitespace().collect::<Vec<_>>().join(" "));
        if text.ends_with(char::is_whitespace) && !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        return;
    }
    let tag = node.tag_name().unwrap_or("").to_string();
    let gap = match tag.as_str() {
        "script" | "style" | "head" | "noscript" | "template" => return,
        "br" => return out.push('\n'),
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "table" | "blockquote" | "pre" | "dl" => 2,
        "div" | "li" | "tr" | "section" | "article" | "header" | "footer" | "main" | "nav" | "aside" | "figure" | "figcaption" | "form" | "hr" | "dt" | "dd" | "address" => 1,
        "td" | "th" => 0,
        _ => {
            node.children().iter().for_each(|c| plain_text(&c, depth + 1, pre, out));
            return;
        }
    };
    if gap == 0 {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\t');
        }
        node.children().iter().for_each(|c| plain_text(&c, depth + 1, pre, out));
        return;
    }
    line_break(out, gap);
    node.children().iter().for_each(|c| plain_text(&c, depth + 1, pre || tag == "pre", out));
    line_break(out, gap);
}

/// Ends the current block with `lines` line breaks, without piling up blank lines.
fn line_break(out: &mut String, lines: usize) {
    if out.is_empty() {
        return;
    }
    out.truncate(out.trim_end_matches([' ', '\t']).len());
    let present = out.len() - out.trim_end_matches('\n').len();
    out.push_str(&"\n".repeat(lines.saturating_sub(present)));
}

tool! {
    MarkdownTableTool, Text, "markdown-table", "Markdown Table Generator",
    "Turn CSV, TSV, or cells pasted from a spreadsheet into an aligned Markdown table.",
    keywords: ["markdown", "table", "csv", "tsv", "github", "excel"],
    aliases: [("csv-to-markdown", "Convert CSV to a Markdown table", [])],
    sample: "Tool,Language,Stars\nfk,Rust,120\njq,C,30000",
    inputs: [
        choice("align", "Alignment", "`auto` right-aligns columns of numbers", &["auto", "left", "center", "right"]),
        choice("delimiter", "Delimiter", "Character between cells", DELIMITERS),
    ],
    output: MultilineText "Markdown Table",
    run: markdown_table,
}

fn markdown_table(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    let align = pick(input, "align", "auto");
    if !["auto", "left", "center", "right"].contains(&align) {
        return unsupported("alignment", align);
    }
    let cell = |s: &String| s.trim().replace('|', "\\|").replace("\r\n", "<br>").replace('\n', "<br>");
    let rows: Vec<Vec<String>> = std::iter::once(&table.headers).chain(&table.rows).map(|r| r.iter().map(cell).collect()).collect();
    let columns = table.headers.len();
    let widths: Vec<usize> = (0..columns).map(|c| rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0).max(3)).collect();
    let aligns: Vec<&str> = (0..columns)
        .map(|c| {
            let numeric = || table.rows.iter().map(|r| r[c].trim()).filter(|v| !v.is_empty()).all(|v| v.parse::<f64>().is_ok());
            match align {
                "auto" if !table.rows.is_empty() && numeric() => "right",
                "auto" => "none",
                other => other,
            }
        })
        .collect();
    let line = |r: &Vec<String>| {
        let cells: Vec<String> = r
            .iter()
            .enumerate()
            .map(|(c, v)| {
                let pad = widths[c] - v.chars().count();
                let left = match aligns[c] { "right" => pad, "center" => pad / 2, _ => 0 };
                format!("{}{v}{}", " ".repeat(left), " ".repeat(pad - left))
            })
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let rule: Vec<String> = (0..columns)
        .map(|c| match aligns[c] {
            "left" => format!(":{}", "-".repeat(widths[c] - 1)),
            "center" => format!(":{}:", "-".repeat(widths[c] - 2)),
            "right" => format!("{}:", "-".repeat(widths[c] - 1)),
            _ => "-".repeat(widths[c]),
        })
        .collect();
    let mut out = vec![line(&rows[0]), format!("| {} |", rule.join(" | "))];
    out.extend(rows[1..].iter().map(line));
    Ok(ToolOutput::text_only(out.join("\n")).with_meta("rows", table.rows.len().to_string()).with_meta("columns", columns.to_string()))
}

tool! {
    MarkdownTocTool, Text, "markdown-toc", "Markdown Table of Contents",
    "Build a linked table of contents from the headings of a Markdown document, with GitHub-style anchors.",
    keywords: ["markdown", "toc", "table of contents", "headings", "anchors", "readme"],
    aliases: [],
    sample: "# Guide\n\n## Install\n\n### macOS\n\n## Usage\n\n## Install",
    inputs: [
        number("min_level", "From Level", "Smallest heading level to include (1-6)", Some("1")),
        number("max_level", "To Level", "Largest heading level to include (1-6)", Some("3")),
    ],
    output: MultilineText "Table of Contents",
    run: markdown_toc,
}

fn markdown_toc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let min = int(input, "min_level", 1, 1, 6)? as usize;
    let max = int(input, "max_level", 3, 1, 6)? as usize;
    if min > max {
        return Err(err("`min_level` cannot be larger than `max_level`"));
    }
    let mut headings: Vec<(usize, String)> = Vec::new();
    let mut inside = false;
    for event in Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                headings.push((level as usize, String::new()));
                inside = true;
            }
            Event::End(TagEnd::Heading(_)) => inside = false,
            Event::Text(t) | Event::Code(t) if inside => headings.last_mut().into_iter().for_each(|h| h.1.push_str(&t)),
            _ => {}
        }
    }
    let mut used = HashSet::new();
    // Where numbering left off for each heading, so many equal headings stay fast.
    let mut counters: HashMap<String, usize> = HashMap::new();
    // Skipped headings still claim their anchor, as they do on GitHub.
    let entries: Vec<(usize, String, String)> = headings
        .into_iter()
        .map(|(level, title)| {
            let base: String = title
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                .map(|c| if c == ' ' { '-' } else { c })
                .collect();
            let mut slug = base.clone();
            let n = counters.entry(base.clone()).or_default();
            while !used.insert(slug.clone()) {
                *n += 1;
                slug = format!("{base}-{n}");
            }
            (level, title, slug)
        })
        .filter(|(level, ..)| (min..=max).contains(level))
        .collect();
    let top = entries.iter().map(|e| e.0).min().ok_or_else(|| err("no headings found in the chosen levels"))?;
    let lines: Vec<String> = entries
        .iter()
        .map(|(level, title, slug)| format!("{}- [{}](#{slug})", "  ".repeat(level - top), title.replace('[', "\\[").replace(']', "\\]")))
        .collect();
    Ok(ToolOutput::text_only(lines.join("\n")).with_meta("headings", lines.len().to_string()))
}

tool! {
    CaesarCipherTool, Text, "caesar-cipher", "ROT13 & Caesar Cipher",
    "Encode, decode, or brute-force ROT13, Caesar, and Atbash ciphers. These are puzzles, not encryption.",
    keywords: ["rot13", "caesar", "cipher", "atbash", "shift", "puzzle"],
    aliases: [("rot13", "Apply ROT13 (run it twice to get the text back)", [("mode", "encode"), ("shift", "13")])],
    sample: "Hello, World!",
    inputs: [
        choice("mode", "Mode", "`all-shifts` lists every possible decoding", &["encode", "decode", "all-shifts", "atbash"]),
        number("shift", "Shift", "Letters to move (13 is ROT13)", Some("13")),
    ],
    output: MultilineText "Result",
    run: caesar,
}

fn shift_letters(s: &str, shift: i64) -> String {
    let shift = shift.rem_euclid(26) as u8;
    s.chars()
        .map(|c| match c {
            'a'..='z' => ((c as u8 - b'a' + shift) % 26 + b'a') as char,
            'A'..='Z' => ((c as u8 - b'A' + shift) % 26 + b'A') as char,
            _ => c,
        })
        .collect()
}

fn caesar(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let shift = int(input, "shift", 13, -1_000_000, 1_000_000)?;
    let out = match pick(input, "mode", "encode") {
        "encode" => shift_letters(text, shift),
        "decode" => shift_letters(text, -shift),
        "all-shifts" => (1..26).map(|n| format!("{n:>2}: {}", shift_letters(text, -n))).collect::<Vec<_>>().join("\n"),
        "atbash" => text
            .chars()
            .map(|c| match c {
                'a'..='z' => (b'a' + b'z' - c as u8) as char,
                'A'..='Z' => (b'A' + b'Z' - c as u8) as char,
                _ => c,
            })
            .collect(),
        other => return unsupported("mode", other),
    };
    Ok(ToolOutput::text_only(out))
}

const MORSE: &[(char, &str)] = &[
    ('A', ".-"), ('B', "-..."), ('C', "-.-."), ('D', "-.."), ('E', "."), ('F', "..-."), ('G', "--."), ('H', "...."), ('I', ".."),
    ('J', ".---"), ('K', "-.-"), ('L', ".-.."), ('M', "--"), ('N', "-."), ('O', "---"), ('P', ".--."), ('Q', "--.-"), ('R', ".-."),
    ('S', "..."), ('T', "-"), ('U', "..-"), ('V', "...-"), ('W', ".--"), ('X', "-..-"), ('Y', "-.--"), ('Z', "--.."),
    ('0', "-----"), ('1', ".----"), ('2', "..---"), ('3', "...--"), ('4', "....-"), ('5', "....."), ('6', "-...."), ('7', "--..."),
    ('8', "---.."), ('9', "----."), ('.', ".-.-.-"), (',', "--..--"), ('?', "..--.."), ('\'', ".----."), ('!', "-.-.--"), ('/', "-..-."),
    ('(', "-.--."), (')', "-.--.-"), ('&', ".-..."), (':', "---..."), (';', "-.-.-."), ('=', "-...-"), ('+', ".-.-."), ('-', "-....-"),
    ('_', "..--.-"), ('"', ".-..-."), ('$', "...-..-"), ('@', ".--.-."),
];

tool! {
    MorseCodeTool, Text, "morse-code", "Morse Code Translator",
    "Translate text to Morse code and back. Letters are separated by spaces and words by ` / `.",
    keywords: ["morse", "code", "translate", "dots", "dashes", "signal"],
    aliases: [("morse-decode", "Translate Morse code to text", [("mode", "decode")])],
    sample: "SOS we need help",
    inputs: [choice("mode", "Mode", "Encode text or decode Morse", &["encode", "decode"])],
    output: MultilineText "Result",
    run: morse,
}

fn morse(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let out = if param(input, "mode") == "decode" {
        let text = text.replace(['·', '•', '∙'], ".").replace(['–', '—', '−', '_'], "-").replace('|', "/").replace('\n', " / ");
        let words: Result<Vec<String>, ToolError> = text
            .split('/')
            .map(|word| {
                word.split_whitespace()
                    .map(|code| MORSE.iter().find(|(_, m)| *m == code).map(|(c, _)| *c).ok_or_else(|| err(format!("`{code}` is not a Morse code letter"))))
                    .collect()
            })
            .collect();
        words?.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
    } else {
        let plain = strip_accents(&straighten(text)).to_uppercase();
        let words: Result<Vec<String>, ToolError> = plain
            .split_whitespace()
            .map(|word| {
                let codes: Result<Vec<&str>, ToolError> = word
                    .chars()
                    .map(|c| MORSE.iter().find(|(m, _)| *m == c).map(|(_, code)| *code).ok_or_else(|| err(format!("`{c}` has no Morse code"))))
                    .collect();
                codes.map(|c| c.join(" "))
            })
            .collect();
        words?.join(" / ")
    };
    Ok(ToolOutput::text_only(out))
}

const NATO: [&str; 26] = [
    "Alfa", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India", "Juliett", "Kilo", "Lima", "Mike", "November", "Oscar",
    "Papa", "Quebec", "Romeo", "Sierra", "Tango", "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu",
];
const DIGITS: [&str; 10] = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];

tool! {
    NatoAlphabetTool, Text, "nato-alphabet", "NATO Phonetic Alphabet",
    "Spell names, codes, and emails aloud with the NATO alphabet (Alfa, Bravo, Charlie), one word per line.",
    keywords: ["nato", "phonetic", "alphabet", "spell", "alfa", "radio"],
    aliases: [],
    sample: "Zoe 42",
    inputs: [],
    output: MultilineText "Spelling",
    run: nato,
}

fn nato(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let plain = strip_accents(text(input)?);
    let spell = |c: char| match c.to_ascii_uppercase() {
        u @ 'A'..='Z' => NATO[(u as u8 - b'A') as usize].to_string(),
        d @ '0'..='9' => DIGITS[(d as u8 - b'0') as usize].to_string(),
        '-' => "Dash".into(),
        '.' => "Dot".into(),
        '@' => "At".into(),
        '_' => "Underscore".into(),
        '/' => "Slash".into(),
        other => other.to_string(),
    };
    Ok(ToolOutput::text_only(plain.split_whitespace().map(|w| w.chars().map(spell).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")))
}

tool! {
    LetterFrequencyTool, Text, "letter-frequency", "Letter & Word Frequency",
    "Count how often each letter, word, or character appears, with percentages.",
    keywords: ["frequency", "letters", "words", "count", "histogram", "keyword density"],
    aliases: [("word-frequency", "Count how often each word appears", [("unit", "words")])],
    sample: "The quick brown fox jumps over the lazy dog",
    inputs: [
        choice("unit", "Count", "What to count", &["letters", "words", "characters"]),
        number("limit", "Show Top", "How many rows to show (0 for all)", Some("50")),
    ],
    output: MultilineText "Frequency",
    run: letter_frequency,
}

fn letter_frequency(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let lower = text(input)?.to_lowercase();
    let limit = int(input, "limit", 50, 0, 1_000_000)? as usize;
    let items: Vec<String> = match pick(input, "unit", "letters") {
        "letters" => lower.chars().filter(|c| c.is_alphabetic()).map(String::from).collect(),
        "characters" => lower.chars().filter(|c| !c.is_whitespace()).map(String::from).collect(),
        "words" => words(&lower).into_iter().map(|(_, w)| w.to_string()).collect(),
        other => return unsupported("unit", other),
    };
    if items.is_empty() {
        return Err(err("nothing to count in this text"));
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for item in &items {
        *counts.entry(item).or_default() += 1;
    }
    let unique = counts.len();
    let mut rows: Vec<(&str, usize)> = counts.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    rows.truncate(if limit == 0 { unique } else { limit });
    let width = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0).min(40);
    let lines: Vec<String> = rows.iter().map(|(k, n)| format!("{k:<width$}  {n:>6}  {:>6.2}%", *n as f64 * 100.0 / items.len() as f64)).collect();
    Ok(ToolOutput::text_only(lines.join("\n")).with_meta("total", items.len().to_string()).with_meta("unique", unique.to_string()))
}

/// Words with their byte offset; apostrophes inside a word belong to it.
pub fn words(s: &str) -> Vec<(usize, &str)> {
    let inner = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’');
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        match (start, inner(c)) {
            (None, true) => start = Some(i),
            (Some(from), false) => {
                let raw = &s[from..i];
                let word = raw.trim_matches(['\'', '’']);
                if !word.is_empty() {
                    out.push((from + raw.find(word).unwrap_or(0), word));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

tool! {
    DuplicateWordsTool, Text, "duplicate-words", "Repeated Word Finder",
    "Find words typed twice in a row (`the the`), including across line breaks, and optionally remove them.",
    keywords: ["duplicate", "repeated", "words", "proofread", "typo", "double"],
    aliases: [],
    sample: "This is is a test of the\nthe repeated word finder.",
    inputs: [choice("mode", "Mode", "List repeats or return corrected text", &["find", "remove"])],
    output: MultilineText "Result",
    run: duplicate_words,
}

fn duplicate_words(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let words = words(text);
    let repeats: Vec<(usize, usize, &str)> = words
        .windows(2)
        .filter(|w| text[w[0].0 + w[0].1.len()..w[1].0].chars().all(char::is_whitespace) && w[0].1.to_lowercase() == w[1].1.to_lowercase())
        .map(|w| (w[0].0 + w[0].1.len(), w[1].0 + w[1].1.len(), w[1].1))
        .collect();
    let out = if param(input, "mode") == "remove" {
        let (mut out, mut last) = (String::new(), 0);
        for (from, to, _) in &repeats {
            out.push_str(&text[last..*from]);
            last = *to;
        }
        out + &text[last..]
    } else if repeats.is_empty() {
        "No repeated words found.".into()
    } else {
        repeats.iter().map(|(from, _, word)| format!("Line {}: {word} {word}", text[..*from].matches('\n').count() + 1)).collect::<Vec<_>>().join("\n")
    };
    Ok(ToolOutput::text_only(out).with_meta("repeats", repeats.len().to_string()))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn tags_and_mentions() {
        assert_eq!(out("extract-hashtags", "#Rust and #été2027 at a.com/x#top, #42 &#39;", &[]), "#Rust\n#été2027");
        assert_eq!(out("extract-mentions", "Hi @ana.b, mail me@x.com or @ben.", &[]), "@ana.b\n@ben");
    }

    #[test]
    fn find_and_extract() {
        assert_eq!(out("find-replace", "Cat cat concat", &[("find", "cat"), ("replace", "dog"), ("case", "ignore"), ("whole_word", "yes")]), "dog dog concat");
        assert_eq!(out("find-replace", "a.b $1", &[("find", "."), ("replace", "$1")]), "a$1b $1");
        assert_eq!(out("find-replace", "Doe, Jane", &[("find", r"(\w+), (\w+)"), ("replace", r"$2\n$1"), ("mode", "regex")]), "Jane\nDoe");
        bad("find-replace", "x", &[("find", "("), ("mode", "regex")]);
        bad("find-replace", "x", &[]);

        let text = "a@b.co, A.B+c@mail.example.org. See https://x.io/a_(b). and (http://y.io/?q=1)! Call +1 (555) 010-2000 on 2024-01-15 from 192.168.100.200, -3.5 and 1,234.50 a@b.co";
        assert_eq!(out("extract-emails", text, &[]), "a@b.co\nA.B+c@mail.example.org");
        assert_eq!(out("extract-urls", text, &[]), "https://x.io/a_(b)\nhttp://y.io/?q=1");
        assert_eq!(out("extract-phones", text, &[]), "+1 (555) 010-2000");
        assert_eq!(out("extract-numbers", "2024-01 -3.5 1,234.50 6e-3", &[]), "2024\n01\n-3.5\n1,234.50\n6e-3");
        bad("text-extract", "x", &[("kind", "cats")]);
    }

    #[test]
    fn clean_join_and_convert() {
        assert_eq!(out("text-clean", "“Hi”\u{200b}\u{a0} there…  \n\n\n\nx", &[]), "\"Hi\" there...\n\nx");
        assert_eq!(out("remove-accents", "Crème Brûlée, Łódź, straße हिन्दी", &[]), "Creme Brulee, Lodz, strasse हिन्दी");
        assert_eq!(out("line-join", "a\n\n b'c ", &[("quote", "single")]), "'a', 'b''c'");
        assert_eq!(out("line-split", "a,b, c", &[]), "a\nb\nc");
        bad("text-clean", " ", &[]);
        bad("line-join", "", &[]);

        has("html-to-markdown", "<h1>T</h1><p>A <b>b</b> <a href='/x'>l</a></p><script>bad()</script>", &[], &["# T", "**b**", "[l](/x)"]);
        let plain = out("strip-html", "<h1>T</h1><p>A <b>b</b>&amp;c<br>d</p><ul><li>1</li><li>2</li></ul><style>x</style><table><tr><td>p</td><td>q</td></tr></table>", &[]);
        assert_eq!(plain, "T\n\nA b&c\nd\n\n1\n2\n\np\tq");
        bad("html-to-markdown", &"<div>".repeat(100_000), &[]);
    }

    #[test]
    fn markdown_helpers() {
        assert_eq!(out("markdown-table", "a,b\nx|y,10\n", &[]), "| a    |   b |\n| ---- | --: |\n| x\\|y |  10 |");
        bad("markdown-table", "a,b", &[("align", "up")]);
        assert_eq!(
            out("markdown-toc", "# My `fk` Guide!\n## Use\n```\n# not a heading\n```\n## Use\n", &[]),
            "- [My fk Guide!](#my-fk-guide)\n  - [Use](#use)\n  - [Use](#use-1)"
        );
        bad("markdown-toc", "no headings", &[]);
    }

    #[test]
    fn ciphers_and_counts() {
        assert_eq!(out("rot13", "Hello", &[]), "Uryyb");
        assert_eq!(out("caesar-cipher", "abc XYZ", &[("shift", "-3")]), "xyz UVW");
        assert_eq!(out("caesar-cipher", "az", &[("mode", "atbash")]), "za");
        bad("caesar-cipher", "a", &[("shift", "x")]);
        assert_eq!(out("morse-code", "SOS é", &[]), "... --- ... / .");
        assert_eq!(out("morse-decode", "... --- ... / .", &[]), "SOS E");
        bad("morse-decode", "........", &[]);
        bad("morse-code", "日", &[]);
        assert_eq!(out("nato-alphabet", "ab 1", &[]), "Alfa Bravo\nOne");
        bad("nato-alphabet", "", &[]);
        has("letter-frequency", "aab", &[], &["a       2   66.67%"]);
        has("word-frequency", "The the don't", &[], &["the         2   66.67%", "don't       1"]);
        bad("letter-frequency", "123", &[]);
        has("word-frequency", &"x".repeat(70_000), &[], &["100.00%"]);
        assert_eq!(out("duplicate-words", "is is a\nthe\nThe end. end", &[]), "Line 1: is is\nLine 2: The The");
        assert_eq!(out("duplicate-words", "is is a the\nthe end", &[("mode", "remove")]), "is a the end");
        bad("duplicate-words", "", &[]);
    }
}
