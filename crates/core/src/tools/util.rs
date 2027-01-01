//! Helpers shared by the text, data, calculator, business, and social tools.
pub use super::pdf_util::{choice, err, failed, number, safe_name, text_field};
use crate::tool::{FieldKind, FieldSpec, ToolError, ToolInput};
use aes_gcm::aead::{rand_core::RngCore, OsRng};

/// Declares a tool struct and its `Tool` implementation around a `fn(&ToolInput) -> Result<ToolOutput, ToolError>`.
macro_rules! tool {
    ($(#[$doc:meta])* $ty:ident, $category:ident, $id:literal, $name:literal, $description:literal,
     keywords: [$($keyword:literal),* $(,)?],
     aliases: [$(($alias:literal, $alias_description:literal, [$(($key:literal, $value:literal)),* $(,)?])),* $(,)?],
     sample: $sample:expr,
     inputs: [$($input:expr),* $(,)?],
     output: $output:ident $output_name:literal,
     run: $run:path $(,)?) => {
        $(#[$doc])*
        pub struct $ty;

        impl $crate::tool::Tool for $ty {
            fn metadata(&self) -> $crate::tool::ToolMetadata {
                $crate::tool::ToolMetadata {
                    id: $id,
                    name: $name,
                    category: $crate::tool::ToolCategory::$category,
                    description: $description,
                    keywords: &[$($keyword),*],
                    aliases: &[$($crate::tool::ToolAlias {
                        id: $alias,
                        description: $alias_description,
                        preset_params: &[$(($key, $value)),*],
                    }),*],
                    supports_stdin: !$sample.is_empty(),
                    heavy_native: false,
                    sample_input: $sample,
                }
            }

            fn schema(&self) -> $crate::tool::ToolSchema {
                $crate::tool::ToolSchema {
                    inputs: vec![$($input),*],
                    outputs: vec![$crate::tool::FieldSpec::new("text", $output_name, $output_name, $crate::tool::FieldKind::$output, true, None)],
                }
            }

            fn execute(&self, input: $crate::tool::ToolInput) -> Result<$crate::tool::ToolOutput, $crate::tool::ToolError> {
                $run(&input)
            }
        }
    };
}
pub(crate) use tool;

pub fn area(name: &str, label: &str, desc: &str, default: Option<&str>) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::MultilineText, false, default)
}

/// File picker; the tool reads `input.files`.
pub fn file_field(label: &str, desc: &str, accept: &[&str], required: bool) -> FieldSpec {
    FieldSpec::new("files", label, desc, FieldKind::File { accept: accept.iter().map(|a| a.to_string()).collect() }, required, None)
}

/// Picker for several files.
pub fn files_field(label: &str, desc: &str, accept: &[&str]) -> FieldSpec {
    FieldSpec::new("files", label, desc, FieldKind::FileList { accept: accept.iter().map(|a| a.to_string()).collect() }, true, None)
}

/// The main text input, or an error when it is blank.
pub fn text(input: &ToolInput) -> Result<&str, ToolError> {
    input.text.as_deref().filter(|t| !t.trim().is_empty()).ok_or_else(|| err("input is empty"))
}

/// A second document, passed as a file on the command line or typed into the `right` field.
pub fn second(input: &ToolInput) -> Result<&str, ToolError> {
    input.secondary_text.as_deref().or_else(|| input.param("right")).filter(|t| !t.trim().is_empty()).ok_or_else(|| err("the second input is empty"))
}

/// Trimmed parameter, or `""` when it is missing.
pub fn param<'a>(input: &'a ToolInput, key: &str) -> &'a str {
    input.param(key).unwrap_or("").trim()
}

/// Selected option, or `default` when it is missing or blank.
pub fn pick<'a>(input: &'a ToolInput, key: &str, default: &'a str) -> &'a str {
    Some(param(input, key)).filter(|v| !v.is_empty()).unwrap_or(default)
}

