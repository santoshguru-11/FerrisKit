//! Blank page removal, margins, file reports, and text comparison for PDFs.
use super::pdf_content::{each_dict, page_text, picture_ids};
use super::pdf_pages::{pages_field, selected_pages};
use super::pdf_util::{apply, finish, first_pdf, inherited, load, localise_pages, lookup, page_box, page_dict, pdf_field, resolve, view, wrap_content, Rect, MAX_STREAM};
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use similar::{ChangeTag, TextDiff};
use std::collections::{BTreeMap, BTreeSet};

/// Whether drawing with every component at 1 gives white. True for grey and RGB, not for inks.
fn light_based(doc: &Document, resources: &Dictionary, name: &[u8]) -> bool {
    if matches!(name, b"DeviceGray" | b"DeviceRGB") {
        return true;
    }
    let space = lookup(doc, resources, b"ColorSpace").and_then(|s| s.as_dict().ok()).and_then(|s| lookup(doc, s, name));
    let Some(Object::Array(parts)) = space else { return false };
    match parts.first().and_then(|p| p.as_name().ok()) {
        Some(b"CalGray" | b"CalRGB") => true,
        Some(b"ICCBased") => parts.get(1).and_then(|p| resolve(doc, p).as_stream().ok()).and_then(|s| lookup(doc, &s.dict, b"N")).and_then(|n| n.as_i64().ok()).is_some_and(|n| n == 1 || n == 3),
        _ => false,
    }
}

