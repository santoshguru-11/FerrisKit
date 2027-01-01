use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// All 12 tool categories modeled after JellyKit / OpenJellyKit for instant discovery across Web, Desktop, and CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolCategory {
    Data,
    Developer,
    Text,
    Crypto,
    Images,
    Pdf,
    Design,
    Calculators,
    Files,
    Business,
    Social,
    Audio,
}

impl ToolCategory {
    pub const ALL: &'static [ToolCategory] = &[
        ToolCategory::Data,
        ToolCategory::Developer,
        ToolCategory::Text,
        ToolCategory::Crypto,
        ToolCategory::Images,
        ToolCategory::Pdf,
        ToolCategory::Design,
        ToolCategory::Calculators,
        ToolCategory::Files,
        ToolCategory::Business,
        ToolCategory::Social,
        ToolCategory::Audio,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ToolCategory::Data => "data",
            ToolCategory::Developer => "developer",
            ToolCategory::Text => "text",
            ToolCategory::Crypto => "crypto",
            ToolCategory::Images => "images",
            ToolCategory::Pdf => "pdf",
            ToolCategory::Design => "design",
            ToolCategory::Calculators => "calculators",
            ToolCategory::Files => "files",
            ToolCategory::Business => "business",
            ToolCategory::Social => "social",
            ToolCategory::Audio => "audio",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ToolCategory::Data => "Data & Spreadsheets",
            ToolCategory::Developer => "Developer",
            ToolCategory::Text => "Text & Writing",
            ToolCategory::Crypto => "Crypto & Security",
            ToolCategory::Images => "Images",
            ToolCategory::Pdf => "PDF & Documents",
            ToolCategory::Design => "Design & Color",
            ToolCategory::Calculators => "Calculators & Units",
            ToolCategory::Files => "Files & Archives",
            ToolCategory::Business => "Business & Finance",
            ToolCategory::Social => "Social & Marketing",
            ToolCategory::Audio => "Audio & Media",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            ToolCategory::Data => "Data",
            ToolCategory::Developer => "Dev",
            ToolCategory::Text => "Text",
            ToolCategory::Crypto => "Security",
            ToolCategory::Images => "Images",
            ToolCategory::Pdf => "PDF",
            ToolCategory::Design => "Design",
            ToolCategory::Calculators => "Calc",
            ToolCategory::Files => "Files",
            ToolCategory::Business => "Business",
            ToolCategory::Social => "Social",
            ToolCategory::Audio => "Audio",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            ToolCategory::Data => "{}",
            ToolCategory::Developer => "</>",
            ToolCategory::Text => "Aa",
            ToolCategory::Crypto => "#",
            ToolCategory::Images => "IMG",
            ToolCategory::Pdf => "PDF",
            ToolCategory::Design => "CLR",
            ToolCategory::Calculators => "±",
            ToolCategory::Files => "ZIP",
            ToolCategory::Business => "$",
            ToolCategory::Social => "QR",
            ToolCategory::Audio => "WAV",
        }
    }
}

/// Describes the UI/CLI representation of an input or output field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum FieldKind {
    Text,
    MultilineText,
    Code { language: String },
    Select { options: Vec<String> },
    Bool,
    Number,
    Color,
    File { accept: Vec<String> },
    FileList { accept: Vec<String> },
    HtmlPreview,
}

/// Schema specification for a single tool parameter, input, or output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldSpec {
    pub name: String,
    pub label: String,
    pub description: String,
    pub kind: FieldKind,
    pub required: bool,
    pub default: Option<String>,
}

impl FieldSpec {
    pub fn new(
        name: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        kind: FieldKind,
        required: bool,
        default: Option<&str>,
    ) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            description: description.into(),
            kind,
            required,
            default: default.map(ToOwned::to_owned),
        }
    }
}

/// Declarative input/output schema for auto-generating CLI flags and UI controls.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSchema {
    pub inputs: Vec<FieldSpec>,
    pub outputs: Vec<FieldSpec>,
}

