use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use crate::tools::pdf::parse_page_ranges;
use image::codecs::jpeg::JpegEncoder;
use image::GenericImageView;
use lopdf::{dictionary, Document, Object, Stream};

pub struct ImagesToPdfTool;

impl Tool for ImagesToPdfTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "images-to-pdf",
            name: "Images → PDF Builder",
            category: ToolCategory::Pdf,
            description: "Combine one or more PNG, JPEG, or WebP images into a clean multi-page PDF document (Fit, A4, or US Letter) in pure Rust.",
            keywords: &["images", "pdf", "jpg-to-pdf", "png-to-pdf", "combine", "document"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Image Files", "Select one or more PNG, JPEG, or WebP images", FieldKind::FileList { accept: vec!["image/png".into(), "image/jpeg".into(), "image/webp".into()] }, true, None),
                FieldSpec::new("page_size", "Page Size", "fit (exact image dimensions), a4, or letter", FieldKind::Select { options: vec!["a4".into(), "letter".into(), "fit".into()] }, false, Some("a4")),
                FieldSpec::new("margin", "Margin (pt)", "Page margin in PDF points (for a4/letter, default 24)", FieldKind::Number, false, Some("24")),
                FieldSpec::new("quality", "JPEG Quality (1-100)", "Image compression quality inside PDF", FieldKind::Number, false, Some("85")),
            ],
            outputs: vec![FieldSpec::new("file", "Built PDF", "Downloadable multi-page PDF", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.is_empty() {
            return Err(ToolError::InvalidInput("select at least one PNG, JPEG, or WebP image".into()));
        }
        let page_size = input.param("page_size").unwrap_or("a4").to_ascii_lowercase();
        let margin = input.param_f64("margin", 24.0)?.clamp(0.0, 144.0);
        let quality = input.param_usize("quality", 85)?.clamp(10, 100) as u8;

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::with_capacity(input.files.len());

        for f in &input.files {
            if f.bytes.is_empty() {
                return Err(ToolError::InvalidInput(format!("image `{}` is empty", f.name)));
            }
            let img = image::load_from_memory(&f.bytes)
                .map_err(|e| ToolError::ProcessingError(format!("failed decoding `{}`: {e}", f.name)))?;
            let (iw, ih) = img.dimensions();
            let rgb = img.to_rgb8();
            let mut jpg_bytes = Vec::new();
            let mut enc = JpegEncoder::new_with_quality(&mut jpg_bytes, quality);
            enc.encode_image(&rgb).map_err(|e| ToolError::ProcessingError(e.to_string()))?;

            let img_stream = Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => iw as i64,
                    "Height" => ih as i64,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                    "Filter" => "DCTDecode",
                },
                jpg_bytes,
            );
            let img_id = doc.add_object(img_stream);

            let (pw, ph, draw_w, draw_h, ox, oy) = match page_size.as_str() {
                "fit" => (iw as f64, ih as f64, iw as f64, ih as f64, 0.0, 0.0),
                "letter" => fit_image_in_page(iw as f64, ih as f64, 612.0, 792.0, margin),
                _ => fit_image_in_page(iw as f64, ih as f64, 595.28, 841.89, margin),
            };

            let content = format!("q {draw_w:.2} 0 0 {draw_h:.2} {ox:.2} {oy:.2} cm /Im0 Do Q\n");
            let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
            let resources = dictionary! {
                "XObject" => dictionary! { "Im0" => img_id },
            };
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), (pw as f32).into(), (ph as f32).into()],
                "Resources" => resources,
                "Contents" => content_id,
            });
            kids.push(Object::Reference(page_id));
        }

        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => input.files.len() as i64,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);

        let mut out_bytes = Vec::new();
        doc.save_to(&mut out_bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let out_len = out_bytes.len();

        Ok(ToolOutput::text_only(format!("Built images.pdf from {} image(s) ({out_len} B)", input.files.len()))
            .with_meta("pages", input.files.len().to_string())
            .with_meta("page_size", page_size)
            .with_meta("output_bytes", out_len.to_string())
            .with_file(FilePayload { name: "images.pdf".into(), mime: "application/pdf".into(), bytes: out_bytes }))
    }
}

