//! Image effects, backgrounds, mockups, memes, social sizes, batch work, and EXIF viewing.
use super::design_tools::render_svg;
use super::images::encode_image;
use super::images_edit::{color_param, decode, first_image, flatten_onto, grow, image_field, images_field, new_canvas, png_payload, render_text, round_corners};
use super::pdf_util::stem;
use super::util::*;
use crate::tool::{FieldKind, FieldSpec, FilePayload, Tool, ToolError, ToolInput, ToolOutput};
use image::imageops::{self, FilterType};
use image::{DynamicImage, Rgba, RgbaImage};
use std::collections::{HashSet, VecDeque};

fn color(name: &str, label: &str, desc: &str, default: &str) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::Color, false, Some(default))
}

fn luma(p: &Rgba<u8>) -> f64 {
    0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
}

fn byte(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

pub(super) const EFFECTS: [(&str, f64); 9] = [("edges", 100.0), ("emboss", 100.0), ("solarize", 128.0), ("duotone", 100.0), ("colorize", 100.0), ("grain", 20.0), ("gamma", 1.5), ("sketch", 8.0), ("halftone", 8.0)];

/// Effects for `image-filter` beyond the basic ones. Transparency is kept, except that halftone covers it.
pub(super) fn effect(src: &RgbaImage, name: &str, strength: f64, dark: Rgba<u8>, light: Rgba<u8>) -> Result<RgbaImage, ToolError> {
    let (w, h) = src.dimensions();
    let mut out = src.clone();
    let at = |x: i64, y: i64| luma(src.get_pixel(x.clamp(0, w as i64 - 1) as u32, y.clamp(0, h as i64 - 1) as u32));
    let mix = |a: Rgba<u8>, b: Rgba<u8>, t: f64| [0, 1, 2].map(|i| a[i] as f64 + (b[i] as f64 - a[i] as f64) * t);
    let amount = strength / 100.0;
    let soft = (name == "sketch").then(|| {
        let mut gray = DynamicImage::ImageRgba8(src.clone()).grayscale();
        gray.invert();
        gray.fast_blur(strength.clamp(0.5, 50.0) as f32).to_luma8()
    });
    if name == "halftone" {
        let cell = strength.round().clamp(3.0, 200.0);
        let (columns, rows) = ((w as f64 / cell).ceil() as usize, (h as f64 / cell).ceil() as usize);
        let mut sums = vec![(0.0, 0u32); columns * rows];
        for (x, y, p) in src.enumerate_pixels() {
            let s = &mut sums[(y as f64 / cell) as usize * columns + (x as f64 / cell) as usize];
            // Clear pixels count as paper.
            *s = (s.0 + 255.0 + (luma(p) - 255.0) * p[3] as f64 / 255.0, s.1 + 1);
        }
        for (x, y, p) in out.enumerate_pixels_mut() {
            let (cx, cy) = ((x as f64 / cell) as usize, (y as f64 / cell) as usize);
            let (sum, n) = sums[cy * columns + cx];
            // The dot's area matches how dark the cell is; 0.71 lets black cells fill their corners.
            let radius = (1.0 - sum / n.max(1) as f64 / 255.0).max(0.0).sqrt() * cell * 0.71;
            let d = (x as f64 + 0.5 - (cx as f64 + 0.5) * cell).hypot(y as f64 + 0.5 - (cy as f64 + 0.5) * cell);
            let c = mix(light, dark, (radius - d + 0.5).clamp(0.0, 1.0));
            *p = Rgba([byte(c[0]), byte(c[1]), byte(c[2]), 255]);
        }
        return Ok(out);
    }
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (i, j, v) = (x as i64, y as i64, [p[0] as f64, p[1] as f64, p[2] as f64]);
        let new = match name {
            "edges" => {
                let gx = at(i + 1, j - 1) + 2.0 * at(i + 1, j) + at(i + 1, j + 1) - at(i - 1, j - 1) - 2.0 * at(i - 1, j) - at(i - 1, j + 1);
                let gy = at(i - 1, j + 1) + 2.0 * at(i, j + 1) + at(i + 1, j + 1) - at(i - 1, j - 1) - 2.0 * at(i, j - 1) - at(i + 1, j - 1);
                [gx.hypot(gy) * amount; 3]
            }
            "emboss" => [128.0 + (at(i + 1, j + 1) - at(i - 1, j - 1)) * amount; 3],
            "solarize" => v.map(|c| if c >= strength { 255.0 - c } else { c }),
            "duotone" => mix(dark, light, luma(p) / 255.0),
            "colorize" => {
                let t = luma(p) / 127.5;
                let tint = if t < 1.0 { mix(Rgba([0, 0, 0, 255]), light, t) } else { mix(light, Rgba([255; 4]), t - 1.0) };
                [0, 1, 2].map(|k| v[k] + (tint[k] - v[k]) * amount.clamp(0.0, 1.0))
            }
            "grain" => {
                // Mixed from the position, so the same picture always gets the same grain.
                let mut n = (x as u64) << 32 | y as u64;
                n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                let noise = ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
                v.map(|c| c + noise * strength.clamp(0.0, 100.0) * 2.55)
            }
            "gamma" => v.map(|c| 255.0 * (c / 255.0).powf(1.0 / strength.clamp(0.1, 10.0))),
            "sketch" => {
                let b = soft.as_ref().map_or(0.0, |s| s.get_pixel(x, y)[0] as f64);
                [if b >= 255.0 { 255.0 } else { luma(p) * 255.0 / (255.0 - b) }; 3]
            }
            other => return unsupported("filter", other),
        };
        for k in 0..3 {
            p[k] = byte(new[k]);
        }
    }
    Ok(out)
}

tool! {
    EraseBackgroundTool, Images, "erase-background", "Background Color Remover",
    "Make a plain background see-through: white paper, a green screen, or any single colour. It works by colour, so busy backgrounds will not come off cleanly.",
    keywords: ["background", "remove", "transparent", "green screen", "chroma key", "signature", "white"],
    aliases: [
        ("remove-white-background", "Make a white background see-through", [("color", "#FFFFFF")]),
        ("remove-green-screen", "Remove a green screen", [("area", "everywhere"), ("tolerance", "35")]),
        ("signature-extract", "Lift a signature off paper", [("area", "ink")]),
    ],
    sample: "",
    inputs: [
        image_field("Image", "Picture with a plain background"),
        text_field("color", "Background Colour", "Such as #FFFFFF. `auto` reads it from the corners", Some("auto")),
        choice("area", "Remove From", "`edges` keeps matching colours inside the subject. `ink` keeps only dark marks, such as a signature", &["edges", "everywhere", "ink"]),
        number("tolerance", "Tolerance (%)", "0 to 100. Raise it if some background is left", Some("12")),
        number("softness", "Edge Softness (%)", "0 to 100", Some("8")),
    ],
    output: MultilineText "Summary",
    run: erase_background,
}

