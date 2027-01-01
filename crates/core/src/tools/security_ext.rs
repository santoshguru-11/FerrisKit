use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;
use ed25519_dalek::SigningKey;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use uuid::Uuid;
use x509_parser::extensions::ParsedExtension;
use x509_parser::pem::parse_x509_pem;
use x509_parser::prelude::{FromDer, X509Certificate};

const SAMPLE_X509_PEM: &str = "-----BEGIN CERTIFICATE-----\n\
MIIBsjCCAWSgAwIBAgIUFnLNzXAtumnnoLH2h/ox2xbjsFowBQYDK2VwMDsxGDAW\n\
BgNVBAMMD2ZlcnJpc2tpdC5sb2NhbDESMBAGA1UECgwJRmVycmlzS2l0MQswCQYD\n\
VQQGEwJVUzAeFw0yNzAxMDEwNjAzMjdaFw0zNjEyMjkwNjAzMjdaMDsxGDAWBgNV\n\
BAMMD2ZlcnJpc2tpdC5sb2NhbDESMBAGA1UECgwJRmVycmlzS2l0MQswCQYDVQQG\n\
EwJVUzAqMAUGAytlcAMhAEX/NGc1m9MzPKsy4DDXZwqD0Q1Nz4GHVEaOw+t+crSa\n\
o3oweDAdBgNVHQ4EFgQUd9L/B2fE0pH5G5ZVwlRAmaRRu5owHwYDVR0jBBgwFoAU\n\
d9L/B2fE0pH5G5ZVwlRAmaRRu5owDwYDVR0TAQH/BAUwAwEB/zAlBgNVHREEHjAc\n\
gg9mZXJyaXNraXQubG9jYWyCCWxvY2FsaG9zdDAFBgMrZXADQQA6WbKgXS0CdvYK\n\
7EbQSsEbp4e5n9chuAwu+FX/QabY7W/j/216QZOgQpfR5brR0MhR/86N5VAeob+u\n\
altPdeIA\n\
-----END CERTIFICATE-----";

pub struct TotpGenTool;

