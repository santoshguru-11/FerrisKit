//! Token, password hashing, key, certificate request, and file encryption tools.
use super::pdf_util::stem;
use super::util::*;
use crate::tool::{FilePayload, ToolError, ToolInput, ToolOutput};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use rsa::pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use rsa::RsaPrivateKey;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::str::FromStr;
use x509_cert::builder::{Builder, RequestBuilder};
use x509_cert::der::asn1::Ia5String;
use x509_cert::der::{pem, Encode};
use x509_cert::ext::pkix::{name::GeneralName, SubjectAltName};
use x509_parser::prelude::FromDer;

tool! {
    JwtEncodeTool, Crypto, "jwt-encode", "JWT Generator",
    "Create and sign JSON Web Tokens with HS256, HS384, HS512, or RS256. For testing: keep production secrets in your server.",
    keywords: ["jwt", "token", "sign", "hs256", "rs256", "bearer", "auth"],
    aliases: [("jwt-sign", "Create a signed JSON Web Token", [])],
    sample: "{\n  \"sub\": \"user-42\",\n  \"role\": \"admin\"\n}",
    inputs: [
        choice("algorithm", "Algorithm", "HS uses a shared secret, RS256 an RSA private key", &["HS256", "HS384", "HS512", "RS256"]),
        area("secret", "Secret or Private Key", "Shared secret, or a PEM private key for RS256", Some("replace-this-with-a-long-random-secret")),
        number("expires_in", "Expires In (seconds)", "Adds `iat` and `exp` claims. Blank adds neither", Some("3600")),
        text_field("kid", "Key ID", "Optional `kid` header", None),
    ],
    output: MultilineText "Signed Token",
    run: jwt_encode,
}

fn rsa_private(pem: &str) -> Result<RsaPrivateKey, ToolError> {
    RsaPrivateKey::from_pkcs8_pem(pem).or_else(|_| RsaPrivateKey::from_pkcs1_pem(pem)).map_err(|_| err("this is not an unencrypted RSA private key in PEM format"))
}

fn jwt_encode(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut claims: Map<String, Value> = serde_json::from_str(text(input)?).map_err(|e| err(format!("the claims must be a JSON object: {e}")))?;
    if !param(input, "expires_in").is_empty() {
        let now = jiff::Timestamp::now().as_second();
        claims.insert("iat".into(), json!(now));
        claims.insert("exp".into(), json!(now + int(input, "expires_in", 3600, 1, 10_000_000_000)?));
    }
    let algorithm = pick(input, "algorithm", "HS256");
    let mut header = json!({ "alg": algorithm, "typ": "JWT" });
    if !param(input, "kid").is_empty() {
        header["kid"] = json!(param(input, "kid"));
    }
    let signed = format!("{}.{}", URL_SAFE_NO_PAD.encode(header.to_string()), URL_SAFE_NO_PAD.encode(Value::Object(claims).to_string()));
    // Not trimmed: spaces may be part of a secret.
    let secret = input.param("secret").filter(|s| !s.is_empty()).ok_or_else(|| err("enter a secret or a private key"))?;
    macro_rules! hmac_sign {
        ($hash:ty) => {{
            let mut mac = <Hmac<$hash> as Mac>::new_from_slice(secret.as_bytes()).map_err(failed)?;
            mac.update(signed.as_bytes());
            (mac.finalize().into_bytes().to_vec(), <$hash as Digest>::output_size())
        }};
    }
    let (signature, needed) = match algorithm {
        "HS256" => hmac_sign!(Sha256),
        "HS384" => hmac_sign!(Sha384),
        "HS512" => hmac_sign!(Sha512),
        "RS256" => (rsa::pkcs1v15::SigningKey::<Sha256>::new(rsa_private(secret)?).try_sign(signed.as_bytes()).map_err(failed)?.to_vec(), 0),
        other => return unsupported("algorithm", other),
    };
    let out = ToolOutput::text_only(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))).with_meta("algorithm", algorithm);
    Ok(if secret.len() < needed { out.with_meta("warning", format!("the secret is short; {algorithm} needs at least {needed} bytes")) } else { out })
}

tool! {
    PasswordHashTool, Crypto, "password-hash", "Argon2 & bcrypt Password Hasher",
    "Hash a password for storage with Argon2id or bcrypt and a random salt, or check a password against an existing hash.",
    keywords: ["argon2", "bcrypt", "password", "hash", "salt", "verify", "argon2id"],
    aliases: [
        ("argon2", "Hash a password with Argon2id", [("algorithm", "argon2id")]),
        ("bcrypt", "Hash a password with bcrypt", [("algorithm", "bcrypt")]),
    ],
    sample: "correct horse battery staple",
    inputs: [
        choice("mode", "Mode", "`verify` checks the password against the hash below", &["hash", "verify"]),
        choice("algorithm", "Algorithm", "Argon2id is the better choice for new systems", &["argon2id", "bcrypt"]),
        text_field("hash", "Existing Hash", "For `verify`. Starts with `$argon2` or `$2`", None),
        number("cost", "bcrypt Cost", "4 to 16. Each step doubles the time", Some("12")),
        number("memory", "Argon2 Memory (MiB)", "8 to 512", Some("19")),
        number("iterations", "Argon2 Passes", "1 to 20", Some("2")),
    ],
    output: MultilineText "Result",
    run: password_hash,
}

