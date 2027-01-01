//! Page-level PDF tools: stamping, cropping, resizing, inserting, interleaving, and imposition.
use crate::tool::{FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolError, ToolInput, ToolMetadata, ToolOutput, ToolSchema};
use crate::tools::pdf::parse_page_ranges;
use crate::tools::pdf_forms::flatten_annotations;
use crate::tools::pdf_util::*;
use lopdf::{dictionary, Document, Object, ObjectId};

pub(super) fn selected_pages(input: &ToolInput, pages: &[ObjectId]) -> Result<Vec<ObjectId>, ToolError> {
    let spec = input.param("pages").filter(|s| !s.trim().is_empty()).unwrap_or("all");
    Ok(parse_page_ranges(spec, pages.len() as u32)?.into_iter().map(|n| pages[n as usize - 1]).collect())
}

pub(super) fn pages_field() -> FieldSpec {
    text_field("pages", "Pages", "`all`, `odd`, `even`, or ranges like `1-3, 5`", Some("all"))
}

pub struct PdfHeaderFooterTool;

const SLOTS: [&str; 6] = ["header_left", "header_center", "header_right", "footer_left", "footer_center", "footer_right"];

impl Tool for PdfHeaderFooterTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "pdf-header-footer",
            "PDF Page Numbers, Header & Footer",
            "Add page numbers, headers, footers, or Bates numbers to a PDF. Use {n} for the number and {total} for the page count.",
            &["pdf", "page-numbers", "header", "footer", "bates", "numbering", "stamp", "legal"],
            &[
                ToolAlias { id: "pdf-page-numbers", description: "Add `1 / 10` page numbers to the footer", preset_params: &[("footer_center", "{n} / {total}")] },
                ToolAlias { id: "pdf-bates", description: "Add Bates numbers such as DOC-000001", preset_params: &[("footer_center", ""), ("footer_right", "DOC-{n}"), ("digits", "6")] },
            ],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                pdf_field("PDF to stamp"),
                text_field("footer_center", "Footer Centre", "e.g. `Page {n} of {total}`", Some("Page {n} of {total}")),
                text_field("footer_left", "Footer Left", "Optional text", None),
                text_field("footer_right", "Footer Right", "Optional text, e.g. `DOC-{n}` with 6 digits", None),
                text_field("header_left", "Header Left", "Optional text", None),
                text_field("header_center", "Header Centre", "Optional text", None),
                text_field("header_right", "Header Right", "Optional text", None),
                number("start", "First Number", "Number given to the first stamped page", Some("1")),
                number("digits", "Minimum Digits", "Pads with zeros, e.g. 6 gives 000001", Some("1")),
                number("font_size", "Font Size (pt)", "4 to 72", Some("10")),
                number("margin", "Margin (pt)", "Distance from the page edge", Some("28")),
                pages_field(),
            ],
            outputs: pdf_out("Stamped PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let pages = localise_pages(&mut doc)?;
        let chosen = selected_pages(&input, &pages)?;
        let size = input.param_f64("font_size", 10.0)?.clamp(4.0, 72.0);
        let margin = input.param_f64("margin", 28.0)?.clamp(0.0, 300.0);
        let start = input.param_usize("start", 1)?.min(999_999_999);
        let digits = input.param_usize("digits", 1)?.clamp(1, 12);
        let slots: Vec<(&str, &str)> = SLOTS.iter().filter_map(|s| input.param(s).map(|t| (*s, t.trim()))).filter(|(_, t)| !t.is_empty()).collect();
        if slots.is_empty() {
            return Err(err("enter text for at least one header or footer position"));
        }
        let font = builtin_font(&mut doc, "Helvetica");
        for (i, &page) in chosen.iter().enumerate() {
            let v = view(&doc, page);
            let name = add_resource(&mut doc, page, "Font", font)?;
            let mut ops = matrix_ops(&v.to_user);
            for (slot, template) in &slots {
                let label = template.replace("{n}", &format!("{:0digits$}", start + i)).replace("{total}", &pages.len().to_string());
                let bytes = win_ansi(&label)?;
                let width = helvetica_width(&bytes, size);
                let x = match slot.rsplit('_').next() {
                    Some("left") => margin,
                    Some("right") => v.width - margin - width,
                    _ => (v.width - width) / 2.0,
                };
                let y = if slot.starts_with("header") { v.height - margin - size * 0.72 } else { margin };
                ops.push_str(&format!("0 g BT /{name} {size} Tf {x:.2} {y:.2} Td {} Tj ET\n", hex_string(&bytes)));
            }
            draw_over(&mut doc, page, ops)?;
        }
        Ok(ToolOutput::text_only(format!("Stamped {} of {} page(s)", chosen.len(), pages.len()))
            .with_meta("stamped_pages", chosen.len().to_string())
            .with_meta("last_number", format!("{:0digits$}", start + chosen.len() - 1))
            .with_file(finish(doc, file, "numbered")?))
    }
}

