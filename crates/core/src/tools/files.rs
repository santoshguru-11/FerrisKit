use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolAlias, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use super::file_tools::{archive_path, unique_name};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{AesMode, CompressionMethod, ZipArchive, ZipWriter};

pub struct GzipCodecTool;

impl Tool for GzipCodecTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "gzip-codec",
            name: "Gzip Compress & Decompress",
            category: ToolCategory::Files,
            description: "Compress text or files with pure-Rust Gzip (Base64 + downloadable `.gz`) or decompress `.gz` / Base64 payloads.",
            keywords: &["gzip", "gz", "compress", "decompress", "deflate", "archive"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: true,
            sample_input: "FerrisKit pure-Rust compression runs locally in WASM, CLI, and Tauri v2 without uploading files. ".repeat(4).leak(),
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "compress or decompress", FieldKind::Select { options: vec!["compress".into(), "decompress".into()] }, false, Some("compress")),
                FieldSpec::new("files", "Optional File", "File to compress or `.gz` file to decompress", FieldKind::File { accept: vec!["*/*".into()] }, false, None),
            ],
            outputs: vec![FieldSpec::new("text", "Output", "Base64 Gzip / decompressed text + file download", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let mode = input.param("mode").unwrap_or("compress").to_ascii_lowercase();
        match mode.as_str() {
            "compress" => {
                let (name, bytes) = if let Some(f) = input.files.first() {
                    (format!("{}.gz", f.name), f.bytes.clone())
                } else {
                    ("compressed.txt.gz".into(), input.text.unwrap_or_default().into_bytes())
                };
                let mut enc = GzEncoder::new(Vec::new(), Compression::default());
                enc.write_all(&bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                let gz = enc.finish().map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                let ratio = if bytes.is_empty() { 100.0 } else { (gz.len() as f64 / bytes.len() as f64) * 100.0 };
                let b64 = STANDARD.encode(&gz);
                Ok(ToolOutput::text_only(b64)
                    .with_meta("input_bytes", bytes.len().to_string())
                    .with_meta("output_bytes", gz.len().to_string())
                    .with_meta("size_pct", format!("{ratio:.1}%"))
                    .with_file(FilePayload { name, mime: "application/gzip".into(), bytes: gz }))
            }
            "decompress" => {
                let (out_name, gz_bytes) = if let Some(f) = input.files.first() {
                    (f.name.strip_suffix(".gz").unwrap_or("decompressed.bin").to_string(), f.bytes.clone())
                } else {
                    let raw = input.text.unwrap_or_default();
                    let bytes = STANDARD.decode(raw.trim()).map_err(|e| ToolError::ParseError { message: format!("invalid Base64 gzip input: {e}"), line: None, column: None })?;
                    ("decompressed.txt".into(), bytes)
                };
                let mut dec = GzDecoder::new(gz_bytes.as_slice());
                let mut out_bytes = Vec::new();
                dec.read_to_end(&mut out_bytes).map_err(|e| ToolError::ProcessingError(format!("gzip decompression failed: {e}")))?;
                let text = String::from_utf8(out_bytes.clone()).unwrap_or_else(|_| format!("Binary payload ({} bytes)", out_bytes.len()));
                Ok(ToolOutput::text_only(text)
                    .with_meta("input_bytes", gz_bytes.len().to_string())
                    .with_meta("output_bytes", out_bytes.len().to_string())
                    .with_file(FilePayload { name: out_name, mime: "application/octet-stream".into(), bytes: out_bytes }))
            }
            other => Err(ToolError::InvalidInput(format!("unsupported gzip mode `{other}`"))),
        }
    }
}

pub struct ZipInspectTool;

impl Tool for ZipInspectTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "zip-inspect",
            name: "ZIP Archive Inspector",
            category: ToolCategory::Files,
            description: "Inspect entries, compressed sizes, and compression ratios inside any `.zip` archive without extracting to disk.",
            keywords: &["zip", "archive", "inspect", "list", "unzip", "files"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "ZIP Archive", "Choose a `.zip` file to inspect", FieldKind::File { accept: vec!["application/zip".into(), ".zip".into()] }, true, None)],
            outputs: vec![FieldSpec::new("text", "Archive Listing", "Entry table with sizes", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide a `.zip` file to inspect".into()))?;
        let mut archive = ZipArchive::new(Cursor::new(&file.bytes))
            .map_err(|e| ToolError::ProcessingError(format!("failed opening ZIP archive: {e}")))?;
        let mut lines = vec![format!("Archive: {} ({} entries, {} bytes)\n", file.name, archive.len(), file.bytes.len())];
        let mut total_uncompressed = 0u64;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            total_uncompressed += entry.size();
            lines.push(format!(
                "{:>8} B -> {:>8} B  {}",
                entry.size(),
                entry.compressed_size(),
                entry.name()
            ));
        }
        Ok(ToolOutput::text_only(lines.join("\n"))
            .with_meta("entries", archive.len().to_string())
            .with_meta("uncompressed_bytes", total_uncompressed.to_string()))
    }
}