fn password_hash(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let password = input.text.as_deref().map(|t| t.trim_end_matches(['\r', '\n'])).filter(|t| !t.is_empty()).ok_or_else(|| err("enter a password"))?;
    if pick(input, "mode", "hash") == "verify" {
        let hash = param(input, "hash");
        // A hash carries its own cost, so an extreme one is refused rather than run.
        let too_costly = || err("this hash asks for more memory or time than this tool allows");
        let matches = if hash.starts_with("$argon2") {
            let parsed = PasswordHash::new(hash).map_err(|e| err(format!("unreadable Argon2 hash: {e}")))?;
            let params = Params::try_from(&parsed).map_err(|e| err(format!("unreadable Argon2 hash: {e}")))?;
            if params.m_cost() > 1024 * 1024 || u64::from(params.m_cost()) * u64::from(params.t_cost()) > 8 * 1024 * 1024 {
                return Err(too_costly());
            }
            match Argon2::default().verify_password(password.as_bytes(), &parsed) {
                Ok(()) => true,
                Err(argon2::password_hash::Error::Password) => false,
                Err(e) => return Err(err(format!("unreadable Argon2 hash: {e}"))),
            }
        } else if hash.starts_with("$2") {
            if hash.get(4..6).and_then(|c| c.parse::<u32>().ok()).is_some_and(|c| c > 16) {
                return Err(too_costly());
            }
            bcrypt::verify(password, hash).map_err(|e| err(format!("unreadable bcrypt hash: {e}")))?
        } else {
            return Err(err("paste an Argon2 or bcrypt hash to check against"));
        };
        return Ok(ToolOutput::text_only(if matches { "The password matches this hash." } else { "The password does NOT match this hash." }).with_meta("match", matches.to_string()));
    }
    let salt = random_bytes::<16>();
    let out = match pick(input, "algorithm", "argon2id") {
        "argon2id" => {
            let (memory, passes) = (int(input, "memory", 19, 8, 512)? as u32 * 1024, int(input, "iterations", 2, 1, 20)? as u32);
            let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(memory, passes, 1, None).map_err(failed)?);
            argon.hash_password(password.as_bytes(), &SaltString::encode_b64(&salt).map_err(failed)?).map_err(failed)?.to_string()
        }
        "bcrypt" => {
            if password.len() > 72 {
                return Err(err("bcrypt ignores everything after 72 bytes; use a shorter password or Argon2id"));
            }
            bcrypt::hash_with_salt(password, int(input, "cost", 12, 4, 16)? as u32, salt).map_err(failed)?.to_string()
        }
        other => return unsupported("algorithm", other),
    };
    Ok(ToolOutput::text_only(out))
}

tool! {
    PasswordStrengthTool, Crypto, "password-strength", "Password Strength Checker",
    "Estimate how long a password would resist guessing, spotting common words, dates, and keyboard patterns. It never leaves your device.",
    keywords: ["password", "strength", "zxcvbn", "entropy", "crack", "security"],
    aliases: [],
    sample: "Tr0ub4dour&3",
    inputs: [],
    output: MultilineText "Strength",
    run: password_strength,
}

fn password_strength(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let password = input.text.as_deref().map(|t| t.trim_end_matches(['\r', '\n'])).filter(|t| !t.is_empty()).ok_or_else(|| err("enter a password"))?;
    let estimate = zxcvbn::zxcvbn(password, &[]);
    let score = u8::from(estimate.score());
    let times = estimate.crack_times();
    let rating = ["very weak", "weak", "fair", "strong", "very strong"][score as usize];
    let rows = [
        ("Strength", format!("{rating} ({score} of 4)")),
        ("Guesses needed", format!("about 10^{:.1}", estimate.guesses_log10())),
        ("Online, rate limited", times.online_throttling_100_per_hour().to_string()),
        ("Online, no limit", times.online_no_throttling_10_per_second().to_string()),
        ("Stolen, slow hash", times.offline_slow_hashing_1e4_per_second().to_string()),
        ("Stolen, fast hash", times.offline_fast_hashing_1e10_per_second().to_string()),
    ];
    let mut out = report(&rows);
    if let Some(feedback) = estimate.feedback() {
        let advice: Vec<String> = feedback.warning().map(|w| w.to_string()).into_iter().chain(feedback.suggestions().iter().map(|s| s.to_string())).collect();
        out.push_str(&format!("\n\n{}", advice.join("\n")));
    }
    Ok(ToolOutput::text_only(out).with_meta("score", score.to_string()))
}

tool! {
    RsaKeygenTool, Crypto, "rsa-keygen", "RSA Key Pair Generator",
    "Generate an RSA key pair as PEM files, with the public key also in SSH format. Larger keys can take a minute in a browser; for SSH logins, Ed25519 is faster and smaller.",
    keywords: ["rsa", "key", "keypair", "pem", "pkcs8", "pkcs1", "ssh", "public", "private"],
    aliases: [],
    sample: "",
    inputs: [
        choice("bits", "Key Size", "2048 is the minimum today; 3072 or more for long-lived keys", &["2048", "3072", "4096"]),
        choice("format", "Private Key Format", "PKCS#8 (`PRIVATE KEY`) or the older PKCS#1 (`RSA PRIVATE KEY`)", &["pkcs8", "pkcs1"]),
    ],
    output: MultilineText "Key Pair",
    run: rsa_keygen,
}

/// First bytes of a public key's hash, so each key pair gets its own file name.
fn key_tag(spki: &[u8]) -> String {
    hex::encode(&Sha256::digest(spki)[..4])
}

fn text_file(name: String, text: &str) -> FilePayload {
    FilePayload { name, mime: "application/x-pem-file".into(), bytes: text.as_bytes().to_vec() }
}

