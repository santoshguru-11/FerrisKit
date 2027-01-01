//! CSV column editing, statistics, charts, and reformatting.
use super::data_ext::{delimiter_field, read_table, write_rows};
use super::util::*;
use crate::tool::{FilePayload, ToolError, ToolInput, ToolOutput};
use std::collections::HashMap;

tool! {
    CsvColumnsTool, Data, "csv-columns", "CSV Column Editor",
    "Split one column into several, merge columns into one, or fill empty cells with a value or the cell above.",
    keywords: ["csv", "split column", "merge columns", "combine", "fill", "missing", "empty cells"],
    aliases: [
        ("csv-split-column", "Split a CSV column at a separator", [("mode", "split")]),
        ("csv-merge-columns", "Merge CSV columns into one", [("mode", "merge")]),
        ("csv-fill", "Fill empty CSV cells", [("mode", "fill")]),
    ],
    sample: "name,city,country\nAna Silva,Lisbon,Portugal\nBen Olsen,,Norway\nCleo Ray,Paris,France",
    inputs: [
        choice("mode", "Mode", "`split` one column, `merge` several, or `fill` empty cells", &["split", "merge", "fill"]),
        text_field("columns", "Columns", "Names or numbers, separated by commas. Blank uses the first to split, or all to merge or fill", None),
        text_field("separator", "Separator", "Where to split, or what to put between merged values. Blank is a space; \\t is a tab", None),
        text_field("name", "New Name", "Name of the merged column, or names for the split parts separated by commas", None),
        text_field("value", "Fill With", "For `fill`: text, or `previous` to copy the cell above", Some("previous")),
        delimiter_field(),
    ],
    output: MultilineText "Result CSV",
    run: csv_columns,
}

fn csv_columns(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut table = read_table(text(input)?, param(input, "delimiter"))?;
    let mode = pick(input, "mode", "split");
    let chosen = table.columns(param(input, "columns"))?;
    let separator = match input.param("separator") { None | Some("") => " ".to_string(), Some(s) => unescape(s) };
    let all: Vec<usize> = (0..table.headers.len()).collect();
    let name = param(input, "name");
    match mode {
        "split" => {
            let at = match chosen[..] { [] => 0, [one] => one, _ => return Err(err("choose one column to split")) };
            let parts: Vec<Vec<String>> = table.rows.iter().map(|r| if r[at].is_empty() { vec![] } else { r[at].split(&separator).map(|p| p.trim().to_string()).collect() }).collect();
            let width = parts.iter().map(Vec::len).max().unwrap_or(1).max(1);
            if width > 1000 || width * table.rows.len() > 5_000_000 {
                return Err(err("this would make too many columns; check the separator"));
            }
            let given: Vec<&str> = name.split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
            let old = table.headers[at].clone();
            table.headers.splice(at..=at, (0..width).map(|i| given.get(i).map_or_else(|| format!("{old}_{}", i + 1), |n| n.to_string())));
            for (row, mut part) in table.rows.iter_mut().zip(parts) {
                part.resize(width, String::new());
                row.splice(at..=at, part);
            }
        }
        "merge" => {
            let chosen = if chosen.is_empty() { all } else { chosen };
            if chosen.len() < 2 {
                return Err(err("choose at least two columns to merge"));
            }
            let first = *chosen.iter().min().unwrap_or(&0);
            let title = if name.is_empty() { chosen.iter().map(|c| table.headers[*c].as_str()).collect::<Vec<_>>().join("_") } else { name.to_string() };
            let merge = |row: &mut Vec<String>, value: String| {
                let mut i = 0;
                row.retain(|_| { i += 1; !chosen.contains(&(i - 1)) || i - 1 == first });
                row[first] = value;
            };
            merge(&mut table.headers, title);
            for row in &mut table.rows {
                let value = chosen.iter().map(|c| row[*c].trim()).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(&separator);
                merge(row, value);
            }
        }
        "fill" => {
            let chosen = if chosen.is_empty() { all } else { chosen };
            let value = pick(input, "value", "previous");
            let mut filled = 0;
            for column in chosen {
                let mut last = String::new();
                for row in &mut table.rows {
                    if row[column].trim().is_empty() {
                        let new = if value == "previous" { &last } else { value };
                        filled += !new.is_empty() as usize;
                        row[column] = new.to_string();
                    } else if value == "previous" {
                        last.clone_from(&row[column]);
                    }
                }
            }
            return Ok(table.output()?.with_meta("filled", filled.to_string()));
        }
        other => return unsupported("mode", other),
    }
    table.output()
}

