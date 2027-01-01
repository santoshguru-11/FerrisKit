//! PDF content tools: text, images, compression, attachments, metadata, and passwords.
use crate::tool::{FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolError, ToolInput, ToolMetadata, ToolOutput, ToolSchema};
use crate::tools::images::encode_image;
use crate::tools::pdf::parse_page_ranges;
use crate::tools::pdf_util::*;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, RgbImage};
use lopdf::content::Content;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Dictionary, Document, Encoding, EncryptionState, EncryptionVersion, LoadOptions, Object, ObjectId, Permissions, Stream};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Text extraction
// ---------------------------------------------------------------------------

struct Font<'a> {
    encoding: Option<Encoding<'a>>,
    widths: HashMap<u32, f64>,
    default_width: f64,
    two_byte: bool,
}

impl<'a> Font<'a> {
    fn load(doc: &'a Document, dict: &'a Dictionary) -> Self {
        let encoding = dict.get_font_encoding_with_limit(doc, MAX_STREAM).ok();
        let two_byte = lookup(doc, dict, b"Subtype").and_then(|s| s.as_name().ok()) == Some(b"Type0");
        let mut widths = HashMap::new();
        let mut default_width = 0.5;
        if two_byte {
            let descendant = lookup(doc, dict, b"DescendantFonts").and_then(|a| a.as_array().ok()).and_then(|a| a.first()).and_then(|d| resolve(doc, d).as_dict().ok());
            if let Some(cid) = descendant {
                default_width = lookup(doc, cid, b"DW").and_then(|w| w.as_float_f64().ok()).unwrap_or(1000.0) / 1000.0;
                let w = lookup(doc, cid, b"W").and_then(|w| w.as_array().ok()).map(Vec::as_slice).unwrap_or_default();
                let mut i = 0;
                // Entries are `first [w w w]` or `first last w`.
                while i + 1 < w.len() {
                    let first = resolve(doc, &w[i]).as_float_f64().unwrap_or(0.0) as u32;
                    if let Ok(list) = resolve(doc, &w[i + 1]).as_array() {
                        for (k, v) in list.iter().enumerate() {
                            widths.insert(first.saturating_add(k as u32), resolve(doc, v).as_float_f64().unwrap_or(0.0) / 1000.0);
                        }
                        i += 2;
                    } else {
                        let last = resolve(doc, &w[i + 1]).as_float_f64().unwrap_or(0.0) as u32;
                        let value = w.get(i + 2).and_then(|v| resolve(doc, v).as_float_f64().ok()).unwrap_or(0.0) / 1000.0;
                        for code in first..=last.min(0xffff) {
                            widths.insert(code, value);
                        }
                        i += 3;
                    }
                }
            }
        } else if let Some(list) = dict.get(b"Widths").ok().map(|w| numbers(doc, w)).filter(|w| !w.is_empty()) {
            let unit = lookup(doc, dict, b"FontMatrix").map(|m| numbers(doc, m)).and_then(|m| m.first().copied()).unwrap_or(0.001).abs();
            let first = lookup(doc, dict, b"FirstChar").and_then(|f| f.as_i64().ok()).unwrap_or(0) as u32;
            widths = list.iter().enumerate().map(|(i, w)| (first + i as u32, w * unit)).collect();
        } else if lookup(doc, dict, b"BaseFont").and_then(|n| n.as_name().ok()).is_some_and(|n| n.starts_with(b"Courier")) {
            default_width = 0.6;
        } else {
            widths = (0..=255u8).map(|b| (b as u32, helvetica_width(&[b], 1.0))).collect();
        }
        Self { encoding, widths, default_width, two_byte }
    }

    /// Advance in text space units, including character and word spacing.
    fn advance(&self, bytes: &[u8], size: f64, char_space: f64, word_space: f64) -> f64 {
        let width = |code: u32| self.widths.get(&code).copied().unwrap_or(self.default_width) * size + char_space;
        if self.two_byte {
            bytes.chunks(2).map(|c| width(c.iter().fold(0, |n, b| n << 8 | *b as u32))).sum()
        } else {
            bytes.iter().map(|b| width(*b as u32) + if *b == b' ' { word_space } else { 0.0 }).sum()
        }
    }
}

#[derive(Default)]
struct TextSink {
    out: String,
    /// End position, direction, and size of the previous run.
    last: Option<([f64; 2], [f64; 2], f64)>,
}

impl TextSink {
    /// Adds a run, inferring spaces and line breaks from how far the pen moved.
    fn push(&mut self, text: &str, start: [f64; 2], end: [f64; 2], dir: [f64; 2], size: f64) {
        if text.is_empty() {
            return;
        }
        if let Some((prev, prev_dir, prev_size)) = self.last {
            let (dx, dy) = (start[0] - prev[0], start[1] - prev[1]);
            let along = dx * prev_dir[0] + dy * prev_dir[1];
            let across = (dx * prev_dir[1] - dy * prev_dir[0]).abs();
            let scale = size.max(prev_size).max(0.1);
            let turned = dir[0] * prev_dir[0] + dir[1] * prev_dir[1] < 0.9;
            if turned || across > scale * 0.5 {
                self.break_line(across > scale * 2.2);
            } else if (along > scale * 0.15 || along < -scale) && !self.out.ends_with(char::is_whitespace) && !text.starts_with(char::is_whitespace) {
                self.out.push(' ');
            }
        }
        self.out.push_str(text);
        self.last = Some((end, dir, size));
    }

