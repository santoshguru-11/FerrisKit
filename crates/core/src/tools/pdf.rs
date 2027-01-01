use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use crate::tools::pdf_util::{localise_pages, INHERITABLE};
use lopdf::{Bookmark, Document, Object, ObjectId};
use std::collections::{BTreeMap, BTreeSet};

pub struct PdfMergeTool;

impl Tool for PdfMergeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-merge",
            name: "PDF Merger",
            category: ToolCategory::Pdf,
            description: "Merge multiple PDF documents in order using pure-Rust lopdf without uploading files.",
            keywords: &["pdf", "merge", "combine", "join", "lopdf"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "PDF Files", "Two or more PDF documents to merge in order", FieldKind::FileList { accept: vec!["application/pdf".into()] }, true, None)],
            outputs: vec![FieldSpec::new("file", "Merged PDF", "Combined PDF document", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.len() < 2 {
            return Err(ToolError::InvalidInput("pdf-merge requires at least 2 PDF files".into()));
        }
        let mut documents = Vec::with_capacity(input.files.len());
        for file in &input.files {
            if file.bytes.is_empty() {
                return Err(ToolError::InvalidInput(format!("PDF file `{}` is empty", file.name)));
            }
            let doc = crate::tools::pdf_util::load(file)?;
            documents.push(doc);
        }
        let merged_bytes = merge_pdf_documents(documents)?;
        let merged_doc = Document::load_mem(&merged_bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let total_pages = merged_doc.get_pages().len();
        let out_len = merged_bytes.len();

        Ok(ToolOutput::text_only(format!("Merged {} PDFs into merged.pdf ({total_pages} pages, {out_len} B)", input.files.len()))
            .with_meta("input_files", input.files.len().to_string())
            .with_meta("total_pages", total_pages.to_string())
            .with_meta("output_bytes", out_len.to_string())
            .with_file(FilePayload { name: "merged.pdf".into(), mime: "application/pdf".into(), bytes: merged_bytes }))
    }
}

pub struct PdfSplitTool;

impl Tool for PdfSplitTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-split",
            name: "PDF Splitter",
            category: ToolCategory::Pdf,
            description: "Extract selected page ranges (e.g. `1-3, 5` or `odd`) or burst pages into individual PDFs.",
            keywords: &["pdf", "split", "extract", "pages", "burst", "lopdf"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source PDF", "PDF file to split", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None),
                FieldSpec::new("pages", "Page Ranges", "1-indexed ranges like `1-3, 5`, `all`, `odd`, or `even`", FieldKind::Text, false, Some("1")),
                FieldSpec::new("mode", "Split Mode", "`extract` (single PDF) or `burst` (one PDF per page)", FieldKind::Select { options: vec!["extract".into(), "burst".into()] }, false, Some("extract")),
            ],
            outputs: vec![FieldSpec::new("files", "Extracted PDF(s)", "Resulting PDF file(s)", FieldKind::FileList { accept: vec!["application/pdf".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a PDF file to split".into()))?;
        if file.bytes.is_empty() {
            return Err(ToolError::InvalidInput("input PDF file is empty".into()));
        }
        let doc = crate::tools::pdf_util::load(file)?;
        let total_pages = doc.get_pages().len() as u32;
        if total_pages == 0 {
            return Err(ToolError::ProcessingError("input PDF contains 0 pages".into()));
        }
        let spec = input.param("pages").unwrap_or("1");
        let mode = input.param("mode").unwrap_or("extract").to_ascii_lowercase();
        let selected = parse_page_ranges(spec, total_pages)?;
        let stem = file.name.strip_suffix(".pdf").or_else(|| file.name.strip_suffix(".PDF")).unwrap_or(&file.name);

        let mut output_files = Vec::new();
        match mode.as_str() {
            "extract" => {
                let bytes = extract_pdf_pages(&file.bytes, &selected)?;
                output_files.push(FilePayload { name: format!("{stem}-extracted.pdf"), mime: "application/pdf".into(), bytes });
            }
            "burst" => {
                for &page_num in &selected {
                    let bytes = extract_pdf_pages(&file.bytes, &[page_num])?;
                    output_files.push(FilePayload { name: format!("{stem}-page-{page_num}.pdf"), mime: "application/pdf".into(), bytes });
                }
            }
            other => return Err(ToolError::InvalidInput(format!("unsupported pdf-split mode `{other}`"))),
        }
        let total_out_bytes: usize = output_files.iter().map(|f| f.bytes.len()).sum();
        let mut out = ToolOutput::text_only(format!("Extracted {} of {total_pages} pages into {} PDF file(s) ({total_out_bytes} B)", selected.len(), output_files.len()))
            .with_meta("source_pages", total_pages.to_string())
            .with_meta("selected_pages", selected.len().to_string())
            .with_meta("output_files", output_files.len().to_string());
        out.files = output_files;
        Ok(out)
    }
}

pub struct PdfInfoTool;

impl Tool for PdfInfoTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-info",
            name: "PDF Inspector & Metadata",
            category: ToolCategory::Pdf,
            description: "Inspect PDF version, page count, object count, encryption status, and Info dictionary metadata locally.",
            keywords: &["pdf", "info", "metadata", "pages", "inspect", "properties"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "PDF File", "PDF document to inspect", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)],
            outputs: vec![FieldSpec::new("text", "PDF Info", "Metadata report", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a PDF file to inspect".into()))?;
        let doc = Document::load_mem(&file.bytes).map_err(|e| ToolError::ProcessingError(format!("failed to parse PDF: {e}")))?;
        let pages = doc.get_pages().len();
        let mut lines = vec![
            format!("File        : {}", file.name),
            format!("PDF Version : {}", doc.version),
            format!("Pages       : {pages}"),
            format!("Objects     : {}", doc.objects.len()),
            format!("Encrypted   : {}", doc.is_encrypted()),
            format!("File Size   : {} bytes", file.bytes.len()),
        ];
        if let Ok(info_id) = doc.trailer.get(b"Info").and_then(Object::as_reference) {
            if let Ok(dict) = doc.get_object(info_id).and_then(Object::as_dict) {
                lines.push(String::new());
                lines.push("Info Dictionary:".into());
                for (k, v) in dict.iter() {
                    let key = String::from_utf8_lossy(k);
                    let val = match v {
                        Object::String(bytes, _) => String::from_utf8_lossy(bytes).into_owned(),
                        other => format!("{other:?}"),
                    };
                    lines.push(format!("  {key}: {val}"));
                }
            }
        }
        Ok(ToolOutput::text_only(lines.join("\n"))
            .with_meta("pages", pages.to_string())
            .with_meta("version", doc.version))
    }
}

pub struct PdfRotateTool;

impl Tool for PdfRotateTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-rotate",
            name: "PDF Page Rotator",
            category: ToolCategory::Pdf,
            description: "Rotate all or selected PDF pages by 90°, 180°, or 270° clockwise using pure-Rust lopdf.",
            keywords: &["pdf", "rotate", "orientation", "landscape", "portrait"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source PDF", "PDF file to rotate", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None),
                FieldSpec::new("angle", "Rotation Angle", "Degrees clockwise (90, 180, 270)", FieldKind::Select { options: vec!["90".into(), "180".into(), "270".into()] }, false, Some("90")),
                FieldSpec::new("pages", "Pages", "Page ranges (e.g. `all`, `1-2`, `odd`)", FieldKind::Text, false, Some("all")),
            ],
            outputs: vec![FieldSpec::new("file", "Rotated PDF", "Downloadable rotated PDF", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a PDF file to rotate".into()))?;
        let angle: i64 = input.param("angle").unwrap_or("90").parse().map_err(|_| ToolError::InvalidInput("angle must be 90, 180, or 270".into()))?;
        if !matches!(angle, 90 | 180 | 270) {
            return Err(ToolError::InvalidInput("angle must be 90, 180, or 270".into()));
        }
        let mut doc = crate::tools::pdf_util::load(file)?;
        localise_pages(&mut doc)?;
        let page_map = doc.get_pages();
        let total = page_map.len() as u32;
        if total == 0 {
            return Err(ToolError::ProcessingError("PDF contains 0 pages".into()));
        }
        let selected = parse_page_ranges(input.param("pages").unwrap_or("all"), total)?;
        for p in &selected {
            if let Some(&page_id) = page_map.get(p) {
                if let Ok(Object::Dictionary(ref mut dict)) = doc.get_object_mut(page_id) {
                    let cur = dict.get(b"Rotate").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
                    dict.set("Rotate", (cur + angle).rem_euclid(360));
                }
            }
        }
        let mut out_bytes = Vec::new();
        doc.save_to(&mut out_bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let stem = file.name.strip_suffix(".pdf").unwrap_or(&file.name);
        Ok(ToolOutput::text_only(format!("Rotated {} page(s) by {angle}° ({} B)", selected.len(), out_bytes.len()))
            .with_meta("rotated_pages", selected.len().to_string())
            .with_file(FilePayload { name: format!("{stem}-rotated.pdf"), mime: "application/pdf".into(), bytes: out_bytes }))
    }
}

pub struct PdfReorderTool;

impl Tool for PdfReorderTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pdf-reorder",
            name: "PDF Reverse & Reorder Pages",
            category: ToolCategory::Pdf,
            description: "Reverse page order or arrange PDF pages in a custom sequence (e.g. `reverse` or `3, 1, 2`).",
            keywords: &["pdf", "reorder", "reverse", "organize", "pages"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source PDF", "PDF file to reorder", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None),
                FieldSpec::new("order", "Page Order", "Type `reverse` or comma-separated page numbers (e.g. `3, 1, 2`)", FieldKind::Text, false, Some("reverse")),
            ],
            outputs: vec![FieldSpec::new("file", "Reordered PDF", "Rebuilt PDF in requested page order", FieldKind::File { accept: vec!["application/pdf".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a PDF file to reorder".into()))?;
        let doc = crate::tools::pdf_util::load(file)?;
        let total = doc.get_pages().len() as u32;
        if total == 0 {
            return Err(ToolError::ProcessingError("PDF contains 0 pages".into()));
        }
        let spec = input.param("order").unwrap_or("reverse").trim();
        let sequence: Vec<u32> = if spec.eq_ignore_ascii_case("reverse") {
            (1..=total).rev().collect()
        } else {
            let mut seq = Vec::new();
            for tok in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let p: u32 = tok.parse().map_err(|_| ToolError::InvalidInput(format!("invalid page number `{tok}`")))?;
                if p == 0 || p > total {
                    return Err(ToolError::InvalidInput(format!("page {p} out of bounds (1..={total})")));
                }
                seq.push(p);
            }
            if seq.is_empty() {
                return Err(ToolError::InvalidInput("page order cannot be empty".into()));
            }
            seq
        };

        let mut single_docs = Vec::with_capacity(sequence.len());
        for &p in &sequence {
            let page_bytes = extract_pdf_pages(&file.bytes, &[p])?;
            let page_doc = Document::load_mem(&page_bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            single_docs.push(page_doc);
        }
        let out_bytes = if single_docs.len() == 1 {
            let mut b = Vec::new();
            single_docs[0].save_to(&mut b).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            b
        } else {
            merge_pdf_documents(single_docs)?
        };
        let stem = file.name.strip_suffix(".pdf").unwrap_or(&file.name);
        Ok(ToolOutput::text_only(format!("Reordered {} page(s) into sequence {:?} ({} B)", sequence.len(), sequence, out_bytes.len()))
            .with_meta("pages", sequence.len().to_string())
            .with_file(FilePayload { name: format!("{stem}-reordered.pdf"), mime: "application/pdf".into(), bytes: out_bytes }))
    }
}

pub fn merge_pdf_documents(documents: Vec<Document>) -> Result<Vec<u8>, ToolError> {
    let mut max_id = 1u32;
    // In page order, which need not match object id order.
    let mut documents_pages: Vec<(ObjectId, Object)> = Vec::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut document = Document::with_version("1.5");

    for mut doc in documents {
        let mut first = false;
        localise_pages(&mut doc)?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        documents_pages.extend(doc.get_pages().into_values().map(|object_id| {
            if !first {
                let bookmark = Bookmark::new(format!("Document_Page_{}", object_id.0), [0.0, 0.0, 1.0], 0, object_id);
                document.add_bookmark(bookmark, None);
                first = true;
            }
            let obj = doc.get_object(object_id).cloned().unwrap_or(Object::Null);
            (object_id, obj)
        }));
        documents_objects.extend(doc.objects);
    }

    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    for (object_id, object) in documents_objects.iter() {
        match object.type_name().unwrap_or(b"") {
            b"Catalog" => {
                catalog_object = Some((catalog_object.map(|(id, _)| id).unwrap_or(*object_id), object.clone()));
            }
            b"Pages" => {
                if let Ok(dictionary) = object.as_dict() {
                    let mut dictionary = dictionary.clone();
                    if let Some((_, ref existing)) = pages_object {
                        if let Ok(old_dict) = existing.as_dict() {
                            dictionary.extend(old_dict);
                        }
                    }
                    pages_object = Some((pages_object.map(|(id, _)| id).unwrap_or(*object_id), Object::Dictionary(dictionary)));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                document.objects.insert(*object_id, object.clone());
            }
        }
    }

    let (pages_id, pages_obj) = pages_object.ok_or_else(|| ToolError::ProcessingError("source PDFs lack Pages root".into()))?;
    let (catalog_id, catalog_obj) = catalog_object.ok_or_else(|| ToolError::ProcessingError("source PDFs lack Catalog root".into()))?;

    for (object_id, object) in documents_pages.iter() {
        if let Ok(dictionary) = object.as_dict() {
            let mut dictionary = dictionary.clone();
            dictionary.set("Parent", pages_id);
            document.objects.insert(*object_id, Object::Dictionary(dictionary));
        }
    }
    if let Ok(dictionary) = pages_obj.as_dict() {
        let mut dictionary = dictionary.clone();
        // Pages carry their own copies now; one file's shared settings must not reach another's pages.
        for key in INHERITABLE {
            dictionary.remove(key);
        }
        dictionary.set("Count", documents_pages.len() as u32);
        dictionary.set("Kids", documents_pages.iter().map(|(id, _)| Object::Reference(*id)).collect::<Vec<_>>());
        document.objects.insert(pages_id, Object::Dictionary(dictionary));
    }
    if let Ok(dictionary) = catalog_obj.as_dict() {
        let mut dictionary = dictionary.clone();
        dictionary.set("Pages", pages_id);
        dictionary.remove(b"Outlines");
        document.objects.insert(catalog_id, Object::Dictionary(dictionary));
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
    document.save_to(&mut out_bytes).map_err(|e| ToolError::ProcessingError(format!("failed writing merged PDF: {e}")))?;
    Ok(out_bytes)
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
            return Err(ToolError::InvalidInput("document has no even-numbered pages".into()));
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
            let start = start_s.trim().parse::<u32>().map_err(|_| ToolError::InvalidInput(format!("invalid range start in `{part}`")))?;
            let end = if end_s.trim().is_empty() { total_pages } else { end_s.trim().parse::<u32>().map_err(|_| ToolError::InvalidInput(format!("invalid range end in `{part}`")))? };
            if start == 0 || end == 0 || start > end || end > total_pages {
                return Err(ToolError::InvalidInput(format!("page range `{part}` out of bounds (1..={total_pages})")));
            }
            for p in start..=end {
                pages.insert(p);
            }
        } else {
            let p = part.parse::<u32>().map_err(|_| ToolError::InvalidInput(format!("invalid page number `{part}`")))?;
            if p == 0 || p > total_pages {
                return Err(ToolError::InvalidInput(format!("page {p} out of bounds (1..={total_pages})")));
            }
            pages.insert(p);
        }
    }
    if pages.is_empty() {
        return Err(ToolError::InvalidInput("no valid page numbers specified".into()));
    }
    Ok(pages.into_iter().collect())
}

fn extract_pdf_pages(source_bytes: &[u8], keep_pages: &[u32]) -> Result<Vec<u8>, ToolError> {
    let mut doc = Document::load_mem(source_bytes).map_err(|e| ToolError::ProcessingError(format!("failed to parse PDF: {e}")))?;
    let keep_set: BTreeSet<u32> = keep_pages.iter().copied().collect();
    let to_delete: Vec<u32> = doc.get_pages().keys().copied().filter(|p| !keep_set.contains(p)).collect();
    doc.delete_pages(&to_delete);
    doc.prune_objects();
    doc.renumber_objects();
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| ToolError::ProcessingError(format!("failed saving split PDF: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn sample_pdf(num_pages: usize) -> FilePayload {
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
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => num_pages as i64 }));
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        let mut buf = Vec::new();
        doc.save_to(&mut buf).unwrap();
        FilePayload { name: "sample.pdf".into(), mime: "application/pdf".into(), bytes: buf }
    }

    #[test]
    fn pdf_suite_merge_split_info_rotate_reorder() {
        let p1 = sample_pdf(2);
        let p2 = sample_pdf(3);
        let merged = PdfMergeTool.execute(ToolInput::default().with_file(p1).with_file(p2)).unwrap();
        assert_eq!(merged.metadata.get("total_pages").map(String::as_str), Some("5"));

        let info = PdfInfoTool.execute(ToolInput::default().with_file(merged.files[0].clone())).unwrap();
        assert_eq!(info.metadata.get("pages").map(String::as_str), Some("5"));

        let rot = PdfRotateTool.execute(ToolInput::default().with_file(merged.files[0].clone()).with_param("angle", "90")).unwrap();
        assert_eq!(rot.metadata.get("rotated_pages").map(String::as_str), Some("5"));

        let rev = PdfReorderTool.execute(ToolInput::default().with_file(merged.files[0].clone()).with_param("order", "reverse")).unwrap();
        assert_eq!(rev.metadata.get("pages").map(String::as_str), Some("5"));

        let split = PdfSplitTool.execute(ToolInput::default().with_file(merged.files[0].clone()).with_param("pages", "1,3,5")).unwrap();
        assert_eq!(split.metadata.get("selected_pages").map(String::as_str), Some("3"));
    }

    use crate::tools::pdf_util::{self, testing};

    /// Edits the page tree root, where attributes shared by every page live.
    fn with_root(file: FilePayload, edit: impl Fn(&mut lopdf::Dictionary)) -> FilePayload {
        let mut doc = pdf_util::load(&file).unwrap();
        let root = doc.catalog().unwrap().get(b"Pages").unwrap().as_reference().unwrap();
        edit(doc.get_dictionary_mut(root).unwrap());
        testing::to_file(doc)
    }

    fn rotations(file: &FilePayload) -> Vec<i64> {
        let mut doc = pdf_util::load(file).unwrap();
        pdf_util::localise_pages(&mut doc).unwrap().into_iter().map(|p| pdf_util::page_rotation(&doc, p)).collect()
    }

    #[test]
    fn merge_and_reorder_keep_inherited_attributes() {
        let small = with_root(testing::sample(2), |d| {
            d.set("MediaBox", vec![0.into(), 0.into(), 300.into(), 200.into()]);
            d.set("Rotate", 90);
        });
        for files in [vec![small.clone(), testing::sample(1)], vec![testing::sample(1), small.clone()]] {
            let small_first = files[0].bytes == small.bytes;
            let out = testing::run(&PdfMergeTool, files, &[]).unwrap().files.remove(0);
            let (texts, turns) = if small_first { (["Page 1", "Page 2", "Page 1"], [90, 90, 0]) } else { (["Page 1", "Page 1", "Page 2"], [0, 90, 90]) };
            assert_eq!(testing::page_texts(&out), texts);
            assert_eq!(rotations(&out), turns);
        }
        let out = testing::run(&PdfReorderTool, vec![small], &[("order", "2,1,2")]).unwrap().files.remove(0);
        assert_eq!(testing::page_texts(&out), ["Page 2", "Page 1", "Page 2"]);
        let mut doc = pdf_util::load(&out).unwrap();
        for page in pdf_util::localise_pages(&mut doc).unwrap() {
            assert_eq!(pdf_util::page_box(&doc, page).width(), 300.0);
        }
    }

    #[test]
    fn merge_follows_page_order_not_object_order() {
        let swapped = with_root(testing::sample(3), |d| d.get_mut(b"Kids").unwrap().as_array_mut().unwrap().reverse());
        let out = testing::run(&PdfMergeTool, vec![swapped, testing::sample(1)], &[]).unwrap().files.remove(0);
        assert_eq!(testing::page_texts(&out), ["Page 3", "Page 2", "Page 1", "Page 1"]);
    }

    #[test]
    fn rotate_adds_to_inherited_rotation() {
        let turned = with_root(testing::sample(2), |d| d.set("Rotate", 90));
        let out = testing::run(&PdfRotateTool, vec![turned], &[("angle", "90"), ("pages", "1")]).unwrap().files.remove(0);
        assert_eq!(rotations(&out), [180, 90]);
    }
}