impl Tool for TotpGenTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "totp-gen",
            name: "TOTP 2FA Code Generator",
            category: ToolCategory::Crypto,
            description: "Generate RFC 6238 TOTP 2FA codes (SHA-1/256/512, 6 or 8 digits) offline from Base32 secrets or `otpauth://` URIs.",
            keywords: &["totp", "2fa", "otp", "mfa", "authenticator", "base32", "rfc6238"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "JBSWY3DPEHPK3PXP",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("algorithm", "Algorithm", "HMAC digest algorithm", FieldKind::Select { options: vec!["SHA1".into(), "SHA256".into(), "SHA512".into()] }, false, Some("SHA1")),
                FieldSpec::new("digits", "Digits", "Code length (6 or 8)", FieldKind::Select { options: vec!["6".into(), "8".into()] }, false, Some("6")),
                FieldSpec::new("period", "Period (seconds)", "Time step window (default 30s)", FieldKind::Number, false, Some("30")),
                FieldSpec::new("timestamp", "Unix Timestamp Override (optional)", "Leave blank to use current UTC time", FieldKind::Number, false, None),
            ],
            outputs: vec![FieldSpec::new("html", "TOTP Code", "Current, previous, and next 2FA codes", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw_in = input.text.as_deref().unwrap_or_default().trim();
        if raw_in.is_empty() {
            return Err(ToolError::InvalidInput("enter a Base32 TOTP secret or `otpauth://` URI".into()));
        }

        let mut secret_b32 = raw_in.to_string();
        let mut algo = input.param("algorithm").unwrap_or("SHA1").to_ascii_uppercase();
        let mut digits = input.param_usize("digits", 6)?;
        let mut period = input.param_usize("period", 30)? as u64;

        // Parse otpauth://totp/... URI parameters if provided.
        if let Some(q_idx) = raw_in.find('?') {
            if raw_in.to_ascii_lowercase().starts_with("otpauth://") {
                for pair in raw_in[q_idx + 1..].split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        match k.to_ascii_lowercase().as_str() {
                            "secret" => secret_b32 = v.to_string(),
                            "algorithm" => algo = v.to_ascii_uppercase(),
                            "digits" => if let Ok(d) = v.parse::<usize>() { digits = d; },
                            "period" => if let Ok(p) = v.parse::<u64>() { period = p; },
                            _ => {}
                        }
                    }
                }
            }
        }

        if !matches!(digits, 6 | 7 | 8) {
            return Err(ToolError::InvalidInput("digits must be 6, 7, or 8".into()));
        }
        if period == 0 || period > 3600 {
            return Err(ToolError::InvalidInput("period must be between 1 and 3600 seconds".into()));
        }

        let key = decode_base32(&secret_b32)?;
        if key.is_empty() {
            return Err(ToolError::InvalidInput("decoded TOTP secret is empty".into()));
        }

        let now_secs: u64 = match input.param("timestamp").map(str::trim).filter(|s| !s.is_empty()) {
            Some(ts) => ts.parse::<u64>().map_err(|_| ToolError::InvalidInput(format!("invalid timestamp `{ts}`")))?,
            None => current_unix_secs(),
        };

        let step = now_secs / period;
        let remaining = period - (now_secs % period);
        let cur_code = compute_hotp(&key, step, &algo, digits)?;
        let prev_code = compute_hotp(&key, step.saturating_sub(1), &algo, digits)?;
        let next_code = compute_hotp(&key, step.saturating_add(1), &algo, digits)?;

        let spaced = if cur_code.len() == 6 {
            format!("{} {}", &cur_code[..3], &cur_code[3..])
        } else if cur_code.len() == 8 {
            format!("{} {}", &cur_code[..4], &cur_code[4..])
        } else {
            cur_code.clone()
        };

        let clean_b32: String = secret_b32.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
        let uri = format!("otpauth://totp/FerrisKit:user?secret={clean_b32}&issuer=FerrisKit&algorithm={algo}&digits={digits}&period={period}");
        let text = format!(
            "Current Code : {cur_code}\nExpires In   : {remaining}s (step {step}, epoch {now_secs})\nPrevious     : {prev_code}\nNext         : {next_code}\nAlgorithm    : HMAC-{algo} ({digits} digits / {period}s)\nURI          : {uri}"
        );
        let html = format!(
            "<div style=\"display:flex;flex-direction:column;gap:10px;\">\
             <div style=\"padding:20px;border-radius:12px;background:#1A1917;color:#F7F6F2;text-align:center;\">\
               <div style=\"font-size:12px;color:#a8a29e;text-transform:uppercase;letter-spacing:0.08em;\">Current TOTP Code ({algo})</div>\
               <div style=\"font-family:monospace;font-size:34px;font-weight:800;letter-spacing:0.15em;color:#fb923c;margin-top:4px;\">{spaced}</div>\
               <div style=\"font-size:12px;color:#a8a29e;margin-top:6px;\">Valid for ~{remaining}s · click Refresh to update</div>\
             </div>\
             <div style=\"display:grid;grid-template-columns:1fr 1fr;gap:8px;font-family:monospace;font-size:12px;\">\
               <div style=\"padding:8px 10px;border:1px solid #d6d3d1;border-radius:8px;\">Prev: <strong>{prev_code}</strong></div>\
               <div style=\"padding:8px 10px;border:1px solid #d6d3d1;border-radius:8px;\">Next: <strong>{next_code}</strong></div>\
             </div></div>"
        );

        Ok(ToolOutput::text_only(text)
            .with_html(html)
            .with_meta("code", cur_code)
            .with_meta("remaining_sec", remaining.to_string())
            .with_meta("algorithm", algo))
    }
}

fn current_unix_secs() -> u64 {
    Uuid::now_v7()
        .get_timestamp()
        .map(|ts| ts.to_unix().0)
        .unwrap_or(0)
}

