//! Social post, SEO, and structured data tools.
use super::pdf_util::{helvetica_width, win_ansi};
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use unicode_normalization::char::decompose_compatible;
use unicode_segmentation::UnicodeSegmentation;
use std::sync::LazyLock;

const STYLES: &[(&str, u32, u32, u32)] = &[
    // name, capital A, small a, digit 0 (0 when the style has none)
    ("bold", 0x1D400, 0x1D41A, 0x1D7CE),
    ("italic", 0x1D434, 0x1D44E, 0),
    ("bold-italic", 0x1D468, 0x1D482, 0),
    ("script", 0x1D4D0, 0x1D4EA, 0),
    ("gothic", 0x1D56C, 0x1D586, 0),
    ("double-struck", 0x1D538, 0x1D552, 0x1D7D8),
    ("sans-bold", 0x1D5D4, 0x1D5EE, 0x1D7EC),
    ("sans-italic", 0x1D608, 0x1D622, 0),
    ("monospace", 0x1D670, 0x1D68A, 0x1D7F6),
    ("circled", 0x24B6, 0x24D0, 0),
    ("full-width", 0xFF21, 0xFF41, 0xFF10),
];
const SMALL_CAPS: &str = "ᴀʙᴄᴅᴇꜰɢʜɪᴊᴋʟᴍɴᴏᴘꞯʀꜱᴛᴜᴠᴡxʏᴢ";
const FLIPPED: &str = "ɐqɔpǝɟƃɥᴉɾʞlɯuodbɹsʇnʌʍxʎz";
const FANCY: &[&str] = &[
    "all", "bold", "italic", "bold-italic", "script", "gothic", "double-struck", "sans-bold", "sans-italic", "monospace", "circled",
    "full-width", "small-caps", "strikethrough", "underline", "upside-down", "plain",
];

tool! {
    FancyTextTool, Social, "fancy-text", "Fancy Text Generator",
    "Turn plain letters into bold, italic, script, circled, and other Unicode styles for bios and posts, or back to plain letters. Screen readers often cannot read these, so use them sparingly.",
    keywords: ["fancy", "font", "bold", "italic", "unicode", "instagram", "bio", "plain"],
    aliases: [("fancy-to-plain", "Turn styled Unicode letters back into plain text", [("style", "plain")])],
    sample: "Hello World 2027",
    inputs: [choice("style", "Style", "Unicode style, `all` to compare, or `plain` to undo styling", FANCY)],
    output: MultilineText "Styled Text",
    run: fancy_text,
}

fn fancy_text(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let style = pick(input, "style", "all");
    if style == "all" {
        let rows: Vec<(&str, String)> = FANCY[1..FANCY.len() - 1].iter().filter_map(|s| Some((*s, stylise(text, s)?))).collect();
        return Ok(ToolOutput::text_only(report(&rows)));
    }
    match stylise(text, style) {
        Some(out) => Ok(ToolOutput::text_only(out)),
        None => unsupported("style", style),
    }
}