fn rsa_keygen(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let bits = pick(input, "bits", "2048");
    if !["2048", "3072", "4096"].contains(&bits) {
        return unsupported("key size", bits);
    }
    let pkcs1 = match pick(input, "format", "pkcs8") {
        "pkcs8" => false,
        "pkcs1" => true,
        other => return unsupported("format", other),
    };
    let key = RsaPrivateKey::new(&mut aes_gcm::aead::OsRng, bits.parse().map_err(failed)?).map_err(failed)?;
    let public = key.to_public_key();
    let private_pem = if pkcs1 { key.to_pkcs1_pem(LineEnding::LF).map_err(failed)? } else { key.to_pkcs8_pem(LineEnding::LF).map_err(failed)? };
    let public_pem = public.to_public_key_pem(LineEnding::LF).map_err(failed)?;
    let mut blob = Vec::new();
    // SSH integers are signed, so a leading zero keeps a high first bit positive.
    let integer = |n: &rsa::BigUint| {
        let bytes = n.to_bytes_be();
        if bytes.first().is_some_and(|b| b & 0x80 != 0) { [&[0], bytes.as_slice()].concat() } else { bytes }
    };
    for part in [b"ssh-rsa".to_vec(), integer(public.e()), integer(public.n())] {
        blob.extend((part.len() as u32).to_be_bytes());
        blob.extend(part);
    }
    let fingerprint = format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(&blob)));
    let tag = key_tag(public.to_public_key_der().map_err(failed)?.as_bytes());
    let text = format!("Fingerprint: {fingerprint}\n\n{public_pem}\nssh-rsa {}\n\n{}", STANDARD.encode(&blob), private_pem.as_str());
    Ok(ToolOutput::text_only(text.trim_end())
        .with_meta("bits", bits)
        .with_meta("fingerprint", fingerprint)
        .with_file(text_file(format!("rsa-{tag}-public.pem"), &public_pem))
        .with_file(text_file(format!("rsa-{tag}-private.pem"), &private_pem)))
}

tool! {
    CsrGenTool, Crypto, "csr-gen", "Certificate Signing Request Generator",
    "Create a certificate signing request (CSR) and its private key, ready to send to a certificate authority. Or reuse a key you already have.",
    keywords: ["csr", "certificate", "ssl", "tls", "pkcs10", "san", "https"],
    aliases: [],
    sample: "example.com\nwww.example.com",
    inputs: [
        choice("key_type", "Key Type", "ECDSA P-256 is small and fast; RSA 2048 suits older systems", &["p256", "rsa"]),
        text_field("organization", "Organization", "Optional legal name", None),
        text_field("unit", "Department", "Optional", None),
        text_field("locality", "City", "Optional", None),
        text_field("state", "State or Province", "Optional", None),
        text_field("country", "Country", "Optional two-letter code, such as US", None),
        area("key", "Existing Private Key", "Optional unencrypted PEM key to reuse. Blank creates a new one", None),
    ],
    output: MultilineText "Certificate Request",
    run: csr_gen,
}

