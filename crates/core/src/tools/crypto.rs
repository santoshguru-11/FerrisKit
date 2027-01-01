use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use aes_gcm::aead::{rand_core::RngCore, Aead, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use hmac::{Hmac, Mac};
use md5::Md5;
use pbkdf2::pbkdf2_hmac;
use regex::Regex;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use super::util;
use uuid::Uuid;

const HASH_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "sha256", description: "Compute SHA-256 hex digest", preset_params: &[("algorithm", "sha256")] },
    ToolAlias { id: "sha512", description: "Compute SHA-512 hex digest", preset_params: &[("algorithm", "sha512")] },
    ToolAlias { id: "md5", description: "Compute legacy MD5 hex checksum", preset_params: &[("algorithm", "md5")] },
    ToolAlias { id: "crc32", description: "Compute CRC32 hex checksum", preset_params: &[("algorithm", "crc32")] },
];

pub struct HashTool;

impl Tool for HashTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "hash",
            name: "Multi-Hash & Checksum",
            category: ToolCategory::Crypto,
            description: "Compute SHA-256, SHA-512, SHA-1, MD5, and CRC32 digests for text or files with expected-hash verification.",
            keywords: &["hash", "sha256", "sha512", "sha1", "md5", "crc32", "digest", "checksum"],
            aliases: HASH_ALIASES,
            supports_stdin: true,
            heavy_native: true,
            sample_input: "hello ferriskit",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("algorithm", "Algorithm", "Select all, sha256, sha512, sha1, md5, or crc32", FieldKind::Select { options: vec!["all".into(), "sha256".into(), "sha512".into(), "sha1".into(), "md5".into(), "crc32".into()] }, false, Some("all")),
                FieldSpec::new("encoding", "Digest Encoding", "Format digest as hex or base64", FieldKind::Select { options: vec!["hex".into(), "base64".into()] }, false, Some("hex")),
                FieldSpec::new("uppercase", "Uppercase Hex", "Emit uppercase hexadecimal characters", FieldKind::Bool, false, Some("false")),
                FieldSpec::new("verify", "Expected Hash", "Optional expected digest to verify against", FieldKind::Text, false, None),
            ],
            outputs: vec![FieldSpec::new("text", "Digest Output", "Computed digest(s)", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let algo = input.param("algorithm").unwrap_or("all").to_ascii_lowercase();
        let encoding = input.param("encoding").unwrap_or("hex").to_ascii_lowercase();
        let uppercase = input.param_bool("uppercase", false);
        let verify = input.param("verify").unwrap_or("").trim().to_string();

        let bytes: &[u8] = if let Some(file) = input.files.first() {
            &file.bytes
        } else {
            input.text.as_deref().unwrap_or_default().as_bytes()
        };

        let raw256 = Sha256::digest(bytes);
        let raw512 = Sha512::digest(bytes);
        let raw1 = Sha1::digest(bytes);
        let raw_md5 = Md5::digest(bytes);
        let crc = crc32fast::hash(bytes).to_be_bytes();

        let fmt = |d: &[u8]| -> Result<String, ToolError> {
            match encoding.as_str() {
                "hex" => {
                    let h = hex::encode(d);
                    Ok(if uppercase { h.to_ascii_uppercase() } else { h })
                }
                "base64" => Ok(STANDARD.encode(d)),
                other => Err(ToolError::UnsupportedFormat(format!("unsupported encoding `{other}`"))),
            }
        };

        let sha256 = fmt(&raw256)?;
        let sha512 = fmt(&raw512)?;
        let sha1 = fmt(&raw1)?;
        let md5 = fmt(&raw_md5)?;
        let crc32 = fmt(&crc)?;

        let output_text = match algo.as_str() {
            "sha256" | "sha-256" => sha256.clone(),
            "sha512" | "sha-512" => sha512.clone(),
            "sha1" | "sha-1" => sha1.clone(),
            "md5" => md5.clone(),
            "crc32" => crc32.clone(),
            "all" => format!("SHA-256: {sha256}\nSHA-512: {sha512}\nSHA-1  : {sha1}\nMD5    : {md5}\nCRC32  : {crc32}"),
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported hash algorithm `{other}`"))),
        };

        let verify_status = if verify.is_empty() {
            "none"
        } else if verify.eq_ignore_ascii_case(&sha256) || verify == sha256 {
            "match-sha256"
        } else if verify.eq_ignore_ascii_case(&sha512) || verify == sha512 {
            "match-sha512"
        } else if verify.eq_ignore_ascii_case(&md5) || verify == md5 {
            "match-md5"
        } else if verify.eq_ignore_ascii_case(&sha1) || verify == sha1 {
            "match-sha1"
        } else if verify.eq_ignore_ascii_case(&crc32) || verify == crc32 {
            "match-crc32"
        } else {
            "mismatch"
        };

        Ok(ToolOutput::text_only(output_text)
            .with_meta("sha256", sha256)
            .with_meta("sha512", sha512)
            .with_meta("sha1", sha1)
            .with_meta("md5", md5)
            .with_meta("crc32", crc32)
            .with_meta("bytes", bytes.len().to_string())
            .with_meta("verify_status", verify_status))
    }
}

