//! CSS generators, colour tools, and SVG tools.
//!
//! HTML previews go straight into the page, so they hold only checked numbers and colours.
use super::design::parse_color;
use super::images::encode_image;
use super::pdf_util::stem;
use super::util::*;
use crate::tool::{FieldKind, FieldSpec, FilePayload, ToolError, ToolInput, ToolOutput};
use quick_xml::events::{attributes::Attribute, BytesStart, Event};
use regex::{Captures, Regex};
use resvg::{tiny_skia, usvg};
use std::collections::HashSet;
use std::sync::Arc;

pub fn color_field(name: &str, label: &str, desc: &str, default: &str) -> FieldSpec {
    FieldSpec::new(name, label, desc, FieldKind::Color, false, Some(default))
}

/// At most three decimals, without trailing zeros.
pub fn short(value: f64) -> String {
    plain((value * 1000.0).round() / 1000.0)
}

pub fn rgba(color: (u8, u8, u8), alpha: f64) -> String {
    format!("rgba({}, {}, {}, {})", color.0, color.1, color.2, short(alpha))
}

pub fn hex_color(c: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2)
}

pub fn stage(inner: &str) -> String {
    format!("<div style=\"padding:48px;border-radius:14px;background:#F5F3EE;display:flex;justify-content:center;align-items:center;\">{inner}</div>")
}

tool! {
    BoxShadowTool, Design, "box-shadow", "CSS Box Shadow Generator",
    "Build a CSS box shadow, as one shadow or as several soft layers that look more natural, with a live preview.",
    keywords: ["css", "box-shadow", "shadow", "elevation", "layered", "generator"],
    aliases: [],
    sample: "",
    inputs: [
        number("x", "Offset X (px)", "Negative moves it left", Some("0")),
        number("y", "Offset Y (px)", "Negative moves it up", Some("12")),
        number("blur", "Blur (px)", "0 to 500", Some("32")),
        number("spread", "Spread (px)", "Negative makes the shadow smaller than the box", Some("0")),
        color_field("color", "Colour", "Shadow colour", "#1E1D1A"),
        number("opacity", "Opacity (%)", "0 to 100", Some("25")),
        number("layers", "Layers", "1 to 6. More layers give a softer shadow", Some("1")),
        choice("inset", "Inside the Box", "Draw the shadow inside the edges", &["no", "yes"]),
    ],
    output: HtmlPreview "Shadow",
    run: box_shadow,
}

fn box_shadow(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (x, y) = (num(input, "x", 0.0, -500.0, 500.0)?, num(input, "y", 12.0, -500.0, 500.0)?);
    let (blur, spread) = (num(input, "blur", 32.0, 0.0, 500.0)?, num(input, "spread", 0.0, -500.0, 500.0)?);
    let (color, opacity) = (parse_color(pick(input, "color", "#1E1D1A"))?, num(input, "opacity", 25.0, 0.0, 100.0)? / 100.0);
    let layers = int(input, "layers", 1, 1, 6)?;
    let inset = if pick(input, "inset", "no") == "yes" { "inset " } else { "" };
    let px = |v: f64| if short(v) == "0" { "0".into() } else { format!("{}px", short(v)) };
    // Each layer is half the size of the next, and together they reach the chosen opacity.
    let alpha = 1.0 - (1.0 - opacity).powf(1.0 / layers as f64);
    let shadows: Vec<String> = (0..layers)
        .map(|i| {
            let k = 0.5f64.powi((layers - 1 - i) as i32);
            format!("{inset}{} {} {} {} {}", px(x * k), px(y * k), px(blur * k), px(spread * k), rgba(color, alpha))
        })
        .collect();
    let css = format!("box-shadow: {};", shadows.join(",\n  "));
    Ok(ToolOutput::text_only(&css).with_html(stage(&format!("<div style=\"width:180px;height:120px;border-radius:12px;background:#fff;{css}\"></div>"))))
}

tool! {
    BorderRadiusTool, Design, "border-radius", "CSS Border Radius Generator",
    "Round each corner of a box by its own amount. Write two values, such as 60/30, for an oval corner.",
    keywords: ["css", "border-radius", "rounded", "corners", "blob", "generator"],
    aliases: [],
    sample: "",
    inputs: [
        text_field("top_left", "Top Left", "One value, or horizontal/vertical", Some("24")),
        text_field("top_right", "Top Right", "Blank copies the top left", None),
        text_field("bottom_right", "Bottom Right", "Blank copies the top left", None),
        text_field("bottom_left", "Bottom Left", "Blank copies the top left", None),
        choice("unit", "Unit", "Percentages follow the size of the box", &["px", "%", "rem"]),
    ],
    output: HtmlPreview "Corners",
    run: border_radius,
}

fn border_radius(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let unit = pick(input, "unit", "px");
    if !["px", "%", "rem"].contains(&unit) {
        return unsupported("unit", unit);
    }
    let first = pick(input, "top_left", "24");
    let (mut across, mut down) = (Vec::new(), Vec::new());
    for key in ["top_left", "top_right", "bottom_right", "bottom_left"] {
        let raw = pick(input, key, first);
        let (h, v) = raw.split_once('/').unwrap_or((raw, raw));
        for (side, part) in [(&mut across, h), (&mut down, v)] {
            let n: f64 = part.trim().parse().ok().filter(|n| (0.0..=1000.0).contains(n)).ok_or_else(|| err(format!("`{raw}` is not a radius; use a number from 0 to 1000, or two such as 60/30")))?;
            side.push(if n == 0.0 { "0".into() } else { format!("{}{unit}", short(n)) });
        }
    }
    let join = |v: &[String]| if v.iter().all(|x| *x == v[0]) { v[0].clone() } else if v[0] == v[2] && v[1] == v[3] { format!("{} {}", v[0], v[1]) } else { v.join(" ") };
    let css = if across == down { format!("border-radius: {};", join(&across)) } else { format!("border-radius: {} / {};", join(&across), join(&down)) };
    Ok(ToolOutput::text_only(&css).with_html(stage(&format!("<div style=\"width:220px;height:160px;background:linear-gradient(135deg,#EA580C,#F59E0B);{css}\"></div>"))))
}

tool! {
    ClipPathTool, Design, "clip-path", "CSS Clip Path Generator",
    "Cut a box into a triangle, star, arrow, polygon, or your own shape with CSS clip-path.",
    keywords: ["css", "clip-path", "polygon", "shape", "triangle", "star", "hexagon"],
    aliases: [],
    sample: "",
    inputs: [
        choice("shape", "Shape", "`regular` and `star` use the number of points below", &["hexagon", "triangle", "regular", "star", "rhombus", "parallelogram", "trapezoid", "arrow", "chevron", "cross", "message", "circle", "ellipse", "custom"]),
        number("points", "Points", "3 to 60, for `regular` and `star`", Some("5")),
        number("depth", "Star Depth (%)", "5 to 95. Higher makes thinner points", Some("60")),
        text_field("custom", "Custom Points", "For `custom`: x and y percentages such as `0 0, 100 0, 50 100`", None),
    ],
    output: HtmlPreview "Shape",
    run: clip_path,
}

