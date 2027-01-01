use ferriskit_core::{FilePayload, ToolInput, ToolOutput, ToolRegistry};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeInfo {
    pub runtime: &'static str,
    pub cpu_threads: usize,
    pub tool_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchImageRequest {
    pub input_path: String,
    pub output_path: String,
    pub format: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub keep_aspect: Option<bool>,
    pub quality: Option<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NativeFileResult {
    pub path: String,
    pub bytes: usize,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NativeHashResult {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub sha512: String,
}

#[tauri::command]
fn runtime_info() -> RuntimeInfo {
    let reg = ToolRegistry::new();
    RuntimeInfo {
        runtime: "tauri-native",
        cpu_threads: rayon::current_num_threads(),
        tool_count: reg.all().len(),
    }
}

/// Executes any registered `ferriskit-core` tool off the main WebView thread using Tokio's blocking pool.
#[tauri::command]
async fn execute_tool_native(tool_id: String, input: ToolInput) -> Result<ToolOutput, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let reg = ToolRegistry::new();
        reg.execute(&tool_id, input).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("worker task failed: {e}"))?
}

/// Multi-threaded batch image converter reading and writing directly on disk via rayon (avoids WebView RAM limits).
#[tauri::command]
async fn batch_convert_images_native(
    requests: Vec<BatchImageRequest>,
) -> Result<Vec<NativeFileResult>, String> {
    tauri::async_runtime::spawn_blocking(move || batch_convert_images_sync(requests))
        .await
        .map_err(|e| format!("worker task failed: {e}"))?
}

pub fn batch_convert_images_sync(
    requests: Vec<BatchImageRequest>,
) -> Result<Vec<NativeFileResult>, String> {
    requests
        .into_par_iter()
        .map(|req| {
            let bytes = fs::read(&req.input_path)
                .map_err(|e| format!("failed reading `{}`: {e}", req.input_path))?;
            let name = Path::new(&req.input_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "image.bin".into());

            let mut input = ToolInput::default()
                .with_file(FilePayload {
                    name,
                    mime: "application/octet-stream".into(),
                    bytes,
                })
                .with_param("format", req.format.clone());

            if let Some(w) = req.width {
                input = input.with_param("width", w.to_string());
            }
            if let Some(h) = req.height {
                input = input.with_param("height", h.to_string());
            }
            if let Some(ka) = req.keep_aspect {
                input = input.with_param("keep_aspect", ka.to_string());
            }
            if let Some(q) = req.quality {
                input = input.with_param("quality", q.to_string());
            }

            let reg = ToolRegistry::new();
            let out = reg
                .execute("image-convert", input)
                .map_err(|e| format!("failed converting `{}`: {e}", req.input_path))?;
            let file = out
                .files
                .first()
                .ok_or_else(|| "image-convert returned no output file".to_string())?;

            if let Some(parent) = Path::new(&req.output_path).parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
            }
            fs::write(&req.output_path, &file.bytes)
                .map_err(|e| format!("failed writing `{}`: {e}", req.output_path))?;

            Ok(NativeFileResult {
                path: req.output_path,
                bytes: file.bytes.len(),
                summary: out.text.unwrap_or_default(),
            })
        })
        .collect()
}

/// Merges large PDFs directly from disk paths on a background Rust thread.
#[tauri::command]
async fn merge_pdfs_native(
    input_paths: Vec<String>,
    output_path: String,
) -> Result<NativeFileResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut input = ToolInput::default();
        for p in input_paths {
            let bytes = fs::read(&p).map_err(|e| format!("failed reading `{p}`: {e}"))?;
            let name = Path::new(&p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "doc.pdf".into());
            input.files.push(FilePayload {
                name,
                mime: "application/pdf".into(),
                bytes,
            });
        }
        let reg = ToolRegistry::new();
        let out = reg.execute("pdf-merge", input).map_err(|e| e.to_string())?;
        let merged = out
            .files
            .first()
            .ok_or_else(|| "pdf-merge produced no output".to_string())?;
        fs::write(&output_path, &merged.bytes)
            .map_err(|e| format!("failed writing `{output_path}`: {e}"))?;
        Ok(NativeFileResult {
            path: output_path,
            bytes: merged.bytes.len(),
            summary: out.text.unwrap_or_default(),
        })
    })
    .await
    .map_err(|e| format!("worker task failed: {e}"))?
}

/// Splits a PDF directly from disk into an output directory on a background Rust thread.
#[tauri::command]
async fn split_pdf_native(
    input_path: String,
    pages: String,
    mode: String,
    output_dir: String,
) -> Result<Vec<NativeFileResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = fs::read(&input_path).map_err(|e| format!("failed reading `{input_path}`: {e}"))?;
        let name = Path::new(&input_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "doc.pdf".into());
        let input = ToolInput::default()
            .with_file(FilePayload {
                name,
                mime: "application/pdf".into(),
                bytes,
            })
            .with_param("pages", pages)
            .with_param("mode", mode);

        let reg = ToolRegistry::new();
        let out = reg.execute("pdf-split", input).map_err(|e| e.to_string())?;
        let dir = PathBuf::from(&output_dir);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        let mut results = Vec::with_capacity(out.files.len());
        for f in out.files {
            let dest = dir.join(&f.name);
            fs::write(&dest, &f.bytes)
                .map_err(|e| format!("failed writing `{}`: {e}", dest.display()))?;
            results.push(NativeFileResult {
                path: dest.to_string_lossy().into_owned(),
                bytes: f.bytes.len(),
                summary: format!("Wrote {}", f.name),
            });
        }
        Ok(results)
    })
    .await
    .map_err(|e| format!("worker task failed: {e}"))?
}

/// Constant-memory streaming file hasher for large files on desktop.
#[tauri::command]
async fn hash_file_native(path: String, uppercase: bool) -> Result<NativeHashResult, String> {
    tauri::async_runtime::spawn_blocking(move || hash_file_streaming(&path, uppercase))
        .await
        .map_err(|e| format!("worker task failed: {e}"))?
}

pub fn hash_file_streaming(path: &str, uppercase: bool) -> Result<NativeHashResult, String> {
    let file = File::open(path).map_err(|e| format!("failed opening `{path}`: {e}"))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut h256 = Sha256::new();
    let mut h512 = Sha512::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("failed reading `{path}`: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        h256.update(&buf[..n]);
        h512.update(&buf[..n]);
    }

    let mut sha256 = hex::encode(h256.finalize());
    let mut sha512 = hex::encode(h512.finalize());
    if uppercase {
        sha256 = sha256.to_ascii_uppercase();
        sha512 = sha512.to_ascii_uppercase();
    }

    Ok(NativeHashResult {
        path: path.to_string(),
        bytes: total,
        sha256,
        sha512,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            runtime_info,
            execute_tool_native,
            batch_convert_images_native,
            merge_pdfs_native,
            split_pdf_native,
            hash_file_native,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FerrisKit desktop application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_hash_matches_known_sha256() {
        let tmp = std::env::temp_dir().join("ferriskit_tauri_hash_test.txt");
        fs::write(&tmp, b"hello").unwrap();
        let res = hash_file_streaming(tmp.to_str().unwrap(), false).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(res.bytes, 5);
        assert_eq!(
            res.sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }
}