fn fit_image_in_page(iw: f64, ih: f64, pw: f64, ph: f64, margin: f64) -> (f64, f64, f64, f64, f64, f64) {
    let avail_w = (pw - 2.0 * margin).max(1.0);
    let avail_h = (ph - 2.0 * margin).max(1.0);
    let scale = (avail_w / iw.max(1.0)).min(avail_h / ih.max(1.0));
    let dw = iw * scale;
    let dh = ih * scale;
    let ox = (pw - dw) / 2.0;
    let oy = (ph - dh) / 2.0;
    (pw, ph, dw, dh, ox, oy)
}

pub struct PdfWatermarkTool;

impl Tool for PdfWatermarkTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-watermark",
            name: "PDF Text Watermark",
            category: ToolCategory::Pdf,
            description: "Stamp diagonal or header text watermarks (e.g. `CONFIDENTIAL`, `DRAFT`) onto selected or all PDF pages in pure Rust.",
            keywords: &["pdf", "watermark", "stamp", "confidential", "draft", "brand"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source PDF", "PDF document to watermark", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None),
                FieldSpec::new("watermark", "Watermark Text", "Text stamped across pages", FieldKind::Text, true, Some("CONFIDENTIAL")),
                FieldSpec::new("font_size", "Font Size (pt)", "Text size (12 to 120 pt)", FieldKind::Number, false, Some("54")),
                FieldSpec::new("angle", "Angle (deg)", "Rotation angle (e.g. 45 for diagonal, 0 for horizontal)", FieldKind::Number, false, Some("45")),
                FieldSpec::new("gray", "Shade (0.0=Black .. 0.9=Light)", "Grayscale shade (default 0.78 light gray)", FieldKind::Number, false, Some("0.78")),
                FieldSpec::new("pages", "Pages", "`all`, `odd`, `even`, or ranges like `1-3`", FieldKind::Text, false, Some("all")),
            ],
            outputs: vec![FieldSpec::new("file", "Watermarked PDF", "Downloadable watermarked PDF", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a PDF file to watermark".into()))?;
        let wm_text = input.param("watermark").unwrap_or("CONFIDENTIAL").trim();
        if wm_text.is_empty() {
            return Err(ToolError::InvalidInput("watermark text cannot be empty".into()));
        }
        let font_size = input.param_f64("font_size", 54.0)?.clamp(10.0, 140.0);
        let angle_deg = input.param_f64("angle", 45.0)?;
        let gray = input.param_f64("gray", 0.78)?.clamp(0.0, 0.95);
        let pages_spec = input.param("pages").unwrap_or("all");

        let mut doc = Document::load_mem(&file.bytes)
            .map_err(|e| ToolError::ProcessingError(format!("failed parsing PDF: {e}")))?;
        let page_map = doc.get_pages();
        let total = page_map.len() as u32;
        if total == 0 {
            return Err(ToolError::ProcessingError("PDF has 0 pages".into()));
        }
        let selected = parse_page_ranges(pages_spec, total)?;

        // Add standard Type1 Helvetica-Bold font object once.
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica-Bold",
        });

        let rad = angle_deg.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();
        let escaped = escape_pdf_text(wm_text);

        for p in &selected {
            let Some(&page_id) = page_map.get(p) else { continue; };

            // Determine page width/height from MediaBox (fallback US Letter 612 x 792).
            let (pw, ph) = page_mediabox_size(&doc, page_id).unwrap_or((612.0, 792.0));
            let approx_w = wm_text.len() as f64 * font_size * 0.55;
            let cx = (pw / 2.0) - (approx_w / 2.0) * cos;
            let cy = (ph / 2.0) - (approx_w / 2.0) * sin;

            let wm_stream_bytes = format!(
                "\nq\n{gray:.2} g\nBT\n/F_FKWM {font_size:.1} Tf\n{cos:.4} {sin:.4} {:.4} {cos:.4} {cx:.2} {cy:.2} Tm\n({escaped}) Tj\nET\nQ\n",
                -sin
            )
            .into_bytes();
            let wm_stream_id = doc.add_object(Stream::new(dictionary! {}, wm_stream_bytes));

            // Attach `/F_FKWM` to page `/Resources /Font` dictionary.
            ensure_page_font(&mut doc, page_id, font_id);

            // Append watermark stream to page `/Contents`.
            if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
                match page_dict.get(b"Contents").cloned() {
                    Ok(Object::Reference(existing_id)) => {
                        page_dict.set("Contents", Object::Array(vec![Object::Reference(existing_id), Object::Reference(wm_stream_id)]));
                    }
                    Ok(Object::Array(mut arr)) => {
                        arr.push(Object::Reference(wm_stream_id));
                        page_dict.set("Contents", Object::Array(arr));
                    }
                    _ => {
                        page_dict.set("Contents", Object::Reference(wm_stream_id));
                    }
                }
            }
        }

        let mut out_bytes = Vec::new();
        doc.save_to(&mut out_bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let stem = file.name.strip_suffix(".pdf").unwrap_or(&file.name);
        let out_name = format!("{stem}-watermarked.pdf");
        let out_len = out_bytes.len();

        Ok(ToolOutput::text_only(format!("Watermarked {} page(s) with \"{wm_text}\" ({out_len} B)", selected.len()))
            .with_meta("watermarked_pages", selected.len().to_string())
            .with_meta("output_bytes", out_len.to_string())
            .with_file(FilePayload { name: out_name, mime: "application/pdf".into(), bytes: out_bytes }))
    }
}