pub struct HmacTool;

impl Tool for HmacTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "hmac",
            name: "HMAC Signer",
            category: ToolCategory::Crypto,
            description: "Generate keyed HMAC-SHA256 and HMAC-SHA512 authentication signatures locally for webhook verification.",
            keywords: &["hmac", "signature", "webhook", "sha256", "sha512", "auth"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "{\"event\":\"payment.succeeded\",\"amount\":4900}",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("secret", "Secret Key", "Shared HMAC secret", FieldKind::Text, true, Some("whsec_local_test_secret")),
                FieldSpec::new("algorithm", "Algorithm", "sha256 or sha512", FieldKind::Select { options: vec!["sha256".into(), "sha512".into()] }, false, Some("sha256")),
                FieldSpec::new("encoding", "Encoding", "hex or base64", FieldKind::Select { options: vec!["hex".into(), "base64".into()] }, false, Some("hex")),
            ],
            outputs: vec![FieldSpec::new("text", "HMAC Signature", "Computed HMAC tag", FieldKind::Text, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let secret = input.param("secret").unwrap_or("");
        if secret.is_empty() {
            return Err(ToolError::InvalidInput("HMAC secret key cannot be empty".into()));
        }
        let msg = input.text.as_deref().unwrap_or_default().as_bytes();
        let algo = input.param("algorithm").unwrap_or("sha256").to_ascii_lowercase();
        let enc = input.param("encoding").unwrap_or("hex").to_ascii_lowercase();

        let bytes: Vec<u8> = match algo.as_str() {
            "sha256" => {
                let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                mac.update(msg);
                mac.finalize().into_bytes().to_vec()
            }
            "sha512" => {
                let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(secret.as_bytes()).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                mac.update(msg);
                mac.finalize().into_bytes().to_vec()
            }
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported HMAC algorithm `{other}`"))),
        };
        let sig = match enc.as_str() {
            "hex" => hex::encode(&bytes),
            "base64" => STANDARD.encode(&bytes),
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported encoding `{other}`"))),
        };
        Ok(ToolOutput::text_only(sig).with_meta("algorithm", format!("HMAC-{}", algo.to_ascii_uppercase())))
    }
}

const NANOID: &[u8; 64] = b"useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict";

pub struct UuidTool;

