use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata, ToolOutput,
    ToolSchema,
};
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256, Sha512};
use uuid::Uuid;

pub struct HashTool;

impl Tool for HashTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "hash",
            name: "SHA Hasher",
            category: ToolCategory::Crypto,
            description: "Compute SHA-256 and SHA-512 cryptographic digests for text or files with expected-hash verification.",
            keywords: &["hash", "sha256", "sha512", "digest", "checksum", "crypto"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: true,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new(
                    "algorithm",
                    "Algorithm",
                    "Select sha256, sha512, or all",
                    FieldKind::Select {
                        options: vec!["all".into(), "sha256".into(), "sha512".into()],
                    },
                    false,
                    Some("all"),
                ),
                FieldSpec::new(
                    "encoding",
                    "Digest Encoding",
                    "Format digest as hex or base64",
                    FieldKind::Select {
                        options: vec!["hex".into(), "base64".into()],
                    },
                    false,
                    Some("hex"),
                ),
                FieldSpec::new(
                    "uppercase",
                    "Uppercase Hex",
                    "Emit uppercase hexadecimal characters",
                    FieldKind::Bool,
                    false,
                    Some("false"),
                ),
                FieldSpec::new(
                    "verify",
                    "Expected Hash",
                    "Optional expected digest to verify against",
                    FieldKind::Text,
                    false,
                    None,
                ),
            ],
            outputs: vec![FieldSpec::new(
                "text",
                "Digest Output",
                "Computed SHA-256 / SHA-512 digest(s)",
                FieldKind::MultilineText,
                true,
                None,
            )],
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

        let format_digest = |d: &[u8]| -> Result<String, ToolError> {
            match encoding.as_str() {
                "hex" => {
                    let h = hex::encode(d);
                    Ok(if uppercase { h.to_ascii_uppercase() } else { h })
                }
                "base64" => Ok(STANDARD.encode(d)),
                other => Err(ToolError::UnsupportedFormat(format!(
                    "unsupported digest encoding `{other}` (expected hex or base64)"
                ))),
            }
        };

        let sha256 = format_digest(&raw256)?;
        let sha512 = format_digest(&raw512)?;

        let output_text = match algo.as_str() {
            "sha256" | "sha-256" => sha256.clone(),
            "sha512" | "sha-512" => sha512.clone(),
            "all" => format!("SHA-256: {sha256}\nSHA-512: {sha512}"),
            other => {
                return Err(ToolError::UnsupportedFormat(format!(
                    "unsupported hash algorithm `{other}` (expected all, sha256, or sha512)"
                )))
            }
        };

        let verify_status = if verify.is_empty() {
            "none"
        } else if verify.eq_ignore_ascii_case(&sha256) || verify == sha256 {
            "match-sha256"
        } else if verify.eq_ignore_ascii_case(&sha512) || verify == sha512 {
            "match-sha512"
        } else {
            "mismatch"
        };

        Ok(ToolOutput::text_only(output_text)
            .with_meta("sha256", sha256)
            .with_meta("sha512", sha512)
            .with_meta("bytes", bytes.len().to_string())
            .with_meta("verify_status", verify_status))
    }
}

pub struct UuidTool;

impl Tool for UuidTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "uuid",
            name: "UUID Generator",
            category: ToolCategory::Crypto,
            description: "Generate random UUID v4 or time-ordered UUID v7 identifiers individually or in batch.",
            keywords: &["uuid", "guid", "v4", "v7", "id", "unique"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new(
                    "version",
                    "UUID Version",
                    "v4 (random) or v7 (Unix timestamp ordered)",
                    FieldKind::Select {
                        options: vec!["v7".into(), "v4".into()],
                    },
                    false,
                    Some("v7"),
                ),
                FieldSpec::new(
                    "count",
                    "Count",
                    "Number of UUIDs to generate (1 to 1000)",
                    FieldKind::Number,
                    false,
                    Some("5"),
                ),
                FieldSpec::new(
                    "uppercase",
                    "Uppercase",
                    "Format UUID hex characters in uppercase",
                    FieldKind::Bool,
                    false,
                    Some("false"),
                ),
                FieldSpec::new(
                    "hyphens",
                    "Include Hyphens",
                    "Include standard 8-4-4-4-12 hyphens",
                    FieldKind::Bool,
                    false,
                    Some("true"),
                ),
            ],
            outputs: vec![FieldSpec::new(
                "text",
                "Generated UUIDs",
                "Newline-separated UUID values",
                FieldKind::MultilineText,
                true,
                None,
            )],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let version = input.param("version").unwrap_or("v7").to_ascii_lowercase();
        let count = input.param_usize("count", 5)?;
        if count == 0 || count > 1000 {
            return Err(ToolError::InvalidInput(
                "count must be between 1 and 1000".into(),
            ));
        }
        let uppercase = input.param_bool("uppercase", false);
        let hyphens = input.param_bool("hyphens", true);

        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            let id = match version.as_str() {
                "v4" | "4" => Uuid::new_v4(),
                "v7" | "7" => Uuid::now_v7(),
                other => {
                    return Err(ToolError::UnsupportedFormat(format!(
                        "unsupported UUID version `{other}` (expected v4 or v7)"
                    )))
                }
            };
            let mut formatted = if hyphens {
                id.hyphenated().to_string()
            } else {
                id.simple().to_string()
            };
            if uppercase {
                formatted = formatted.to_ascii_uppercase();
            }
            list.push(formatted);
        }

        Ok(ToolOutput::text_only(list.join("\n"))
            .with_meta("version", version)
            .with_meta("count", count.to_string()))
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
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new(
                "text",
                "JWT Token",
                "Compact JWS/JWT string (optional `Bearer ` prefix is stripped)",
                FieldKind::MultilineText,
                true,
                None,
            )],
            outputs: vec![FieldSpec::new(
                "text",
                "Decoded JWT",
                "Pretty-printed header and payload JSON",
                FieldKind::Code {
                    language: "json".into(),
                },
                true,
                None,
            )],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.unwrap_or_default();
        let trimmed = raw
            .trim()
            .strip_prefix("Bearer ")
            .or_else(|| raw.trim().strip_prefix("bearer "))
            .unwrap_or(raw.trim())
            .trim();

        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("JWT token is empty".into()));
        }

        let parts: Vec<&str> = trimmed.split('.').collect();
        if parts.len() != 3 {
            return Err(ToolError::ParseError {
                message: format!(
                    "expected 3 dot-separated JWT segments (header.payload.signature), found {}",
                    parts.len()
                ),
                line: None,
                column: None,
            });
        }

        let header_val = decode_jwt_segment(parts[0], "header")?;
        let payload_val = decode_jwt_segment(parts[1], "payload")?;

        let header_json = serde_json::to_string_pretty(&header_val)
            .map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let payload_json = serde_json::to_string_pretty(&payload_val)
            .map_err(|e| ToolError::ProcessingError(e.to_string()))?;

        let combined = serde_json::json!({
            "header": header_val,
            "payload": payload_val,
            "signature_present": !parts[2].is_empty(),
        });
        let combined_pretty = serde_json::to_string_pretty(&combined)
            .map_err(|e| ToolError::ProcessingError(e.to_string()))?;

        let mut out = ToolOutput::text_only(combined_pretty)
            .with_meta("header_json", header_json)
            .with_meta("payload_json", payload_json)
            .with_meta("has_signature", (!parts[2].is_empty()).to_string());

        if let Some(alg) = header_val.get("alg").and_then(Value::as_str) {
            out.metadata.insert("algorithm".into(), alg.to_string());
        }
        if let Some(typ) = header_val.get("typ").and_then(Value::as_str) {
            out.metadata.insert("token_type".into(), typ.to_string());
        }
        if let Some(sub) = payload_val.get("sub").and_then(Value::as_str) {
            out.metadata.insert("subject".into(), sub.to_string());
        }
        if let Some(exp) = payload_val.get("exp").and_then(Value::as_i64) {
            out.metadata.insert("exp".into(), exp.to_string());
        }
        if let Some(iat) = payload_val.get("iat").and_then(Value::as_i64) {
            out.metadata.insert("iat".into(), iat.to_string());
        }

        Ok(out)
    }
}

