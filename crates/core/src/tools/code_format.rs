//! CSS and HTML beautifier. It only adds or removes space where browsers ignore it.
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};

tool! {
    CodeFormatTool, Developer, "code-format", "CSS & HTML Formatter",
    "Indent minified or messy CSS and HTML. Scripts, styles inside a page, and preformatted text stay as they are.",
    keywords: ["format", "beautify", "pretty print", "css", "html", "indent"],
    aliases: [("css-format", "Indent CSS", [("language", "css")]), ("html-format", "Indent HTML", [("language", "html")])],
    sample: ".btn{display:flex;padding:8px 16px}.btn:hover,.btn:focus{color:#fff}@media (max-width:600px){.btn{padding:4px}}",
    inputs: [
        choice("language", "Language", "`auto` looks at the first character", &["auto", "css", "html"]),
        choice("indent", "Indent", "Space at the start of nested lines", &["2", "4", "tab"]),
    ],
    output: MultilineText "Formatted Code",
    run: code_format,
}

fn code_format(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let indent = match pick(input, "indent", "2") { "2" => "  ", "4" => "    ", "tab" => "\t", other => return unsupported("indent", other) };
    let language = match pick(input, "language", "auto") {
        "auto" if text.trim_start().starts_with('<') => "html",
        "auto" => "css",
        other => other,
    };
    let out = match language { "css" => css(text, indent)?, "html" => html(text, indent)?, other => return unsupported("language", other) };
    Ok(ToolOutput::text_only(out).with_meta("language", language))
}

const DEEP: usize = 200;

/// Adds a space after the property's colon; the value stays as written.
fn declaration(raw: &str) -> String {
    match raw.split_once(':') {
        Some((name, value)) if !raw.starts_with('@') && name.trim_end().chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '*')) => format!("{}: {}", name.trim_end(), value.trim_start()).trim_end().to_string(),
        _ => raw.to_string(),
    }
}

/// One selector on each line, leaving commas inside brackets and strings alone.
fn selectors(raw: &str, pad: &str) -> String {
    let (mut out, mut depth, mut quote, mut escaped, mut fresh) = (String::new(), 0usize, None, false, false);
    for c in raw.chars() {
        if std::mem::take(&mut fresh) && c == ' ' { continue }
        match c {
            _ if escaped => { escaped = false; out.push(c); continue }
            '\\' => escaped = true,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            _ if quote == Some(c) => quote = None,
            '(' | '[' if quote.is_none() => depth += 1,
            ')' | ']' if quote.is_none() => depth = depth.saturating_sub(1),
            ',' if quote.is_none() && depth == 0 => { out.truncate(out.trim_end().len()); out.push_str(",\n"); out.push_str(pad); fresh = true; continue }
            _ => {}
        }
        out.push(c);
    }
    out
}

fn css(text: &str, indent: &str) -> Result<String, ToolError> {
    let (mut out, mut cur, mut level, mut parens) = (String::new(), String::new(), 0usize, 0usize);
    let mut chars = text.chars().peekable();
    let line = |out: &mut String, level: usize, s: &str| { out.push_str(&indent.repeat(level)); out.push_str(s); out.push('\n'); };
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'*') => {
                let mut comment = String::from("/");
                while let Some(c) = chars.next() {
                    comment.push(c);
                    if comment.len() > 3 && comment.ends_with("*/") { break }
                }
                if !(comment.len() > 3 && comment.ends_with("*/")) { return Err(err("a comment is never closed")) }
                if cur.trim().is_empty() { line(&mut out, level, &comment) } else { cur.push_str(&comment) }
            }
            '"' | '\'' => {
                cur.push(c);
                let mut closed = false;
                while let Some(s) = chars.next() {
                    cur.push(s);
                    if s == '\\' { cur.extend(chars.next()) } else if s == c { closed = true; break }
                }
                if !closed { return Err(err("a quoted string is never closed")) }
            }
            '\\' => { cur.push(c); cur.extend(chars.next()) }
            '(' => {
                cur.push(c);
                // An unquoted url() may hold any character, including `;` and `//`.
                if cur.to_ascii_lowercase().ends_with("url(") && !matches!(chars.clone().find(|c| !c.is_whitespace()), Some('"' | '\'')) {
                    for c in chars.by_ref() { cur.push(c); if c == ')' { break } }
                } else { parens += 1 }
            }
            ')' => { parens = parens.saturating_sub(1); cur.push(c) }
            '{' if parens == 0 => {
                let pad = indent.repeat(level);
                let head = cur.trim();
                let head = if head.starts_with('@') { head.to_string() } else { selectors(head, &pad) };
                line(&mut out, level, format!("{head} {{").trim_start());
                cur.clear();
                level += 1;
                if level > DEEP { return Err(err("the rules are nested too deeply")) }
            }
            '}' if parens == 0 => {
                if !cur.trim().is_empty() { line(&mut out, level, &format!("{};", declaration(cur.trim()))) }
                cur.clear();
                level = level.checked_sub(1).ok_or_else(|| err("there is a `}` without a matching `{`"))?;
                out.truncate(out.trim_end_matches('\n').len());
                out.push('\n');
                line(&mut out, level, "}");
                out.push('\n');
            }
            ';' if parens == 0 => {
                if !cur.trim().is_empty() { line(&mut out, level, &format!("{};", declaration(cur.trim()))) }
                cur.clear();
            }
            c if c.is_whitespace() => if !cur.is_empty() && !cur.ends_with(' ') { cur.push(' ') },
            _ => cur.push(c),
        }
    }
    if level > 0 { return Err(err("a `{` is never closed")) }
    if !cur.trim().is_empty() { line(&mut out, 0, cur.trim()) }
    Ok(out.trim_end().to_string())
}