fn decode_base32(input: &str) -> Result<Vec<u8>, ToolError> {
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;
    let mut out = Vec::new();
    for ch in input.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '=' {
            continue;
        }
        let val: u32 = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u32) - ('A' as u32),
            '2'..='7' => (ch as u32) - ('2' as u32) + 26,
            other => {
                return Err(ToolError::ParseError {
                    message: format!("invalid Base32 character `{other}` (allowed: A-Z, 2-7)"),
                    line: None,
                    column: None,
                })
            }
        };
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn compute_hotp(key: &[u8], counter: u64, algo: &str, digits: usize) -> Result<String, ToolError> {
    let msg = counter.to_be_bytes();
    let digest: Vec<u8> = match algo {
        "SHA1" | "SHA-1" => {
            let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            mac.update(&msg);
            mac.finalize().into_bytes().to_vec()
        }
        "SHA256" | "SHA-256" => {
            let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            mac.update(&msg);
            mac.finalize().into_bytes().to_vec()
        }
        "SHA512" | "SHA-512" => {
            let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(key).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
            mac.update(&msg);
            mac.finalize().into_bytes().to_vec()
        }
        other => return Err(ToolError::UnsupportedFormat(format!("unsupported TOTP algorithm `{other}`"))),
    };
    let offset = (digest[digest.len() - 1] & 0x0F) as usize;
    let bin_code = ((digest[offset] as u32 & 0x7F) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    let modulo = 10u32.pow(digits as u32);
    Ok(format!("{:0width$}", bin_code % modulo, width = digits))
}

pub struct Ed25519KeygenTool;

impl Tool for Ed25519KeygenTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "ed25519-keygen",
            name: "Ed25519 / SSH Keypair Generator",
            category: ToolCategory::Crypto,
            description: "Generate cryptographically strong Ed25519 SSH (`id_ed25519` / `id_ed25519.pub`) and PKCS#8 PEM keypairs locally with SHA-256 fingerprint.",
            keywords: &["ed25519", "ssh", "keygen", "keypair", "pem", "openssh", "public", "private"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("comment", "SSH Key Comment", "Usually your email or host label", FieldKind::Text, false, Some("user@ferriskit.local")),
                FieldSpec::new("format", "Key Output Format", "OpenSSH (`id_ed25519`), PKCS#8 PEM, or Both", FieldKind::Select { options: vec!["both".into(), "openssh".into(), "pkcs8".into()] }, false, Some("both")),
            ],
            outputs: vec![FieldSpec::new("text", "Generated Keypair", "Public key, fingerprint, and private key", FieldKind::Code { language: "text".into() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let comment = input.param("comment").unwrap_or("user@ferriskit.local").trim();
        let format = input.param("format").unwrap_or("both").to_ascii_lowercase();

        let seed = csprng_32();
        let signing = SigningKey::from_bytes(&seed);
        let verifying = signing.verifying_key();
        let pub_bytes = verifying.to_bytes();

        // OpenSSH public key wire format: string "ssh-ed25519" + string pubkey(32)
        let mut pub_blob = Vec::with_capacity(51);
        push_ssh_str(&mut pub_blob, b"ssh-ed25519");
        push_ssh_str(&mut pub_blob, &pub_bytes);

        let ssh_pub = if comment.is_empty() {
            format!("ssh-ed25519 {}", STANDARD.encode(&pub_blob))
        } else {
            format!("ssh-ed25519 {} {comment}", STANDARD.encode(&pub_blob))
        };
        let fp = format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(&pub_blob)));
        let ssh_priv = encode_openssh_ed25519_private(&seed, &pub_bytes, &pub_blob, comment);

        // RFC 8410 PKCS#8 / SPKI DER prefixes for Ed25519 (OID 1.3.101.112)
        let mut spki_der = vec![0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];
        spki_der.extend_from_slice(&pub_bytes);
        let pkcs8_pub = wrap_pem("PUBLIC KEY", &spki_der);

        let mut pkcs8_der = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
        ];
        pkcs8_der.extend_from_slice(&seed);
        let pkcs8_priv = wrap_pem("PRIVATE KEY", &pkcs8_der);

        let text = match format.as_str() {
            "openssh" => format!(
                "Fingerprint: {fp}\n\n# OpenSSH Public Key (id_ed25519.pub)\n{ssh_pub}\n\n# OpenSSH Private Key (id_ed25519)\n{ssh_priv}"
            ),
            "pkcs8" => format!(
                "Fingerprint: {fp}\n\n# PKCS#8 Public Key\n{pkcs8_pub}\n\n# PKCS#8 Private Key\n{pkcs8_priv}"
            ),
            _ => format!(
                "Fingerprint: {fp}\n\n# OpenSSH Public Key (id_ed25519.pub)\n{ssh_pub}\n\n# OpenSSH Private Key (id_ed25519)\n{ssh_priv}\n\n# PKCS#8 Public Key\n{pkcs8_pub}\n\n# PKCS#8 Private Key\n{pkcs8_priv}"
            ),
        };

        Ok(ToolOutput::text_only(text)
            .with_meta("algorithm", "Ed25519")
            .with_meta("fingerprint", fp)
            .with_file(FilePayload {
                name: "id_ed25519.pub".into(),
                mime: "text/plain".into(),
                bytes: format!("{ssh_pub}\n").into_bytes(),
            })
            .with_file(FilePayload {
                name: "id_ed25519".into(),
                mime: "text/plain".into(),
                bytes: format!("{ssh_priv}\n").into_bytes(),
            }))
    }
}

