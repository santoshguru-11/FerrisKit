//! Archives, splitting and joining, text encodings, and duplicate detection.
use super::pdf_util::stem;
use super::util::*;
use crate::tool::{FilePayload, ToolError, ToolInput, ToolOutput};
use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read};
use zip::result::ZipError;

/// Most bytes and files one archive may unpack to, so a tiny "zip bomb" cannot fill the memory.
const MAX_UNPACKED: u64 = if cfg!(target_arch = "wasm32") { 512 << 20 } else { 2 << 30 };
const MAX_ENTRIES: usize = 20_000;

/// A relative path with no way out of its folder. `None` for names that try to leave it.
pub(super) fn archive_path(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in raw.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            part => parts.push(part.chars().map(|c| if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect::<String>()),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Renames repeats, so `a.txt` and another `a.txt` become `a.txt` and `a (2).txt`. Ignores case, as macOS and Windows do.
pub(super) fn unique_name(name: String, used: &mut HashSet<String>) -> String {
    let mut out = name.clone();
    let mut n = 1;
    while !used.insert(out.to_lowercase()) {
        n += 1;
        let (folder, file) = name.rsplit_once('/').map_or((String::new(), name.as_str()), |(d, f)| (format!("{d}/"), f));
        out = match file.rsplit_once('.').filter(|(s, _)| !s.is_empty()) {
            Some((s, ext)) => format!("{folder}{s} ({n}).{ext}"),
            None => format!("{folder}{file} ({n})"),
        };
    }
    out
}

/// Collects unpacked files within the limits above.
struct Unpacked {
    files: Vec<FilePayload>,
    used: HashSet<String>,
    skipped: Vec<String>,
    left: u64,
}

impl Unpacked {
    fn new() -> Self {
        Self { files: Vec::new(), used: HashSet::new(), skipped: Vec::new(), left: MAX_UNPACKED }
    }

    fn add(&mut self, raw: &str, from: impl Read) -> Result<(), ToolError> {
        // Finder's own notes, which no one means to unpack.
        if raw.starts_with("__MACOSX/") {
            return Ok(());
        }
        let Some(path) = archive_path(raw) else {
            self.skipped.push(format!("{raw}: unsafe path"));
            return Ok(());
        };
        if self.files.len() >= MAX_ENTRIES {
            return Err(err(format!("this archive holds more than {MAX_ENTRIES} files")));
        }
        let mut bytes = Vec::new();
        from.take(self.left + 1).read_to_end(&mut bytes).map_err(|e| err(format!("cannot unpack `{raw}`: {e}")))?;
        self.left = self.left.checked_sub(bytes.len() as u64).ok_or_else(|| err(format!("this archive unpacks to more than {} MB", MAX_UNPACKED >> 20)))?;
        // macOS tar stores file attributes as extra `._name` files in this format.
        if path.rsplit('/').next().is_some_and(|n| n.starts_with("._")) && bytes.starts_with(&[0, 5, 0x16, 7]) {
            return Ok(());
        }
        self.files.push(FilePayload { name: unique_name(path, &mut self.used), mime: "application/octet-stream".into(), bytes });
        Ok(())
    }

    fn finish(self, archive: &str) -> Result<ToolOutput, ToolError> {
        if self.files.is_empty() && self.skipped.is_empty() {
            return Err(err("this archive holds no files"));
        }
        let mut lines: Vec<String> = self.files.iter().map(|f| format!("{:>12}  {}", group(&f.bytes.len().to_string()), f.name)).collect();
        lines.extend(self.skipped.iter().map(|s| format!("     Skipped  {s}")));
        let name = safe_name(archive, "archive");
        let folder = ["tar.gz", "tgz", "tar", "zip"].iter().find_map(|e| name.to_lowercase().ends_with(&format!(".{e}")).then(|| name[..name.len() - e.len() - 1].to_string())).unwrap_or_else(|| format!("{name}-files"));
        let mut out = ToolOutput::text_only(lines.join("\n")).with_meta("files", self.files.len().to_string()).with_meta("folder", folder);
        if !self.skipped.is_empty() {
            out = out.with_meta("skipped", self.skipped.len().to_string());
        }
        out.files = self.files;
        Ok(out)
    }
}

tool! {
    ZipExtractTool, Files, "zip-extract", "ZIP Extractor",
    "Unpack a ZIP archive, including ones locked with a password. Files with unsafe paths are skipped.",
    keywords: ["zip", "unzip", "extract", "unpack", "archive", "password", "decompress"],
    aliases: [("unzip", "Unpack a ZIP archive", [])],
    sample: "",
    inputs: [
        file_field("ZIP File", "Archive to unpack", &[".zip", "application/zip"], true),
        text_field("password", "Password", "Only for locked archives", None),
    ],
    output: MultilineText "Contents",
    run: zip_extract,
}

fn zip_extract(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let file = input.files.first().ok_or_else(|| err("choose a ZIP file"))?;
    let password = input.param("password").filter(|p| !p.is_empty());
    let mut zip = zip::ZipArchive::new(Cursor::new(&file.bytes)).map_err(|e| err(format!("cannot read this ZIP: {e}")))?;
    let mut out = Unpacked::new();
    for i in 0..zip.len() {
        let locked = zip.by_index_raw(i).map_err(failed)?.encrypted();
        let entry = match (locked, password) {
            (true, None) => return Err(err("this archive is locked; enter its password")),
            (true, Some(p)) => zip.by_index_decrypt(i, p.as_bytes()),
            (false, _) => zip.by_index(i),
        };
        let entry = entry.map_err(|e| match e {
            ZipError::InvalidPassword => err("wrong password"),
            e => err(format!("cannot unpack this ZIP: {e}")),
        })?;
        let name = entry.name().to_string();
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() {
            out.skipped.push(format!("{name}: link"));
            continue;
        }
        // The old ZIP lock notices only 255 of 256 wrong passwords up front; the rest fail the checksum.
        out.add(&name, entry).map_err(|e| if locked { err(format!("{e}. The password may be wrong")) } else { e })?;
    }
    out.finish(&file.name)
}

tool! {
    TarTool, Files, "tar", "TAR Archive Tool",
    "Create, unpack, or list .tar and .tar.gz archives. When unpacking, links and files with unsafe paths are skipped.",
    keywords: ["tar", "tar.gz", "tgz", "archive", "extract", "create", "unpack", "gzip"],
    aliases: [
        ("tar-create", "Bundle files into a .tar.gz archive", [("mode", "create")]),
        ("tar-extract", "Unpack a .tar or .tar.gz archive", [("mode", "extract")]),
    ],
    sample: "",
    inputs: [
        files_field("Files", "An archive to open, or the files to bundle", &["*/*"]),
        choice("mode", "Mode", "What to do", &["extract", "list", "create"]),
        choice("format", "New Archive Type", "For `create`. tar.gz is compressed", &["tar.gz", "tar"]),
        text_field("name", "New Archive Name", "For `create`, without an ending", Some("archive")),
    ],
    output: MultilineText "Contents",
    run: tar_tool,
}

fn tar_tool(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let file = input.files.first().ok_or_else(|| err("choose at least one file"))?;
    let mode = pick(input, "mode", "extract");
    if mode == "create" {
        let compress = match pick(input, "format", "tar.gz") {
            "tar.gz" => true,
            "tar" => false,
            other => return unsupported("archive type", other),
        };
        let (mut tar, mut used) = (tar::Builder::new(Vec::new()), HashSet::new());
        for f in &input.files {
            let mut header = tar::Header::new_gnu();
            header.set_size(f.bytes.len() as u64);
            header.set_mode(0o644);
            header.set_mtime(jiff::Timestamp::now().as_second().max(0) as u64);
            let name = unique_name(archive_path(&f.name).unwrap_or_else(|| "file".into()), &mut used);
            tar.append_data(&mut header, name, f.bytes.as_slice()).map_err(failed)?;
        }
        let mut bytes = tar.into_inner().map_err(failed)?;
        if compress {
            let mut gz = GzEncoder::new(Vec::new(), flate2::Compression::default());
            std::io::Write::write_all(&mut gz, &bytes).map_err(failed)?;
            bytes = gz.finish().map_err(failed)?;
        }
        let name = format!("{}.{}", safe_name(pick(input, "name", "archive"), "archive"), if compress { "tar.gz" } else { "tar" });
        return Ok(ToolOutput::text_only(format!("Bundled {} file{} into {name} ({} bytes)", input.files.len(), if input.files.len() == 1 { "" } else { "s" }, bytes.len()))
            .with_file(FilePayload { name, mime: if compress { "application/gzip" } else { "application/x-tar" }.into(), bytes }));
    }
    if !["extract", "list"].contains(&mode) {
        return unsupported("mode", mode);
    }
    if input.files.len() > 1 {
        return Err(err("open one archive at a time"));
    }
    for (magic, kind) in [(&b"BZh"[..], "bzip2"), (b"\xfd7zXZ", "xz"), (b"\x28\xb5\x2f\xfd", "zstd"), (b"PK\x03\x04", "ZIP")] {
        if file.bytes.starts_with(magic) {
            return Err(err(format!("this is a {kind} file; only plain .tar and .tar.gz are supported{}", if kind == "ZIP" { ". Use zip-extract" } else { "" })));
        }
    }
    let raw: Box<dyn Read> = if file.bytes.starts_with(&[0x1f, 0x8b]) { Box::new(MultiGzDecoder::new(file.bytes.as_slice())) } else { Box::new(file.bytes.as_slice()) };
    // Headers and padding count too, hence the extra room.
    let mut tar = tar::Archive::new(raw.take(MAX_UNPACKED + MAX_ENTRIES as u64 * 4096));
    let damaged = |e: std::io::Error| err(format!("cannot read this TAR archive: {e}"));
    let (mut out, mut list) = (Unpacked::new(), Vec::new());
    for entry in tar.entries().map_err(damaged)? {
        let entry = entry.map_err(damaged)?;
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let kind = entry.header().entry_type();
        if mode == "list" {
            if list.len() >= MAX_ENTRIES {
                return Err(err(format!("this archive holds more than {MAX_ENTRIES} files")));
            }
            let target = entry.link_name_bytes().map(|l| format!(" -> {}", String::from_utf8_lossy(&l))).unwrap_or_default();
            list.push(format!("{:>12}  {name}{target}", group(&entry.size().to_string())));
        } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
            out.add(&name, entry)?;
        } else if !kind.is_dir() && !kind.is_pax_global_extensions() {
            out.skipped.push(format!("{name}: {}", if kind.is_symlink() || kind.is_hard_link() { "link" } else { "special file" }));
        }
    }
    if mode == "list" {
        if list.is_empty() {
            return Err(err("this archive is empty"));
        }
        return Ok(ToolOutput::text_only(list.join("\n")).with_meta("entries", list.len().to_string()));
    }
    out.finish(&file.name)
}

tool! {
    FileSplitTool, Files, "file-split", "File Splitter & Joiner",
    "Cut a large file into numbered parts, or join the parts again. The parts are plain slices, so `cat` or 7-Zip can join them too.",
    keywords: ["split", "join", "parts", "chunks", "merge", "large file", "001"],
    aliases: [("file-join", "Join numbered parts into one file", [("mode", "join")])],
    sample: "",
    inputs: [
        files_field("Files", "One file to split, or all its parts to join", &["*/*"]),
        choice("mode", "Mode", "`join` puts parts in order by the number at the end of their names", &["split", "join"]),
        number("size", "Part Size (MB)", "1 MB is 1,000,000 bytes", Some("10")),
    ],
    output: MultilineText "Summary",
    run: file_split,
}

fn file_split(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let file = input.files.first().ok_or_else(|| err("choose a file"))?;
    let checksum = |bytes: &[u8]| format!("SHA-256 of the whole file: {}", hex::encode(Sha256::digest(bytes)));
    match pick(input, "mode", "split") {
        "split" => {
            if input.files.len() > 1 {
                return Err(err("split one file at a time"));
            }
            let size = (num(input, "size", 10.0, 0.001, 100_000.0)? * 1e6).round() as usize;
            let count = file.bytes.len().div_ceil(size);
            if count < 2 {
                return Err(err(format!("the file is only {} bytes, which fits in one part; choose a smaller part size", file.bytes.len())));
            }
            if count > 999 {
                return Err(err(format!("that would make {count} parts; choose a part size of at least {} MB", plain((file.bytes.len() as f64 / 999.0 / 1e4).ceil() / 100.0))));
            }
            let name = safe_name(&file.name, "file");
            let mut out = ToolOutput::text_only(format!("Split {name} into {count} parts\n{}", checksum(&file.bytes))).with_meta("parts", count.to_string());
            out.files = file.bytes.chunks(size).enumerate().map(|(i, c)| FilePayload { name: format!("{name}.{:03}", i + 1), mime: "application/octet-stream".into(), bytes: c.to_vec() }).collect();
            Ok(out)
        }
        "join" => {
            let mut parts = BTreeMap::new();
            let mut whole: Option<&str> = None;
            for f in &input.files {
                let (base, number) = f.name.rsplit_once('.').and_then(|(b, n)| Some((b, n.parse::<u32>().ok()?))).ok_or_else(|| err(format!("`{}` has no part number at the end, such as .001", f.name)))?;
                if whole.replace(base).is_some_and(|b| b != base) {
                    return Err(err("these parts belong to different files"));
                }
                if parts.insert(number, f.bytes.as_slice()).is_some() {
                    return Err(err(format!("part {number} was given twice")));
                }
            }
            // Some programs count from 0. A missing last part cannot be noticed, so the checksum is shown.
            let first = *parts.keys().next().unwrap_or(&1);
            if first > 1 {
                return Err(err("part 1 is missing"));
            }
            if let Some((want, _)) = (first..).zip(parts.keys()).find(|(a, b)| a != *b) {
                return Err(err(format!("part {want} is missing")));
            }
            let bytes: Vec<u8> = parts.values().copied().collect::<Vec<_>>().concat();
            let name = safe_name(whole.unwrap_or("joined"), "joined");
            Ok(ToolOutput::text_only(format!("Joined {} parts into {name} ({} bytes)\n{}", parts.len(), bytes.len(), checksum(&bytes))).with_file(FilePayload { name, mime: "application/octet-stream".into(), bytes }))
        }
        other => unsupported("mode", other),
    }
}

tool! {
    TextEncodingTool, Files, "text-encoding", "Text Encoding & Line Ending Converter",
    "Fix garbled text files by changing their encoding, such as Windows-1252 or Shift JIS to UTF-8, and switch between Windows and Unix line endings.",
    keywords: ["encoding", "utf-8", "utf-16", "charset", "windows-1252", "line endings", "crlf", "bom"],
    aliases: [("line-endings", "Change a text file's line endings", [("newlines", "lf")])],
    sample: "",
    inputs: [
        file_field("Text File", "File to convert", &["text/*", ".txt", ".csv", ".srt"], true),
        text_field("from", "From", "`auto`, or a name such as windows-1252, shift_jis, gbk, big5, euc-kr, koi8-r, iso-8859-2, utf-16le", Some("auto")),
        text_field("to", "To", "`utf-8`, `utf-8-bom` for older Excel, or any name from the list above", Some("utf-8")),
        choice("newlines", "Line Endings", "LF for macOS and Linux, CRLF for Windows", &["keep", "lf", "crlf"]),
    ],
    output: MultilineText "Summary",
    run: text_encoding,
}

fn text_encoding(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let file = input.files.first().ok_or_else(|| err("choose a text file"))?;
    let find = |name: &str| Encoding::for_label(name.as_bytes()).filter(|e| e.name() != "replacement").ok_or_else(|| err(format!("unknown encoding `{name}`")));
    let marked = Encoding::for_bom(&file.bytes);
    let data = &file.bytes[marked.map_or(0, |(_, n)| n)..];
    let (source, guessed) = match (pick(input, "from", "auto").to_lowercase().as_str(), marked) {
        ("auto", Some((encoding, _))) => (encoding, false),
        ("auto", None) => {
            let zeros = |odd: usize| data.iter().skip(odd).step_by(2).take(4096).filter(|b| **b == 0).count() * 10 / data.len().div_ceil(2).clamp(1, 4096);
            // Western text in UTF-16 is zero in every other byte.
            match (std::str::from_utf8(data).is_ok() && !data.contains(&0), zeros(0), zeros(1)) {
                (true, ..) => (UTF_8, false),
                (_, 0, 3..) => (UTF_16LE, true),
                (_, 3.., 0) => (UTF_16BE, true),
                _ if data.contains(&0) => return Err(err("this looks like a binary file, not text")),
                _ => (WINDOWS_1252, true),
            }
        }
        (name, _) => (find(name)?, false),
    };
    let (text, broken) = source.decode_without_bom_handling(if marked.is_some_and(|(e, _)| e == source) { data } else { &file.bytes });
    if broken {
        return Err(err(format!("this file is not valid {}; choose another encoding for From", source.name())));
    }
    let crlf = text.matches("\r\n").count();
    let (lf, cr) = (text.matches('\n').count() - crlf, text.matches('\r').count() - crlf);
    let newlines = pick(input, "newlines", "keep");
    let text = match newlines {
        "keep" => text.into_owned(),
        "lf" | "crlf" => {
            let unix = text.replace("\r\n", "\n").replace('\r', "\n");
            if newlines == "lf" { unix } else { unix.replace('\n', "\r\n") }
        }
        other => return unsupported("line ending", other),
    };
    let wanted = pick(input, "to", "utf-8").to_lowercase();
    let target = if wanted == "utf-8-bom" { UTF_8 } else { find(&wanted)? };
    let bytes = if target == UTF_16LE || target == UTF_16BE {
        // Without a mark at the start, programs cannot tell the two byte orders apart.
        std::iter::once(0xFEFFu16).chain(text.encode_utf16()).flat_map(|u| if target == UTF_16LE { u.to_le_bytes() } else { u.to_be_bytes() }).collect()
    } else {
        let mut encoder = target.new_encoder();
        let size = encoder.max_buffer_length_from_utf8_without_replacement(text.len()).ok_or_else(|| err("the file is too large"))?;
        let mut out = Vec::with_capacity(size);
        if let (encoding_rs::EncoderResult::Unmappable(c), _) = encoder.encode_from_utf8_to_vec_without_replacement(&text, &mut out, true) {
            return Err(err(format!("{} cannot hold `{c}` (U+{:04X}); UTF-8 can", target.name(), c as u32)));
        }
        if wanted == "utf-8-bom" { [b"\xEF\xBB\xBF", out.as_slice()].concat() } else { out }
    };
    let preview: String = text.lines().take(5).map(|l| l.chars().take(100).collect::<String>() + "\n").collect();
    let out = report(&[
        ("Read as", format!("{}{}", source.name(), if guessed { " (a guess; set From if the text below looks wrong)" } else { "" })),
        ("Saved as", if wanted == "utf-8-bom" { "UTF-8 with BOM".into() } else { target.name().to_string() }),
        ("Line endings found", format!("{lf} LF, {crlf} CRLF, {cr} CR")),
        ("Line endings saved", if newlines == "keep" { "unchanged".into() } else { newlines.to_uppercase() }),
    ]);
    let name = safe_name(&file.name, "text.txt");
    let extension = name.rsplit_once('.').map_or("txt", |(_, e)| e);
    let tag = if newlines == "keep" { wanted.clone() } else { format!("{wanted}-{newlines}") };
    Ok(ToolOutput::text_only(format!("{out}\n\n{}", preview.trim_end()))
        .with_meta("from", source.name())
        .with_file(FilePayload { name: format!("{}-{}.{extension}", stem(&name), safe_name(&tag, "converted")), mime: "text/plain".into(), bytes }))
}

tool! {
    MimeLookupTool, Files, "mime-lookup", "MIME Type Lookup",
    "Find the MIME type for a file name or extension, or the extensions for a MIME type.",
    keywords: ["mime", "content-type", "media type", "extension", "file type"],
    aliases: [],
    sample: "photo.webp\n.wasm\napplication/json",
    inputs: [],
    output: MultilineText "Types",
    run: mime_lookup,
}

fn mime_lookup(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let lines: Vec<String> = text(input)?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|line| {
            // `image/png` is a type, while `images/logo.png` is a path.
            let lower = line.split(';').next().unwrap_or(line).trim().to_lowercase();
            if let Some(extensions) = lower.split_once('/').and_then(|_| mime_guess::get_mime_extensions_str(&lower)) {
                return format!("{line} : {}", extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" "));
            }
            let extension = line.rsplit(['/', '\\']).next().unwrap_or(line).rsplit('.').next().unwrap_or(line);
            let types: Vec<String> = mime_guess::from_ext(extension).iter().map(|m| m.to_string()).collect();
            format!("{line} : {}", if types.is_empty() { "unknown".into() } else { types.join(", ") })
        })
        .collect();
    Ok(ToolOutput::text_only(lines.join("\n")))
}