fn clip_path(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let around = |count: usize, radius: &dyn Fn(usize) -> f64| -> Vec<(f64, f64)> {
        (0..count)
            .map(|i| {
                let (sin, cos) = (std::f64::consts::TAU * i as f64 / count as f64).sin_cos();
                (50.0 + radius(i) * sin, 50.0 - radius(i) * cos)
            })
            .collect()
    };
    let points: Vec<(f64, f64)> = match pick(input, "shape", "hexagon") {
        "circle" => vec![],
        "ellipse" => vec![],
        "hexagon" => vec![(25., 0.), (75., 0.), (100., 50.), (75., 100.), (25., 100.), (0., 50.)],
        "triangle" => vec![(50., 0.), (100., 100.), (0., 100.)],
        "rhombus" => vec![(50., 0.), (100., 50.), (50., 100.), (0., 50.)],
        "parallelogram" => vec![(25., 0.), (100., 0.), (75., 100.), (0., 100.)],
        "trapezoid" => vec![(20., 0.), (80., 0.), (100., 100.), (0., 100.)],
        "arrow" => vec![(0., 25.), (60., 25.), (60., 0.), (100., 50.), (60., 100.), (60., 75.), (0., 75.)],
        "chevron" => vec![(0., 0.), (75., 0.), (100., 50.), (75., 100.), (0., 100.), (25., 50.)],
        "cross" => vec![(35., 0.), (65., 0.), (65., 35.), (100., 35.), (100., 65.), (65., 65.), (65., 100.), (35., 100.), (35., 65.), (0., 65.), (0., 35.), (35., 35.)],
        "message" => vec![(0., 0.), (100., 0.), (100., 75.), (50., 75.), (25., 100.), (25., 75.), (0., 75.)],
        "regular" => around(int(input, "points", 5, 3, 60)? as usize, &|_| 50.0),
        "star" => {
            let inner = 50.0 * (1.0 - num(input, "depth", 60.0, 5.0, 95.0)? / 100.0);
            around(2 * int(input, "points", 5, 3, 60)? as usize, &|i| if i % 2 == 0 { 50.0 } else { inner })
        }
        "custom" => {
            let raw = param(input, "custom");
            let points = raw.split(',').map(|pair| {
                let n: Vec<f64> = pair.split_whitespace().filter_map(|n| n.trim_end_matches('%').parse().ok()).filter(|n: &f64| n.abs() <= 1000.0).collect();
                match n[..] {
                    [x, y] if pair.split_whitespace().count() == 2 => Ok((x, y)),
                    _ => Err(err(format!("`{}` is not a point; write x and y percentages such as `50 100`", pair.trim()))),
                }
            }).collect::<Result<Vec<_>, _>>()?;
            if !(3..=500).contains(&points.len()) {
                return Err(err("a custom shape needs from 3 to 500 points"));
            }
            points
        }
        other => return unsupported("shape", other),
    };
    let coordinate = |v: f64| { let s = plain((v * 100.0).round() / 100.0); if s == "0" { s } else { format!("{s}%") } };
    let value = match pick(input, "shape", "hexagon") {
        "circle" => "circle(50%)".into(),
        "ellipse" => "ellipse(50% 35%)".into(),
        _ => format!("polygon({})", points.iter().map(|(x, y)| format!("{} {}", coordinate(*x), coordinate(*y))).collect::<Vec<_>>().join(", ")),
    };
    let css = format!("clip-path: {value};");
    Ok(ToolOutput::text_only(&css).with_html(stage(&format!("<div style=\"width:200px;height:200px;background:linear-gradient(135deg,#EA580C,#F59E0B);{css}\"></div>"))))
}

tool! {
    GlassmorphismTool, Design, "glassmorphism", "Glassmorphism CSS Generator",
    "Build a frosted glass panel in CSS: a see-through fill, a blurred background, and a faint border.",
    keywords: ["css", "glass", "glassmorphism", "backdrop-filter", "blur", "frosted"],
    aliases: [],
    sample: "",
    inputs: [
        color_field("color", "Tint", "Colour of the glass", "#FFFFFF"),
        number("opacity", "Opacity (%)", "0 to 100. Raise it if text is hard to read", Some("25")),
        number("blur", "Blur (px)", "0 to 100", Some("12")),
        number("saturation", "Saturation (%)", "0 to 300. 100 leaves colours as they are", Some("160")),
        number("radius", "Corner Radius (px)", "0 to 200", Some("16")),
        number("border", "Border Opacity (%)", "0 removes the border", Some("35")),
    ],
    output: HtmlPreview "Glass Panel",
    run: glassmorphism,
}

fn glassmorphism(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let color = parse_color(pick(input, "color", "#FFFFFF"))?;
    let (blur, saturation) = (num(input, "blur", 12.0, 0.0, 100.0)?, num(input, "saturation", 160.0, 0.0, 300.0)?);
    let filter = format!("blur({}px){}", short(blur), if saturation == 100.0 { String::new() } else { format!(" saturate({}%)", short(saturation)) });
    let mut lines = vec![
        format!("background: {};", rgba(color, num(input, "opacity", 25.0, 0.0, 100.0)? / 100.0)),
        format!("-webkit-backdrop-filter: {filter};"),
        format!("backdrop-filter: {filter};"),
        format!("border-radius: {}px;", short(num(input, "radius", 16.0, 0.0, 200.0)?)),
    ];
    let border = num(input, "border", 35.0, 0.0, 100.0)? / 100.0;
    if border > 0.0 {
        lines.push(format!("border: 1px solid {};", rgba(color, border)));
    }
    let html = format!(
        "<div style=\"padding:48px;border-radius:14px;background:radial-gradient(circle at 20% 30%,#F59E0B 0 18%,transparent 19%),radial-gradient(circle at 80% 70%,#2563EB 0 24%,transparent 25%),linear-gradient(135deg,#EA580C,#7C3AED);\"><div style=\"height:130px;{}\"></div></div>",
        lines.join("")
    );
    Ok(ToolOutput::text_only(lines.join("\n")).with_html(html))
}

tool! {
    PxToRemTool, Design, "px-to-rem", "PX & REM Converter",
    "Convert pixels to rem units or back, for a single value or for every value in a block of CSS.",
    keywords: ["px", "rem", "css", "units", "convert", "font size", "pixels"],
    aliases: [("rem-to-px", "Convert rem units to pixels", [("mode", "to-px")])],
    sample: ".card {\n  padding: 24px 16px;\n  font-size: 18px;\n  border: 1px solid;\n}",
    inputs: [
        choice("mode", "Mode", "Direction", &["to-rem", "to-px"]),
        number("base", "Root Font Size (px)", "Browsers use 16 unless the page changes it", Some("16")),
        number("keep", "Keep Up To (px)", "Leaves small values such as 1px borders in pixels. 0 converts all", Some("1")),
    ],
    output: MultilineText "Result",
    run: px_to_rem,
}

