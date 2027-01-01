use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use qrcode::render::svg;
use qrcode::QrCode;

pub struct QrCodeTool;

impl Tool for QrCodeTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "qr-code",
            name: "QR Code SVG Generator",
            category: ToolCategory::Social,
            description: "Generate sharp vector SVG QR codes offline for URLs, Wi-Fi credentials, or text with instant download.",
            keywords: &["qr", "qrcode", "barcode", "svg", "link", "wifi", "share"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "https://santoshguru-11.github.io/FerrisKit/",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("size", "Min Size (px)", "Rendered SVG width/height", FieldKind::Number, false, Some("240")),
                FieldSpec::new("dark", "Foreground Color", "QR module color", FieldKind::Color, false, Some("#1A1917")),
                FieldSpec::new("light", "Background Color", "QR background color", FieldKind::Color, false, Some("#FFFFFF")),
            ],
            outputs: vec![FieldSpec::new("html", "QR Code SVG", "Live scannable SVG + downloadable `.svg`", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let data = input.text.as_deref().unwrap_or_default().trim();
        if data.is_empty() {
            return Err(ToolError::InvalidInput("enter text or URL to encode as a QR code".into()));
        }
        let size = input.param_usize("size", 240)?.clamp(80, 1024) as u32;
        let dark = input.param("dark").unwrap_or("#1A1917");
        let light = input.param("light").unwrap_or("#FFFFFF");

        let code = QrCode::new(data.as_bytes()).map_err(|e| ToolError::ProcessingError(format!("QR generation failed: {e}")))?;
        let svg_str = code
            .render::<svg::Color>()
            .min_dimensions(size, size)
            .dark_color(svg::Color(dark))
            .light_color(svg::Color(light))
            .build();
        let bytes = svg_str.as_bytes().to_vec();
        Ok(ToolOutput::text_only(svg_str.clone())
            .with_html(format!("<div style=\"display:flex;justify-content:center;padding:12px;background:#ffffff;border-radius:12px;\">{svg_str}</div>"))
            .with_meta("bytes", data.len().to_string())
            .with_file(FilePayload { name: "ferriskit-qr.svg".into(), mime: "image/svg+xml".into(), bytes }))
    }
}

pub struct UtmBuilderTool;

impl Tool for UtmBuilderTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "utm-builder",
            name: "UTM Link Builder & Cleaner",
            category: ToolCategory::Social,
            description: "Build campaign tracking URLs with `utm_source`, `utm_medium`, `utm_campaign` — or strip tracking parameters cleanly.",
            keywords: &["utm", "marketing", "campaign", "url", "tracking", "strip", "clean"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "https://santoshguru-11.github.io/FerrisKit/",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("mode", "Mode", "build UTM link or strip tracking params", FieldKind::Select { options: vec!["build".into(), "strip".into()] }, false, Some("build")),
                FieldSpec::new("source", "utm_source", "e.g. github, twitter, newsletter", FieldKind::Text, false, Some("github")),
                FieldSpec::new("medium", "utm_medium", "e.g. social, email, referral", FieldKind::Text, false, Some("social")),
                FieldSpec::new("campaign", "utm_campaign", "e.g. launch_2027", FieldKind::Text, false, Some("launch")),
            ],
            outputs: vec![FieldSpec::new("text", "Resulting URL", "Built or cleaned URL", FieldKind::Text, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let base = input.text.as_deref().unwrap_or_default().trim();
        if base.is_empty() {
            return Err(ToolError::InvalidInput("URL cannot be empty".into()));
        }
        let mode = input.param("mode").unwrap_or("build");
        if mode == "strip" {
            let Some((left, query)) = base.split_once('?') else {
                return Ok(ToolOutput::text_only(base).with_meta("stripped", "0"));
            };
            let (q_part, frag) = query.split_once('#').map(|(q, f)| (q, Some(f))).unwrap_or((query, None));
            let mut kept = Vec::new();
            let mut stripped = 0usize;
            for pair in q_part.split('&').filter(|p| !p.is_empty()) {
                let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
                if key.starts_with("utm_") || matches!(key.as_str(), "fbclid" | "gclid" | "mc_cid" | "mc_eid" | "ref") {
                    stripped += 1;
                } else {
                    kept.push(pair);
                }
            }
            let mut cleaned = left.to_string();
            if !kept.is_empty() {
                cleaned.push('?');
                cleaned.push_str(&kept.join("&"));
            }
            if let Some(f) = frag {
                cleaned.push('#');
                cleaned.push_str(f);
            }
            return Ok(ToolOutput::text_only(cleaned).with_meta("stripped", stripped.to_string()));
        }

        let enc = |s: &str| utf8_percent_encode(s.trim(), NON_ALPHANUMERIC).to_string();
        let mut params = Vec::new();
        for (k, param) in [("utm_source", "source"), ("utm_medium", "medium"), ("utm_campaign", "campaign")] {
            if let Some(v) = input.param(param).filter(|s| !s.trim().is_empty()) {
                params.push(format!("{k}={}", enc(v)));
            }
        }
        let sep = if base.contains('?') { '&' } else { '?' };
        let out = if params.is_empty() { base.to_string() } else { format!("{base}{sep}{}", params.join("&")) };
        Ok(ToolOutput::text_only(out).with_meta("utm_params", params.len().to_string()))
    }
}

