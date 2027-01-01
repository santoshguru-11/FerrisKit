use crate::tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata,
    ToolOutput, ToolSchema,
};
use crate::tools::images::{encode_image, load_image, image_accept};
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, Delay, DynamicImage, Frame, GenericImageView, Rgba, RgbaImage};
use std::collections::HashMap;
use std::io::Cursor;
use std::time::Duration;

/// Largest canvas these tools will allocate (100 megapixels = 400 MB RGBA).
const MAX_CANVAS_PIXELS: u64 = 100_000_000;
const MAX_GIF_PIXELS: u64 = 200_000_000;

fn err(msg: impl Into<String>) -> ToolError {
    ToolError::InvalidInput(msg.into())
}

fn failed(e: impl std::fmt::Display) -> ToolError {
    ToolError::ProcessingError(e.to_string())
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

pub(super) fn decode(file: &FilePayload) -> Result<DynamicImage, ToolError> {
    if file.bytes.is_empty() {
        return Err(err(format!("image `{}` is empty", file.name)));
    }
    load_image(&file.bytes).map_err(|e| ToolError::ProcessingError(format!("failed to decode `{}`: {e}", file.name)))
}

pub(super) fn first_image(input: &ToolInput) -> Result<(&FilePayload, DynamicImage), ToolError> {
    let file = input.files.first().ok_or_else(|| err("provide an input image file"))?;
    Ok((file, decode(file)?))
}

pub(super) fn new_canvas(w: u64, h: u64, fill: Rgba<u8>) -> Result<RgbaImage, ToolError> {
    if w == 0 || h == 0 || w > 65_535 || h > 65_535 || w * h > MAX_CANVAS_PIXELS {
        return Err(err(format!("output would be {w}x{h} px, which is outside the supported size")));
    }
    Ok(RgbaImage::from_pixel(w as u32, h as u32, fill))
}

/// Parses `#RGB`, `#RRGGBB`, `#RRGGBBAA`, or `transparent`.
fn parse_color(raw: &str) -> Result<Rgba<u8>, ToolError> {
    let s = raw.trim().trim_start_matches('#');
    if s.eq_ignore_ascii_case("transparent") {
        return Ok(Rgba([0, 0, 0, 0]));
    }
    let bad = || err(format!("`{raw}` is not a colour (use #RGB, #RRGGBB, #RRGGBBAA, or transparent)"));
    if !s.is_ascii() {
        return Err(bad());
    }
    let full = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect() } else { s.to_string() };
    let bytes = hex::decode(&full).map_err(|_| bad())?;
    match bytes[..] {
        [r, g, b] => Ok(Rgba([r, g, b, 255])),
        [r, g, b, a] => Ok(Rgba([r, g, b, a])),
        _ => Err(bad()),
    }
}

pub(super) fn color_param(input: &ToolInput, key: &str, default: &str) -> Result<Rgba<u8>, ToolError> {
    parse_color(input.param(key).filter(|v| !v.trim().is_empty()).unwrap_or(default))
}

pub(super) fn png_payload(img: RgbaImage, name: String) -> Result<FilePayload, ToolError> {
    let bytes = encode_image(&DynamicImage::ImageRgba8(img), "png", 90)?;
    Ok(FilePayload { name, mime: "image/png".into(), bytes })
}

pub(super) fn flatten_onto(img: &DynamicImage, background: Rgba<u8>) -> DynamicImage {
    if !img.color().has_alpha() {
        return img.clone();
    }
    let mut base = RgbaImage::from_pixel(img.width(), img.height(), background);
    imageops::overlay(&mut base, &img.to_rgba8(), 0, 0);
    DynamicImage::ImageRgba8(base)
}

pub(super) fn image_field(label: &str, desc: &str) -> FieldSpec {
    FieldSpec::new("files", label, desc, FieldKind::File { accept: image_accept() }, true, None)
}

pub(super) fn images_field(label: &str, desc: &str) -> FieldSpec {
    FieldSpec::new("files", label, desc, FieldKind::FileList { accept: image_accept() }, true, None)
}

fn select(options: &[&str]) -> FieldKind {
    FieldKind::Select { options: options.iter().map(|s| s.to_string()).collect() }
}

fn number(name: &str, label: &str, desc: &str, default: Option<&str>) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::Number, false, default)
}

fn choice(name: &str, label: &str, desc: &str, options: &[&str]) -> FieldSpec {
    FieldSpec::new(name, label, desc, select(options), false, options.first().copied())
}

fn color(name: &str, label: &str, desc: &str, default: &str) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::Color, false, Some(default))
}

fn image_out(label: &str) -> Vec<FieldSpec> {
    vec![FieldSpec::new("file", label, "Downloadable image", FieldKind::File { accept: vec!["image/png".into()] }, true, None)]
}

fn meta(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    keywords: &'static [&'static str],
    aliases: &'static [ToolAlias],
) -> ToolMetadata {
    ToolMetadata { id, name, category: ToolCategory::Images, description, keywords, aliases, supports_stdin: false, heavy_native: true, sample_input: "" }
}

const POSITIONS: &[&str] = &[
    "bottom-right", "bottom-left", "bottom-center", "top-right", "top-left", "top-center", "center", "tile",
];

/// Top-left corner for an item placed at a named position inside a canvas.
fn place(position: &str, canvas: (u32, u32), item: (u32, u32), margin: i64) -> Result<(i64, i64), ToolError> {
    let (cw, ch, iw, ih) = (canvas.0 as i64, canvas.1 as i64, item.0 as i64, item.1 as i64);
    let (mid_x, mid_y) = ((cw - iw) / 2, (ch - ih) / 2);
    let (right, bottom) = (cw - iw - margin, ch - ih - margin);
    Ok(match position {
        "top-left" => (margin, margin),
        "top-center" => (mid_x, margin),
        "top-right" => (right, margin),
        "center" => (mid_x, mid_y),
        "bottom-left" => (margin, bottom),
        "bottom-center" => (mid_x, bottom),
        "bottom-right" => (right, bottom),
        other => return Err(err(format!("unsupported position `{other}`"))),
    })
}

