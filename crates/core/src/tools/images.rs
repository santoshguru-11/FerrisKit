use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolCategory, ToolError, ToolInput,
    ToolMetadata, ToolOutput, ToolSchema,
};
use super::images_edit::color_param;
use super::images_more;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;

const IMAGE_ALIASES: &[ToolAlias] = &[
    ToolAlias { id: "png-to-webp", description: "Convert PNG image to WebP", preset_params: &[("format", "webp")] },
    ToolAlias { id: "png-to-jpg", description: "Convert PNG image to JPEG", preset_params: &[("format", "jpeg")] },
    ToolAlias { id: "jpg-to-png", description: "Convert JPEG image to PNG", preset_params: &[("format", "png")] },
    ToolAlias { id: "webp-to-png", description: "Convert WebP image to PNG", preset_params: &[("format", "png")] },
];

/// MIME types every image tool can decode (animated GIFs use their first frame).
pub(crate) fn image_accept() -> Vec<String> {
    ["image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp", "image/tiff"].map(String::from).to_vec()
}

pub struct ImageConvertTool;

impl Tool for ImageConvertTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "image-convert",
            name: "Image Converter & Resizer",
            category: ToolCategory::Images,
            description: "Convert images between PNG, JPEG, and WebP and resize cleanly using pure-Rust decoding/encoding.",
            keywords: &["image", "png", "jpeg", "jpg", "webp", "resize", "convert"],
            aliases: IMAGE_ALIASES,
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source Image", "PNG, JPEG, or WebP image file", FieldKind::File { accept: image_accept() }, true, None),
                FieldSpec::new("format", "Target Format", "Output image format (png, jpeg, webp)", FieldKind::Select { options: vec!["webp".into(), "png".into(), "jpeg".into()] }, false, Some("webp")),
                FieldSpec::new("width", "Width (px)", "Optional target width in pixels", FieldKind::Number, false, None),
                FieldSpec::new("height", "Height (px)", "Optional target height in pixels", FieldKind::Number, false, None),
                FieldSpec::new("keep_aspect", "Preserve Aspect Ratio", "Keep original aspect ratio when resizing", FieldKind::Bool, false, Some("true")),
                FieldSpec::new("quality", "JPEG Quality (1-100)", "Compression quality for JPEG output", FieldKind::Number, false, Some("85")),
            ],
            outputs: vec![FieldSpec::new("file", "Converted Image", "Converted image binary output", FieldKind::File { accept: image_accept() }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide an input image file (PNG, JPEG, WebP, GIF, BMP, or TIFF)".into()))?;
        if file.bytes.is_empty() {
            return Err(ToolError::InvalidInput("input image file is empty".into()));
        }
        let target = input.param("format").unwrap_or("webp").to_ascii_lowercase();
        let (ext, mime) = format_ext_mime(&target)?;
        let target_w = parse_optional_dim(input.param("width"), "width")?;
        let target_h = parse_optional_dim(input.param("height"), "height")?;
        let keep_aspect = input.param_bool("keep_aspect", true);
        let quality = input.param_usize("quality", 85)?;
        if quality == 0 || quality > 100 {
            return Err(ToolError::InvalidInput("JPEG quality must be between 1 and 100".into()));
        }

        let img = load_image(&file.bytes).map_err(|e| ToolError::ProcessingError(format!("failed to decode image: {e}")))?;
        let (orig_w, orig_h) = img.dimensions();
        let resized = match (target_w, target_h) {
            (Some(w), Some(h)) => if keep_aspect { img.resize(w, h, FilterType::Lanczos3) } else { img.resize_exact(w, h, FilterType::Lanczos3) },
            (Some(w), None) => {
                let h = ((orig_h as f64 * w as f64) / orig_w.max(1) as f64).round().max(1.0) as u32;
                img.resize_exact(w, h, FilterType::Lanczos3)
            }
            (None, Some(h)) => {
                let w = ((orig_w as f64 * h as f64) / orig_h.max(1) as f64).round().max(1.0) as u32;
                img.resize_exact(w, h, FilterType::Lanczos3)
            }
            (None, None) => img,
        };

        let (out_w, out_h) = resized.dimensions();
        let out_bytes = encode_image(&resized, ext, quality as u8)?;
        let stem = file.name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&file.name);
        let out_name = format!("{stem}.{ext}");
        let out_len = out_bytes.len();

        Ok(ToolOutput::text_only(format!(
            "Converted {} ({orig_w}x{orig_h}, {} B) -> {out_name} ({out_w}x{out_h}, {out_len} B)",
            file.name,
            file.bytes.len()
        ))
        .with_meta("source_dimensions", format!("{orig_w}x{orig_h}"))
        .with_meta("output_dimensions", format!("{out_w}x{out_h}"))
        .with_meta("input_bytes", file.bytes.len().to_string())
        .with_meta("output_bytes", out_len.to_string())
        .with_meta("output_format", ext)
        .with_file(FilePayload { name: out_name, mime: mime.into(), bytes: out_bytes }))
    }
}