fn push_ssh_str(buf: &mut Vec<u8>, data: &[u8]) {
    buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
    buf.extend_from_slice(data);
}

fn encode_openssh_ed25519_private(seed: &[u8; 32], pubkey: &[u8; 32], pub_blob: &[u8], comment: &str) -> String {
    let check_bytes = csprng_32();
    let checkint = u32::from_be_bytes([check_bytes[0], check_bytes[1], check_bytes[2], check_bytes[3]]);

    let mut priv_section = Vec::new();
    priv_section.extend_from_slice(&checkint.to_be_bytes());
    priv_section.extend_from_slice(&checkint.to_be_bytes());
    push_ssh_str(&mut priv_section, b"ssh-ed25519");
    push_ssh_str(&mut priv_section, pubkey);
    let mut priv_and_pub = [0u8; 64];
    priv_and_pub[..32].copy_from_slice(seed);
    priv_and_pub[32..].copy_from_slice(pubkey);
    push_ssh_str(&mut priv_section, &priv_and_pub);
    push_ssh_str(&mut priv_section, comment.as_bytes());
    let mut pad = 1u8;
    while priv_section.len() % 8 != 0 {
        priv_section.push(pad);
        pad = pad.wrapping_add(1);
    }

    let mut raw = Vec::new();
    raw.extend_from_slice(b"openssh-key-v1\0");
    push_ssh_str(&mut raw, b"none"); // ciphername
    push_ssh_str(&mut raw, b"none"); // kdfname
    push_ssh_str(&mut raw, b"");     // kdfoptions
    raw.extend_from_slice(&1u32.to_be_bytes()); // number of keys
    push_ssh_str(&mut raw, pub_blob);
    push_ssh_str(&mut raw, &priv_section);
    wrap_pem("OPENSSH PRIVATE KEY", &raw)
}

fn wrap_pem(label: &str, der: &[u8]) -> String {
    let b64 = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(70) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----"));
    out
}

fn csprng_32() -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    out[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    out
}

pub struct X509DecodeTool;