pub struct PdfCropTool;

impl Tool for PdfCropTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-crop", "PDF Crop Margins", "Trim the visible margins of PDF pages. Cropped content is hidden, not deleted, so do not use this to remove sensitive data.", &["pdf", "crop", "trim", "margins", "cropbox"], &[])
    }

    fn schema(&self) -> ToolSchema {
        let side = |name: &str, label: &str| number(name, label, "Points to trim (72 pt = 1 inch)", Some("36"));
        ToolSchema {
            inputs: vec![pdf_field("PDF to crop"), side("top", "Top (pt)"), side("right", "Right (pt)"), side("bottom", "Bottom (pt)"), side("left", "Left (pt)"), pages_field()],
            outputs: pdf_out("Cropped PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let pages = localise_pages(&mut doc)?;
        let chosen = selected_pages(&input, &pages)?;
        let trim = |key| input.param_f64(key, 36.0);
        let (top, right, bottom, left) = (trim("top")?, trim("right")?, trim("bottom")?, trim("left")?);
        if [top, right, bottom, left].iter().any(|v| *v < 0.0 || !v.is_finite()) {
            return Err(err("margins must be zero or more"));
        }
        for &page in &chosen {
            let v = view(&doc, page);
            if left + right >= v.width - 1.0 || top + bottom >= v.height - 1.0 {
                return Err(err(format!("those margins leave nothing visible on a {:.0} x {:.0} pt page", v.width, v.height)));
            }
            let (x0, y0) = apply(&v.to_user, left, bottom);
            let (x1, y1) = apply(&v.to_user, v.width - right, v.height - top);
            let crop = Rect::from_slice(&[x0, y0, x1, y1]).ok_or_else(|| failed("bad crop box"))?;
            page_dict(&mut doc, page)?.set("CropBox", crop.to_object());
        }
        Ok(ToolOutput::text_only(format!("Cropped {} page(s); the trimmed content is hidden, not deleted", chosen.len()))
            .with_meta("cropped_pages", chosen.len().to_string())
            .with_file(finish(doc, file, "cropped")?))
    }
}

pub struct PdfResizeTool;

impl Tool for PdfResizeTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-resize", "PDF Page Resizer", "Scale PDF pages to A3, A4, A5, Letter, Legal, or Tabloid while keeping proportions, orientation, and links.", &["pdf", "resize", "scale", "a4", "letter", "paper", "page-size"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                pdf_field("PDF to resize"),
                choice("size", "Page Size", "Target paper size", &["a4", "letter", "legal", "a3", "a5", "tabloid"]),
                number("margin", "Margin (pt)", "Extra white space around the page content", Some("0")),
                pages_field(),
            ],
            outputs: pdf_out("Resized PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let pages = localise_pages(&mut doc)?;
        let chosen = selected_pages(&input, &pages)?;
        let size = input.param("size").unwrap_or("a4");
        let (short, long) = paper_size(size)?;
        let margin = input.param_f64("margin", 0.0)?.clamp(0.0, short / 2.0 - 10.0);
        for &page in &chosen {
            let b = page_box(&doc, page);
            let (w, h) = if b.width() > b.height() { (long, short) } else { (short, long) };
            let scale = ((w - margin * 2.0) / b.width()).min((h - margin * 2.0) / b.height());
            let m = [scale, 0.0, 0.0, scale, (w - b.width() * scale) / 2.0 - b.x0 * scale, (h - b.height() * scale) / 2.0 - b.y0 * scale];
            // Clip to the old visible area so content outside it does not reappear.
            let clip = format!("{} {} {} {} re W n\n", b.x0, b.y0, b.width(), b.height());
            wrap_content(&mut doc, page, format!("q\n{}{clip}", matrix_ops(&m)), "\nQ\n".into())?;
            transform_annotations(&mut doc, page, &m);
            let dict = page_dict(&mut doc, page)?;
            for key in [&b"CropBox"[..], b"BleedBox", b"TrimBox", b"ArtBox"] {
                dict.remove(key);
            }
            dict.set("MediaBox", vec![0.into(), 0.into(), w.into(), h.into()]);
        }
        Ok(ToolOutput::text_only(format!("Resized {} page(s) to {size}", chosen.len()))
            .with_meta("resized_pages", chosen.len().to_string())
            .with_file(finish(doc, file, size)?))
    }
}