/// Overlays `item` once at `position`, or repeatedly across the canvas for `tile`.
fn stamp(base: &mut RgbaImage, item: &RgbaImage, position: &str, margin: i64) -> Result<(), ToolError> {
    if position == "tile" {
        let step_x = (item.width() as i64 + margin.max(8) * 2) as usize;
        let step_y = (item.height() as i64 + margin.max(8) * 2) as usize;
        for y in (0..base.height() as i64).step_by(step_y) {
            for x in (0..base.width() as i64).step_by(step_x) {
                imageops::overlay(base, item, x, y);
            }
        }
        return Ok(());
    }
    let (x, y) = place(position, base.dimensions(), item.dimensions(), margin)?;
    imageops::overlay(base, item, x, y);
    Ok(())
}

fn apply_opacity(img: &mut RgbaImage, percent: f64) {
    let k = (percent / 100.0).clamp(0.0, 1.0);
    for p in img.pixels_mut() {
        p[3] = (p[3] as f64 * k).round() as u8;
    }
}

pub struct ImageCompressTool;

impl Tool for ImageCompressTool {
    fn metadata(&self) -> ToolMetadata {
        meta("image-compress", "Image Compressor", "Shrink images to JPEG by quality, or automatically hit a target size in KB by lowering quality and then dimensions.", &["image", "compress", "reduce", "size", "kb", "optimize", "target", "jpeg"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                image_field("Source Image", "Image to compress (transparency becomes the background colour)"),
                number("target_kb", "Target Size (KB)", "Optional maximum output size; overrides quality", None),
                number("quality", "JPEG Quality (1-100)", "Used when no target size is set", Some("75")),
                number("max_width", "Max Width (px)", "Optional: downscale wider images first", None),
                color("background", "Background", "Colour behind transparent areas", "#FFFFFF"),
            ],
            outputs: image_out("Compressed Image"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, img) = first_image(&input)?;
        let mut img = flatten_onto(&img, color_param(&input, "background", "#FFFFFF")?);
        let max_width = input.param_usize("max_width", 0)? as u32;
        if max_width > 0 && img.width() > max_width {
            img = img.resize(max_width, u32::MAX, FilterType::Lanczos3);
        }
        let target = input.param_f64("target_kb", 0.0)?;
        if target < 0.0 || !target.is_finite() {
            return Err(err("target_kb must be a positive number"));
        }
        let (bytes, quality) = if target > 0.0 {
            let limit = (target * 1024.0) as usize;
            loop {
                // Highest quality that fits: size grows with quality, so binary search.
                let (mut lo, mut hi, mut best) = (20u8, 95u8, None);
                while lo <= hi {
                    let mid = lo + (hi - lo) / 2;
                    let bytes = encode_image(&img, "jpg", mid)?;
                    if bytes.len() <= limit {
                        best = Some((bytes, mid));
                        lo = mid + 1;
                    } else {
                        hi = mid - 1;
                    }
                }
                if let Some(found) = best {
                    break found;
                }
                if img.width().max(img.height()) <= 16 {
                    return Err(err(format!("cannot compress this image below {target} KB")));
                }
                img = img.resize((img.width() * 4 / 5).max(1), (img.height() * 4 / 5).max(1), FilterType::Lanczos3);
            }
        } else {
            let q = input.param_usize("quality", 75)?.clamp(1, 100) as u8;
            (encode_image(&img, "jpg", q)?, q)
        };
        let (w, h) = img.dimensions();
        let saved = 100.0 - bytes.len() as f64 * 100.0 / file.bytes.len() as f64;
        let verdict = if saved >= 0.0 { format!("{saved:.1}% smaller") } else { format!("{:.1}% larger than the original", -saved) };
        Ok(ToolOutput::text_only(format!("Compressed {} from {} B to {} B ({verdict}, {w}x{h}, quality {quality})", file.name, file.bytes.len(), bytes.len()))
            .with_meta("input_bytes", file.bytes.len().to_string())
            .with_meta("output_bytes", bytes.len().to_string())
            .with_meta("quality", quality.to_string())
            .with_meta("output_dimensions", format!("{w}x{h}"))
            .with_file(FilePayload { name: format!("{}-compressed.jpg", stem(&file.name)), mime: "image/jpeg".into(), bytes }))
    }
}

/// Thickens a shape by `radius` on every side, with smooth edges.
pub(super) fn grow(shape: &[f32], w: usize, radius: f32) -> Vec<f32> {
    // Distance to the nearest ink in the same column, from a pass down and a pass up.
    let mut column: Vec<f32> = shape.iter().map(|c| if *c >= 0.5 { 0.0 } else { f32::INFINITY }).collect();
    for i in w..column.len() {
        column[i] = column[i].min(column[i - w] + 1.0);
    }
    for i in (0..column.len().saturating_sub(w)).rev() {
        column[i] = column[i].min(column[i + w] + 1.0);
    }
    let reach = radius.ceil() as usize;
    (0..shape.len())
        .map(|i| {
            let (row, x) = (i / w * w, i % w);
            let near = (x.saturating_sub(reach)..=(x + reach).min(w - 1)).map(|k| (k as f32 - x as f32).powi(2) + column[row + k].powi(2)).fold(f32::INFINITY, f32::min);
            (radius + 0.5 - near.sqrt()).clamp(0.0, 1.0).max(shape[i])
        })
        .collect()
}

/// Renders text (multi-line) onto a tight transparent canvas.
pub(super) fn render_text(text: &str, size: f32, fill: Rgba<u8>, outline: Option<Rgba<u8>>) -> Result<RgbaImage, ToolError> {
    // ponytail: one embedded Latin/Greek/Cyrillic font; add a font upload field if other scripts are needed.
    let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).map_err(failed)?;
    let scaled = font.as_scaled(PxScale::from(size));
    let pad = (size / 14.0).ceil().max(1.0);
    let line_height = scaled.height() + scaled.line_gap();
    let (mut glyphs, mut width, mut rows) = (Vec::new(), 0f32, 0u32);
    for line in text.lines() {
        let mut x = pad;
        let mut previous = None;
        for ch in line.chars().filter(|c| !c.is_control()) {
            let id = scaled.glyph_id(ch);
            if id.0 == 0 {
                return Err(err(format!("the built-in font has no glyph for `{ch}` (Latin, Greek, and Cyrillic are supported)")));
            }
            if let Some(prev) = previous {
                x += scaled.kern(prev, id);
            }
            glyphs.push(id.with_scale_and_position(size, point(x, pad + rows as f32 * line_height + scaled.ascent())));
            x += scaled.h_advance(id);
            previous = Some(id);
        }
        width = width.max(x);
        rows += 1;
    }
    let mut canvas = new_canvas((width + pad).ceil() as u64, (rows as f32 * line_height + pad * 2.0).ceil() as u64, Rgba([0, 0, 0, 0]))?;
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let mut coverage = vec![0f32; (w * h) as usize];
    for glyph in glyphs {
        if let Some(shape) = font.outline_glyph(glyph) {
            let b = shape.px_bounds();
            shape.draw(|gx, gy, c| {
                let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if (0..w).contains(&x) && (0..h).contains(&y) {
                    let cell = &mut coverage[(y * w + x) as usize];
                    *cell = (*cell + c).min(1.0);
                }
            });
        }
    }
    let mut paint = |color: Rgba<u8>, coverage: &[f32]| {
        for (p, c) in canvas.pixels_mut().zip(coverage).filter(|(_, c)| **c > 0.0) {
            image::Pixel::blend(p, &Rgba([color[0], color[1], color[2], (color[3] as f32 * c).round() as u8]));
        }
    };
    if let Some(edge) = outline {
        paint(edge, &grow(&coverage, w as usize, pad));
    }
    paint(fill, &coverage);
    Ok(canvas)
}