impl Tool for X509DecodeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "x509-decode",
            name: "X.509 PEM Certificate Decoder",
            category: ToolCategory::Crypto,
            description: "Decode X.509 PEM/DER TLS certificates locally to inspect Subject, Issuer, Validity, SANs, Public Key, and SHA-256/SHA-1 fingerprints.",
            keywords: &["x509", "pem", "certificate", "ssl", "tls", "crt", "san", "asn1"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: SAMPLE_X509_PEM,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "Optional .pem/.crt/.der File", "Upload a certificate file or paste PEM text", FieldKind::File { accept: vec![".pem".into(), ".crt".into(), ".cer".into(), ".der".into()] }, false, None)],
            outputs: vec![FieldSpec::new("text", "Decoded Certificate", "Parsed X.509 fields and fingerprints", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let der_bytes: Vec<u8> = if let Some(file) = input.files.first() {
            if file.bytes.starts_with(b"-----BEGIN") {
                let (_, pem) = parse_x509_pem(&file.bytes)
                    .map_err(|e| ToolError::ParseError { message: format!("invalid PEM certificate: {e}"), line: None, column: None })?;
                pem.contents
            } else {
                file.bytes.clone()
            }
        } else {
            let raw = input.text.as_deref().unwrap_or_default().trim();
            if raw.is_empty() {
                return Err(ToolError::InvalidInput("paste an X.509 PEM certificate or upload a .pem/.crt/.der file".into()));
            }
            if raw.contains("-----BEGIN") {
                let (_, pem) = parse_x509_pem(raw.as_bytes())
                    .map_err(|e| ToolError::ParseError { message: format!("invalid PEM certificate: {e}"), line: None, column: None })?;
                pem.contents
            } else {
                let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
                STANDARD.decode(&compact).map_err(|e| ToolError::ParseError { message: format!("invalid Base64 DER certificate: {e}"), line: None, column: None })?
            }
        };

        let (_, cert) = X509Certificate::from_der(&der_bytes)
            .map_err(|e| ToolError::ParseError { message: format!("invalid X.509 DER certificate: {e}"), line: None, column: None })?;

        let sha256_fp = format_colon_hex(&Sha256::digest(&der_bytes));
        let sha1_fp = format_colon_hex(&Sha1::digest(&der_bytes));

        let mut sans = Vec::new();
        let mut is_ca = false;
        for ext in cert.extensions() {
            match ext.parsed_extension() {
                ParsedExtension::SubjectAlternativeName(san) => {
                    for name in &san.general_names {
                        sans.push(format!("{name:?}"));
                    }
                }
                ParsedExtension::BasicConstraints(bc) => {
                    is_ca = bc.ca;
                }
                _ => {}
            }
        }

        let spki = cert.public_key();
        let key_alg = spki.algorithm.algorithm.to_id_string();
        let key_bits = spki.subject_public_key.data.len() * 8;
        let version = cert.version().0 + 1;
        let serial = cert.raw_serial_as_string();
        let not_before = cert.validity().not_before.to_rfc2822().unwrap_or_else(|_| format!("{}", cert.validity().not_before));
        let not_after = cert.validity().not_after.to_rfc2822().unwrap_or_else(|_| format!("{}", cert.validity().not_after));

        let report = format!(
            "Version      : v{version}\n\
             Serial       : {serial}\n\
             Subject      : {}\n\
             Issuer       : {}\n\
             Not Before   : {not_before}\n\
             Not After    : {not_after}\n\
             Is CA        : {is_ca}\n\
             Sig Alg OID  : {}\n\
             PubKey OID   : {key_alg} ({key_bits} bits raw)\n\
             SANs         : {}\n\
             SHA-256 FP   : {sha256_fp}\n\
             SHA-1 FP     : {sha1_fp}",
            cert.subject(),
            cert.issuer(),
            cert.signature_algorithm.algorithm.to_id_string(),
            if sans.is_empty() { "none".into() } else { sans.join(", ") }
        );

        Ok(ToolOutput::text_only(report)
            .with_meta("version", format!("v{version}"))
            .with_meta("is_ca", is_ca.to_string())
            .with_meta("san_count", sans.len().to_string())
            .with_meta("der_bytes", der_bytes.len().to_string()))
    }
}

fn format_colon_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_matches_rfc6238_sha1_vector() {
        // RFC 6238 test secret "12345678901234567890" -> Base32 "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        // At timestamp 59 (step 1), 8-digit SHA-1 TOTP must be "94287082".
        let out = TotpGenTool
            .execute(
                ToolInput::from_text("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ")
                    .with_param("algorithm", "SHA1")
                    .with_param("digits", "8")
                    .with_param("period", "30")
                    .with_param("timestamp", "59"),
            )
            .unwrap();
        assert_eq!(out.metadata.get("code").map(String::as_str), Some("94287082"));
    }

    #[test]
    fn ed25519_keygen_emits_openssh_and_pkcs8() {
        let out = Ed25519KeygenTool
            .execute(ToolInput::default().with_param("comment", "dev@test").with_param("format", "both"))
            .unwrap();
        let txt = out.text.unwrap();
        assert!(txt.contains("ssh-ed25519 "));
        assert!(txt.contains("BEGIN OPENSSH PRIVATE KEY"));
        assert!(txt.contains("BEGIN PRIVATE KEY"));
        assert!(out.metadata.get("fingerprint").unwrap().starts_with("SHA256:"));
        assert_eq!(out.files.len(), 2);
    }

    #[test]
    fn x509_decode_parses_sample_pem_and_rejects_bad() {
        let out = X509DecodeTool.execute(ToolInput::from_text(SAMPLE_X509_PEM)).unwrap();
        let txt = out.text.unwrap();
        assert!(txt.contains("ferriskit.local"));
        assert_eq!(out.metadata.get("version").map(String::as_str), Some("v3"));
        assert_eq!(out.metadata.get("san_count").map(String::as_str), Some("2"));
        assert!(X509DecodeTool.execute(ToolInput::from_text("not a cert")).is_err());
    }
}
