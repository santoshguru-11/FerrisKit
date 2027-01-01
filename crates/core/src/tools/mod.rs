pub mod crypto;
pub mod data;
pub mod media;
pub mod text;

use crate::tool::Tool;

/// Registers all built-in FerrisKit MVP tools in display order.
pub fn builtin_tools() -> Vec<Box<dyn Tool>> {
    vec![
        // Data Formatters
        Box::new(data::DataConvertTool),
        Box::new(data::Base64Tool),
        Box::new(data::UrlEncodeTool),
        // Text & Diff
        Box::new(text::MarkdownPreviewTool),
        Box::new(text::TextDiffTool),
        // Crypto & Security
        Box::new(crypto::HashTool),
        Box::new(crypto::UuidTool),
        Box::new(crypto::JwtDecodeTool),
        // Media & PDF
        Box::new(media::ImageConvertTool),
        Box::new(media::PdfMergeTool),
        Box::new(media::PdfSplitTool),
    ]
}

#[cfg(test)]
mod tests {
    use crate::{ToolInput, ToolRegistry};

    #[test]
    fn registry_auto_registers_all_tools_and_aliases() {
        let reg = ToolRegistry::new();
        assert_eq!(reg.all().len(), 11);
        assert!(reg.get("data-convert").is_some());
        assert!(reg.get("json-to-yaml").is_some());
        assert!(reg.get("pdf-merge").is_some());
        assert!(reg.get("hash").is_some());

        let yaml = reg
            .execute("json-to-yaml", ToolInput::from_text(r#"{"k": 1}"#))
            .expect("alias preset should work");
        assert!(yaml.text.unwrap().contains("k: 1"));

        let hits = reg.search("sha256");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].metadata().id, "hash");
    }
}