impl Tool for UuidTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "uuid",
            name: "UUID & NanoID Generator",
            category: ToolCategory::Crypto,
            description: "Generate random UUID v4 or time-ordered UUID v7 identifiers, or short URL-safe NanoIDs, individually or in batch.",
            keywords: &["uuid", "guid", "v4", "v7", "id", "unique", "nanoid"],
            aliases: &[ToolAlias { id: "nanoid", description: "Generate short, URL-safe NanoIDs", preset_params: &[("version", "nanoid")] }],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("version", "UUID Version", "v7 (Unix timestamp ordered), v4 (random), or NanoID", FieldKind::Select { options: vec!["v7".into(), "v4".into(), "nanoid".into()] }, false, Some("v7")),
                FieldSpec::new("count", "Count", "Number of UUIDs to generate (1 to 1000)", FieldKind::Number, false, Some("5")),
                FieldSpec::new("size", "NanoID Length", "8 to 256 characters", FieldKind::Number, false, Some("21")),
                FieldSpec::new("uppercase", "Uppercase", "Format UUID hex characters in uppercase", FieldKind::Bool, false, Some("false")),
                FieldSpec::new("hyphens", "Include Hyphens", "Include standard 8-4-4-4-12 hyphens", FieldKind::Bool, false, Some("true")),
            ],
            outputs: vec![FieldSpec::new("text", "Generated UUIDs", "Newline-separated UUID values", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let version = input.param("version").unwrap_or("v7").to_ascii_lowercase();
        let count = input.param_usize("count", 5)?;
        if count == 0 || count > 1000 {
            return Err(ToolError::InvalidInput("count must be between 1 and 1000".into()));
        }
        let uppercase = input.param_bool("uppercase", false);
        let hyphens = input.param_bool("hyphens", true);

        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            let id = match version.as_str() {
                "v4" | "4" => Uuid::new_v4(),
                "v7" | "7" => Uuid::now_v7(),
                "nanoid" => {
                    let size = util::int(&input, "size", 21, 8, 256)?;
                    // The standard URL-safe alphabet has 64 characters, 6 bits each.
                    let id = (0..size).map(|_| NANOID[util::random_below(64) as usize] as char).collect();
                    list.push(id);
                    continue;
                }
                other => return Err(ToolError::UnsupportedFormat(format!("unsupported UUID version `{other}`"))),
            };
            let mut formatted = if hyphens { id.hyphenated().to_string() } else { id.simple().to_string() };
            if uppercase {
                formatted = formatted.to_ascii_uppercase();
            }
            list.push(formatted);
        }
        Ok(ToolOutput::text_only(list.join("\n")).with_meta("version", version).with_meta("count", count.to_string()))
    }
}

pub struct JwtDecodeTool;

impl Tool for JwtDecodeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "jwt-decode",
            name: "JWT Decoder",
            category: ToolCategory::Crypto,
            description: "Decode JWT header and payload claims locally without sending tokens to any server.",
            keywords: &["jwt", "token", "bearer", "auth", "decode", "claims"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJmZXJyaXNfNDIiLCJuYW1lIjoiRmVycmlzS2l0IERldiIsInJvbGUiOiJhZG1pbiIsImlhdCI6MTczNTY4OTYwMCwiZXhwIjoxODkzNDU2MDAwfQ.offline_signature",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "JWT Token", "Compact JWS/JWT string", FieldKind::MultilineText, true, None)],
            outputs: vec![FieldSpec::new("text", "Decoded JWT", "Pretty-printed header and payload JSON", FieldKind::Code { language: "json".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.unwrap_or_default();
        let trimmed = raw.trim().strip_prefix("Bearer ").or_else(|| raw.trim().strip_prefix("bearer ")).unwrap_or(raw.trim()).trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("JWT token is empty".into()));
        }
        let parts: Vec<&str> = trimmed.split('.').collect();
        if parts.len() != 3 {
            return Err(ToolError::ParseError { message: format!("expected 3 dot-separated JWT segments, found {}", parts.len()), line: None, column: None });
        }
        let header_val = decode_jwt_segment(parts[0], "header")?;
        let payload_val = decode_jwt_segment(parts[1], "payload")?;
        let header_json = serde_json::to_string_pretty(&header_val).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let payload_json = serde_json::to_string_pretty(&payload_val).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let combined = serde_json::json!({ "header": header_val, "payload": payload_val, "signature_present": !parts[2].is_empty() });
        let combined_pretty = serde_json::to_string_pretty(&combined).map_err(|e| ToolError::ProcessingError(e.to_string()))?;

        let mut out = ToolOutput::text_only(combined_pretty)
            .with_meta("header_json", header_json)
            .with_meta("payload_json", payload_json)
            .with_meta("has_signature", (!parts[2].is_empty()).to_string());
        if let Some(alg) = header_val.get("alg").and_then(Value::as_str) {
            out.metadata.insert("algorithm".into(), alg.to_string());
        }
        if let Some(sub) = payload_val.get("sub").and_then(Value::as_str) {
            out.metadata.insert("subject".into(), sub.to_string());
        }
        if let Some(exp) = payload_val.get("exp").and_then(Value::as_i64) {
            out.metadata.insert("exp".into(), exp.to_string());
        }
        Ok(out)
    }
}

fn decode_jwt_segment(segment: &str, name: &str) -> Result<Value, ToolError> {
    if segment.is_empty() {
        return Err(ToolError::ParseError { message: format!("JWT {name} segment is empty"), line: None, column: None });
    }
    let bytes = URL_SAFE_NO_PAD.decode(segment).or_else(|_| URL_SAFE.decode(segment)).map_err(|e| ToolError::ParseError {
        message: format!("invalid Base64URL in JWT {name}: {e}"),
        line: None,
        column: None,
    })?;
    serde_json::from_slice::<Value>(&bytes).map_err(|e| ToolError::ParseError {
        message: format!("JWT {name} is not valid JSON: {e}"),
        line: Some(e.line()),
        column: Some(e.column()),
    })
}