const BLOCKS: &[&str] = &[
    "html", "head", "body", "title", "meta", "link", "base", "style", "script", "noscript", "template", "header", "footer", "main", "nav", "section", "article", "aside", "div", "p", "h1", "h2", "h3", "h4", "h5", "h6",
    "ul", "ol", "li", "dl", "dt", "dd", "table", "thead", "tbody", "tfoot", "tr", "td", "th", "caption", "colgroup", "col", "form", "fieldset", "legend", "figure", "figcaption", "blockquote", "pre", "hr", "address", "details", "summary", "dialog", "hgroup", "search",
];
const VOID: &[&str] = &["meta", "link", "base", "hr", "col"];
/// Elements whose end tag may be left out, closed by the next one of the same kind.
const OPTIONAL: &[&[&str]] = &[&["li"], &["dt", "dd"], &["td", "th"], &["tr"], &["thead", "tbody", "tfoot"]];

#[derive(PartialEq, Clone, Copy)]
enum Row { Open, Inline, Other }

fn html(text: &str, indent: &str) -> Result<String, ToolError> {
    let lower = text.to_ascii_lowercase();
    let mut rows: Vec<(usize, String, Row)> = Vec::new();
    let (mut run, mut stack, mut at) = (String::new(), Vec::<String>::new(), 0);
    fn flush(run: &mut String, rows: &mut Vec<(usize, String, Row)>, level: usize) {
        let line = run.trim_matches(' ');
        if !line.is_empty() { rows.push((level, line.to_string(), Row::Inline)) }
        run.clear();
    }
    while at < text.len() {
        let rest = &text[at..];
        let after = rest.chars().nth(1);
        if !rest.starts_with('<') || !matches!(after, Some(c) if c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            let first = rest.chars().next().map_or(1, char::len_utf8);
            let end = rest[first..].find('<').map_or(rest.len(), |n| n + first);
            // Only these five are collapsible; a no-break space must stay.
            let space = |c: char| matches!(c, ' ' | '\n' | '\t' | '\r' | '\u{c}');
            for c in rest[..end].chars() {
                if !space(c) { run.push(c) } else if !run.is_empty() && !run.ends_with(' ') { run.push(' ') }
            }
            at += end;
            continue;
        }
        if rest.starts_with("<!--") {
            let end = rest[4..].find("-->").map(|n| n + 7).ok_or_else(|| err("a comment is never closed"))?;
            if run.trim().is_empty() { run.clear(); rows.push((stack.len(), rest[..end].to_string(), Row::Other)) } else { run.push_str(&rest[..end]) }
            at += end;
            continue;
        }
        let (mut quote, mut end) = (None, None);
        for (i, c) in rest.char_indices() {
            match c {
                '"' | '\'' if quote.is_none() => quote = Some(c),
                _ if quote == Some(c) => quote = None,
                '>' if quote.is_none() => { end = Some(i + 1); break }
                _ => {}
            }
        }
        let end = end.ok_or_else(|| err("a tag is never closed with `>`"))?;
        let tag = &rest[..end];
        let closing = tag.starts_with("</");
        let name: String = tag.trim_start_matches(['<', '/']).chars().take_while(|c| !c.is_whitespace() && !matches!(c, '>' | '/')).collect::<String>().to_ascii_lowercase();
        at += end;
        let mut whole = tidy_tag(tag);
        // These hold text that must not change, so they are copied whole.
        let raw = !closing && ["script", "style", "pre", "textarea"].contains(&name.as_str());
        if raw {
            let close = lower[at..].find(&format!("</{name}")).ok_or_else(|| err(format!("<{name}> is never closed")))?;
            let close_end = lower[at + close..].find('>').map(|n| at + close + n + 1).ok_or_else(|| err(format!("<{name}> is never closed")))?;
            whole.push_str(&text[at..close_end]);
            at = close_end;
        }
        if tag.starts_with("<!") || tag.starts_with("<?") {
            flush(&mut run, &mut rows, stack.len());
            rows.push((stack.len(), whole, Row::Other));
        } else if !BLOCKS.contains(&name.as_str()) {
            run.push_str(&whole);
            if name == "br" { flush(&mut run, &mut rows, stack.len()) }
        } else if closing {
            flush(&mut run, &mut rows, stack.len());
            let open = stack.iter().rposition(|n| *n == name);
            if let Some(i) = open { stack.truncate(i) }
            let n = rows.len();
            let fits = |parts: &[(usize, String, Row)]| parts.iter().map(|p| p.1.len()).sum::<usize>() + whole.len() <= 100;
            if open.is_some() && n >= 1 && rows[n - 1].2 == Row::Open && rows[n - 1].0 == stack.len() {
                rows[n - 1].1.push_str(&whole);
                rows[n - 1].2 = Row::Other;
            } else if open.is_some() && n >= 2 && rows[n - 1].2 == Row::Inline && rows[n - 2].2 == Row::Open && rows[n - 2].0 == stack.len() && fits(&rows[n - 2..]) {
                let text = rows.pop().map_or(String::new(), |r| r.1);
                rows[n - 2].1.push_str(&text);
                rows[n - 2].1.push_str(&whole);
                rows[n - 2].2 = Row::Other;
            } else {
                rows.push((stack.len(), whole, Row::Other));
            }
        } else {
            flush(&mut run, &mut rows, stack.len());
            if let Some(group) = OPTIONAL.iter().find(|g| g.contains(&name.as_str())) {
                // `<tr>` also ends an open `<td>`, so look past cells for it.
                let skip = |n: &String| ["td", "th"].contains(&n.as_str()) && !group.contains(&"td");
                let depth = stack.iter().rev().take_while(|n| skip(n)).count();
                if stack.len() > depth && group.contains(&stack[stack.len() - depth - 1].as_str()) { stack.truncate(stack.len() - depth - 1) }
            }
            if stack.last().is_some_and(|n| n == "p") { stack.pop(); }
            let alone = raw || VOID.contains(&name.as_str()) || tag.ends_with("/>");
            rows.push((stack.len(), whole, if alone { Row::Other } else { Row::Open }));
            if !alone {
                stack.push(name);
                if stack.len() > DEEP { return Err(err("the elements are nested too deeply")) }
            }
        }
    }
    flush(&mut run, &mut rows, stack.len());
    Ok(rows.iter().map(|(level, line, _)| format!("{}{line}", indent.repeat(*level))).collect::<Vec<_>>().join("\n"))
}