fn decode_jwt_segment(segment: &str, name: &str) -> Result<Value, ToolError> {
    if segment.is_empty() {
        return Err(ToolError::ParseError {
            message: format!("JWT {name} segment is empty"),
            line: None,
            column: None,
        });
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(segment)
        .or_else(|_| URL_SAFE.decode(segment))
        .map_err(|e| ToolError::ParseError {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_known_vectors_and_empty_and_verify() {
        let tool = HashTool;
        let empty = tool.execute(ToolInput::from_text("")).unwrap();
        assert_eq!(
            empty.metadata.get("sha256").map(String::as_str),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );

        let hello = tool
            .execute(
                ToolInput::from_text("hello")
                    .with_param("algorithm", "sha256")
                    .with_param(
                        "verify",
                        "2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824",
                    ),
            )
            .unwrap();
        assert_eq!(
            hello.text.as_deref(),
            Some("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824")
        );
        assert_eq!(
            hello.metadata.get("verify_status").map(String::as_str),
            Some("match-sha256")
        );
    }

    #[test]
    fn uuid_v4_and_v7_and_bounds() {
        let tool = UuidTool;
        let v4 = tool
            .execute(ToolInput::default().with_param("version", "v4").with_param("count", "3"))
            .unwrap();
        let lines: Vec<&str> = v4.text.as_deref().unwrap().lines().collect();
        assert_eq!(lines.len(), 3);
        for l in lines {
            assert_eq!(Uuid::parse_str(l).unwrap().get_version_num(), 4);
        }

        let v7 = tool
            .execute(
                ToolInput::default()
                    .with_param("version", "v7")
                    .with_param("count", "2")
                    .with_param("uppercase", "true")
                    .with_param("hyphens", "false"),
            )
            .unwrap();
        for l in v7.text.as_deref().unwrap().lines() {
            assert_eq!(l.len(), 32);
            assert_eq!(l, l.to_ascii_uppercase());
            assert_eq!(Uuid::parse_str(l).unwrap().get_version_num(), 7);
        }

        assert!(matches!(
            tool.execute(ToolInput::default().with_param("count", "0")),
            Err(ToolError::InvalidInput(_))
        ));
    }

    #[test]
    fn jwt_decode_valid_and_malformed() {
        let tool = JwtDecodeTool;
        let token = "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkZlcnJpcyIsImV4cCI6MTg5MzQ1NjAwMH0.sig";
        let out = tool.execute(ToolInput::from_text(token)).unwrap();
        assert_eq!(out.metadata.get("algorithm").map(String::as_str), Some("HS256"));
        assert_eq!(out.metadata.get("subject").map(String::as_str), Some("1234567890"));
        assert_eq!(out.metadata.get("exp").map(String::as_str), Some("1893456000"));

        assert!(matches!(
            tool.execute(ToolInput::from_text("")),
            Err(ToolError::InvalidInput(_))
        ));
        assert!(matches!(
            tool.execute(ToolInput::from_text("only.two")),
            Err(ToolError::ParseError { .. })
        ));
        assert!(matches!(
            tool.execute(ToolInput::from_text("!!!.@@@.###")),
            Err(ToolError::ParseError { .. })
        ));
    }
}
