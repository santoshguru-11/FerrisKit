use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};

const COLOR_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "hex-to-rgb", description: "Convert HEX color to RGB/HSL/CMYK", preset_params: &[] },
];

pub struct ColorConvertTool;

impl Tool for ColorConvertTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "color-convert",
            name: "Color Space Converter",
            category: ToolCategory::Design,
            description: "Convert colors between HEX, RGB, HSL, and CMYK with a live swatch preview.",
            keywords: &["color", "hex", "rgb", "hsl", "cmyk", "swatch", "css"],
            aliases: COLOR_ALIASES,
            supports_stdin: true,
            heavy_native: false,
            sample_input: "#EA580C",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "Color (HEX or rgb(r,g,b))", "Example: `#EA580C`, `#0f172a`, or `rgb(234, 88, 12)`", FieldKind::Text, true, Some("#EA580C"))],
            outputs: vec![FieldSpec::new("html", "Color Preview", "Converted values + live swatch", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or("#EA580C").trim();
        let (r, g, b) = parse_color(raw)?;
        let hex_str = format!("#{r:02X}{g:02X}{b:02X}");
        let (h, s, l) = rgb_to_hsl(r, g, b);
        let (c, m, y, k) = rgb_to_cmyk(r, g, b);
        let text = format!(
            "HEX  : {hex_str}\nRGB  : rgb({r}, {g}, {b})\nHSL  : hsl({h:.0}, {s:.1}%, {l:.1}%)\nCMYK : cmyk({c:.0}%, {m:.0}%, {y:.0}%, {k:.0}%)"
        );
        let fg = if relative_luminance(r, g, b) > 0.35 { "#141311" } else { "#FFFFFF" };
        let html = format!(
            "<div style=\"display:flex;flex-direction:column;gap:12px;\">\
             <div style=\"background:{hex_str};color:{fg};padding:28px 20px;border-radius:12px;font-family:monospace;font-weight:700;font-size:16px;\">{hex_str} · rgb({r}, {g}, {b})</div>\
             <div style=\"display:grid;grid-template-columns:repeat(2,1fr);gap:8px;font-family:monospace;font-size:12px;\">\
               <div style=\"padding:8px 10px;border:1px solid #d6d3d1;border-radius:8px;\">HSL: hsl({h:.0}, {s:.1}%, {l:.1}%)</div>\
               <div style=\"padding:8px 10px;border:1px solid #d6d3d1;border-radius:8px;\">CMYK: {c:.0}%, {m:.0}%, {y:.0}%, {k:.0}%</div>\
             </div></div>"
        );
        Ok(ToolOutput::text_only(text).with_html(html).with_meta("hex", hex_str))
    }
}

pub struct WcagContrastTool;

impl Tool for WcagContrastTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "wcag-contrast",
            name: "WCAG Contrast Checker",
            category: ToolCategory::Design,
            description: "Check WCAG 2.1 AA/AAA color contrast ratios for normal and large text with live accessibility preview.",
            keywords: &["wcag", "a11y", "accessibility", "contrast", "color", "aa", "aaa"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("foreground", "Foreground Color", "Text color hex (e.g. #1A1917)", FieldKind::Color, true, Some("#1A1917")),
                FieldSpec::new("background", "Background Color", "Surface color hex (e.g. #F7F6F2)", FieldKind::Color, true, Some("#F7F6F2")),
            ],
            outputs: vec![FieldSpec::new("html", "Contrast Report", "Ratio + AA/AAA pass/fail badges", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let fg_s = input.param("foreground").unwrap_or("#1A1917");
        let bg_s = input.param("background").unwrap_or("#F7F6F2");
        let (fr, fg, fb) = parse_color(fg_s)?;
        let (br, bg, bb) = parse_color(bg_s)?;
        let l1 = relative_luminance(fr, fg, fb);
        let l2 = relative_luminance(br, bg, bb);
        let ratio = (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05);

        let aa_normal = ratio >= 4.5;
        let aaa_normal = ratio >= 7.0;
        let aa_large = ratio >= 3.0;
        let aaa_large = ratio >= 4.5;
        let badge = |ok: bool| if ok { "PASS" } else { "FAIL" };

        let text = format!(
            "Contrast Ratio : {ratio:.2}:1\nAA Normal      : {} (>= 4.5:1)\nAAA Normal     : {} (>= 7.0:1)\nAA Large       : {} (>= 3.0:1)\nAAA Large      : {} (>= 4.5:1)",
            badge(aa_normal), badge(aaa_normal), badge(aa_large), badge(aaa_large)
        );
        let fhex = format!("#{fr:02X}{fg:02X}{fb:02X}");
        let bhex = format!("#{br:02X}{bg:02X}{bb:02X}");
        let html = format!(
            "<div style=\"display:flex;flex-direction:column;gap:12px;\">\
             <div style=\"background:{bhex};color:{fhex};padding:24px;border-radius:12px;border:1px solid #d6d3d1;\">\
               <div style=\"font-size:20px;font-weight:700;\">Contrast Ratio: {ratio:.2}:1</div>\
               <div style=\"font-size:14px;margin-top:6px;\">The quick brown fox jumps over the lazy dog — sample body text readability preview.</div>\
             </div>\
             <div style=\"display:grid;grid-template-columns:repeat(2,1fr);gap:8px;font-family:monospace;font-size:12px;\">\
               <div>AA Normal (4.5:1): <strong>{}</strong></div>\
               <div>AAA Normal (7.0:1): <strong>{}</strong></div>\
               <div>AA Large (3.0:1): <strong>{}</strong></div>\
               <div>AAA Large (4.5:1): <strong>{}</strong></div>\
             </div></div>",
            badge(aa_normal), badge(aaa_normal), badge(aa_large), badge(aaa_large)
        );
        Ok(ToolOutput::text_only(text).with_html(html).with_meta("ratio", format!("{ratio:.2}:1")))
    }
}

