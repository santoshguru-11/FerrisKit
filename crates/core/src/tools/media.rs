use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{GenericImageView, ImageFormat};
use lopdf::{Bookmark, Document, Object, ObjectId};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

pub struct ImageConvertTool;

impl Tool for ImageConvertTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "image-convert",
            name: "Image Converter & Resizer",
            category: ToolCategory::Media,
            description: "Convert images between PNG, JPEG, and WebP and resize cleanly using pure-Rust image decoding/encoding.",
            keywords: &["image", "png", "jpeg", "jpg", "webp", "resize", "convert"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new(
                    "format",
                    "Target Format",
                    "Output image format (png, jpeg, webp)",
                    FieldKind::Select {
                        options: vec!["webp".into(), "png".into(), "jpeg".into()],
                    },
                    false,
                    Some("webp"),
                ),
                FieldSpec::new(
                    "width",
                    "Width (px)",
                    "Optional target width in pixels",
                    FieldKind::Number,
                    false,
                    None,
                ),
                FieldSpec::new(
                    "height",
                    "Height (px)",
                    "Optional target height in pixels",
                    FieldKind::Number,
                    false,
                    None,
                ),
                FieldSpec::new(
                    "keep_aspect",
                    "Preserve Aspect Ratio",
                    "Keep original aspect ratio when resizing",
                    FieldKind::Bool,
                    false,
                    Some("true"),
                ),
                FieldSpec::new(
                    "quality",
                    "JPEG Quality (1-100)",
                    "Compression quality for JPEG output",
                    FieldKind::Number,
                    false,
                    Some("85"),
                ),
            ],
            outputs: vec![FieldSpec::new(
                "file",
                "Converted Image",
                "Converted image binary output",
                FieldKind::File {
                    accept: vec!["image/png".into(), "image/jpeg".into(), "image/webp".into()],
                },
                true,
                None,
            )],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| {
            ToolError::InvalidInput("provide an input image file (PNG, JPEG, or WebP)".into())
        })?;
        if file.bytes.is_empty() {
            return Err(ToolError::InvalidInput("input image file is empty".into()));
        }

        let target = input.param("format").unwrap_or("webp").to_ascii_lowercase();
        let (ext, mime) = match target.as_str() {
            "png" => ("png", "image/png"),
            "jpeg" | "jpg" => ("jpg", "image/jpeg"),
            "webp" => ("webp", "image/webp"),
            other => {
                return Err(ToolError::UnsupportedFormat(format!(
                    "unsupported image target format `{other}` (expected png, jpeg, or webp)"
                )))
            }
        };

        let target_w = parse_optional_dim(input.param("width"), "width")?;
        let target_h = parse_optional_dim(input.param("height"), "height")?;
        let keep_aspect = input.param_bool("keep_aspect", true);
        let quality = input.param_usize("quality", 85)?;
        if quality == 0 || quality > 100 {
            return Err(ToolError::InvalidInput(
                "JPEG quality must be between 1 and 100".into(),
            ));
        }

        let img = image::load_from_memory(&file.bytes)
            .map_err(|e| ToolError::ProcessingError(format!("failed to decode image: {e}")))?;
        let (orig_w, orig_h) = img.dimensions();

        let resized = match (target_w, target_h) {
            (Some(w), Some(h)) => {
                if keep_aspect {
                    img.resize(w, h, FilterType::Lanczos3)
                } else {
                    img.resize_exact(w, h, FilterType::Lanczos3)
                }
            }
            (Some(w), None) => {
                let h = ((orig_h as f64 * w as f64) / orig_w.max(1) as f64)
                    .round()
                    .max(1.0) as u32;
                img.resize_exact(w, h, FilterType::Lanczos3)
            }
            (None, Some(h)) => {
                let w = ((orig_w as f64 * h as f64) / orig_h.max(1) as f64)
                    .round()
                    .max(1.0) as u32;
                img.resize_exact(w, h, FilterType::Lanczos3)
            }
            (None, None) => img,
        };

        let (out_w, out_h) = resized.dimensions();
        let mut out_bytes = Vec::new();
        match ext {
            "png" => {
                resized
                    .write_to(&mut Cursor::new(&mut out_bytes), ImageFormat::Png)
                    .map_err(|e| ToolError::ProcessingError(format!("PNG encode failed: {e}")))?;
            }
            "jpg" => {
                let rgb = resized.to_rgb8();
                let mut encoder = JpegEncoder::new_with_quality(&mut out_bytes, quality as u8);
                encoder
                    .encode_image(&rgb)
                    .map_err(|e| ToolError::ProcessingError(format!("JPEG encode failed: {e}")))?;
            }
            "webp" => {
                resized
                    .write_to(&mut Cursor::new(&mut out_bytes), ImageFormat::WebP)
                    .map_err(|e| ToolError::ProcessingError(format!("WebP encode failed: {e}")))?;
            }
            _ => unreachable!(),
        }

        let stem = file
            .name
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(&file.name);
        let out_name = format!("{stem}.{ext}");
        let out_len = out_bytes.len();

        let mut output = ToolOutput::text_only(format!(
            "Converted {} ({}x{}, {} B) -> {} ({}x{}, {} B)",
            file.name,
            orig_w,
            orig_h,
            file.bytes.len(),
            out_name,
            out_w,
            out_h,
            out_len
        ))
        .with_meta("source_dimensions", format!("{orig_w}x{orig_h}"))
        .with_meta("output_dimensions", format!("{out_w}x{out_h}"))
        .with_meta("input_bytes", file.bytes.len().to_string())
        .with_meta("output_bytes", out_len.to_string())
        .with_meta("output_format", ext);

        output.files.push(FilePayload {
            name: out_name,
            mime: mime.into(),
            bytes: out_bytes,
        });

        Ok(output)
    }
}