fn px_to_rem(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let (from, to) = match pick(input, "mode", "to-rem") {
        "to-rem" => ("px", "rem"),
        "to-px" => ("rem", "px"),
        other => return unsupported("mode", other),
    };
    let (base, keep) = (num(input, "base", 16.0, 1.0, 1000.0)?, num(input, "keep", 1.0, 0.0, 1000.0)?);
    let convert = |n: f64| plain(((if to == "rem" { n / base } else { n * base }) * 10_000.0).round() / 10_000.0);
    let mut count = 0;
    let out = if let Ok(n) = text.trim().parse::<f64>() {
        if !n.is_finite() || n.abs() > 1e12 {
            return Err(err("enter an ordinary number"));
        }
        count = 1;
        format!("{}{to}", convert(n))
    } else {
        // The character before keeps names such as `icon-16px` whole.
        let pattern = Regex::new(&format!(r"(?i)(^|[^\w.#-])([+-]?(?:\d{{1,12}}(?:\.\d+)?|\.\d+)){from}\b")).map_err(failed)?;
        pattern
            .replace_all(text, |c: &Captures| {
                let n: f64 = c[2].parse().unwrap_or(0.0);
                // A dot or dash after the unit means a file or class name.
                let name = text[c.get(0).map_or(0, |m| m.end())..].starts_with(['.', '-']);
                if name || (to == "rem" && n.abs() <= keep && n != 0.0) {
                    return c[0].to_string();
                }
                count += 1;
                format!("{}{}{to}", &c[1], convert(n))
            })
            .into_owned()
    };
    Ok(ToolOutput::text_only(out).with_meta("converted", count.to_string()))
}

tool! {
    CssClampTool, Design, "css-clamp", "CSS Clamp Calculator",
    "Make a size that grows smoothly with the window between a smallest and a largest value, using CSS clamp().",
    keywords: ["css", "clamp", "fluid", "typography", "responsive", "vw", "font size"],
    aliases: [("fluid-type", "Make a font size that grows with the window", [])],
    sample: "",
    inputs: [
        number("min", "Smallest Size (px)", "Used on narrow windows", Some("16")),
        number("max", "Largest Size (px)", "Used on wide windows", Some("24")),
        number("min_width", "Narrow Window (px)", "Growth starts here", Some("360")),
        number("max_width", "Wide Window (px)", "Growth stops here", Some("1280")),
        number("base", "Root Font Size (px)", "Browsers use 16 unless the page changes it", Some("16")),
    ],
    output: MultilineText "CSS",
    run: css_clamp,
}

fn css_clamp(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (min, max) = (num(input, "min", 16.0, -10_000.0, 10_000.0)?, num(input, "max", 24.0, -10_000.0, 10_000.0)?);
    let (narrow, wide) = (num(input, "min_width", 360.0, 1.0, 100_000.0)?, num(input, "max_width", 1280.0, 1.0, 100_000.0)?);
    let base = num(input, "base", 16.0, 1.0, 1000.0)?;
    if narrow >= wide {
        return Err(err("the wide window must be wider than the narrow one"));
    }
    let slope = (max - min) / (wide - narrow);
    let start = min - slope * narrow;
    let rem = |v: f64| format!("{}rem", plain((v / base * 10_000.0).round() / 10_000.0));
    let vw = plain((slope.abs() * 1_000_000.0).round() / 10_000.0);
    // clamp() needs its lower bound first, even when the size shrinks as the window grows.
    let value = format!("clamp({}, {} {} {vw}vw, {})", rem(min.min(max)), rem(start), if slope < 0.0 { '-' } else { '+' }, rem(min.max(max)));
    let mut out = format!("font-size: {value};\n\n/* Size at each window width:");
    for width in [narrow, narrow + (wide - narrow) / 2.0, wide] {
        out.push_str(&format!("\n   {}px: {}px", short(width), short(start + slope * width)));
    }
    out.push_str(" */");
    // WCAG 1.4.4: text has to reach twice its size when a reader zooms in.
    let out = ToolOutput::text_only(out).with_meta("value", value);
    Ok(if max > 2.5 * min && min > 0.0 { out.with_meta("warning", "if this is a font size, such a wide range can stop text from growing when a reader zooms in") } else { out })
}

tool! {
    TypeScaleTool, Design, "type-scale", "Type Scale Generator",
    "Build a set of matching font sizes from a base size and a ratio, as CSS variables with a preview.",
    keywords: ["type scale", "typography", "font size", "modular scale", "css", "headings"],
    aliases: [],
    sample: "",
    inputs: [
        number("base", "Base Size (px)", "Body text size", Some("16")),
        choice("ratio", "Ratio", "How much each step grows", &["1.25 major third", "1.067 minor second", "1.125 major second", "1.2 minor third", "1.333 perfect fourth", "1.414 augmented fourth", "1.5 perfect fifth", "1.618 golden ratio"]),
        number("up", "Larger Steps", "1 to 12", Some("6")),
        number("down", "Smaller Steps", "0 to 5", Some("2")),
    ],
    output: HtmlPreview "Scale",
    run: type_scale,
}

fn type_scale(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let base = num(input, "base", 16.0, 4.0, 100.0)?;
    let raw = pick(input, "ratio", "1.25");
    let ratio: f64 = raw.split(' ').next().and_then(|r| r.parse().ok()).filter(|r| (1.01..=3.0).contains(r)).ok_or_else(|| err(format!("`{raw}` is not a ratio from 1.01 to 3")))?;
    let (up, down) = (int(input, "up", 6, 1, 12)?, int(input, "down", 2, 0, 5)?);
    const LARGE: [&str; 2] = ["lg", "xl"];
    const SMALL: [&str; 2] = ["sm", "xs"];
    let name = |step: i64| match step {
        0 => "base".to_string(),
        1 | 2 => LARGE[step as usize - 1].into(),
        3.. => format!("{}xl", step - 1),
        -2..=-1 => SMALL[(-step - 1) as usize].into(),
        _ => format!("{}xs", -step - 1),
    };
    let (mut css, mut html) = (String::from(":root {\n"), String::new());
    for step in (-down..=up).rev() {
        let size = base * ratio.powi(step as i32);
        css.push_str(&format!("  --text-{}: {}rem; /* {}px */\n", name(step), short(size / 16.0), short(size)));
        html.push_str(&format!("<div style=\"font-size:{}px;line-height:1.3;white-space:nowrap;\">{} &middot; {}px</div>", short(size), name(step), short(size)));
    }
    css.push('}');
    Ok(ToolOutput::text_only(css).with_html(format!("<div style=\"overflow-x:auto;\">{html}</div>")).with_meta("steps", (up + down + 1).to_string()))
}