    fn break_line(&mut self, paragraph: bool) {
        self.out.truncate(self.out.trim_end_matches(' ').len());
        let wanted = if paragraph { 2 } else { 1 };
        let have = self.out.chars().rev().take_while(|c| *c == '\n').count();
        if !self.out.is_empty() {
            self.out.extend(std::iter::repeat_n('\n', wanted - have.min(wanted)));
        }
    }
}

#[derive(Clone)]
struct TextState {
    ctm: Matrix,
    font: Option<Vec<u8>>,
    size: f64,
    leading: f64,
    char_space: f64,
    word_space: f64,
    scale: f64,
    rise: f64,
}

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Extracts a page's text in drawing order, including text inside Form XObjects.
pub fn page_text(doc: &Document, page: ObjectId) -> Result<String, ToolError> {
    let empty = Dictionary::new();
    let resources = inherited(doc, page, b"Resources").and_then(|r| r.as_dict().ok()).unwrap_or(&empty);
    let content = doc.get_page_content_with_limit(page, MAX_STREAM).map_err(failed)?;
    let mut sink = TextSink::default();
    let state = TextState { ctm: IDENTITY, font: None, size: 1.0, leading: 0.0, char_space: 0.0, word_space: 0.0, scale: 1.0, rise: 0.0 };
    run_text(doc, resources, &content, state, &mut sink, 0);
    Ok(sink.out.trim_end().to_string())
}

fn run_text(doc: &Document, resources: &Dictionary, content: &[u8], mut s: TextState, sink: &mut TextSink, depth: usize) {
    let Ok(content) = Content::decode(content) else { return };
    let group = |key: &[u8]| lookup(doc, resources, key).and_then(|f| f.as_dict().ok());
    let (font_dicts, xobjects) = (group(b"Font"), group(b"XObject"));
    let mut fonts: HashMap<Vec<u8>, Option<Font>> = HashMap::new();
    let (mut tm, mut line) = (IDENTITY, IDENTITY);
    let mut stack = Vec::new();
    for op in &content.operations {
        let n: Vec<f64> = op.operands.iter().map(|o| o.as_float_f64().unwrap_or(0.0)).collect();
        let arg = |i: usize| n.get(i).copied().unwrap_or(0.0);
        let shift = |m: &Matrix, x: f64, y: f64| multiply(&[1.0, 0.0, 0.0, 1.0, x, y], m);
        let mut show: Option<&[Object]> = None;
        match op.operator.as_str() {
            "q" => stack.push(s.clone()),
            "Q" => s = stack.pop().unwrap_or(s),
            "cm" if n.len() == 6 => s.ctm = multiply(&[n[0], n[1], n[2], n[3], n[4], n[5]], &s.ctm),
            "BT" => (tm, line) = (IDENTITY, IDENTITY),
            "Tf" => {
                s.font = op.operands.first().and_then(|f| f.as_name().ok()).map(<[u8]>::to_vec);
                s.size = arg(1);
            }
            "Tc" => s.char_space = arg(0),
            "Tw" => s.word_space = arg(0),
            "Tz" => s.scale = arg(0) / 100.0,
            "TL" => s.leading = arg(0),
            "Ts" => s.rise = arg(0),
            "Tm" if n.len() == 6 => {
                line = [n[0], n[1], n[2], n[3], n[4], n[5]];
                tm = line;
            }
            "Td" | "TD" => {
                if op.operator == "TD" {
                    s.leading = -arg(1);
                }
                line = shift(&line, arg(0), arg(1));
                tm = line;
            }
            "T*" | "'" | "\"" => {
                if op.operator == "\"" {
                    (s.word_space, s.char_space) = (arg(0), arg(1));
                }
                line = shift(&line, 0.0, -s.leading);
                tm = line;
                if op.operator != "T*" {
                    show = op.operands.last().map(std::slice::from_ref);
                }
            }
            "Tj" => show = op.operands.get(..1),
            "TJ" => show = op.operands.first().and_then(|a| a.as_array().ok()).map(Vec::as_slice),
            "Do" if depth < 8 => {
                let form = op.operands.first().and_then(|o| o.as_name().ok()).and_then(|name| lookup(doc, xobjects?, name)).and_then(|o| o.as_stream().ok());
                if let Some(form) = form.filter(|f| f.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|t| t == b"Form")) {
                    let mut inner = s.clone();
                    if let Ok(m) = form.dict.get(b"Matrix").map(|m| numbers(doc, m)) {
                        if let Ok(m) = Matrix::try_from(m) {
                            inner.ctm = multiply(&m, &s.ctm);
                        }
                    }
                    let own = lookup(doc, &form.dict, b"Resources").and_then(|r| r.as_dict().ok()).unwrap_or(resources);
                    if let Ok(data) = form.get_plain_content_with_limit(MAX_STREAM) {
                        run_text(doc, own, &data, inner, sink, depth + 1);
                    }
                }
            }
            _ => {}
        }
        let (Some(items), Some(name)) = (show, s.font.clone()) else { continue };
        let font = fonts.entry(name.clone()).or_insert_with(|| lookup(doc, font_dicts?, &name).and_then(|f| f.as_dict().ok()).map(|f| Font::load(doc, f)));
        let Some(font) = font else { continue };
        for item in items {
            if let Ok(adjust) = item.as_float_f64() {
                tm = shift(&tm, -adjust / 1000.0 * s.size * s.scale, 0.0);
                continue;
            }
            let Ok(bytes) = item.as_str() else { continue };
            let to_device = multiply(&tm, &s.ctm);
            let (x0, y0) = apply(&to_device, 0.0, s.rise);
            let advance = font.advance(bytes, s.size, s.char_space, s.word_space) * s.scale;
            let (x1, y1) = apply(&to_device, advance, s.rise);
            let length = to_device[0].hypot(to_device[1]).max(1e-9);
            let height = (s.size * to_device[2].hypot(to_device[3])).abs();
            let text = font.encoding.as_ref().and_then(|e| Document::decode_text(e, bytes).ok()).unwrap_or_default();
            let mut text: String = text.chars().filter(|c| !c.is_control()).collect();
            for (ligature, letters) in [('ﬀ', "ff"), ('ﬁ', "fi"), ('ﬂ', "fl"), ('ﬃ', "ffi"), ('ﬄ', "ffl")] {
                if text.contains(ligature) {
                    text = text.replace(ligature, letters);
                }
            }
            sink.push(&text, [x0, y0], [x1, y1], [to_device[0] / length, to_device[1] / length], height);
            tm = shift(&tm, advance, 0.0);
        }
    }
}