pub struct PaletteGenTool;

impl Tool for PaletteGenTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "palette-gen",
            name: "Color Scale & Palette Generator",
            category: ToolCategory::Design,
            description: "Generate a complete 50–950 Tailwind-style tint/shade scale and CSS custom properties from any base brand color.",
            keywords: &["palette", "shades", "tints", "tailwind", "color", "theme", "css"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "#EA580C",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("base", "Base Color", "Brand primary color hex", FieldKind::Color, true, Some("#EA580C"))],
            outputs: vec![FieldSpec::new("html", "Color Scale", "50-950 swatches + CSS variables", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let base = input.param("base").or(input.text.as_deref()).unwrap_or("#EA580C");
        let (r, g, b) = parse_color(base)?;
        let steps: [(u16, f64); 11] = [
            (50, 0.92), (100, 0.84), (200, 0.68), (300, 0.48), (400, 0.24),
            (500, 0.0),
            (600, -0.16), (700, -0.32), (800, -0.48), (900, -0.64), (950, -0.78),
        ];
        let mut css_lines = vec![":root {".to_string()];
        let mut swatches = String::new();
        for (stop, mix) in steps {
            let (sr, sg, sb) = mix_tint_shade(r, g, b, mix);
            let h = format!("#{sr:02X}{sg:02X}{sb:02X}");
            css_lines.push(format!("  --brand-{stop}: {h};"));
            let fg = if relative_luminance(sr, sg, sb) > 0.35 { "#141311" } else { "#FFFFFF" };
            swatches.push_str(&format!(
                "<div style=\"background:{h};color:{fg};padding:10px 8px;border-radius:8px;font-family:monospace;font-size:12px;display:flex;justify-content:space-between;\"><span>{stop}</span><span>{h}</span></div>"
            ));
        }
        css_lines.push("}".into());
        let html = format!("<div style=\"display:grid;grid-template-columns:repeat(auto-fill,minmax(130px,1fr));gap:6px;\">{swatches}</div>");
        Ok(ToolOutput::text_only(css_lines.join("\n")).with_html(html).with_meta("stops", "11"))
    }
}

pub struct CssGradientTool;

impl Tool for CssGradientTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "css-gradient",
            name: "CSS Gradient Generator",
            category: ToolCategory::Design,
            description: "Build linear or radial CSS gradients with custom angle and color stops plus instant visual preview.",
            keywords: &["css", "gradient", "linear", "radial", "background", "design"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("kind", "Gradient Type", "linear or radial", FieldKind::Select { options: vec!["linear".into(), "radial".into()] }, false, Some("linear")),
                FieldSpec::new("angle", "Angle (deg)", "0 to 360 degrees for linear gradient", FieldKind::Number, false, Some("135")),
                FieldSpec::new("color1", "Start Color", "First hex color", FieldKind::Color, false, Some("#EA580C")),
                FieldSpec::new("color2", "End Color", "Second hex color", FieldKind::Color, false, Some("#F59E0B")),
            ],
            outputs: vec![FieldSpec::new("html", "Gradient Preview", "Live CSS gradient swatch + code", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let kind = input.param("kind").unwrap_or("linear");
        let angle = input.param_usize("angle", 135)? % 360;
        let (r1, g1, b1) = parse_color(input.param("color1").unwrap_or("#EA580C"))?;
        let (r2, g2, b2) = parse_color(input.param("color2").unwrap_or("#F59E0B"))?;
        let c1 = format!("#{r1:02X}{g1:02X}{b1:02X}");
        let c2 = format!("#{r2:02X}{g2:02X}{b2:02X}");
        let css_val = if kind == "radial" {
            format!("radial-gradient(circle, {c1} 0%, {c2} 100%)")
        } else {
            format!("linear-gradient({angle}deg, {c1} 0%, {c2} 100%)")
        };
        let css = format!("background: {css_val};");
        let html = format!(
            "<div style=\"height:160px;border-radius:14px;background:{css_val};display:flex;align-items:flex-end;padding:14px;color:white;font-family:monospace;font-size:12px;text-shadow:0 1px 2px rgba(0,0,0,0.45);\">{css}</div>"
        );
        Ok(ToolOutput::text_only(css).with_html(html).with_meta("kind", kind))
    }
}