fn to_linear(v: u8) -> f64 {
    let c = f64::from(v) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    ((if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
}

fn times(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

fn linear(c: (u8, u8, u8)) -> [f64; 3] {
    [to_linear(c.0), to_linear(c.1), to_linear(c.2)]
}

fn gamma(v: [f64; 3]) -> (u8, u8, u8) {
    (from_linear(v[0]), from_linear(v[1]), from_linear(v[2]))
}

// Björn Ottosson's Oklab, the space CSS uses for smooth mixing.
fn to_oklab(c: (u8, u8, u8)) -> [f64; 3] {
    let lms = times(&[[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]], linear(c)).map(f64::cbrt);
    times(&[[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]], lms)
}

fn from_oklab(lab: [f64; 3]) -> (u8, u8, u8) {
    let lms = times(&[[1.0, 0.3963377774, 0.2158037573], [1.0, -0.1055613458, -0.0638541728], [1.0, -0.0894841775, -1.2914855480]], lab).map(|v| v * v * v);
    gamma(times(&[[4.0767416621, -3.3077115913, 0.2309699292], [-1.2684380046, 2.6097574011, -0.3413193965], [-0.0041960863, -0.7034186147, 1.7076147010]], lms))
}

tool! {
    ColorMixTool, Design, "color-mix", "Colour Mixer",
    "Blend two colours and get the steps between them. Oklab keeps the middle bright and clean; sRGB matches older tools.",
    keywords: ["color", "colour", "mix", "blend", "oklab", "gradient", "steps", "interpolate"],
    aliases: [],
    sample: "",
    inputs: [
        color_field("color1", "First Colour", "Start", "#2563EB"),
        color_field("color2", "Second Colour", "End", "#F59E0B"),
        number("amount", "Second Colour (%)", "Share of the second colour in the mix", Some("50")),
        choice("space", "Mix In", "How to blend", &["oklab", "srgb"]),
        number("steps", "Steps", "Colours in the range from first to second, 2 to 50", Some("7")),
    ],
    output: HtmlPreview "Mix",
    run: color_mix,
}

fn color_mix(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (a, b) = (parse_color(pick(input, "color1", "#2563EB"))?, parse_color(pick(input, "color2", "#F59E0B"))?);
    let (amount, steps) = (num(input, "amount", 50.0, 0.0, 100.0)?, int(input, "steps", 7, 2, 50)?);
    let space = pick(input, "space", "oklab");
    let blend = |t: f64| {
        let mix = |x: [f64; 3], y: [f64; 3]| [0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * t);
        if space == "oklab" {
            return from_oklab(mix(to_oklab(a), to_oklab(b)));
        }
        let [r, g, b] = mix([a.0.into(), a.1.into(), a.2.into()], [b.0.into(), b.1.into(), b.2.into()]).map(|v| v.round() as u8);
        (r, g, b)
    };
    if !["oklab", "srgb"].contains(&space) {
        return unsupported("mixing space", space);
    }
    let mixed = hex_color(blend(amount / 100.0));
    let range: Vec<String> = (0..steps).map(|i| hex_color(blend(i as f64 / (steps - 1) as f64))).collect();
    let css = format!("color-mix(in {space}, {}, {} {}%)", hex_color(a), hex_color(b), short(amount));
    let swatches: String = range.iter().map(|c| format!("<div title=\"{c}\" style=\"flex:1;height:70px;background:{c};\"></div>")).collect();
    let html = format!("<div style=\"height:90px;border-radius:12px 12px 0 0;background:{mixed};\"></div><div style=\"display:flex;border-radius:0 0 12px 12px;overflow:hidden;\">{swatches}</div>");
    Ok(ToolOutput::text_only(format!("{mixed}\n\n{css}\n\n{}", range.join("\n"))).with_html(html).with_meta("mix", mixed))
}

// Machado, Oliveira, and Fernandes (2009) at full severity, for linear RGB.
const VISION: &[(&str, &str, [[f64; 3]; 3])] = &[
    ("deuteranopia", "no green cones", [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]]),
    ("protanopia", "no red cones", [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]]),
    ("tritanopia", "no blue cones", [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]]),
    ("achromatopsia", "no colour", [[0.2126, 0.7152, 0.0722], [0.2126, 0.7152, 0.0722], [0.2126, 0.7152, 0.0722]]),
];

tool! {
    ColorBlindnessTool, Design, "color-blindness", "Colour Blindness Simulator",
    "See how a picture or a set of colours looks to people with colour blindness, and which of your colours they cannot tell apart.",
    keywords: ["color blind", "colour blind", "accessibility", "deuteranopia", "protanopia", "tritanopia", "simulate"],
    aliases: [],
    sample: "#DC2626\n#16A34A\n#2563EB\n#F59E0B",
    inputs: [
        file_field("Picture", "Or list colours as text, one per line", &["image/*"], false),
        choice("kind", "Type", "Red and green types affect about 1 in 12 men", &["all", "deuteranopia", "protanopia", "tritanopia", "achromatopsia"]),
    ],
    output: HtmlPreview "Simulation",
    run: color_blindness,
}