fn parse_optional_dim(raw: Option<&str>, field: &str) -> Result<Option<u32>, ToolError> {
    match raw {
        Some(v) if !v.trim().is_empty() => {
            let n = v.trim().parse::<u32>().map_err(|_| {
                ToolError::InvalidInput(format!("`{field}` must be a positive integer, got `{v}`"))
            })?;
            if n == 0 || n > 16_384 {
                return Err(ToolError::InvalidInput(format!(
                    "`{field}` must be between 1 and 16384"
                )));
            }
            Ok(Some(n))
        }
        _ => Ok(None),
    }
}

pub struct PdfMergeTool;

impl Tool for PdfMergeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-merge",
            name: "PDF Merger",
            category: ToolCategory::Media,
            description: "Merge multiple PDF documents in order using pure-Rust lopdf without uploading files.",
            keywords: &["pdf", "merge", "combine", "join", "lopdf"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new(
                "files",
                "PDF Files",
                "Two or more PDF documents to merge in order",
                FieldKind::FileList {
                    accept: vec!["application/pdf".into()],
                },
                true,
                None,
            )],
            outputs: vec![FieldSpec::new(
                "file",
                "Merged PDF",
                "Combined PDF document",
                FieldKind::File {
                    accept: vec!["application/pdf".into()],
                },
                true,
                None,
            )],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.len() < 2 {
            return Err(ToolError::InvalidInput(
                "pdf-merge requires at least 2 PDF files".into(),
            ));
        }

        let mut documents = Vec::with_capacity(input.files.len());
        for file in &input.files {
            if file.bytes.is_empty() {
                return Err(ToolError::InvalidInput(format!(
                    "PDF file `{}` is empty",
                    file.name
                )));
            }
            let doc = Document::load_mem(&file.bytes).map_err(|e| {
                ToolError::ProcessingError(format!("failed to parse PDF `{}`: {e}", file.name))
            })?;
            documents.push(doc);
        }

        let merged_bytes = merge_pdf_documents(documents)?;
        let merged_doc = Document::load_mem(&merged_bytes).map_err(|e| {
            ToolError::ProcessingError(format!("merged PDF verification failed: {e}"))
        })?;
        let total_pages = merged_doc.get_pages().len();
        let out_len = merged_bytes.len();

        let mut out = ToolOutput::text_only(format!(
            "Merged {} PDFs into merged.pdf ({} pages, {} B)",
            input.files.len(),
            total_pages,
            out_len
        ))
        .with_meta("input_files", input.files.len().to_string())
        .with_meta("total_pages", total_pages.to_string())
        .with_meta("output_bytes", out_len.to_string());

        out.files.push(FilePayload {
            name: "merged.pdf".into(),
            mime: "application/pdf".into(),
            bytes: merged_bytes,
        });

        Ok(out)
    }
}