fn erase_background(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, img) = first_image(input)?;
    let mut img = img.to_rgba8();
    let (w, h) = img.dimensions();
    let background = match pick(input, "color", "auto") {
        "auto" => {
            let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| *img.get_pixel(x, y));
            // The middle values ignore one odd corner.
            let middle = |i: usize| { let mut v = corners.map(|p| p[i]); v.sort_unstable(); ((v[1] as u16 + v[2] as u16) / 2) as u8 };
            Rgba([middle(0), middle(1), middle(2), 255])
        }
        _ => color_param(input, "color", "#FFFFFF")?,
    };
    let (tolerance, softness) = (num(input, "tolerance", 12.0, 0.0, 100.0)? / 100.0, (num(input, "softness", 8.0, 0.0, 100.0)? / 100.0).max(0.001));
    let area = pick(input, "area", "edges");
    let paper = luma(&background).max(1.0);
    // 0 for the background, 1 for the subject.
    let keep = |p: &Rgba<u8>| {
        let distance = if area == "ink" { (paper - luma(p)).max(0.0) / paper } else { (0..3).map(|i| (p[i] as f64 - background[i] as f64).powi(2)).sum::<f64>().sqrt() / 441.68 };
        ((distance - tolerance) / softness).clamp(0.0, 1.0)
    };
    let mut reach = vec![area != "edges"; (w * h) as usize];
    match area {
        "edges" => {
            let mut queue: VecDeque<(u32, u32)> = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]).chain((0..h).flat_map(|y| [(0, y), (w - 1, y)])).collect();
            while let Some((x, y)) = queue.pop_front() {
                let i = (y * w + x) as usize;
                if reach[i] || keep(img.get_pixel(x, y)) >= 1.0 {
                    continue;
                }
                reach[i] = true;
                if x > 0 { queue.push_back((x - 1, y)) }
                if y > 0 { queue.push_back((x, y - 1)) }
                if x + 1 < w { queue.push_back((x + 1, y)) }
                if y + 1 < h { queue.push_back((x, y + 1)) }
            }
        }
        "everywhere" | "ink" => {}
        other => return unsupported("area", other),
    }
    let mut cleared = 0u64;
    for (_, p) in img.pixels_mut().enumerate().filter(|(i, _)| reach[*i]) {
        let k = keep(p);
        cleared += (k == 0.0) as u64;
        if k > 0.0 && k < 1.0 {
            // Takes the background's share out of edge pixels, so no coloured rim is left.
            for c in 0..3 {
                p[c] = byte((p[c] as f64 - background[c] as f64 * (1.0 - k)) / k);
            }
        }
        p[3] = byte(p[3] as f64 * k);
    }
    let share = cleared as f64 * 100.0 / (w as f64 * h as f64);
    let out = ToolOutput::text_only(format!("Cleared {share:.1}% of {} (background #{:02X}{:02X}{:02X})", file.name, background[0], background[1], background[2])).with_meta("cleared", format!("{share:.1}%"));
    let out = if cleared == 0 { out.with_meta("warning", "nothing matched; try a higher tolerance or set the colour yourself") } else { out };
    Ok(out.with_file(png_payload(img, format!("{}-cutout.png", stem(&file.name)))?))
}

tool! {
    ImageAsciiTool, Images, "image-ascii", "Image to ASCII Art",
    "Turn a picture into text characters for a README, terminal, or comment.",
    keywords: ["ascii", "art", "text", "terminal", "banner"],
    aliases: [],
    sample: "",
    inputs: [
        image_field("Image", "High-contrast pictures work best"),
        number("width", "Characters Wide", "10 to 400", Some("80")),
        choice("characters", "Characters", "Set to draw with", &["simple", "detailed", "blocks"]),
        choice("background", "Shown On", "Choose how the text will be displayed", &["dark", "light"]),
    ],
    output: MultilineText "ASCII Art",
    run: image_ascii,
}

fn image_ascii(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (_, img) = first_image(input)?;
    let columns = int(input, "width", 80, 10, 400)? as u32;
    let set: Vec<char> = match pick(input, "characters", "simple") {
        "simple" => " .:-=+*#%@",
        "detailed" => " .'`^\",:;Il!i><~+_-?][}{1)(|/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$",
        "blocks" => " ░▒▓█",
        other => return unsupported("characters", other),
    }.chars().collect();
    let dark = match pick(input, "background", "dark") { "dark" => true, "light" => false, other => return unsupported("background", other) };
    // Letters are about twice as tall as they are wide.
    let rows = (img.height() as f64 * columns as f64 / img.width() as f64 / 2.0).round().clamp(1.0, 2000.0) as u32;
    let empty = if dark { [0, 0, 0, 255] } else { [255; 4] };
    let small = flatten_onto(&img, Rgba(empty)).resize_exact(columns, rows, FilterType::Triangle).to_rgba8();
    let lines: Vec<String> = small.rows().map(|row| {
        let line: String = row.map(|p| { let v = luma(p) / 255.0; set[((if dark { v } else { 1.0 - v }) * (set.len() - 1) as f64).round() as usize] }).collect();
        line.trim_end().to_string()
    }).collect();
    Ok(ToolOutput::text_only(lines.join("\n")).with_meta("size", format!("{columns}x{rows}")))
}

tool! {
    ImageMockupTool, Images, "image-mockup", "Device & Window Mockup",
    "Put a screenshot inside a browser, Mac or Windows window, phone, or laptop frame on a coloured background.",
    keywords: ["mockup", "screenshot", "browser", "phone", "laptop", "window", "frame", "device"],
    aliases: [
        ("browser-mockup", "Put a screenshot in a browser window", [("frame", "browser")]),
        ("phone-mockup", "Put a screenshot in a phone", [("frame", "phone")]),
        ("laptop-mockup", "Put a screenshot in a laptop", [("frame", "laptop")]),
        ("mac-window", "Put a screenshot in a Mac window", [("frame", "mac")]),
        ("windows-window", "Put a screenshot in a Windows window", [("frame", "windows")]),
    ],
    sample: "",
    inputs: [
        image_field("Screenshot", "Picture to frame"),
        choice("frame", "Frame", "Where the picture goes", &["browser", "mac", "windows", "phone", "laptop"]),
        color("background", "Background", "Colour around the frame, or `transparent`", "#FED7AA"),
        number("padding", "Padding (%)", "Space around the frame, 0 to 50", Some("8")),
        text_field("title", "Title or Address", "Shown in the window bar", Some("example.com")),
        choice("theme", "Window Bar", "Light or dark", &["light", "dark"]),
    ],
    output: MultilineText "Summary",
    run: image_mockup,
}