pub struct ImageTextTool;

impl Tool for ImageTextTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "image-text",
            "Add Text to Image",
            "Draw captions or text watermarks on an image with position, size, colour, outline, opacity, rotation-free tiling, and multi-line support.",
            &["image", "text", "caption", "watermark", "label", "overlay", "copyright"],
            &[ToolAlias { id: "image-text-watermark", description: "Tile a faint text watermark across an image", preset_params: &[("position", "tile"), ("opacity", "30")] }],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                image_field("Source Image", "Image to write on"),
                FieldSpec::new("caption", "Text", "Text to draw (use line breaks for several lines)", FieldKind::MultilineText, true, Some("Sample text")),
                choice("position", "Position", "Where to place the text", POSITIONS),
                number("size", "Font Size (px)", "Blank scales the text to the image width", None),
                color("color", "Text Colour", "Text fill colour", "#FFFFFF"),
                color("outline", "Outline Colour", "Outline colour, or `transparent` for none", "#000000"),
                number("opacity", "Opacity (%)", "1 to 100", Some("100")),
                number("margin", "Margin (px)", "Distance from the edges, or gap between tiles", Some("20")),
            ],
            outputs: image_out("Image with Text"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, img) = first_image(&input)?;
        let caption = input.param("caption").unwrap_or("").trim();
        if caption.is_empty() {
            return Err(err("enter some text to draw"));
        }
        let mut base = img.to_rgba8();
        let size = input.param_f64("size", (base.width() as f64 / 16.0).clamp(12.0, 400.0))?.clamp(4.0, 2000.0) as f32;
        let outline = color_param(&input, "outline", "#000000")?;
        let mut label = render_text(caption, size, color_param(&input, "color", "#FFFFFF")?, (outline[3] > 0).then_some(outline))?;
        apply_opacity(&mut label, input.param_f64("opacity", 100.0)?);
        stamp(&mut base, &label, input.param("position").unwrap_or("bottom-right"), input.param_usize("margin", 20)? as i64)?;
        let clipped = label.width() > base.width() || label.height() > base.height();
        let note = if clipped { " (text is larger than the image and was clipped; lower the font size)" } else { "" };
        Ok(ToolOutput::text_only(format!("Added text to {}{note}", file.name))
            .with_meta("font_size", format!("{size:.0}"))
            .with_file(png_payload(base, format!("{}-text.png", stem(&file.name)))?))
    }
}

pub struct ImageWatermarkTool;

impl Tool for ImageWatermarkTool {
    fn metadata(&self) -> ToolMetadata {
        meta("image-watermark", "Logo Watermark", "Overlay a logo image on a photo with position, scale, opacity, and tiling. The first file is the photo, the second the logo.", &["image", "watermark", "logo", "overlay", "brand", "stamp"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                images_field("Photo, then Logo", "Add the photo first and the logo second"),
                choice("position", "Position", "Where to place the logo", POSITIONS),
                number("scale", "Logo Width (%)", "Logo width as a percentage of the photo width", Some("20")),
                number("opacity", "Opacity (%)", "1 to 100", Some("70")),
                number("margin", "Margin (px)", "Distance from the edges, or gap between tiles", Some("20")),
            ],
            outputs: image_out("Watermarked Image"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let [photo, logo] = &input.files[..] else {
            return Err(err("provide exactly two images: the photo, then the logo"));
        };
        let mut base = decode(photo)?.to_rgba8();
        let scale = input.param_f64("scale", 20.0)?.clamp(1.0, 100.0);
        let width = ((base.width() as f64 * scale / 100.0).round() as u32).max(1);
        let mut mark = decode(logo)?.resize(width, base.height(), FilterType::Lanczos3).to_rgba8();
        apply_opacity(&mut mark, input.param_f64("opacity", 70.0)?);
        stamp(&mut base, &mark, input.param("position").unwrap_or("bottom-right"), input.param_usize("margin", 20)? as i64)?;
        Ok(ToolOutput::text_only(format!("Watermarked {} with {}", photo.name, logo.name))
            .with_meta("logo_size", format!("{}x{}", mark.width(), mark.height()))
            .with_file(png_payload(base, format!("{}-watermarked.png", stem(&photo.name)))?))
    }
}

pub struct ImageFrameTool;

impl Tool for ImageFrameTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "image-frame",
            "Border, Rounded Corners & Circle Crop",
            "Add a coloured border, round the corners, or crop to a circle with smooth transparent edges.",
            &["image", "border", "frame", "rounded", "corners", "circle", "crop", "avatar", "profile"],
            &[
                ToolAlias { id: "image-rounded", description: "Round image corners", preset_params: &[("shape", "rounded"), ("border", "0")] },
                ToolAlias { id: "image-circle", description: "Crop an image to a circle", preset_params: &[("shape", "circle"), ("border", "0")] },
            ],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                image_field("Source Image", "Image to frame"),
                choice("shape", "Shape", "Outer shape", &["rectangle", "rounded", "circle"]),
                number("border", "Border (px)", "Border width; 0 for none", Some("20")),
                color("color", "Border Colour", "Border colour", "#FFFFFF"),
                number("radius", "Corner Radius (px)", "For the rounded shape; blank uses 10% of the short side", None),
            ],
            outputs: image_out("Framed Image"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, img) = first_image(&input)?;
        let shape = input.param("shape").unwrap_or("rectangle");
        let border = input.param_usize("border", 20)?.min(10_000) as u32;
        let fill = color_param(&input, "color", "#FFFFFF")?;
        let mut pic = img.to_rgba8();
        if shape == "circle" {
            let side = pic.width().min(pic.height());
            let (x, y) = ((pic.width() - side) / 2, (pic.height() - side) / 2);
            pic = imageops::crop_imm(&pic, x, y, side, side).to_image();
        }
        let short = pic.width().min(pic.height()) as f64;
        let radius = match shape {
            "rectangle" => 0.0,
            "rounded" => input.param_f64("radius", short / 10.0)?.clamp(0.0, short / 2.0),
            "circle" => short / 2.0,
            other => return Err(err(format!("unsupported shape `{other}`"))),
        };
        round_corners(&mut pic, radius);
        let out = if border > 0 {
            let b = border as u64;
            let mut canvas = new_canvas(pic.width() as u64 + b * 2, pic.height() as u64 + b * 2, fill)?;
            let outer = if radius > 0.0 { radius + border as f64 } else { 0.0 };
            round_corners(&mut canvas, outer);
            imageops::overlay(&mut canvas, &pic, border as i64, border as i64);
            canvas
        } else {
            pic
        };
        let (w, h) = out.dimensions();
        Ok(ToolOutput::text_only(format!("Framed {} -> {w}x{h} ({shape}, {border} px border)", file.name))
            .with_meta("output_dimensions", format!("{w}x{h}"))
            .with_file(png_payload(out, format!("{}-framed.png", stem(&file.name)))?))
    }
}