/// Whether the content draws nothing that can be seen. Anything unclear counts as visible, so no page is lost.
fn draws_nothing(doc: &Document, resources: &Dictionary, content: &[u8], mut white: bool, depth: usize) -> bool {
    let Ok(content) = Content::decode(content) else { return false };
    let named = |group: &[u8], name: Option<&Object>| lookup(doc, resources, group).and_then(|g| g.as_dict().ok()).and_then(|g| lookup(doc, g, name?.as_name().ok()?));
    let (mut stack, mut light, mut encoding) = (Vec::new(), true, None);
    for op in &content.operations {
        let n: Vec<f64> = op.operands.iter().filter_map(|o| o.as_float_f64().ok()).collect();
        let full = !n.is_empty() && n.iter().all(|v| *v >= 0.995);
        match op.operator.as_str() {
            "q" => stack.push((white, light)),
            "Q" => (white, light) = stack.pop().unwrap_or((white, light)),
            "g" | "rg" => white = full,
            "k" => white = n.iter().all(|v| *v <= 0.005),
            "cs" => (white, light) = (false, op.operands.first().and_then(|o| o.as_name().ok()).is_some_and(|name| light_based(doc, resources, name))),
            "sc" | "scn" => white = light && full && n.len() == op.operands.len(),
            "f" | "F" | "f*" if white => {}
            "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" | "sh" | "BI" | "ID" | "EI" => return false,
            "Tf" => encoding = named(b"Font", op.operands.first()).and_then(|f| f.as_dict().ok()).and_then(|f| f.get_font_encoding_with_limit(doc, MAX_STREAM).ok()),
            "Tj" | "TJ" | "'" | "\"" => {
                let items = match op.operands.last() { Some(Object::Array(items)) => items.as_slice(), Some(one) => std::slice::from_ref(one), None => &[] };
                for bytes in items.iter().filter_map(|i| i.as_str().ok()).filter(|b| !b.is_empty()) {
                    let text = encoding.as_ref().and_then(|e| Document::decode_text(e, bytes).ok()).unwrap_or_default();
                    if text.is_empty() || !text.chars().all(char::is_whitespace) {
                        return false;
                    }
                }
            }
            "Do" => {
                let Some(form) = named(b"XObject", op.operands.first()).and_then(|o| o.as_stream().ok()) else { return false };
                if depth >= 8 || form.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form") {
                    return false;
                }
                let own = lookup(doc, &form.dict, b"Resources").and_then(|r| r.as_dict().ok()).unwrap_or(resources);
                let Ok(data) = form.get_plain_content_with_limit(MAX_STREAM) else { return false };
                if !draws_nothing(doc, own, &data, white, depth + 1) {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

fn is_blank(doc: &Document, page: ObjectId) -> bool {
    let notes = doc.get_dictionary(page).ok().and_then(|d| lookup(doc, d, b"Annots")).and_then(|a| a.as_array().ok());
    if notes.is_some_and(|a| !a.is_empty()) {
        return false;
    }
    let empty = Dictionary::new();
    let resources = inherited(doc, page, b"Resources").and_then(|r| r.as_dict().ok()).unwrap_or(&empty);
    doc.get_page_content_with_limit(page, MAX_STREAM).is_ok_and(|content| draws_nothing(doc, resources, &content, false, 0))
}

fn list(pages: &[u32]) -> String {
    pages.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
}

tool! {
    PdfDeleteBlankTool, Pdf, "pdf-delete-blank", "PDF Blank Page Remover",
    "Find and delete empty pages. Scanned pages are pictures, so a blank scan is kept.",
    keywords: ["pdf", "blank", "empty", "pages", "remove", "delete"],
    aliases: [],
    sample: "",
    inputs: [pdf_field("PDF with empty pages")],
    output: MultilineText "Summary",
    run: delete_blank,
}

fn delete_blank(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, mut doc) = first_pdf(input)?;
    let pages = doc.get_pages();
    let blank: Vec<u32> = pages.iter().filter(|(_, id)| is_blank(&doc, **id)).map(|(n, _)| *n).collect();
    if blank.len() == pages.len() {
        return Err(err("every page looks blank, so there would be nothing left"));
    }
    if blank.is_empty() {
        return Ok(ToolOutput::text_only(format!("No blank pages in {} ({} pages); the file was left as it is.", file.name, pages.len())).with_meta("removed", "0"));
    }
    doc.delete_pages(&blank);
    Ok(ToolOutput::text_only(format!("Removed {} blank page(s): {}. {} left.", blank.len(), list(&blank), pages.len() - blank.len())).with_meta("removed", blank.len().to_string()).with_file(finish(doc, file, "no-blanks")?))
}

tool! {
    PdfMarginsTool, Pdf, "pdf-margins", "PDF Margin Adder",
    "Add white space around pages for notes, hole punching, or binding. Pages grow and their content keeps its size.",
    keywords: ["pdf", "margin", "padding", "binding", "gutter", "print", "notes"],
    aliases: [("pdf-binding-margin", "Add a binding margin for double-sided printing", [("top", "0"), ("right", "0"), ("bottom", "0"), ("left", "0"), ("binding", "36")])],
    sample: "",
    inputs: [
        pdf_field("PDF to add margins to"),
        number("top", "Top (pt)", "72 points are 1 inch, 28.35 are 1 cm", Some("36")),
        number("right", "Right (pt)", "Space to add", Some("36")),
        number("bottom", "Bottom (pt)", "Space to add", Some("36")),
        number("left", "Left (pt)", "Space to add", Some("36")),
        number("binding", "Binding (pt)", "Extra space on the left of odd pages and the right of even pages", Some("0")),
        pages_field(),
    ],
    output: MultilineText "Summary",
    run: margins,
}

fn margins(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, mut doc) = first_pdf(input)?;
    let pages = localise_pages(&mut doc)?;
    let chosen = selected_pages(input, &pages)?;
    let side = |key, default| num(input, key, default, 0.0, 2000.0);
    let (top, right, bottom, left, binding) = (side("top", 36.0)?, side("right", 36.0)?, side("bottom", 36.0)?, side("left", 36.0)?, side("binding", 0.0)?);
    if top + right + bottom + left + binding == 0.0 {
        return Err(err("set at least one margin above 0"));
    }
    for &page in &chosen {
        let odd = pages.iter().position(|p| *p == page).is_some_and(|i| i % 2 == 0);
        let (left, right) = if odd { (left + binding, right) } else { (left, right + binding) };
        let (b, v) = (page_box(&doc, page), view(&doc, page));
        let ((x0, y0), (x1, y1)) = (apply(&v.to_user, -left, -bottom), apply(&v.to_user, v.width + right, v.height + top));
        let grown = Rect::from_slice(&[x0, y0, x1, y1]).ok_or_else(|| failed("bad page size"))?;
        // Keeps content that was cropped away from showing up in the new space.
        wrap_content(&mut doc, page, format!("q\n{} {} {} {} re W n\n", b.x0, b.y0, b.width(), b.height()), "\nQ\n".into())?;
        let dict = page_dict(&mut doc, page)?;
        for key in [&b"CropBox"[..], b"BleedBox", b"TrimBox", b"ArtBox"] {
            dict.remove(key);
        }
        dict.set("MediaBox", grown.to_object());
    }
    Ok(ToolOutput::text_only(format!("Added margins to {} page(s)", chosen.len())).with_meta("pages", chosen.len().to_string()).with_file(finish(doc, file, "margins")?))
}

tool! {
    PdfReportTool, Pdf, "pdf-report", "PDF Inspector",
    "See page sizes, fonts and whether they are embedded, words per page, and what takes up the space in a PDF.",
    keywords: ["pdf", "info", "fonts", "page size", "word count", "analyze", "dimensions", "file size"],
    aliases: [
        ("pdf-fonts", "List the fonts in a PDF", [("show", "fonts")]),
        ("pdf-page-sizes", "List the page sizes in a PDF", [("show", "pages")]),
        ("pdf-word-count", "Count the words in a PDF", [("show", "words")]),
    ],
    sample: "",
    inputs: [pdf_field("PDF to inspect"), choice("show", "Show", "Part of the report", &["all", "pages", "fonts", "words", "space"])],
    output: MultilineText "Report",
    run: pdf_report,
}

/// Name of a paper size, in either direction, within 2 points.
fn paper(w: f64, h: f64) -> &'static str {
    let (short, long) = (w.min(h), w.max(h));
    [("A3", 841.9, 1190.6), ("A4", 595.3, 841.9), ("A5", 419.5, 595.3), ("Letter", 612.0, 792.0), ("Legal", 612.0, 1008.0), ("Tabloid", 792.0, 1224.0)]
        .iter()
        .find(|(_, a, b)| (a - short).abs() < 2.0 && (b - long).abs() < 2.0)
        .map_or("custom", |p| p.0)
}

/// Font name to its kind and whether the file carries it.
fn fonts(doc: &Document) -> BTreeMap<String, (String, bool)> {
    let mut found = BTreeMap::new();
    for object in doc.objects.values() {
        each_dict(object, &mut |font| {
            let name_of = |d: &Dictionary, key: &[u8]| lookup(doc, d, key).and_then(|n| n.as_name().ok()).map(|n| String::from_utf8_lossy(n).into_owned());
            let kind = name_of(font, b"Subtype").unwrap_or_default();
            // CIDFont entries are the inner half of a Type0 font, which is listed already.
            if name_of(font, b"Type").as_deref() != Some("Font") || kind.starts_with("CIDFont") {
                return;
            }
            let inner = lookup(doc, font, b"DescendantFonts").and_then(|a| a.as_array().ok()).and_then(|a| a.first()).and_then(|d| resolve(doc, d).as_dict().ok()).unwrap_or(font);
            let embedded = kind == "Type3" || lookup(doc, inner, b"FontDescriptor").and_then(|d| d.as_dict().ok()).is_some_and(|d| [&b"FontFile"[..], b"FontFile2", b"FontFile3"].iter().any(|k| d.has(k)));
            let name = name_of(font, b"BaseFont").unwrap_or_else(|| "(unnamed)".into());
            // `ABCDEF+Name` marks a font holding only the letters that are used.
            let name = match name.split_once('+') { Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest.to_string(), _ => name };
            let entry = found.entry(name).or_insert((kind, embedded));
            entry.1 &= embedded;
        });
    }
    found
}

fn pdf_report(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, doc) = first_pdf(input)?;
    let show = pick(input, "show", "all");
    if !["all", "pages", "fonts", "words", "space"].contains(&show) {
        return unsupported("section", show);
    }
    let wants = |part: &str| show == "all" || show == part;
    let pages: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    let mut parts = Vec::new();
    let mut out_meta = vec![("pages", pages.len().to_string())];
    if wants("pages") {
        // Runs of pages with the same size share a line.
        let mut runs: Vec<(u32, u32, String)> = Vec::new();
        for (n, id) in &pages {
            let v = view(&doc, *id);
            let mm = |pt: f64| plain((pt * 25.4 / 72.0).round());
            let way = if v.width > v.height { "landscape" } else if v.width < v.height { "portrait" } else { "square" };
            let size = format!("{} {way}, {} x {} pt, {} x {} mm", paper(v.width, v.height), plain((v.width * 10.0).round() / 10.0), plain((v.height * 10.0).round() / 10.0), mm(v.width), mm(v.height));
            match runs.last_mut() { Some(last) if last.2 == size => last.1 = *n, _ => runs.push((*n, *n, size)) }
        }
        let rows: Vec<String> = runs.iter().map(|(a, b, size)| if a == b { format!("{a}: {size}") } else { format!("{a}-{b}: {size}") }).collect();
        parts.push(format!("PAGE SIZES ({} pages)\n{}", pages.len(), rows.join("\n")));
    }
    if wants("fonts") {
        let fonts = fonts(&doc);
        let missing = fonts.values().filter(|f| !f.1).count();
        let rows: Vec<String> = fonts.iter().map(|(name, (kind, embedded))| format!("{name} ({kind}, {})", if *embedded { "embedded" } else { "not embedded" })).collect();
        parts.push(format!("FONTS ({})\n{}", fonts.len(), if rows.is_empty() { "none".into() } else { rows.join("\n") }));
        out_meta.extend([("fonts", fonts.len().to_string()), ("fonts_not_embedded", missing.to_string())]);
    }
    if wants("words") {
        let (mut words, mut letters, mut rows) = (0, 0, Vec::new());
        for (n, id) in &pages {
            let text = page_text(&doc, *id)?;
            let count = text.split_whitespace().count();
            words += count;
            letters += text.chars().filter(|c| !c.is_whitespace()).count();
            rows.push(format!("Page {n}: {count}"));
        }
        let note = if words == 0 { "\nNo text found. This may be a scan, whose words are part of a picture." } else { "" };
        parts.push(format!("WORDS ({} words, {} letters and marks)\n{}{note}", group(&words.to_string()), group(&letters.to_string()), rows.join("\n")));
        out_meta.push(("words", words.to_string()));
    }
    if wants("space") {
        let mut font_files = BTreeSet::new();
        for object in doc.objects.values() {
            each_dict(object, &mut |d| font_files.extend([&b"FontFile"[..], b"FontFile2", b"FontFile3"].iter().filter_map(|k| d.get(k).ok()?.as_reference().ok())));
        }
        let drawn: BTreeSet<ObjectId> = pages.iter().flat_map(|(_, id)| doc.get_page_contents(*id)).collect();
        let (mut images, mut fonts, mut content) = (0, 0, 0);
        for (id, stream) in doc.objects.iter().filter_map(|(id, o)| Some((id, o.as_stream().ok()?))) {
            let size = stream.content.len();
            match stream.dict.get(b"Subtype").and_then(Object::as_name) {
                _ if font_files.contains(id) => fonts += size,
                Ok(b"Image") => images += size,
                Ok(b"Form") => content += size,
                _ if drawn.contains(id) => content += size,
                _ => {}
            }
        }
        let total = file.bytes.len().max(1);
        let other = total.saturating_sub(images + fonts + content);
        let row = |size: usize| format!("{} bytes ({:.1}%)", group(&size.to_string()), size as f64 * 100.0 / total as f64);
        let pictures = picture_ids(&doc).len();
        parts.push(format!("SPACE ({} bytes)\n{}", group(&total.to_string()), report(&[("Pictures", format!("{} in {pictures} picture(s)", row(images))), ("Fonts", row(fonts)), ("Text and drawing", row(content)), ("Everything else", row(other))])));
        out_meta.push(("pictures", pictures.to_string()));
    }
    Ok(out_meta.into_iter().fold(ToolOutput::text_only(parts.join("\n\n")), |out, (k, v)| out.with_meta(k, v)))
}