tool! {
    CsvStatsTool, Data, "csv-stats", "CSV Column Statistics",
    "Profile every column of a CSV: its type, missing and unique values, smallest, largest, and average, and the most common value.",
    keywords: ["csv", "analyze", "profile", "statistics", "missing values", "summary", "describe"],
    aliases: [("csv-analyze", "Profile every column of a CSV", [])],
    sample: "name,city,age\nAna,Lisbon,34\nBen,Oslo,\nCleo,Lisbon,27\nDan,Rome,41",
    inputs: [delimiter_field()],
    output: MultilineText "Profile",
    run: csv_stats,
}

fn csv_stats(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    let round = |v: f64| plain((v * 1e4).round() / 1e4);
    let mut rows = vec![["Column", "Type", "Missing", "Unique", "Min", "Max", "Mean", "Median", "Most common"].map(String::from)];
    let mut missing_total = 0;
    for (c, header) in table.headers.iter().enumerate() {
        let values: Vec<&str> = table.rows.iter().map(|r| r[c].trim()).filter(|v| !v.is_empty() && !["na", "n/a", "null", "nan"].contains(&v.to_lowercase().as_str())).collect();
        let missing = table.rows.len() - values.len();
        missing_total += missing;
        let mut counts: HashMap<&str, usize> = HashMap::new();
        values.iter().for_each(|v| *counts.entry(v).or_default() += 1);
        let common = counts.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).filter(|m| *m.1 > 1).map_or("-".into(), |(v, n)| format!("{} ({n})", v.chars().take(30).collect::<String>()));
        let numbers: Option<Vec<f64>> = values.iter().map(|v| v.parse().ok().filter(|n: &f64| n.is_finite())).collect();
        let (kind, figures) = match numbers.filter(|n| !n.is_empty()) {
            Some(mut n) => {
                n.sort_by(f64::total_cmp);
                let middle = (n[(n.len() - 1) / 2] + n[n.len() / 2]) / 2.0;
                ("number", [n[0], n[n.len() - 1], n.iter().map(|v| v / n.len() as f64).sum(), middle].map(round))
            }
            None => (if values.is_empty() { "empty" } else { "text" }, ["-"; 4].map(String::from)),
        };
        let [min, max, mean, median] = figures;
        rows.push([header.chars().take(40).collect(), kind.into(), missing.to_string(), counts.len().to_string(), min, max, mean, median, common]);
    }
    Ok(ToolOutput::text_only(aligned(&rows)).with_meta("rows", table.rows.len().to_string()).with_meta("columns", table.headers.len().to_string()).with_meta("missing", missing_total.to_string()))
}

/// Pads every column to its widest cell, up to 200 characters so one long cell does not fill every row with spaces.
fn aligned<R: AsRef<[String]>>(rows: &[R]) -> String {
    let mut widths: Vec<usize> = Vec::new();
    for row in rows {
        for (i, cell) in row.as_ref().iter().enumerate() {
            let n = cell.chars().count().min(200);
            if i == widths.len() { widths.push(n) } else { widths[i] = widths[i].max(n) }
        }
    }
    rows.iter().map(|r| r.as_ref().iter().zip(&widths).map(|(c, w)| format!("{c:<w$}")).collect::<Vec<_>>().join("  ").trim_end().to_string()).collect::<Vec<_>>().join("\n")
}