pub struct MetaTagsTool;

impl Tool for MetaTagsTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "meta-tags",
            name: "Open Graph & Social Meta Generator",
            category: ToolCategory::Social,
            description: "Generate Open Graph (OG) and Twitter/X social card `<meta>` tags with a live social preview card.",
            keywords: &["og", "open-graph", "meta", "seo", "twitter", "social", "card"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "Local-first, offline-capable all-in-one developer & media toolkit in pure Rust.",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("title", "Page Title", "og:title", FieldKind::Text, true, Some("FerrisKit — Pure-Rust Local Utility Suite")),
                FieldSpec::new("url", "Canonical URL", "og:url", FieldKind::Text, false, Some("https://santoshguru-11.github.io/FerrisKit/")),
                FieldSpec::new("image", "Preview Image URL", "og:image", FieldKind::Text, false, Some("https://santoshguru-11.github.io/FerrisKit/og.png")),
            ],
            outputs: vec![FieldSpec::new("html", "Social Card & Meta Tags", "HTML `<meta>` snippet + card preview", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let title = esc(input.param("title").unwrap_or("FerrisKit"));
        let desc = esc(input.text.as_deref().unwrap_or("Local-first Rust toolkit."));
        let url = esc(input.param("url").unwrap_or("https://example.com"));
        let image = esc(input.param("image").unwrap_or(""));

        let snippet = format!(
            "<title>{title}</title>\n\
             <meta name=\"description\" content=\"{desc}\" />\n\
             <meta property=\"og:type\" content=\"website\" />\n\
             <meta property=\"og:url\" content=\"{url}\" />\n\
             <meta property=\"og:title\" content=\"{title}\" />\n\
             <meta property=\"og:description\" content=\"{desc}\" />\n\
             <meta property=\"og:image\" content=\"{image}\" />\n\
             <meta name=\"twitter:card\" content=\"summary_large_image\" />\n\
             <meta name=\"twitter:title\" content=\"{title}\" />\n\
             <meta name=\"twitter:description\" content=\"{desc}\" />"
        );
        let preview = format!(
            "<div style=\"border:1px solid #d6d3d1;border-radius:12px;overflow:hidden;background:#ffffff;color:#1c1917;max-width:460px;\">\
             <div style=\"background:linear-gradient(135deg,#ea580c,#f59e0b);height:110px;display:flex;align-items:center;justify-content:center;color:white;font-weight:700;font-size:18px;\">{title}</div>\
             <div style=\"padding:12px 14px;\">\
               <div style=\"font-size:11px;color:#78716c;font-family:monospace;\">{url}</div>\
               <div style=\"font-weight:700;font-size:14px;margin-top:3px;\">{title}</div>\
               <div style=\"font-size:12px;color:#57534e;margin-top:4px;\">{desc}</div>\
             </div></div>"
        );
        Ok(ToolOutput::text_only(snippet).with_html(preview).with_meta("title_chars", title.len().to_string()))
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn social_tools_qr_utm_meta() {
        let qr = QrCodeTool.execute(ToolInput::from_text("https://ferriskit.dev")).unwrap();
        assert!(qr.text.unwrap().contains("<svg"));
        assert_eq!(qr.files.len(), 1);

        let utm = UtmBuilderTool.execute(ToolInput::from_text("https://a.com/?utm_source=x&id=1&fbclid=9").with_param("mode", "strip")).unwrap();
        assert_eq!(utm.text.as_deref(), Some("https://a.com/?id=1"));

        let meta = MetaTagsTool.execute(ToolInput::from_text("Desc").with_param("title", "Title")).unwrap();
        assert!(meta.text.unwrap().contains("og:title"));
    }
}