tool! {
    PdfCompareTool, Pdf, "pdf-compare", "PDF Text Compare",
    "List the lines of text that were added or removed between two versions of a PDF. Pictures and layout are not compared.",
    keywords: ["pdf", "compare", "diff", "changes", "versions", "contract"],
    aliases: [],
    sample: "",
    inputs: [files_field("Two PDFs", "The older version first, then the newer one", &["application/pdf"])],
    output: MultilineText "Changes",
    run: pdf_compare,
}

fn pdf_compare(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let [old, new] = input.files.as_slice() else { return Err(err("add exactly two PDFs, the older one first")) };
    // Lines are compared across the whole file, so an extra page does not make every later page differ.
    let lines = |file| -> Result<Vec<(u32, String)>, ToolError> {
        let doc = load(file)?;
        let mut all = Vec::new();
        for (n, id) in doc.get_pages() {
            all.extend(page_text(&doc, id)?.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).map(|l| (n, l)));
        }
        Ok(all)
    };
    let (a, b) = (lines(old)?, lines(new)?);
    if a.is_empty() || b.is_empty() {
        return Err(err(format!("`{}` has no text to compare; it may be a scan", if a.is_empty() { &old.name } else { &new.name })));
    }
    let text = |list: &[(u32, String)]| list.iter().map(|l| l.1.clone()).collect::<Vec<_>>();
    let (left, right) = (text(&a), text(&b));
    let (left, right): (Vec<&str>, Vec<&str>) = (left.iter().map(String::as_str).collect(), right.iter().map(String::as_str).collect());
    let diff = TextDiff::from_slices(&left, &right);
    let (mut added, mut removed, mut rows, mut place) = (0, 0, Vec::new(), None);
    for change in diff.iter_all_changes() {
        let (sign, side, page) = match change.tag() {
            ChangeTag::Equal => continue,
            ChangeTag::Delete => { removed += 1; ('-', "old", change.old_index().map(|i| a[i].0)) }
            ChangeTag::Insert => { added += 1; ('+', "new", change.new_index().map(|i| b[i].0)) }
        };
        if place != Some((side, page)) {
            rows.push(format!("{}Page {} ({side})", if rows.is_empty() { "" } else { "\n" }, page.unwrap_or(0)));
            place = Some((side, page));
        }
        rows.push(format!("{sign} {}", change.value()));
    }
    let out = if rows.is_empty() { "The text is the same in both files.".to_string() } else { rows.join("\n") };
    Ok(ToolOutput::text_only(out).with_meta("added", added.to_string()).with_meta("removed", removed.to_string()).with_meta("identical", (added + removed == 0).to_string()))
}