fn image_mockup(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, img) = first_image(input)?;
    let mut shot = img.to_rgba8();
    let (w, h) = (shot.width() as f64, shot.height() as f64);
    let frame = pick(input, "frame", "browser");
    let (bar, text, field) = match pick(input, "theme", "light") { "light" => ("#E7E5E4", "#44403C", "#FFFFFF"), "dark" => ("#292524", "#D6D3D1", "#44403C"), other => return unsupported("theme", other) };
    let background = color_param(input, "background", "#FED7AA")?;
    let pad = w.max(h) * num(input, "padding", 8.0, 0.0, 50.0)? / 100.0;
    // Parts grow with the picture, so a 4K screenshot and an icon both look right.
    let u = (w / 100.0).clamp(4.0, 40.0);
    let phone = u.max(w * 0.035);
    // Space the frame adds on the left and right, above, and below.
    let (side, top, bottom) = match frame { "browser" | "mac" | "windows" => (0.0, 4.0 * u, 0.0), "phone" => (phone, phone, phone), "laptop" => (1.5 * u, 1.5 * u, 1.5 * u), other => return unsupported("frame", other) };
    let base = if frame == "laptop" { 3.0 * u } else { 0.0 };
    let wing = if frame == "laptop" { 5.0 * u } else { 0.0 };
    let (fw, fh) = (w + 2.0 * side, h + top + bottom);
    let (x, y) = ((pad + wing).round(), pad.round());
    let (total_w, total_h) = ((fw + 2.0 * (pad + wing)).ceil(), (fh + base + 2.0 * pad).ceil());
    let title: String = param(input, "title").chars().take(((w / u - 24.0) / 1.1).max(0.0) as usize).collect();
    let title = escape_html(&title);
    let (mid, font) = (y + top / 2.0, 1.7 * u);
    let label = |x: f64, anchor: &str| format!("<text x=\"{x:.1}\" y=\"{:.1}\" font-size=\"{font:.1}\" text-anchor=\"{anchor}\" fill=\"{text}\">{title}</text>", mid + font * 0.35);
    let dots: String = ["#FF5F57", "#FEBC2E", "#28C840"].iter().enumerate().map(|(i, c)| format!("<circle cx=\"{:.1}\" cy=\"{mid:.1}\" r=\"{:.1}\" fill=\"{c}\"/>", x + 2.2 * u + i as f64 * 2.0 * u, 0.65 * u)).collect();
    let window = |r: f64| format!("<rect x=\"{x}\" y=\"{y}\" width=\"{fw}\" height=\"{fh}\" rx=\"{r:.1}\" fill=\"{bar}\"/>");
    let art = match frame {
        "browser" => format!("{}{dots}<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{:.1}\" fill=\"{field}\"/>{}", window(u), x + 10.0 * u, y + 0.7 * u, (fw - 12.0 * u).max(1.0), 2.6 * u, 1.3 * u, label(x + 11.5 * u, "start")),
        "mac" => format!("{}{dots}{}", window(u), label(x + fw / 2.0, "middle")),
        "windows" => windows_bar(&window(0.4 * u), &label(x + 1.5 * u, "start"), x + fw, mid, u, text),
        "phone" => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{fw}\" height=\"{fh}\" rx=\"{:.1}\" fill=\"#1C1917\"/>", phone * 3.6),
        _ => laptop(x, y, fw, fh, u, wing, base),
    };
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w}\" height=\"{total_h}\">{art}</svg>");
    let pixels = render_svg(&svg, |_, _| Ok(1.0), None)?;
    let mut canvas = new_canvas(pixels.width() as u64, pixels.height() as u64, background)?;
    let drawn = RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect()).ok_or_else(|| err("the picture has no size"))?;
    imageops::overlay(&mut canvas, &drawn, 0, 0);
    if frame == "phone" {
        round_corners(&mut shot, phone * 2.6);
    } else if frame != "laptop" {
        // Square top corners meet the bar; the bottom ones follow the window.
        let radius = if frame == "windows" { 0.4 * u } else { u };
        let mut rounded = shot.clone();
        round_corners(&mut rounded, radius);
        let from = (h / 2.0) as u32;
        for row in from..shot.height() {
            for col in 0..shot.width() {
                shot.put_pixel(col, row, *rounded.get_pixel(col, row));
            }
        }
    }
    imageops::overlay(&mut canvas, &shot, (x + side).round() as i64, (y + top).round() as i64);
    let size = format!("{}x{}", canvas.width(), canvas.height());
    Ok(ToolOutput::text_only(format!("Framed {} in a {frame} mockup, {size} px", file.name)).with_meta("output_dimensions", size).with_file(png_payload(canvas, format!("{}-{frame}.png", stem(&file.name)))?))
}

/// Title bar with minimise, maximise, and close marks.
fn windows_bar(window: &str, label: &str, right: f64, mid: f64, u: f64, ink: &str) -> String {
    let (s, close) = (1.1 * u, right - 2.5 * u);
    let (maximise, minimise, top) = (close - 4.0 * u, close - 8.0 * u, mid - s / 2.0);
    format!("{window}{label}<path d=\"M{close:.1} {top:.1}l{s:.1} {s:.1}m0 -{s:.1}l-{s:.1} {s:.1}M{maximise:.1} {top:.1}h{s:.1}v{s:.1}h-{s:.1}zM{minimise:.1} {mid:.1}h{s:.1}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{:.1}\"/>", 0.15 * u)
}

/// Screen surround and the keyboard half seen from the front.
fn laptop(x: f64, y: f64, w: f64, h: f64, u: f64, wing: f64, base: f64) -> String {
    let (left, right, top, edge, bottom) = (x - wing, x + w + wing, y + h, y + h + base * 0.4, y + h + base);
    format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{:.1}\" rx=\"{:.1}\" fill=\"#1C1917\"/><path d=\"M{left:.1} {top:.1}H{right:.1}V{edge:.1}Q{right:.1} {bottom:.1} {:.1} {bottom:.1}H{:.1}Q{left:.1} {bottom:.1} {left:.1} {edge:.1}Z\" fill=\"#A8A29E\"/>", h + u, 1.5 * u, right - base, left + base)
}

