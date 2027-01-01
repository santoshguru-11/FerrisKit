//! Helpers shared by the PDF editing tools.
use crate::tool::{FieldKind, FieldSpec, FilePayload, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

/// Most bytes a single decoded page or image stream may occupy.
pub const MAX_STREAM: usize = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 64;

pub fn err(msg: impl Into<String>) -> ToolError {
    ToolError::InvalidInput(msg.into())
}

pub fn failed(e: impl std::fmt::Display) -> ToolError {
    ToolError::ProcessingError(e.to_string())
}

pub fn meta(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    keywords: &'static [&'static str],
    aliases: &'static [ToolAlias],
) -> ToolMetadata {
    ToolMetadata { id, name, category: ToolCategory::Pdf, description, keywords, aliases, supports_stdin: false, heavy_native: true, sample_input: "" }
}

pub fn pdf_field(desc: &str) -> FieldSpec {
    FieldSpec::new("files", "Source PDF", desc, FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)
}

pub fn pdf_out(label: &str) -> Vec<FieldSpec> {
    vec![FieldSpec::new("file", label, "Downloadable PDF", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)]
}

pub fn text_field(name: &str, label: &str, desc: &str, default: Option<&str>) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::Text, false, default)
}

pub fn number(name: &str, label: &str, desc: &str, default: Option<&str>) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::Number, false, default)
}

pub fn choice(name: &str, label: &str, desc: &str, options: &[&str]) -> FieldSpec {
    let kind = FieldKind::Select { options: options.iter().map(|s| s.to_string()).collect() };
    FieldSpec::new(name, label, desc, kind, false, options.first().copied())
}

pub fn first_pdf(input: &ToolInput) -> Result<(&FilePayload, Document), ToolError> {
    let file = input.files.first().ok_or_else(|| err("provide a PDF file"))?;
    Ok((file, load(file)?))
}

/// Parses a PDF and rejects locked or empty documents with a clear message.
pub fn load(file: &FilePayload) -> Result<Document, ToolError> {
    let locked = || err(format!("`{}` is password-protected; unlock it with pdf-unlock first", file.name));
    let doc = Document::load_mem(&file.bytes).map_err(|e| match e {
        lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_) => locked(),
        other => ToolError::ProcessingError(format!("failed to parse `{}`: {other}", file.name)),
    })?;
    if doc.is_encrypted() {
        return Err(locked());
    }
    if doc.page_iter().next().is_none() {
        return Err(err(format!("`{}` contains no pages", file.name)));
    }
    Ok(doc)
}

/// Drops unused objects, compresses streams, and serialises the document.
pub fn finish(mut doc: Document, source: &FilePayload, suffix: &str) -> Result<FilePayload, ToolError> {
    doc.prune_objects();
    doc.compress();
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).map_err(failed)?;
    Ok(FilePayload { name: format!("{}-{suffix}.pdf", stem(&source.name)), mime: "application/pdf".into(), bytes })
}

pub fn stem(name: &str) -> &str {
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

/// Follows references until a direct object is reached.
pub fn resolve<'a>(doc: &'a Document, obj: &'a Object) -> &'a Object {
    doc.dereference(obj).map(|(_, o)| o).unwrap_or(&Object::Null)
}

pub fn lookup<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    dict.get(key).ok().map(|o| resolve(doc, o)).filter(|o| !o.is_null())
}

pub fn lookup_dict(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<Dictionary> {
    lookup(doc, dict, key)?.as_dict().ok().cloned()
}

pub fn numbers(doc: &Document, obj: &Object) -> Vec<f64> {
    resolve(doc, obj).as_array().map(|a| a.iter().filter_map(|n| resolve(doc, n).as_float_f64().ok()).collect()).unwrap_or_default()
}

pub fn page_dict(doc: &mut Document, page: ObjectId) -> Result<&mut Dictionary, ToolError> {
    doc.get_dictionary_mut(page).map_err(failed)
}

/// Finds a page attribute on the page or the nearest ancestor that defines it.
pub fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    for _ in 0..MAX_DEPTH {
        if let Some(value) = lookup(doc, node, key) {
            return Some(value);
        }
        node = lookup(doc, node, b"Parent")?.as_dict().ok()?;
    }
    None
}