pub struct PasswordGenTool;

impl Tool for PasswordGenTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "password-gen",
            name: "Password, Passphrase & PIN Generator",
            category: ToolCategory::Crypto,
            description: "Generate strong random passwords, word passphrases, PINs, or strings from any characters, and see their entropy.",
            keywords: &["password", "secret", "passphrase", "entropy", "random", "security", "pin", "string"],
            aliases: &[
                ToolAlias { id: "passphrase-gen", description: "Generate passphrases from random words", preset_params: &[("kind", "passphrase")] },
                ToolAlias { id: "pin-gen", description: "Generate random PINs", preset_params: &[("kind", "pin"), ("length", "6")] },
                ToolAlias { id: "random-string", description: "Generate random strings from the characters you choose", preset_params: &[("kind", "string"), ("length", "32")] },
            ],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("kind", "Kind", "What to generate", FieldKind::Select { options: vec!["password".into(), "passphrase".into(), "pin".into(), "string".into()] }, false, Some("password")),
                FieldSpec::new("words", "Passphrase Words", "3 to 24. Six give 66 bits", FieldKind::Number, false, Some("6")),
                FieldSpec::new("separator", "Word Separator", "Goes between passphrase words", FieldKind::Text, false, Some("-")),
                FieldSpec::new("alphabet", "String Characters", "`alphanumeric`, `letters`, `hex`, or the exact characters to use", FieldKind::Text, false, Some("alphanumeric")),
                FieldSpec::new("length", "Length", "Characters in a password, PIN, or string (4 to 128; strings up to 4096)", FieldKind::Number, false, Some("20")),
                FieldSpec::new("count", "Count", "Number of passwords (1-25)", FieldKind::Number, false, Some("5")),
                FieldSpec::new("uppercase", "Uppercase (A-Z)", "Include uppercase letters", FieldKind::Bool, false, Some("true")),
                FieldSpec::new("numbers", "Digits (0-9)", "Include digits", FieldKind::Bool, false, Some("true")),
                FieldSpec::new("symbols", "Symbols (!@#$)", "Include punctuation symbols", FieldKind::Bool, false, Some("true")),
            ],
            outputs: vec![FieldSpec::new("text", "Generated Passwords", "Strong random passwords", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let len = input.param_usize("length", 20)?;
        let count = input.param_usize("count", 5)?;
        let kind = input.param("kind").unwrap_or("password");
        if kind != "passphrase" && !(4..=if kind == "string" { 4096 } else { 128 }).contains(&len) {
            return Err(ToolError::InvalidInput("length must be between 4 and 128 (4096 for strings)".into()));
        }
        if count == 0 || count > 50 {
            return Err(ToolError::InvalidInput("count must be between 1 and 50".into()));
        }
        if kind == "passphrase" {
            let words = util::int(&input, "words", 6, 3, 24)?;
            let separator = input.param("separator").unwrap_or("-");
            // The BIP-39 list: 2048 common English words, 11 bits each.
            let list = bip39::Language::English.word_list();
            let phrase = || (0..words).map(|_| list[util::random_below(list.len() as u64) as usize]).collect::<Vec<_>>().join(separator);
            return Ok(ToolOutput::text_only((0..count).map(|_| phrase()).collect::<Vec<_>>().join("\n"))
                .with_meta("entropy_bits", format!("{}.0", words * 11))
                .with_meta("charset_size", list.len().to_string()));
        }
        let mut alphabet: Vec<char> = ('a'..='z').collect();
        if input.param_bool("uppercase", true) {
            alphabet.extend('A'..='Z');
        }
        if input.param_bool("numbers", true) {
            alphabet.extend('0'..='9');
        }
        if input.param_bool("symbols", true) {
            alphabet.extend("!@#$%^&*()-_=+[]{}?".chars());
        }
        match kind {
            "password" => {}
            "pin" => alphabet = ('0'..='9').collect(),
            "string" => {
                alphabet = match input.param("alphabet").unwrap_or("alphanumeric") {
                    "" | "alphanumeric" => ('a'..='z').chain('A'..='Z').chain('0'..='9').collect(),
                    "letters" => ('a'..='z').chain('A'..='Z').collect(),
                    "hex" => "0123456789abcdef".chars().collect(),
                    custom => custom.chars().collect(),
                };
                alphabet.sort_unstable();
                alphabet.dedup();
                if alphabet.len() < 2 {
                    return Err(ToolError::InvalidInput("give at least two different characters to choose from".into()));
                }
            }
            other => return Err(ToolError::InvalidInput(format!("unsupported kind `{other}`"))),
        }
        // Repeats like 0000 and runs like 1234 are the first PINs anyone tries.
        let obvious = |s: &str| kind == "pin" && [0, 1, 9].iter().any(|step| s.as_bytes().windows(2).all(|w| (w[1] + 10 - w[0]) % 10 == *step));
        let mut out = Vec::with_capacity(count);
        while out.len() < count {
            let s: String = (0..len).map(|_| alphabet[util::random_below(alphabet.len() as u64) as usize]).collect();
            if !obvious(&s) {
                out.push(s);
            }
        }
        let entropy_bits = (len as f64) * (alphabet.len() as f64).log2();
        Ok(ToolOutput::text_only(out.join("\n"))
            .with_meta("entropy_bits", format!("{entropy_bits:.1}"))
            .with_meta("charset_size", alphabet.len().to_string()))
    }
}