tool! {
    CsvFormatTool, Data, "csv-format", "CSV Delimiter & Quote Converter",
    "Change a CSV's delimiter and quoting, or line its columns up so they are easy to read.",
    keywords: ["csv", "delimiter", "semicolon", "tab", "pipe", "quotes", "align", "viewer"],
    aliases: [("csv-align", "Line up CSV columns for reading", [("style", "aligned")])],
    sample: "name;city;note\nAna;Lisbon;\"likes; tea\"\nBen;Oslo;",
    inputs: [
        delimiter_field(),
        choice("to", "New Delimiter", "Excel in many European countries expects a semicolon", &["comma", "semicolon", "tab", "pipe"]),
        choice("style", "Style", "`quoted` puts quotes around every cell. `aligned` is for reading, not for import", &["minimal", "quoted", "aligned"]),
    ],
    output: MultilineText "Result",
    run: csv_format,
}

fn csv_format(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    let to = match pick(input, "to", "comma") { "comma" => b',', "semicolon" => b';', "tab" => b'\t', "pipe" => b'|', other => return unsupported("delimiter", other) };
    let all = || std::iter::once(&table.headers).chain(&table.rows);
    let out = match pick(input, "style", "minimal") {
        "minimal" => write_rows(all(), to)?,
        "quoted" => {
            let line = |r: &Vec<String>| r.iter().map(|c| format!("\"{}\"", c.replace('"', "\"\""))).collect::<Vec<_>>().join(&(to as char).to_string()) + "\n";
            all().map(line).collect()
        }
        "aligned" => {
            let flat: Vec<Vec<String>> = all().map(|r| r.iter().map(|c| c.split_whitespace().collect::<Vec<_>>().join(" ")).collect()).collect();
            aligned(&flat)
        }
        other => return unsupported("style", other),
    };
    Ok(ToolOutput::text_only(out).with_meta("rows", table.rows.len().to_string()).with_meta("columns", table.headers.len().to_string()))
}

tool! {
    CsvChartTool, Data, "csv-chart", "CSV Chart Maker",
    "Draw a bar or line chart from a CSV as a sharp SVG picture. Use SVG to PNG to turn it into an image.",
    keywords: ["csv", "chart", "graph", "bar chart", "line chart", "plot", "svg"],
    aliases: [("csv-line-chart", "Draw a line chart from a CSV", [("kind", "line")])],
    sample: "month,sales,costs\nJan,120,80\nFeb,150,95\nMar,90,70\nApr,180,110",
    inputs: [
        choice("kind", "Chart", "Bars compare items, lines show change over time", &["bar", "line"]),
        text_field("label", "Label Column", "Names along the bottom. Blank uses the first column", None),
        text_field("values", "Value Columns", "Up to 8 number columns. Blank uses every number column", None),
        text_field("title", "Title", "Optional heading", None),
        delimiter_field(),
    ],
    output: HtmlPreview "Chart",
    run: csv_chart,
}

/// A readable axis step: 1, 2, or 5 times a power of ten.
fn nice_step(range: f64) -> f64 {
    let raw = range / 5.0;
    let power = 10f64.powf(raw.log10().floor());
    power * match raw / power { r if r <= 1.0 => 1.0, r if r <= 2.0 => 2.0, r if r <= 5.0 => 5.0, _ => 10.0 }
}