fn transform_annotations(doc: &mut Document, page: ObjectId, m: &Matrix) {
    let annots: Vec<ObjectId> = doc
        .get_dictionary(page)
        .ok()
        .and_then(|d| lookup(doc, d, b"Annots"))
        .and_then(|a| a.as_array().ok())
        .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default();
    for id in annots {
        for key in [&b"Rect"[..], b"QuadPoints", b"Vertices", b"L"] {
            let Some(points) = doc.get_dictionary(id).ok().and_then(|d| d.get(key).ok()).map(|o| numbers(doc, o)) else { continue };
            let moved: Vec<Object> = points.chunks_exact(2).flat_map(|p| { let (x, y) = apply(m, p[0], p[1]); [x.into(), y.into()] }).collect();
            if let Ok(dict) = doc.get_dictionary_mut(id) {
                dict.set(key, moved);
            }
        }
    }
}

pub struct PdfInsertBlankTool;

impl Tool for PdfInsertBlankTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-insert-blank", "Insert Blank PDF Pages", "Insert blank pages at the start, after chosen pages, or after every page, matching the neighbouring page size.", &["pdf", "blank", "insert", "empty", "page", "add"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                pdf_field("PDF to add pages to"),
                text_field("after", "Insert After", "Page ranges like `1, 3-4`, `all`, `odd`, or `0` for the start", Some("1")),
                number("count", "Blank Pages Each Time", "1 to 100", Some("1")),
            ],
            outputs: pdf_out("Updated PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let count = input.param_usize("count", 1)?;
        if !(1..=100).contains(&count) {
            return Err(err("count must be between 1 and 100"));
        }
        let pages = localise_pages(&mut doc)?;
        let spec = input.param("after").unwrap_or("1");
        let (zeros, rest): (Vec<&str>, Vec<&str>) = spec.split(',').map(str::trim).filter(|s| !s.is_empty()).partition(|s| *s == "0");
        let after = if rest.is_empty() && !zeros.is_empty() { Vec::new() } else { parse_page_ranges(&rest.join(","), pages.len() as u32)? };
        let mut order = Vec::new();
        let add = |doc: &mut Document, order: &mut Vec<ObjectId>, like: ObjectId| {
            let v = view(doc, like);
            for _ in 0..count {
                order.push(add_blank_page(doc, v.width, v.height, String::new(), dictionary! {}));
            }
        };
        if !zeros.is_empty() {
            add(&mut doc, &mut order, pages[0]);
        }
        for (i, &page) in pages.iter().enumerate() {
            order.push(page);
            if after.contains(&(i as u32 + 1)) {
                add(&mut doc, &mut order, page);
            }
        }
        set_pages(&mut doc, &order)?;
        let added = order.len() - pages.len();
        Ok(ToolOutput::text_only(format!("Inserted {added} blank page(s); the PDF now has {}", order.len()))
            .with_meta("pages", order.len().to_string())
            .with_file(finish(doc, file, "with-blanks")?))
    }
}

pub struct PdfInterleaveTool;

impl Tool for PdfInterleaveTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-interleave", "Interleave PDF Scans", "Merge separately scanned front and back pages into the right order, reversing the back pages when needed.", &["pdf", "interleave", "duplex", "scan", "front", "back", "alternate", "mix"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Fronts, then Backs", "Two PDFs: odd pages first, even pages second", FieldKind::FileList { accept: vec!["application/pdf".into()] }, true, None),
                choice("backs", "Back Page Order", "`reversed` suits a stack flipped over and scanned last page first", &["reversed", "normal"]),
            ],
            outputs: pdf_out("Interleaved PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let [front_file, back_file] = &input.files[..] else {
            return Err(err("provide exactly two PDFs: the front pages, then the back pages"));
        };
        let (mut doc, mut backs_doc) = (load(front_file)?, load(back_file)?);
        let fronts = localise_pages(&mut doc)?;
        backs_doc.renumber_objects_with(doc.max_id + 1);
        let mut backs = localise_pages(&mut backs_doc)?;
        match input.param("backs").unwrap_or("reversed") {
            "reversed" => backs.reverse(),
            "normal" => {}
            other => return Err(err(format!("unsupported back page order `{other}`"))),
        }
        doc.max_id = backs_doc.max_id;
        doc.objects.extend(backs_doc.objects);
        let mut order = Vec::new();
        for i in 0..fronts.len().max(backs.len()) {
            order.extend(fronts.get(i).into_iter().chain(backs.get(i)).copied());
        }
        set_pages(&mut doc, &order)?;
        let note = if fronts.len() != backs.len() { format!(" (page counts differ: {} and {})", fronts.len(), backs.len()) } else { String::new() };
        Ok(ToolOutput::text_only(format!("Interleaved {} pages{note}", order.len()))
            .with_meta("pages", order.len().to_string())
            .with_file(finish(doc, front_file, "interleaved")?))
    }
}