fn stylise(text: &str, style: &str) -> Option<String> {
    let letter = |table: &str, c: char| table.chars().nth((c.to_ascii_lowercase() as u8 - b'a') as usize).unwrap_or(c);
    Some(match style {
        "plain" => text
            .chars()
            .filter(|c| !matches!(c, '\u{332}' | '\u{336}'))
            .flat_map(|c| match SMALL_CAPS.chars().position(|s| s == c) {
                Some(i) => vec![(b'a' + i as u8) as char],
                // Only styled letters and digits: ², ½, and ligatures mean something by themselves.
                _ if matches!(c as u32, 0x1D400..=0x1D7FF | 0x2102..=0x2134 | 0x2460..=0x2468 | 0x24B6..=0x24EA | 0xFF01..=0xFF5E) => {
                    let mut out = Vec::new();
                    decompose_compatible(c, |d| out.push(d));
                    out
                }
                _ => vec![c],
            })
            .collect(),
        "small-caps" => text.chars().map(|c| if c.is_ascii_lowercase() { letter(SMALL_CAPS, c) } else { c }).collect(),
        "strikethrough" | "underline" => {
            let mark = if style == "underline" { '\u{332}' } else { '\u{336}' };
            text.graphemes(true).flat_map(|g| g.chars().chain((g != "\n").then_some(mark))).collect()
        }
        "upside-down" => text
            .graphemes(true)
            .rev()
            .map(|g| match g.chars().next() {
                Some(c) if c.is_ascii_alphabetic() && g.len() == 1 => letter(FLIPPED, c).to_string(),
                Some('?') => "¿".into(),
                Some('!') => "¡".into(),
                Some('.') => "˙".into(),
                Some(',') => "'".into(),
                _ => g.to_string(),
            })
            .collect(),
        _ => {
            let (_, upper, lower, digit) = *STYLES.iter().find(|s| s.0 == style)?;
            text.chars()
                .map(|c| {
                    let code = match (style, c) {
                        // These letters were encoded before the mathematical alphabets.
                        ("italic", 'h') => 0x210E,
                        ("double-struck", 'C') => 0x2102,
                        ("double-struck", 'H') => 0x210D,
                        ("double-struck", 'N') => 0x2115,
                        ("double-struck", 'P') => 0x2119,
                        ("double-struck", 'Q') => 0x211A,
                        ("double-struck", 'R') => 0x211D,
                        ("double-struck", 'Z') => 0x2124,
                        ("circled", '0') => 0x24EA,
                        ("circled", '1'..='9') => 0x2460 + c as u32 - '1' as u32,
                        (_, 'A'..='Z') => upper + c as u32 - 'A' as u32,
                        (_, 'a'..='z') => lower + c as u32 - 'a' as u32,
                        (_, '0'..='9') if digit > 0 => digit + c as u32 - '0' as u32,
                        _ => c as u32,
                    };
                    char::from_u32(code).unwrap_or(c)
                })
                .collect()
        }
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Counting {
    /// X: links count 23, emoji and most non-Latin characters count 2.
    Weighted,
    /// Mastodon: links count 23.
    Links,
    /// Bluesky: what a reader sees as one character.
    Graphemes,
    Characters,
}

const LINK: &str = r#"https?://[^\s<>"]+"#;

fn length(text: &str, how: Counting) -> usize {
    let plain = |s: &str| match how {
        Counting::Graphemes => s.graphemes(true).count(),
        Counting::Characters | Counting::Links => s.chars().count(),
        Counting::Weighted => s
            .graphemes(true)
            .map(|g| {
                let light = |c: char| matches!(c as u32, 0..=4351 | 8192..=8205 | 8208..=8223 | 8242..=8247);
                if g.chars().all(light) { g.chars().count() } else if g.chars().any(|c| matches!(c as u32, 0x2600..=0x27BF | 0x1F000..=0x1FAFF)) { 2 } else { g.chars().map(|c| if light(c) { 1 } else { 2 }).sum() }
            })
            .sum(),
    };
    if matches!(how, Counting::Graphemes | Counting::Characters) {
        return plain(text);
    }
    static LINK_PATTERN: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(LINK).ok());
    let Some(re) = LINK_PATTERN.as_ref() else { return plain(text) };
    re.find_iter(text).count() * 23 + plain(&re.replace_all(text, ""))
}

const LIMITS: &[(&str, usize, Counting)] = &[
    ("X (free account)", 280, Counting::Weighted),
    ("Bluesky", 300, Counting::Graphemes),
    ("Threads", 500, Counting::Characters),
    ("Mastodon (default)", 500, Counting::Links),
    ("LinkedIn post", 3000, Counting::Characters),
    ("Instagram caption", 2200, Counting::Characters),
    ("Facebook post", 63206, Counting::Characters),
    ("Pinterest description", 500, Counting::Characters),
    ("YouTube title", 100, Counting::Characters),
    ("YouTube description", 5000, Counting::Characters),
    ("Meta description", 160, Counting::Characters),
];

tool! {
    CharCounterTool, Social, "char-counter", "Social Character Counter",
    "Check a post against the usual limits of X, Bluesky, Threads, Mastodon, LinkedIn, Instagram, YouTube, and SMS, counting links and emoji as each platform does.",
    keywords: ["character", "counter", "limit", "twitter", "x", "linkedin", "instagram", "sms"],
    aliases: [],
    sample: "Launching FerrisKit today 🚀 100% local tools in Rust. https://example.com/a-fairly-long-link-that-counts-as-23",
    inputs: [],
    output: MultilineText "Limits",
    run: char_counter,
}

fn char_counter(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let mut rows: Vec<(&str, String)> = LIMITS
        .iter()
        .map(|(name, limit, how)| {
            let used = length(text, *how);
            let left = if used <= *limit { format!("{} left", limit - used) } else { format!("{} OVER", used - limit) };
            (*name, format!("{used} / {limit} ({left})"))
        })
        .collect();
    rows.push(("SMS", sms(text)));
    Ok(ToolOutput::text_only(report(&rows)).with_meta("characters", text.chars().count().to_string()).with_meta("words", text.split_whitespace().count().to_string()))
}

fn sms(text: &str) -> String {
    const GSM: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !\"#¤%&'()*+,-./:;<=>?¡ÄÖÑÜ§¿äöñüà";
    const EXTENDED: &str = "^{}\\[~]|€";
    let gsm = text.chars().all(|c| c.is_ascii_alphanumeric() || GSM.contains(c) || EXTENDED.contains(c));
    let (units, single, part) =
        if gsm { (text.chars().map(|c| if EXTENDED.contains(c) { 2 } else { 1 }).sum(), 160, 153) } else { (text.encode_utf16().count(), 70, 67) };
    let parts = if units <= single { 1 } else { units.div_ceil(part) };
    format!("{units} characters, {parts} message{} ({})", if parts == 1 { "" } else { "s" }, if gsm { "GSM-7" } else { "Unicode" })
}

tool! {
    HashtagFormatTool, Social, "hashtag-format", "Hashtag Formatter",
    "Turn words or phrases into clean, duplicate-free hashtags. Put each phrase on its own line or separate phrases with commas.",
    keywords: ["hashtag", "tags", "instagram", "format", "social"],
    aliases: [],
    sample: "rust programming, web assembly, open source, open-source",
    inputs: [
        choice("style", "Style", "CamelCase is easier to read and for screen readers", &["camel", "lower"]),
        choice("separator", "Separator", "How to lay the tags out", &["space", "line"]),
    ],
    output: MultilineText "Hashtags",
    run: hashtags,
}

fn hashtags(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let phrases: Vec<&str> = if text.contains([',', '\n']) { text.split([',', '\n']).collect() } else { text.split_whitespace().collect() };
    let lower = param(input, "style") == "lower";
    let mut seen = HashSet::new();
    let tags: Vec<String> = phrases
        .into_iter()
        .map(|phrase| {
            phrase
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || unicode_normalization::char::is_combining_mark(c)))
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        Some(first) if !lower => first.to_uppercase().chain(chars).collect(),
                        _ => word.to_lowercase(),
                    }
                })
                .collect::<String>()
        })
        // Platforms do not link tags made only of digits.
        .filter(|tag| tag.chars().any(char::is_alphabetic) && seen.insert(tag.to_lowercase()))
        .map(|tag| format!("#{tag}"))
        .collect();
    if tags.is_empty() {
        return Err(err("no usable words found; a hashtag needs at least one letter"));
    }
    Ok(ToolOutput::text_only(tags.join(if param(input, "separator") == "line" { "\n" } else { " " })).with_meta("hashtags", tags.len().to_string()))
}