tool! {
    DuplicateFilesTool, Files, "duplicate-files", "Duplicate File Finder",
    "Find files with exactly the same content, whatever their names. Nothing is deleted.",
    keywords: ["duplicate", "same", "identical", "dedupe", "hash", "compare", "files"],
    aliases: [],
    sample: "",
    inputs: [files_field("Files", "Two or more files to compare", &["*/*"])],
    output: MultilineText "Duplicates",
    run: duplicate_files,
}

fn duplicate_files(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    if input.files.len() < 2 {
        return Err(err("choose at least two files"));
    }
    let mut groups: BTreeMap<(std::cmp::Reverse<usize>, [u8; 32]), Vec<&str>> = BTreeMap::new();
    for f in &input.files {
        groups.entry((std::cmp::Reverse(f.bytes.len()), Sha256::digest(&f.bytes).into())).or_default().push(&f.name);
    }
    groups.retain(|_, names| names.len() > 1);
    let wasted: usize = groups.iter().map(|((size, _), names)| size.0 * (names.len() - 1)).sum();
    let text = if groups.is_empty() {
        format!("All {} files are different.", input.files.len())
    } else {
        groups.iter().map(|((size, _), names)| format!("{} identical files, {} bytes each\n  {}", names.len(), group(&size.0.to_string()), names.join("\n  "))).collect::<Vec<_>>().join("\n\n")
    };
    Ok(ToolOutput::text_only(text).with_meta("groups", groups.len().to_string()).with_meta("extra_bytes", wasted.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolRegistry;
    use std::io::Write;

    fn file(name: &str, bytes: &[u8]) -> FilePayload {
        FilePayload { name: name.into(), mime: String::new(), bytes: bytes.to_vec() }
    }

    fn run(id: &str, files: &[FilePayload], params: &[(&str, &str)]) -> Result<ToolOutput, ToolError> {
        let input = files.iter().fold(ToolInput::default(), |i, f| i.with_file(f.clone()));
        ToolRegistry::new().execute(id, params.iter().fold(input, |i, (k, v)| i.with_param(*k, *v)))
    }

    fn names(out: &ToolOutput) -> Vec<&str> {
        out.files.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn zip_round_trip() {
        let files = [file("a.txt", b"one"), file("A.txt", b"two"), file("d/b.bin", &[0; 5000])];
        for password in ["", "s3cret ü"] {
            let zip = run("zip-create", &files, &[("password", password)]).unwrap().files;
            let back = run("unzip", &zip, &[("password", password)]).unwrap();
            assert_eq!(names(&back), ["a.txt", "A (2).txt", "d/b.bin"]);
            assert!(back.files[1].bytes == b"two" && back.files[2].bytes == [0; 5000] && back.metadata["folder"] == "ferriskit-archive");
            if !password.is_empty() {
                assert!(run("zip-extract", &zip, &[]).is_err() && run("zip-extract", &zip, &[("password", "no")]).is_err());
                // Names stay readable in a locked archive, contents do not.
                assert!(!zip[0].bytes.windows(3).any(|w| w == b"two"));
            }
        }
        assert!(run("zip-encrypt", &files, &[]).is_err());
        assert!(run("zip-extract", &[file("x.zip", b"PK nope")], &[]).is_err());
    }

    #[test]
    fn archives_cannot_escape() {
        assert_eq!(archive_path("/etc/./C:\\x\u{0}").as_deref(), Some("etc/C_/x_"));
        assert_eq!((archive_path("a/../../b"), archive_path("..\\b"), archive_path("/")), (None, None, None));
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["../up.txt", "ok.txt", "__MACOSX/._ok.txt"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.add_symlink("link", "/etc/passwd", zip::write::SimpleFileOptions::default()).unwrap();
        let out = run("zip-extract", &[file("e.zip", &zip.finish().unwrap().into_inner())], &[]).unwrap();
        assert_eq!((names(&out), out.metadata["skipped"].as_str()), (vec!["ok.txt"], "2"));
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.as_old_mut().name[..9].copy_from_slice(b"../up.txt");
        header.set_size(1);
        header.set_cksum();
        tar.append(&header, &b"x"[..]).unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, "l", "/etc").unwrap();
        let out = run("tar-extract", &[file("e.tar", &tar.into_inner().unwrap())], &[]).unwrap();
        assert_eq!((out.files.len(), out.metadata["skipped"].as_str()), (0, "2"));
        // A lie about the size must not crash or reserve memory.
        let mut limited = Unpacked::new();
        limited.add("d/._a.txt", &[0u8, 5, 0x16, 7, 0][..]).unwrap();
        assert!(limited.files.is_empty());
        limited.left = 10;
        assert!(limited.add("big", std::io::repeat(0)).is_err());
    }

    #[test]
    fn tar_round_trip() {
        let long = format!("{}/é.txt", "folder/".repeat(30).trim_end_matches('/'));
        for format in ["tar", "tar.gz"] {
            let made = run("tar-create", &[file(&long, b"hello"), file("b", b"")], &[("format", format)]).unwrap().files;
            let back = run("tar-extract", &made, &[]).unwrap();
            assert!(names(&back) == [long.as_str(), "b"] && back.files[0].bytes == b"hello" && back.metadata["folder"] == "archive");
            assert!(run("tar", &made, &[("mode", "list")]).unwrap().text.unwrap().contains("é.txt"));
            assert!(run("tar-extract", &[file("cut.tar", &made[0].bytes[..made[0].bytes.len() / 3])], &[]).is_err());
        }
        assert!(run("tar-extract", &[file("x.tar", b"not a tar file")], &[]).is_err());
        assert!(run("tar-extract", &[file("x.tar.xz", b"\xfd7zXZ\0")], &[]).is_err());
    }

    #[test]
    fn split_and_join() {
        let data: Vec<u8> = (0..25_000u32).map(|i| i as u8).collect();
        let made = run("file-split", &[file("v.mp4", &data)], &[("size", "0.002")]).unwrap();
        assert!(made.files.len() == 13 && made.files[12].name == "v.mp4.013");
        let mut parts = made.files;
        parts.reverse();
        let joined = run("file-join", &parts, &[]).unwrap();
        assert!(joined.files[0].bytes == data && joined.files[0].name == "v.mp4");
        assert!(joined.text.unwrap().contains(made.text.unwrap().lines().last().unwrap()));
        parts.remove(5);
        assert!(run("file-join", &parts, &[]).unwrap_err().to_string().contains("part 8 is missing"));
        for (files, params) in [(vec![file("a", b"x")], ("mode", "join")), (vec![file("a.001", b"x"), file("b.002", b"x")], ("mode", "join")), (vec![file("a", b"x")], ("size", "1")), (vec![file("a", &data)], ("size", "0.00001"))] {
            assert!(run("file-split", &files, &[params]).is_err());
        }
    }

    #[test]
    fn encodings() {
        let convert = |bytes: &[u8], params: &[(&str, &str)]| run("text-encoding", &[file("t.csv", bytes)], params).map(|o| (o.files[0].bytes.clone(), o.metadata["from"].clone()));
        assert_eq!(convert(b"caf\xe9 \x80", &[]).unwrap(), ("café €".into(), "windows-1252".into()));
        assert_eq!(convert(b"\x83\x65\x83\x58\x83\x67", &[("from", "shift_jis")]).unwrap().0, "テスト".as_bytes());
        assert_eq!(convert("é\r\na\nb\r".as_bytes(), &[("to", "utf-16le"), ("newlines", "lf")]).unwrap().0, b"\xff\xfe\xe9\0\n\0a\0\n\0b\0\n\0");
        assert_eq!(convert(b"h\0i\0", &[]).unwrap(), (b"hi".to_vec(), "UTF-16LE".into()));
        assert_eq!(convert(b"\xfe\xff\0h", &[("to", "utf-8-bom")]).unwrap().0, b"\xef\xbb\xbfh");
        assert_eq!(run("line-endings", &[file("t.txt", b"a\r\nb")], &[]).unwrap().files[0].bytes, b"a\nb");
        assert!(convert("日本".as_bytes(), &[("to", "windows-1252")]).unwrap_err().to_string().contains("U+65E5"));
        assert!(convert(b"\xff\xff", &[("from", "utf-8")]).is_err());
        assert!(convert(b"x", &[("to", "klingon")]).is_err());
        assert!(convert(b"\x7fELF\0\0\0\x01\x02\x03\0\xff", &[]).is_err());
    }

    #[test]
    fn types_and_duplicates() {
        crate::tools::util::testing::has("mime-lookup", "a/Photo.WEBP\n.wasm\napplication/json\nx.zzz\nimage/jpeg; q=1", &[], &["Photo.WEBP : image/webp", "application/wasm", ".json", "x.zzz : unknown", ".jpg"]);
        crate::tools::util::testing::bad("mime-lookup", "", &[]);
        let out = run("duplicate-files", &[file("a", b"same"), file("b", b"other"), file("c", b"same")], &[]).unwrap();
        assert_eq!((out.text.as_deref(), out.metadata["extra_bytes"].as_str()), (Some("2 identical files, 4 bytes each\n  a\n  c"), "4"));
        assert!(run("duplicate-files", &[file("a", b"x")], &[]).is_err());
    }
}
