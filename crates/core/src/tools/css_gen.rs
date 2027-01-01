//! More CSS generators, decorative SVG backgrounds, and an SVG inspector.
//!
//! HTML previews go straight into the page, so they hold only checked numbers and colours.
use super::design::{parse_color, relative_luminance};
use super::design_tools::{color_field, hex_color, rgba, short, stage, svg_source};
use super::util::*;
use crate::tool::{FilePayload, ToolError, ToolInput, ToolOutput};
use quick_xml::events::Event;
use std::collections::BTreeMap;

type Rgb = (u8, u8, u8);

fn color(input: &ToolInput, key: &str, default: &str) -> Result<Rgb, ToolError> {
    parse_color(pick(input, key, default))
}

/// Mixes towards white (`amount` above 0) or black (below 0).
fn shade(c: Rgb, amount: f64) -> Rgb {
    let end = if amount > 0.0 { 255.0 } else { 0.0 };
    let mix = |v: u8| (v as f64 + (end - v as f64) * amount.abs()).round() as u8;
    (mix(c.0), mix(c.1), mix(c.2))
}

/// Black or white, whichever reads better on `c`.
fn ink(c: Rgb) -> &'static str {
    if relative_luminance(c.0, c.1, c.2) > 0.179 { "#000000" } else { "#FFFFFF" }
}

fn css_out(css: String, inner: &str) -> ToolOutput {
    ToolOutput::text_only(css).with_html(stage(inner))
}

fn box_css(extra: &str) -> String {
    format!("<div style=\"width:220px;height:130px;{extra}\"></div>")
}

fn svg_out(svg: String, name: &str) -> ToolOutput {
    let preview = format!("<div style=\"border-radius:14px;overflow:hidden;line-height:0;\">{}</div>", svg.replacen("<svg ", "<svg style=\"width:100%;height:auto;\" ", 1));
    ToolOutput::text_only(svg.clone()).with_html(preview).with_file(FilePayload { name: format!("{name}.svg"), mime: "image/svg+xml".into(), bytes: svg.into_bytes() })
}