pub struct ZipCreateTool;

impl Tool for ZipCreateTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "zip-create",
            name: "ZIP Archive Creator",
            category: ToolCategory::Files,
            description: "Bundle files into a compressed `.zip` archive, with an optional password (AES-256).",
            keywords: &["zip", "create", "bundle", "archive", "compress", "files", "password", "encrypt"],
            aliases: &[ToolAlias { id: "zip-encrypt", description: "Bundle files into a ZIP locked with a password", preset_params: &[("lock", "yes")] }],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Files to Zip", "Select one or more files to archive", FieldKind::FileList { accept: vec!["*/*".into()] }, true, None),
                FieldSpec::new("archive_name", "Archive Filename", "Output `.zip` filename", FieldKind::Text, false, Some("ferriskit-archive.zip")),
                FieldSpec::new("lock", "Require a Password", "Refuses to run without a password, so an archive is never left open by mistake", FieldKind::Select { options: vec!["no".into(), "yes".into()] }, false, Some("no")),
                FieldSpec::new("password", "Password", "Optional. File names stay visible, and some built-in unzip programs cannot open locked archives; 7-Zip and Keka can", FieldKind::Text, false, None),
            ],
            outputs: vec![FieldSpec::new("file", "ZIP Archive", "Downloadable `.zip` file", FieldKind::File { accept: vec!["application/zip".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.is_empty() {
            return Err(ToolError::InvalidInput("select at least one file to bundle into a ZIP".into()));
        }
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let opts = match input.param("password").filter(|p| !p.is_empty()) {
                Some(password) => opts.with_aes_encryption(AesMode::Aes256, password),
                None if input.param("lock") == Some("yes") => return Err(ToolError::InvalidInput("enter a password for the archive".into())),
                None => opts,
            };
            let mut used = HashSet::new();
            for f in &input.files {
                let name = unique_name(archive_path(&f.name).unwrap_or_else(|| "file".into()), &mut used);
                zip.start_file(name, opts).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                zip.write_all(&f.bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            }
            zip.finish().map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        }
        let bytes = cursor.into_inner();
        let name = input.param("archive_name").filter(|s| !s.trim().is_empty()).unwrap_or("ferriskit-archive.zip").to_string();
        let len = bytes.len();
        Ok(ToolOutput::text_only(format!("Created {name} with {} file(s) ({len} B)", input.files.len()))
            .with_meta("files", input.files.len().to_string())
            .with_meta("output_bytes", len.to_string())
            .with_file(FilePayload { name, mime: "application/zip".into(), bytes }))
    }
}

pub struct HexDumpTool;

impl Tool for HexDumpTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "hex-dump",
            name: "Hex Viewer & Magic-Byte Detector",
            category: ToolCategory::Files,
            description: "Inspect raw hex/ASCII bytes and detect true file type from magic headers (PNG, PDF, ZIP, WASM, ELF, SQLite, MP4).",
            keywords: &["hex", "binary", "magic", "signature", "dump", "file-type", "inspect"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "FerrisKit Binary Inspector 🦀",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Optional Binary File", "Inspect any file header & hex dump", FieldKind::File { accept: vec!["*/*".into()] }, false, None),
                FieldSpec::new("max_bytes", "Max Bytes Preview", "Number of bytes to display (default 512)", FieldKind::Number, false, Some("512")),
            ],
            outputs: vec![FieldSpec::new("text", "Hex & ASCII Dump", "Detected signature + offset hex/ASCII view", FieldKind::Code { language: "text".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let bytes: &[u8] = if let Some(f) = input.files.first() {
            &f.bytes
        } else {
            input.text.as_deref().unwrap_or_default().as_bytes()
        };
        let max_bytes = input.param_usize("max_bytes", 512)?.clamp(16, 8192);
        let sig = detect_magic(bytes);
        let slice = &bytes[..bytes.len().min(max_bytes)];

        let mut out = format!("Detected Signature: {sig}\nTotal Bytes       : {} (showing first {})\n\n", bytes.len(), slice.len());
        for (row_idx, chunk) in slice.chunks(16).enumerate() {
            let offset = row_idx * 16;
            let hex_part: String = chunk.iter().map(|b| format!("{b:02X} ")).collect();
            let ascii_part: String = chunk.iter().map(|&b| if (0x20..=0x7E).contains(&b) { b as char } else { '.' }).collect();
            out.push_str(&format!("{offset:08X}  {hex_part:<48} |{ascii_part}|\n"));
        }
        Ok(ToolOutput::text_only(out)
            .with_meta("signature", sig)
            .with_meta("bytes", bytes.len().to_string()))
    }
}

fn detect_magic(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") { "PNG Image (image/png)" }
    else if b.starts_with(b"\xFF\xD8\xFF") { "JPEG Image (image/jpeg)" }
    else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" { "WebP Image (image/webp)" }
    else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" { "WAV Audio (audio/wav)" }
    else if b.starts_with(b"%PDF-") { "PDF Document (application/pdf)" }
    else if b.starts_with(b"PK\x03\x04") { "ZIP / DOCX / XLSX / JAR Archive (application/zip)" }
    else if b.starts_with(b"\x1F\x8B") { "Gzip Compressed Stream (application/gzip)" }
    else if b.starts_with(b"\x00asm") { "WebAssembly Binary (application/wasm)" }
    else if b.starts_with(b"\x7FELF") { "Linux ELF Executable" }
    else if b.starts_with(b"SQLite format 3\0") { "SQLite 3 Database" }
    else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") { "GIF Image (image/gif)" }
    else if std::str::from_utf8(b).is_ok() { "UTF-8 Plain Text" }
    else { "Unknown Binary Stream" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_tools_gzip_zip_hex() {
        let gz = GzipCodecTool.execute(ToolInput::from_text("hello ferriskit!").with_param("mode", "compress")).unwrap();
        let ungz = GzipCodecTool.execute(ToolInput::from_text(gz.text.unwrap()).with_param("mode", "decompress")).unwrap();
        assert_eq!(ungz.text.as_deref(), Some("hello ferriskit!"));

        let z = ZipCreateTool.execute(ToolInput::default().with_file(FilePayload { name: "a.txt".into(), mime: "text/plain".into(), bytes: b"abc".to_vec() })).unwrap();
        let insp = ZipInspectTool.execute(ToolInput::default().with_file(z.files[0].clone())).unwrap();
        assert_eq!(insp.metadata.get("entries").map(String::as_str), Some("1"));

        let hd = HexDumpTool.execute(ToolInput::default().with_file(z.files[0].clone())).unwrap();
        assert!(hd.metadata.get("signature").unwrap().contains("ZIP"));
    }
}