fn csv_chart(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const COLORS: [&str; 8] = ["#C2410C", "#1D4ED8", "#15803D", "#7E22CE", "#B45309", "#0E7490", "#BE185D", "#4B5563"];
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    if table.rows.is_empty() || table.rows.len() > 2000 {
        return Err(err("a chart needs from 1 to 2,000 rows"));
    }
    let label = match param(input, "label") { "" => 0, name => table.column(name)? };
    let read = |cell: &str| -> Option<f64> { cell.trim().replace(',', "").parse().ok().filter(|n: &f64| n.abs() < 1e15) };
    let chosen = match param(input, "values") {
        "" => (0..table.headers.len()).filter(|c| *c != label && table.rows.iter().any(|r| !r[*c].trim().is_empty()) && table.rows.iter().all(|r| r[*c].trim().is_empty() || read(&r[*c]).is_some())).take(8).collect(),
        names => table.columns(names)?,
    };
    if chosen.is_empty() || chosen.len() > 8 {
        return Err(err("choose from 1 to 8 columns that hold numbers"));
    }
    let mut series: Vec<Vec<Option<f64>>> = Vec::new();
    for c in &chosen {
        series.push(table.rows.iter().enumerate().map(|(i, r)| if r[*c].trim().is_empty() { Ok(None) } else { read(&r[*c]).map(Some).ok_or_else(|| err(format!("`{}` in row {} of `{}` is not a number", r[*c], i + 2, table.headers[*c]))) }).collect::<Result<_, _>>()?);
    }
    let bars = match pick(input, "kind", "bar") { "bar" => true, "line" => false, other => return unsupported("chart", other) };
    let values = || series.iter().flatten().flatten().copied();
    let (mut low, mut high) = (values().fold(f64::INFINITY, f64::min), values().fold(f64::NEG_INFINITY, f64::max));
    // Bars must start at zero, or their lengths mislead.
    if bars || low >= 0.0 && low < high * 0.5 {
        (low, high) = (low.min(0.0), high.max(0.0));
    }
    if low == high {
        (low, high) = (low - 1.0, high + 1.0);
    }
    let step = nice_step(high - low);
    (low, high) = ((low / step).floor() * step, (high / step).ceil() * step);
    let (left, right, top, bottom, width, height) = (76.0, 780.0, 74.0, 390.0, 800.0, 450.0);
    let y = |v: f64| bottom - (v - low) / (high - low) * (bottom - top);
    let slot = (right - left) / table.rows.len() as f64;
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#44403C\"><rect width=\"{width}\" height=\"{height}\" fill=\"#FFFFFF\"/>");
    let title = param(input, "title");
    svg.push_str(&format!("<title>{}</title>", escape_html(if title.is_empty() { "Chart" } else { title })));
    svg.push_str(&format!("<text x=\"{left}\" y=\"28\" font-size=\"18\" font-weight=\"bold\" fill=\"#1C1917\">{}</text>", escape_html(title)));
    for (i, c) in chosen.iter().enumerate() {
        let x = left + (i % 4) as f64 * 176.0;
        let at = 42.0 + (i / 4) as f64 * 16.0;
        svg.push_str(&format!("<rect x=\"{x}\" y=\"{at}\" width=\"10\" height=\"10\" fill=\"{}\"/><text x=\"{}\" y=\"{}\">{}</text>", COLORS[i], x + 15.0, at + 9.0, escape_html(&clip(&table.headers[*c], 24))));
    }
    for i in 0..=((high - low) / step).round() as i64 {
        let v = low + step * i as f64;
        svg.push_str(&format!("<line x1=\"{left}\" x2=\"{right}\" y1=\"{0:.1}\" y2=\"{0:.1}\" stroke=\"{1}\"/><text x=\"{2}\" y=\"{3:.1}\" text-anchor=\"end\">{4}</text>", y(v), if v.abs() < step / 2.0 { "#78716C" } else { "#E7E5E4" }, left - 8.0, y(v) + 4.0, plain((v / step).round() * step)));
    }
    let every = table.rows.len().div_ceil(12);
    for (i, row) in table.rows.iter().enumerate().step_by(every) {
        let room = (slot * every as f64 / 6.5) as usize;
        svg.push_str(&format!("<text x=\"{:.1}\" y=\"{}\" text-anchor=\"middle\">{}</text>", left + slot * (i as f64 + 0.5), bottom + 20.0, escape_html(&clip(&row[label], room.max(3)))));
    }
    for (s, points) in series.iter().enumerate() {
        if bars {
            let bar = slot * 0.8 / series.len() as f64;
            for (i, v) in points.iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))) {
                let (a, b) = (y(v.max(0.0)), y(v.min(0.0)));
                svg.push_str(&format!("<rect x=\"{:.2}\" y=\"{a:.2}\" width=\"{bar:.2}\" height=\"{:.2}\" fill=\"{}\"/>", left + slot * (i as f64 + 0.1) + bar * s as f64, b - a, COLORS[s]));
            }
        } else {
            // A missing value breaks the line instead of counting as zero.
            let (mut path, mut dots, mut pen) = (String::new(), String::new(), false);
            for (i, v) in points.iter().enumerate() {
                let Some(v) = v else { pen = false; continue };
                let (px, py) = (left + slot * (i as f64 + 0.5), y(*v));
                path.push_str(&format!("{}{px:.2} {py:.2}", if pen { "L" } else { "M" }));
                if points.len() <= 60 {
                    dots.push_str(&format!("<circle cx=\"{px:.2}\" cy=\"{py:.2}\" r=\"3\" fill=\"{}\"/>", COLORS[s]));
                }
                pen = true;
            }
            svg.push_str(&format!("<path d=\"{path}\" fill=\"none\" stroke=\"{}\" stroke-width=\"2\" stroke-linejoin=\"round\"/>{dots}", COLORS[s]));
        }
    }
    svg.push_str("</svg>");
    let preview = svg.replacen("width=\"800\" height=\"450\" role", "style=\"width:100%;height:auto;border-radius:12px\" role", 1);
    Ok(ToolOutput::text_only(svg.clone()).with_html(preview).with_meta("rows", table.rows.len().to_string()).with_meta("series", chosen.len().to_string()).with_file(FilePayload { name: "chart.svg".into(), mime: "image/svg+xml".into(), bytes: svg.into_bytes() }))
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { s.chars().take(max.saturating_sub(1)).chain(['…']).collect() }
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn aligns_very_long_cells() {
        let long = "x".repeat(70_000);
        assert_eq!(out("csv-align", &format!("a,b\n{long},1"), &[]), format!("a{}b\n{long}  1", " ".repeat(201)));
    }

    #[test]
    fn columns() {
        let csv = "name,city,country\nAna Silva,Lisbon,Portugal\nBo,,Norway";
        assert_eq!(out("csv-split-column", csv, &[("name", "first,last")]), "first,last,city,country\nAna,Silva,Lisbon,Portugal\nBo,,,Norway\n");
        assert_eq!(out("csv-merge-columns", csv, &[("columns", "city,country"), ("separator", ", "), ("name", "place")]), "name,place\nAna Silva,\"Lisbon, Portugal\"\nBo,Norway\n");
        // The order of the columns decides the order of the values.
        assert_eq!(out("csv-merge-columns", "a,b,c\n1,2,3", &[("columns", "c,a"), ("separator", "-")]), "c_a,b\n3-1,2\n");
        assert_eq!(out("csv-fill", csv, &[]), "name,city,country\nAna Silva,Lisbon,Portugal\nBo,Lisbon,Norway\n");
        assert_eq!(out("csv-fill", "a,b\n,x\n1,", &[("value", "0"), ("columns", "a")]), "a,b\n0,x\n1,\n");
        bad("csv-merge-columns", csv, &[("columns", "city")]);
        bad("csv-columns", csv, &[("columns", "nope")]);
    }

    #[test]
    fn stats_and_format() {
        has("csv-stats", "city,age\nLisbon,34\nOslo,\nLisbon,27\nRome,N/A", &[], &["Lisbon (2)", "number  2        2       27   34   30.5  30.5"]);
        assert_eq!(out("csv-format", "a;b\n1;\"x;y\"", &[("to", "comma")]), "a,b\n1,x;y\n");
        assert_eq!(out("csv-format", "a,b\n1,\"q\"\"r\"", &[("style", "quoted"), ("to", "semicolon")]), "\"a\";\"b\"\n\"1\";\"q\"\"r\"\n");
        assert_eq!(out("csv-align", "name,n\nAna,1", &[]), "name  n\nAna   1");
        bad("csv-format", "a,b", &[("to", "dash")]);
    }

    #[test]
    fn charts() {
        let svg = out("csv-chart", "m,a,b\nJan,10,-5\n<Feb>,20,", &[("title", "A & B")]);
        assert!(svg.contains("A &amp; B") && svg.contains("&lt;Feb&gt;") && svg.matches("<rect").count() == 1 + 2 + 3);
        let line = out("csv-line-chart", "m,a\n1,10\n2,\n3,30\n4,20", &[("label", "m")]);
        assert_eq!(line.matches('M').count(), 2);
        bad("csv-chart", "m,a\nJan,x", &[]);
        bad("csv-chart", "m,a\nJan,x", &[("values", "a")]);
        // The SVG must be valid enough for our own renderer.
        assert!(call("svg-to-png", &svg, &[]).is_ok());
    }
}