/// Pure-Rust PDF merger adapted from lopdf's standard multi-document merge algorithm.
pub fn merge_pdf_documents(documents: Vec<Document>) -> Result<Vec<u8>, ToolError> {
    let mut max_id = 1u32;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut document = Document::with_version("1.5");

    for mut doc in documents {
        let mut first = false;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        documents_pages.extend(
            doc.get_pages()
                .into_values()
                .map(|object_id| {
                    if !first {
                        let bookmark = Bookmark::new(
                            format!("Document_Page_{}", object_id.0),
                            [0.0, 0.0, 1.0],
                            0,
                            object_id,
                        );
                        document.add_bookmark(bookmark, None);
                        first = true;
                    }
                    let obj = doc.get_object(object_id).cloned().unwrap_or(Object::Null);
                    (object_id, obj)
                }),
        );
        documents_objects.extend(doc.objects);
    }

    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    for (object_id, object) in documents_objects.iter() {
        match object.type_name().unwrap_or("") {
            "Catalog" => {
                catalog_object = Some((
                    if let Some((id, _)) = catalog_object { id } else { *object_id },
                    object.clone(),
                ));
            }
            "Pages" => {
                if let Ok(dictionary) = object.as_dict() {
                    let mut dictionary = dictionary.clone();
                    if let Some((_, ref existing)) = pages_object {
                        if let Ok(old_dict) = existing.as_dict() {
                            dictionary.extend(old_dict);
                        }
                    }
                    pages_object = Some((
                        if let Some((id, _)) = pages_object { id } else { *object_id },
                        Object::Dictionary(dictionary),
                    ));
                }
            }
            "Page" | "Outlines" | "Outline" => {}
            _ => {
                document.objects.insert(*object_id, object.clone());
            }
        }
    }

    let (pages_id, pages_obj) = pages_object.ok_or_else(|| {
        ToolError::ProcessingError("source PDFs do not contain a valid Pages root".into())
    })?;
    let (catalog_id, catalog_obj) = catalog_object.ok_or_else(|| {
        ToolError::ProcessingError("source PDFs do not contain a valid Catalog root".into())
    })?;

    for (object_id, object) in documents_pages.iter() {
        if let Ok(dictionary) = object.as_dict() {
            let mut dictionary = dictionary.clone();
            dictionary.set("Parent", pages_id);
            document
                .objects
                .insert(*object_id, Object::Dictionary(dictionary));
        }
    }

    if let Ok(dictionary) = pages_obj.as_dict() {
        let mut dictionary = dictionary.clone();
        dictionary.set("Count", documents_pages.len() as u32);
        dictionary.set(
            "Kids",
            documents_pages
                .keys()
                .map(|id| Object::Reference(*id))
                .collect::<Vec<_>>(),
        );
        document
            .objects
            .insert(pages_id, Object::Dictionary(dictionary));
    }

    if let Ok(dictionary) = catalog_obj.as_dict() {
        let mut dictionary = dictionary.clone();
        dictionary.set("Pages", pages_id);
        dictionary.remove(b"Outlines");
        document
            .objects
            .insert(catalog_id, Object::Dictionary(dictionary));
    }

    document.trailer.set("Root", catalog_id);
    document.max_id = document.objects.len() as u32;
    document.renumber_objects();
    document.adjust_zero_pages();

    if let Some(outline_id) = document.build_outline() {
        if let Ok(Object::Dictionary(ref mut dict)) = document.get_object_mut(catalog_id) {
            dict.set("Outlines", Object::Reference(outline_id));
        }
    }
    document.compress();

    let mut out_bytes = Vec::new();
    document
        .save_to(&mut out_bytes)
        .map_err(|e| ToolError::ProcessingError(format!("failed writing merged PDF: {e}")))?;
    Ok(out_bytes)
}

