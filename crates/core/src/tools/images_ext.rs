use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub struct FaviconPackTool;

impl Tool for FaviconPackTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "favicon-gen",
            name: "ICO / Favicon Pack Generator",
            category: ToolCategory::Images,
            description: "Generate a multi-resolution `favicon.ico` (16/32/48px) plus a complete `.zip` pack (16, 32, 48, 180 Apple Touch, 192 & 512 PWA PNGs + `site.webmanifest`).",
            keywords: &["ico", "favicon", "icon", "pwa", "apple-touch-icon", "manifest", "pack"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source Logo / Image", "Square PNG, JPEG, or WebP image (recommended >= 512×512)", FieldKind::File { accept: vec!["image/png".into(), "image/jpeg".into(), "image/webp".into()] }, true, None),
                FieldSpec::new("app_name", "App Name (for manifest)", "Name written to `site.webmanifest`", FieldKind::Text, false, Some("FerrisKit")),
                FieldSpec::new("theme_color", "Theme Color", "Manifest `theme_color` hex", FieldKind::Color, false, Some("#EA580C")),
            ],
            outputs: vec![FieldSpec::new("files", "Favicon ICO & ZIP Pack", "Downloadable `favicon.ico` and `favicon-pack.zip`", FieldKind::FileList { accept: vec!["image/x-icon".into(), "application/zip".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("upload a PNG, JPEG, or WebP image to generate favicons".into()))?;
        let img = super::images::load_image(&file.bytes)
            .map_err(|e| ToolError::ProcessingError(format!("failed decoding source image: {e}")))?;

        let app_name = input.param("app_name").unwrap_or("FerrisKit").trim();
        let theme_color = input.param("theme_color").unwrap_or("#EA580C").trim();

        let sizes: &[(u32, &str)] = &[
            (16, "favicon-16x16.png"),
            (32, "favicon-32x32.png"),
            (48, "favicon-48x48.png"),
            (180, "apple-touch-icon.png"),
            (192, "icon-192.png"),
            (512, "icon-512.png"),
        ];

        let mut pngs: Vec<(u32, &str, Vec<u8>)> = Vec::with_capacity(sizes.len());
        for &(sz, fname) in sizes {
            let resized = img.resize_exact(sz, sz, FilterType::Lanczos3);
            let mut buf = Vec::new();
            resized
                .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
                .map_err(|e| ToolError::ProcessingError(format!("PNG encode {sz}x{sz} failed: {e}")))?;
            pngs.push((sz, fname, buf));
        }

        // Build multi-image ICO containing 16x16, 32x32, 48x48 PNG frames.
        let ico_frames: Vec<(u32, &[u8])> = pngs.iter().take(3).map(|(s, _, b)| (*s, b.as_slice())).collect();
        let ico_bytes = build_png_ico(&ico_frames);

        let manifest = serde_json::json!({
            "name": app_name,
            "short_name": app_name,
            "theme_color": theme_color,
            "background_color": "#ffffff",
            "display": "standalone",
            "icons": [
                { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
                { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png" }
            ]
        });
        let manifest_str = serde_json::to_string_pretty(&manifest).map_err(|e| ToolError::ProcessingError(e.to_string()))?;

        // Bundle complete favicon pack into a ZIP archive.
        let mut zip_cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut zip_cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("favicon.ico", opts).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            zip.write_all(&ico_bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            for (_, fname, bytes) in &pngs {
                zip.start_file(*fname, opts).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                zip.write_all(bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            }
            zip.start_file("site.webmanifest", opts).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            zip.write_all(manifest_str.as_bytes()).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            zip.finish().map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        }
        let zip_bytes = zip_cursor.into_inner();

        let html_snippet = format!(
            "<link rel=\"icon\" href=\"/favicon.ico\" sizes=\"any\" />\n\
             <link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"/favicon-32x32.png\" />\n\
             <link rel=\"icon\" type=\"image/png\" sizes=\"16x16\" href=\"/favicon-16x16.png\" />\n\
             <link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"/apple-touch-icon.png\" />\n\
             <link rel=\"manifest\" href=\"/site.webmanifest\" />\n\
             <meta name=\"theme-color\" content=\"{theme_color}\" />"
        );

        let ico_len = ico_bytes.len();
        let zip_len = zip_bytes.len();
        Ok(ToolOutput::text_only(format!(
            "Generated favicon.ico ({ico_len} B, 16/32/48px) + favicon-pack.zip ({zip_len} B, 8 files)\n\n<!-- Paste in <head> -->\n{html_snippet}"
        ))
        .with_meta("ico_bytes", ico_len.to_string())
        .with_meta("pack_bytes", zip_len.to_string())
        .with_meta("sizes", "16, 32, 48, 180, 192, 512")
        .with_file(FilePayload { name: "favicon.ico".into(), mime: "image/x-icon".into(), bytes: ico_bytes })
        .with_file(FilePayload { name: "favicon-pack.zip".into(), mime: "application/zip".into(), bytes: zip_bytes }))
    }
}

fn build_png_ico(frames: &[(u32, &[u8])]) -> Vec<u8> {
    let count = frames.len() as u16;
    let header_len = 6 + frames.len() * 16;
    let total_len: usize = header_len + frames.iter().map(|(_, b)| b.len()).sum::<usize>();
    let mut buf = Vec::with_capacity(total_len);

    // ICONDIR
    buf.extend_from_slice(&0u16.to_le_bytes()); // reserved
    buf.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (ICO)
    buf.extend_from_slice(&count.to_le_bytes());

    let mut offset = header_len as u32;
    for &(size, png) in frames {
        let dim = if size >= 256 { 0u8 } else { size as u8 };
        buf.push(dim); // width
        buf.push(dim); // height
        buf.push(0);   // color count
        buf.push(0);   // reserved
        buf.extend_from_slice(&1u16.to_le_bytes());  // planes
        buf.extend_from_slice(&32u16.to_le_bytes()); // bit count
        buf.extend_from_slice(&(png.len() as u32).to_le_bytes());
        buf.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in frames {
        buf.extend_from_slice(png);
    }
    buf
}

pub struct ExifStripTool;

impl Tool for ExifStripTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "exif-strip",
            name: "EXIF & Metadata Stripper",
            category: ToolCategory::Images,
            description: "Losslessly strip EXIF, GPS location, camera model, XMP, and text metadata chunks from JPEG and PNG images locally.",
            keywords: &["exif", "gps", "metadata", "strip", "privacy", "clean", "jpeg", "png"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "Image File", "Upload a JPEG, PNG, or WebP image to scrub metadata", FieldKind::File { accept: vec!["image/jpeg".into(), "image/png".into(), "image/webp".into()] }, true, None)],
            outputs: vec![FieldSpec::new("file", "Scrubbed Image", "Metadata-free image file", FieldKind::File { accept: vec!["image/jpeg".into(), "image/png".into(), "image/webp".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a JPEG, PNG, or WebP image to scrub".into()))?;
        if file.bytes.is_empty() {
            return Err(ToolError::InvalidInput("image file is empty".into()));
        }

        let (cleaned, mime, ext, removed_tags) = if file.bytes.starts_with(&[0xFF, 0xD8]) {
            let (mut out, tags) = strip_jpeg_metadata(&file.bytes)?;
            if let Some(turn) = jpeg_orientation(&file.bytes) {
                // The smallest EXIF block that keeps a phone photo the right way up.
                let mut note = b"\xFF\xE1\0\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
                note.extend([turn, 0, 0, 0, 0, 0, 0]);
                out.splice(2..2, note);
            }
            (out, "image/jpeg", "jpg", tags)
        } else if file.bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let (out, tags) = strip_png_metadata(&file.bytes)?;
            (out, "image/png", "png", tags)
        } else {
            // Re-encode clean pixel data for WebP or other formats.
            let img: DynamicImage = image::load_from_memory(&file.bytes)
                .map_err(|e| ToolError::ProcessingError(format!("unsupported or corrupted image: {e}")))?;
            let mut buf = Vec::new();
            img.write_to(&mut Cursor::new(&mut buf), ImageFormat::WebP)
                .map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            (buf, "image/webp", "webp", vec!["re-encoded clean pixel stream".into()])
        };

        let orig_len = file.bytes.len();
        let new_len = cleaned.len();
        let saved = orig_len.saturating_sub(new_len);
        let stem = file.name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&file.name);
        let out_name = format!("{stem}-clean.{ext}");

        let tag_summary = if removed_tags.is_empty() {
            "No EXIF/XMP/comment metadata chunks were found (image already clean).".into()
        } else {
            format!("Removed {} metadata segment(s): {}", removed_tags.len(), removed_tags.join(", "))
        };
        let report = format!(
            "Cleaned: {out_name}\nOriginal Size : {orig_len} bytes\nCleaned Size  : {new_len} bytes\nBytes Removed : {saved} bytes\n{tag_summary}"
        );

        Ok(ToolOutput::text_only(report)
            .with_meta("removed_segments", removed_tags.len().to_string())
            .with_meta("bytes_removed", saved.to_string())
            .with_file(FilePayload { name: out_name, mime: mime.into(), bytes: cleaned }))
    }
}

/// Lossless JPEG metadata scrubber: removes APP1 (EXIF/XMP), APP3..APP15, and COM comments without re-encoding image scans.
/// EXIF orientation, when the photo needs turning.
fn jpeg_orientation(data: &[u8]) -> Option<u8> {
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(data)).ok()?;
    let turn = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0)?;
    (2..=8).contains(&turn).then_some(turn as u8)
}

fn strip_jpeg_metadata(data: &[u8]) -> Result<(Vec<u8>, Vec<String>), ToolError> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err(ToolError::ParseError { message: "not a valid JPEG SOI header".into(), line: None, column: None });
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut removed = Vec::new();
    let mut i = 2usize;

    while i < data.len() {
        if data[i] != 0xFF {
            // Unexpected byte; copy remainder safely
            out.extend_from_slice(&data[i..]);
            break;
        }
        while i < data.len() && data[i] == 0xFF {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;

        if marker == 0xD9 {
            out.extend_from_slice(&[0xFF, 0xD9]);
            break;
        }
        if marker == 0xDA {
            // Start of Scan: copy marker and all remaining entropy-coded data + EOI verbatim.
            out.extend_from_slice(&[0xFF, 0xDA]);
            out.extend_from_slice(&data[i..]);
            break;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            out.extend_from_slice(&[0xFF, marker]);
            continue;
        }
        if i + 2 > data.len() {
            return Err(ToolError::ParseError { message: "truncated JPEG segment length".into(), line: None, column: None });
        }
        let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > data.len() {
            return Err(ToolError::ParseError { message: "invalid JPEG segment length".into(), line: None, column: None });
        }
        let seg_end = i + seg_len;
        let should_strip = marker == 0xE1 || marker == 0xFE || (0xE3..=0xEF).contains(&marker);
        if should_strip {
            let label = match marker {
                0xE1 => {
                    let payload = &data[i + 2..seg_end];
                    if payload.starts_with(b"Exif\0\0") { "APP1/EXIF" }
                    else if payload.starts_with(b"http://ns.adobe.com/xap") { "APP1/XMP" }
                    else { "APP1" }
                }
                0xFE => "COM",
                0xED => "APP13/IPTC",
                _ => "APPn",
            };
            removed.push(format!("{label} ({seg_len} B)"));
        } else {
            out.extend_from_slice(&[0xFF, marker]);
            out.extend_from_slice(&data[i..seg_end]);
        }
        i = seg_end;
    }

    Ok((out, removed))
}

/// Lossless PNG metadata scrubber: removes eXIf, tEXt, zTXt, iTXt, and tIME chunks without touching pixel IDAT chunks.
fn strip_png_metadata(data: &[u8]) -> Result<(Vec<u8>, Vec<String>), ToolError> {
    if data.len() < 8 || &data[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(ToolError::ParseError { message: "not a valid PNG header".into(), line: None, column: None });
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..8]);
    let mut removed = Vec::new();
    let mut i = 8usize;

    while i + 12 <= data.len() {
        let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        let chunk_type = &data[i + 4..i + 8];
        let end = i + 12 + len;
        if end > data.len() {
            return Err(ToolError::ParseError { message: "truncated PNG chunk".into(), line: None, column: None });
        }
        let strip = matches!(chunk_type, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME");
        if strip {
            let name = String::from_utf8_lossy(chunk_type);
            removed.push(format!("{name} ({len} B)"));
        } else {
            out.extend_from_slice(&data[i..end]);
        }
        i = end;
        if chunk_type == b"IEND" {
            break;
        }
    }
    Ok((out, removed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn favicon_pack_generates_ico_and_zip() {
        let img = ImageBuffer::from_fn(64, 64, |x, y| Rgba([(x * 4) as u8, (y * 4) as u8, 128, 255]));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();

        let out = FaviconPackTool
            .execute(ToolInput::default().with_file(FilePayload { name: "logo.png".into(), mime: "image/png".into(), bytes: png }))
            .unwrap();
        assert_eq!(out.files.len(), 2);
        assert_eq!(out.files[0].name, "favicon.ico");
        assert_eq!(&out.files[0].bytes[..4], &[0, 0, 1, 0]);
        assert_eq!(out.files[1].name, "favicon-pack.zip");
    }

    #[test]
    fn exif_strip_removes_jpeg_app1_and_png_text_chunks() {
        // Minimal synthetic JPEG: SOI + APP1 Exif + SOS + EOI
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x0C];
        jpg.extend_from_slice(b"Exif\0\0GPS!");
        jpg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x00, 0xFF, 0xD9]);
        let res = ExifStripTool
            .execute(ToolInput::default().with_file(FilePayload { name: "photo.jpg".into(), mime: "image/jpeg".into(), bytes: jpg }))
            .unwrap();
        assert_eq!(res.metadata.get("removed_segments").map(String::as_str), Some("1"));
        assert!(!res.files[0].bytes.windows(4).any(|w| w == b"Exif"));
    }
}