pub(crate) fn parse_color(raw: &str) -> Result<(u8, u8, u8), ToolError> {
    let s = raw.trim();
    // Slicing below is by byte, so only ASCII may reach it.
    if let Some(hex_part) = s.strip_prefix('#').filter(|h| h.is_ascii()) {
        if hex_part.len() == 3 {
            let r = u8::from_str_radix(&hex_part[0..1].repeat(2), 16).map_err(|_| ToolError::InvalidInput("invalid 3-digit hex color".into()))?;
            let g = u8::from_str_radix(&hex_part[1..2].repeat(2), 16).map_err(|_| ToolError::InvalidInput("invalid 3-digit hex color".into()))?;
            let b = u8::from_str_radix(&hex_part[2..3].repeat(2), 16).map_err(|_| ToolError::InvalidInput("invalid 3-digit hex color".into()))?;
            return Ok((r, g, b));
        }
        if hex_part.len() == 6 {
            let r = u8::from_str_radix(&hex_part[0..2], 16).map_err(|_| ToolError::InvalidInput("invalid hex color".into()))?;
            let g = u8::from_str_radix(&hex_part[2..4], 16).map_err(|_| ToolError::InvalidInput("invalid hex color".into()))?;
            let b = u8::from_str_radix(&hex_part[4..6], 16).map_err(|_| ToolError::InvalidInput("invalid hex color".into()))?;
            return Ok((r, g, b));
        }
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 3 {
            let r = parts[0].parse::<u8>().map_err(|_| ToolError::InvalidInput("invalid RGB red".into()))?;
            let g = parts[1].parse::<u8>().map_err(|_| ToolError::InvalidInput("invalid RGB green".into()))?;
            let b = parts[2].parse::<u8>().map_err(|_| ToolError::InvalidInput("invalid RGB blue".into()))?;
            return Ok((r, g, b));
        }
    }
    Err(ToolError::InvalidInput(format!("could not parse color `{raw}` (use #RRGGBB, #RGB, or rgb(r,g,b))")))
}

pub(crate) fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (rf, gf, bf) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l * 100.0);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == rf {
        ((gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }) * 60.0
    } else if max == gf {
        ((bf - rf) / d + 2.0) * 60.0
    } else {
        ((rf - gf) / d + 4.0) * 60.0
    };
    (h, s * 100.0, l * 100.0)
}

fn rgb_to_cmyk(r: u8, g: u8, b: u8) -> (f64, f64, f64, f64) {
    let (rf, gf, bf) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let k = 1.0 - rf.max(gf).max(bf);
    if (1.0 - k).abs() < f64::EPSILON {
        return (0.0, 0.0, 0.0, 100.0);
    }
    let c = (1.0 - rf - k) / (1.0 - k);
    let m = (1.0 - gf - k) / (1.0 - k);
    let y = (1.0 - bf - k) / (1.0 - k);
    (c * 100.0, m * 100.0, y * 100.0, k * 100.0)
}

pub(crate) fn relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    let chan = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * chan(r) + 0.7152 * chan(g) + 0.0722 * chan(b)
}

fn mix_tint_shade(r: u8, g: u8, b: u8, mix: f64) -> (u8, u8, u8) {
    let blend = |v: u8| -> u8 {
        if mix >= 0.0 {
            (v as f64 + (255.0 - v as f64) * mix).round().clamp(0.0, 255.0) as u8
        } else {
            (v as f64 * (1.0 + mix)).round().clamp(0.0, 255.0) as u8
        }
    };
    (blend(r), blend(g), blend(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn design_tools_colors_and_wcag() {
        let col = ColorConvertTool.execute(ToolInput::from_text("#FFFFFF")).unwrap();
        assert!(col.text.unwrap().contains("rgb(255, 255, 255)"));

        let wcag = WcagContrastTool.execute(ToolInput::default().with_param("foreground", "#000000").with_param("background", "#FFFFFF")).unwrap();
        assert_eq!(wcag.metadata.get("ratio").map(String::as_str), Some("21.00:1"));

        let pal = PaletteGenTool.execute(ToolInput::default().with_param("base", "#EA580C")).unwrap();
        assert!(pal.text.unwrap().contains("--brand-500: #EA580C"));

        let grad = CssGradientTool.execute(ToolInput::default()).unwrap();
        assert!(grad.text.unwrap().contains("linear-gradient"));
    }
}