pub struct PdfSplitTool;

impl Tool for PdfSplitTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-split",
            name: "PDF Splitter",
            category: ToolCategory::Media,
            description: "Extract selected page ranges (e.g. `1-3, 5` or `odd`) or burst pages into individual PDFs using pure-Rust lopdf.",
            keywords: &["pdf", "split", "extract", "pages", "burst", "lopdf"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new(
                    "pages",
                    "Page Ranges",
                    "1-indexed page ranges like `1-3, 5`, `all`, `odd`, or `even`",
                    FieldKind::Text,
                    false,
                    Some("1"),
                ),
                FieldSpec::new(
                    "mode",
                    "Split Mode",
                    "`extract` combines selected pages into one PDF; `burst` emits one PDF per page",
                    FieldKind::Select {
                        options: vec!["extract".into(), "burst".into()],
                    },
                    false,
                    Some("extract"),
                ),
            ],
            outputs: vec![FieldSpec::new(
                "files",
                "Extracted PDF(s)",
                "Resulting PDF file(s)",
                FieldKind::FileList {
                    accept: vec!["application/pdf".into()],
                },
                true,
                None,
            )],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| {
            ToolError::InvalidInput("provide a PDF file to split".into())
        })?;
        if file.bytes.is_empty() {
            return Err(ToolError::InvalidInput("input PDF file is empty".into()));
        }

        let doc = Document::load_mem(&file.bytes)
            .map_err(|e| ToolError::ProcessingError(format!("failed to parse PDF: {e}")))?;
        let total_pages = doc.get_pages().len() as u32;
        if total_pages == 0 {
            return Err(ToolError::ProcessingError(
                "input PDF contains 0 pages".into(),
            ));
        }

        let spec = input.param("pages").unwrap_or("1");
        let mode = input.param("mode").unwrap_or("extract").to_ascii_lowercase();
        let selected = parse_page_ranges(spec, total_pages)?;

        let stem = file
            .name
            .strip_suffix(".pdf")
            .or_else(|| file.name.strip_suffix(".PDF"))
            .unwrap_or(&file.name);

        let mut output_files = Vec::new();
        match mode.as_str() {
            "extract" => {
                let bytes = extract_pdf_pages(&file.bytes, &selected)?;
                output_files.push(FilePayload {
                    name: format!("{stem}-extracted.pdf"),
                    mime: "application/pdf".into(),
                    bytes,
                });
            }
            "burst" => {
                for &page_num in &selected {
                    let bytes = extract_pdf_pages(&file.bytes, &[page_num])?;
                    output_files.push(FilePayload {
                        name: format!("{stem}-page-{page_num}.pdf"),
                        mime: "application/pdf".into(),
                        bytes,
                    });
                }
            }
            other => {
                return Err(ToolError::InvalidInput(format!(
                    "unsupported pdf-split mode `{other}` (expected extract or burst)"
                )))
            }
        }

        let total_out_bytes: usize = output_files.iter().map(|f| f.bytes.len()).sum();
        let mut out = ToolOutput::text_only(format!(
            "Extracted {} of {} pages into {} PDF file(s) ({} B total)",
            selected.len(),
            total_pages,
            output_files.len(),
            total_out_bytes
        ))
        .with_meta("source_pages", total_pages.to_string())
        .with_meta("selected_pages", selected.len().to_string())
        .with_meta("output_files", output_files.len().to_string())
        .with_meta("output_bytes", total_out_bytes.to_string());
        out.files = output_files;
        Ok(out)
    }
}