/// Page attributes that may be set once on the page tree instead of on every page.
pub const INHERITABLE: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Copies attributes inherited from the page tree onto each page, so pages can be moved freely.
pub fn localise_pages(doc: &mut Document) -> Result<Vec<ObjectId>, ToolError> {
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    for &page in &pages {
        for key in INHERITABLE {
            if lookup(doc, doc.get_dictionary(page).map_err(failed)?, key).is_some() {
                continue;
            }
            if let Some(value) = inherited(doc, page, key).cloned() {
                page_dict(doc, page)?.set(key, value);
            }
        }
    }
    Ok(pages)
}

/// Replaces the page tree with a flat list of pages. Every id must appear once.
pub fn set_pages(doc: &mut Document, pages: &[ObjectId]) -> Result<(), ToolError> {
    let root = doc.add_object(dictionary! {
        "Type" => "Pages",
        "Count" => pages.len() as i64,
        "Kids" => pages.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>(),
    });
    for &page in pages {
        page_dict(doc, page)?.set("Parent", root);
    }
    doc.catalog_mut().map_err(failed)?.set("Pages", root);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn from_slice(n: &[f64]) -> Option<Self> {
        let [a, b, c, d] = *n else { return None };
        Some(Self { x0: a.min(c), y0: b.min(d), x1: a.max(c), y1: b.max(d) })
    }
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }
    pub fn to_object(self) -> Object {
        Object::Array(vec![self.x0.into(), self.y0.into(), self.x1.into(), self.y1.into()])
    }
}

/// The visible area of a page (CropBox clipped to MediaBox), defaulting to US Letter.
pub fn page_box(doc: &Document, page: ObjectId) -> Rect {
    let read = |key: &[u8]| {
        let dict = doc.get_dictionary(page).ok()?;
        Rect::from_slice(&numbers(doc, dict.get(key).ok()?)).filter(|r| r.width() > 0.0 && r.height() > 0.0)
    };
    let media = read(b"MediaBox").unwrap_or(Rect { x0: 0.0, y0: 0.0, x1: 612.0, y1: 792.0 });
    let Some(crop) = read(b"CropBox") else { return media };
    let clipped = Rect { x0: crop.x0.max(media.x0), y0: crop.y0.max(media.y0), x1: crop.x1.min(media.x1), y1: crop.y1.min(media.y1) };
    if clipped.width() > 0.0 && clipped.height() > 0.0 { clipped } else { media }
}

pub fn page_rotation(doc: &Document, page: ObjectId) -> i64 {
    let rotate = doc.get_dictionary(page).ok().and_then(|d| lookup(doc, d, b"Rotate")).and_then(|o| o.as_float_f64().ok()).unwrap_or(0.0);
    (rotate as i64).rem_euclid(360) / 90 * 90
}

/// PDF transformation matrix `[a b c d e f]`.
pub type Matrix = [f64; 6];

pub fn apply(m: &Matrix, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// `a` applied first, then `b`.
pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let (e, f) = apply(b, a[4], a[5]);
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        e,
        f,
    ]
}

/// What the reader sees: the displayed page size and the matrix from displayed
/// coordinates (origin bottom-left, after /Rotate) to the page's own user space.
pub struct View {
    pub width: f64,
    pub height: f64,
    pub to_user: Matrix,
}

pub fn view(doc: &Document, page: ObjectId) -> View {
    let b = page_box(doc, page);
    let (w, h) = (b.width(), b.height());
    let (width, height, to_user) = match page_rotation(doc, page) {
        90 => (h, w, [0.0, 1.0, -1.0, 0.0, b.x1, b.y0]),
        180 => (w, h, [-1.0, 0.0, 0.0, -1.0, b.x1, b.y1]),
        270 => (h, w, [0.0, -1.0, 1.0, 0.0, b.x0, b.y1]),
        _ => (w, h, [1.0, 0.0, 0.0, 1.0, b.x0, b.y0]),
    };
    View { width, height, to_user }
}

impl View {
    /// Inverse of `to_user`, which is always a pure rotation plus a shift.
    pub fn from_user(&self) -> Matrix {
        let [a, b, c, d, e, f] = self.to_user;
        [a, c, b, d, -(a * e + b * f), -(c * e + d * f)]
    }
}