pub fn unsupported<T>(key: &str, value: &str) -> Result<T, ToolError> {
    Err(err(format!("unsupported {key} `{value}`")))
}

/// Finite number parameter within a range.
pub fn num(input: &ToolInput, key: &str, default: f64, min: f64, max: f64) -> Result<f64, ToolError> {
    let value = input.param_f64(key, default)?;
    if !value.is_finite() || value < min || value > max {
        return Err(err(format!("`{key}` must be between {} and {}", plain(min), plain(max))));
    }
    Ok(value)
}

/// Whole number parameter within a range.
pub fn int(input: &ToolInput, key: &str, default: i64, min: i64, max: i64) -> Result<i64, ToolError> {
    let raw = param(input, key);
    let value = if raw.is_empty() { default } else { raw.parse().map_err(|_| err(format!("`{key}` must be a whole number, got `{raw}`")))? };
    if value < min || value > max {
        return Err(err(format!("`{key}` must be between {min} and {max}")));
    }
    Ok(value)
}

/// Number without trailing zeros, rounded to hide binary floating point noise.
pub fn plain(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if !(1e-6..1e15).contains(&value.abs()) {
        return format!("{value:e}");
    }
    let digits = (14 - value.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let text = format!("{value:.digits$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').into() } else { text }
}

/// Two decimals with thousands separators, such as `1,234.50`.
pub fn money(value: f64) -> String {
    let text = format!("{:.2}", value.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let sign = if value < 0.0 && text != "0.00" { "-" } else { "" };
    format!("{sign}{}.{cents}", group(whole))
}

/// Inserts thousands separators into a string of digits.
pub fn group(digits: &str) -> String {
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Aligned `label : value` lines.
pub fn report(rows: &[(&str, String)]) -> String {
    let width = rows.iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0).min(60);
    rows.iter().map(|(label, value)| format!("{label:<width$} : {value}")).collect::<Vec<_>>().join("\n")
}

pub fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Random bytes from the operating system's secure generator.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    OsRng.fill_bytes(&mut out);
    out
}

/// Unbiased random number below `limit`, from the operating system's secure generator.
pub fn random_below(limit: u64) -> u64 {
    let limit = limit.max(1);
    let zone = u64::MAX - u64::MAX % limit;
    loop {
        let n = OsRng.next_u64();
        if n < zone {
            return n % limit;
        }
    }
}

/// Turns typed `\n`, `\t`, and `\\` into the characters they stand for.
pub fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (c, if c == '\\' { chars.next() } else { None }) {
            ('\\', Some('n')) => out.push('\n'),
            ('\\', Some('t')) => out.push('\t'),
            ('\\', Some('\\')) => out.push('\\'),
            ('\\', Some(other)) => out.extend(['\\', other]),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
pub mod testing {
    use crate::tool::{ToolInput, ToolOutput};
    use crate::ToolRegistry;

    pub fn call(id: &str, text: &str, params: &[(&str, &str)]) -> Result<ToolOutput, crate::tool::ToolError> {
        let mut input = ToolInput::from_text(text);
        for (k, v) in params {
            input = input.with_param(*k, *v);
        }
        ToolRegistry::new().execute(id, input)
    }

    /// Text output of a tool or alias that must succeed.
    pub fn out(id: &str, text: &str, params: &[(&str, &str)]) -> String {
        call(id, text, params).unwrap_or_else(|e| panic!("{id}: {e}")).text.unwrap_or_default()
    }

    #[track_caller]
    pub fn has(id: &str, text: &str, params: &[(&str, &str)], needles: &[&str]) {
        let got = out(id, text, params);
        for needle in needles {
            assert!(got.contains(needle), "{id}: `{needle}` not in\n{got}");
        }
    }

    #[track_caller]
    pub fn bad(id: &str, text: &str, params: &[(&str, &str)]) {
        if let Ok(o) = call(id, text, params) {
            panic!("{id} should have failed, got {:?}", o.text);
        }
    }
}