tool! {
    ThreadSplitTool, Social, "thread-split", "Thread Splitter",
    "Split a long text into numbered posts that fit X, Bluesky, Threads, or Mastodon, breaking at paragraphs and sentences where possible.",
    keywords: ["thread", "split", "twitter", "x", "bluesky", "posts", "tweetstorm"],
    aliases: [],
    sample: "FerrisKit is a suite of local tools written in Rust. Everything runs on your own device, so files never leave it. The same core powers the web app, the desktop app, and the command line.",
    inputs: [
        choice("platform", "Platform", "Sets the limit and how characters are counted", &["x", "bluesky", "threads", "mastodon"]),
        number("limit", "Custom Limit", "Blank uses the platform's limit", None),
        choice("numbering", "Numbering", "Add 1/5 to the end of each post", &["yes", "no"]),
    ],
    output: MultilineText "Thread",
    run: thread_split,
}

fn thread_split(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?.trim();
    let (default, how) = match pick(input, "platform", "x") {
        "x" => (280, Counting::Weighted),
        "bluesky" => (300, Counting::Graphemes),
        "threads" => (500, Counting::Characters),
        "mastodon" => (500, Counting::Links),
        other => return unsupported("platform", other),
    };
    let limit = int(input, "limit", default, 40, 100_000)? as usize;
    let numbered = pick(input, "numbering", "yes") == "yes";
    let mut posts = vec![text.to_string()];
    if length(text, how) > limit {
        // Retry with room for a longer counter until every number fits.
        for digits in 1..=6 {
            let reserve = if numbered { 2 * digits + 2 } else { 0 };
            posts = split_posts(text, limit - reserve, how);
            if !numbered || posts.len().to_string().len() <= digits {
                break;
            }
        }
    }
    let total = posts.len();
    let out: Vec<String> = posts.iter().enumerate().map(|(i, p)| if numbered && total > 1 { format!("{p} {}/{total}", i + 1) } else { p.clone() }).collect();
    Ok(ToolOutput::text_only(out.join("\n\n---\n\n")).with_meta("posts", total.to_string()))
}