pub struct PdfTextTool;

impl Tool for PdfTextTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "pdf-text",
            "PDF → Text",
            "Extract selectable text from PDF pages with line breaks and spacing. Scanned pages contain only pictures and need OCR instead.",
            &["pdf", "text", "extract", "pdf-to-text", "copy", "words"],
            &[ToolAlias { id: "pdf-to-text", description: "Extract text from a PDF", preset_params: &[] }],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                pdf_field("PDF to read"),
                text_field("pages", "Pages", "`all`, `odd`, `even`, or ranges like `1-3, 5`", Some("all")),
                choice("separator", "Page Separator", "What to put between pages", &["label", "blank"]),
            ],
            outputs: vec![FieldSpec::new("text", "Extracted Text", "Text in drawing order", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (_, doc) = first_pdf(&input)?;
        let pages = doc.get_pages();
        let chosen = parse_page_ranges(input.param("pages").unwrap_or("all"), pages.len() as u32)?;
        let label = input.param("separator") != Some("blank");
        let (mut text, mut without) = (String::new(), 0);
        for n in &chosen {
            let page = page_text(&doc, pages[n])?;
            without += page.is_empty() as usize;
            if label && chosen.len() > 1 {
                text.push_str(&format!("--- Page {n} ---\n"));
            }
            text.push_str(&page);
            text.push_str("\n\n");
        }
        if without == chosen.len() {
            return Err(err("no selectable text found; these pages are probably scanned images and need OCR"));
        }
        let text = text.trim_end().to_string();
        Ok(ToolOutput::text_only(text.clone())
            .with_meta("pages", chosen.len().to_string())
            .with_meta("pages_without_text", without.to_string())
            .with_meta("words", text.split_whitespace().count().to_string()))
    }
}

// ---------------------------------------------------------------------------
// Images
// ---------------------------------------------------------------------------

enum Colors {
    Gray,
    Rgb,
    Cmyk,
    Indexed(Vec<[u8; 3]>),
}