fn color_blindness(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let kind = pick(input, "kind", "all");
    let chosen: Vec<_> = VISION.iter().filter(|v| kind == "all" || v.0 == kind).collect();
    if chosen.is_empty() {
        return unsupported("type", kind);
    }
    if let Some(file) = input.files.first() {
        let img = super::images::load_image(&file.bytes).map_err(|e| err(format!("cannot read this picture: {e}")))?.to_rgba8();
        let table: Vec<f64> = (0..=255).map(to_linear).collect();
        let back: Vec<u8> = (0..=4095).map(|i| from_linear(f64::from(i) / 4095.0)).collect();
        let mut out = ToolOutput::text_only(format!("Made {} version{} of {}", chosen.len(), if chosen.len() == 1 { "" } else { "s" }, file.name));
        for (name, _, matrix) in chosen {
            let mut copy = img.clone();
            for p in copy.pixels_mut() {
                let seen = times(matrix, [table[p[0] as usize], table[p[1] as usize], table[p[2] as usize]]);
                for (channel, v) in seen.iter().enumerate() {
                    // ponytail: 12-bit table for speed; very dark tones can be off by a few levels.
                    p[channel] = if *v < 0.02 { from_linear(*v) } else { back[(v.min(1.0) * 4095.0).round() as usize] };
                }
            }
            let bytes = encode_image(&copy.into(), "png", 100)?;
            out = out.with_file(FilePayload { name: format!("{}-{name}.png", safe_name(stem(&file.name), "picture")), mime: "image/png".into(), bytes });
        }
        return Ok(out);
    }
    let colors = text(input)?.split(['\n', ';']).map(str::trim).filter(|l| !l.is_empty()).map(parse_color).collect::<Result<Vec<_>, _>>()?;
    if colors.len() > 50 {
        return Err(err("list at most 50 colours"));
    }
    let strip = |cs: &[(u8, u8, u8)]| cs.iter().map(|c| format!("<div style=\"flex:1;height:44px;background:{};\"></div>", hex_color(*c))).collect::<String>();
    let mut html = format!("<div>Original</div><div style=\"display:flex;margin-bottom:10px;\">{}</div>", strip(&colors));
    let mut out = Vec::new();
    for (name, meaning, matrix) in chosen {
        let seen: Vec<_> = colors.iter().map(|c| gamma(times(matrix, linear(*c)))).collect();
        html.push_str(&format!("<div>{name}</div><div style=\"display:flex;margin-bottom:10px;\">{}</div>", strip(&seen)));
        let mut lines = vec![format!("{name} ({meaning})")];
        lines.extend(colors.iter().zip(&seen).map(|(c, s)| format!("  {} looks like {}", hex_color(*c), hex_color(*s))));
        let apart = |x: (u8, u8, u8), y: (u8, u8, u8)| to_oklab(x).iter().zip(to_oklab(y)).map(|(p, q)| (p - q).powi(2)).sum::<f64>().sqrt();
        for i in 0..colors.len() {
            for j in i + 1..colors.len() {
                // About 0.02 is the smallest difference people notice; small shapes need several times that.
                if apart(seen[i], seen[j]) < 0.08 && apart(colors[i], colors[j]) >= 0.08 {
                    lines.push(format!("  Hard to tell apart: {} and {}", hex_color(colors[i]), hex_color(colors[j])));
                }
            }
        }
        out.push(lines.join("\n"));
    }
    Ok(ToolOutput::text_only(out.join("\n\n")).with_html(html))
}

/// SVG text and a base file name, from a file or from the text box. Refuses nesting deep enough to exhaust the stack.
pub fn svg_source(input: &ToolInput) -> Result<(String, String), ToolError> {
    let (source, name) = match input.files.first() {
        Some(f) => (String::from_utf8(f.bytes.clone()).map_err(|_| err("this is not a plain SVG file; unpack .svgz files first"))?, safe_name(stem(&f.name), "image")),
        None => (text(input)?.to_string(), "image".into()),
    };
    let (mut depth, mut svg) = (0, false);
    let mut reader = quick_xml::Reader::from_str(&source);
    loop {
        match reader.read_event().map_err(|e| err(format!("invalid SVG: {e}")))? {
            Event::Start(e) => {
                svg |= e.local_name().as_ref() == "svg";
                depth += 1;
                if depth > 200 {
                    return Err(err("this SVG is nested more than 200 levels deep"));
                }
            }
            Event::End(_) => depth -= 1,
            Event::Empty(e) => svg |= e.local_name().as_ref() == "svg",
            Event::Eof => break,
            _ => {}
        }
    }
    if !svg || depth != 0 {
        return Err(err(if svg { "invalid SVG: a tag is not closed" } else { "this is not an SVG" }));
    }
    Ok((source, name))
}

tool! {
    SvgOptimizeTool, Design, "svg-optimize", "SVG Optimizer",
    "Shrink an SVG by removing comments, editor data, and spare digits. Ids, classes, titles, and animations stay, so styles and scripts keep working.",
    keywords: ["svg", "optimize", "minify", "compress", "svgo", "clean", "icon"],
    aliases: [("svg-minify", "Make an SVG file smaller", [])],
    sample: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\n  <!-- a dot -->\n  <circle cx=\"50.000001\" cy=\"50\" r=\"40.12345678\" fill=\"#EA580C\"></circle>\n</svg>",
    inputs: [
        file_field("SVG File", "Or paste the SVG code", &[".svg"], false),
        number("precision", "Decimals", "0 to 8 digits after the point. Raise it if shapes shift", Some("3")),
    ],
    output: MultilineText "Optimized SVG",
    run: svg_optimize,
}

/// A rounded number in its shortest form: `-0.50` becomes `-.5`.
fn short_number(value: f64, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    match s {
        "-0" | "" => "0".into(),
        s => s.strip_prefix("0.").map(|r| format!(".{r}")).or_else(|| s.strip_prefix("-0.").map(|r| format!("-.{r}"))).unwrap_or_else(|| s.to_string()),
    }
}

/// Rounds and joins the numbers of path data or a point list. `None` leaves anything unusual alone.
fn shrink_numbers(data: &str, decimals: usize) -> Option<String> {
    let b = data.as_bytes();
    let (mut out, mut i, mut command, mut index) = (String::with_capacity(data.len()), 0, b' ', 0usize);
    let mut last = String::new();
    while i < b.len() {
        match b[i] {
            b' ' | b',' | b'\t' | b'\n' | b'\r' => i += 1,
            c if c.is_ascii_alphabetic() => {
                if !b"MmLlHhVvCcSsQqTtAaZz".contains(&c) {
                    return None;
                }
                out.push(c as char);
                (command, index, i) = (c, 0, i + 1);
                last.clear();
            }
            _ => {
                let start = i;
                // The two flags of an arc are single digits and may have no space after them.
                let value = if command.eq_ignore_ascii_case(&b'a') && matches!(index % 7, 3 | 4) {
                    i += 1;
                    matches!(b[start], b'0' | b'1').then(|| (b[start] as char).to_string())?
                } else {
                    i += matches!(b[i], b'+' | b'-') as usize;
                    let mut dot = false;
                    while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !dot)) {
                        dot |= b[i] == b'.';
                        i += 1;
                    }
                    if i < b.len() && matches!(b[i], b'e' | b'E') {
                        i += 1;
                        i += (i < b.len() && matches!(b[i], b'+' | b'-')) as usize;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let n: f64 = data.get(start..i)?.parse().ok()?;
                    if !n.is_finite() || n.abs() > 1e12 {
                        return None;
                    }
                    short_number(n, decimals)
                };
                // A minus sign, or a second decimal point, already separates two numbers.
                if !last.is_empty() && !value.starts_with('-') && !(value.starts_with('.') && last.contains('.')) {
                    out.push(' ');
                }
                out.push_str(&value);
                last = value;
                index += 1;
            }
        }
    }
    Some(out)
}

const EDITOR_DATA: &[&str] = &["inkscape.org", "sodipodi.sourceforge", "ns.adobe.com", "bohemiancoding.com", "figma.com", "serif.com", "creativecommons.org/ns", "web.resource.org/cc", "purl.org/dc", "22-rdf-syntax-ns", "vectornator.io"];