fn csr_gen(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let names: Vec<&str> = text(input)?.split([',', '\n']).map(str::trim).filter(|n| !n.is_empty()).collect();
    if names.len() > 100 {
        return Err(err("a request can list at most 100 domains"));
    }
    for name in &names {
        let plain = name.strip_prefix("*.").unwrap_or(name);
        let valid = name.len() <= 253 && plain.split('.').all(|l| (1..=63).contains(&l.len()) && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        if !valid {
            return Err(err(format!("`{name}` is not a domain name; write international domains in their xn-- form")));
        }
    }
    let common = names.first().ok_or_else(|| err("enter at least one domain"))?;
    if common.len() > 64 {
        return Err(err("the first domain becomes the common name, which holds at most 64 characters"));
    }
    let country = param(input, "country").to_uppercase();
    if !country.is_empty() && !(country.len() == 2 && country.bytes().all(|b| b.is_ascii_alphabetic())) {
        return Err(err("the country must be a two-letter code such as US"));
    }
    let fields = [("CN", *common), ("OU", param(input, "unit")), ("O", param(input, "organization")), ("L", param(input, "locality")), ("ST", param(input, "state")), ("C", &country)];
    let escape = |v: &str| v.chars().flat_map(|c| matches!(c, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '#' | '=').then_some('\\').into_iter().chain([c])).collect::<String>();
    let mut subject = Vec::new();
    for (key, value) in fields.iter().filter(|(_, v)| !v.is_empty()) {
        if value.chars().count() > 128 || value.chars().any(char::is_control) {
            return Err(err(format!("`{value}` is too long or contains control characters")));
        }
        subject.push(format!("{key}={}", escape(value)));
    }
    let subject = x509_cert::name::Name::from_str(&subject.join(",")).map_err(|e| err(format!("invalid subject: {e}")))?;
    let alternatives = names.iter().map(|n| Ia5String::new(n).map(GeneralName::DnsName)).collect::<Result<Vec<_>, _>>().map_err(failed)?;
    let existing = param(input, "key");
    macro_rules! build {
        ($signer:expr, $signature:ty) => {{
            let signer = $signer;
            let mut builder = RequestBuilder::new(subject, &signer).map_err(failed)?;
            builder.add_extension(&SubjectAltName(alternatives)).map_err(failed)?;
            builder.build::<$signature>().map_err(failed)?
        }};
    }
    let ec_key = |pem: &str| p256::SecretKey::from_pkcs8_pem(pem).or_else(|_| p256::SecretKey::from_sec1_pem(pem)).ok();
    let (request, key_pem) = match (existing, pick(input, "key_type", "p256")) {
        ("", "p256") => {
            let key = p256::SecretKey::random(&mut aes_gcm::aead::OsRng);
            (build!(p256::ecdsa::SigningKey::from(&key), p256::ecdsa::DerSignature), Some(key.to_pkcs8_pem(LineEnding::LF).map_err(failed)?))
        }
        ("", "rsa") => {
            let key = RsaPrivateKey::new(&mut aes_gcm::aead::OsRng, 2048).map_err(failed)?;
            let pem = key.to_pkcs8_pem(LineEnding::LF).map_err(failed)?;
            (build!(rsa::pkcs1v15::SigningKey::<Sha256>::new(key), rsa::pkcs1v15::Signature), Some(pem))
        }
        ("", other) => return unsupported("key type", other),
        (pem, _) => match ec_key(pem) {
            Some(key) => (build!(p256::ecdsa::SigningKey::from(&key), p256::ecdsa::DerSignature), None),
            None => {
                let key = rsa_private(pem).map_err(|_| err("the existing key must be an unencrypted RSA or P-256 private key in PEM format"))?;
                (build!(rsa::pkcs1v15::SigningKey::<Sha256>::new(key), rsa::pkcs1v15::Signature), None)
            }
        },
    };
    let der = request.to_der().map_err(failed)?;
    let csr = pem::encode_string("CERTIFICATE REQUEST", LineEnding::LF, &der).map_err(failed)?;
    let tag = key_tag(&request.info.public_key.to_der().map_err(failed)?);
    let base = format!("{}-{tag}", common.replace('*', "wildcard"));
    let mut out = ToolOutput::text_only(match &key_pem {
        Some(key) => format!("{csr}\n{}", key.as_str()),
        None => csr.clone(),
    })
    .with_meta("domains", names.len().to_string())
    .with_file(FilePayload { name: format!("{base}.csr"), mime: "application/pkcs10".into(), bytes: csr.into_bytes() });
    if let Some(key) = key_pem {
        out = out.with_file(text_file(format!("{base}.key"), &key));
    }
    Ok(out)
}

tool! {
    PemConvertTool, Crypto, "pem-convert", "PEM & DER Converter",
    "Convert certificates, requests, and keys between PEM text and binary DER. The direction and the type of content are detected.",
    keywords: ["pem", "der", "crt", "cer", "certificate", "key", "convert", "asn1"],
    aliases: [("pem-to-der", "Convert PEM to binary DER", []), ("der-to-pem", "Convert binary DER to PEM", [])],
    sample: "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEARf80ZzWb0zM8qzLgMNdnCoPRDU3PgYdURo7D635ytJo=\n-----END PUBLIC KEY-----",
    inputs: [
        file_field("PEM or DER File", "Or paste PEM or Base64 text", &[".pem", ".crt", ".cer", ".der", ".key", ".csr"], false),
        text_field("label", "PEM Label", "Such as `CERTIFICATE`. Blank detects it", None),
    ],
    output: MultilineText "Result",
    run: pem_convert,
}

/// Works out the PEM label from the structure of a DER document.
fn der_label(der: &[u8]) -> Option<&'static str> {
    use x509_parser::certification_request::X509CertificationRequest as Request;
    use x509_parser::{certificate::X509Certificate, revocation_list::CertificateRevocationList, x509::SubjectPublicKeyInfo};
    use x509_parser::der_parser::{asn1_rs::Tag, parse_der};
    let whole = |rest: &[u8]| rest.is_empty();
    let items = parse_der(der).ok().filter(|(r, _)| whole(r)).and_then(|(_, o)| o.as_sequence().ok().cloned()).unwrap_or_default();
    if X509Certificate::from_der(der).is_ok_and(|(r, _)| whole(r)) {
        Some("CERTIFICATE")
    } else if Request::from_der(der).is_ok_and(|(r, _)| whole(r)) {
        Some("CERTIFICATE REQUEST")
    } else if CertificateRevocationList::from_der(der).is_ok_and(|(r, _)| whole(r)) {
        Some("X509 CRL")
    } else if p256::pkcs8::PrivateKeyInfo::try_from(der).is_ok() {
        Some("PRIVATE KEY")
    } else if matches!(items.as_slice(), [a, b] if a.as_sequence().is_ok() && b.as_slice().is_ok() && b.header.tag() == Tag::OctetString) {
        Some("ENCRYPTED PRIVATE KEY")
    } else if SubjectPublicKeyInfo::from_der(der).is_ok_and(|(r, _)| whole(r)) {
        Some("PUBLIC KEY")
    } else if rsa::pkcs1::RsaPrivateKey::try_from(der).is_ok() {
        Some("RSA PRIVATE KEY")
    } else if rsa::pkcs1::RsaPublicKey::try_from(der).is_ok() {
        Some("RSA PUBLIC KEY")
    } else if matches!(items.as_slice(), [a, b, ..] if a.as_u32() == Ok(1) && b.header.tag() == Tag::OctetString) {
        Some("EC PRIVATE KEY")
    } else {
        None
    }
}

fn pem_convert(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (bytes, name) = match input.files.first() {
        Some(f) => (f.bytes.clone(), safe_name(stem(&f.name), "converted")),
        None => (text(input)?.as_bytes().to_vec(), "converted".to_string()),
    };
    let source = std::str::from_utf8(&bytes).ok();
    if let Some(source) = source.filter(|t| t.contains("-----BEGIN ")) {
        let (mut out, mut lines) = (ToolOutput::default(), Vec::new());
        for block in source.split("-----BEGIN ").skip(1) {
            let (label, rest) = block.split_once("-----").ok_or_else(|| err("a PEM header is incomplete"))?;
            let (body, _) = rest.split_once(&format!("-----END {label}-----")).ok_or_else(|| err(format!("the `{label}` block has no matching end line")))?;
            if body.contains("Proc-Type:") {
                return Err(err("this key is encrypted in the old OpenSSL format, which DER cannot hold; decrypt it first"));
            }
            let compact: String = body.split_whitespace().collect();
            let der = STANDARD.decode(compact).map_err(|e| err(format!("the `{label}` block is not valid Base64: {e}")))?;
            let suffix = if lines.is_empty() { String::new() } else { format!("-{}", lines.len() + 1) };
            lines.push(format!("{label}: {} bytes, SHA-256 {}", der.len(), hex::encode(Sha256::digest(&der))));
            out = out.with_file(FilePayload { name: format!("{name}{suffix}.der"), mime: "application/octet-stream".into(), bytes: der });
        }
        out.text = Some(lines.join("\n"));
        return Ok(out.with_meta("blocks", lines.len().to_string()));
    }
    // Binary DER starts with a SEQUENCE tag; anything else must be its Base64 text.
    let der = match source {
        Some(t) if !bytes.starts_with(&[0x30]) || der_label(&bytes).is_none() => {
            STANDARD.decode(t.split_whitespace().collect::<String>()).map_err(|_| err("this is neither PEM, DER, nor Base64"))?
        }
        _ => bytes,
    };
    let label = match param(input, "label") {
        "" => der_label(&der).ok_or_else(|| err("cannot tell what this file holds; enter a PEM label such as CERTIFICATE"))?.to_string(),
        label => label.to_uppercase(),
    };
    if !label.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ') {
        return Err(err("a PEM label holds only letters, digits, and spaces"));
    }
    if der.first() != Some(&0x30) {
        return Err(err("this is not a DER certificate or key"));
    }
    let out = pem::encode_string(&label, LineEnding::LF, &der).map_err(failed)?;
    Ok(ToolOutput::text_only(out.trim_end()).with_meta("type", label).with_file(text_file(format!("{name}.pem"), &out)))
}