#[cfg(test)]
mod tests {
    use super::super::pdf_util::testing::{page_texts, run, sample, to_file};
    use super::*;
    use crate::tool::FilePayload;
    use lopdf::{dictionary, Stream};

    /// Sample PDF where the given pages draw `content` instead of their text.
    fn with(pages: usize, changes: &[(u32, &str)]) -> FilePayload {
        let mut doc = load(&sample(pages)).unwrap();
        for (n, content) in changes {
            let stream = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
            let page = doc.get_pages()[n];
            page_dict(&mut doc, page).unwrap().set("Contents", stream);
        }
        to_file(doc)
    }

    #[test]
    fn blank_pages() {
        let file = with(7, &[(2, ""), (3, "q 1 1 1 rg 0 0 612 792 re f Q BT /F1 12 Tf (  ) Tj ET"), (4, "0 0 10 10 re f"), (5, "0 0 m 9 9 l S"), (6, "1 1 1 rg q 0 g Q 0 0 5 5 re f")]);
        let out = run(&PdfDeleteBlankTool, vec![file], &[]).unwrap();
        assert!(out.text.as_deref().unwrap().contains(": 2, 3, 6. 4 left"), "{:?}", out.text);
        assert_eq!(page_texts(&out.files[0]), ["Page 1", "", "", "Page 7"]);
        // Unknown pictures, unreadable letters, and ink colour spaces are kept.
        let odd = with(5, &[(1, "/X Do"), (2, "BT /Nope 9 Tf ( ) Tj ET"), (3, "/Spot cs 1 scn 0 0 9 9 re f"), (4, "0 0 0 0 k 0 0 9 9 re f")]);
        assert!(run(&PdfDeleteBlankTool, vec![odd], &[]).unwrap().text.unwrap().contains(": 4. 4 left"));
        assert!(run(&PdfDeleteBlankTool, vec![sample(2)], &[]).unwrap().files.is_empty());
        assert!(run(&PdfDeleteBlankTool, vec![with(1, &[(1, "")])], &[]).is_err());
    }