fn color_space(doc: &Document, obj: &Object) -> Option<Colors> {
    let obj = resolve(doc, obj);
    if let Ok(name) = obj.as_name() {
        return match name {
            b"DeviceGray" | b"G" | b"CalGray" => Some(Colors::Gray),
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(Colors::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(Colors::Cmyk),
            _ => None,
        };
    }
    let parts = obj.as_array().ok()?;
    match resolve(doc, parts.first()?).as_name().ok()? {
        b"CalGray" => Some(Colors::Gray),
        b"CalRGB" => Some(Colors::Rgb),
        b"ICCBased" => match lookup(doc, &resolve(doc, parts.get(1)?).as_stream().ok()?.dict, b"N")?.as_i64().ok()? {
            1 => Some(Colors::Gray),
            3 => Some(Colors::Rgb),
            4 => Some(Colors::Cmyk),
            _ => None,
        },
        b"Indexed" | b"I" => {
            let table = match resolve(doc, parts.get(3)?) {
                Object::String(bytes, _) => bytes.clone(),
                Object::Stream(s) => s.get_plain_content_with_limit(1 << 20).ok()?,
                _ => return None,
            };
            // An indexed base is invalid, and following one could loop forever.
            let base = resolve(doc, parts.get(1)?);
            if base.as_array().ok().and_then(|b| resolve(doc, b.first()?).as_name().ok()).is_some_and(|n| n == b"Indexed" || n == b"I") {
                return None;
            }
            Some(Colors::Indexed(match color_space(doc, base)? {
                Colors::Gray => table.iter().map(|g| [*g; 3]).collect(),
                Colors::Rgb => table.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
                Colors::Cmyk => table.chunks_exact(4).map(cmyk_to_rgb).collect(),
                Colors::Indexed(_) => return None,
            }))
        }
        _ => None,
    }
}

// ponytail: plain CMYK formula without ICC profiles; colours can look slightly off.
fn cmyk_to_rgb(c: &[u8]) -> [u8; 3] {
    [0, 1, 2].map(|i| ((255 - c[i] as u32) * (255 - c[3] as u32) / 255) as u8)
}

fn filters(doc: &Document, stream: &Stream) -> Vec<Vec<u8>> {
    match lookup(doc, &stream.dict, b"Filter") {
        Some(Object::Name(n)) => vec![n.clone()],
        Some(Object::Array(a)) => a.iter().filter_map(|f| resolve(doc, f).as_name().ok().map(<[u8]>::to_vec)).collect(),
        _ => Vec::new(),
    }
}

/// Decodes losslessly stored PDF image samples. JPEG, JPEG 2000, fax, and JBIG2 data return `None`.
fn decode_samples(doc: &Document, stream: &Stream) -> Option<DynamicImage> {
    const PLAIN: [&[u8]; 9] = [b"FlateDecode", b"Fl", b"LZWDecode", b"LZW", b"RunLengthDecode", b"RL", b"ASCII85Decode", b"ASCIIHexDecode", b"A85"];
    if !filters(doc, stream).iter().all(|f| PLAIN.contains(&f.as_slice())) {
        return None;
    }
    let dict = &stream.dict;
    let int = |key: &[u8]| lookup(doc, dict, key).and_then(|v| v.as_i64().ok());
    let (w, h) = (usize::try_from(int(b"Width")?).ok()?, usize::try_from(int(b"Height")?).ok()?);
    if w == 0 || h == 0 || w.checked_mul(h)? > 100_000_000 {
        return None;
    }
    let is_mask = lookup(doc, dict, b"ImageMask").and_then(|m| m.as_bool().ok()).unwrap_or(false);
    let bits = if is_mask { 1 } else { int(b"BitsPerComponent")? as usize };
    let colors = if is_mask { Colors::Gray } else { color_space(doc, dict.get(b"ColorSpace").ok()?)? };
    let channels = match colors {
        Colors::Gray | Colors::Indexed(_) => 1,
        Colors::Rgb => 3,
        Colors::Cmyk => 4,
    };
    if !matches!(bits, 1 | 2 | 4 | 8) {
        return None;
    }
    let data = stream.get_plain_content_with_limit(MAX_STREAM * 2).ok()?;
    let row = (w * channels * bits).div_ceil(8);
    if data.len() < row * h {
        return None;
    }
    let top = (1u32 << bits) - 1;
    let indexed = matches!(colors, Colors::Indexed(_));
    let inverted = dict.get(b"Decode").ok().map(|d| numbers(doc, d)).is_some_and(|d| d.first() > d.get(1));
    let mut samples = Vec::with_capacity(w * h * channels);
    for line in data.chunks_exact(row).take(h) {
        for i in 0..w * channels {
            let at = i * bits;
            let raw = (line[at / 8] as u32 >> (8 - bits - at % 8)) & top;
            let raw = if inverted { top - raw } else { raw };
            samples.push(if indexed { raw as u8 } else { (raw * 255 / top) as u8 });
        }
    }
    let (w, h) = (w as u32, h as u32);
    Some(match colors {
        Colors::Gray => GrayImage::from_raw(w, h, samples)?.into(),
        Colors::Rgb => RgbImage::from_raw(w, h, samples)?.into(),
        Colors::Cmyk => RgbImage::from_raw(w, h, samples.chunks_exact(4).flat_map(cmyk_to_rgb).collect())?.into(),
        Colors::Indexed(table) => RgbImage::from_raw(w, h, samples.iter().flat_map(|i| table.get(*i as usize).copied().unwrap_or([0; 3])).collect())?.into(),
    })
}

/// Ids of image XObjects, separating real pictures from transparency masks.
pub(super) fn picture_ids(doc: &Document) -> Vec<ObjectId> {
    let images: Vec<(ObjectId, &Stream)> = doc
        .objects
        .iter()
        .filter_map(|(id, o)| o.as_stream().ok().map(|s| (*id, s)))
        .filter(|(_, s)| s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|t| t == b"Image"))
        .collect();
    let masks: BTreeSet<ObjectId> = images.iter().flat_map(|(_, s)| [&b"SMask"[..], b"Mask"].map(|k| s.dict.get(k).and_then(Object::as_reference).ok())).flatten().collect();
    images.into_iter().map(|(id, _)| id).filter(|id| !masks.contains(id)).collect()
}

pub struct PdfImagesTool;