pub fn parse_page_ranges(spec: &str, total_pages: u32) -> Result<Vec<u32>, ToolError> {
    let trimmed = spec.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput("page range cannot be empty".into()));
    }
    if trimmed == "all" {
        return Ok((1..=total_pages).collect());
    }
    if trimmed == "odd" {
        return Ok((1..=total_pages).filter(|p| p % 2 == 1).collect());
    }
    if trimmed == "even" {
        let evens: Vec<u32> = (1..=total_pages).filter(|p| p % 2 == 0).collect();
        if evens.is_empty() {
            return Err(ToolError::InvalidInput(
                "document has no even-numbered pages".into(),
            ));
        }
        return Ok(evens);
    }

    let mut pages = BTreeSet::new();
    for part in trimmed.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((start_s, end_s)) = part.split_once('-') {
            let start = start_s.trim().parse::<u32>().map_err(|_| {
                ToolError::InvalidInput(format!("invalid page range start in `{part}`"))
            })?;
            let end = if end_s.trim().is_empty() {
                total_pages
            } else {
                end_s.trim().parse::<u32>().map_err(|_| {
                    ToolError::InvalidInput(format!("invalid page range end in `{part}`"))
                })?
            };
            if start == 0 || end == 0 || start > end || end > total_pages {
                return Err(ToolError::InvalidInput(format!(
                    "page range `{part}` is out of bounds (document has {total_pages} page(s))"
                )));
            }
            for p in start..=end {
                pages.insert(p);
            }
        } else {
            let p = part.parse::<u32>().map_err(|_| {
                ToolError::InvalidInput(format!("invalid page number `{part}`"))
            })?;
            if p == 0 || p > total_pages {
                return Err(ToolError::InvalidInput(format!(
                    "page {p} is out of bounds (document has {total_pages} page(s))"
                )));
            }
            pages.insert(p);
        }
    }

    if pages.is_empty() {
        return Err(ToolError::InvalidInput(
            "no valid page numbers specified".into(),
        ));
    }
    Ok(pages.into_iter().collect())
}