tool! {
    HashIdentifyTool, Crypto, "hash-identify", "Hash Identifier",
    "Guess which algorithm made a hash from its length, characters, and prefix. Several algorithms share a length, so the likeliest come first.",
    keywords: ["hash", "identify", "detect", "md5", "sha", "bcrypt", "ntlm"],
    aliases: [],
    sample: "5f4dcc3b5aa765d61d8327deb882cf99\n$2b$12$EixZaYVK1fsbw1ZfbX3OXePaWxn96p36WQoeG6Lruj3vjPGga31lW",
    inputs: [],
    output: MultilineText "Likely Types",
    run: hash_identify,
}

const HASH_PREFIXES: &[(&str, &str)] = &[
    ("$argon2id$", "Argon2id"), ("$argon2i$", "Argon2i"), ("$argon2d$", "Argon2d"), ("$2a$", "bcrypt"), ("$2b$", "bcrypt"), ("$2y$", "bcrypt (PHP)"), ("$2x$", "bcrypt (old, flawed)"),
    ("$7$", "scrypt"), ("$scrypt$", "scrypt"), ("$y$", "yescrypt"), ("$6$", "SHA-512 crypt (Linux)"), ("$5$", "SHA-256 crypt (Linux)"), ("$1$", "MD5 crypt (Linux)"), ("$apr1$", "MD5 (Apache)"),
    ("$P$", "phpass (WordPress)"), ("$H$", "phpass (phpBB)"), ("$S$", "SHA-512 (Drupal 7)"), ("$wp$", "bcrypt with SHA-384 (WordPress 6.8+)"), ("$pbkdf2-sha256$", "PBKDF2-SHA256"), ("$pbkdf2-sha512$", "PBKDF2-SHA512"),
    ("pbkdf2_sha256$", "PBKDF2-SHA256 (Django)"), ("pbkdf2_sha1$", "PBKDF2-SHA1 (Django)"), ("argon2$", "Argon2 (Django)"), ("bcrypt_sha256$", "bcrypt with SHA-256 (Django)"), ("scrypt:", "scrypt (Werkzeug)"), ("pbkdf2:", "PBKDF2 (Werkzeug)"),
    ("{SSHA}", "Salted SHA-1 (LDAP)"), ("{SHA}", "SHA-1 (LDAP or Apache)"), ("SHA256:", "SSH key fingerprint (SHA-256)"), ("SCRAM-SHA-256$", "SCRAM-SHA-256 (PostgreSQL)"),
    ("sha256-", "SHA-256 (subresource integrity)"), ("sha384-", "SHA-384 (subresource integrity)"), ("sha512-", "SHA-512 (subresource integrity)"),
];

fn hash_identify(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let lines: Vec<String> = text(input)?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|hash| {
            let hexadecimal = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
            let kind = if let Some((_, name)) = HASH_PREFIXES.iter().find(|(p, _)| hash.starts_with(p)) {
                name
            } else if hash.len() == 41 && hash.starts_with('*') && hexadecimal(&hash[1..]) {
                "MySQL 4.1+"
            } else if hash.len() == 65 && hash.as_bytes()[32] == b':' && hash.split(':').all(hexadecimal) {
                "LM and NTLM pair (Windows)"
            } else if hash.len() == 35 && hash.starts_with("md5") && hexadecimal(&hash[3..]) {
                "MD5 (PostgreSQL)"
            } else if hexadecimal(hash) {
                match hash.len() {
                    8 => "CRC32 or Adler-32",
                    16 => "CRC-64, xxHash64, or MySQL 3.23",
                    32 => "MD5, NTLM, MD4, or LM",
                    40 => "SHA-1 (also Git commits) or RIPEMD-160",
                    56 => "SHA-224 or SHA3-224",
                    64 => "SHA-256, SHA3-256, BLAKE3, or BLAKE2s",
                    96 => "SHA-384 or SHA3-384",
                    128 => "SHA-512, SHA3-512, or BLAKE2b",
                    _ => "unknown: no common hash has this length",
                }
            } else if let Ok(raw) = STANDARD.decode(hash) {
                match raw.len() {
                    16 => "MD5 in Base64",
                    20 => "SHA-1 in Base64",
                    32 => "SHA-256 in Base64",
                    48 => "SHA-384 in Base64",
                    64 => "SHA-512 in Base64",
                    _ => "unknown: not a recognised format",
                }
            } else {
                "unknown: not a recognised format"
            };
            let short: String = hash.chars().take(24).collect();
            format!("{short}{} : {kind}", if short.len() < hash.len() { "..." } else { "" })
        })
        .collect();
    Ok(ToolOutput::text_only(lines.join("\n")).with_meta("hashes", lines.len().to_string()))
}