/// Single spaces between attributes; quoted values stay as written.
fn tidy_tag(tag: &str) -> String {
    let (mut out, mut quote) = (String::new(), None);
    for c in tag.chars() {
        match c {
            _ if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            c if quote.is_none() && c.is_whitespace() => { if !out.ends_with(' ') { out.push(' ') } continue }
            '>' if quote.is_none() => out.truncate(out.trim_end_matches(' ').len()),
            _ => {}
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn formats_css() {
        assert_eq!(
            out("css-format", "a:hover,b:is(.x,.y){color:red;background:url(data:x;y//z)}@media (max-width:600px){.a{top:0}}/* end */", &[]),
            "a:hover,\nb:is(.x,.y) {\n  color: red;\n  background: url(data:x;y//z);\n}\n\n@media (max-width:600px) {\n  .a {\n    top: 0;\n  }\n}\n\n/* end */"
        );
        assert_eq!(out("css-format", "@import \"a;b.css\";.p{&:hover{x:y}content:\"}\"}", &[("indent", "tab")]), "@import \"a;b.css\";\n.p {\n\t&:hover {\n\t\tx: y;\n\t}\n\n\tcontent: \"}\";\n}");
        for broken in ["a{", "a}", "/* x", "a{b:\"c}"] { bad("css-format", broken, &[]) }
        // Formatting twice changes nothing more.
        let once = out("css-format", ".a , .b>c{margin:0 auto!important;--x:{a:b}}@font-face{src:url( 'a' )}", &[]);
        assert_eq!(out("css-format", &once, &[]), once);
    }

    #[test]
    fn formats_html() {
        let page = "<!DOCTYPE html><html><head><title>Hi</title><script>if (a<b) {\n x }</script></head><body><div class='a'   id=b><p>Some <b>bold</b><i>text</i></p><ul><li>One<li>Two</ul><pre>\n  keep\n   me</pre></div></body></html>";
        let want = "<!DOCTYPE html>\n<html>\n  <head>\n    <title>Hi</title>\n    <script>if (a<b) {\n x }</script>\n  </head>\n  <body>\n    <div class='a' id=b>\n      <p>Some <b>bold</b><i>text</i></p>\n      <ul>\n        <li>One\n        <li>Two\n      </ul>\n      <pre>\n  keep\n   me</pre>\n    </div>\n  </body>\n</html>";
        // An open <li> with text keeps the text on its own line.
        assert_eq!(out("html-format", page, &[]), want.replace("<li>One\n", "<li>\n          One\n").replace("<li>Two\n", "<li>\n          Two\n"));
        assert_eq!(out("html-format", "a < b &nbsp;\u{a0}é<br>c", &[]), "a < b &nbsp;\u{a0}é<br>\nc");
        assert_eq!(out("html-format", "<p title='a > b'>x</p></div>", &[]), "<p title='a > b'>x</p>\n</div>");
        for broken in ["<div", "<!-- x", "<script>x"] { bad("html-format", broken, &[]) }
    }
}
