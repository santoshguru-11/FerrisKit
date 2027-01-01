pub mod util;

pub mod audio;
pub mod business;
pub mod business_ext;
pub mod calc_ext;
pub mod calculators;
pub mod code_format;
pub mod crypto;
pub mod css_gen;
pub mod csv_ext;
pub mod data;
pub mod data_ext;
pub mod design;
pub mod design_tools;
pub mod dev_data_ext;
pub mod dev_tools;
pub mod developer;
pub mod everyday;
pub mod file_tools;
pub mod files;
pub mod images;
pub mod images_edit;
pub mod images_ext;
pub mod images_more;
pub mod pdf;
pub mod pdf_content;
pub mod pdf_ext;
pub mod pdf_forms;
pub mod pdf_more;
pub mod pdf_pages;
pub mod pdf_util;
pub mod security_ext;
pub mod security_tools;
pub mod social;
pub mod social_ext;
pub mod text;
pub mod text_dev;
pub mod text_ext;

use crate::tool::Tool;

/// Registers all 197 pure-Rust FerrisKit tools across all 12 categories in display order.
pub fn builtin_tools() -> Vec<Box<dyn Tool>> {
    vec![
        // 1. Data & Spreadsheets (24)
        Box::new(data::DataConvertTool),
        Box::new(data::CsvJsonTool),
        Box::new(data::JsonQueryTool),
        Box::new(data::JsonDiffTool),
        Box::new(dev_data_ext::JsonSchemaTool),
        Box::new(dev_data_ext::ConfigDiffTool),
        Box::new(data::XmlFormatTool),
        Box::new(data::Base64Tool),
        Box::new(data::UrlEncodeTool),
        Box::new(data_ext::CsvCleanTool),
        Box::new(data_ext::CsvSortTool),
        Box::new(data_ext::CsvSplitTool),
        Box::new(data_ext::CsvJoinTool),
        Box::new(data_ext::CsvTransposeTool),
        Box::new(data_ext::CsvPivotTool),
        Box::new(data_ext::CsvDiffTool),
        Box::new(data_ext::CsvValidateTool),
        Box::new(data_ext::CsvToSqlTool),
        Box::new(data_ext::XmlJsonTool),
        Box::new(data_ext::NdjsonTool),
        Box::new(data_ext::Json5Tool),
        Box::new(data_ext::JsonSchemaGenTool),
        Box::new(data_ext::MockDataTool),
        Box::new(data_ext::XlsxToCsvTool),
        Box::new(csv_ext::CsvColumnsTool),
        Box::new(csv_ext::CsvStatsTool),
        Box::new(csv_ext::CsvFormatTool),
        Box::new(csv_ext::CsvChartTool),
        // 2. Developer (21)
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
        Box::new(dev_tools::JsonToTypescriptTool),
        Box::new(dev_tools::CurlConvertTool),
        Box::new(dev_tools::BaseCodecTool),
        Box::new(dev_tools::StringEscapeTool),
        Box::new(dev_tools::UnicodeInspectTool),
        Box::new(dev_tools::GitignoreGenTool),
        Box::new(dev_tools::CidrSplitTool),
        Box::new(dev_tools::UserAgentTool),
        Box::new(dev_tools::DockerToComposeTool),
        Box::new(code_format::CodeFormatTool),
        Box::new(text_dev::RegexSplitTool),
        Box::new(text_dev::RegexLibraryTool),
        Box::new(text_dev::GithubUrlTool),
        Box::new(text_dev::IpConvertTool),
        Box::new(text_dev::QueryStringTool),
        Box::new(text_dev::CommitMessageTool),
        Box::new(text_dev::BranchNameTool),
        Box::new(text_dev::GitCommandsTool),
        Box::new(text_dev::HttpHeaderInfoTool),
        Box::new(text_dev::AsciiTableTool),
        // 3. Text & Writing (19)
        Box::new(text::MarkdownPreviewTool),
        Box::new(text::TextDiffTool),
        Box::new(text::WordCountTool),
        Box::new(text::CaseConvertTool),
        Box::new(text::LineToolsTool),
        Box::new(text::SlugifyTool),
        Box::new(text::LoremIpsumTool),
        Box::new(text_ext::FindReplaceTool),
        Box::new(text_ext::TextExtractTool),
        Box::new(text_ext::TextCleanTool),
        Box::new(text_ext::LineJoinTool),
        Box::new(text_ext::HtmlToMarkdownTool),
        Box::new(text_ext::MarkdownTableTool),
        Box::new(text_ext::MarkdownTocTool),
        Box::new(text_ext::CaesarCipherTool),
        Box::new(text_ext::MorseCodeTool),
        Box::new(text_ext::NatoAlphabetTool),
        Box::new(text_ext::LetterFrequencyTool),
        Box::new(text_ext::DuplicateWordsTool),
        Box::new(text_dev::RepeatedPhrasesTool),
        Box::new(text_dev::ShowWhitespaceTool),
        // 4. Crypto & Security (19)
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
        Box::new(security_tools::JwtEncodeTool),
        Box::new(security_tools::PasswordHashTool),
        Box::new(security_tools::PasswordStrengthTool),
        Box::new(security_tools::RsaKeygenTool),
        Box::new(security_tools::CsrGenTool),
        Box::new(security_tools::PemConvertTool),
        Box::new(security_tools::HashIdentifyTool),
        Box::new(security_tools::LuhnCheckTool),
        Box::new(security_tools::FileEncryptTool),
        // 5. Images (20)
        Box::new(images::ImageConvertTool),
        Box::new(images::ImageTransformTool),
        Box::new(images::ImageFilterTool),
        Box::new(images::ImageInfoTool),
        Box::new(images::ImageBase64Tool),
        Box::new(images_ext::FaviconPackTool),
        Box::new(images_ext::ExifStripTool),
        Box::new(images::SvgPlaceholderTool),
        Box::new(images_edit::ImageCompressTool),
        Box::new(images_edit::ImageTextTool),
        Box::new(images_edit::ImageWatermarkTool),
        Box::new(images_edit::ImageFrameTool),
        Box::new(images_edit::ImageCombineTool),
        Box::new(images_edit::SpriteSheetTool),
        Box::new(images_edit::ImageSplitTool),
        Box::new(images_edit::ImageRedactTool),
        Box::new(images_edit::ImagePaletteTool),
        Box::new(images_edit::ImageCompareTool),
        Box::new(images_edit::GifMakerTool),
        Box::new(images_edit::GifFramesTool),
        Box::new(images_more::EraseBackgroundTool),
        Box::new(images_more::ImageMockupTool),
        Box::new(images_more::MemeGenTool),
        Box::new(images_more::SocialImageTool),
        Box::new(images_more::ImageBatchTool),
        Box::new(images_more::ExifViewTool),
        Box::new(images_more::PixelArtTool),
        Box::new(images_more::ImageAsciiTool),
        Box::new(images_more::TextFaviconTool),
        // 6. PDF & Documents (23)
        Box::new(pdf::PdfMergeTool),
        Box::new(pdf::PdfSplitTool),
        Box::new(pdf::PdfInfoTool),
        Box::new(pdf::PdfRotateTool),
        Box::new(pdf::PdfReorderTool),
        Box::new(pdf_ext::ImagesToPdfTool),
        Box::new(pdf_ext::PdfWatermarkTool),
        Box::new(pdf_content::PdfCompressTool),
        Box::new(pdf_content::PdfProtectTool),
        Box::new(pdf_content::PdfUnlockTool),
        Box::new(pdf_pages::PdfHeaderFooterTool),
        Box::new(pdf_pages::PdfCropTool),
        Box::new(pdf_pages::PdfResizeTool),
        Box::new(pdf_pages::PdfInsertBlankTool),
        Box::new(pdf_pages::PdfInterleaveTool),
        Box::new(pdf_pages::PdfNupTool),
        Box::new(pdf_content::PdfTextTool),
        Box::new(pdf_content::PdfImagesTool),
        Box::new(pdf_content::PdfAttachmentsTool),
        Box::new(pdf_content::PdfMetadataTool),
        Box::new(pdf_forms::PdfFillTool),
        Box::new(pdf_forms::PdfFlattenTool),
        Box::new(pdf_pages::TextToPdfTool),
        Box::new(pdf_more::PdfDeleteBlankTool),
        Box::new(pdf_more::PdfMarginsTool),
        Box::new(pdf_more::PdfReportTool),
        Box::new(pdf_more::PdfCompareTool),
        // 7. Design & Color (15)
        Box::new(design::ColorConvertTool),
        Box::new(design::WcagContrastTool),
        Box::new(design::PaletteGenTool),
        Box::new(design::CssGradientTool),
        Box::new(design_tools::BoxShadowTool),
        Box::new(design_tools::BorderRadiusTool),
        Box::new(design_tools::ClipPathTool),
        Box::new(design_tools::GlassmorphismTool),
        Box::new(design_tools::PxToRemTool),
        Box::new(design_tools::CssClampTool),
        Box::new(design_tools::TypeScaleTool),
        Box::new(design_tools::ColorMixTool),
        Box::new(design_tools::ColorBlindnessTool),
        Box::new(design_tools::SvgOptimizeTool),
        Box::new(design_tools::SvgToPngTool),
        Box::new(css_gen::TextShadowTool),
        Box::new(css_gen::NeumorphismTool),
        Box::new(css_gen::CssButtonTool),
        Box::new(css_gen::CssPatternTool),
        Box::new(css_gen::MeshGradientTool),
        Box::new(css_gen::SvgBlobTool),
        Box::new(css_gen::NoiseTextureTool),
        Box::new(css_gen::CssGridTool),
        Box::new(css_gen::SpacingScaleTool),
        Box::new(css_gen::RandomColorTool),
        Box::new(css_gen::SvgInspectTool),
        // 8. Calculators & Units (20)
        Box::new(calculators::UnitConvertTool),
        Box::new(calculators::TimestampConvertTool),
        Box::new(calculators::NumberBaseTool),
        Box::new(calculators::PercentageCalcTool),
        Box::new(calculators::MathStatsTool),
        Box::new(calc_ext::DateDiffTool),
        Box::new(calc_ext::DateAddTool),
        Box::new(calc_ext::TimeZoneTool),
        Box::new(calc_ext::DurationCalcTool),
        Box::new(calc_ext::SciCalcTool),
        Box::new(calc_ext::FractionCalcTool),
        Box::new(calc_ext::GcdLcmTool),
        Box::new(calc_ext::PrimeCheckTool),
        Box::new(calc_ext::RomanNumeralsTool),
        Box::new(calc_ext::NumberToWordsTool),
        Box::new(calc_ext::RandomNumberTool),
        Box::new(calc_ext::BmiCalcTool),
        Box::new(calc_ext::GpaCalcTool),
        Box::new(calc_ext::RatioCalcTool),
        Box::new(calc_ext::QuadraticSolverTool),
        Box::new(everyday::UnitPriceTool),
        Box::new(everyday::ElectricityCostTool),
        Box::new(everyday::FuelCostTool),
        Box::new(everyday::PaceCalcTool),
        Box::new(everyday::WeightedAverageTool),
        Box::new(everyday::CalorieCalcTool),
        Box::new(everyday::ScreenDpiTool),
        Box::new(everyday::RandomPickTool),
        Box::new(everyday::DateInfoTool),
        // 9. Files & Archives (10)
        Box::new(files::GzipCodecTool),
        Box::new(files::ZipInspectTool),
        Box::new(files::ZipCreateTool),
        Box::new(files::HexDumpTool),
        Box::new(file_tools::ZipExtractTool),
        Box::new(file_tools::TarTool),
        Box::new(file_tools::FileSplitTool),
        Box::new(file_tools::TextEncodingTool),
        Box::new(file_tools::MimeLookupTool),
        Box::new(file_tools::DuplicateFilesTool),
        // 10. Business & Finance (13)
        Box::new(business::MarginCalcTool),
        Box::new(business::LoanCalcTool),
        Box::new(business::InvoiceGenTool),
        Box::new(business_ext::VatCalcTool),
        Box::new(business_ext::DiscountCalcTool),
        Box::new(business_ext::InterestCalcTool),
        Box::new(business_ext::SavingsGoalTool),
        Box::new(business_ext::BreakEvenTool),
        Box::new(business_ext::TipSplitTool),
        Box::new(business_ext::CagrCalcTool),
        Box::new(business_ext::NpvIrrTool),
        Box::new(business_ext::SalaryConvertTool),
        Box::new(business_ext::BarcodeTool),
        Box::new(everyday::AdMetricsTool),
        Box::new(everyday::CommissionCalcTool),
        Box::new(everyday::FreelanceRateTool),
        Box::new(everyday::TimesheetTool),
        Box::new(everyday::ExpenseReportTool),
        Box::new(everyday::InflationCalcTool),
        // 11. Social & Marketing (11)
        Box::new(social::QrCodeTool),
        Box::new(social::UtmBuilderTool),
        Box::new(social::MetaTagsTool),
        Box::new(social_ext::FancyTextTool),
        Box::new(social_ext::CharCounterTool),
        Box::new(social_ext::HashtagFormatTool),
        Box::new(social_ext::ThreadSplitTool),
        Box::new(social_ext::RobotsTxtTool),
        Box::new(social_ext::SitemapXmlTool),
        Box::new(social_ext::SchemaMarkupTool),
        Box::new(social_ext::SerpPreviewTool),
        Box::new(text_dev::CaptionFormatTool),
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
    fn registry_registers_all_197_tools_across_12_categories_with_unique_ids() {
        let reg = ToolRegistry::new();
        assert_eq!(reg.all().len(), 254);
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