fn extract_pdf_pages(source_bytes: &[u8], keep_pages: &[u32]) -> Result<Vec<u8>, ToolError> {
    let mut doc = Document::load_mem(source_bytes)
        .map_err(|e| ToolError::ProcessingError(format!("failed to parse PDF: {e}")))?;
    let keep_set: BTreeSet<u32> = keep_pages.iter().copied().collect();
    let to_delete: Vec<u32> = doc
        .get_pages()
        .keys()
        .copied()
        .filter(|p| !keep_set.contains(p))
        .collect();
    doc.delete_pages(&to_delete);
    doc.prune_objects();
    doc.renumber_objects();
    doc.compress();

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| ToolError::ProcessingError(format!("failed saving split PDF: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use lopdf::dictionary;

    fn sample_png_bytes(w: u32, h: u32) -> Vec<u8> {
        let img = ImageBuffer::from_fn(w, h, |x, y| {
            Rgba([(x * 16) as u8, (y * 16) as u8, 128, 255])
        });
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    }

    fn sample_pdf_bytes(num_pages: usize) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::new();
        for _ in 0..num_pages {
            let content_id = doc.add_object(lopdf::Stream::new(dictionary! {}, vec![]));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Contents" => content_id,
            });
            kids.push(Object::Reference(page_id));
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => num_pages as i64,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        let mut buf = Vec::new();
        doc.save_to(&mut buf).unwrap();
        buf
    }

    #[test]
    fn image_convert_png_to_jpeg_and_webp_and_resize() {
        let tool = ImageConvertTool;
        let png = sample_png_bytes(32, 16);

        let webp = tool
            .execute(
                ToolInput::default()
                    .with_file(FilePayload {
                        name: "demo.png".into(),
                        mime: "image/png".into(),
                        bytes: png.clone(),
                    })
                    .with_param("format", "webp")
                    .with_param("width", "16"),
            )
            .unwrap();
        assert_eq!(webp.files.len(), 1);
        assert_eq!(webp.files[0].name, "demo.webp");
        assert_eq!(
            webp.metadata.get("output_dimensions").map(String::as_str),
            Some("16x8")
        );

        let jpg = tool
            .execute(
                ToolInput::default()
                    .with_file(FilePayload {
                        name: "demo.png".into(),
                        mime: "image/png".into(),
                        bytes: png,
                    })
                    .with_param("format", "jpeg")
                    .with_param("quality", "80"),
            )
            .unwrap();
        let decoded = image::load_from_memory(&jpg.files[0].bytes).unwrap();
        assert_eq!(decoded.dimensions(), (32, 16));
    }

    #[test]
    fn image_convert_rejects_empty_and_corrupted() {
        let tool = ImageConvertTool;
        assert!(matches!(
            tool.execute(ToolInput::default()),
            Err(ToolError::InvalidInput(_))
        ));
        assert!(matches!(
            tool.execute(ToolInput::default().with_file(FilePayload {
                name: "bad.png".into(),
                mime: "image/png".into(),
                bytes: b"not an image".to_vec(),
            })),
            Err(ToolError::ProcessingError(_))
        ));
    }

    #[test]
    fn pdf_merge_and_split_roundtrip_and_errors() {
        let merge = PdfMergeTool;
        let p1 = sample_pdf_bytes(2);
        let p2 = sample_pdf_bytes(3);

        let merged = merge
            .execute(
                ToolInput::default()
                    .with_file(FilePayload {
                        name: "a.pdf".into(),
                        mime: "application/pdf".into(),
                        bytes: p1,
                    })
                    .with_file(FilePayload {
                        name: "b.pdf".into(),
                        mime: "application/pdf".into(),
                        bytes: p2,
                    }),
            )
            .unwrap();
        assert_eq!(merged.metadata.get("total_pages").map(String::as_str), Some("5"));
        let merged_bytes = merged.files[0].bytes.clone();

        let split = PdfSplitTool;
        let extracted = split
            .execute(
                ToolInput::default()
                    .with_file(FilePayload {
                        name: "merged.pdf".into(),
                        mime: "application/pdf".into(),
                        bytes: merged_bytes.clone(),
                    })
                    .with_param("pages", "1-2, 5")
                    .with_param("mode", "extract"),
            )
            .unwrap();
        let extracted_doc = Document::load_mem(&extracted.files[0].bytes).unwrap();
        assert_eq!(extracted_doc.get_pages().len(), 3);

        let bursted = split
            .execute(
                ToolInput::default()
                    .with_file(FilePayload {
                        name: "merged.pdf".into(),
                        mime: "application/pdf".into(),
                        bytes: merged_bytes.clone(),
                    })
                    .with_param("pages", "2-3")
                    .with_param("mode", "burst"),
            )
            .unwrap();
        assert_eq!(bursted.files.len(), 2);

        // Edge cases: fewer than 2 files, corrupted bytes, out-of-range page
        assert!(matches!(
            merge.execute(ToolInput::default()),
            Err(ToolError::InvalidInput(_))
        ));
        assert!(matches!(
            split.execute(
                ToolInput::default()
                    .with_file(FilePayload {
                        name: "merged.pdf".into(),
                        mime: "application/pdf".into(),
                        bytes: merged_bytes,
                    })
                    .with_param("pages", "1-99")
            ),
            Err(ToolError::InvalidInput(_))
        ));
        assert!(matches!(
            split.execute(ToolInput::default().with_file(FilePayload {
                name: "bad.pdf".into(),
                mime: "application/pdf".into(),
                bytes: b"not a pdf".to_vec(),
            })),
            Err(ToolError::ProcessingError(_))
        ));
    }
}