tool! {
    MemeGenTool, Images, "meme-gen", "Meme Generator",
    "Add outlined text to the top and bottom of a picture. Long lines wrap and shrink to fit.",
    keywords: ["meme", "caption", "text", "funny", "image"],
    aliases: [],
    sample: "",
    inputs: [
        image_field("Image", "Picture to caption"),
        text_field("top", "Top Text", "Optional", Some("When the tests pass")),
        text_field("bottom", "Bottom Text", "Optional", Some("on the first try")),
        choice("letters", "Letters", "Classic memes use capitals", &["capitals", "as-typed"]),
        number("size", "Text Size (%)", "Of the picture's width, 2 to 30", Some("10")),
    ],
    output: MultilineText "Summary",
    run: meme_gen,
}

fn meme_gen(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, img) = first_image(input)?;
    let mut canvas = img.to_rgba8();
    let (w, h) = canvas.dimensions();
    let start = (w as f64 * num(input, "size", 10.0, 2.0, 30.0)? / 100.0).clamp(4.0, 1000.0) as f32;
    let capitals = match pick(input, "letters", "capitals") { "capitals" => true, "as-typed" => false, other => return unsupported("letters", other) };
    let (white, black) = (Rgba([255; 4]), Rgba([0, 0, 0, 255]));
    let margin = h as i64 / 40;
    let mut drawn = 0;
    for (key, top) in [("top", true), ("bottom", false)] {
        let typed: String = param(input, key).chars().take(500).collect();
        if typed.is_empty() {
            continue;
        }
        drawn += 1;
        let words = if capitals { typed.to_uppercase() } else { typed };
        let mut size = start;
        let lines = loop {
            // Wraps by measuring each line as it is drawn.
            let (mut lines, mut line) = (Vec::new(), String::new());
            let mut fits = true;
            for word in words.split_whitespace() {
                let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if render_text(&longer, size, white, None)?.width() <= w * 19 / 20 {
                    line = longer;
                } else {
                    fits &= !line.is_empty() && render_text(word, size, white, None)?.width() <= w * 19 / 20;
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                }
            }
            lines.push(line);
            lines.retain(|l| !l.is_empty());
            let images: Vec<RgbaImage> = lines.iter().map(|l| render_text(l, size, white, Some(black))).collect::<Result<_, _>>()?;
            if size <= 4.0 || fits && images.iter().map(RgbaImage::height).sum::<u32>() <= h * 9 / 20 {
                break images;
            }
            size = (size * 0.85).max(4.0);
        };
        let tall: i64 = lines.iter().map(|l| l.height() as i64).sum();
        let mut y = if top { margin } else { h as i64 - margin - tall };
        for line in lines {
            imageops::overlay(&mut canvas, &line, (w as i64 - line.width() as i64) / 2, y);
            y += line.height() as i64;
        }
    }
    if drawn == 0 {
        return Err(err("enter some text for the top or the bottom"));
    }
    Ok(ToolOutput::text_only(format!("Captioned {} ({w}x{h} px)", file.name)).with_file(png_payload(canvas, format!("{}-meme.png", stem(&file.name)))?))
}

const SOCIAL: &[(&str, u32, u32)] = &[
    ("instagram-square", 1080, 1080), ("instagram-portrait", 1080, 1350), ("instagram-story", 1080, 1920), ("x-post", 1600, 900), ("x-header", 1500, 500),
    ("linkedin-post", 1200, 627), ("linkedin-banner", 1584, 396), ("facebook-post", 1200, 630), ("facebook-cover", 851, 315), ("youtube-thumbnail", 1280, 720),
    ("youtube-banner", 2560, 1440), ("pinterest-pin", 1000, 1500), ("open-graph", 1200, 630), ("profile", 800, 800),
];

tool! {
    SocialImageTool, Images, "social-image", "Social Media Image Resizer",
    "Fit a picture to the usual size for an Instagram, X, LinkedIn, Facebook, YouTube, Pinterest, or link preview image. Platforms change their sizes from time to time.",
    keywords: ["instagram", "youtube", "linkedin", "twitter", "x", "thumbnail", "banner", "resize", "open graph"],
    aliases: [
        ("instagram-post", "Fit a picture to an Instagram post", [("size", "instagram-square")]),
        ("instagram-story", "Fit a picture to an Instagram story", [("size", "instagram-story")]),
        ("x-post-image", "Fit a picture to a post on X", [("size", "x-post")]),
        ("x-header", "Fit a picture to an X profile header", [("size", "x-header")]),
        ("linkedin-post", "Fit a picture to a LinkedIn post", [("size", "linkedin-post")]),
        ("linkedin-banner", "Fit a picture to a LinkedIn banner", [("size", "linkedin-banner")]),
        ("youtube-thumbnail", "Fit a picture to a YouTube thumbnail", [("size", "youtube-thumbnail")]),
        ("youtube-banner", "Fit a picture to a YouTube banner", [("size", "youtube-banner")]),
        ("og-image", "Fit a picture to a link preview", [("size", "open-graph")]),
        ("profile-picture", "Fit a picture to a square profile photo", [("size", "profile")]),
    ],
    sample: "",
    inputs: [
        image_field("Image", "Use one at least as large as the result"),
        choice("size", "Size", "Where the picture will go", &SOCIAL.iter().map(|s| s.0).collect::<Vec<_>>()),
        choice("fit", "Fit", "`crop` fills the frame, `blur` shows it all on a blurred copy, `color` on a plain colour", &["crop", "blur", "color"]),
        choice("focus", "Keep", "Part to keep when cropping", &["center", "top", "bottom", "left", "right"]),
        color("background", "Background", "For `color`, and behind see-through pictures", "#FFFFFF"),
        choice("format", "Format", "JPEG files are smaller, PNG suits text", &["jpg", "png"]),
    ],
    output: MultilineText "Summary",
    run: social_image,
}