fn svg_optimize(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (source, name) = svg_source(input)?;
    let precision = int(input, "precision", 3, 0, 8)? as usize;
    let mut reader = quick_xml::Reader::from_str(&source);
    let mut writer = quick_xml::Writer::new(Vec::new());
    // Prefixes of editor data, the depth of a dropped element, elements whose text matters, and extra digits for tiny drawings.
    let (mut editor, mut skip, mut open, mut extra) = (HashSet::<String>::new(), 0usize, Vec::<(String, bool)>::new(), 0usize);
    let mut pending: Option<BytesStart> = None;
    macro_rules! flush {
        () => {
            if let Some(tag) = pending.take() {
                writer.write_event(Event::Start(tag)).map_err(failed)?;
            }
        };
    }
    loop {
        let event = reader.read_event().map_err(|e| err(format!("invalid SVG: {e}")))?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Eof => break,
            Event::End(_) if skip > 0 => skip -= 1,
            Event::Start(_) if skip > 0 => skip += 1,
            _ if skip > 0 => {}
            Event::Start(tag) | Event::Empty(tag) => {
                for a in tag.attributes().flatten() {
                    if let Some(prefix) = a.key.as_ref().strip_prefix("xmlns:") {
                        if EDITOR_DATA.iter().any(|known| a.value.contains(known)) {
                            editor.insert(prefix.to_string());
                        }
                    }
                }
                let is_editor = |key: &str| key.split_once(':').is_some_and(|(p, _)| editor.contains(p));
                let full = tag.name().as_ref().to_string();
                if full == "metadata" || is_editor(&full) {
                    skip = !empty as usize;
                    continue;
                }
                flush!();
                let mut keep_space = open.last().is_some_and(|(_, k)| *k) || matches!(tag.local_name().as_ref(), "text" | "style" | "script" | "foreignObject" | "title" | "desc");
                let mut clean = BytesStart::new(full.clone());
                for a in tag.attributes() {
                    let a = a.map_err(|e| err(format!("invalid SVG: {e}")))?;
                    let key = a.key.as_ref();
                    if is_editor(key) || key.strip_prefix("xmlns:").is_some_and(|p| editor.contains(p)) {
                        continue;
                    }
                    let value = a.value.to_string();
                    if key == "xml:space" {
                        keep_space = value == "preserve";
                    }
                    if key == "viewBox" && open.is_empty() {
                        let size = value.split([' ', ',']).filter_map(|n| n.parse::<f64>().ok()).skip(2).fold(0.0, f64::max);
                        if size > 0.0 {
                            extra = (100.0 / size).log10().ceil().clamp(0.0, 6.0) as usize;
                        }
                    }
                    let digits = precision + extra;
                    let value = match key {
                        "d" | "points" => shrink_numbers(&value, digits).unwrap_or(value),
                        "x" | "y" | "cx" | "cy" | "r" | "rx" | "ry" | "x1" | "y1" | "x2" | "y2" | "width" | "height" | "stroke-width" => value.parse::<f64>().ok().filter(|n| n.is_finite() && n.abs() < 1e12).map_or(value, |n| short_number(n, digits)),
                        _ => value,
                    };
                    // Passed on as written, since its entities are already escaped. Single-quoted values may hold bare double quotes.
                    clean.push_attribute(Attribute { key: a.key, value: value.replace('"', "&quot;").into() });
                }
                if empty {
                    writer.write_event(Event::Empty(clean)).map_err(failed)?;
                } else {
                    open.push((full, keep_space));
                    pending = Some(clean);
                }
            }
            Event::End(tag) => {
                open.pop();
                // An element with nothing inside needs no closing tag.
                match pending.take() {
                    Some(start) => writer.write_event(Event::Empty(start)).map_err(failed)?,
                    None => writer.write_event(Event::End(tag)).map_err(failed)?,
                }
            }
            Event::Comment(_) | Event::PI(_) | Event::Decl(_) => {}
            // Entities declared here may be used further down.
            Event::DocType(d) => {
                if d.contains("<!ENTITY") {
                    writer.write_event(Event::DocType(d)).map_err(failed)?;
                }
            }
            Event::Text(t) if !open.last().is_some_and(|(_, k)| *k) && t.trim().is_empty() => {}
            other => {
                flush!();
                writer.write_event(other).map_err(failed)?;
            }
        }
    }
    let out = String::from_utf8(writer.into_inner()).map_err(failed)?;
    let saved = 100.0 - out.len() as f64 * 100.0 / source.len() as f64;
    Ok(ToolOutput::text_only(&out)
        .with_meta("before", format!("{} bytes", source.len()))
        .with_meta("after", format!("{} bytes ({saved:.0}% smaller)", out.len()))
        .with_file(FilePayload { name: format!("{name}-min.svg"), mime: "image/svg+xml".into(), bytes: out.into_bytes() }))
}

tool! {
    SvgToPngTool, Design, "svg-to-png", "SVG to PNG Converter",
    "Turn an SVG into a PNG, JPEG, or WebP picture at any size. All text is drawn in one built-in font, so convert text to outlines first if its look matters.",
    keywords: ["svg", "png", "convert", "rasterize", "jpg", "webp", "icon", "export"],
    aliases: [("svg-to-jpg", "Turn an SVG into a JPEG picture", [("format", "jpg")])],
    sample: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\n  <circle cx=\"50\" cy=\"50\" r=\"45\" fill=\"#EA580C\"/>\n  <text x=\"50\" y=\"58\" font-size=\"24\" text-anchor=\"middle\" fill=\"white\">Hi</text>\n</svg>",
    inputs: [
        file_field("SVG File", "Or paste the SVG code", &[".svg"], false),
        number("width", "Width (px)", "Blank uses the SVG's own size. The height follows", None),
        number("scale", "Scale", "Multiplies the SVG's own size when no width is set, such as 2 for sharp screens", Some("1")),
        choice("format", "Format", "JPEG has no transparency", &["png", "jpg", "webp"]),
        text_field("background", "Background", "A colour such as #FFFFFF. Blank stays transparent, or white for JPEG", None),
    ],
    output: MultilineText "Summary",
    run: svg_to_png,
}