pub struct ImageTransformTool;

impl Tool for ImageTransformTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "image-transform",
            name: "Image Rotate, Flip & Crop",
            category: ToolCategory::Images,
            description: "Rotate images by 90°/180°/270°, flip horizontally/vertically, or crop exact pixel regions in pure Rust.",
            keywords: &["image", "rotate", "flip", "crop", "mirror", "transform"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source Image", "PNG, JPEG, WebP, GIF, BMP, or TIFF file", FieldKind::File { accept: image_accept() }, true, None),
                FieldSpec::new("rotate", "Rotate", "Clockwise rotation angle", FieldKind::Select { options: vec!["0".into(), "90".into(), "180".into(), "270".into()] }, false, Some("90")),
                FieldSpec::new("flip", "Flip", "Optional mirror flip", FieldKind::Select { options: vec!["none".into(), "horizontal".into(), "vertical".into()] }, false, Some("none")),
                FieldSpec::new("crop_w", "Crop Width (optional)", "Target crop width in px", FieldKind::Number, false, None),
                FieldSpec::new("crop_h", "Crop Height (optional)", "Target crop height in px", FieldKind::Number, false, None),
            ],
            outputs: vec![FieldSpec::new("file", "Transformed Image", "Resulting PNG image", FieldKind::File { accept: vec!["image/png".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide an input image file".into()))?;
        let mut img = load_image(&file.bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        match input.param("rotate").unwrap_or("0") {
            "90" => img = img.rotate90(),
            "180" => img = img.rotate180(),
            "270" => img = img.rotate270(),
            "0" => {}
            other => return Err(ToolError::InvalidInput(format!("unsupported rotate angle `{other}`"))),
        }
        match input.param("flip").unwrap_or("none") {
            "horizontal" => img = img.fliph(),
            "vertical" => img = img.flipv(),
            "none" => {}
            other => return Err(ToolError::InvalidInput(format!("unsupported flip `{other}`"))),
        }
        if let (Some(cw), Some(ch)) = (parse_optional_dim(input.param("crop_w"), "crop_w")?, parse_optional_dim(input.param("crop_h"), "crop_h")?) {
            let (w, h) = img.dimensions();
            img = img.crop_imm(0, 0, cw.min(w), ch.min(h));
        }
        let (ow, oh) = img.dimensions();
        let bytes = encode_image(&img, "png", 90)?;
        let stem = file.name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&file.name);
        Ok(ToolOutput::text_only(format!("Transformed {} -> {ow}x{oh} ({} B)", file.name, bytes.len()))
            .with_meta("output_dimensions", format!("{ow}x{oh}"))
            .with_file(FilePayload { name: format!("{stem}-transformed.png"), mime: "image/png".into(), bytes }))
    }
}

pub struct ImageFilterTool;

impl Tool for ImageFilterTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "image-filter",
            name: "Image Filters & Effects",
            category: ToolCategory::Images,
            description: "Apply grayscale, Gaussian blur, color invert, brightness, contrast, sepia, sharpen, hue shift, posterize, threshold, vignette, edges, emboss, duotone, sketch, film grain, halftone, and more.",
            keywords: &["image", "filter", "grayscale", "blur", "invert", "brightness", "contrast", "sepia", "sharpen", "hue", "posterize", "threshold", "vignette", "emboss", "edge detection", "solarize", "duotone", "colorize", "film grain", "gamma", "sketch", "halftone"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: true,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Source Image", "PNG, JPEG, WebP, GIF, BMP, or TIFF file", FieldKind::File { accept: image_accept() }, true, None),
                FieldSpec::new("effect", "Effect", "Filter to apply", FieldKind::Select { options: ["grayscale", "invert", "blur", "brighten", "contrast", "sepia", "sharpen", "hue-shift", "posterize", "threshold", "vignette", "edges", "emboss", "solarize", "duotone", "colorize", "grain", "gamma", "sketch", "halftone"].map(String::from).to_vec() }, false, Some("grayscale")),
                FieldSpec::new("strength", "Intensity", "Blur sigma, brighten/contrast delta, hue degrees, posterize levels (2-64), threshold cut-off (0-255), sketch or halftone size, gamma value, solarize cut-off, or a percent for the rest. Blank picks a sensible value per effect", FieldKind::Number, false, None),
                FieldSpec::new("dark", "Dark Colour", "Shadows in duotone, and halftone dots", FieldKind::Color, false, Some("#1E1B4B")),
                FieldSpec::new("light", "Light Colour", "Highlights in duotone, halftone paper, and the colorize tint", FieldKind::Color, false, Some("#FDBA74")),
            ],
            outputs: vec![FieldSpec::new("file", "Filtered Image", "Resulting PNG image", FieldKind::File { accept: vec!["image/png".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide an input image file".into()))?;
        let mut img = load_image(&file.bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let effect = input.param("effect").unwrap_or("grayscale");
        let default_strength = match effect {
            "sepia" | "sharpen" => 100.0,
            "hue-shift" => 90.0,
            "posterize" => 4.0,
            "threshold" => 128.0,
            "vignette" => 60.0,
            other => images_more::EFFECTS.iter().find(|e| e.0 == other).map_or(15.0, |e| e.1),
        };
        let strength = input.param_f64("strength", default_strength)?;
        match effect {
            "grayscale" => img = img.grayscale(),
            "invert" => img.invert(),
            "blur" => img = img.blur((strength as f32).clamp(0.5, 30.0)),
            "brighten" => img = img.brighten((strength as i32).clamp(-100, 100)),
            "contrast" => img = img.adjust_contrast((strength as f32).clamp(-100.0, 100.0)),
            "hue-shift" => img = img.huerotate((strength as i32).rem_euclid(360)),
            "sharpen" => img = img.unsharpen((strength as f32 / 50.0).clamp(0.2, 10.0), 0),
            "sepia" | "posterize" | "threshold" | "vignette" => {
                let mut rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let (cx, cy) = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
                let radius_sq = (cx * cx + cy * cy).max(1.0);
                let amount = (strength / 100.0).clamp(0.0, 1.0);
                let step = 255.0 / (strength.round().clamp(2.0, 64.0) - 1.0);
                for (x, y, p) in rgba.enumerate_pixels_mut() {
                    let [r, g, b] = [p[0] as f64, p[1] as f64, p[2] as f64];
                    let out = match effect {
                        "sepia" => {
                            let tone = [
                                0.393 * r + 0.769 * g + 0.189 * b,
                                0.349 * r + 0.686 * g + 0.168 * b,
                                0.272 * r + 0.534 * g + 0.131 * b,
                            ];
                            [r + (tone[0] - r) * amount, g + (tone[1] - g) * amount, b + (tone[2] - b) * amount]
                        }
                        "posterize" => [r, g, b].map(|c| (c / step).round() * step),
                        "threshold" => {
                            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            [if luma >= strength { 255.0 } else { 0.0 }; 3]
                        }
                        _ => {
                            let d_sq = (x as f64 - cx).powi(2) + (y as f64 - cy).powi(2);
                            let k = 1.0 - amount * d_sq / radius_sq;
                            [r * k, g * k, b * k]
                        }
                    };
                    for (i, c) in out.iter().enumerate() {
                        p[i] = c.round().clamp(0.0, 255.0) as u8;
                    }
                }
                img = DynamicImage::ImageRgba8(rgba);
            }
            other => img = DynamicImage::ImageRgba8(images_more::effect(&img.to_rgba8(), other, strength, color_param(&input, "dark", "#1E1B4B")?, color_param(&input, "light", "#FDBA74")?)?),
        }
        let bytes = encode_image(&img, "png", 90)?;
        let stem = file.name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&file.name);
        Ok(ToolOutput::text_only(format!("Applied `{effect}` filter to {} ({} B)", file.name, bytes.len()))
            .with_meta("effect", effect)
            .with_file(FilePayload { name: format!("{stem}-{effect}.png"), mime: "image/png".into(), bytes }))
    }
}

pub struct ImageInfoTool;

impl Tool for ImageInfoTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "image-info",
            name: "Image Inspector",
            category: ToolCategory::Images,
            description: "Inspect image dimensions, megapixels, aspect ratio, color depth, format, and byte size.",
            keywords: &["image", "info", "metadata", "dimensions", "aspect", "inspect"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "Image File", "PNG, JPEG, WebP, GIF, BMP, or TIFF file", FieldKind::File { accept: image_accept() }, true, None)],
            outputs: vec![FieldSpec::new("text", "Image Report", "Detected dimensions and properties", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide an image file to inspect".into()))?;
        let fmt = image::guess_format(&file.bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let img = load_image(&file.bytes).map_err(|e| ToolError::ProcessingError(e.to_string()))?;
        let (w, h) = img.dimensions();
        let g = gcd(w, h).max(1);
        let mp = (w as f64 * h as f64) / 1_000_000.0;
        let report = format!(
            "File        : {}\nFormat      : {:?}\nDimensions  : {w} × {h} px\nAspect Ratio: {}:{} ({:.3})\nMegapixels  : {:.2} MP\nColor Type  : {:?}\nFile Size   : {} bytes",
            file.name, fmt, w / g, h / g, w as f64 / h.max(1) as f64, mp, img.color(), file.bytes.len()
        );
        Ok(ToolOutput::text_only(report)
            .with_meta("dimensions", format!("{w}x{h}"))
            .with_meta("bytes", file.bytes.len().to_string()))
    }
}

pub struct ImageBase64Tool;

impl Tool for ImageBase64Tool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "image-base64",
            name: "Image to Base64 Data URI",
            category: ToolCategory::Images,
            description: "Convert PNG, JPEG, or WebP images into ready-to-embed `data:image/...;base64,...` URIs and `<img>` snippets.",
            keywords: &["image", "base64", "data-uri", "embed", "html", "css"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("files", "Image File", "PNG, JPEG, WebP, GIF, BMP, or TIFF file", FieldKind::File { accept: image_accept() }, true, None)],
            outputs: vec![FieldSpec::new("text", "Data URI", "Base64 Data URI string", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| ToolError::InvalidInput("provide an image file".into()))?;
        if file.bytes.is_empty() {
            return Err(ToolError::InvalidInput("image file is empty".into()));
        }
        let mime = match image::guess_format(&file.bytes) {
            Ok(ImageFormat::Png) => "image/png",
            Ok(ImageFormat::Jpeg) => "image/jpeg",
            Ok(ImageFormat::WebP) => "image/webp",
            _ => if file.mime.is_empty() { "application/octet-stream" } else { file.mime.as_str() },
        };
        let uri = format!("data:{mime};base64,{}", STANDARD.encode(&file.bytes));
        let preview = format!("<img src=\"{uri}\" alt=\"{}\" style=\"max-width:100%;max-height:240px;border-radius:8px;\" />", file.name.replace('"', ""));
        Ok(ToolOutput::text_only(uri.clone())
            .with_html(preview)
            .with_meta("mime", mime)
            .with_meta("uri_chars", uri.len().to_string()))
    }
}

pub struct SvgPlaceholderTool;

impl Tool for SvgPlaceholderTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "svg-placeholder",
            name: "SVG Placeholder Generator",
            category: ToolCategory::Images,
            description: "Generate crisp, customizable SVG placeholder graphics with dimensions, colors, and labels for wireframes.",
            keywords: &["svg", "placeholder", "mockup", "wireframe", "banner", "image"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "FerrisKit 800×400",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("width", "Width (px)", "SVG width", FieldKind::Number, false, Some("640")),
                FieldSpec::new("height", "Height (px)", "SVG height", FieldKind::Number, false, Some("320")),
                FieldSpec::new("bg", "Background Color", "Hex background color", FieldKind::Color, false, Some("#1E1D1A")),
                FieldSpec::new("fg", "Text Color", "Hex foreground text color", FieldKind::Color, false, Some("#F5F3EE")),
            ],
            outputs: vec![FieldSpec::new("html", "SVG Preview", "Live rendered SVG + downloadable .svg", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let w = input.param_usize("width", 640)?.clamp(16, 4096);
        let h = input.param_usize("height", 320)?.clamp(16, 4096);
        let bg = sanitize_svg_attr(input.param("bg").unwrap_or("#1E1D1A"));
        let fg = sanitize_svg_attr(input.param("fg").unwrap_or("#F5F3EE"));
        let raw_label = input.text.as_deref().unwrap_or("").trim();
        let label = if raw_label.is_empty() { format!("{w} × {h}") } else { raw_label.to_string() };
        let esc_label = label.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let font_size = (w.min(h) / 10).clamp(14, 64);

        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n  <rect width=\"100%\" height=\"100%\" rx=\"12\" fill=\"{bg}\" />\n  <text x=\"50%\" y=\"50%\" dominant-baseline=\"middle\" text-anchor=\"middle\" fill=\"{fg}\" font-family=\"ui-monospace, SFMono-Regular, monospace\" font-size=\"{font_size}\" font-weight=\"600\">{esc_label}</text>\n</svg>"
        );
        let bytes = svg.as_bytes().to_vec();
        Ok(ToolOutput::text_only(svg.clone())
            .with_html(format!("<div style=\"max-width:100%;overflow:auto;\">{svg}</div>"))
            .with_meta("dimensions", format!("{w}x{h}"))
            .with_file(FilePayload { name: format!("placeholder-{w}x{h}.svg"), mime: "image/svg+xml".into(), bytes }))
    }
}

fn sanitize_svg_attr(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '-' | '_' | '(' | ')' | ',' | ' ' | '%' | '.')).collect()
}

