pub mod audio;
pub mod business;
pub mod calculators;
pub mod crypto;
pub mod data;
pub mod design;
pub mod dev_data_ext;
pub mod developer;
pub mod files;
pub mod images;
pub mod images_ext;
pub mod pdf;
pub mod pdf_ext;
pub mod security_ext;
pub mod social;
pub mod text;

use crate::tool::Tool;

/// Registers all 74 pure-Rust FerrisKit tools across all 12 categories in display order.
pub fn builtin_tools() -> Vec<Box<dyn Tool>> {
    vec![
        // 1. Data & Spreadsheets (9)
        Box::new(data::DataConvertTool),
        Box::new(data::CsvJsonTool),
        Box::new(data::JsonQueryTool),
        Box::new(data::JsonDiffTool),
        Box::new(dev_data_ext::JsonSchemaTool),
        Box::new(dev_data_ext::ConfigDiffTool),
        Box::new(data::XmlFormatTool),
        Box::new(data::Base64Tool),
        Box::new(data::UrlEncodeTool),
        // 2. Developer (12)
        Box::new(developer::RegexTestTool),
        Box::new(developer::CronExplainTool),
        Box::new(developer::SqlFormatTool),
        Box::new(dev_data_ext::GraphqlFormatTool),
        Box::new(developer::HtmlEntitiesTool),
        Box::new(developer::CodeMinifyTool),
        Box::new(developer::ChmodCalcTool),
        Box::new(developer::CidrCalcTool),
        Box::new(dev_data_ext::Ipv6CalcTool),
        Box::new(developer::SemverCheckTool),
        Box::new(developer::HttpSnippetTool),
        Box::new(dev_data_ext::HttpHeaderParserTool),
        // 3. Text & Writing (7)
        Box::new(text::MarkdownPreviewTool),
        Box::new(text::TextDiffTool),
        Box::new(text::WordCountTool),
        Box::new(text::CaseConvertTool),
        Box::new(text::LineToolsTool),
        Box::new(text::SlugifyTool),
        Box::new(text::LoremIpsumTool),
        // 4. Crypto & Security (10)
        Box::new(crypto::HashTool),
        Box::new(crypto::HmacTool),
        Box::new(crypto::UuidTool),
        Box::new(crypto::JwtDecodeTool),
        Box::new(security_ext::TotpGenTool),
        Box::new(security_ext::Ed25519KeygenTool),
        Box::new(security_ext::X509DecodeTool),
        Box::new(crypto::PasswordGenTool),
        Box::new(crypto::AesEncryptTool),
        Box::new(crypto::PiiRedactTool),
        // 5. Images (8)
        Box::new(images::ImageConvertTool),
        Box::new(images::ImageTransformTool),
        Box::new(images::ImageFilterTool),
        Box::new(images::ImageInfoTool),
        Box::new(images::ImageBase64Tool),
        Box::new(images_ext::FaviconPackTool),
        Box::new(images_ext::ExifStripTool),
        Box::new(images::SvgPlaceholderTool),
        // 6. PDF & Documents (7)
        Box::new(pdf::PdfMergeTool),
        Box::new(pdf::PdfSplitTool),
        Box::new(pdf::PdfInfoTool),
        Box::new(pdf::PdfRotateTool),
        Box::new(pdf::PdfReorderTool),
        Box::new(pdf_ext::ImagesToPdfTool),
        Box::new(pdf_ext::PdfWatermarkTool),
        // 7. Design & Color (4)
        Box::new(design::ColorConvertTool),
        Box::new(design::WcagContrastTool),
        Box::new(design::PaletteGenTool),
        Box::new(design::CssGradientTool),
        // 8. Calculators & Units (5)
        Box::new(calculators::UnitConvertTool),
        Box::new(calculators::TimestampConvertTool),
        Box::new(calculators::NumberBaseTool),
        Box::new(calculators::PercentageCalcTool),
        Box::new(calculators::MathStatsTool),
        // 9. Files & Archives (4)
        Box::new(files::GzipCodecTool),
        Box::new(files::ZipInspectTool),
        Box::new(files::ZipCreateTool),
        Box::new(files::HexDumpTool),
        // 10. Business & Finance (3)
        Box::new(business::MarginCalcTool),
        Box::new(business::LoanCalcTool),
        Box::new(business::InvoiceGenTool),
        // 11. Social & Marketing (3)
        Box::new(social::QrCodeTool),
        Box::new(social::UtmBuilderTool),
        Box::new(social::MetaTagsTool),
        // 12. Audio & Media (2)
        Box::new(audio::WavSynthTool),
        Box::new(audio::WavInspectTool),
    ]
}

#[cfg(test)]
mod tests {
    use crate::{ToolCategory, ToolInput, ToolRegistry};
    use std::collections::BTreeSet;

    #[test]
    fn registry_registers_all_74_tools_across_12_categories_with_unique_ids() {
        let reg = ToolRegistry::new();
        assert_eq!(reg.all().len(), 74);
        let mut ids = BTreeSet::new();
        for t in reg.all() {
            let m = t.metadata();
            assert!(ids.insert(m.id), "duplicate tool id: {}", m.id);
            for a in m.aliases {
                assert!(ids.insert(a.id), "duplicate alias id: {}", a.id);
            }
        }
        for &cat in ToolCategory::ALL {
            assert!(!reg.by_category(cat).is_empty(), "empty category: {cat:?}");
        }
        let yaml = reg.execute("json-to-yaml", ToolInput::from_text(r#"{"k":1}"#)).unwrap();
        assert!(yaml.text.unwrap().contains("k: 1"));
    }
}
