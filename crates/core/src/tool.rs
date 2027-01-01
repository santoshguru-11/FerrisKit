use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Top-level tool categories modeled for fast discovery across Web, Desktop, and CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolCategory {
    Data,
    Text,
    Crypto,
    Media,
}

impl ToolCategory {
    pub const ALL: &'static [ToolCategory] = &[
        ToolCategory::Data,
        ToolCategory::Text,
        ToolCategory::Crypto,
        ToolCategory::Media,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ToolCategory::Data => "data",
            ToolCategory::Text => "text",
            ToolCategory::Crypto => "crypto",
            ToolCategory::Media => "media",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ToolCategory::Data => "Data Formatters",
            ToolCategory::Text => "Text & Diff",
            ToolCategory::Crypto => "Crypto & Security",
            ToolCategory::Media => "Media & PDF",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            ToolCategory::Data => "Data",
            ToolCategory::Text => "Text",
            ToolCategory::Crypto => "Crypto",
            ToolCategory::Media => "Media",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            ToolCategory::Data => "{}",
            ToolCategory::Text => "Aa",
            ToolCategory::Crypto => "#",
            ToolCategory::Media => "PDF",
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
                ToolError::InvalidInput(format!("parameter `{key}` must be a non-negative integer, got `{v}`"))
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