pub fn matrix_ops(m: &Matrix) -> String {
    format!("{:.5} {:.5} {:.5} {:.5} {:.3} {:.3} cm\n", m[0], m[1], m[2], m[3], m[4], m[5])
}

pub fn matrix_object(m: &Matrix) -> Object {
    Object::Array(m.iter().map(|v| Object::Real(*v)).collect())
}

/// Registers `value` under `/Resources/<category>` of a localised page and returns its unique name.
pub fn add_resource(doc: &mut Document, page: ObjectId, category: &str, value: ObjectId) -> Result<String, ToolError> {
    let dict = doc.get_dictionary(page).map_err(failed)?;
    let mut resources = lookup_dict(doc, dict, b"Resources").unwrap_or_default();
    let mut group = lookup_dict(doc, &resources, category.as_bytes()).unwrap_or_default();
    if let Some((name, _)) = group.iter().find(|(name, o)| name.starts_with(b"FK") && o.as_reference().ok() == Some(value)) {
        return Ok(String::from_utf8_lossy(name).into_owned());
    }
    let name = (0..).map(|i| format!("FK{i}")).find(|n| !group.has(n.as_bytes())).unwrap_or_default();
    group.set(name.as_str(), value);
    resources.set(category, group);
    page_dict(doc, page)?.set("Resources", resources);
    Ok(name)
}

/// Draws `overlay` above the existing page content, isolating the original graphics state.
pub fn draw_over(doc: &mut Document, page: ObjectId, overlay: String) -> Result<(), ToolError> {
    wrap_content(doc, page, "q\n".into(), format!("\nQ\nq\n{overlay}\nQ\n"))
}

pub fn wrap_content(doc: &mut Document, page: ObjectId, before: String, after: String) -> Result<(), ToolError> {
    let existing = doc.get_page_contents(page);
    let first = doc.add_object(Stream::new(dictionary! {}, before.into_bytes()));
    let last = doc.add_object(Stream::new(dictionary! {}, after.into_bytes()));
    let contents: Vec<Object> = std::iter::once(first).chain(existing).chain([last]).map(Object::Reference).collect();
    page_dict(doc, page)?.set("Contents", contents);
    Ok(())
}

/// Turns a localised page into a reusable Form XObject measured in displayed coordinates.
pub fn page_to_form(doc: &mut Document, page: ObjectId) -> Result<(ObjectId, f64, f64), ToolError> {
    let v = view(doc, page);
    let content = doc.get_page_content_with_limit(page, MAX_STREAM).map_err(failed)?;
    let dict = doc.get_dictionary(page).map_err(failed)?;
    let resources = lookup_dict(doc, dict, b"Resources").unwrap_or_default();
    let mut form = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Form",
        "BBox" => page_box(doc, page).to_object(),
        "Matrix" => matrix_object(&v.from_user()),
        "Resources" => resources,
    };
    if let Ok(group) = dict.get(b"Group") {
        form.set("Group", group.clone());
    }
    let id = doc.add_object(Stream::new(form, content));
    Ok((id, v.width, v.height))
}

pub fn add_blank_page(doc: &mut Document, width: f64, height: f64, content: String, resources: Dictionary) -> ObjectId {
    let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
    doc.add_object(dictionary! {
        "Type" => "Page",
        "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
        "Resources" => resources,
        "Contents" => content,
    })
}

pub fn paper_size(name: &str) -> Result<(f64, f64), ToolError> {
    Ok(match name {
        "a3" => (841.89, 1190.55),
        "a4" => (595.28, 841.89),
        "a5" => (419.53, 595.28),
        "letter" => (612.0, 792.0),
        "legal" => (612.0, 1008.0),
        "tabloid" => (792.0, 1224.0),
        other => return Err(err(format!("unsupported page size `{other}`"))),
    })
}

/// Encodes text for the built-in PDF fonts, refusing characters they cannot show.
pub fn win_ansi(text: &str) -> Result<Vec<u8>, ToolError> {
    text.chars()
        .map(|c| match c {
            '\t' => Ok(b' '),
            ' '..='~' | '\u{a0}'..='\u{ff}' => Ok(c as u32 as u8),
            _ => WIN_ANSI_HIGH
                .iter()
                .find(|(ch, _)| *ch == c)
                .map(|(_, b)| *b)
                .ok_or_else(|| err(format!("`{}` cannot be written with the built-in PDF fonts (Western European text only)", c.escape_debug()))),
        })
        .collect()
}