/// Fades alpha to zero outside a rounded rectangle, anti-aliased over one pixel.
pub(super) fn round_corners(img: &mut RgbaImage, radius: f64) {
    if radius <= 0.0 {
        return;
    }
    let (w, h) = (img.width() as f64, img.height() as f64);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
        let dx = (radius - px).max(px - (w - radius)).max(0.0);
        let dy = (radius - py).max(py - (h - radius)).max(0.0);
        let cover = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
        p[3] = (p[3] as f64 * cover).round() as u8;
    }
}

/// Lays images out on a grid whose columns and rows fit their largest members.
fn grid_layout(sizes: &[(u32, u32)], columns: usize, gap: u64) -> (u64, u64, Vec<(u64, u64)>, Vec<u64>, Vec<u64>) {
    let rows = sizes.len().div_ceil(columns);
    let (mut col_w, mut row_h) = (vec![0u64; columns], vec![0u64; rows]);
    for (i, (w, h)) in sizes.iter().enumerate() {
        col_w[i % columns] = col_w[i % columns].max(*w as u64);
        row_h[i / columns] = row_h[i / columns].max(*h as u64);
    }
    let origin = |spans: &[u64], n: usize| spans[..n].iter().sum::<u64>() + gap * (n as u64 + 1);
    let cells = (0..sizes.len()).map(|i| (origin(&col_w, i % columns), origin(&row_h, i / columns))).collect();
    (origin(&col_w, columns), origin(&row_h, rows), cells, col_w, row_h)
}

pub struct ImageCombineTool;

impl Tool for ImageCombineTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "image-combine",
            "Combine Images & Collage",
            "Join images side by side, stack them vertically, or build an even grid collage with a gap and background colour.",
            &["image", "combine", "merge", "join", "stitch", "collage", "grid", "screenshot", "contact-sheet"],
            &[ToolAlias { id: "image-collage", description: "Arrange images in an even grid collage", preset_params: &[("layout", "grid")] }],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                images_field("Images", "Two or more images, in order"),
                choice("layout", "Layout", "Side by side, stacked, or an even grid (grid crops images to one shape)", &["horizontal", "vertical", "grid"]),
                number("columns", "Grid Columns", "Blank picks a near-square grid", None),
                number("gap", "Gap (px)", "Space between and around images", Some("10")),
                color("background", "Background", "Gap colour, or `transparent`", "#FFFFFF"),
            ],
            outputs: image_out("Combined Image"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.len() < 2 {
            return Err(err("provide at least two images to combine"));
        }
        let mut images = input.files.iter().map(decode).collect::<Result<Vec<_>, _>>()?;
        let count = images.len();
        let columns = match input.param("layout").unwrap_or("horizontal") {
            "horizontal" => {
                // Match heights so the strip has clean edges.
                let h = images.iter().map(|i| i.height()).min().unwrap_or(1);
                images = images.into_iter().map(|i| if i.height() == h { i } else { i.resize(u32::MAX, h, FilterType::Lanczos3) }).collect();
                count
            }
            "vertical" => {
                let w = images.iter().map(|i| i.width()).min().unwrap_or(1);
                images = images.into_iter().map(|i| if i.width() == w { i } else { i.resize(w, u32::MAX, FilterType::Lanczos3) }).collect();
                1
            }
            "grid" => {
                let w = images.iter().map(|i| i.width()).min().unwrap_or(1);
                let h = images.iter().map(|i| i.height()).min().unwrap_or(1);
                images = images.into_iter().map(|i| i.resize_to_fill(w, h, FilterType::Lanczos3)).collect();
                match input.param_usize("columns", 0)? {
                    0 => (count as f64).sqrt().ceil() as usize,
                    n => n.min(count),
                }
            }
            other => return Err(err(format!("unsupported layout `{other}`"))),
        };
        let sizes: Vec<_> = images.iter().map(|i| i.dimensions()).collect();
        let (w, h, cells, ..) = grid_layout(&sizes, columns, input.param_usize("gap", 10)?.min(10_000) as u64);
        let mut canvas = new_canvas(w, h, color_param(&input, "background", "#FFFFFF")?)?;
        for (img, (x, y)) in images.iter().zip(cells) {
            imageops::overlay(&mut canvas, &img.to_rgba8(), x as i64, y as i64);
        }
        Ok(ToolOutput::text_only(format!("Combined {count} images into {w}x{h}"))
            .with_meta("images", count.to_string())
            .with_meta("output_dimensions", format!("{w}x{h}"))
            .with_file(png_payload(canvas, "combined.png".into())?))
    }
}

pub struct SpriteSheetTool;