fn split_posts(mut rest: &str, limit: usize, how: Counting) -> Vec<String> {
    let mut posts = Vec::new();
    while !rest.is_empty() {
        // Walk word by word, remembering the best place to break so far.
        let (mut word, mut sentence, mut paragraph, mut fits) = (0, 0, 0, 0);
        let ends = rest.char_indices().filter(|(i, c)| c.is_whitespace() && !rest[..*i].ends_with(char::is_whitespace)).map(|(i, _)| i);
        for end in ends.chain([rest.len()]) {
            if length(&rest[..end], how) > limit {
                break;
            }
            fits = end;
            word = end;
            if rest[..end].ends_with(['.', '!', '?', '…', '。']) {
                sentence = end;
            }
            if rest[end..].starts_with("\n\n") || rest[end..].starts_with("\r\n\r\n") {
                paragraph = end;
            }
        }
        let cut = if fits == rest.len() {
            rest.len()
        } else if paragraph * 2 > word {
            paragraph
        } else if sentence * 2 > word {
            sentence
        } else if word > 0 {
            word
        } else {
            // One word longer than a whole post: break it between visible characters.
            // A broken link no longer counts as 23, so add up every character.
            let (mut cut, mut used) = (0, 0);
            for (i, g) in rest.grapheme_indices(true) {
                used += length(g, how);
                if cut > 0 && used > limit {
                    break;
                }
                cut = i + g.len();
            }
            cut
        };
        posts.push(rest[..cut].trim_end().to_string());
        rest = rest[cut..].trim_start();
    }
    posts
}

const AI_BOTS: &[&str] = &[
    "GPTBot", "ChatGPT-User", "OAI-SearchBot", "ClaudeBot", "Claude-User", "Claude-SearchBot", "anthropic-ai", "Google-Extended", "Applebot-Extended",
    "PerplexityBot", "CCBot", "Bytespider", "meta-externalagent", "Amazonbot", "cohere-ai", "Diffbot",
];

tool! {
    RobotsTxtTool, Social, "robots-txt", "robots.txt Generator",
    "Create a robots.txt that allows or blocks crawlers, hides chosen paths, blocks known AI crawlers, and links your sitemap. Well-behaved bots follow it; it is not access control.",
    keywords: ["robots", "robots.txt", "seo", "crawler", "sitemap", "gptbot", "ai"],
    aliases: [],
    sample: "/admin/\n/cart",
    inputs: [
        choice("policy", "Crawlers", "`allow` still hides the paths you list", &["allow", "block-all"]),
        choice("ai", "AI Crawlers", "Known AI training and answer bots", &["allow", "block"]),
        text_field("sitemap", "Sitemap URL", "Full address of your sitemap", None),
        number("crawl_delay", "Crawl Delay (s)", "Seconds between requests. Google ignores this", None),
    ],
    output: MultilineText "robots.txt",
    run: robots_txt,
}

fn web_url(url: &str) -> Result<&str, ToolError> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let host = rest.map(|r| r.split(['/', '?', '#']).next().unwrap_or("")).unwrap_or("");
    if host.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(err(format!("`{url}` must be a full address starting with https:// or http://")));
    }
    Ok(url)
}

fn robots_txt(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut lines = vec!["User-agent: *".to_string()];
    match pick(input, "policy", "allow") {
        "block-all" => lines.push("Disallow: /".into()),
        "allow" => {
            let paths: Vec<&str> = input.text.as_deref().unwrap_or("").lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            if let Some(path) = paths.iter().find(|p| !p.starts_with(['/', '*'])) {
                return Err(err(format!("path `{path}` must start with `/`")));
            }
            // An empty rule means nothing is blocked.
            lines.extend(if paths.is_empty() { vec!["Disallow:".into()] } else { paths.iter().map(|p| format!("Disallow: {p}")).collect() });
        }
        other => return unsupported("policy", other),
    }
    let delay = int(input, "crawl_delay", 0, 0, 86_400)?;
    if delay > 0 {
        lines.push(format!("Crawl-delay: {delay}"));
    }
    if param(input, "ai") == "block" {
        lines.push(String::new());
        lines.extend(AI_BOTS.iter().map(|b| format!("User-agent: {b}")));
        lines.push("Disallow: /".into());
    }
    let sitemap = param(input, "sitemap");
    if !sitemap.is_empty() {
        lines.extend([String::new(), format!("Sitemap: {}", web_url(sitemap)?)]);
    }
    Ok(ToolOutput::text_only(lines.join("\n") + "\n"))
}