fn social_image(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, img) = first_image(input)?;
    let size = pick(input, "size", "instagram-square");
    let (_, w, h) = *SOCIAL.iter().find(|s| s.0 == size).ok_or_else(|| err(format!("unsupported size `{size}`")))?;
    let img = flatten_onto(&img, color_param(input, "background", "#FFFFFF")?);
    let small = img.width() < w && img.height() < h;
    let focus = pick(input, "focus", "center");
    let out = match pick(input, "fit", "crop") {
        "crop" => {
            let (iw, ih) = (img.width() as u64, img.height() as u64);
            let (cw, ch) = if iw * h as u64 > ih * w as u64 { ((ih * w as u64 / h as u64).max(1), ih) } else { (iw, (iw * h as u64 / w as u64).max(1)) };
            let (x, y) = match focus { "center" => ((iw - cw) / 2, (ih - ch) / 2), "top" => ((iw - cw) / 2, 0), "bottom" => ((iw - cw) / 2, ih - ch), "left" => (0, (ih - ch) / 2), "right" => (iw - cw, (ih - ch) / 2), other => return unsupported("focus", other) };
            img.crop_imm(x as u32, y as u32, cw as u32, ch as u32).resize_exact(w, h, FilterType::Lanczos3)
        }
        fit @ ("blur" | "color") => {
            let whole = img.resize(w, h, FilterType::Lanczos3).to_rgba8();
            let mut back = if fit == "blur" {
                // Blurring a small copy looks the same and is far quicker.
                img.resize_to_fill((w / 8).max(1), (h / 8).max(1), FilterType::Triangle).fast_blur(5.0).resize_exact(w, h, FilterType::Triangle).brighten(-25).to_rgba8()
            } else {
                new_canvas(w as u64, h as u64, color_param(input, "background", "#FFFFFF")?)?
            };
            imageops::overlay(&mut back, &whole, (w as i64 - whole.width() as i64) / 2, (h as i64 - whole.height() as i64) / 2);
            DynamicImage::ImageRgba8(back)
        }
        other => return unsupported("fit", other),
    };
    let (format, mime) = match pick(input, "format", "jpg") { "jpg" => ("jpg", "image/jpeg"), "png" => ("png", "image/png"), other => return unsupported("format", other) };
    let bytes = encode_image(&out, format, 90)?;
    let result = ToolOutput::text_only(format!("Made {size} ({w}x{h} px, {} bytes) from {}", bytes.len(), file.name)).with_meta("output_dimensions", format!("{w}x{h}"));
    let result = if small { result.with_meta("warning", "the picture is smaller than this size, so it was enlarged and may look soft") } else { result };
    Ok(result.with_file(FilePayload { name: format!("{}-{size}.{format}", stem(&file.name)), mime: mime.into(), bytes }))
}

tool! {
    ImageBatchTool, Images, "image-batch", "Batch Image Editor",
    "Convert, shrink, rotate, or crop many pictures in one go with the same settings.",
    keywords: ["batch", "bulk", "images", "convert", "resize", "compress", "rotate", "crop"],
    aliases: [
        ("batch-convert", "Convert many pictures to one format", []),
        ("batch-resize", "Shrink many pictures to one size", [("max_side", "1600")]),
        ("batch-compress", "Compress many pictures to JPEG", [("format", "jpg"), ("quality", "70")]),
    ],
    sample: "",
    inputs: [
        images_field("Images", "Up to 200 pictures"),
        choice("format", "Format", "`same` keeps each picture's format where possible", &["same", "jpg", "png", "webp"]),
        number("max_side", "Longest Side (px)", "Shrinks larger pictures. Blank keeps the size", None),
        number("quality", "JPEG Quality", "1 to 100", Some("85")),
        choice("rotate", "Rotate", "Clockwise", &["0", "90", "180", "270"]),
        text_field("ratio", "Crop Ratio", "Such as `1:1` or `16:9`, cut from the centre. Blank keeps the shape", None),
    ],
    output: MultilineText "Summary",
    run: image_batch,
}

fn image_batch(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    if input.files.is_empty() || input.files.len() > 200 {
        return Err(err("add from 1 to 200 pictures"));
    }
    let max = if param(input, "max_side").is_empty() { None } else { Some(int(input, "max_side", 0, 1, 16_384)? as u32) };
    let quality = int(input, "quality", 85, 1, 100)? as u8;
    let ratio = match param(input, "ratio") {
        "" => None,
        raw => Some(raw.split_once([':', '/', 'x']).and_then(|(a, b)| Some(a.trim().parse::<f64>().ok()? / b.trim().parse::<f64>().ok()?)).filter(|r| (0.01..=100.0).contains(r)).ok_or_else(|| err(format!("`{raw}` is not a ratio; use a form such as 16:9")))?),
    };
    let (mut names, mut files, mut lines) = (HashSet::new(), Vec::new(), Vec::new());
    let (mut before, mut after) = (0, 0);
    for file in &input.files {
        let mut img = decode(file)?;
        img = match pick(input, "rotate", "0") { "0" => img, "90" => img.rotate90(), "180" => img.rotate180(), "270" => img.rotate270(), other => return unsupported("rotation", other) };
        if let Some(r) = ratio {
            let (w, h) = (img.width() as f64, img.height() as f64);
            let (cw, ch) = if w / h > r { ((h * r).round().max(1.0), h) } else { (w, (w / r).round().max(1.0)) };
            img = img.crop_imm(((w - cw) / 2.0) as u32, ((h - ch) / 2.0) as u32, cw as u32, ch as u32);
        }
        if let Some(m) = max.filter(|m| img.width().max(img.height()) > *m) {
            img = img.resize(m, m, FilterType::Lanczos3);
        }
        let same = match image::guess_format(&file.bytes) { Ok(image::ImageFormat::Jpeg) => "jpg", Ok(image::ImageFormat::WebP) => "webp", _ => "png" };
        let format = match pick(input, "format", "same") { "same" => same, f @ ("jpg" | "png" | "webp") => f, other => return unsupported("format", other) };
        if format == "jpg" {
            img = flatten_onto(&img, Rgba([255; 4]));
        }
        let bytes = encode_image(&img, format, quality)?;
        let base = safe_name(stem(&file.name), "image");
        let name = (1..).map(|n| if n == 1 { format!("{base}.{format}") } else { format!("{base}-{n}.{format}") }).find(|n| names.insert(n.to_lowercase())).unwrap_or_default();
        before += file.bytes.len();
        after += bytes.len();
        lines.push(format!("{name}  {}x{}  {} -> {} bytes", img.width(), img.height(), file.bytes.len(), bytes.len()));
        files.push(FilePayload { name, mime: match format { "jpg" => "image/jpeg", "png" => "image/png", _ => "image/webp" }.into(), bytes });
    }
    let mut out = ToolOutput::text_only(lines.join("\n")).with_meta("images", files.len().to_string()).with_meta("input_bytes", before.to_string()).with_meta("output_bytes", after.to_string());
    out.files = files;
    Ok(out)
}