impl Tool for SpriteSheetTool {
    fn metadata(&self) -> ToolMetadata {
        meta("sprite-sheet", "CSS Sprite Sheet", "Pack icons at their original size into one transparent PNG and generate matching CSS classes.", &["sprite", "sheet", "css", "icons", "atlas", "pack", "game"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                images_field("Icons", "One or more images; file names become class names"),
                number("columns", "Columns", "Blank picks a near-square sheet", None),
                number("gap", "Padding (px)", "Space around each sprite", Some("2")),
            ],
            outputs: image_out("Sprite Sheet"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.is_empty() {
            return Err(err("provide at least one image"));
        }
        let images = input.files.iter().map(decode).collect::<Result<Vec<_>, _>>()?;
        let columns = match input.param_usize("columns", 0)? {
            0 => (images.len() as f64).sqrt().ceil() as usize,
            n => n.min(images.len()),
        };
        let sizes: Vec<_> = images.iter().map(|i| i.dimensions()).collect();
        let (w, h, cells, ..) = grid_layout(&sizes, columns, input.param_usize("gap", 2)?.min(1000) as u64);
        let mut canvas = new_canvas(w, h, Rgba([0, 0, 0, 0]))?;
        let mut css = String::from(".sprite { background-image: url(\"sprites.png\"); background-repeat: no-repeat; display: inline-block; }\n");
        let mut used: HashMap<String, usize> = HashMap::new();
        for ((file, img), (x, y)) in input.files.iter().zip(&images).zip(cells) {
            imageops::overlay(&mut canvas, &img.to_rgba8(), x as i64, y as i64);
            let mut class: String = stem(&file.name).to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            let seen = used.entry(class.clone()).or_insert(0);
            *seen += 1;
            if *seen > 1 {
                class = format!("{class}-{seen}");
            }
            css.push_str(&format!(".sprite-{class} {{ width: {}px; height: {}px; background-position: -{x}px -{y}px; }}\n", img.width(), img.height()));
        }
        Ok(ToolOutput::text_only(css.clone())
            .with_meta("sprites", images.len().to_string())
            .with_meta("output_dimensions", format!("{w}x{h}"))
            .with_file(png_payload(canvas, "sprites.png".into())?)
            .with_file(FilePayload { name: "sprites.css".into(), mime: "text/css".into(), bytes: css.into_bytes() }))
    }
}

pub struct ImageSplitTool;

impl Tool for ImageSplitTool {
    fn metadata(&self) -> ToolMetadata {
        meta("image-split", "Split Image into Grid", "Cut an image into rows and columns of tiles without losing any pixels.", &["image", "split", "grid", "tiles", "slice", "carousel", "instagram"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                image_field("Source Image", "Image to cut up"),
                number("rows", "Rows", "1 to 50", Some("3")),
                number("columns", "Columns", "1 to 50", Some("3")),
            ],
            outputs: vec![FieldSpec::new("files", "Tiles", "PNG tiles in reading order", FieldKind::FileList { accept: vec!["image/png".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, img) = first_image(&input)?;
        let (rows, cols) = (input.param_usize("rows", 3)? as u32, input.param_usize("columns", 3)? as u32);
        let (w, h) = img.dimensions();
        if !(1..=50).contains(&rows) || !(1..=50).contains(&cols) || rows > h || cols > w {
            return Err(err("rows and columns must be 1 to 50 and no larger than the image"));
        }
        let cut = |size: u32, n: u32, i: u32| (size as u64 * i as u64 / n as u64) as u32;
        let mut out = ToolOutput::text_only(format!("Split {} ({w}x{h}) into {} tiles", file.name, rows * cols)).with_meta("tiles", (rows * cols).to_string());
        for r in 0..rows {
            for c in 0..cols {
                let (x, y) = (cut(w, cols, c), cut(h, rows, r));
                let tile = img.crop_imm(x, y, cut(w, cols, c + 1) - x, cut(h, rows, r + 1) - y);
                out = out.with_file(png_payload(tile.to_rgba8(), format!("{}-r{}-c{}.png", stem(&file.name), r + 1, c + 1))?);
            }
        }
        Ok(out)
    }
}

pub struct ImageRedactTool;

impl Tool for ImageRedactTool {
    fn metadata(&self) -> ToolMetadata {
        meta(
            "image-redact",
            "Redact or Pixelate Area",
            "Permanently cover, pixelate, or blur rectangular areas of an image. Use `solid` for secrets: pixelated or blurred text can sometimes be recovered.",
            &["image", "redact", "pixelate", "blur", "censor", "hide", "privacy", "mosaic"],
            &[ToolAlias { id: "image-pixelate", description: "Pixelate an area of an image", preset_params: &[("mode", "pixelate")] }],
        )
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                image_field("Source Image", "Image to redact"),
                FieldSpec::new("areas", "Areas", "One `x,y,width,height` per line in pixels, or `all`", FieldKind::MultilineText, true, None),
                choice("mode", "Mode", "How to hide the area", &["solid", "pixelate", "blur"]),
                number("strength", "Block Size / Blur (px)", "Pixel block size or blur radius", Some("16")),
                color("color", "Solid Colour", "Fill colour for solid mode", "#000000"),
            ],
            outputs: image_out("Redacted Image"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, img) = first_image(&input)?;
        let mut pic = img.to_rgba8();
        let (w, h) = pic.dimensions();
        let strength = input.param_usize("strength", 16)?.clamp(2, 500) as u32;
        let mut fill = color_param(&input, "color", "#000000")?;
        fill[3] = 255;
        let mode = input.param("mode").unwrap_or("solid");
        let spec = input.param("areas").unwrap_or("").trim();
        let mut areas = Vec::new();
        if spec.eq_ignore_ascii_case("all") {
            areas.push((0, 0, w, h));
        } else {
            for line in spec.split(['\n', ';']).map(str::trim).filter(|l| !l.is_empty()) {
                let nums = line.split(',').map(|n| n.trim().parse::<u32>()).collect::<Result<Vec<_>, _>>().map_err(|_| err(format!("`{line}` must be x,y,width,height in whole pixels")))?;
                let [x, y, aw, ah] = nums[..] else {
                    return Err(err(format!("`{line}` must have four numbers: x,y,width,height")));
                };
                if aw == 0 || ah == 0 || x >= w || y >= h {
                    return Err(err(format!("area `{line}` is empty or outside the {w}x{h} image")));
                }
                areas.push((x, y, aw.min(w - x), ah.min(h - y)));
            }
        }
        if areas.is_empty() {
            return Err(err("enter at least one area as x,y,width,height (or `all`)"));
        }
        for &(x, y, aw, ah) in &areas {
            let region = imageops::crop_imm(&pic, x, y, aw, ah).to_image();
            let patch = match mode {
                "solid" => RgbaImage::from_pixel(aw, ah, fill),
                "pixelate" => {
                    let small = imageops::resize(&region, aw.div_ceil(strength), ah.div_ceil(strength), FilterType::Triangle);
                    imageops::resize(&small, aw, ah, FilterType::Nearest)
                }
                "blur" => imageops::blur(&region, strength as f32),
                other => return Err(err(format!("unsupported mode `{other}`"))),
            };
            imageops::replace(&mut pic, &patch, x as i64, y as i64);
        }
        Ok(ToolOutput::text_only(format!("Redacted {} area(s) in {} ({mode})", areas.len(), file.name))
            .with_meta("areas", areas.len().to_string())
            .with_file(png_payload(pic, format!("{}-redacted.png", stem(&file.name)))?))
    }
}

pub struct ImagePaletteTool;

impl Tool for ImagePaletteTool {
    fn metadata(&self) -> ToolMetadata {
        meta("image-palette", "Dominant Colours", "Extract the dominant colours of an image as HEX codes with their share of the picture.", &["image", "palette", "dominant", "colors", "colours", "extract", "swatch", "hex"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![image_field("Source Image", "Image to analyse"), number("count", "Colours", "1 to 16", Some("6"))],
            outputs: vec![
                FieldSpec::new("text", "Palette", "HEX colours with coverage", FieldKind::MultilineText, true, None),
                FieldSpec::new("html", "Swatches", "Colour preview", FieldKind::HtmlPreview, false, None),
            ],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (_, img) = first_image(&input)?;
        let count = input.param_usize("count", 6)?.clamp(1, 16);
        let small = if img.width().max(img.height()) > 160 { img.thumbnail(160, 160) } else { img }.to_rgba8();
        let pixels: Vec<[u8; 3]> = small.pixels().filter(|p| p[3] >= 128).map(|p| [p[0], p[1], p[2]]).collect();
        if pixels.is_empty() {
            return Err(err("the image is fully transparent"));
        }
        let total = pixels.len() as f64;
        // Median cut: keep splitting the box with the widest channel range.
        let mut boxes = vec![pixels];
        while boxes.len() < count {
            let widest = |b: &Vec<[u8; 3]>| {
                (0..3)
                    .map(|c| {
                        let (lo, hi) = b.iter().fold((255u8, 0u8), |(lo, hi), p| (lo.min(p[c]), hi.max(p[c])));
                        (hi - lo, c)
                    })
                    .max()
                    .unwrap_or((0, 0))
            };
            let Some((i, (range, channel))) = boxes.iter().map(widest).enumerate().max_by_key(|(_, (range, _))| *range) else { break };
            if range == 0 {
                break;
            }
            let mut a = boxes.swap_remove(i);
            a.sort_unstable_by_key(|p| p[channel]);
            // Cut between distinct values so equal colours stay together.
            let mid = a[a.len() / 2][channel];
            let mut cut = a.partition_point(|p| p[channel] < mid);
            if cut == 0 {
                cut = a.partition_point(|p| p[channel] <= mid);
            }
            let b = a.split_off(cut);
            boxes.extend([a, b]);
        }
        boxes.sort_by_key(|b| std::cmp::Reverse(b.len()));
        let (mut text, mut html) = (String::new(), String::from("<div style=\"display:flex;flex-wrap:wrap;gap:8px\">"));
        for b in &boxes {
            let avg = |c: usize| (b.iter().map(|p| p[c] as u64).sum::<u64>() as f64 / b.len() as f64).round() as u8;
            let hex = format!("#{:02X}{:02X}{:02X}", avg(0), avg(1), avg(2));
            let share = b.len() as f64 * 100.0 / total;
            text.push_str(&format!("{hex}  {share:.1}%\n"));
            html.push_str(&format!("<div style=\"font:12px monospace;text-align:center\"><div style=\"width:72px;height:56px;border-radius:8px;border:1px solid #8884;background:{hex}\"></div>{hex}</div>"));
        }
        html.push_str("</div>");
        let mut out = ToolOutput::text_only(text.trim_end().to_string()).with_meta("colors", boxes.len().to_string());
        out.html = Some(html);
        Ok(out)
    }
}

pub struct ImageCompareTool;

impl Tool for ImageCompareTool {
    fn metadata(&self) -> ToolMetadata {
        meta("image-compare", "Image Diff", "Compare two same-size images pixel by pixel and highlight the differences in red.", &["image", "compare", "diff", "difference", "visual", "regression"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                images_field("Two Images", "Original first, changed version second"),
                number("tolerance", "Tolerance (0-255)", "Ignore channel differences up to this value", Some("8")),
            ],
            outputs: image_out("Difference Image"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let [first, second] = &input.files[..] else {
            return Err(err("provide exactly two images to compare"));
        };
        let (a, b) = (decode(first)?.to_rgba8(), decode(second)?.to_rgba8());
        if a.dimensions() != b.dimensions() {
            return Err(err(format!("image sizes differ: {}x{} and {}x{}; resize one first", a.width(), a.height(), b.width(), b.height())));
        }
        let tolerance = input.param_usize("tolerance", 8)?.min(255) as u8;
        let (mut changed, mut bounds) = (0u64, None::<(u32, u32, u32, u32)>);
        let diff = RgbaImage::from_fn(a.width(), a.height(), |x, y| {
            let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
            if (0..4).any(|c| p[c].abs_diff(q[c]) > tolerance) {
                changed += 1;
                let (x0, y0, x1, y1) = bounds.unwrap_or((x, y, x, y));
                bounds = Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)));
                Rgba([255, 0, 0, 255])
            } else {
                // Faded greyscale of the original keeps the context visible.
                let luma = (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) / 256;
                let v = (191 + luma / 4) as u8;
                Rgba([v, v, v, 255])
            }
        });
        let percent = changed as f64 * 100.0 / (a.width() as f64 * a.height() as f64);
        let area = bounds.map(|(x0, y0, x1, y1)| format!(", within x {x0}-{x1}, y {y0}-{y1}")).unwrap_or_default();
        let verdict = if changed == 0 { "No differences found".to_string() } else { format!("{changed} pixels differ ({percent:.2}%{area})") };
        Ok(ToolOutput::text_only(verdict)
            .with_meta("changed_pixels", changed.to_string())
            .with_meta("changed_percent", format!("{percent:.2}"))
            .with_file(png_payload(diff, "difference.png".into())?))
    }
}

pub struct GifMakerTool;

impl Tool for GifMakerTool {
    fn metadata(&self) -> ToolMetadata {
        meta("gif-maker", "GIF Maker", "Turn a series of images into an animated GIF with frame delay, looping, and size control.", &["gif", "animation", "animated", "maker", "frames", "slideshow"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                images_field("Frames", "Two or more images, in order"),
                number("delay", "Frame Delay (ms)", "20 to 60000, rounded to 10 ms", Some("500")),
                number("width", "Width (px)", "Blank keeps the first frame's width", None),
                number("loops", "Loops", "0 repeats forever", Some("0")),
            ],
            outputs: vec![FieldSpec::new("file", "Animated GIF", "Downloadable GIF", FieldKind::File { accept: vec!["image/gif".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        if input.files.len() < 2 {
            return Err(err("provide at least two images"));
        }
        let first = decode(&input.files[0])?;
        let width = match input.param_usize("width", 0)? {
            0 => first.width(),
            n => n.min(4096) as u32,
        };
        let height = ((first.height() as u64 * width as u64 / first.width().max(1) as u64).max(1)).min(u32::MAX as u64) as u32;
        if width > 4096 || height > 4096 || width as u64 * height as u64 * input.files.len() as u64 > MAX_GIF_PIXELS {
            return Err(err("the GIF would be too large; set a smaller width or use fewer frames"));
        }
        let delay = input.param_usize("delay", 500)?.clamp(20, 60_000) as u64;
        let loops = input.param_usize("loops", 0)?.min(u16::MAX as usize) as u16;
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new_with_speed(&mut bytes, 10);
            encoder.set_repeat(if loops == 0 { Repeat::Infinite } else { Repeat::Finite(loops) }).map_err(failed)?;
            for file in &input.files {
                let scaled = decode(file)?.resize(width, height, FilterType::Lanczos3).to_rgba8();
                let mut canvas = RgbaImage::new(width, height);
                imageops::overlay(&mut canvas, &scaled, (width as i64 - scaled.width() as i64) / 2, (height as i64 - scaled.height() as i64) / 2);
                encoder.encode_frame(Frame::from_parts(canvas, 0, 0, Delay::from_saturating_duration(Duration::from_millis(delay / 10 * 10)))).map_err(failed)?;
            }
        }
        Ok(ToolOutput::text_only(format!("Built a {width}x{height} GIF with {} frames ({} B)", input.files.len(), bytes.len()))
            .with_meta("frames", input.files.len().to_string())
            .with_meta("output_bytes", bytes.len().to_string())
            .with_file(FilePayload { name: "animation.gif".into(), mime: "image/gif".into(), bytes }))
    }
}

pub struct GifFramesTool;

impl Tool for GifFramesTool {
    fn metadata(&self) -> ToolMetadata {
        meta("gif-frames", "GIF Frame Extractor", "Extract every frame of an animated GIF as a full PNG and list frame timings.", &["gif", "frames", "extract", "split", "animation", "png"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("files", "Animated GIF", "GIF to split", FieldKind::File { accept: vec!["image/gif".into()] }, true, None),
                number("every", "Keep Every Nth Frame", "1 keeps all frames", Some("1")),
            ],
            outputs: vec![FieldSpec::new("files", "Frames", "PNG frames", FieldKind::FileList { accept: vec!["image/png".into()] }, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let file = input.files.first().ok_or_else(|| err("provide a GIF file"))?;
        let every = input.param_usize("every", 1)?.max(1);
        let decoder = GifDecoder::new(Cursor::new(&file.bytes)).map_err(|e| ToolError::ProcessingError(format!("`{}` is not a readable GIF: {e}", file.name)))?;
        let (mut total, mut duration, mut pixels, mut files) = (0usize, 0u64, 0u64, Vec::new());
        for frame in decoder.into_frames() {
            let frame = frame.map_err(failed)?;
            let (num, den) = frame.delay().numer_denom_ms();
            duration += (num / den.max(1)) as u64;
            pixels += frame.buffer().width() as u64 * frame.buffer().height() as u64;
            if pixels > MAX_GIF_PIXELS * 5 {
                return Err(err("this GIF is too large to extract"));
            }
            if total % every == 0 {
                files.push(png_payload(frame.into_buffer(), format!("{}-frame-{:04}.png", stem(&file.name), total + 1))?);
            }
            total += 1;
        }
        if files.is_empty() {
            return Err(err("the GIF contains no frames"));
        }
        let mut out = ToolOutput::text_only(format!("Extracted {} of {total} frames ({duration} ms in total)", files.len()))
            .with_meta("frames", total.to_string())
            .with_meta("duration_ms", duration.to_string());
        out.files = files;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> FilePayload {
        png_payload(RgbaImage::from_fn(w, h, |x, y| Rgba(f(x, y))), "a.png".into()).unwrap()
    }

    fn solid(w: u32, h: u32, c: [u8; 4]) -> FilePayload {
        png(w, h, move |_, _| c)
    }

    fn run(tool: &dyn Tool, files: Vec<FilePayload>, params: &[(&str, &str)]) -> Result<ToolOutput, ToolError> {
        let mut input = ToolInput { files, ..Default::default() };
        for (k, v) in params {
            input = input.with_param(*k, *v);
        }
        tool.execute(input)
    }

    fn pixels(out: &ToolOutput) -> RgbaImage {
        decode(&out.files[0]).unwrap().to_rgba8()
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn compress_hits_target_size() {
        let noisy = png(300, 300, |x, y| [(x * 7919 ^ y * 104_729) as u8, (x * y) as u8, (x ^ y) as u8, 255]);
        let out = run(&ImageCompressTool, vec![noisy.clone()], &[("target_kb", "10")]).unwrap();
        assert!(out.files[0].bytes.len() <= 10 * 1024);
        assert!(decode(&out.files[0]).is_ok());
        assert!(run(&ImageCompressTool, vec![noisy], &[("target_kb", "0.01")]).is_err());
    }

    #[test]
    fn text_is_drawn_and_missing_glyphs_are_rejected() {
        let out = run(&ImageTextTool, vec![solid(200, 80, [0, 0, 0, 255])], &[("caption", "Hi"), ("position", "center"), ("size", "40")]).unwrap();
        assert!(pixels(&out).pixels().any(|p| p[0] > 240 && p[1] > 240));
        assert!(run(&ImageTextTool, vec![solid(20, 20, RED)], &[("caption", "漢")]).is_err());
        assert!(run(&ImageTextTool, vec![solid(20, 20, RED)], &[("caption", " ")]).is_err());
    }

    #[test]
    fn watermark_lands_in_requested_corner() {
        let files = vec![solid(100, 100, RED), solid(10, 10, BLUE)];
        let out = pixels(&run(&ImageWatermarkTool, files, &[("scale", "10"), ("opacity", "100"), ("margin", "0")]).unwrap());
        assert_eq!(out.get_pixel(95, 95).0, BLUE);
        assert_eq!(out.get_pixel(85, 85).0, RED);
        assert!(run(&ImageWatermarkTool, vec![solid(9, 9, RED)], &[]).is_err());
    }

    #[test]
    fn frame_shapes() {
        let framed = pixels(&run(&ImageFrameTool, vec![solid(40, 20, RED)], &[("border", "5"), ("color", "#00F")]).unwrap());
        assert_eq!(framed.dimensions(), (50, 30));
        assert_eq!((framed.get_pixel(0, 0).0, framed.get_pixel(25, 15).0), (BLUE, RED));
        let circle = pixels(&run(&ImageFrameTool, vec![solid(40, 20, RED)], &[("shape", "circle"), ("border", "0")]).unwrap());
        assert_eq!(circle.dimensions(), (20, 20));
        assert_eq!((circle.get_pixel(0, 0)[3], circle.get_pixel(10, 10).0), (0, RED));
        assert!(run(&ImageFrameTool, vec![solid(4, 4, RED)], &[("color", "nope")]).is_err());
    }

    #[test]
    fn combine_split_and_sprites() {
        let files = vec![solid(10, 10, RED), solid(20, 20, BLUE)];
        let strip = pixels(&run(&ImageCombineTool, files.clone(), &[("gap", "0")]).unwrap());
        assert_eq!(strip.dimensions(), (20, 10));
        assert_eq!((strip.get_pixel(0, 0).0, strip.get_pixel(19, 9).0), (RED, BLUE));
        assert!(run(&ImageCombineTool, files[..1].to_vec(), &[]).is_err());

        let sheet = run(&SpriteSheetTool, files, &[("columns", "2"), ("gap", "0")]).unwrap();
        assert!(sheet.text.as_ref().unwrap().contains(".sprite-a-2 { width: 20px; height: 20px; background-position: -10px -0px; }"));

        let tiles = run(&ImageSplitTool, vec![solid(10, 7, RED)], &[("rows", "2"), ("columns", "3")]).unwrap();
        let area: u32 = tiles.files.iter().map(|f| decode(f).unwrap().dimensions()).map(|(w, h)| w * h).sum();
        assert_eq!((tiles.files.len(), area), (6, 70));
        assert!(run(&ImageSplitTool, vec![solid(2, 2, RED)], &[("rows", "0")]).is_err());
    }

    #[test]
    fn redact_only_touches_area() {
        let src = png(20, 20, |x, _| if x % 2 == 0 { RED } else { BLUE });
        for mode in ["solid", "pixelate", "blur"] {
            let out = pixels(&run(&ImageRedactTool, vec![src.clone()], &[("areas", "4,4,8,8"), ("mode", mode), ("strength", "8")]).unwrap());
            assert!(out.get_pixel(6, 6).0 != RED && out.get_pixel(7, 6).0 != BLUE, "{mode}");
            assert_eq!(out.get_pixel(2, 2).0, RED);
        }
        assert!(run(&ImageRedactTool, vec![src.clone()], &[("areas", "50,50,5,5")]).is_err());
        assert!(run(&ImageRedactTool, vec![src], &[]).is_err());
    }

    #[test]
    fn palette_and_compare() {
        let half = png(40, 40, |x, _| if x < 30 { RED } else { BLUE });
        let out = run(&ImagePaletteTool, vec![half.clone()], &[("count", "2")]).unwrap();
        assert_eq!(out.text.as_deref(), Some("#FF0000  75.0%\n#0000FF  25.0%"));
        let diff = run(&ImageCompareTool, vec![solid(40, 40, RED), half], &[]).unwrap();
        assert_eq!(diff.metadata["changed_pixels"], "400");
        assert!(run(&ImageCompareTool, vec![solid(4, 4, RED), solid(5, 5, RED)], &[]).is_err());
    }

    #[test]
    fn gif_round_trip() {
        let gif = run(&GifMakerTool, vec![solid(16, 16, RED), solid(16, 16, BLUE)], &[("delay", "200")]).unwrap();
        let frames = run(&GifFramesTool, gif.files.clone(), &[]).unwrap();
        assert_eq!((frames.files.len(), frames.metadata["duration_ms"].as_str()), (2, "400"));
        assert_eq!(decode(&frames.files[1]).unwrap().to_rgba8().get_pixel(8, 8).0, BLUE);
        assert!(run(&GifFramesTool, vec![solid(4, 4, RED)], &[]).is_err());
    }

    #[test]
    fn outline_has_no_gaps() {
        // One dot grows into a solid disc.
        let mut dot = vec![0.0; 21 * 21];
        dot[10 * 21 + 10] = 1.0;
        let disc = grow(&dot, 21, 8.0);
        assert!(disc.iter().enumerate().all(|(i, c)| { let d = ((i % 21) as f32 - 10.0).hypot((i / 21) as f32 - 10.0); if d <= 7.5 { *c == 1.0 } else { d < 8.5 || *c == 0.0 } }));
    }

    #[test]
    fn new_filters_and_formats() {
        use crate::tools::images::{ImageFilterTool, ImageInfoTool};
        let gray = solid(5, 5, [100, 100, 100, 255]);
        let px = |effect: &str, s: &str| pixels(&run(&ImageFilterTool, vec![gray.clone()], &[("effect", effect), ("strength", s)]).unwrap()).get_pixel(2, 2).0;
        assert_eq!(px("threshold", "128"), [0, 0, 0, 255]);
        assert_eq!(px("threshold", "50"), [255, 255, 255, 255]);
        assert_eq!(px("posterize", "2"), [0, 0, 0, 255]);
        assert_eq!(px("sepia", "100"), [135, 120, 94, 255]);
        assert_eq!(px("vignette", "100"), [100, 100, 100, 255]);
        for format in [image::ImageFormat::Bmp, image::ImageFormat::Tiff, image::ImageFormat::Gif] {
            let mut bytes = Vec::new();
            RgbaImage::from_pixel(6, 4, Rgba(RED)).write_to(&mut Cursor::new(&mut bytes), format).unwrap();
            let file = FilePayload { name: "x".into(), mime: String::new(), bytes };
            assert_eq!(run(&ImageInfoTool, vec![file], &[]).unwrap().metadata["dimensions"], "6x4");
        }
    }
}