/// Replaces two kinds of colour the renderer would draw as black: Display P3, which design apps export, and CSS variables.
fn plain_colors(source: &str) -> Result<(String, bool), ToolError> {
    let p3 = Regex::new(r"(?i)color\(\s*display-p3\s+([\d.]+)\s+([\d.]+)\s+([\d.]+)\s*(?:/\s*([\d.]+)\s*)?\)").map_err(failed)?;
    let source = p3.replace_all(source, |c: &Captures| {
        let n = |i: usize| c.get(i).and_then(|v| v.as_str().parse::<f64>().ok()).unwrap_or(1.0).clamp(0.0, 1.0);
        let light = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let srgb = times(&[[1.2249402, -0.2249402, 0.0], [-0.0420570, 1.0420570, 0.0], [-0.0196376, -0.0786361, 1.0982736]], [light(n(1)), light(n(2)), light(n(3))]);
        rgba(gamma(srgb), n(4))
    });
    // ponytail: uses the fallback only; variables set in the SVG's own <style> would need a CSS engine.
    let variable = Regex::new(r"var\(\s*--[\w-]+\s*(?:,\s*((?:[^()]|\([^()]*\))*))?\)").map_err(failed)?;
    let mut missing = false;
    let out = variable.replace_all(&source, |c: &Captures| match c.get(1) {
        Some(fallback) => fallback.as_str().trim().to_string(),
        None => {
            missing = true;
            "inherit".into()
        }
    });
    Ok((out.into_owned(), missing))
}

/// Draws an SVG. Links to other files are ignored, so a picture cannot read anything from the computer.
pub fn render_svg(source: &str, size: impl FnOnce(f32, f32) -> Result<f64, ToolError>, background: Option<(u8, u8, u8)>) -> Result<tiny_skia::Pixmap, ToolError> {
    const FAMILY: &str = "Ubuntu";
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_font_source(usvg::fontdb::Source::Binary(Arc::new(epaint_default_fonts::UBUNTU_LIGHT)));
    let family = fonts.faces().next().and_then(|f| f.families.first()).map_or(FAMILY.to_string(), |f| f.0.clone());
    fonts.set_serif_family(&family);
    fonts.set_sans_serif_family(&family);
    fonts.set_monospace_family(&family);
    fonts.set_cursive_family(&family);
    fonts.set_fantasy_family(&family);
    let mut options = usvg::Options { font_family: family, fontdb: Arc::new(fonts), ..Default::default() };
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_str(source, &options).map_err(|e| err(format!("cannot draw this SVG: {e}")))?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = size(w, h)?;
    let (width, height) = ((f64::from(w) * scale).round().max(1.0), (f64::from(h) * scale).round().max(1.0));
    if width > 16_384.0 || height > 16_384.0 || width * height > 50_000_000.0 {
        return Err(err(format!("{width} x {height} pixels is too large; the limit is 50 million pixels")));
    }
    let mut pixels = tiny_skia::Pixmap::new(width as u32, height as u32).ok_or_else(|| err("the picture has no size"))?;
    if let Some((r, g, b)) = background {
        pixels.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
    }
    resvg::render(&tree, tiny_skia::Transform::from_scale((width / f64::from(w)) as f32, (height / f64::from(h)) as f32), &mut pixels.as_mut());
    Ok(pixels)
}