tool! {
    SitemapXmlTool, Social, "sitemap-xml", "Sitemap XML Generator",
    "Turn a list of page addresses into a valid sitemap.xml. Add a date after a comma to set that page's last change.",
    keywords: ["sitemap", "xml", "seo", "urls", "google"],
    aliases: [],
    sample: "https://example.com/\nhttps://example.com/about, 2027-01-01",
    inputs: [
        text_field("lastmod", "Default Last Change", "YYYY-MM-DD, used when a line has no date", None),
        choice("changefreq", "Change Frequency", "A hint that many search engines ignore", &["none", "daily", "weekly", "monthly", "yearly"]),
    ],
    output: MultilineText "sitemap.xml",
    run: sitemap_xml,
}

fn sitemap_xml(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let frequency = pick(input, "changefreq", "none");
    if !["none", "daily", "weekly", "monthly", "yearly"].contains(&frequency) {
        return unsupported("change frequency", frequency);
    }
    let mut seen = HashSet::new();
    let mut body = String::new();
    for line in text(input)?.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // Addresses may contain commas, so only a trailing date is split off.
        let (url, date) = match line.rsplit_once(',') {
            Some((url, date)) if date.trim().parse::<jiff::civil::Date>().is_ok() => (url.trim(), date.trim()),
            _ => (line, param(input, "lastmod")),
        };
        if !seen.insert(web_url(url)?) {
            continue;
        }
        body.push_str(&format!("  <url>\n    <loc>{}</loc>\n", escape_html(url).replace("&#39;", "&apos;")));
        if !date.is_empty() {
            let date: jiff::civil::Date = date.parse().map_err(|_| err(format!("`{date}` is not a YYYY-MM-DD date")))?;
            body.push_str(&format!("    <lastmod>{date}</lastmod>\n"));
        }
        if frequency != "none" {
            body.push_str(&format!("    <changefreq>{frequency}</changefreq>\n"));
        }
        body.push_str("  </url>\n");
    }
    if seen.len() > 50_000 {
        return Err(err("one sitemap can hold at most 50,000 addresses; split the list"));
    }
    let out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{body}</urlset>\n");
    Ok(ToolOutput::text_only(out).with_meta("urls", seen.len().to_string()))
}

/// Accepted fields per type: name, JSON-LD path, and whether it is required. `Type:field` nests an object.
type SchemaFields = &'static [(&'static str, &'static str, bool)];
const SCHEMAS: &[(&str, &str, SchemaFields)] = &[
    ("article", "Article", &[
        ("headline", "headline", true), ("author", "author>Person:name", false), ("published", "datePublished", false), ("modified", "dateModified", false),
        ("image", "image", false), ("publisher", "publisher>Organization:name", false), ("description", "description", false), ("url", "url", false),
    ]),
    ("product", "Product", &[
        ("name", "name", true), ("description", "description", false), ("image", "image", false), ("sku", "sku", false), ("brand", "brand>Brand:name", false),
        ("price", "offers>Offer:price", false), ("currency", "offers>Offer:priceCurrency", false), ("availability", "offers>Offer:availability", false), ("url", "url", false),
    ]),
    ("organization", "Organization", &[
        ("name", "name", true), ("url", "url", false), ("logo", "logo", false), ("telephone", "telephone", false), ("email", "email", false), ("same_as", "sameAs", false),
    ]),
    ("local-business", "LocalBusiness", &[
        ("name", "name", true), ("street", "address>PostalAddress:streetAddress", false), ("city", "address>PostalAddress:addressLocality", false),
        ("region", "address>PostalAddress:addressRegion", false), ("postcode", "address>PostalAddress:postalCode", false),
        ("country", "address>PostalAddress:addressCountry", false), ("telephone", "telephone", false), ("hours", "openingHours", false),
        ("price_range", "priceRange", false), ("image", "image", false), ("url", "url", false),
    ]),
    ("event", "Event", &[
        ("name", "name", true), ("start", "startDate", true), ("end", "endDate", false), ("location", "location>Place:name", false),
        ("description", "description", false), ("image", "image", false), ("url", "url", false),
    ]),
];