/// Preset alias allowing ergonomic subcommands like `fk json-to-yaml` to invoke a tool with defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolAlias {
    pub id: &'static str,
    pub description: &'static str,
    pub preset_params: &'static [(&'static str, &'static str)],
}

/// Static metadata describing a registered tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolMetadata {
    pub id: &'static str,
    pub name: &'static str,
    pub category: ToolCategory,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub aliases: &'static [ToolAlias],
    pub supports_stdin: bool,
    /// When true, the Tauri desktop app prefers native multi-threaded Rust commands over WASM.
    pub heavy_native: bool,
    /// Optional sample text input used to pre-populate or reset the web workbench.
    pub sample_input: &'static str,
}

/// Binary file payload passed between Web, Tauri IPC, CLI, and `ferriskit-core`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePayload {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Unified execution input for every FerrisKit tool.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolInput {
    pub text: Option<String>,
    pub secondary_text: Option<String>,
    pub files: Vec<FilePayload>,
    pub params: BTreeMap<String, String>,
}

impl ToolInput {
    pub fn from_text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Default::default()
        }
    }

    pub fn with_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.insert(key.into(), value.into());
        self
    }

    pub fn with_secondary_text(mut self, text: impl Into<String>) -> Self {
        self.secondary_text = Some(text.into());
        self
    }

    pub fn with_file(mut self, file: FilePayload) -> Self {
        self.files.push(file);
        self
    }

    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(String::as_str)
    }

    pub fn param_bool(&self, key: &str, default: bool) -> bool {
        match self.param(key) {
            Some(v) => matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"),
            None => default,
        }
    }

    pub fn param_usize(&self, key: &str, default: usize) -> Result<usize, ToolError> {
        match self.param(key) {
            Some(v) if !v.trim().is_empty() => v.trim().parse::<usize>().map_err(|_| {
                ToolError::InvalidInput(format!(
                    "parameter `{key}` must be a non-negative integer, got `{v}`"
                ))
            }),
            _ => Ok(default),
        }
    }

    pub fn param_f64(&self, key: &str, default: f64) -> Result<f64, ToolError> {
        match self.param(key) {
            Some(v) if !v.trim().is_empty() => v.trim().parse::<f64>().map_err(|_| {
                ToolError::InvalidInput(format!(
                    "parameter `{key}` must be a valid number, got `{v}`"
                ))
            }),
            _ => Ok(default),
        }
    }
}

/// Unified execution result returned by every FerrisKit tool.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOutput {
    pub text: Option<String>,
    pub html: Option<String>,
    pub files: Vec<FilePayload>,
    pub metadata: BTreeMap<String, String>,
}

impl ToolOutput {
    pub fn text_only(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Default::default()
        }
    }

    pub fn with_html(mut self, html: impl Into<String>) -> Self {
        self.html = Some(html.into());
        self
    }

    pub fn with_file(mut self, file: FilePayload) -> Self {
        self.files.push(file);
        self
    }

    pub fn with_meta(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }
}

/// Structured errors returned by tools across Web, Desktop, and CLI.
#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolError {
    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Parse error{}: {message}", format_location(*.line, *.column))]
    ParseError {
        message: String,
        line: Option<usize>,
        column: Option<usize>,
    },

    #[error("Unsupported format: {0}")]
    UnsupportedFormat(String),

    #[error("Processing error: {0}")]
    ProcessingError(String),
}

fn format_location(line: Option<usize>, column: Option<usize>) -> String {
    match (line, column) {
        (Some(l), Some(c)) => format!(" at line {l}, column {c}"),
        (Some(l), None) => format!(" at line {l}"),
        _ => String::new(),
    }
}

/// Common trait implemented by every FerrisKit utility so it auto-registers across Web, Desktop, and CLI.
pub trait Tool: Send + Sync {
    fn metadata(&self) -> ToolMetadata;
    fn schema(&self) -> ToolSchema;
    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError>;
}