impl Tool for PdfImagesTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-images", "Extract PDF Images", "Save the pictures embedded in a PDF at their original resolution (JPEG stays untouched, other formats become PNG).", &["pdf", "images", "extract", "pictures", "photos", "export"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![pdf_field("PDF to search for images"), number("min_size", "Minimum Size (px)", "Skip images narrower or shorter than this", Some("16"))],
            outputs: vec![FieldSpec::new("files", "Images", "Embedded pictures", FieldKind::FileList { accept: vec!["image/*".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        doc.prune_objects();
        let min = input.param_usize("min_size", 16)? as i64;
        let (mut files, mut skipped) = (Vec::new(), 0);
        for id in picture_ids(&doc) {
            let stream = doc.get_object(id).and_then(Object::as_stream).map_err(failed)?;
            let side = |key: &[u8]| lookup(&doc, &stream.dict, key).and_then(|v| v.as_i64().ok()).unwrap_or(0);
            if side(b"Width") < min || side(b"Height") < min {
                continue;
            }
            let names = filters(&doc, stream);
            let (ext, mime, bytes) = match names.iter().map(Vec::as_slice).collect::<Vec<_>>()[..] {
                [b"DCTDecode"] | [b"DCT"] => ("jpg", "image/jpeg", stream.content.clone()),
                [b"JPXDecode"] => ("jp2", "image/jp2", stream.content.clone()),
                _ => match decode_samples(&doc, stream) {
                    Some(img) => ("png", "image/png", encode_image(&img, "png", 90)?),
                    None => {
                        skipped += 1;
                        continue;
                    }
                },
            };
            files.push(FilePayload { name: format!("{}-image-{:03}.{ext}", stem(&file.name), files.len() + 1), mime: mime.into(), bytes });
        }
        let note = if skipped > 0 { format!("; {skipped} in an unsupported format (such as fax or JBIG2) were skipped") } else { String::new() };
        if files.is_empty() {
            return Err(err(format!("no extractable images found{note}")));
        }
        let mut out = ToolOutput::text_only(format!("Extracted {} image(s){note}", files.len())).with_meta("images", files.len().to_string()).with_meta("skipped", skipped.to_string());
        out.files = files;
        Ok(out)
    }
}

pub struct PdfCompressTool;

impl Tool for PdfCompressTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-compress", "PDF Compressor", "Shrink PDFs by packing their structure and re-encoding large photos. Text and vector graphics stay sharp.", &["pdf", "compress", "reduce", "size", "shrink", "optimize", "smaller"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![pdf_field("PDF to compress"), choice("level", "Level", "lossless leaves images alone; strong lowers photo quality the most", &["balanced", "strong", "lossless"])],
            outputs: pdf_out("Compressed PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let level = input.param("level").unwrap_or("balanced");
        let settings = match level {
            "lossless" => None,
            "balanced" => Some((72u8, 2000u32)),
            "strong" => Some((45, 1200)),
            other => return Err(err(format!("unsupported level `{other}`"))),
        };
        doc.prune_objects();
        let mut recoded = 0;
        if let Some((quality, max_side)) = settings {
            for id in picture_ids(&doc) {
                let Some(stream) = doc.get_object(id).ok().and_then(|o| o.as_stream().ok()) else { continue };
                if let Some((jpeg, w, h, gray)) = recompress(&doc, stream, quality, max_side) {
                    let Ok(stream) = doc.get_object_mut(id).and_then(Object::as_stream_mut) else { continue };
                    stream.dict.remove(b"DecodeParms");
                    stream.dict.set("Filter", "DCTDecode");
                    stream.dict.set("Width", w as i64);
                    stream.dict.set("Height", h as i64);
                    stream.dict.set("BitsPerComponent", 8);
                    // Keep ICC profiles; replace anything else with the plain device space.
                    if !stream.dict.get(b"ColorSpace").is_ok_and(|c| matches!(c, Object::Reference(_) | Object::Array(_))) {
                        stream.dict.set("ColorSpace", if gray { "DeviceGray" } else { "DeviceRGB" });
                    }
                    stream.set_content(jpeg);
                    recoded += 1;
                }
            }
        }
        doc.compress();
        let mut bytes = Vec::new();
        doc.save_modern(&mut bytes).map_err(failed)?;
        let before = file.bytes.len();
        let summary = if bytes.len() < before {
            format!("Compressed {before} B to {} B ({:.1}% smaller, {recoded} image(s) re-encoded)", bytes.len(), 100.0 - bytes.len() as f64 * 100.0 / before as f64)
        } else {
            bytes = file.bytes.clone();
            recoded = 0;
            "This PDF is already as small as this level can make it; returning the original".into()
        };
        Ok(ToolOutput::text_only(summary)
            .with_meta("input_bytes", before.to_string())
            .with_meta("output_bytes", bytes.len().to_string())
            .with_meta("images_recompressed", recoded.to_string())
            .with_file(FilePayload { name: format!("{}-compressed.pdf", stem(&file.name)), mime: "application/pdf".into(), bytes }))
    }
}

/// Re-encodes one picture as JPEG, or `None` when that is unsafe or not worthwhile.
fn recompress(doc: &Document, stream: &Stream, quality: u8, max_side: u32) -> Option<(Vec<u8>, u32, u32, bool)> {
    let dict = &stream.dict;
    let is_mask = lookup(doc, dict, b"ImageMask").and_then(|m| m.as_bool().ok()).unwrap_or(false);
    // Colour-key masks and custom decode ranges depend on exact sample values.
    if is_mask || dict.has(b"Decode") || lookup(doc, dict, b"Mask").is_some_and(|m| m.as_array().is_ok()) {
        return None;
    }
    let matte = lookup(doc, dict, b"SMask").and_then(|m| m.as_stream().ok()).is_some_and(|m| m.dict.has(b"Matte"));
    let gray = match color_space(doc, dict.get(b"ColorSpace").ok()?)? {
        Colors::Gray => true,
        Colors::Rgb => false,
        _ => return None,
    };
    let is_jpeg = matches!(filters(doc, stream).as_slice(), [f] if f == b"DCTDecode" || f == b"DCT");
    if matte || (!is_jpeg && lookup(doc, dict, b"BitsPerComponent")?.as_i64().ok()? != 8) {
        return None;
    }
    let mut img = if is_jpeg { image::load_from_memory_with_format(&stream.content, image::ImageFormat::Jpeg).ok()? } else { decode_samples(doc, stream)? };
    if img.width() < 64 || img.height() < 64 || (img.color().channel_count() == 1) != gray {
        return None;
    }
    if img.width().max(img.height()) > max_side {
        img = img.resize(max_side, max_side, FilterType::Lanczos3);
    }
    let mut bytes = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
    img.write_with_encoder(encoder).ok()?;
    (bytes.len() * 20 < stream.content.len() * 19).then(|| (bytes, img.width(), img.height(), gray))
}

// ---------------------------------------------------------------------------
// Attachments and metadata
// ---------------------------------------------------------------------------

/// Calls `visit` for every dictionary in an object, without following references.
pub(super) fn each_dict<'a>(obj: &'a Object, visit: &mut impl FnMut(&'a Dictionary)) {
    match obj {
        Object::Array(items) => items.iter().for_each(|o| each_dict(o, visit)),
        Object::Dictionary(d) | Object::Stream(Stream { dict: d, .. }) => {
            visit(d);
            d.iter().for_each(|(_, o)| each_dict(o, visit));
        }
        _ => {}
    }
}

pub struct PdfAttachmentsTool;

impl Tool for PdfAttachmentsTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-attachments", "Extract PDF Attachments", "Save files attached to a PDF, such as invoice XML, spreadsheets, or documents. Treat them like any download and open only what you trust.", &["pdf", "attachments", "embedded", "files", "extract", "portfolio", "zugferd"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![pdf_field("PDF with attachments")],
            outputs: vec![FieldSpec::new("files", "Attachments", "Attached files", FieldKind::FileList { accept: vec!["*/*".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (_, mut doc) = first_pdf(&input)?;
        doc.prune_objects();
        let mut found: BTreeMap<ObjectId, String> = BTreeMap::new();
        for obj in doc.objects.values() {
            each_dict(obj, &mut |dict| {
                let Some(embedded) = lookup(&doc, dict, b"EF").and_then(|e| e.as_dict().ok()) else { return };
                let Some(id) = [&b"UF"[..], b"F"].iter().find_map(|k| embedded.get(k).and_then(Object::as_reference).ok()) else { return };
                let name = [&b"UF"[..], b"F"].iter().filter_map(|k| dict.get(k).ok()).map(|n| string_value(&doc, n)).find(|n| !n.is_empty());
                found.insert(id, name.unwrap_or_default());
            });
        }
        let mut files: Vec<FilePayload> = Vec::new();
        for (id, name) in found {
            let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) else { continue };
            let base = safe_name(&name, &format!("attachment-{}", files.len() + 1));
            // Same-named attachments must not overwrite each other.
            let unique = (1..).map(|n| if n == 1 { base.clone() } else { format!("{n}-{base}") }).find(|n| files.iter().all(|f| !f.name.eq_ignore_ascii_case(n))).unwrap_or(base.clone());
            let bytes = stream.get_plain_content_with_limit(MAX_STREAM).map_err(|e| failed(format!("could not read attachment `{unique}`: {e}")))?;
            files.push(FilePayload { name: unique, mime: "application/octet-stream".into(), bytes });
        }
        if files.is_empty() {
            return Err(err("this PDF has no attachments"));
        }
        let list: Vec<String> = files.iter().map(|f| format!("{} ({} B)", f.name, f.bytes.len())).collect();
        let mut out = ToolOutput::text_only(format!("Extracted {} attachment(s): {}", files.len(), list.join(", "))).with_meta("attachments", files.len().to_string());
        out.files = files;
        Ok(out)
    }
}

pub struct PdfMetadataTool;

const INFO_FIELDS: [(&str, &str); 4] = [("title", "Title"), ("author", "Author"), ("subject", "Subject"), ("keywords", "Keywords")];

impl Tool for PdfMetadataTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "pdf-metadata",
            "PDF Metadata Editor & Remover",
            "Set a PDF's title, author, subject, and keywords, or strip all document metadata. Names inside comments and page content are not changed.",
            &["pdf", "metadata", "title", "author", "remove", "strip", "privacy", "xmp", "properties"],
            &[ToolAlias { id: "pdf-strip-metadata", description: "Remove all document metadata from a PDF", preset_params: &[("mode", "remove")] }],
        )
    }

    fn schema(&self) -> ToolSchema {
        let mut inputs = vec![pdf_field("PDF to update"), choice("mode", "Mode", "Edit the fields below, or remove everything", &["edit", "remove"])];
        inputs.extend(INFO_FIELDS.map(|(key, label)| text_field(key, label, "Leave blank to keep the current value", None)));
        ToolSchema { inputs, outputs: pdf_out("Updated PDF") }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        // XMP repeats the Info fields and wins in many readers, so stale copies must go either way.
        let catalog = doc.catalog_mut().map_err(failed)?;
        let had_xmp = catalog.remove(b"Metadata").is_some();
        let message = match input.param("mode").unwrap_or("edit") {
            "remove" => {
                doc.trailer.remove(b"Info");
                doc.trailer.remove(b"ID");
                for obj in doc.objects.values_mut() {
                    let dict = match obj {
                        Object::Dictionary(d) => d,
                        Object::Stream(s) => &mut s.dict,
                        _ => continue,
                    };
                    for key in [&b"Metadata"[..], b"PieceInfo", b"LastModified"] {
                        dict.remove(key);
                    }
                }
                "Removed all document metadata".to_string()
            }
            "edit" => {
                let mut info = lookup_dict(&doc, &doc.trailer, b"Info").unwrap_or_default();
                let mut changed = Vec::new();
                for (key, label) in INFO_FIELDS {
                    if let Some(value) = input.param(key).map(str::trim).filter(|v| !v.is_empty()) {
                        info.set(label, lopdf::text_string(value));
                        changed.push(label);
                    }
                }
                if changed.is_empty() {
                    return Err(err("fill in at least one field, or choose `remove`"));
                }
                let id = doc.add_object(info);
                doc.trailer.set("Info", id);
                let note = if had_xmp { "; the old XMP copy was dropped so readers show the new values" } else { "" };
                format!("Updated {}{note}", changed.join(", "))
            }
            other => return Err(err(format!("unsupported mode `{other}`"))),
        };
        Ok(ToolOutput::text_only(message).with_file(finish(doc, file, "metadata")?))
    }
}