tool! {
    SchemaMarkupTool, Social, "schema-markup", "Schema Markup Generator",
    "Create JSON-LD structured data for articles, products, organizations, local businesses, events, FAQs, and breadcrumbs from simple `field: value` lines.",
    keywords: ["schema", "json-ld", "structured data", "seo", "rich results", "faq"],
    aliases: [],
    sample: "headline: Why local-first tools matter\nauthor: Ana Silva\npublished: 2027-01-01\nurl: https://example.com/local-first",
    inputs: [choice(
        "type", "Type", "FAQ uses `Q:` and `A:` lines; breadcrumb uses `Name, URL` lines",
        &["article", "product", "organization", "local-business", "event", "faq", "breadcrumb"],
    )],
    output: MultilineText "JSON-LD",
    run: schema_markup,
}

fn schema_markup(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut doc = Map::new();
    doc.insert("@context".into(), json!("https://schema.org"));
    match pick(input, "type", "article") {
        "faq" => {
            let mut items: Vec<(String, String)> = Vec::new();
            let strip = |line: &str, prefix: char| line.strip_prefix(prefix).or_else(|| line.strip_prefix(prefix.to_ascii_lowercase())).and_then(|l| l.strip_prefix(':')).map(|l| l.trim().to_string());
            for line in &lines {
                match (strip(line, 'Q'), strip(line, 'A'), items.last_mut()) {
                    (Some(q), ..) => items.push((q, String::new())),
                    (_, Some(a), Some(last)) => last.1 = a,
                    (_, None, Some(last)) if !last.1.is_empty() => last.1.push_str(&format!("\n{line}")),
                    _ => return Err(err(format!("line `{line}` must start with `Q:` or `A:`"))),
                }
            }
            if let Some((q, _)) = items.iter().find(|(q, a)| q.is_empty() || a.is_empty()) {
                return Err(err(format!("every question needs an answer; check `{q}`")));
            }
            doc.insert("@type".into(), json!("FAQPage"));
            let entries = items.iter().map(|(q, a)| json!({"@type": "Question", "name": q, "acceptedAnswer": {"@type": "Answer", "text": a}})).collect::<Vec<_>>();
            doc.insert("mainEntity".into(), entries.into());
        }
        "breadcrumb" => {
            let mut items = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                let (name, url) = line.rsplit_once(',').ok_or_else(|| err(format!("line `{line}` must be `Name, URL`")))?;
                items.push(json!({"@type": "ListItem", "position": i + 1, "name": name.trim(), "item": web_url(url.trim())?}));
            }
            doc.insert("@type".into(), json!("BreadcrumbList"));
            doc.insert("itemListElement".into(), items.into());
        }
        kind => {
            let Some((_, type_name, fields)) = SCHEMAS.iter().find(|s| s.0 == kind) else { return unsupported("type", kind) };
            let allowed = || fields.iter().map(|f| f.0).collect::<Vec<_>>().join(", ");
            doc.insert("@type".into(), json!(type_name));
            for line in lines {
                let (key, value) = line.split_once(':').ok_or_else(|| err(format!("line `{line}` must be `field: value`. Fields: {}", allowed())))?;
                let (key, value) = (key.trim().to_lowercase().replace([' ', '-'], "_"), value.trim());
                let Some((name, path, _)) = fields.iter().find(|f| f.0 == key) else {
                    return Err(err(format!("unknown field `{key}`. Fields: {}", allowed())));
                };
                insert_schema_field(&mut doc, name, path, value)?;
            }
            if let Some((name, ..)) = fields.iter().find(|(_, path, required)| *required && !doc.contains_key(*path)) {
                return Err(err(format!("`{name}` is required. Fields: {}", allowed())));
            }
            if doc.get("offers").is_some_and(|o| o.get("price").is_none() || o.get("priceCurrency").is_none()) {
                return Err(err("`price` and `currency` must be given together"));
            }
        }
    }
    // A literal `</script>` in the data would end the block early.
    let body = serde_json::to_string_pretty(&doc).map_err(failed)?.replace("</", "<\\/");
    Ok(ToolOutput::text_only(format!("<script type=\"application/ld+json\">\n{body}\n</script>")))
}