    #[test]
    fn margins_follow_rotation() {
        let mut doc = load(&sample(3)).unwrap();
        let second = doc.get_pages()[&2];
        page_dict(&mut doc, second).unwrap().set("Rotate", 90);
        let out = run(&PdfMarginsTool, vec![to_file(doc)], &[("top", "10"), ("right", "20"), ("bottom", "30"), ("left", "40"), ("binding", "5"), ("pages", "1-2")]).unwrap();
        let doc = load(&out.files[0]).unwrap();
        let size = |n: u32| { let v = view(&doc, doc.get_pages()[&n]); (v.width, v.height) };
        assert_eq!((size(1), size(2), size(3)), ((677.0, 832.0), (857.0, 652.0), (612.0, 792.0)));
        // Page 1 gains 45 on the left; page 2 is turned, so its displayed left is the page's own bottom.
        let (one, two) = (page_box(&doc, doc.get_pages()[&1]), page_box(&doc, doc.get_pages()[&2]));
        assert_eq!((one.x0, one.y0, two.x0, two.y0), (-45.0, -30.0, -10.0, -40.0));
        assert_eq!(page_texts(&out.files[0])[1], "Page 2");
        assert!(run(&PdfMarginsTool, vec![sample(1)], &[("top", "0"), ("right", "0"), ("bottom", "0"), ("left", "0")]).is_err());
    }