const WIN_ANSI_HIGH: &[(char, u8)] = &[
    ('€', 0x80), ('‚', 0x82), ('ƒ', 0x83), ('„', 0x84), ('…', 0x85), ('†', 0x86), ('‡', 0x87), ('ˆ', 0x88), ('‰', 0x89),
    ('Š', 0x8a), ('‹', 0x8b), ('Œ', 0x8c), ('Ž', 0x8e), ('‘', 0x91), ('’', 0x92), ('“', 0x93), ('”', 0x94), ('•', 0x95),
    ('–', 0x96), ('—', 0x97), ('˜', 0x98), ('™', 0x99), ('š', 0x9a), ('›', 0x9b), ('œ', 0x9c), ('ž', 0x9e), ('Ÿ', 0x9f),
];

pub fn hex_string(bytes: &[u8]) -> String {
    format!("<{}>", hex::encode(bytes))
}

/// Helvetica advance widths for ASCII 32..=126, in 1/1000 em (Adobe AFM).
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278,
    278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722,
    667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556,
    556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Width in points of WinAnsi bytes set in Helvetica.
pub fn helvetica_width(bytes: &[u8], size: f64) -> f64 {
    let units: u32 = bytes
        .iter()
        .map(|b| match b {
            32..=126 => HELVETICA[*b as usize - 32] as u32,
            0x85 | 0x89 | 0x8c | 0x97 | 0x99 | 0xc6 => 1000,
            0xc0..=0xdd => 722,
            _ => 556,
        })
        .sum();
    units as f64 * size / 1000.0
}

pub fn builtin_font(doc: &mut Document, base: &str) -> ObjectId {
    doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" })
}

/// Greedy word wrap; words wider than the line are broken by character.
pub fn wrap_lines(text: &str, max_width: f64, width_of: impl Fn(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_inclusive(' ') {
            if !line.is_empty() && width_of(&format!("{line}{}", word.trim_end())) > max_width {
                lines.push(std::mem::take(&mut line));
            }
            if width_of(word.trim_end()) <= max_width {
                line.push_str(word);
                continue;
            }
            for c in word.chars() {
                if !line.is_empty() && width_of(&format!("{line}{c}")) > max_width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}

/// Decodes a PDF text string object, or returns an empty string.
pub fn string_value(doc: &Document, obj: &Object) -> String {
    lopdf::decode_text_string(resolve(doc, obj)).unwrap_or_default()
}

/// Strips path parts and control characters from a name found inside a PDF.
pub fn safe_name(name: &str, fallback: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let clean = clean.trim().trim_start_matches('.');
    if clean.is_empty() { fallback.into() } else { clean.into() }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use crate::tool::{Tool, ToolOutput};

    /// Pages whose text is `Page 1`, `Page 2`, ... with size and resources inherited from the tree.
    pub fn sample(pages: usize) -> FilePayload {
        let mut doc = Document::with_version("1.5");
        let font = builtin_font(&mut doc, "Helvetica");
        let root = doc.new_object_id();
        let kids: Vec<Object> = (1..=pages)
            .map(|n| {
                let content = doc.add_object(Stream::new(dictionary! {}, format!("BT /F1 24 Tf 72 700 Td (Page {n}) Tj ET").into_bytes()));
                doc.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content }).into()
            })
            .collect();
        doc.set_object(
            root,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => pages as i64,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            },
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        doc.trailer.set("Root", catalog);
        to_file(doc)
    }

    pub fn to_file(mut doc: Document) -> FilePayload {
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        FilePayload { name: "sample.pdf".into(), mime: "application/pdf".into(), bytes }
    }

    pub fn run(tool: &dyn Tool, files: Vec<FilePayload>, params: &[(&str, &str)]) -> Result<ToolOutput, ToolError> {
        let mut input = ToolInput { files, ..Default::default() };
        for (k, v) in params {
            input = input.with_param(*k, *v);
        }
        tool.execute(input)
    }

    /// Text of each page, including text drawn through Form XObjects.
    pub fn page_texts(file: &FilePayload) -> Vec<String> {
        let doc = load(file).unwrap();
        doc.page_iter().map(|p| crate::tools::pdf_content::page_text(&doc, p).unwrap().trim().to_string()).collect()
    }
}