/// Hue in degrees, saturation and lightness from 0 to 1.
fn hsl(h: f64, s: f64, l: f64) -> Rgb {
    let channel = |n: f64| {
        let k = (n + h / 30.0) % 12.0;
        ((l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    (channel(0.0), channel(8.0), channel(4.0))
}

/// Small repeatable generator, so the same seed gives the same picture.
struct Seed(u64);

impl Seed {
    /// Uses the typed seed, or makes a new one when it is blank.
    fn from(input: &ToolInput) -> Result<(Self, i64), ToolError> {
        let n = if param(input, "seed").is_empty() { random_below(1_000_000) as i64 } else { int(input, "seed", 1, 0, 1_000_000_000)? };
        Ok((Self(n as u64), n))
    }

    /// A number from 0 to 1 (SplitMix64).
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

tool! {
    TextShadowTool, Design, "text-shadow", "CSS Text Shadow Generator",
    "Give text a soft shadow, a neon glow, an outline, or a raised 3D look with CSS.",
    keywords: ["css", "text-shadow", "glow", "neon", "outline", "3d", "text"],
    aliases: [],
    sample: "",
    inputs: [
        choice("style", "Style", "Kind of shadow", &["soft", "glow", "outline", "3d"]),
        color_field("color", "Shadow Colour", "Shadow or glow", "#EA580C"),
        color_field("text_color", "Text Colour", "Used in the preview", "#1E1D1A"),
        number("size", "Size (px)", "1 to 30", Some("4")),
    ],
    output: HtmlPreview "Text",
    run: text_shadow,
}

fn text_shadow(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (c, text) = (color(input, "color", "#EA580C")?, color(input, "text_color", "#1E1D1A")?);
    let size = int(input, "size", 4, 1, 30)?;
    let value = match pick(input, "style", "soft") {
        "soft" => format!("0 {}px {}px {}", (size + 1) / 2, size * 2, rgba(c, 0.5)),
        "glow" => [1, 2, 4].map(|k| format!("0 0 {}px {}", size * k, hex_color(c))).join(", "),
        "outline" => {
            let w = size.min(6);
            let px = |v: i64| if v == 0 { "0".into() } else { format!("{v}px") };
            [(-w, 0), (w, 0), (0, -w), (0, w), (-w, -w), (w, -w), (-w, w), (w, w)].map(|(x, y)| format!("{} {} 0 {}", px(x), px(y), hex_color(c))).join(", ")
        }
        "3d" => (1..=size).map(|i| format!("{i}px {i}px 0 {}", hex_color(shade(c, -0.25 * i as f64 / size as f64)))).collect::<Vec<_>>().join(", "),
        other => return unsupported("style", other),
    };
    let css = format!("color: {};\ntext-shadow: {value};", hex_color(text));
    let html = format!("<div style=\"font:700 48px sans-serif;{}\">Shadow</div>", css.replace('\n', ""));
    Ok(css_out(css, &html))
}

tool! {
    NeumorphismTool, Design, "neumorphism", "Neumorphism CSS Generator",
    "Build a soft, raised or pressed panel from one background colour. Its edges are faint, so give buttons another cue as well.",
    keywords: ["css", "neumorphism", "soft ui", "shadow", "raised", "inset"],
    aliases: [],
    sample: "",
    inputs: [
        color_field("color", "Background", "The panel and the page share it. Mid tones work best", "#E0E5EC"),
        number("distance", "Distance (px)", "1 to 50", Some("10")),
        number("strength", "Strength (%)", "1 to 60", Some("15")),
        number("radius", "Corner Radius (px)", "0 to 200", Some("24")),
        choice("shape", "Shape", "Raised above the page or pressed into it", &["raised", "pressed"]),
    ],
    output: HtmlPreview "Panel",
    run: neumorphism,
}

fn neumorphism(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let c = color(input, "color", "#E0E5EC")?;
    let (d, k, radius) = (num(input, "distance", 10.0, 1.0, 50.0)?, num(input, "strength", 15.0, 1.0, 60.0)? / 100.0, num(input, "radius", 24.0, 0.0, 200.0)?);
    let inset = match pick(input, "shape", "raised") { "raised" => "", "pressed" => "inset ", other => return unsupported("shape", other) };
    let (d2, d) = (short(d * 2.0), short(d));
    let css = format!("background: {};\nborder-radius: {}px;\nbox-shadow: {inset}{d}px {d}px {d2}px {},\n  {inset}-{d}px -{d}px {d2}px {};", hex_color(c), short(radius), hex_color(shade(c, -k)), hex_color(shade(c, (k * 3.0).min(1.0))));
    let html = format!("<div style=\"padding:56px;border-radius:14px;display:flex;justify-content:center;background:{}\">{}</div>", hex_color(c), box_css(&css.replace('\n', "")));
    Ok(ToolOutput::text_only(css).with_html(html))
}

tool! {
    CssButtonTool, Design, "css-button", "CSS Button Generator",
    "Create a button with hover, pressed, and keyboard focus styles, and text that stays readable on your colour.",
    keywords: ["css", "button", "hover", "focus", "neo brutalism", "gradient", "3d"],
    aliases: [("neo-brutalism", "Create a bold button with a hard border and shadow", [("style", "brutalist"), ("color", "#FACC15"), ("radius", "0")])],
    sample: "",
    inputs: [
        choice("style", "Style", "Look of the button", &["solid", "outline", "gradient", "3d", "brutalist"]),
        color_field("color", "Colour", "Main colour", "#C2410C"),
        number("radius", "Corner Radius (px)", "0 to 100", Some("8")),
        number("size", "Text Size (px)", "10 to 40", Some("16")),
        text_field("label", "Label", "Text in the preview", Some("Get started")),
    ],
    output: HtmlPreview "Button",
    run: css_button,
}

fn css_button(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let c = color(input, "color", "#C2410C")?;
    let (radius, size) = (num(input, "radius", 8.0, 0.0, 100.0)?, num(input, "size", 16.0, 10.0, 40.0)?);
    let style = pick(input, "style", "solid");
    let hex = hex_color(c);
    let dark = hex_color(shade(c, -0.15));
    let (base, hover, active) = match style {
        "solid" => (format!("border: 0;\n  background: {hex};\n  color: {};", ink(c)), format!("background: {dark};\n  color: {};", ink(shade(c, -0.15))), "transform: translateY(1px);".to_string()),
        "outline" => (format!("border: 2px solid {hex};\n  background: transparent;\n  color: {hex};"), format!("background: {hex};\n  color: {};", ink(c)), "transform: translateY(1px);".into()),
        "gradient" => (format!("border: 0;\n  background: linear-gradient(135deg, {}, {dark});\n  color: {};", hex_color(shade(c, 0.1)), ink(c)), "filter: brightness(1.08);".into(), "transform: translateY(1px);".into()),
        "3d" => (format!("border: 0;\n  background: {hex};\n  color: {};\n  box-shadow: 0 5px 0 {};", ink(c), hex_color(shade(c, -0.4))), "filter: brightness(1.05);".into(), format!("transform: translateY(4px);\n  box-shadow: 0 1px 0 {};", hex_color(shade(c, -0.4)))),
        "brutalist" => (format!("border: 3px solid #000000;\n  background: {hex};\n  color: {};\n  box-shadow: 5px 5px 0 #000000;", ink(c)), "transform: translate(2px, 2px);\n  box-shadow: 3px 3px 0 #000000;".into(), "transform: translate(5px, 5px);\n  box-shadow: none;".into()),
        other => return unsupported("style", other),
    };
    let base = format!("padding: 0.75em 1.5em;\n  border-radius: {}px;\n  font: 600 {}px/1.2 system-ui, sans-serif;\n  cursor: pointer;\n  transition: 120ms;\n  {base}", short(radius), short(size));
    let css = format!(".button {{\n  {base}\n}}\n\n.button:hover {{\n  {hover}\n}}\n\n.button:active {{\n  {active}\n}}\n\n.button:focus-visible {{\n  outline: 3px solid {hex};\n  outline-offset: 3px;\n}}");
    let html = format!("<div style=\"{}\">{}</div>", base.replace("\n  ", ""), escape_html(pick(input, "label", "Get started")));
    Ok(css_out(css, &html))
}

tool! {
    CssPatternTool, Design, "css-pattern", "CSS Background Pattern Generator",
    "Make stripes, dots, grids, checks, and zigzags from CSS gradients, with no image file.",
    keywords: ["css", "pattern", "background", "stripes", "dots", "grid", "checkerboard", "zigzag"],
    aliases: [],
    sample: "",
    inputs: [
        choice("pattern", "Pattern", "Shape to repeat", &["dots", "stripes", "diagonal", "grid", "checks", "zigzag", "crosshatch"]),
        color_field("color", "Pattern Colour", "Lines or shapes", "#EA580C"),
        color_field("background", "Background", "Colour behind", "#FFF7ED"),
        number("size", "Size (px)", "Distance between repeats, 4 to 200", Some("24")),
        number("weight", "Thickness (px)", "1 to 100, for dots and lines", Some("3")),
    ],
    output: HtmlPreview "Pattern",
    run: css_pattern,
}

fn css_pattern(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (c, bg) = (hex_color(color(input, "color", "#EA580C")?), hex_color(color(input, "background", "#FFF7ED")?));
    let (size, weight) = (num(input, "size", 24.0, 4.0, 200.0)?, num(input, "weight", 3.0, 1.0, 100.0)?);
    if weight >= size {
        return Err(err("the thickness must be smaller than the size"));
    }
    let (s, w, half) = (short(size), short(weight), short(size / 2.0));
    let lines = match pick(input, "pattern", "dots") {
        "dots" => format!("background-image: radial-gradient({c} {w}px, transparent {w}px);\nbackground-size: {s}px {s}px;"),
        "stripes" => format!("background-image: repeating-linear-gradient(90deg, {c} 0 {w}px, transparent {w}px {s}px);"),
        "diagonal" => format!("background-image: repeating-linear-gradient(45deg, {c} 0 {w}px, transparent {w}px {s}px);"),
        "crosshatch" => format!("background-image: repeating-linear-gradient(45deg, {c} 0 {w}px, transparent {w}px {s}px),\n  repeating-linear-gradient(-45deg, {c} 0 {w}px, transparent {w}px {s}px);"),
        "grid" => format!("background-image: linear-gradient({c} {w}px, transparent {w}px),\n  linear-gradient(90deg, {c} {w}px, transparent {w}px);\nbackground-size: {s}px {s}px;"),
        "checks" => format!("background-image: conic-gradient({c} 25%, transparent 0 50%, {c} 0 75%, transparent 0);\nbackground-size: {s}px {s}px;"),
        "zigzag" => format!("background-image: linear-gradient(135deg, {c} 25%, transparent 25%),\n  linear-gradient(225deg, {c} 25%, transparent 25%);\nbackground-size: {s}px {half}px;"),
        other => return unsupported("pattern", other),
    };
    let css = format!("background-color: {bg};\n{lines}");
    let html = format!("<div style=\"height:240px;border-radius:14px;{}\"></div>", css.replace('\n', ""));
    Ok(ToolOutput::text_only(css).with_html(html))
}

tool! {
    MeshGradientTool, Design, "mesh-gradient", "Mesh Gradient Generator",
    "Blend several colours into a soft mesh background in CSS. The same seed always gives the same picture.",
    keywords: ["css", "mesh", "gradient", "background", "aurora", "blur"],
    aliases: [],
    sample: "",
    inputs: [
        text_field("colors", "Colours", "2 to 8 colours, separated by commas", Some("#EA580C, #F59E0B, #7C3AED, #2563EB")),
        color_field("background", "Background", "Shows where the colours fade out", "#FFF7ED"),
        number("seed", "Seed", "Changes the layout. Blank picks one at random", Some("7")),
    ],
    output: HtmlPreview "Gradient",
    run: mesh_gradient,
}

fn mesh_gradient(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let colors: Vec<Rgb> = pick(input, "colors", "#EA580C, #F59E0B, #7C3AED, #2563EB").split(',').map(|c| parse_color(c.trim())).collect::<Result<_, _>>()?;
    if !(2..=8).contains(&colors.len()) {
        return Err(err("give from 2 to 8 colours"));
    }
    let bg = hex_color(color(input, "background", "#FFF7ED")?);
    let (mut seed, n) = Seed::from(input)?;
    let layers: Vec<String> = colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            // Each colour gets its own slice of the width, so they do not pile up.
            let x = (i as f64 + seed.next()) / colors.len() as f64 * 100.0;
            format!("radial-gradient(at {:.0}% {:.0}%, {} 0, transparent {:.0}%)", x, seed.next() * 100.0, hex_color(*c), 45.0 + seed.next() * 20.0)
        })
        .collect();
    let css = format!("background-color: {bg};\nbackground-image: {};", layers.join(",\n  "));
    let html = format!("<div style=\"height:260px;border-radius:14px;{}\"></div>", css.replace('\n', ""));
    Ok(ToolOutput::text_only(css).with_html(html).with_meta("seed", n.to_string()))
}

tool! {
    SvgBlobTool, Design, "svg-blob", "SVG Blob & Wave Generator",
    "Draw a smooth organic blob or a page-wide wave as a small SVG. The same seed always gives the same shape.",
    keywords: ["svg", "blob", "wave", "shape", "organic", "divider"],
    aliases: [("svg-wave", "Draw a wave divider as an SVG", [("shape", "wave")])],
    sample: "",
    inputs: [
        choice("shape", "Shape", "A round blob or a wave across the page", &["blob", "wave"]),
        color_field("color", "Colour", "Fill", "#EA580C"),
        number("points", "Points", "3 to 20. More points give more bumps", Some("7")),
        number("contrast", "Unevenness (%)", "0 to 90", Some("35")),
        number("seed", "Seed", "Changes the shape. Blank picks one at random", Some("5")),
    ],
    output: HtmlPreview "Shape",
    run: svg_blob,
}

fn svg_blob(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let c = hex_color(color(input, "color", "#EA580C")?);
    let (count, rough) = (int(input, "points", 7, 3, 20)? as usize, num(input, "contrast", 35.0, 0.0, 90.0)? / 100.0);
    let (mut seed, n) = Seed::from(input)?;
    let wave = match pick(input, "shape", "blob") { "blob" => false, "wave" => true, other => return unsupported("shape", other) };
    let points: Vec<(f64, f64)> = (0..count + wave as usize)
        .map(|i| {
            let r = 1.0 - rough * seed.next();
            if wave { (1440.0 * i as f64 / count as f64, 300.0 - 260.0 * r) } else { let (sin, cos) = (std::f64::consts::TAU * i as f64 / count as f64).sin_cos(); (200.0 + 190.0 * r * cos, 200.0 + 190.0 * r * sin) }
        })
        .collect();
    // Catmull-Rom splines pass through every point, written as Bezier curves.
    let last = points.len() as isize;
    let at = |i: isize| if wave { points[i.clamp(0, last - 1) as usize] } else { points[i.rem_euclid(last) as usize] };
    let mut d = format!("M{:.1} {:.1}", points[0].0, points[0].1);
    for i in 0..if wave { last - 1 } else { last } {
        let (a, b, e, f) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        d.push_str(&format!("C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", b.0 + (e.0 - a.0) / 6.0, b.1 + (e.1 - a.1) / 6.0, e.0 - (f.0 - b.0) / 6.0, e.1 - (f.1 - b.1) / 6.0, e.0, e.1));
    }
    d.push_str(if wave { "V320H0Z" } else { "Z" });
    let (w, h) = if wave { (1440, 320) } else { (400, 400) };
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\"><path fill=\"{c}\" d=\"{d}\"/></svg>");
    Ok(svg_out(svg, if wave { "wave" } else { "blob" }).with_meta("seed", n.to_string()))
}

tool! {
    NoiseTextureTool, Design, "noise-texture", "Noise Texture Generator",
    "Add film-like grain to a background with a tiny SVG, ready to use in CSS.",
    keywords: ["noise", "grain", "texture", "background", "svg", "css"],
    aliases: [],
    sample: "",
    inputs: [
        color_field("background", "Background", "Colour under the grain", "#F59E0B"),
        number("opacity", "Strength (%)", "1 to 100", Some("25")),
        number("scale", "Fineness", "0.1 to 2. Higher is finer", Some("0.8")),
    ],
    output: HtmlPreview "Texture",
    run: noise_texture,
}

fn noise_texture(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let bg = hex_color(color(input, "background", "#F59E0B")?);
    let (opacity, scale) = (short(num(input, "opacity", 25.0, 1.0, 100.0)? / 100.0), short(num(input, "scale", 0.8, 0.1, 2.0)?));
    let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='240' height='240'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='{scale}' numOctaves='3' stitchTiles='stitch'/><feColorMatrix type='saturate' values='0'/></filter><rect width='100%' height='100%' filter='url(#n)' opacity='{opacity}'/></svg>");
    let data = svg.replace('%', "%25").replace('#', "%23").replace('<', "%3C").replace('>', "%3E");
    let css = format!("background-color: {bg};\nbackground-image: url(\"data:image/svg+xml,{data}\");");
    let html = format!("<div style=\"height:240px;border-radius:14px;{}\"></div>", css.replace('\n', "").replace('"', "&quot;"));
    Ok(ToolOutput::text_only(css).with_html(html).with_file(FilePayload { name: "noise.svg".into(), mime: "image/svg+xml".into(), bytes: svg.into_bytes() }))
}

tool! {
    CssGridTool, Design, "css-grid", "CSS Grid Generator",
    "Plan a CSS grid by columns and gap, or one that adds and removes columns to fit the window.",
    keywords: ["css", "grid", "layout", "columns", "responsive", "gap"],
    aliases: [],
    sample: "",
    inputs: [
        number("columns", "Columns", "1 to 24", Some("12")),
        number("rows", "Rows", "1 to 24, for the preview", Some("2")),
        number("gap", "Gap (px)", "0 to 200", Some("16")),
        number("width", "Container Width (px)", "Used to work out the column width", Some("1200")),
        number("min", "Smallest Column (px)", "Fill in to fit as many columns as the window allows", None),
    ],
    output: HtmlPreview "Grid",
    run: css_grid,
}

fn css_grid(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (columns, rows) = (int(input, "columns", 12, 1, 24)?, int(input, "rows", 2, 1, 24)?);
    let (gap, width) = (num(input, "gap", 16.0, 0.0, 200.0)?, num(input, "width", 1200.0, 1.0, 100_000.0)?);
    let track = if param(input, "min").is_empty() { format!("repeat({columns}, minmax(0, 1fr))") } else { format!("repeat(auto-fit, minmax(min(100%, {}px), 1fr))", short(num(input, "min", 200.0, 1.0, 10_000.0)?)) };
    let column = (width - gap * (columns - 1) as f64) / columns as f64;
    if column <= 0.0 {
        return Err(err("the gaps alone are wider than the container"));
    }
    let css = format!("display: grid;\ngrid-template-columns: {track};\ngap: {}px;", short(gap));
    let cells = "<div style=\"min-height:44px;border-radius:6px;background:#EA580C;opacity:.8\"></div>".repeat((columns * rows) as usize);
    let html = format!("<div style=\"padding:16px;border-radius:14px;background:#F5F3EE;\"><div style=\"{}\">{cells}</div></div>", css.replace('\n', ""));
    Ok(ToolOutput::text_only(css).with_html(html).with_meta("column_width", format!("{}px", short(column))))
}

tool! {
    SpacingScaleTool, Design, "spacing-scale", "Spacing Scale Generator",
    "Create a set of matching spacing sizes as CSS variables, in even steps or growing by a ratio such as the golden ratio.",
    keywords: ["spacing", "scale", "css variables", "design tokens", "golden ratio", "8pt grid"],
    aliases: [("golden-ratio", "Create sizes that grow by the golden ratio", [("growth", "golden")])],
    sample: "",
    inputs: [
        number("base", "Base (px)", "Smallest step, 1 to 100", Some("4")),
        choice("growth", "Growth", "`steps` suits layout grids", &["steps", "double", "golden", "1.5"]),
        number("count", "Sizes", "2 to 16", Some("8")),
    ],
    output: HtmlPreview "Scale",
    run: spacing_scale,
}

fn spacing_scale(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const STEPS: [f64; 16] = [1., 2., 3., 4., 6., 8., 12., 16., 20., 24., 32., 40., 48., 64., 80., 96.];
    let (base, count) = (num(input, "base", 4.0, 1.0, 100.0)?, int(input, "count", 8, 2, 16)? as usize);
    let ratio = match pick(input, "growth", "steps") { "steps" => None, "double" => Some(2.0), "golden" => Some((1.0 + 5f64.sqrt()) / 2.0), "1.5" => Some(1.5), other => return unsupported("growth", other) };
    let sizes: Vec<f64> = (0..count).map(|i| base * ratio.map_or(STEPS[i], |r: f64| r.powi(i as i32))).collect();
    let css = format!(":root {{\n{}\n}}", sizes.iter().enumerate().map(|(i, v)| format!("  --space-{}: {}rem; /* {}px */", i + 1, short(v / 16.0), short(*v))).collect::<Vec<_>>().join("\n"));
    let bars: String = sizes.iter().map(|v| format!("<div style=\"display:flex;align-items:center;gap:12px;margin:6px 0;\"><div style=\"width:{}px;max-width:80%;height:16px;background:#EA580C;border-radius:3px;\"></div><span style=\"font:12px monospace;color:#44403C;\">{}px</span></div>", short(*v), short(*v))).collect();
    Ok(ToolOutput::text_only(css).with_html(format!("<div style=\"padding:20px;border-radius:14px;background:#F5F3EE;\">{bars}</div>")))
}

tool! {
    RandomColorTool, Design, "random-color", "Random Color Generator",
    "Generate random colours, kept to a mood if you like, each with the text colour that reads best on it.",
    keywords: ["random", "color", "colour", "palette", "hex", "pastel"],
    aliases: [],
    sample: "",
    inputs: [
        choice("mood", "Mood", "Limits how strong and light the colours are", &["any", "vivid", "pastel", "dark", "muted"]),
        number("count", "How Many", "1 to 100", Some("6")),
    ],
    output: HtmlPreview "Colours",
    run: random_color,
}

fn random_color(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let count = int(input, "count", 6, 1, 100)?;
    let ((s0, s1), (l0, l1)) = match pick(input, "mood", "any") { "any" => ((20, 100), (20, 85)), "vivid" => ((85, 100), (45, 60)), "pastel" => ((60, 90), (80, 90)), "dark" => ((30, 80), (10, 28)), "muted" => ((15, 35), (40, 70)), other => return unsupported("mood", other) };
    let between = |a: u64, b: u64| a + random_below(b - a + 1);
    let colors: Vec<Rgb> = (0..count).map(|_| hsl(random_below(360) as f64, between(s0, s1) as f64 / 100.0, between(l0, l1) as f64 / 100.0)).collect();
    let html: String = colors.iter().map(|c| format!("<div style=\"flex:1 1 110px;padding:28px 8px;text-align:center;font:600 13px monospace;background:{0};color:{1}\">{0}</div>", hex_color(*c), ink(*c))).collect();
    let text: Vec<String> = colors.iter().map(|c| format!("{}  rgb({}, {}, {})  text {}", hex_color(*c), c.0, c.1, c.2, ink(*c))).collect();
    Ok(ToolOutput::text_only(text.join("\n")).with_html(format!("<div style=\"display:flex;flex-wrap:wrap;border-radius:14px;overflow:hidden;\">{html}</div>")))
}

tool! {
    SvgInspectTool, Design, "svg-inspect", "SVG Inspector",
    "See an SVG's size, shapes, colours, and fonts, and whether it holds scripts or loads anything from elsewhere.",
    keywords: ["svg", "inspect", "analyze", "colors", "viewbox", "script", "security"],
    aliases: [],
    sample: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\n  <circle cx=\"50\" cy=\"50\" r=\"45\" fill=\"#EA580C\"/>\n  <text x=\"50\" y=\"58\" font-family=\"Inter\" style=\"fill: white\">Hi</text>\n</svg>",
    inputs: [file_field("SVG File", "Or paste the SVG code", &[".svg"], false)],
    output: MultilineText "Details",
    run: svg_inspect,
}

fn svg_inspect(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (source, _) = svg_source(input)?;
    let mut reader = quick_xml::Reader::from_str(&source);
    let (mut elements, mut colors, mut fonts) = (BTreeMap::<String, usize>::new(), BTreeMap::<String, usize>::new(), BTreeMap::<String, usize>::new());
    let (mut size, mut risks, mut root) = (Vec::new(), Vec::new(), true);
    loop {
        let event = reader.read_event().map_err(|e| err(format!("the SVG is not valid: {e}")))?;
        let (Event::Start(tag) | Event::Empty(tag)) = &event else {
            if matches!(event, Event::Eof) { break }
            continue;
        };
        let name = tag.local_name().as_ref().to_string();
        if name == "script" || name == "foreignObject" {
            risks.push(format!("<{name}> element"));
        }
        for attribute in tag.attributes().with_checks(false).flatten() {
            let key = attribute.key.local_name().as_ref().to_string();
            let value = quick_xml::escape::unescape(&attribute.value).map_or_else(|_| attribute.value.to_string(), |v| v.into_owned());
            if root && matches!(key.as_str(), "width" | "height" | "viewBox") {
                size.push((key.clone(), value.clone()));
            }
            if key.len() > 2 && key.starts_with("on") {
                risks.push(format!("`{key}` script on <{name}>"));
            }
            let trimmed = value.trim().to_ascii_lowercase();
            if key == "href" && (trimmed.starts_with("javascript:") || trimmed.contains("://") && name != "a") {
                risks.push(format!("<{name}> links to {}", value.chars().take(80).collect::<String>()));
            }
            let declared: Vec<(String, String)> = if key == "style" { value.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect() } else { vec![(key, value)] };
            for (k, v) in declared {
                match k.as_str() {
                    "fill" | "stroke" | "stop-color" | "color" | "flood-color" if !v.starts_with("url(") && !["none", "inherit", "currentcolor", "transparent"].contains(&v.to_lowercase().as_str()) => {
                        *colors.entry(parse_color(&v).map_or(v, hex_color)).or_default() += 1;
                    }
                    "font-family" => *fonts.entry(v).or_default() += 1,
                    _ => {}
                }
            }
        }
        *elements.entry(name).or_default() += 1;
        root = false;
    }
    let list = |map: &BTreeMap<String, usize>| {
        let mut all: Vec<_> = map.iter().collect();
        all.sort_by(|a, b| b.1.cmp(a.1));
        let more = if all.len() > 30 { format!(", and {} more", all.len() - 30) } else { String::new() };
        if all.is_empty() { "none".into() } else { all.iter().take(30).map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join(", ") + &more }
    };
    risks.dedup();
    let rows = [
        ("Size", if size.is_empty() { "not set".into() } else { size.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ") }),
        ("File", format!("{} bytes", group(&source.len().to_string()))),
        ("Elements", format!("{} in total: {}", elements.values().sum::<usize>(), list(&elements))),
        ("Colours", list(&colors)),
        ("Fonts", list(&fonts)),
        ("Scripts and outside links", if risks.is_empty() { "none found".into() } else { risks.iter().take(20).cloned().collect::<Vec<_>>().join("; ") }),
    ];
    Ok(ToolOutput::text_only(format!("{}\n\nColours and fonts set inside <style> blocks are not counted.", report(&rows))).with_meta("risks", risks.len().to_string()))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn css() {
        has("text-shadow", "", &[], &["text-shadow: 0 2px 8px rgba(234, 88, 12, 0.5);"]);
        has("text-shadow", "", &[("style", "outline"), ("size", "1"), ("color", "#000")], &["text-shadow: -1px 0 0 #000000, 1px 0 0 #000000, 0 -1px 0 #000000, 0 1px 0 #000000, -1px -1px 0"]);
        has("text-shadow", "", &[("style", "outline"), ("size", "30")], &["-6px 0 0"]);
        has("text-shadow", "", &[("style", "3d"), ("size", "2")], &["1px 1px 0", "2px 2px 0"]);
        has("neumorphism", "", &[("shape", "pressed"), ("color", "#808080")], &["inset 10px 10px 20px #6D6D6D", "inset -10px -10px 20px #B9B9B9"]);
        has("css-button", "", &[], &["color: #FFFFFF;", ":focus-visible"]);
        has("neo-brutalism", "", &[], &["#FACC15", "color: #000000;", "5px 5px 0 #000000"]);
        assert!(call("css-button", "", &[("label", "<script>")]).unwrap().html.unwrap().contains("&lt;script&gt;"));
        has("css-pattern", "", &[("pattern", "checks")], &["conic-gradient(#EA580C 25%"]);
        bad("css-pattern", "", &[("weight", "30")]);
        has("css-grid", "", &[], &["repeat(12, minmax(0, 1fr))"]);
        assert_eq!(call("css-grid", "", &[]).unwrap().metadata["column_width"], "85.333px");
        has("css-grid", "", &[("min", "200")], &["minmax(min(100%, 200px), 1fr)"]);
        bad("css-grid", "", &[("gap", "200"), ("width", "100")]);
        has("spacing-scale", "", &[], &["--space-5: 1.5rem; /* 24px */"]);
        has("golden-ratio", "", &[("base", "10")], &["/* 16.18px */", "/* 26.18px */"]);
        assert_eq!((super::hsl(0.0, 1.0, 0.5), super::hsl(210.0, 0.5, 0.25)), ((255, 0, 0), (32, 64, 96)));
        assert_eq!(out("random-color", "", &[("count", "9")]).lines().count(), 9);
        for (tool, key) in [("text-shadow", "style"), ("css-pattern", "pattern"), ("random-color", "mood"), ("css-button", "style"), ("css-button", "color")] { bad(tool, "", &[(key, "nope")]) }
    }

    #[test]
    fn pictures() {
        assert_eq!(out("mesh-gradient", "", &[("seed", "3")]), out("mesh-gradient", "", &[("seed", "3")]));
        bad("mesh-gradient", "", &[("colors", "#fff")]);
        for shape in ["blob", "wave"] {
            let svg = out("svg-blob", "", &[("shape", shape), ("seed", "1")]);
            assert!(call("svg-to-png", &svg, &[]).is_ok());
            assert_ne!(svg, out("svg-blob", "", &[("shape", shape), ("seed", "2")]));
        }
        let noise = call("noise-texture", "", &[]).unwrap();
        assert!(call("svg-to-png", std::str::from_utf8(&noise.files[0].bytes).unwrap(), &[]).is_ok());
        assert!(!noise.text.unwrap().contains("#n"));
        has("svg-inspect", "<svg viewBox='0 0 9 9' onload='x()'><g fill='red'><path stroke='#F00'/></g><image href='https://a.b/c.png'/><a href='https://a.b'/><text style='font-family: Inter; fill:none'/></svg>", &[], &["viewBox 0 0 9 9", "#FF0000 (", "Inter (1)", "`onload` script on <svg>", "<image> links to https://a.b/c.png"]);
        bad("svg-inspect", "<svg><g></svg>", &[]);
        bad("svg-inspect", "hello", &[]);
    }
}