    #[test]
    fn reports() {
        let out = run(&PdfReportTool, vec![sample(3)], &[]).unwrap();
        let text = out.text.unwrap();
        assert!(text.contains("1-3: Letter portrait, 612 x 792 pt, 216 x 279 mm") && text.contains("Helvetica (Type1, not embedded)") && text.contains("WORDS (6 words, 15 letters"), "{text}");
        assert_eq!((&*out.metadata["fonts_not_embedded"], &*out.metadata["pictures"]), ("1", "0"));
        assert!(run(&PdfReportTool, vec![sample(1)], &[("show", "x")]).is_err());
    }

    #[test]
    fn compares_across_moved_pages() {
        let same = run(&PdfCompareTool, vec![sample(2), sample(2)], &[]).unwrap();
        assert_eq!(same.metadata["identical"], "true");
        let newer = with(3, &[(1, "BT /F1 12 Tf 72 700 Td (New cover) Tj ET"), (2, "BT /F1 12 Tf 72 700 Td (Page 1) Tj ET"), (3, "BT /F1 12 Tf 72 700 Td (Page two) Tj ET")]);
        let out = run(&PdfCompareTool, vec![sample(2), newer], &[]).unwrap();
        assert_eq!(out.text.unwrap(), "Page 1 (new)\n+ New cover\n\nPage 2 (old)\n- Page 2\n\nPage 3 (new)\n+ Page two");
        assert!(run(&PdfCompareTool, vec![sample(1)], &[]).is_err());
    }
}