pub struct PdfNupTool;

impl Tool for PdfNupTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "pdf-nup",
            "PDF N-up & Booklet",
            "Print several PDF pages per sheet, or arrange pages as a fold-and-staple booklet.",
            &["pdf", "n-up", "2-up", "4-up", "booklet", "imposition", "print", "sheet", "handout"],
            &[ToolAlias { id: "pdf-booklet", description: "Arrange PDF pages as a printable booklet", preset_params: &[("layout", "booklet")] }],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                pdf_field("PDF to lay out"),
                choice("layout", "Layout", "Pages per sheet, or booklet", &["2", "4", "6", "9", "16", "booklet"]),
                choice("size", "Sheet Size", "Paper size of the output sheets", &["a4", "letter", "legal", "a3", "tabloid"]),
                number("gap", "Gap (pt)", "Space around each page", Some("10")),
                choice("border", "Border", "Thin line around each page", &["no", "yes"]),
            ],
            outputs: pdf_out("Laid-out PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let pages = localise_pages(&mut doc)?;
        // Annotations cannot live on a scaled-down page, so draw their appearance into the content.
        flatten_annotations(&mut doc, &pages, false)?;
        let layout = input.param("layout").unwrap_or("2");
        let (short, long) = paper_size(input.param("size").unwrap_or("a4"))?;
        let gap = input.param_f64("gap", 10.0)?.clamp(0.0, 72.0);
        let border = input.param("border") == Some("yes");
        let mut slots: Vec<Option<ObjectId>> = pages.iter().copied().map(Some).collect();
        let landscape_source = { let v = view(&doc, pages[0]); v.width > v.height };
        let (mut cols, mut rows) = match layout {
            "2" | "booklet" => (2, 1),
            "4" => (2, 2),
            "6" => (3, 2),
            "9" => (3, 3),
            "16" => (4, 4),
            other => return Err(err(format!("unsupported layout `{other}`"))),
        };
        let mut wide_sheet = (cols != rows) != landscape_source;
        if cols == rows {
            wide_sheet = landscape_source;
        }
        if layout == "booklet" {
            wide_sheet = true;
            slots = booklet_order(&slots);
        } else if landscape_source && cols != rows {
            (cols, rows) = (rows, cols);
        }
        let (sw, sh) = if wide_sheet { (long, short) } else { (short, long) };
        let (cw, ch) = (sw / cols as f64, sh / rows as f64);
        let mut sheets = Vec::new();
        for group in slots.chunks(cols * rows) {
            let mut ops = String::new();
            let mut xobjects = dictionary! {};
            for (i, page) in group.iter().enumerate() {
                let Some(page) = *page else { continue };
                let (form, w, h) = page_to_form(&mut doc, page)?;
                let scale = ((cw - gap * 2.0) / w).min((ch - gap * 2.0) / h);
                let x = (i % cols) as f64 * cw + (cw - w * scale) / 2.0;
                let y = sh - ((i / cols) + 1) as f64 * ch + (ch - h * scale) / 2.0;
                let name = format!("P{i}");
                ops.push_str(&format!("q\n{}/{name} Do\nQ\n", matrix_ops(&[scale, 0.0, 0.0, scale, x, y])));
                if border {
                    ops.push_str(&format!("q 0.5 w 0.5 G {x:.2} {y:.2} {:.2} {:.2} re S Q\n", w * scale, h * scale));
                }
                xobjects.set(name, form);
            }
            sheets.push(add_blank_page(&mut doc, sw, sh, ops, dictionary! { "XObject" => xobjects }));
        }
        set_pages(&mut doc, &sheets)?;
        drop_page_links(&mut doc)?;
        let note = if layout == "booklet" { "; print double-sided, flipping on the short edge, then fold" } else { "" };
        Ok(ToolOutput::text_only(format!("Placed {} pages on {} sheet side(s){note}", pages.len(), sheets.len()))
            .with_meta("source_pages", pages.len().to_string())
            .with_meta("sheets", sheets.len().to_string())
            .with_file(finish(doc, file, if layout == "booklet" { "booklet" } else { "n-up" })?))
    }
}