// ---------------------------------------------------------------------------
// Passwords
// ---------------------------------------------------------------------------

pub struct PdfProtectTool;

impl Tool for PdfProtectTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-protect", "Password-Protect PDF", "Encrypt a PDF with AES-256 and a password, and optionally restrict printing, copying, and editing.", &["pdf", "password", "protect", "encrypt", "lock", "secure", "aes", "permissions"], &[])
    }

    fn schema(&self) -> ToolSchema {
        let allow = |name: &str, label: &str| choice(name, label, "Restrictions need an owner password, and some apps ignore them", &["yes", "no"]);
        ToolSchema {
            inputs: vec![
                pdf_field("PDF to lock"),
                text_field("password", "Password to Open", "Needed to open the file; store it safely, it cannot be recovered", None),
                text_field("owner_password", "Owner Password", "Optional separate password that lifts the restrictions", None),
                allow("allow_print", "Allow Printing"),
                allow("allow_copy", "Allow Copying"),
                allow("allow_edit", "Allow Editing"),
            ],
            outputs: pdf_out("Protected PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let user = input.param("password").unwrap_or("");
        let owner = input.param("owner_password").unwrap_or("");
        if user.is_empty() && owner.is_empty() {
            return Err(err("enter a password"));
        }
        if user.len() > 127 || owner.len() > 127 {
            return Err(err("passwords can be at most 127 bytes long"));
        }
        let allowed = |key| input.param(key) != Some("no");
        let mut permissions = Permissions::COPYABLE_FOR_ACCESSIBILITY;
        for (key, flags) in [
            ("allow_print", Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY),
            ("allow_copy", Permissions::COPYABLE),
            ("allow_edit", Permissions::MODIFIABLE | Permissions::ANNOTABLE | Permissions::FILLABLE | Permissions::ASSEMBLABLE),
        ] {
            permissions.set(flags, allowed(key));
        }
        let restricted = !["allow_print", "allow_copy", "allow_edit"].into_iter().all(allowed);
        if restricted && (owner.is_empty() || owner == user) {
            return Err(err("set a different owner password, otherwise the restrictions have no effect"));
        }
        doc.prune_objects();
        doc.compress();
        doc.version = "2.0".into();
        // Hash several random UUIDs so the key has at least 256 bits of entropy.
        let mut seed = Sha256::new();
        for _ in 0..4 {
            seed.update(uuid::Uuid::new_v4().as_bytes());
        }
        let key: [u8; 32] = seed.finalize().into();
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
            file_encryption_key: &key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: if owner.is_empty() { user } else { owner },
            user_password: user,
            permissions,
        })
        .map_err(failed)?;
        doc.encrypt(&state).map_err(failed)?;
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).map_err(failed)?;
        let note = if user.is_empty() { "; it opens without a password but is restricted" } else { "" };
        Ok(ToolOutput::text_only(format!("Encrypted {} with AES-256{note}", file.name))
            .with_meta("encryption", "AES-256")
            .with_file(FilePayload { name: format!("{}-protected.pdf", stem(&file.name)), mime: "application/pdf".into(), bytes }))
    }
}