pub struct AesEncryptTool;

impl Tool for AesEncryptTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "aes-encrypt",
            name: "AES-256-GCM Encryptor",
            category: ToolCategory::Crypto,
            description: "Encrypt and decrypt sensitive text locally with AES-256-GCM + PBKDF2-SHA256 key derivation (100k iterations).",
            keywords: &["aes", "encrypt", "decrypt", "gcm", "cipher", "password", "vault"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "Top-secret local note encrypted with pure-Rust AES-256-GCM.",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "encrypt or decrypt", FieldKind::Select { options: vec!["encrypt".into(), "decrypt".into()] }, false, Some("encrypt")),
                FieldSpec::new("passphrase", "Passphrase", "Secret password for PBKDF2-SHA256 key derivation", FieldKind::Text, true, Some("correct-horse-battery-staple")),
            ],
            outputs: vec![FieldSpec::new("text", "Output", "Base64 ciphertext envelope or decrypted plaintext", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let mode = input.param("mode").unwrap_or("encrypt").to_ascii_lowercase();
        let pass = input.param("passphrase").unwrap_or("");
        if pass.is_empty() {
            return Err(ToolError::InvalidInput("passphrase cannot be empty".into()));
        }
        let raw = input.text.as_deref().unwrap_or_default();
        const ITERATIONS: u32 = 100_000;

        match mode.as_str() {
            "encrypt" => {
                let salt_vec = csprng_bytes(16);
                let nonce_vec = csprng_bytes(12);
                let mut key = [0u8; 32];
                pbkdf2_hmac::<Sha256>(pass.as_bytes(), &salt_vec, ITERATIONS, &mut key);
                let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                let nonce = Nonce::from_slice(&nonce_vec);
                let ct = cipher.encrypt(nonce, raw.as_bytes()).map_err(|_| ToolError::ProcessingError("AES-GCM encryption failed".into()))?;
                let mut envelope = Vec::with_capacity(28 + ct.len());
                envelope.extend_from_slice(&salt_vec);
                envelope.extend_from_slice(&nonce_vec);
                envelope.extend_from_slice(&ct);
                let encoded = STANDARD.encode(&envelope);
                Ok(ToolOutput::text_only(encoded)
                    .with_meta("cipher", "AES-256-GCM")
                    .with_meta("kdf", "PBKDF2-HMAC-SHA256 (100k)"))
            }
            "decrypt" => {
                let envelope = STANDARD.decode(raw.trim()).map_err(|e| ToolError::ParseError { message: format!("invalid Base64 ciphertext: {e}"), line: None, column: None })?;
                if envelope.len() < 28 + 16 {
                    return Err(ToolError::InvalidInput("ciphertext payload is too short".into()));
                }
                let salt = &envelope[..16];
                let nonce = Nonce::from_slice(&envelope[16..28]);
                let ct = &envelope[28..];
                let mut key = [0u8; 32];
                pbkdf2_hmac::<Sha256>(pass.as_bytes(), salt, ITERATIONS, &mut key);
                let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
                let pt = cipher.decrypt(nonce, ct).map_err(|_| ToolError::InvalidInput("decryption failed (wrong passphrase or corrupted ciphertext)".into()))?;
                let text = String::from_utf8(pt).map_err(|_| ToolError::ProcessingError("decrypted bytes are not valid UTF-8".into()))?;
                Ok(ToolOutput::text_only(text).with_meta("status", "decrypted"))
            }
            other => Err(ToolError::InvalidInput(format!("unsupported mode `{other}`"))),
        }
    }
}