/// Removes catalog entries that point at the original pages, which no longer exist as pages.
fn drop_page_links(doc: &mut Document) -> Result<(), ToolError> {
    let catalog = doc.catalog_mut().map_err(failed)?;
    for key in [&b"Outlines"[..], b"Dests", b"Names", b"OpenAction", b"AcroForm", b"StructTreeRoot", b"MarkInfo", b"PageLabels", b"Threads"] {
        catalog.remove(key);
    }
    Ok(())
}

/// Saddle-stitch order: sheet sides read last|first, second|second-last, and so on.
fn booklet_order<T: Copy>(pages: &[Option<T>]) -> Vec<Option<T>> {
    let total = pages.len().next_multiple_of(4);
    let at = |i: usize| pages.get(i).copied().flatten();
    (0..total / 2).flat_map(|side| if side % 2 == 0 { [at(total - 1 - side), at(side)] } else { [at(side), at(total - 1 - side)] }).collect()
}

pub struct TextToPdfTool;

impl Tool for TextToPdfTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            supports_stdin: true,
            heavy_native: false,
            sample_input: "FerrisKit\n\nThis text becomes a clean, paginated PDF. Long lines wrap automatically at word boundaries.",
            ..meta("text-to-pdf", "Text → PDF", "Turn plain text into a paginated PDF with word wrap, font, size, and margin control.", &["text", "pdf", "txt-to-pdf", "convert", "document", "print"], &[])
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("text", "Text", "Plain text to convert", FieldKind::MultilineText, true, None),
                choice("font", "Font", "Built-in PDF font", &["helvetica", "courier"]),
                number("font_size", "Font Size (pt)", "4 to 72", Some("11")),
                choice("size", "Page Size", "Paper size", &["a4", "letter", "legal", "a5"]),
                number("margin", "Margin (pt)", "Page margin", Some("56")),
            ],
            outputs: pdf_out("Text PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let text = input.text.as_deref().unwrap_or("").trim_start_matches('\u{feff}').replace('\t', "    ");
        if text.trim().is_empty() {
            return Err(err("enter some text to convert"));
        }
        let size = input.param_f64("font_size", 11.0)?.clamp(4.0, 72.0);
        let (w, h) = paper_size(input.param("size").unwrap_or("a4"))?;
        let margin = input.param_f64("margin", 56.0)?.clamp(0.0, w / 2.0 - 40.0);
        let (base, mono) = match input.param("font").unwrap_or("helvetica") {
            "helvetica" => ("Helvetica", false),
            "courier" => ("Courier", true),
            other => return Err(err(format!("unsupported font `{other}`"))),
        };
        // Form feeds are page breaks in plain text files.
        let sections: Vec<&str> = text.split('\u{c}').collect();
        for line in sections.iter().flat_map(|s| s.lines()) {
            win_ansi(line)?;
        }
        let width_of = |s: &str| if mono { s.chars().count() as f64 * size * 0.6 } else { helvetica_width(&win_ansi(s).unwrap_or_default(), size) };
        let leading = size * 1.35;
        let per_page = (((h - margin * 2.0) / leading).floor() as usize).max(1);
        let mut doc = Document::with_version("1.5");
        let font = builtin_font(&mut doc, base);
        let wrapped: Vec<Vec<String>> = sections.iter().map(|s| wrap_lines(s, w - margin * 2.0, width_of)).collect();
        let mut pages = Vec::new();
        for chunk in wrapped.iter().flat_map(|lines| lines.chunks(per_page)) {
            let mut ops = format!("BT /F1 {size} Tf {leading:.2} TL {margin:.2} {:.2} Td\n", h - margin - size);
            for line in chunk {
                ops.push_str(&format!("{} Tj T*\n", hex_string(&win_ansi(line.trim_end())?)));
            }
            ops.push_str("ET");
            pages.push(add_blank_page(&mut doc, w, h, ops, dictionary! { "Font" => dictionary! { "F1" => font } }));
        }
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog" });
        doc.trailer.set("Root", catalog);
        set_pages(&mut doc, &pages)?;
        let source = FilePayload { name: "text.txt".into(), mime: "text/plain".into(), bytes: Vec::new() };
        Ok(ToolOutput::text_only(format!("Created a {}-page PDF", pages.len())).with_meta("pages", pages.len().to_string()).with_file(finish(doc, &source, "document")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::pdf_util::testing::*;

    #[test]
    fn stamps_numbers_and_bates() {
        let out = run(&PdfHeaderFooterTool, vec![sample(3)], &[("footer_center", "{n}/{total}"), ("header_left", "Café")]).unwrap();
        let texts = page_texts(&out.files[0]);
        assert!(texts[1].contains("Page 2") && texts[1].contains("2/3") && texts[1].contains("Café"), "{texts:?}");
        let bates = run(&PdfHeaderFooterTool, vec![sample(2)], &[("footer_right", "AB-{n}"), ("digits", "6"), ("start", "41"), ("pages", "2")]).unwrap();
        let texts = page_texts(&bates.files[0]);
        assert!(!texts[0].contains("AB-") && texts[1].contains("AB-000041"), "{texts:?}");
        assert!(run(&PdfHeaderFooterTool, vec![sample(1)], &[]).is_err());
        assert!(run(&PdfHeaderFooterTool, vec![sample(1)], &[("footer_left", "漢")]).is_err());
    }

    #[test]
    fn crop_and_resize_respect_rotation() {
        let mut doc = load(&sample(1)).unwrap();
        let page = localise_pages(&mut doc).unwrap()[0];
        page_dict(&mut doc, page).unwrap().set("Rotate", 90);
        let out = run(&PdfCropTool, vec![to_file(doc)], &[("top", "10"), ("right", "0"), ("bottom", "0"), ("left", "0")]).unwrap();
        let cropped = load(&out.files[0]).unwrap();
        // Rotated 90 degrees clockwise, the displayed top edge is the page's left edge.
        let b = page_box(&cropped, cropped.page_iter().next().unwrap());
        assert_eq!((b.x0, b.y0, b.x1, b.y1), (10.0, 0.0, 612.0, 792.0));
        assert!(run(&PdfCropTool, vec![sample(1)], &[("left", "700")]).is_err());

        let out = run(&PdfResizeTool, vec![sample(1)], &[("size", "a5")]).unwrap();
        let resized = load(&out.files[0]).unwrap();
        let b = page_box(&resized, resized.page_iter().next().unwrap());
        assert_eq!((b.width(), b.height()), (419.53, 595.28));
        assert_eq!(page_texts(&out.files[0]), ["Page 1"]);
        assert!(run(&PdfResizeTool, vec![sample(1)], &[("size", "b9")]).is_err());
    }

    #[test]
    fn inserts_blanks_and_interleaves() {
        let out = run(&PdfInsertBlankTool, vec![sample(2)], &[("after", "0,2")]).unwrap();
        assert_eq!(page_texts(&out.files[0]), ["", "Page 1", "Page 2", ""]);
        assert!(run(&PdfInsertBlankTool, vec![sample(2)], &[("after", "9")]).is_err());

        let out = run(&PdfInterleaveTool, vec![sample(2), sample(2)], &[]).unwrap();
        assert_eq!(page_texts(&out.files[0]), ["Page 1", "Page 2", "Page 2", "Page 1"]);
        assert!(run(&PdfInterleaveTool, vec![sample(2)], &[]).is_err());
    }

    #[test]
    fn nup_and_booklet_layouts() {
        let out = run(&PdfNupTool, vec![sample(5)], &[("layout", "4")]).unwrap();
        let texts = page_texts(&out.files[0]);
        assert_eq!(texts.len(), 2);
        assert!(texts[0].contains("Page 4") && texts[1].contains("Page 5"), "{texts:?}");
        let order = booklet_order(&[1, 2, 3, 4, 5].map(Some));
        assert_eq!(order, [None, Some(1), Some(2), None, None, Some(3), Some(4), Some(5)]);
        assert!(run(&PdfNupTool, vec![sample(1)], &[("layout", "5")]).is_err());
    }

    #[test]
    fn text_becomes_pages() {
        let input = ToolInput::from_text("word ".repeat(3000)).with_param("size", "a5");
        let out = TextToPdfTool.execute(input).unwrap();
        let texts = page_texts(&out.files[0]);
        assert!(texts.len() > 1);
        assert_eq!(texts.iter().map(|t| t.matches("word").count()).sum::<usize>(), 3000);
        assert!(TextToPdfTool.execute(ToolInput::from_text(" ")).is_err());
    }
}