fn format_ext_mime(target: &str) -> Result<(&'static str, &'static str), ToolError> {
    match target {
        "png" => Ok(("png", "image/png")),
        "jpeg" | "jpg" => Ok(("jpg", "image/jpeg")),
        "webp" => Ok(("webp", "image/webp")),
        other => Err(ToolError::UnsupportedFormat(format!("unsupported image target format `{other}`"))),
    }
}

/// Decodes a picture and turns it upright: phones store photos sideways with an EXIF note to rotate them.
pub(crate) fn load_image(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    Limits::default().reserve(decoder.total_bytes())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

pub(crate) fn encode_image(img: &DynamicImage, ext: &str, quality: u8) -> Result<Vec<u8>, ToolError> {
    let mut out_bytes = Vec::new();
    match ext {
        "png" => img.write_to(&mut Cursor::new(&mut out_bytes), ImageFormat::Png).map_err(|e| ToolError::ProcessingError(format!("PNG encode failed: {e}")))?,
        "jpg" => {
            let rgb = img.to_rgb8();
            let mut encoder = JpegEncoder::new_with_quality(&mut out_bytes, quality);
            encoder.encode_image(&rgb).map_err(|e| ToolError::ProcessingError(format!("JPEG encode failed: {e}")))?;
        }
        "webp" => img.write_to(&mut Cursor::new(&mut out_bytes), ImageFormat::WebP).map_err(|e| ToolError::ProcessingError(format!("WebP encode failed: {e}")))?,
        _ => return Err(ToolError::UnsupportedFormat(format!("unsupported format `{ext}`"))),
    }
    Ok(out_bytes)
}

fn parse_optional_dim(raw: Option<&str>, field: &str) -> Result<Option<u32>, ToolError> {
    match raw {
        Some(v) if !v.trim().is_empty() => {
            let n = v.trim().parse::<u32>().map_err(|_| ToolError::InvalidInput(format!("`{field}` must be a positive integer")))?;
            if n == 0 || n > 16_384 {
                return Err(ToolError::InvalidInput(format!("`{field}` must be between 1 and 16384")));
            }
            Ok(Some(n))
        }
        _ => Ok(None),
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    fn sample_png(w: u32, h: u32) -> FilePayload {
        let img = ImageBuffer::from_fn(w, h, |x, y| Rgba([(x * 8) as u8, (y * 8) as u8, 200, 255]));
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png).unwrap();
        FilePayload { name: "demo.png".into(), mime: "image/png".into(), bytes: buf }
    }

    #[test]
    fn image_suite_convert_transform_filter_info_svg() {
        let f = sample_png(32, 16);
        let webp = ImageConvertTool.execute(ToolInput::default().with_file(f.clone()).with_param("format", "webp").with_param("width", "16")).unwrap();
        assert_eq!(webp.metadata.get("output_dimensions").map(String::as_str), Some("16x8"));

        let rot = ImageTransformTool.execute(ToolInput::default().with_file(f.clone()).with_param("rotate", "90")).unwrap();
        assert_eq!(rot.metadata.get("output_dimensions").map(String::as_str), Some("16x32"));

        let filt = ImageFilterTool.execute(ToolInput::default().with_file(f.clone()).with_param("effect", "grayscale")).unwrap();
        assert!(!filt.files[0].bytes.is_empty());

        let info = ImageInfoTool.execute(ToolInput::default().with_file(f.clone())).unwrap();
        assert!(info.text.unwrap().contains("2:1"));

        let b64 = ImageBase64Tool.execute(ToolInput::default().with_file(f)).unwrap();
        assert!(b64.text.unwrap().starts_with("data:image/png;base64,"));

        let svg = SvgPlaceholderTool.execute(ToolInput::from_text("Banner").with_param("width", "400").with_param("height", "200")).unwrap();
        assert!(svg.text.unwrap().contains("<svg"));
    }
}