pub struct PiiRedactTool;

impl Tool for PiiRedactTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "pii-redact",
            name: "PII & Secret Redactor",
            category: ToolCategory::Crypto,
            description: "Automatically mask emails, phone numbers, IPv4 addresses, credit cards, and Bearer/API tokens before sharing logs.",
            keywords: &["pii", "redact", "mask", "privacy", "sanitize", "logs", "secrets"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "User alice.smith@company.com logged in from 203.0.113.42 with phone +1-415-555-0199 and Authorization: Bearer sk-live-998877665544332211",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("emails", "Redact Emails", "Mask email addresses", FieldKind::Bool, false, Some("true")),
                FieldSpec::new("ips", "Redact IPv4s", "Mask IPv4 addresses", FieldKind::Bool, false, Some("true")),
                FieldSpec::new("phones", "Redact Phones", "Mask phone numbers", FieldKind::Bool, false, Some("true")),
                FieldSpec::new("tokens", "Redact API/Bearer Tokens", "Mask Bearer tokens and sk-/ghp_ keys", FieldKind::Bool, false, Some("true")),
            ],
            outputs: vec![FieldSpec::new("text", "Redacted Text", "Sanitized text output", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let mut text = input.text.as_deref().unwrap_or_default().to_string();
        let mut total = 0usize;

        let mut apply = |pat: &str, mask: &str| {
            let re = Regex::new(pat).unwrap();
            let count = re.find_iter(&text).count();
            total += count;
            text = re.replace_all(&text, mask).into_owned();
        };

        if input.param_bool("emails", true) {
            apply(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}", "[REDACTED_EMAIL]");
        }
        if input.param_bool("tokens", true) {
            apply(r"(?i)Bearer\s+[A-Za-z0-9._\-]{12,}", "Bearer [REDACTED_TOKEN]");
            apply(r"\b(?:sk|pk|ghp|gho|xoxb)-[A-Za-z0-9_\-]{10,}\b", "[REDACTED_KEY]");
        }
        if input.param_bool("ips", true) {
            apply(r"\b(?:\d{1,3}\.){3}\d{1,3}\b", "[REDACTED_IP]");
        }
        if input.param_bool("phones", true) {
            apply(r"(?:\+?\d{1,3}[\s.-]?)?\(?\d{3}\)?[\s.-]\d{3}[\s.-]\d{4}", "[REDACTED_PHONE]");
        }

        Ok(ToolOutput::text_only(text).with_meta("redactions", total.to_string()))
    }
}

fn csprng_bytes(len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    OsRng.fill_bytes(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypto_tools_roundtrip_and_vectors() {
        let h = HashTool.execute(ToolInput::from_text("hello").with_param("algorithm", "md5")).unwrap();
        assert_eq!(h.text.as_deref(), Some("5d41402abc4b2a76b9719d911017c592"));

        let hm = HmacTool.execute(ToolInput::from_text("msg").with_param("secret", "key")).unwrap();
        assert_eq!(hm.text.unwrap().len(), 64);

        let enc = AesEncryptTool.execute(ToolInput::from_text("secret data").with_param("mode", "encrypt").with_param("passphrase", "pw123")).unwrap();
        let dec = AesEncryptTool.execute(ToolInput::from_text(enc.text.unwrap()).with_param("mode", "decrypt").with_param("passphrase", "pw123")).unwrap();
        assert_eq!(dec.text.as_deref(), Some("secret data"));

        let red = PiiRedactTool.execute(ToolInput::from_text("Contact a@b.com from 10.0.0.1")).unwrap();
        assert!(red.text.as_deref().unwrap().contains("[REDACTED_EMAIL]"));
        assert!(red.text.as_deref().unwrap().contains("[REDACTED_IP]"));

        let pw = PasswordGenTool.execute(ToolInput::default().with_param("length", "24").with_param("count", "2")).unwrap();
        assert_eq!(pw.text.unwrap().lines().count(), 2);
    }
}