fn insert_schema_field(doc: &mut Map<String, Value>, name: &str, path: &str, value: &str) -> Result<(), ToolError> {
    if value.is_empty() {
        return Ok(());
    }
    let value = match name {
        "url" | "image" | "logo" => json!(web_url(value)?),
        "same_as" => json!(value.split(',').map(|u| web_url(u.trim())).collect::<Result<Vec<_>, _>>()?),
        "price" => json!(value.parse::<f64>().ok().filter(|p| p.is_finite() && *p >= 0.0).map(|_| value).ok_or_else(|| err(format!("price `{value}` must be a plain number")))?),
        "currency" if value.len() != 3 || !value.chars().all(|c| c.is_ascii_alphabetic()) => return Err(err("currency must be a three-letter code such as USD")),
        "currency" => json!(value.to_uppercase()),
        "availability" => json!(format!("https://schema.org/{}", value.trim_start_matches("https://schema.org/").replace(' ', ""))),
        "published" | "modified" | "start" | "end" if value.parse::<jiff::civil::Date>().is_err() && value.parse::<jiff::Timestamp>().is_err() => {
            return Err(err(format!("`{name}` must be a date such as 2027-01-31")));
        }
        _ => json!(value),
    };
    match path.split_once('>').and_then(|(field, nested)| Some((field, nested.split_once(':')?))) {
        Some((field, (type_name, inner))) => {
            let object = doc.entry(field).or_insert_with(|| json!({"@type": type_name}));
            object[inner] = value;
        }
        None => {
            doc.insert(path.into(), value);
        }
    }
    Ok(())
}

tool! {
    SerpPreviewTool, Social, "serp-preview", "Search Result Preview",
    "Preview how a page title, address, and description may look in search results, and see whether they are likely to be cut off.",
    keywords: ["serp", "google", "snippet", "seo", "title", "meta description", "preview"],
    aliases: [],
    sample: "Free local-first tools for developers, designers, and everyone else. Nothing you open ever leaves your device.",
    inputs: [
        text_field("title", "Page Title", "About 60 characters fit", Some("FerrisKit: 160+ Private Tools That Run on Your Device")),
        text_field("url", "Page URL", "Full page address", Some("https://example.com/tools/developer")),
    ],
    output: HtmlPreview "Preview",
    run: serp_preview,
}

/// Cuts text to a pixel width, measured in Arial-compatible Helvetica. Returns the text and its full width.
fn fit(text: &str, size: f64, max: f64) -> (String, f64) {
    let width = |s: &str| s.chars().map(|c| win_ansi(&c.to_string()).map(|b| helvetica_width(&b, size)).unwrap_or(size)).sum::<f64>();
    let full = width(text);
    if full <= max {
        return (text.into(), full);
    }
    let mut cut = String::new();
    for word in text.split_inclusive(' ') {
        if width(&format!("{cut}{word} ...")) > max {
            break;
        }
        cut.push_str(word);
    }
    (format!("{} ...", cut.trim_end()), full)
}