tool! {
    ExifViewTool, Images, "exif-view", "EXIF & Photo Metadata Viewer",
    "See what a photo reveals: camera, settings, date, editing software, and the place it was taken. Use the EXIF Stripper to remove it.",
    keywords: ["exif", "metadata", "gps", "location", "camera", "photo", "privacy", "heic"],
    aliases: [],
    sample: "",
    inputs: [
        FieldSpec::new("files", "Photo", "JPEG, TIFF, PNG, WebP, HEIC, or AVIF", FieldKind::File { accept: ["image/jpeg", "image/tiff", "image/png", "image/webp", "image/heic", "image/heif", "image/avif", ".heic", ".heif", ".avif"].map(String::from).to_vec() }, true, None),
        choice("show", "Show", "`summary` lists the main facts", &["summary", "all"]),
    ],
    output: MultilineText "Metadata",
    run: exif_view,
}

fn exif_view(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    use exif::{In, Tag, Value};
    let file = input.files.first().ok_or_else(|| err("add a photo"))?;
    let found = exif::Reader::new().continue_on_error(true).read_from_container(&mut std::io::Cursor::new(&file.bytes));
    let data = match found.or_else(|e| e.distill_partial_result(|_| {})) {
        Ok(data) => data,
        Err(exif::Error::NotFound(_)) => return Ok(ToolOutput::text_only(format!("{} holds no EXIF data.", file.name)).with_meta("fields", "0").with_meta("location", "no")),
        Err(e) => return Err(err(format!("cannot read this photo: {e}"))),
    };
    let text = |tag: Tag| data.get_field(tag, In::PRIMARY).map(|f| f.display_value().with_unit(&data).to_string().trim_matches(['"', ' ']).to_string()).filter(|v| !v.is_empty());
    let degrees = |tag: Tag, sign: Tag| -> Option<f64> {
        let Value::Rational(parts) = &data.get_field(tag, In::PRIMARY)?.value else { return None };
        let [d, m, s] = parts.get(..3)? else { return None };
        let value = d.to_f64() + m.to_f64() / 60.0 + s.to_f64() / 3600.0;
        let negative = text(sign).is_some_and(|r| r.starts_with(['S', 'W']));
        value.is_finite().then_some(if negative { -value } else { value })
    };
    let place = degrees(Tag::GPSLatitude, Tag::GPSLatitudeRef).zip(degrees(Tag::GPSLongitude, Tag::GPSLongitudeRef)).filter(|(a, b)| a.abs() <= 90.0 && b.abs() <= 180.0);
    let count = data.fields().count();
    let mut rows: Vec<(String, String)> = Vec::new();
    match pick(input, "show", "summary") {
        "summary" => {
            let facts = [
                ("Camera maker", Tag::Make), ("Camera", Tag::Model), ("Lens", Tag::LensModel), ("Taken", Tag::DateTimeOriginal), ("Time zone", Tag::OffsetTimeOriginal), ("Exposure", Tag::ExposureTime), ("Aperture", Tag::FNumber), ("ISO", Tag::PhotographicSensitivity),
                ("Focal length", Tag::FocalLength), ("Flash", Tag::Flash), ("Width", Tag::PixelXDimension), ("Height", Tag::PixelYDimension), ("Orientation", Tag::Orientation), ("Software", Tag::Software), ("Artist", Tag::Artist), ("Copyright", Tag::Copyright),
                ("Description", Tag::ImageDescription), ("Camera serial", Tag::BodySerialNumber), ("Owner", Tag::CameraOwnerName), ("Altitude", Tag::GPSAltitude),
            ];
            rows.extend(facts.into_iter().filter_map(|(label, tag)| Some((label.to_string(), text(tag)?))));
        }
        "all" => rows.extend(data.fields().map(|f| {
            let value: String = f.display_value().with_unit(&data).to_string().chars().take(200).collect();
            (format!("{}{}", f.tag, if f.ifd_num == In::THUMBNAIL { " (thumbnail)" } else { "" }), value)
        })),
        other => return unsupported("view", other),
    }
    if let Some((lat, lon)) = place {
        rows.push(("Location".into(), format!("{lat:.6}, {lon:.6}")));
    }
    let lines: Vec<(&str, String)> = rows.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    let out = ToolOutput::text_only(report(&lines)).with_meta("fields", count.to_string()).with_meta("location", if place.is_some() { "yes" } else { "no" });
    Ok(if place.is_some() { out.with_meta("warning", "this photo shows where it was taken; remove the metadata before you share it") } else { out })
}

tool! {
    PixelArtTool, Images, "pixel-art", "Pixel Art Converter",
    "Turn a picture into chunky pixel art with a small number of colours.",
    keywords: ["pixel art", "8-bit", "retro", "pixelate", "sprite"],
    aliases: [],
    sample: "",
    inputs: [
        image_field("Image", "Simple pictures work best"),
        number("width", "Pixels Wide", "8 to 512 art pixels", Some("64")),
        number("levels", "Colour Levels", "2 to 32 steps for each of red, green, and blue", Some("6")),
        number("scale", "Scale", "Size of each art pixel, 1 to 64", Some("8")),
    ],
    output: MultilineText "Summary",
    run: pixel_art,
}

fn pixel_art(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (file, img) = first_image(input)?;
    let (width, levels, scale) = (int(input, "width", 64, 8, 512)? as u32, int(input, "levels", 6, 2, 32)? as f64, int(input, "scale", 8, 1, 64)? as u32);
    let height = (img.height() as f64 * width as f64 / img.width() as f64).round().clamp(1.0, 4096.0) as u32;
    new_canvas((width * scale) as u64, (height * scale) as u64, Rgba([0; 4]))?;
    let mut small = img.resize_exact(width, height, FilterType::Triangle).to_rgba8();
    let step = 255.0 / (levels - 1.0);
    for p in small.pixels_mut() {
        for c in 0..3 {
            p[c] = byte((p[c] as f64 / step).round() * step);
        }
        p[3] = if p[3] >= 128 { 255 } else { 0 };
    }
    let colors = small.pixels().collect::<HashSet<_>>().len();
    let big = imageops::resize(&small, width * scale, height * scale, FilterType::Nearest);
    Ok(ToolOutput::text_only(format!("{width}x{height} art pixels, {colors} colours, saved at {}x{} px", big.width(), big.height())).with_meta("colors", colors.to_string()).with_file(png_payload(big, format!("{}-pixel-art.png", stem(&file.name)))?))
}