tool! {
    LuhnCheckTool, Crypto, "luhn-check", "Luhn Number Checker",
    "Check the last digit of card, IMEI, and similar numbers with the Luhn formula, or work out the missing digit. It catches typos; it cannot tell whether a card is real.",
    keywords: ["luhn", "credit card", "imei", "check digit", "mod 10", "validate"],
    aliases: [],
    sample: "4242 4242 4242 4242",
    inputs: [choice("mode", "Mode", "`complete` adds the check digit to a number that lacks it", &["check", "complete"])],
    output: MultilineText "Result",
    run: luhn_check,
}

fn luhn_digit(digits: &[u8]) -> u8 {
    let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 0 { let n = *d as u32 * 2; n / 10 + n % 10 } else { *d as u32 }).sum();
    ((10 - sum % 10) % 10) as u8
}

fn luhn_check(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let complete = match pick(input, "mode", "check") {
        "check" => false,
        "complete" => true,
        other => return unsupported("mode", other),
    };
    let (mut lines, mut valid) = (Vec::new(), 0);
    for line in text(input)?.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let digits: Vec<u8> = line.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
        if !line.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-')) || digits.len() < 2 || digits.len() > 1000 {
            return Err(err(format!("`{line}` must hold 2 or more digits, with only spaces or dashes between them")));
        }
        if complete {
            lines.push(format!("{line}{}", luhn_digit(&digits)));
            continue;
        }
        let (body, last) = digits.split_at(digits.len() - 1);
        let expected = luhn_digit(body);
        let prefix = digits.iter().take(4).fold(0, |n, d| n * 10 + *d as u32);
        let brand = match (digits.len(), prefix) {
            (13 | 16 | 19, 4000..=4999) => ", Visa format",
            (16, 5100..=5599 | 2221..=2720) => ", Mastercard format",
            (15, 3400..=3499 | 3700..=3799) => ", American Express format",
            (16, 6011 | 6440..=6599) => ", Discover format",
            (16, 3528..=3589) => ", JCB format",
            _ => "",
        };
        valid += (last[0] == expected) as usize;
        lines.push(if last[0] == expected { format!("{line} : valid{brand}") } else { format!("{line} : NOT valid, the last digit should be {expected}") });
    }
    let out = ToolOutput::text_only(lines.join("\n"));
    Ok(if complete { out } else { out.with_meta("valid", format!("{valid} of {}", lines.len())) })
}

tool! {
    FileEncryptTool, Crypto, "file-encrypt", "File Encryption",
    "Lock any file with a passphrase, or unlock it. Uses the open age format, so the files also work with the `age` program. A lost passphrase cannot be recovered.",
    keywords: ["encrypt", "decrypt", "file", "age", "passphrase", "chacha20", "lock"],
    aliases: [("file-decrypt", "Unlock a file made by file-encrypt or `age -p`", [("mode", "decrypt")])],
    sample: "",
    inputs: [
        file_field("File", "File to lock or unlock", &["*/*"], true),
        choice("mode", "Mode", "`decrypt` opens `.age` files locked with a passphrase", &["encrypt", "decrypt"]),
        text_field("passphrase", "Passphrase", "Use a long one; several random words work well", None),
    ],
    output: MultilineText "Summary",
    run: file_encrypt,
}

// The age v1 format with a passphrase: https://age-encryption.org/v1
const AGE_CHUNK: usize = 64 * 1024;
const AGE_INTRO: &str = "age-encryption.org/v1\n-> scrypt ";

fn age_wrap_key(passphrase: &str, salt: &[u8], log_n: u8) -> Result<ChaCha20Poly1305, ToolError> {
    let mut key = [0u8; 32];
    let params = scrypt::Params::new(log_n, 8, 1, 32).map_err(failed)?;
    scrypt::scrypt(passphrase.as_bytes(), &[b"age-encryption.org/v1/scrypt", salt].concat(), &params, &mut key).map_err(failed)?;
    ChaCha20Poly1305::new_from_slice(&key).map_err(failed)
}

fn age_derive(file_key: &[u8], salt: &[u8], info: &str) -> Result<[u8; 32], ToolError> {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(salt), file_key).expand(info.as_bytes(), &mut out).map_err(failed)?;
    Ok(out)
}

fn age_mac(file_key: &[u8], header: &[u8]) -> Result<Hmac<Sha256>, ToolError> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&age_derive(file_key, b"", "header")?).map_err(failed)?;
    mac.update(header);
    Ok(mac)
}

/// Each chunk is numbered, and the last one is marked so a cut-off file is noticed.
fn age_nonce(index: usize, last: bool) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[3..11].copy_from_slice(&(index as u64).to_be_bytes());
    nonce[11] = last as u8;
    nonce
}

fn age_encrypt(data: &[u8], passphrase: &str, log_n: u8) -> Result<Vec<u8>, ToolError> {
    let (file_key, salt, nonce) = (random_bytes::<16>(), random_bytes::<16>(), random_bytes::<16>());
    let wrapped = age_wrap_key(passphrase, &salt, log_n)?.encrypt(&[0u8; 12].into(), &file_key[..]).map_err(failed)?;
    let mut out = format!("{AGE_INTRO}{} {log_n}\n{}\n---", STANDARD_NO_PAD.encode(salt), STANDARD_NO_PAD.encode(wrapped)).into_bytes();
    let mac = age_mac(&file_key, &out)?.finalize().into_bytes();
    out.extend(format!(" {}\n", STANDARD_NO_PAD.encode(mac)).into_bytes());
    out.extend(nonce);
    let cipher = ChaCha20Poly1305::new_from_slice(&age_derive(&file_key, &nonce, "payload")?).map_err(failed)?;
    let count = data.len().div_ceil(AGE_CHUNK).max(1);
    for i in 0..count {
        let chunk = &data[i * AGE_CHUNK..data.len().min((i + 1) * AGE_CHUNK)];
        out.extend(cipher.encrypt(&age_nonce(i, i + 1 == count).into(), chunk).map_err(failed)?);
    }
    Ok(out)
}