fn page_mediabox_size(doc: &Document, page_id: lopdf::ObjectId) -> Option<(f64, f64)> {
    let dict = doc.get_object(page_id).ok()?.as_dict().ok()?;
    let arr = dict.get(b"MediaBox").ok()?.as_array().ok()?;
    if arr.len() < 4 {
        return None;
    }
    let to_f = |o: &Object| match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    };
    let x0 = to_f(&arr[0])?;
    let y0 = to_f(&arr[1])?;
    let x1 = to_f(&arr[2])?;
    let y1 = to_f(&arr[3])?;
    Some(((x1 - x0).abs(), (y1 - y0).abs()))
}

fn ensure_page_font(doc: &mut Document, page_id: lopdf::ObjectId, font_id: lopdf::ObjectId) {
    let existing_res = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Resources").ok().cloned());

    match existing_res {
        Some(Object::Reference(res_id)) => {
            if let Ok(Object::Dictionary(ref mut res_dict)) = doc.get_object_mut(res_id) {
                insert_font_into_res_dict(res_dict, font_id);
            }
        }
        Some(Object::Dictionary(mut res_dict)) => {
            insert_font_into_res_dict(&mut res_dict, font_id);
            if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
                page_dict.set("Resources", Object::Dictionary(res_dict));
            }
        }
        _ => {
            if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
                page_dict.set("Resources", dictionary! { "Font" => dictionary! { "F_FKWM" => font_id } });
            }
        }
    }
}

fn insert_font_into_res_dict(res_dict: &mut lopdf::Dictionary, font_id: lopdf::ObjectId) {
    if let Ok(Object::Dictionary(ref mut font_dict)) = res_dict.get_mut(b"Font") {
        font_dict.set("F_FKWM", font_id);
    } else {
        res_dict.set("Font", dictionary! { "F_FKWM" => font_id });
    }
}

fn escape_pdf_text(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii())
        .map(|c| match c {
            '\\' => "\\\\".into(),
            '(' => "\\(".into(),
            ')' => "\\)".into(),
            other => other.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, ImageFormat, Rgba};
    use std::io::Cursor;

    #[test]
    fn images_to_pdf_and_pdf_watermark_roundtrip() {
        let img = ImageBuffer::from_fn(40, 20, |x, y| Rgba([(x * 6) as u8, (y * 10) as u8, 180, 255]));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();
        let f = FilePayload { name: "slide.png".into(), mime: "image/png".into(), bytes: png };

        let pdf_out = ImagesToPdfTool
            .execute(ToolInput::default().with_file(f.clone()).with_file(f).with_param("page_size", "a4"))
            .unwrap();
        assert_eq!(pdf_out.metadata.get("pages").map(String::as_str), Some("2"));
        let doc = Document::load_mem(&pdf_out.files[0].bytes).unwrap();
        assert_eq!(doc.get_pages().len(), 2);

        let wm_out = PdfWatermarkTool
            .execute(ToolInput::default().with_file(pdf_out.files[0].clone()).with_param("watermark", "DRAFT"))
            .unwrap();
        assert_eq!(wm_out.metadata.get("watermarked_pages").map(String::as_str), Some("2"));
        let wm_doc = Document::load_mem(&wm_out.files[0].bytes).unwrap();
        assert_eq!(wm_doc.get_pages().len(), 2);
    }
}