tool! {
    TextFaviconTool, Images, "text-favicon", "Text Favicon Maker",
    "Make a favicon and app icons from one to three letters, with no image needed.",
    keywords: ["favicon", "icon", "letter", "text", "logo", "ico"],
    aliases: [],
    sample: "",
    inputs: [
        text_field("letters", "Letters", "1 to 3 characters", Some("F")),
        color("background", "Background", "Icon colour", "#EA580C"),
        color("color", "Letter Colour", "Keep the contrast high", "#FFFFFF"),
        choice("shape", "Shape", "Outline of the icon", &["rounded", "circle", "square"]),
        text_field("app_name", "App Name", "Written to the web manifest", Some("My App")),
    ],
    output: MultilineText "Summary",
    run: text_favicon,
}

fn text_favicon(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let letters = pick(input, "letters", "F");
    let count = letters.chars().count();
    if count > 3 {
        return Err(err("use at most 3 characters; more cannot be read at this size"));
    }
    let background = color_param(input, "background", "#EA580C")?;
    let mut icon = RgbaImage::from_pixel(512, 512, background);
    let radius = match pick(input, "shape", "rounded") { "rounded" => 110.0, "circle" => 256.0, "square" => 0.0, other => return unsupported("shape", other) };
    let ink = color_param(input, "color", "#FFFFFF")?;
    let mut text = render_text(letters, 400.0, Rgba([ink[0], ink[1], ink[2], 255]), None)?;
    // The built-in font is thin, so thicken it to stay readable at 16 pixels.
    let alpha: Vec<f32> = text.pixels().map(|p| p[3] as f32 / 255.0).collect();
    let bold = grow(&alpha, text.width() as usize, 12.0);
    for (p, a) in text.pixels_mut().zip(bold) {
        *p = Rgba([ink[0], ink[1], ink[2], (ink[3] as f32 * a).round() as u8]);
    }
    let text = DynamicImage::ImageRgba8(text);
    let bounds = text.to_rgba8().enumerate_pixels().filter(|(_, _, p)| p[3] > 0).fold((u32::MAX, u32::MAX, 0, 0), |b, (x, y, _)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)));
    if bounds.0 > bounds.2 {
        return Err(err("these characters have nothing to draw"));
    }
    let room = if radius > 200.0 { 300 } else { 360 };
    let text = text.crop_imm(bounds.0, bounds.1, bounds.2 - bounds.0 + 1, bounds.3 - bounds.1 + 1).resize(room, room, FilterType::Lanczos3).to_rgba8();
    imageops::overlay(&mut icon, &text, (512 - text.width() as i64) / 2, (512 - text.height() as i64) / 2);
    round_corners(&mut icon, radius);
    let hex = format!("#{:02X}{:02X}{:02X}", background[0], background[1], background[2]);
    let source = ToolInput::default().with_file(png_payload(icon.clone(), "icon.png".into())?).with_param("app_name", pick(input, "app_name", "My App")).with_param("theme_color", hex);
    let mut out = super::images_ext::FaviconPackTool.execute(source)?;
    out.files.insert(0, png_payload(icon, "icon-512.png".into())?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::images::load_image;
    use super::*;
    use crate::ToolRegistry;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> FilePayload {
        png_payload(RgbaImage::from_fn(w, h, |x, y| Rgba(f(x, y))), "in.png".into()).unwrap()
    }

    fn run(id: &str, files: Vec<FilePayload>, params: &[(&str, &str)]) -> Result<ToolOutput, ToolError> {
        let mut input = ToolInput { files, ..Default::default() };
        for (k, v) in params {
            input = input.with_param(*k, *v);
        }
        ToolRegistry::new().execute(id, input)
    }

    fn pixels(out: &ToolOutput) -> RgbaImage {
        load_image(&out.files[0].bytes).unwrap().to_rgba8()
    }

    #[test]
    fn effects() {
        let split = || picture(16, 16, |x, _| if x < 8 { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
        let go = |effect: &str, more: &[(&str, &str)]| pixels(&run("image-filter", vec![split()], &[&[("effect", effect)], more].concat()).unwrap());
        let edges = go("edges", &[]);
        assert_eq!((edges.get_pixel(2, 5)[0], edges.get_pixel(8, 5)[0]), (0, 255));
        assert_eq!(go("emboss", &[]).get_pixel(2, 5)[0], 128);
        assert_eq!(go("solarize", &[]).get_pixel(12, 5)[0], 0);
        let duo = go("duotone", &[("dark", "#102030"), ("light", "#F0E0D0")]);
        assert_eq!((duo.get_pixel(0, 0).0, duo.get_pixel(15, 0).0), ([0x10, 0x20, 0x30, 255], [0xF0, 0xE0, 0xD0, 255]));
        let dots = go("halftone", &[("strength", "8"), ("dark", "#000000"), ("light", "#FFFFFF")]);
        assert_eq!((dots.get_pixel(4, 4)[0], dots.get_pixel(12, 4)[0]), (0, 255));
        for (name, _) in EFFECTS { go(name, &[]); }
        let gray = picture(4, 4, |_, _| [64, 64, 64, 255]);
        assert_eq!(pixels(&run("image-filter", vec![gray], &[("effect", "gamma"), ("strength", "2")]).unwrap()).get_pixel(1, 1)[0], 128);
    }

    #[test]
    fn backgrounds() {
        // A red ring on white with a white middle.
        let ring = || picture(20, 20, |x, y| if (5..15).contains(&x) && (5..15).contains(&y) && !((8..12).contains(&x) && (8..12).contains(&y)) { [200, 0, 0, 255] } else { [255, 255, 255, 255] });
        let edges = pixels(&run("erase-background", vec![ring()], &[]).unwrap());
        assert_eq!((edges.get_pixel(0, 0)[3], edges.get_pixel(6, 6).0, edges.get_pixel(10, 10)[3]), (0, [200, 0, 0, 255], 255));
        let all = pixels(&run("remove-white-background", vec![ring()], &[("area", "everywhere")]).unwrap());
        assert_eq!(all.get_pixel(10, 10)[3], 0);
        let green = picture(8, 8, |x, _| if x < 4 { [20, 220, 40, 255] } else { [180, 90, 60, 255] });
        let keyed = pixels(&run("remove-green-screen", vec![green], &[("color", "#00FF00")]).unwrap());
        assert_eq!((keyed.get_pixel(0, 0)[3], keyed.get_pixel(7, 0)[3]), (0, 255));
        assert!(run("erase-background", vec![ring()], &[("color", "nope")]).is_err());
    }

    #[test]
    fn makers() {
        let photo = || picture(120, 60, |x, y| [x as u8 * 2, y as u8 * 4, 90, 255]);
        for frame in ["browser", "mac", "windows", "phone", "laptop"] {
            let out = run("image-mockup", vec![photo()], &[("frame", frame), ("title", "<a>"), ("padding", "10")]).unwrap();
            let framed = pixels(&out);
            assert!(framed.width() > 120 && framed.height() > 60);
            assert_eq!(framed.get_pixel(0, 0).0, [0xFE, 0xD7, 0xAA, 255]);
        }
        let meme = run("meme-gen", vec![photo()], &[("top", "a very long line of text that must wrap"), ("bottom", "ok")]).unwrap();
        assert_eq!(pixels(&meme).dimensions(), (120, 60));
        assert_ne!(pixels(&meme), pixels(&run("meme-gen", vec![photo()], &[("bottom", "ok")]).unwrap()));
        assert!(run("meme-gen", vec![photo()], &[]).is_err());
        for (size, fit, want) in [("x-header", "crop", "1500x500"), ("facebook-cover", "blur", "851x315"), ("profile", "color", "800x800")] {
            assert_eq!(run("social-image", vec![photo()], &[("size", size), ("fit", fit)]).unwrap().metadata["output_dimensions"], want);
        }
        let art = run("pixel-art", vec![photo()], &[("width", "12"), ("scale", "4"), ("levels", "2")]).unwrap();
        assert_eq!(pixels(&art).dimensions(), (48, 24));
        assert!(pixels(&art).pixels().all(|p| p.0.iter().all(|c| [0, 255].contains(c))));
        let icons = run("text-favicon", vec![], &[("letters", "Fk"), ("shape", "circle")]).unwrap();
        assert_eq!((icons.files.len(), pixels(&icons).get_pixel(0, 0)[3]), (3, 0));
        assert!(run("text-favicon", vec![], &[("letters", "long")]).is_err());
        let ascii = run("image-ascii", vec![picture(40, 20, |x, _| if x < 20 { [0, 0, 0, 255] } else { [255; 4] })], &[("width", "10")]).unwrap().text.unwrap();
        assert_eq!(ascii.lines().count(), 3);
        assert!(ascii.starts_with("    ") && ascii.contains("@@@@"), "{ascii}");
    }

    #[test]
    fn batch() {
        let photo = |name: &str| FilePayload { name: name.into(), ..picture(120, 60, |x, _| [x as u8, 0, 0, if x < 60 { 0 } else { 255 }]) };
        let out = run("image-batch", vec![photo("a.png"), photo("dir/A.png")], &[("format", "jpg"), ("max_side", "50"), ("ratio", "1:1"), ("rotate", "90")]).unwrap();
        assert_eq!(out.files.len(), 2);
        assert_ne!(out.files[0].name.to_lowercase(), out.files[1].name.to_lowercase());
        let first = pixels(&out);
        assert_eq!(first.dimensions(), (50, 50));
        // See-through parts turn white in a JPEG, not black.
        assert!(first.get_pixel(25, 2)[1] > 240);
        assert!(run("image-batch", vec![], &[]).is_err());
        assert!(run("image-batch", vec![photo("a.png")], &[("ratio", "0:1")]).is_err());
    }

    /// JPEG with an EXIF block: orientation 6, a camera name, and a position.
    fn phone_photo() -> FilePayload {
        let (le, mut tiff) = (|v: u32| v.to_le_bytes(), b"II*\0\x08\0\0\0".to_vec());
        let entry = |tag: u16, kind: u16, n: u32, value: [u8; 4]| [&tag.to_le_bytes()[..], &kind.to_le_bytes(), &n.to_le_bytes(), &value].concat();
        // IFD0 (3 entries) ends at 50, the GPS IFD (4 entries) at 104.
        tiff.extend(3u16.to_le_bytes());
        tiff.extend([entry(0x0110, 2, 4, *b"Cam\0"), entry(0x0112, 3, 1, le(6)), entry(0x8825, 4, 1, le(50)), le(0).to_vec()].concat());
        tiff.extend(4u16.to_le_bytes());
        tiff.extend([entry(1, 2, 2, *b"S\0\0\0"), entry(2, 5, 3, le(104)), entry(3, 2, 2, *b"E\0\0\0"), entry(4, 5, 3, le(128)), le(0).to_vec()].concat());
        for v in [33u32, 1, 51, 1, 30, 1, 151, 1, 12, 1, 0, 1] { tiff.extend(le(v)) }
        let plain = encode_image(&DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 20, Rgba([9, 9, 9, 255]))), "jpg", 90).unwrap();
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend((tiff.len() as u16 + 8).to_be_bytes());
        bytes.extend(b"Exif\0\0");
        bytes.extend(tiff);
        bytes.extend(&plain[2..]);
        FilePayload { name: "p.jpg".into(), mime: "image/jpeg".into(), bytes }
    }

    #[test]
    fn exif() {
        let out = run("exif-view", vec![phone_photo()], &[]).unwrap();
        assert_eq!((&*out.metadata["location"], &*out.metadata["fields"]), ("yes", "6"));
        let text = out.text.unwrap();
        assert!(text.contains("Cam") && text.contains("-33.858333, 151.200000"), "{text}");
        assert!(run("exif-view", vec![phone_photo()], &[("show", "all")]).unwrap().text.unwrap().contains("GPSLatitudeRef"));
        assert!(run("exif-view", vec![picture(2, 2, |_, _| [0; 4])], &[]).unwrap().text.unwrap().contains("no EXIF"));
        assert!(run("exif-view", vec![FilePayload { name: "x".into(), mime: String::new(), bytes: b"junk".to_vec() }], &[]).is_err());
        // Phones store sideways photos with a note to turn them, so every tool must turn them too.
        for (tool, params) in [("image-convert", &[("format", "png")][..]), ("image-filter", &[]), ("image-compress", &[]), ("image-batch", &[])] {
            assert_eq!(pixels(&run(tool, vec![phone_photo()], params).unwrap()).dimensions(), (20, 40), "{tool}");
        }
        // Stripping removes everything private but must not tip the photo over.
        let clean = run("exif-strip", vec![phone_photo()], &[]).unwrap();
        assert_eq!(pixels(&clean).dimensions(), (20, 40));
        assert_eq!(run("exif-view", vec![clean.files[0].clone()], &[]).unwrap().metadata["fields"], "1");
    }
}