pub struct PdfUnlockTool;

impl Tool for PdfUnlockTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-unlock", "Unlock PDF", "Remove the password from a PDF you can already open. You must know the password; this does not crack it.", &["pdf", "unlock", "password", "decrypt", "remove", "open"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema { inputs: vec![pdf_field("Password-protected PDF"), text_field("password", "Password", "The PDF's current password", None)], outputs: pdf_out("Unlocked PDF") }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| err("provide a PDF file"))?;
        let password = input.param("password").unwrap_or("");
        let doc = Document::load_mem_with_options(&file.bytes, LoadOptions::with_password(password)).map_err(|e| match e {
            lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_) => err(if password.is_empty() { "enter the PDF's password" } else { "that password is not correct" }),
            other => ToolError::ProcessingError(format!("failed to parse `{}`: {other}", file.name)),
        })?;
        if !doc.was_encrypted() {
            return Err(err("this PDF is not password-protected"));
        }
        Ok(ToolOutput::text_only(format!("Removed the password from {}", file.name)).with_file(finish(doc, file, "unlocked")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::pdf_ext::ImagesToPdfTool;
    use crate::tools::pdf_util::testing::*;
    use lopdf::dictionary;

    fn photo(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| image::Rgb([(x ^ y) as u8, (x * 3) as u8, (y * 5) as u8])))
    }

    fn image_pdf(img: &DynamicImage, samples: bool) -> FilePayload {
        let png = FilePayload { name: "p.png".into(), mime: "image/png".into(), bytes: encode_image(img, "png", 90).unwrap() };
        let pdf = run(&ImagesToPdfTool, vec![png], &[("quality", "100")]).unwrap().files.remove(0);
        if !samples {
            return pdf;
        }
        let mut doc = load(&pdf).unwrap();
        let id = picture_ids(&doc)[0];
        let stream = doc.get_object_mut(id).unwrap().as_stream_mut().unwrap();
        stream.set_plain_content(img.to_rgb8().into_raw());
        to_file(doc)
    }

    #[test]
    fn text_keeps_lines_and_spaces() {
        let mut doc = load(&sample(1)).unwrap();
        let page = doc.page_iter().next().unwrap();
        let ops = "BT /F1 12 Tf 72 700 Td (Hello) Tj 40 0 Td (world) Tj 0 -14 Td [(Ne) 20 (xt) -400 (line)] TJ 0 -60 Td (Para) Tj ET";
        doc.change_page_content(page, ops.as_bytes().to_vec()).unwrap();
        assert_eq!(page_text(&doc, page).unwrap(), "Hello world\nNext line\n\nPara");
        let out = run(&PdfTextTool, vec![sample(2)], &[("separator", "blank")]).unwrap();
        assert_eq!(out.text.as_deref(), Some("Page 1\n\nPage 2"));
        assert!(run(&PdfTextTool, vec![image_pdf(&photo(70, 70), false)], &[]).is_err());
    }

    #[test]
    fn extracts_images_exactly() {
        let img = photo(70, 50);
        let out = run(&PdfImagesTool, vec![image_pdf(&img, true)], &[]).unwrap();
        assert_eq!(image::load_from_memory(&out.files[0].bytes).unwrap().to_rgb8(), img.to_rgb8());
        let jpg = run(&PdfImagesTool, vec![image_pdf(&img, false)], &[]).unwrap();
        assert!(jpg.files[0].name.ends_with(".jpg"));
        assert!(run(&PdfImagesTool, vec![sample(1)], &[]).is_err());
    }

    #[test]
    fn unpacks_low_bit_depths() {
        let doc = Document::new();
        let gray = Stream::new(dictionary! { "Width" => 3, "Height" => 1, "BitsPerComponent" => 2, "ColorSpace" => "DeviceGray" }, vec![0b00_01_11_00]);
        assert_eq!(decode_samples(&doc, &gray).unwrap().to_luma8().into_raw(), [0, 85, 255]);
        let space = vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), Object::string_literal(vec![9u8, 8, 7, 1, 2, 3])];
        let indexed = Stream::new(dictionary! { "Width" => 2, "Height" => 1, "BitsPerComponent" => 1, "ColorSpace" => space }, vec![0b0100_0000]);
        assert_eq!(decode_samples(&doc, &indexed).unwrap().to_rgb8().into_raw(), [9, 8, 7, 1, 2, 3]);
    }

    #[test]
    fn compress_shrinks_but_never_grows() {
        let big = image_pdf(&photo(1500, 900), true);
        let out = run(&PdfCompressTool, vec![big.clone()], &[("level", "strong")]).unwrap();
        assert!(out.files[0].bytes.len() * 4 < big.bytes.len());
        assert_eq!(load(&out.files[0]).unwrap().get_pages().len(), 1);
        let again = run(&PdfCompressTool, vec![out.files[0].clone()], &[("level", "lossless")]).unwrap();
        assert!(again.files[0].bytes.len() <= out.files[0].bytes.len());
        assert!(run(&PdfCompressTool, vec![sample(1)], &[("level", "x")]).is_err());
    }

    #[test]
    fn password_round_trip() {
        let locked = run(&PdfProtectTool, vec![sample(2)], &[("password", "pä55"), ("owner_password", "boss"), ("allow_copy", "no")]).unwrap().files;
        assert!(run(&PdfTextTool, locked.clone(), &[]).unwrap_err().to_string().contains("pdf-unlock"));
        // A locked file must never be dropped silently from a merge.
        assert!(run(&crate::tools::pdf::PdfMergeTool, vec![locked[0].clone(), sample(1)], &[]).is_err());
        assert!(run(&PdfUnlockTool, locked.clone(), &[("password", "wrong")]).is_err());
        assert!(run(&PdfUnlockTool, locked.clone(), &[]).is_err());
        for password in ["pä55", "boss"] {
            let open = run(&PdfUnlockTool, locked.clone(), &[("password", password)]).unwrap();
            assert_eq!(page_texts(&open.files[0]), ["Page 1", "Page 2"]);
        }
        assert!(run(&PdfProtectTool, vec![sample(1)], &[]).is_err());
        assert!(run(&PdfProtectTool, vec![sample(1)], &[("password", "a"), ("allow_print", "no")]).is_err());
        assert!(run(&PdfUnlockTool, vec![sample(1)], &[("password", "a")]).is_err());
    }

    #[test]
    fn metadata_edit_and_remove() {
        let out = run(&PdfMetadataTool, vec![sample(1)], &[("title", "Résumé"), ("author", "Ferris")]).unwrap();
        let doc = load(&out.files[0]).unwrap();
        let info = lookup_dict(&doc, &doc.trailer, b"Info").unwrap();
        assert_eq!(string_value(&doc, info.get(b"Title").unwrap()), "Résumé");
        let bare = run(&PdfMetadataTool, out.files, &[("mode", "remove")]).unwrap();
        assert!(!bare.files[0].bytes.windows(6).any(|w| w == b"Ferris"));
        assert!(run(&PdfMetadataTool, vec![sample(1)], &[]).is_err());
    }

    #[test]
    fn attachments_are_extracted_with_safe_names() {
        let mut doc = load(&sample(1)).unwrap();
        let mut names = Vec::new();
        for body in ["one", "two"] {
            let data = doc.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, body.into()));
            let spec = doc.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal("../../a.txt"), "EF" => dictionary! { "F" => data } });
            names.extend([Object::string_literal(body), spec.into()]);
        }
        doc.catalog_mut().unwrap().set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => names } });
        let out = run(&PdfAttachmentsTool, vec![to_file(doc)], &[]).unwrap();
        let got: Vec<(&str, &[u8])> = out.files.iter().map(|f| (f.name.as_str(), f.bytes.as_slice())).collect();
        assert_eq!(got, [("a.txt", &b"one"[..]), ("2-a.txt", b"two")]);
        assert!(run(&PdfAttachmentsTool, vec![sample(1)], &[]).is_err());
    }
}