fn age_decrypt(data: &[u8], passphrase: &str) -> Result<Vec<u8>, ToolError> {
    let armored = std::str::from_utf8(data).ok().and_then(|t| t.trim().strip_prefix("-----BEGIN AGE ENCRYPTED FILE-----")?.strip_suffix("-----END AGE ENCRYPTED FILE-----"));
    let decoded = armored.map(|t| STANDARD.decode(t.split_whitespace().collect::<String>())).transpose().map_err(|_| err("the armored age file is damaged"))?;
    let data = decoded.as_deref().unwrap_or(data);
    if !data.starts_with(AGE_INTRO.as_bytes()) {
        return Err(err(if data.starts_with(b"age-encryption.org/v1") { "this file is locked with a key, not a passphrase; open it with the `age` program" } else { "this is not a file made by file-encrypt or `age -p`" }));
    }
    let damaged = || err("the file header is damaged");
    let mut ends = data.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i).skip(1);
    let (stanza, wrapped, mac) = (ends.next().ok_or_else(damaged)?, ends.next().ok_or_else(damaged)?, ends.next().ok_or_else(damaged)?);
    let line = |from: usize, to: usize| std::str::from_utf8(&data[from..to]).map_err(|_| damaged());
    let (salt, log_n) = line(AGE_INTRO.len(), stanza)?.split_once(' ').ok_or_else(damaged)?;
    let log_n: u8 = log_n.parse().map_err(|_| damaged())?;
    if !(1..=20).contains(&log_n) {
        return Err(err("this file asks for more than 1 GB of memory to unlock"));
    }
    let decode = |s: &str| STANDARD_NO_PAD.decode(s).map_err(|_| damaged());
    let salt = decode(salt)?;
    let body = decode(line(stanza + 1, wrapped)?)?;
    let tag = decode(line(wrapped + 1, mac)?.strip_prefix("--- ").ok_or_else(damaged)?)?;
    if salt.len() != 16 || body.len() != 32 {
        return Err(damaged());
    }
    let file_key = age_wrap_key(passphrase, &salt, log_n)?.decrypt(&[0u8; 12].into(), &body[..]).map_err(|_| err("wrong passphrase"))?;
    age_mac(&file_key, &data[..wrapped + 4])?.verify_slice(&tag).map_err(|_| damaged())?;
    let payload = &data[mac + 1..];
    if payload.len() < 32 {
        return Err(err("the file is cut off"));
    }
    let (nonce, payload) = payload.split_at(16);
    let cipher = ChaCha20Poly1305::new_from_slice(&age_derive(&file_key, nonce, "payload")?).map_err(failed)?;
    let chunks = payload.chunks(AGE_CHUNK + 16);
    let count = chunks.len();
    let mut out = Vec::with_capacity(payload.len());
    for (i, chunk) in chunks.enumerate() {
        out.extend(cipher.decrypt(&age_nonce(i, i + 1 == count).into(), chunk).map_err(|_| err("the file is damaged or cut off"))?);
    }
    Ok(out)
}