fn serp_preview(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let description = input.text.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    let title = param(input, "title");
    if title.is_empty() {
        return Err(err("enter a page title"));
    }
    let url = web_url(param(input, "url"))?;
    let (short_title, title_px) = fit(title, 20.0, 580.0);
    let (short_description, description_px) = fit(&description, 14.0, 920.0);
    let mut parts = url.split("://").nth(1).unwrap_or(url).split(['?', '#']).next().unwrap_or("").split('/').filter(|p| !p.is_empty());
    let crumbs = format!("https://{}", parts.next().unwrap_or("")) + &parts.map(|p| format!(" › {p}")).collect::<String>();
    let verdict = |text: &str, px: f64, max: f64| {
        format!("{} characters, {px:.0} of {max:.0} px ({})", text.chars().count(), if px > max { "likely cut off" } else if text.is_empty() { "missing" } else { "fits" })
    };
    let report = report(&[("Title", verdict(title, title_px, 580.0)), ("Description", verdict(&description, description_px, 920.0))]);
    let html = format!(
        "<div style=\"background:#fff;color:#4d5156;padding:16px;border-radius:12px;max-width:620px;font-family:Arial,sans-serif;\">\
         <div style=\"font-size:12px;color:#202124;\">{}</div>\
         <div style=\"font-size:20px;line-height:1.3;color:#1a0dab;margin:4px 0;\">{}</div>\
         <div style=\"font-size:14px;line-height:1.5;\">{}</div></div>",
        escape_html(&crumbs), escape_html(&short_title), escape_html(&short_description)
    );
    Ok(ToolOutput::text_only(report).with_html(html))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn styles_and_counts() {
        assert_eq!(out("fancy-text", "Ab1", &[("style", "bold")]), "𝐀𝐛𝟏");
        assert_eq!(out("fancy-text", "RhC", &[("style", "double-struck")]), "ℝ𝕙ℂ");
        assert_eq!(out("fancy-text", "hi!", &[("style", "upside-down")]), "¡ᴉɥ");
        for style in ["bold", "script", "double-struck", "circled", "full-width", "small-caps", "strikethrough", "italic"] {
            assert_eq!(out("fancy-to-plain", &out("fancy-text", "hCz x", &[("style", style)]), &[]), "hCz x", "{style}");
        }
        assert_eq!(out("fancy-to-plain", "x² ½ é", &[]), "x² ½ é");
        assert_eq!(out("fancy-text", "az", &[("style", "small-caps")]), "ᴀᴢ");
        bad("fancy-text", "a", &[("style", "wingdings")]);

        let text = format!("🚀👨‍👩‍👧 日 https://example.com/{}", "x".repeat(80));
        has("char-counter", &text, &[], &["X (free account)      : 31 / 280", "Unicode"]);
        has("char-counter", &"a".repeat(161), &[], &["161 characters, 2 messages (GSM-7)", "1 OVER"]);
        bad("char-counter", "", &[]);

        assert_eq!(out("hashtag-format", "web assembly, Web-Assembly, 2027, café life", &[]), "#WebAssembly #CaféLife");
        bad("hashtag-format", "123 456", &[]);
    }

    #[test]
    fn threads_fit_and_lose_nothing() {
        let text = "One short sentence here. ".repeat(60) + "\n\nFinal paragraph. " + &"z".repeat(700);
        let squash = |s: &str| s.split_whitespace().collect::<String>();
        for (platform, limit) in [("x", "280"), ("bluesky", "100"), ("mastodon", "60")] {
            let posts = out("thread-split", &text, &[("platform", platform), ("limit", limit)]);
            let posts: Vec<&str> = posts.split("\n\n---\n\n").collect();
            assert!(posts.iter().all(|p| p.chars().count() <= limit.parse().unwrap()), "{platform}");
            assert!(posts[0].ends_with(&format!("1/{}", posts.len())));
            let joined: String = posts.iter().map(|p| squash(p.rsplit_once(' ').unwrap().0)).collect();
            assert_eq!(joined, squash(&text));
        }
        assert_eq!(out("thread-split", "short", &[]), "short");
        bad("thread-split", "x", &[("limit", "5")]);
    }

    #[test]
    fn seo_files() {
        assert_eq!(out("robots-txt", "/admin/", &[("sitemap", "https://a.io/s.xml")]), "User-agent: *\nDisallow: /admin/\n\nSitemap: https://a.io/s.xml\n");
        has("robots-txt", "", &[("ai", "block")], &["Disallow:\n", "User-agent: GPTBot\n", "User-agent: Diffbot\nDisallow: /"]);
        bad("robots-txt", "admin", &[]);
        has("sitemap-xml", "https://a.io/?a=1&b=2, 2027-01-31\nhttps://a.io/x,y", &[], &["<loc>https://a.io/?a=1&amp;b=2</loc>\n    <lastmod>2027-01-31<", "<loc>https://a.io/x,y<"]);
        bad("sitemap-xml", "/about", &[]);
        has("serp-preview", "Desc", &[("title", "<b>Hi</b>"), ("url", "https://a.io/x")], &["Title       : 9 characters", "fits"]);
        assert!(call("serp-preview", "d", &[("title", "<b>"), ("url", "https://a.io")]).unwrap().html.unwrap().contains("&lt;b&gt;"));
        has("serp-preview", "", &[("title", &"Wide words ".repeat(20)), ("url", "https://a.io/x")], &["likely cut off", "missing"]);
        bad("serp-preview", "d", &[("title", "T"), ("url", "a.io")]);
    }

    #[test]
    fn schema_types() {
        let product = out("schema-markup", "name: Cup </script>\nprice: 9.50\ncurrency: eur\nbrand: Acme", &[("type", "product")]);
        assert!(product.matches("</script>").count() == 1 && product.contains("\"priceCurrency\": \"EUR\""));
        let json: serde_json::Value = serde_json::from_str(product.trim_start_matches("<script type=\"application/ld+json\">").trim_end_matches("</script>")).unwrap();
        assert_eq!(json["brand"]["name"], "Acme");
        assert_eq!(json["name"], "Cup </script>");
        has("schema-markup", "Q: Why?\nA: Because.\nMore.", &[("type", "faq")], &["\"name\": \"Why?\"", "Because.\\nMore."]);
        has("schema-markup", "Home, https://a.io\nTools, https://a.io/t", &[("type", "breadcrumb")], &["\"position\": 2"]);
        bad("schema-markup", "author: Ana", &[]);
        bad("schema-markup", "headline: x\ncolour: red", &[]);
        bad("schema-markup", "Q: Why?", &[("type", "faq")]);
        bad("schema-markup", "name: x\nprice: 3", &[("type", "product")]);
    }
}