fn svg_to_png(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (source, name) = svg_source(input)?;
    let (format, mime) = match pick(input, "format", "png") {
        "png" => ("png", "image/png"),
        "jpg" | "jpeg" => ("jpg", "image/jpeg"),
        "webp" => ("webp", "image/webp"),
        other => return unsupported("format", other),
    };
    let background = match param(input, "background") {
        "" | "transparent" => (format == "jpg").then_some((255, 255, 255)),
        color => Some(parse_color(color)?),
    };
    let scale = num(input, "scale", 1.0, 0.01, 100.0)?;
    let width = if param(input, "width").is_empty() { None } else { Some(int(input, "width", 0, 1, 16_384)? as f64) };
    let (source, missing) = plain_colors(&source)?;
    let pixels = render_svg(&source, |w, _| Ok(width.map_or(scale, |want| want / f64::from(w))), background)?;
    let (w, h) = (pixels.width(), pixels.height());
    let raw = pixels.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    let img = image::RgbaImage::from_raw(w, h, raw).ok_or_else(|| err("the picture has no size"))?;
    let bytes = encode_image(&img.into(), format, 92)?;
    let out = ToolOutput::text_only(format!("{w} x {h} pixels, {} bytes", bytes.len())).with_meta("dimensions", format!("{w}x{h}")).with_file(FilePayload { name: format!("{name}.{format}"), mime: mime.into(), bytes });
    Ok(if missing { out.with_meta("warning", "this SVG takes some colours from the web page around it, so those parts may be missing") } else { out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::util::testing::*;
    use crate::ToolRegistry;

    #[test]
    fn css_generators() {
        assert_eq!(out("box-shadow", "", &[("x", "-2"), ("color", "#000")]), "box-shadow: -2px 12px 32px 0 rgba(0, 0, 0, 0.25);");
        let layered = out("box-shadow", "", &[("layers", "3"), ("inset", "yes")]);
        assert!(layered.matches("inset 0 ").count() == 3 && layered.contains("0 3px 8px 0"), "{layered}");
        assert_eq!(out("border-radius", "", &[("top_right", "0")]), "border-radius: 24px 0 24px 24px;");
        assert_eq!(out("border-radius", "", &[("top_left", "60/30"), ("unit", "%")]), "border-radius: 60% / 30%;");
        assert_eq!(out("clip-path", "", &[("shape", "regular"), ("points", "4")]), "clip-path: polygon(50% 0, 100% 50%, 50% 100%, 0 50%);");
        has("clip-path", "", &[("shape", "custom"), ("custom", "0 0, 100% 0, 50 100")], &["polygon(0 0, 100% 0, 50% 100%)"]);
        has("glassmorphism", "", &[("saturation", "100")], &["rgba(255, 255, 255, 0.25)", "-webkit-backdrop-filter: blur(12px);", "border: 1px"]);
        bad("box-shadow", "", &[("blur", "-1")]);
        bad("box-shadow", "", &[("color", "#é1")]);
        bad("border-radius", "", &[("top_left", "1\"><script>")]);
        bad("clip-path", "", &[("shape", "custom"), ("custom", "0 0, 1 1")]);
        bad("clip-path", "", &[("shape", "custom"), ("custom", "0 0, 1 <b>, 3 3")]);
        bad("glassmorphism", "", &[("blur", "x")]);
    }

    #[test]
    fn sizes() {
        let css = "a{padding:24px -8px;border:1px;font:12px/1.5px x;width:calc(100%-16PX);background:url(i-16px.png)}.w-16px{--a:0.5px}";
        assert_eq!(out("px-to-rem", css, &[]), "a{padding:1.5rem -0.5rem;border:1px;font:0.75rem/0.0938rem x;width:calc(100%-1rem);background:url(i-16px.png)}.w-16px{--a:0.5px}");
        assert_eq!(out("px-to-rem", "20", &[("base", "10")]), "2rem");
        assert_eq!(out("rem-to-px", "margin: 1.25rem .5rem", &[]), "margin: 20px 8px");
        bad("px-to-rem", "", &[]);
        bad("px-to-rem", "NaN", &[]);
        has("css-clamp", "", &[("min", "16"), ("max", "32"), ("min_width", "400"), ("max_width", "1200")], &["clamp(1rem, 0.5rem + 2vw, 2rem)", "800px: 24px"]);
        has("css-clamp", "", &[("min", "32"), ("max", "16"), ("min_width", "400"), ("max_width", "1200")], &["clamp(1rem, 2.5rem - 2vw, 2rem)"]);
        bad("css-clamp", "", &[("min_width", "1280")]);
        has("type-scale", "", &[], &["--text-base: 1rem; /* 16px */", "--text-lg: 1.25rem", "--text-xs: 0.64rem", "--text-5xl: 3.815rem"]);
        bad("type-scale", "", &[("ratio", "9")]);
    }

    #[test]
    fn colors() {
        // Reference values from the CSS Color 4 sample code.
        let lab = to_oklab((255, 0, 0));
        assert!((lab[0] - 0.62796).abs() < 1e-4 && (lab[1] - 0.22486).abs() < 1e-4 && (lab[2] - 0.12585).abs() < 1e-4, "{lab:?}");
        for c in [(0, 0, 0), (255, 255, 255), (37, 99, 235), (1, 2, 3)] {
            assert_eq!(from_oklab(to_oklab(c)), c);
        }
        has("color-mix", "", &[("color1", "#000"), ("color2", "#fff"), ("space", "srgb"), ("steps", "3")], &["#808080\n\ncolor-mix(in srgb, #000000, #FFFFFF 50%)\n\n#000000\n#808080\n#FFFFFF"]);
        has("color-mix", "", &[("color1", "#000"), ("color2", "#fff")], &["#636363"]);
        bad("color-mix", "", &[("space", "lch")]);
        has("color-blindness", "#FFFFFF\n#808080", &[], &["#FFFFFF looks like #FFFFFF", "#808080 looks like #808080"]);
        has("color-blindness", "#C2410C\n#4D7C0F", &[("kind", "deuteranopia")], &["Hard to tell apart"]);
        bad("color-blindness", "blue-ish", &[]);
        let red = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 128]));
        let file = FilePayload { name: "a.png".into(), mime: String::new(), bytes: encode_image(&red.into(), "png", 100).unwrap() };
        let made = ToolRegistry::new().execute("color-blindness", ToolInput::default().with_file(file)).unwrap();
        let first = image::load_from_memory(&made.files[0].bytes).unwrap().to_rgba8();
        let (r, g, b) = gamma(times(&VISION[0].2, [1.0, 0.0, 0.0]));
        assert_eq!((made.files.len(), first.get_pixel(0, 0).0), (4, [r, g, b, 128]));
    }

    const DRAWING: &str = "<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" viewBox=\"0 0 200 200\" inkscape:version=\"1\">\n <metadata><a/></metadata><inkscape:view><b/></inkscape:view>\n <style>.a { fill: #EA580C }</style>\n <g id=\"k\"></g>\n <path class=\"a\" d=\"M 10.00001,10.5 a 40.5 40.5 0 01.50001.5 L 90 -0.5 l-20.25,60.75 A30 30 0 1 0 50,50 z\"/>\n <text x=\"20\" y=\"150\" font-size=\"30\">a <tspan>b</tspan> &amp; c</text>\n</svg>";

    #[test]
    fn svg_shrinks_without_changing() {
        let small = out("svg-optimize", DRAWING, &[]);
        assert_eq!(small, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 200\"><style>.a { fill: #EA580C }</style><g id=\"k\"/><path class=\"a\" d=\"M10 10.5a40.5 40.5 0 0 1 .5.5L90-.5l-20.25 60.75A30 30 0 1 0 50 50z\"/><text x=\"20\" y=\"150\" font-size=\"30\">a <tspan>b</tspan> &amp; c</text></svg>");
        let draw = |s: &str| render_svg(s, |_, _| Ok(1.0), None).unwrap();
        let (a, b) = (draw(DRAWING), draw(&small));
        assert!(a.data().iter().any(|v| *v > 0) && a.data().iter().zip(b.data()).all(|(x, y)| x.abs_diff(*y) <= 2));
        // A drawing one unit wide needs more digits than one a hundred wide.
        has("svg-optimize", "<svg viewBox=\"0 0 1 1\"><path d=\"M.12345678 0h1\"/></svg>", &[], &["M.12346 0h1"]);
        has("svg-optimize", "<svg a='\"' b=\"&quot;&amp;\"/>", &[], &["<svg a=\"&quot;\" b=\"&quot;&amp;\"/>"]);
        has("svg-optimize", "<svg><path d=\"M1 1 b 2\"/></svg>", &[], &["M1 1 b 2"]);
        bad("svg-optimize", "<p>hi</p>", &[]);
        bad("svg-optimize", "<svg><g></svg>", &[]);
        bad("svg-optimize", &format!("<svg>{}", "<g>".repeat(100_000)), &[]);
    }

    #[test]
    fn svg_becomes_a_picture() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"10\"><rect width=\"10\" height=\"10\" fill=\"#102030\"/></svg>";
        let made = call("svg-to-png", svg, &[("width", "40")]).unwrap();
        let img = image::load_from_memory(&made.files[0].bytes).unwrap().to_rgba8();
        assert_eq!((img.dimensions(), img.get_pixel(5, 5).0, img.get_pixel(35, 5).0), ((40, 20), [16, 32, 48, 255], [0, 0, 0, 0]));
        let jpg = call("svg-to-jpg", svg, &[]).unwrap();
        assert!(image::load_from_memory(&jpg.files[0].bytes).unwrap().to_rgb8().get_pixel(18, 5).0.iter().all(|v| *v > 240));
        // Text needs the built-in font, and linked files must stay unread.
        let words = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"20\"><image href=\"/etc/hosts\" width=\"9\" height=\"9\"/><text y=\"15\" font-family=\"Courier, monospace\" font-weight=\"bold\">Hi</text></svg>";
        assert!(render_svg(words, |_, _| Ok(1.0), None).unwrap().data().iter().any(|v| *v > 0));
        // Display P3 colours become the nearest sRGB ones, and CSS variables use their fallback.
        let wide = "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='9'><rect width='10' height='9' style='fill:red;fill:color(display-p3 0.4745 0.2552 0.7537)'/><rect x='10' width='10' height='9' fill='var(--a, rgb(1, 2, 3))'/></svg>";
        let img = image::load_from_memory(&call("svg-to-png", wide, &[]).unwrap().files[0].bytes).unwrap().to_rgb8();
        assert!(img.get_pixel(4, 4).0.iter().zip([130, 61, 199u8]).all(|(a, b)| a.abs_diff(b) <= 1) && img.get_pixel(15, 4).0 == [1, 2, 3], "{:?}", img.get_pixel(4, 4));
        bad("svg-to-png", svg, &[("scale", "0")]);
        bad("svg-to-png", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9000\" height=\"9000\"/>", &[]);
        bad("svg-to-png", "nope", &[]);
    }
}