fn file_encrypt(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let file = input.files.first().ok_or_else(|| err("choose a file"))?;
    let passphrase = input.param("passphrase").filter(|p| !p.is_empty()).ok_or_else(|| err("enter a passphrase"))?;
    let (name, bytes, verb) = match pick(input, "mode", "encrypt") {
        // 2^17 uses 128 MB, which a browser tab can still provide.
        "encrypt" => (format!("{}.age", safe_name(&file.name, "file")), age_encrypt(&file.bytes, passphrase, 17)?, "Locked"),
        "decrypt" => {
            let name = safe_name(&file.name, "file");
            (name.strip_suffix(".age").map_or_else(|| format!("{name}.unlocked"), String::from), age_decrypt(&file.bytes, passphrase)?, "Unlocked")
        }
        other => return unsupported("mode", other),
    };
    Ok(ToolOutput::text_only(format!("{verb} {} ({} bytes)", file.name, bytes.len())).with_file(FilePayload { name, mime: "application/octet-stream".into(), bytes }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::util::testing::*;
    use crate::ToolRegistry;

    #[test]
    fn jwt_signatures() {
        // The well-known jwt.io example.
        let claims = r#"{"sub":"1234567890","name":"John Doe","iat":1516239022}"#;
        let token = out("jwt-encode", claims, &[("secret", "your-256-bit-secret"), ("expires_in", "")]);
        assert_eq!(token, "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c");
        has("jwt-decode", &out("jwt-sign", "{}", &[("secret", "s"), ("algorithm", "HS512")]), &[], &["HS512"]);
        bad("jwt-encode", "[1]", &[("secret", "s")]);
        bad("jwt-encode", "{}", &[]);
        bad("jwt-encode", "{}", &[("secret", "not a key"), ("algorithm", "RS256")]);
    }

    #[test]
    fn password_hashes() {
        // Published vectors: bcrypt from the crypt_blowfish tests, Argon2id from the reference program.
        assert_eq!(call("password-hash", "U*U", &[("mode", "verify"), ("hash", "$2a$05$CCCCCCCCCCCCCCCCCCCCC.E5YPO9kmyuRGyh0XouQYb4YMJKvyOeW")]).unwrap().metadata["match"], "true");
        let argon = "$argon2id$v=19$m=65536,t=2,p=1$c29tZXNhbHQ$CTFhFdXPJO1aFaMaO6Mm5c8y7cJHAph8ArZWb2GRPPc";
        assert_eq!(call("argon2", "password", &[("mode", "verify"), ("hash", argon)]).unwrap().metadata["match"], "true");
        assert_eq!(call("argon2", "passwore", &[("mode", "verify"), ("hash", argon)]).unwrap().metadata["match"], "false");
        for (id, params) in [("bcrypt", [("cost", "4")]), ("argon2", [("memory", "8")])] {
            let hash = out(id, "pässword\n", &params);
            assert_eq!(call(id, "pässword", &[("mode", "verify"), ("hash", &hash)]).unwrap().metadata["match"], "true");
        }
        bad("bcrypt", &"x".repeat(73), &[]);
        bad("bcrypt", "x", &[("mode", "verify"), ("hash", "$2b$31$CCCCCCCCCCCCCCCCCCCCC.E5YPO9kmyuRGyh0XouQYb4YMJKvyOeW")]);
        bad("argon2", "x", &[("mode", "verify"), ("hash", "$argon2id$v=19$m=4294967295,t=2,p=1$c29tZXNhbHQ$CTFhFdXPJO1aFaMaO6Mm5c8y7cJHAph8ArZWb2GRPPc")]);
        bad("argon2", "x", &[("mode", "verify"), ("hash", "abc")]);
    }

    #[test]
    fn strength_and_generators() {
        has("password-strength", "password1", &[], &["(0 of 4)"]);
        has("password-strength", "vK9#qLw2!xTz7@Rb", &[], &["(4 of 4)"]);
        bad("password-strength", "", &[]);
        let phrase = out("passphrase-gen", "", &[("words", "7"), ("count", "1"), ("separator", " ")]);
        assert_eq!(phrase.split(' ').count(), 7);
        let pins = out("pin-gen", "", &[("count", "50"), ("length", "4")]);
        assert!(pins.lines().all(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_digit()) && p != "1234" && p != "0000"));
        let hex = out("random-string", "", &[("alphabet", "hex"), ("length", "300"), ("count", "1")]);
        assert!(hex.len() == 300 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(out("nanoid", "", &[]).lines().all(|l| l.len() == 21));
        bad("passphrase-gen", "", &[("words", "1")]);
        bad("random-string", "", &[("alphabet", "a")]);
        bad("nanoid", "", &[("size", "1")]);
    }

    #[test]
    fn hashes_and_luhn() {
        has("hash-identify", &format!("{}\n$6$x\n*{}\nzz", "a".repeat(64), "A".repeat(40)), &[], &["SHA-256, SHA3", "SHA-512 crypt", "MySQL 4.1+", "zz : unknown"]);
        has("hash-identify", "é$2b$", &[], &["unknown"]);
        bad("hash-identify", " ", &[]);
        has("luhn-check", "4242-4242 42424242\n79927398710", &[], &["valid, Visa", "should be 3"]);
        assert_eq!(out("luhn-check", "7992739871", &[("mode", "complete")]), "79927398713");
        bad("luhn-check", "42x", &[]);
    }

    #[test]
    fn requests_and_pem() {
        let made = call("csr-gen", "example.com, *.example.com", &[("organization", "A, B + \"C\""), ("country", "pt")]).unwrap();
        let (csr, key) = (made.files[0].clone(), String::from_utf8(made.files[1].bytes.clone()).unwrap());
        assert!(made.files[1].name.starts_with("example.com-") && key.contains("BEGIN PRIVATE KEY"));
        let der = call("pem-convert", std::str::from_utf8(&csr.bytes).unwrap(), &[]).unwrap().files.remove(0).bytes;
        let (_, parsed) = x509_parser::certification_request::X509CertificationRequest::from_der(&der).unwrap();
        let info = &parsed.certification_request_info;
        assert_eq!(info.subject.iter_organization().next().unwrap().as_str().unwrap(), "A, B + \"C\"");
        assert_eq!(der_label(&der), Some("CERTIFICATE REQUEST"));
        let back = ToolRegistry::new().execute("der-to-pem", ToolInput::default().with_file(FilePayload { name: "r.der".into(), mime: String::new(), bytes: der })).unwrap();
        assert_eq!((back.files[0].bytes.as_slice(), back.files[0].name.as_str()), (csr.bytes.as_slice(), "r.pem"));
        // Reusing the key gives the same public key and no second copy of the private one.
        let again = call("csr-gen", "example.com", &[("key", &key)]).unwrap();
        assert_eq!((again.files.len(), &again.files[0].name), (1, &csr.name));
        bad("csr-gen", "exa mple.com", &[]);
        bad("csr-gen", "example.com", &[("country", "Portugal")]);
        bad("csr-gen", "example.com", &[("key", "nope")]);
        bad("pem-convert", "-----BEGIN X-----\nAAAA", &[]);
        bad("pem-convert", "hello", &[]);
    }

    #[test]
    fn age_files() {
        for size in [0, 1, AGE_CHUNK, AGE_CHUNK + 1, 2 * AGE_CHUNK] {
            let data: Vec<u8> = (0..size).map(|i| i as u8).collect();
            let locked = age_encrypt(&data, "pass", 4).unwrap();
            assert_eq!(age_decrypt(&locked, "pass").unwrap(), data);
            assert!(age_decrypt(&locked, "Pass").is_err());
            for cut in [locked.len() - 1, locked.len() - 17, 40, 180.min(locked.len() - 1)] {
                assert!(age_decrypt(&locked[..cut], "pass").is_err());
            }
            let mut changed = locked.clone();
            *changed.last_mut().unwrap() ^= 1;
            assert!(age_decrypt(&changed, "pass").is_err());
        }
        let locked = age_encrypt(&[0; 2 * AGE_CHUNK], "pass", 4).unwrap();
        // Dropping the whole last chunk must be noticed too.
        assert!(age_decrypt(&locked[..locked.len() - AGE_CHUNK - 16], "pass").is_err());
        bad("file-encrypt", "x", &[("passphrase", "p")]);
    }
}
