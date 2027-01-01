//! CSV, SQL, XML, NDJSON, JSON Schema, mock data, and spreadsheet tools.
use super::pdf_util::{safe_name, stem};
use super::util::*;
use crate::tool::{FieldKind, FieldSpec, FilePayload, ToolError, ToolInput, ToolOutput};
use calamine::{DataRef, Reader as _, Xlsx};
use quick_xml::events::Event;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

pub const DELIMITERS: &[&str] = &["auto", "comma", "tab", "semicolon", "pipe"];
const MAX_CELLS: usize = 20_000_000;

pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub delimiter: u8,
}

fn delimiter(text: &str, name: &str) -> Result<u8, ToolError> {
    Ok(match name {
        "comma" => b',',
        "tab" => b'\t',
        "semicolon" => b';',
        "pipe" => b'|',
        "" | "auto" => {
            let mut counts = [(b',', 0), (b'\t', 0), (b';', 0), (b'|', 0)];
            let mut quoted = false;
            for b in text.trim_start().bytes() {
                match b {
                    b'"' => quoted = !quoted,
                    b'\n' if !quoted => break,
                    _ if !quoted => counts.iter_mut().filter(|c| c.0 == b).for_each(|c| c.1 += 1),
                    _ => {}
                }
            }
            // The first of the most frequent characters wins, so a tie favours the comma.
            counts.iter().rev().max_by_key(|c| c.1).map_or(b',', |c| c.0)
        }
        other => return unsupported("delimiter", other),
    })
}

fn records(text: &str, name: &str) -> Result<(Vec<Vec<String>>, u8), ToolError> {
    let text = text.trim_start_matches('\u{feff}');
    let delimiter = delimiter(text, name)?;
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delimiter).from_reader(text.as_bytes());
    let rows: Result<Vec<Vec<String>>, _> = reader.records().map(|r| r.map(|r| r.iter().map(String::from).collect())).collect();
    Ok((rows.map_err(|e| err(format!("cannot read the CSV: {e}")))?, delimiter))
}

/// Reads CSV with a header row. Short rows are padded; rows longer than the header are an error.
pub fn read_table(text: &str, delimiter: &str) -> Result<Table, ToolError> {
    let (mut rows, delimiter) = records(text, delimiter)?;
    if rows.is_empty() {
        return Err(err("the CSV has no rows"));
    }
    let headers = rows.remove(0);
    for (i, row) in rows.iter_mut().enumerate() {
        if row.len() > headers.len() {
            return Err(err(format!("row {} has {} cells but the header has {}; check the delimiter and quotes", i + 2, row.len(), headers.len())));
        }
        row.resize(headers.len(), String::new());
    }
    Ok(Table { headers, rows, delimiter })
}

impl Table {
    /// Finds a column by exact name, name ignoring case, or 1-based number.
    pub fn column(&self, name: &str) -> Result<usize, ToolError> {
        let name = name.trim();
        let find = |f: &dyn Fn(&str) -> bool| self.headers.iter().position(|h| f(h.trim()));
        find(&|h| h == name)
            .or_else(|| find(&|h| h.to_lowercase() == name.to_lowercase()))
            .or_else(|| name.parse::<usize>().ok().filter(|n| (1..=self.headers.len()).contains(n)).map(|n| n - 1))
            .ok_or_else(|| err(format!("column `{name}` not found. Columns: {}", self.headers.join(", "))))
    }

    pub fn columns(&self, names: &str) -> Result<Vec<usize>, ToolError> {
        names.split(',').filter(|n| !n.trim().is_empty()).map(|n| self.column(n)).collect()
    }

    pub fn output(&self) -> Result<ToolOutput, ToolError> {
        let out = write_rows(std::iter::once(&self.headers).chain(&self.rows), self.delimiter)?;
        Ok(ToolOutput::text_only(out).with_meta("rows", self.rows.len().to_string()).with_meta("columns", self.headers.len().to_string()))
    }
}

pub fn write_rows<'a>(rows: impl Iterator<Item = &'a Vec<String>>, delimiter: u8) -> Result<String, ToolError> {
    let mut writer = csv::WriterBuilder::new().delimiter(delimiter).flexible(true).from_writer(Vec::new());
    for row in rows {
        writer.write_record(row).map_err(failed)?;
    }
    String::from_utf8(writer.into_inner().map_err(failed)?).map_err(failed)
}

pub fn delimiter_field() -> FieldSpec {
    choice("delimiter", "Delimiter", "Character between cells", DELIMITERS)
}

fn right_field(default: &str) -> FieldSpec {
    area("right", "Second CSV", "CSV to combine or compare. On the command line, pass it as the second file", Some(default))
}

tool! {
    CsvCleanTool, Data, "csv-clean", "CSV Cleaner & Deduplicator",
    "Trim cells, drop empty rows and columns, and remove duplicate rows, comparing whole rows or only the columns you choose.",
    keywords: ["csv", "clean", "dedupe", "duplicates", "trim", "empty"],
    aliases: [("csv-dedupe", "Remove duplicate CSV rows and change nothing else", [("trim", "no"), ("drop_empty", "no"), ("dedupe", "yes")])],
    sample: "name,email,notes\n Ana ,ana@example.com,\nBen,ben@example.com,\n,,\nAna,ana@example.com,\n",
    inputs: [
        choice("trim", "Trim Cells", "Remove spaces around values", &["yes", "no"]),
        choice("drop_empty", "Drop Empty", "Remove rows and columns with no values", &["yes", "no"]),
        choice("dedupe", "Remove Duplicates", "Keep the first of each duplicate row", &["yes", "no"]),
        text_field("key", "Duplicate Key", "Columns that identify a duplicate, such as email. Blank compares whole rows", None),
        delimiter_field(),
    ],
    output: MultilineText "Cleaned CSV",
    run: csv_clean,
}

fn csv_clean(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut table = read_table(text(input)?, param(input, "delimiter"))?;
    let before = table.rows.len();
    if pick(input, "trim", "yes") == "yes" {
        std::iter::once(&mut table.headers).chain(&mut table.rows).flatten().for_each(|c| *c = c.trim().to_string());
    }
    if pick(input, "dedupe", "yes") == "yes" {
        let key = table.columns(param(input, "key"))?;
        let mut seen = HashSet::new();
        table.rows.retain(|r| seen.insert(if key.is_empty() { r.clone() } else { key.iter().map(|c| r[*c].clone()).collect() }));
    }
    if pick(input, "drop_empty", "yes") == "yes" {
        table.rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
        // A column with a name but no values is still dropped only when there are rows to judge by.
        let keep: Vec<bool> = (0..table.headers.len()).map(|c| table.rows.is_empty() || table.rows.iter().any(|r| !r[c].trim().is_empty())).collect();
        for row in std::iter::once(&mut table.headers).chain(&mut table.rows) {
            let mut keep = keep.iter();
            row.retain(|_| *keep.next().unwrap_or(&true));
        }
    }
    let removed = before - table.rows.len();
    Ok(table.output()?.with_meta("rows_removed", removed.to_string()))
}

tool! {
    CsvSortTool, Data, "csv-sort", "CSV Sort & Filter",
    "Sort CSV rows by one or more columns, keep only rows that match your conditions, and pick or reorder columns.",
    keywords: ["csv", "sort", "filter", "where", "select", "columns", "query"],
    aliases: [("csv-filter", "Keep CSV rows that match conditions", [])],
    sample: "name,city,age\nAna,Lisbon,34\nBen,Oslo,9\nCleo,Lisbon,27\nDan,Rome,41",
    inputs: [
        text_field("sort", "Sort By", "Columns in order. Add `desc` for largest first, such as `city, age desc`", Some("age desc")),
        text_field("filter", "Keep Rows Where", "Such as `age >= 18; city contains os`. Every condition must match. Use = != > >= < <= contains starts ends", None),
        text_field("columns", "Columns", "Columns to keep, in order. Blank keeps all", None),
        number("limit", "Limit", "Most rows to return (0 for all)", Some("0")),
        delimiter_field(),
    ],
    output: MultilineText "Result CSV",
    run: csv_sort,
}

/// Numbers first in numeric order, then text, then blanks.
fn compare_cells(a: &str, b: &str) -> Ordering {
    let rank = |s: &str| match s.trim().parse::<f64>() {
        _ if s.trim().is_empty() => (2, 0.0),
        Ok(n) if n.is_finite() => (0, n),
        _ => (1, 0.0),
    };
    let (ra, rb) = (rank(a), rank(b));
    ra.0.cmp(&rb.0).then(ra.1.total_cmp(&rb.1)).then_with(|| if ra.0 == 1 { a.to_lowercase().cmp(&b.to_lowercase()) } else { Ordering::Equal })
}

fn csv_sort(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut table = read_table(text(input)?, param(input, "delimiter"))?;
    let limit = int(input, "limit", 0, 0, i64::MAX)? as usize;
    let condition = regex::Regex::new(r"(?i)^(.+?)(?:\s*(!=|>=|<=|=|>|<)\s*|\s+(contains|starts|ends)\s+)(.*)$").map_err(failed)?;
    for part in param(input, "filter").split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let caps = condition.captures(part).ok_or_else(|| err(format!("cannot read the condition `{part}`; try `age >= 18`")))?;
        let column = table.column(&caps[1])?;
        let op = caps.get(2).or(caps.get(3)).map_or("", |m| m.as_str()).to_lowercase();
        let wanted = caps[4].trim().trim_matches('"').to_lowercase();
        table.rows.retain(|r| {
            let cell = r[column].trim().to_lowercase();
            let order = || if cell.is_empty() != wanted.is_empty() { None } else { Some(compare_cells(&cell, &wanted)) };
            match op.as_str() {
                "=" => order() == Some(Ordering::Equal),
                "!=" => order() != Some(Ordering::Equal),
                ">" => order() == Some(Ordering::Greater),
                "<" => order() == Some(Ordering::Less),
                ">=" => order().is_some_and(Ordering::is_ge),
                "<=" => order().is_some_and(Ordering::is_le),
                "contains" => cell.contains(&wanted),
                "starts" => cell.starts_with(&wanted),
                _ => cell.ends_with(&wanted),
            }
        });
    }
    let mut keys = Vec::new();
    for part in param(input, "sort").split(',').map(str::trim).filter(|p| !p.is_empty()) {
        // A column may itself be called `desc`, so try the full text first.
        let (name, descending) = match part.rsplit_once(' ') {
            Some((name, dir)) if table.column(part).is_err() && ["asc", "desc"].contains(&dir.to_lowercase().as_str()) => (name, dir.eq_ignore_ascii_case("desc")),
            _ => (part, false),
        };
        keys.push((table.column(name)?, descending));
    }
    table.rows.sort_by(|a, b| {
        keys.iter().fold(Ordering::Equal, |order, (c, descending)| {
            order.then_with(|| match (a[*c].trim().is_empty(), b[*c].trim().is_empty()) {
                // Blanks stay last in both directions.
                (false, false) if *descending => compare_cells(&b[*c], &a[*c]),
                _ => compare_cells(&a[*c], &b[*c]),
            })
        })
    });
    if limit > 0 {
        table.rows.truncate(limit);
    }
    let keep = table.columns(param(input, "columns"))?;
    if !keep.is_empty() {
        for row in std::iter::once(&mut table.headers).chain(&mut table.rows) {
            *row = keep.iter().map(|c| row[*c].clone()).collect();
        }
    }
    table.output()
}

tool! {
    CsvSplitTool, Data, "csv-split", "CSV Splitter",
    "Split a large CSV into smaller files by row count, or into one file per value of a column. Every file keeps the header.",
    keywords: ["csv", "split", "chunk", "parts", "divide"],
    aliases: [],
    sample: "team,name\nred,Ana\nblue,Ben\nred,Cleo",
    inputs: [
        number("rows", "Rows per File", "Used when no column is given", Some("1000")),
        text_field("by", "Split by Column", "Make one file for each value in this column", None),
        delimiter_field(),
    ],
    output: MultilineText "Summary",
    run: csv_split,
}

fn csv_split(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    if table.rows.is_empty() {
        return Err(err("the CSV has a header but no rows to split"));
    }
    let by = param(input, "by");
    let mut parts: Vec<(String, Vec<&Vec<String>>)> = Vec::new();
    if by.is_empty() {
        let size = int(input, "rows", 1000, 1, 100_000_000)? as usize;
        let chunks = table.rows.chunks(size);
        let width = chunks.len().to_string().len().max(2);
        parts.extend(chunks.enumerate().map(|(i, c)| (format!("part-{:0width$}", i + 1), c.iter().collect())));
    } else {
        let column = table.column(by)?;
        let mut index = HashMap::new();
        for row in &table.rows {
            let value = row[column].trim();
            let at = *index.entry(value).or_insert_with(|| {
                parts.push((safe_name(&value.replace(['/', '\\'], "-"), "blank"), Vec::new()));
                parts.len() - 1
            });
            parts[at].1.push(row);
        }
    }
    if parts.len() > 1000 {
        return Err(err(format!("this would create {} files; the limit is 1000", parts.len())));
    }
    let mut out = ToolOutput::text_only(format!("Split {} rows into {} files", table.rows.len(), parts.len())).with_meta("files", parts.len().to_string());
    let mut used = HashSet::new();
    for (name, rows) in parts {
        // Values may differ only by case or by characters a file name cannot hold.
        let mut unique = name.clone();
        let mut n = 1;
        while !used.insert(unique.to_lowercase()) {
            n += 1;
            unique = format!("{name}-{n}");
        }
        let bytes = write_rows(std::iter::once(&table.headers).chain(rows), table.delimiter)?.into_bytes();
        out = out.with_file(FilePayload { name: format!("{unique}.csv"), mime: "text/csv".into(), bytes });
    }
    Ok(out)
}

tool! {
    CsvJoinTool, Data, "csv-join", "CSV Join",
    "Combine two CSV files on a shared column, like a database join or a spreadsheet lookup.",
    keywords: ["csv", "join", "merge", "vlookup", "lookup", "combine"],
    aliases: [],
    sample: "id,name\n1,Ana\n2,Ben\n3,Cleo",
    inputs: [
        right_field("id,city\n1,Lisbon\n3,Oslo\n4,Rome"),
        text_field("key", "Key Column", "Column to match in the first CSV. Blank uses its first column", None),
        text_field("right_key", "Second Key", "Key column in the second CSV, if its name differs", None),
        choice("kind", "Keep", "`inner` keeps matches, `left` all first rows, `right` all second rows, `full` everything", &["inner", "left", "right", "full"]),
        delimiter_field(),
    ],
    output: MultilineText "Joined CSV",
    run: csv_join,
}

fn csv_join(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let left = read_table(text(input)?, param(input, "delimiter"))?;
    let right = read_table(second(input)?, param(input, "delimiter"))?;
    let kind = pick(input, "kind", "inner");
    if !["inner", "left", "right", "full"].contains(&kind) {
        return unsupported("join", kind);
    }
    let left_key = if param(input, "key").is_empty() { 0 } else { left.column(param(input, "key"))? };
    let right_key = right.column(pick(input, "right_key", left.headers[left_key].trim()))?;
    let mut index: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, row) in right.rows.iter().enumerate().filter(|(_, r)| !r[right_key].trim().is_empty()) {
        index.entry(row[right_key].trim()).or_default().push(i);
    }
    let extra: Vec<usize> = (0..right.headers.len()).filter(|c| *c != right_key).collect();
    let mut headers = left.headers.clone();
    for c in &extra {
        let name = &right.headers[*c];
        headers.push(if left.headers.contains(name) { format!("{name}_right") } else { name.clone() });
    }
    let (mut rows, mut matched) = (Vec::new(), HashSet::new());
    for row in &left.rows {
        let hits = index.get(row[left_key].trim()).map_or(&[][..], Vec::as_slice);
        for hit in hits {
            matched.insert(*hit);
            rows.push(row.iter().cloned().chain(extra.iter().map(|c| right.rows[*hit][*c].clone())).collect());
            if rows.len() * headers.len() > MAX_CELLS {
                return Err(err("the key repeats too often in both files; the result would be too large"));
            }
        }
        if hits.is_empty() && matches!(kind, "left" | "full") {
            rows.push(row.iter().cloned().chain(extra.iter().map(|_| String::new())).collect());
        }
    }
    if matches!(kind, "right" | "full") {
        for (_, row) in right.rows.iter().enumerate().filter(|(i, _)| !matched.contains(i)) {
            let mut cells = vec![String::new(); left.headers.len()];
            cells[left_key] = row[right_key].clone();
            cells.extend(extra.iter().map(|c| row[*c].clone()));
            rows.push(cells);
        }
    }
    Ok(Table { headers, rows, delimiter: left.delimiter }.output()?.with_meta("matched_second_rows", matched.len().to_string()))
}

tool! {
    CsvTransposeTool, Data, "csv-transpose", "CSV Transpose",
    "Swap the rows and columns of a CSV.",
    keywords: ["csv", "transpose", "rotate", "swap", "rows", "columns"],
    aliases: [],
    sample: "metric,Jan,Feb\nvisits,120,180\nsales,8,13",
    inputs: [delimiter_field()],
    output: MultilineText "Transposed CSV",
    run: csv_transpose,
}

fn csv_transpose(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    let rows: Vec<Vec<String>> = (0..table.headers.len()).map(|c| std::iter::once(&table.headers).chain(&table.rows).map(|r| r[c].clone()).collect()).collect();
    Ok(ToolOutput::text_only(write_rows(rows.iter(), table.delimiter)?).with_meta("rows", rows.len().to_string()))
}

tool! {
    CsvPivotTool, Data, "csv-pivot", "CSV Pivot Table",
    "Summarise a CSV: group by one column, optionally spread another across the top, and sum, count, average, or find the smallest or largest value.",
    keywords: ["csv", "pivot", "group by", "aggregate", "sum", "summary"],
    aliases: [("csv-group-by", "Group a CSV and total a column", [])],
    sample: "city,month,sales\nOslo,Jan,10\nOslo,Feb,15\nRome,Jan,7\nOslo,Jan,5",
    inputs: [
        text_field("rows", "Group By", "Column for the rows", Some("city")),
        text_field("columns", "Across", "Column to spread across the top (optional)", Some("month")),
        text_field("values", "Values", "Column of numbers to summarise. Not needed for count", Some("sales")),
        choice("agg", "Summary", "How to combine the values", &["sum", "count", "mean", "min", "max"]),
        delimiter_field(),
    ],
    output: MultilineText "Pivot CSV",
    run: csv_pivot,
}

fn csv_pivot(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let table = read_table(text(input)?, param(input, "delimiter"))?;
    let agg = pick(input, "agg", "sum");
    if !["sum", "count", "mean", "min", "max"].contains(&agg) {
        return unsupported("summary", agg);
    }
    let row_column = table.column(param(input, "rows"))?;
    let across = Some(param(input, "columns")).filter(|c| !c.is_empty()).map(|c| table.column(c)).transpose()?;
    let values = if agg == "count" && param(input, "values").is_empty() { None } else { Some(table.column(param(input, "values"))?) };
    let (mut tops, mut sides) = (Vec::new(), Vec::new());
    let mut cells: HashMap<(&str, &str), Vec<f64>> = HashMap::new();
    for (i, row) in table.rows.iter().enumerate() {
        let (side, top) = (row[row_column].trim(), across.map_or(agg, |c| row[c].trim()));
        let value = match values.map(|c| row[c].trim()) {
            Some("") => continue,
            Some(_) | None if agg == "count" => 1.0,
            Some(raw) => raw.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| err(format!("row {}: `{raw}` is not a number", i + 2)))?,
            None => 1.0,
        };
        cells.entry((side, top)).or_insert_with(Vec::new).push(value);
        sides.push(side);
        tops.push(top);
    }
    for list in [&mut sides, &mut tops] {
        let mut seen = HashSet::new();
        list.retain(|v| seen.insert(*v));
        list.sort_by(|a, b| compare_cells(a, b));
    }
    if sides.len().saturating_mul(tops.len()) > MAX_CELLS {
        return Err(err("the pivot table would be too large; group by columns with fewer distinct values"));
    }
    let summarise = |v: &Vec<f64>| {
        plain(match agg {
            "mean" => v.iter().sum::<f64>() / v.len() as f64,
            "min" => v.iter().copied().fold(f64::INFINITY, f64::min),
            "max" => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            _ => v.iter().sum(),
        })
    };
    let headers = std::iter::once(table.headers[row_column].clone()).chain(tops.iter().map(|t| t.to_string())).collect();
    let rows = sides.iter().map(|s| std::iter::once(s.to_string()).chain(tops.iter().map(|t| cells.get(&(*s, *t)).map(summarise).unwrap_or_default())).collect()).collect();
    Table { headers, rows, delimiter: table.delimiter }.output()
}

tool! {
    CsvDiffTool, Data, "csv-diff", "CSV Compare",
    "Compare two versions of a CSV by a key column and list the added, removed, and changed rows, cell by cell. Row order does not matter.",
    keywords: ["csv", "diff", "compare", "changes", "versions"],
    aliases: [],
    sample: "id,name,city\n1,Ana,Lisbon\n2,Ben,Oslo\n3,Cleo,Rome",
    inputs: [
        right_field("id,name,city\n1,Ana,Porto\n3,Cleo,Rome\n4,Dan,Paris"),
        text_field("key", "Key Column", "Column that identifies a row. Blank uses the first column", None),
        delimiter_field(),
    ],
    output: MultilineText "Changes",
    run: csv_diff,
}

fn csv_diff(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let old = read_table(text(input)?, param(input, "delimiter"))?;
    let new = read_table(second(input)?, param(input, "delimiter"))?;
    let key_name = pick(input, "key", old.headers[0].trim());
    let index = |t: &Table| -> Result<(usize, HashMap<String, usize>), ToolError> {
        let column = t.column(key_name)?;
        let mut map = HashMap::new();
        for (i, row) in t.rows.iter().enumerate() {
            let key = row[column].trim().to_string();
            if map.insert(key.clone(), i).is_some() {
                return Err(err(format!("`{key}` appears more than once in column `{key_name}`; choose a column with unique values")));
            }
        }
        Ok((column, map))
    };
    let ((old_key, old_rows), (new_key, new_rows)) = (index(&old)?, index(&new)?);
    let mut lines = Vec::new();
    for name in old.headers.iter().filter(|h| !new.headers.contains(h)) {
        lines.push(format!("- column {name}"));
    }
    for name in new.headers.iter().filter(|h| !old.headers.contains(h)) {
        lines.push(format!("+ column {name}"));
    }
    let show = |t: &Table, row: &Vec<String>| t.headers.iter().zip(row).map(|(h, v)| format!("{h}={v}")).collect::<Vec<_>>().join(", ");
    let shared: Vec<(usize, usize)> = old.headers.iter().enumerate().filter_map(|(i, h)| Some((i, new.headers.iter().position(|n| n == h)?))).collect();
    let (mut added, mut removed, mut changed) = (0, 0, 0);
    for row in &old.rows {
        let key = row[old_key].trim();
        let Some(other) = new_rows.get(key).map(|i| &new.rows[*i]) else {
            removed += 1;
            lines.push(format!("- {}", show(&old, row)));
            continue;
        };
        let cells: Vec<String> = shared.iter().filter(|(a, b)| row[*a] != other[*b]).map(|(a, b)| format!("{}: {} -> {}", old.headers[*a], row[*a], other[*b])).collect();
        if !cells.is_empty() {
            changed += 1;
            lines.push(format!("~ {key_name}={key}  {}", cells.join(", ")));
        }
    }
    for row in new.rows.iter().filter(|r| !old_rows.contains_key(r[new_key].trim())) {
        added += 1;
        lines.push(format!("+ {}", show(&new, row)));
    }
    let out = if lines.is_empty() { "No differences.".into() } else { lines.join("\n") };
    Ok(ToolOutput::text_only(out).with_meta("added", added.to_string()).with_meta("removed", removed.to_string()).with_meta("changed", changed.to_string()))
}

tool! {
    CsvValidateTool, Data, "csv-validate", "CSV Validator",
    "Check a CSV for uneven rows, missing or repeated column names, and duplicate rows, and show what each column holds.",
    keywords: ["csv", "validate", "lint", "check", "errors", "types"],
    aliases: [],
    sample: "id,name,name\n1,Ana,x\n2,Ben\n2,Ben,y,z",
    inputs: [delimiter_field()],
    output: MultilineText "Report",
    run: csv_validate,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Integer,
    Big,
    Decimal,
    Boolean,
    Date,
    Text,
}

/// Narrowest type that holds every non-blank value. `007` and `+1` stay text so nothing is lost.
fn column_kind<'a>(values: impl Iterator<Item = &'a str>) -> Option<Kind> {
    let of = |v: &str| {
        let digits = v.strip_prefix('-').unwrap_or(v);
        let whole = digits.split('.').next().unwrap_or("");
        let numeric = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') && digits.matches('.').count() <= 1 && !digits.starts_with('.') && !digits.ends_with('.');
        if numeric && (whole == "0" || !whole.starts_with('0')) {
            if digits.contains('.') {
                Kind::Decimal
            } else if v.parse::<i32>().is_ok() {
                Kind::Integer
            } else if v.parse::<i64>().is_ok() {
                Kind::Big
            } else {
                Kind::Text
            }
        } else if v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("false") {
            Kind::Boolean
        } else if v.len() == 10 && v.parse::<jiff::civil::Date>().is_ok() {
            Kind::Date
        } else {
            Kind::Text
        }
    };
    values.map(str::trim).filter(|v| !v.is_empty()).map(of).reduce(|a, b| match (a, b) {
        _ if a == b => a,
        (Kind::Integer, Kind::Big) | (Kind::Big, Kind::Integer) => Kind::Big,
        (Kind::Integer | Kind::Big | Kind::Decimal, Kind::Integer | Kind::Big | Kind::Decimal) => Kind::Decimal,
        _ => Kind::Text,
    })
}

fn csv_validate(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (rows, delimiter) = records(text(input)?, param(input, "delimiter"))?;
    let (headers, rows) = rows.split_first().ok_or_else(|| err("the CSV has no rows"))?;
    let mut problems = Vec::new();
    for (i, name) in headers.iter().enumerate() {
        if name.trim().is_empty() {
            problems.push(format!("Column {} has no name", i + 1));
        } else if headers[..i].iter().any(|h| h.trim().eq_ignore_ascii_case(name.trim())) {
            problems.push(format!("Column name `{name}` is repeated (column {})", i + 1));
        }
    }
    let mut first = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if row.len() != headers.len() {
            problems.push(format!("Row {} has {} cells, expected {}", i + 2, row.len(), headers.len()));
        }
        if let Some(original) = first.insert(row, i + 2) {
            problems.push(format!("Row {} repeats row {original}", i + 2));
        }
    }
    let count = problems.len();
    if count > 100 {
        problems.truncate(100);
        problems.push(format!("... and {} more", count - 100));
    }
    let name = match delimiter { b'\t' => "tab".into(), d => format!("`{}`", d as char) };
    let mut out = format!("{} rows, {} columns, delimiter {name}\n\n", rows.len(), headers.len());
    out.push_str(&if count == 0 { "No problems found.".into() } else { format!("{count} problem{} found:\n{}", if count == 1 { "" } else { "s" }, problems.join("\n")) });
    out.push_str("\n\nColumns:\n");
    for (c, header) in headers.iter().enumerate() {
        let values = || rows.iter().map(move |r| r.get(c).map_or("", String::as_str));
        let blank = values().filter(|v| v.trim().is_empty()).count();
        let kind = match column_kind(values()) { Some(Kind::Integer | Kind::Big) => "whole numbers", Some(Kind::Decimal) => "numbers", Some(Kind::Boolean) => "true/false", Some(Kind::Date) => "dates", Some(Kind::Text) => "text", None => "empty" };
        out.push_str(&format!("{}: {kind}{}\n", header.trim(), if blank > 0 { format!(", {blank} blank") } else { String::new() }));
    }
    Ok(ToolOutput::text_only(out.trim_end()).with_meta("valid", (count == 0).to_string()).with_meta("problems", count.to_string()))
}

tool! {
    CsvToSqlTool, Data, "csv-to-sql", "CSV & JSON to SQL",
    "Turn CSV or a JSON array of objects into CREATE TABLE and INSERT statements for PostgreSQL, MySQL, SQLite, or SQL Server, with column types worked out from the data.",
    keywords: ["csv", "json", "sql", "insert", "create table", "postgres", "mysql", "sqlite"],
    aliases: [("json-to-sql", "Turn a JSON array of objects into SQL", [("format", "json")])],
    sample: "id,name,price,active\n1,Ana's mug,9.50,true\n2,007 poster,12,false",
    inputs: [
        choice("format", "Input", "`auto` treats text starting with [ or { as JSON", &["auto", "csv", "json"]),
        text_field("table", "Table Name", "May include a schema, such as `shop.items`", Some("my_table")),
        choice("dialect", "Database", "Controls quoting and column types", &["postgres", "mysql", "sqlite", "sqlserver"]),
        choice("create", "CREATE TABLE", "Include a table definition", &["yes", "no"]),
        number("batch", "Rows per INSERT", "1 to 1000", Some("100")),
    ],
    output: MultilineText "SQL",
    run: csv_to_sql,
}

fn csv_to_sql(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let dialect = pick(input, "dialect", "postgres");
    let batch = int(input, "batch", 100, 1, 1000)? as usize;
    let quote = |name: &str| match dialect {
        "mysql" => format!("`{}`", name.replace('`', "``")),
        "sqlserver" => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    };
    if !["postgres", "mysql", "sqlite", "sqlserver"].contains(&dialect) {
        return unsupported("database", dialect);
    }
    let is_json = match pick(input, "format", "auto") {
        "json" => true,
        "csv" => false,
        _ => text.trim_start().starts_with(['[', '{']),
    };
    // Cells are `None` for NULL. A blank CSV cell is NULL; an empty JSON string is not.
    let (headers, rows): (Vec<String>, Vec<Vec<Option<String>>>) = if is_json {
        let value: Value = serde_json::from_str(text).map_err(|e| err(format!("invalid JSON: {e}")))?;
        let items = if let Value::Array(items) = value { items } else { vec![value] };
        let objects: Vec<&Map<String, Value>> = items.iter().map(|v| v.as_object().ok_or_else(|| err("expected an array of objects"))).collect::<Result<_, _>>()?;
        let mut seen = HashSet::new();
        let headers: Vec<String> = objects.iter().flat_map(|o| o.keys()).filter(|k| seen.insert(k.as_str())).cloned().collect();
        let cell = |v: Option<&Value>| match v {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(other) => Some(other.to_string()),
        };
        let rows = objects.iter().map(|o| headers.iter().map(|h| cell(o.get(h))).collect()).collect();
        (headers, rows)
    } else {
        let table = read_table(text, "auto")?;
        let rows = table.rows.into_iter().map(|r| r.into_iter().map(|c| Some(c).filter(|c| !c.trim().is_empty())).collect()).collect();
        (table.headers.iter().enumerate().map(|(i, h)| if h.trim().is_empty() { format!("column_{}", i + 1) } else { h.trim().into() }).collect(), rows)
    };
    if headers.is_empty() {
        return Err(err("no columns found"));
    }
    let mut names = HashSet::new();
    if let Some(name) = headers.iter().find(|h| !names.insert(h.to_lowercase())) {
        return Err(err(format!("column `{name}` is repeated; column names must be unique in SQL")));
    }
    let table = pick(input, "table", "my_table").split('.').map(|p| quote(p.trim())).collect::<Vec<_>>().join(".");
    let kinds: Vec<Kind> = (0..headers.len()).map(|c| column_kind(rows.iter().filter_map(|r| r[c].as_deref())).unwrap_or(Kind::Text)).collect();
    let type_name = |k: Kind| match (k, dialect) {
        (Kind::Integer | Kind::Big, "sqlite") => "INTEGER",
        (Kind::Integer, _) => "INT",
        (Kind::Big, _) => "BIGINT",
        (Kind::Decimal, "sqlite") => "REAL",
        (Kind::Decimal, "postgres") => "NUMERIC",
        (Kind::Decimal, "mysql") => "DECIMAL(38,10)",
        (Kind::Decimal, _) => "DECIMAL(38,10)",
        (Kind::Boolean, "sqlite") => "INTEGER",
        (Kind::Boolean, "sqlserver") => "BIT",
        (Kind::Boolean, _) => "BOOLEAN",
        (Kind::Date, "sqlite") => "TEXT",
        (Kind::Date, _) => "DATE",
        (Kind::Text, "sqlserver") => "NVARCHAR(MAX)",
        (Kind::Text, _) => "TEXT",
    };
    let literal = |cell: &Option<String>, kind: Kind| {
        let Some(raw) = cell else { return "NULL".to_string() };
        match kind {
            Kind::Integer | Kind::Big | Kind::Decimal => raw.trim().to_string(),
            Kind::Boolean => {
                let yes = raw.trim().eq_ignore_ascii_case("true");
                if matches!(dialect, "sqlite" | "sqlserver") { (yes as u8).to_string() } else { yes.to_string().to_uppercase() }
            }
            Kind::Date | Kind::Text => {
                let escaped = raw.replace('\'', "''");
                match dialect {
                    "mysql" => format!("'{}'", escaped.replace('\\', "\\\\")),
                    "sqlserver" => format!("N'{escaped}'"),
                    _ => format!("'{escaped}'"),
                }
            }
        }
    };
    let mut out = String::new();
    if pick(input, "create", "yes") == "yes" {
        let columns: Vec<String> = headers.iter().zip(&kinds).map(|(h, k)| format!("  {} {}", quote(h), type_name(*k))).collect();
        out.push_str(&format!("CREATE TABLE {table} (\n{}\n);\n\n", columns.join(",\n")));
    }
    let columns = headers.iter().map(|h| quote(h)).collect::<Vec<_>>().join(", ");
    for chunk in rows.chunks(batch) {
        let values: Vec<String> = chunk.iter().map(|r| format!("  ({})", r.iter().zip(&kinds).map(|(c, k)| literal(c, *k)).collect::<Vec<_>>().join(", "))).collect();
        out.push_str(&format!("INSERT INTO {table} ({columns}) VALUES\n{};\n", values.join(",\n")));
    }
    Ok(ToolOutput::text_only(out.trim_end()).with_meta("rows", rows.len().to_string()).with_meta("columns", headers.len().to_string()))
}

tool! {
    XmlJsonTool, Data, "xml-json", "XML & JSON Converter",
    "Convert XML to JSON and back. Attributes become `@name`, text beside them `#text`, and repeated elements arrays.",
    keywords: ["xml", "json", "convert", "soap", "rss", "feed"],
    aliases: [
        ("xml-to-json", "Convert XML to JSON", [("mode", "xml-to-json")]),
        ("json-to-xml", "Convert JSON to XML", [("mode", "json-to-xml")]),
    ],
    sample: "<shop open=\"true\"><item id=\"1\">Mug</item><item id=\"2\">Poster &amp; frame</item></shop>",
    inputs: [
        choice("mode", "Mode", "`auto` looks at the first character", &["auto", "xml-to-json", "json-to-xml"]),
        text_field("root", "Root Element", "Used when the JSON does not have exactly one top-level key", Some("root")),
    ],
    output: MultilineText "Result",
    run: xml_json,
}

const XML_DEPTH: usize = 100;

fn xml_json(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?.trim_start_matches('\u{feff}').trim();
    let to_json = match pick(input, "mode", "auto") {
        "auto" => text.starts_with('<'),
        "xml-to-json" => true,
        "json-to-xml" => false,
        other => return unsupported("mode", other),
    };
    if to_json {
        return Ok(ToolOutput::text_only(serde_json::to_string_pretty(&xml_to_json(text)?).map_err(failed)?));
    }
    let value: Value = serde_json::from_str(text).map_err(|e| err(format!("invalid JSON: {e}")))?;
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    match value.as_object().filter(|o| o.len() == 1).and_then(|o| o.iter().next()) {
        Some((name, inner)) if !inner.is_array() && !name.starts_with(['@', '#']) => write_xml(&mut out, name, inner, 0)?,
        _ => {
            let root = pick(input, "root", "root");
            // An array has no element name of its own.
            if value.is_array() { write_xml(&mut out, root, &json!({ "item": value }), 0)? } else { write_xml(&mut out, root, &value, 0)? }
        }
    }
    Ok(ToolOutput::text_only(out.trim_end()))
}

fn xml_to_json(text: &str) -> Result<Value, ToolError> {
    let bad = |e: &dyn std::fmt::Display| err(format!("invalid XML: {e}"));
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<(String, Map<String, Value>, String)> = Vec::new();
    let mut root: Option<(String, Value)> = None;
    loop {
        let event = reader.read_event().map_err(|e| bad(&e))?;
        let ended = match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                if root.is_some() && stack.is_empty() {
                    return Err(bad(&"more than one root element"));
                }
                if stack.len() >= XML_DEPTH {
                    return Err(bad(&format!("nested more than {XML_DEPTH} levels deep")));
                }
                let mut map = Map::new();
                for attribute in tag.attributes() {
                    let attribute = attribute.map_err(|e| bad(&e))?;
                    let value = quick_xml::escape::unescape(attribute.value.as_ref()).map_err(|e| bad(&e))?;
                    map.insert(format!("@{}", attribute.key.as_ref()), json!(value));
                }
                stack.push((tag.name().as_ref().to_string(), map, String::new()));
                matches!(event, Event::Empty(_))
            }
            Event::End(_) => true,
            Event::Text(t) => {
                let content = t.xml10_content();
                match stack.last_mut() {
                    Some(top) => top.2.push_str(&content),
                    None if content.trim().is_empty() => {}
                    None => return Err(bad(&"text outside the root element")),
                }
                false
            }
            Event::CData(t) => {
                stack.last_mut().ok_or_else(|| bad(&"CDATA outside the root element"))?.2.push_str(&t.xml10_content());
                false
            }
            Event::GeneralRef(r) => {
                let resolved = match r.resolve_char_ref().map_err(|e| bad(&e))? {
                    Some(c) => c.to_string(),
                    None => {
                        let name = r.xml10_content();
                        quick_xml::escape::resolve_predefined_entity(&name).ok_or_else(|| bad(&format!("unknown entity `&{name};`")))?.to_string()
                    }
                };
                stack.last_mut().ok_or_else(|| bad(&"entity outside the root element"))?.2.push_str(&resolved);
                false
            }
            Event::Eof => break,
            _ => false,
        };
        if !ended {
            continue;
        }
        let (name, mut map, text) = stack.pop().ok_or_else(|| bad(&"unexpected closing tag"))?;
        let text = text.trim();
        let value = if map.is_empty() {
            if text.is_empty() { Value::Null } else { json!(text) }
        } else {
            if !text.is_empty() {
                map.insert("#text".into(), json!(text));
            }
            Value::Object(map)
        };
        match stack.last_mut() {
            Some((_, parent, _)) => match parent.get_mut(&name) {
                Some(Value::Array(list)) => list.push(value),
                Some(existing) => *existing = json!([existing.take(), value]),
                None => {
                    parent.insert(name, value);
                }
            },
            None => root = Some((name, value)),
        }
    }
    if let Some((name, ..)) = stack.last() {
        return Err(bad(&format!("`<{name}>` is never closed")));
    }
    let (name, value) = root.ok_or_else(|| bad(&"no elements found"))?;
    Ok(Value::Object(Map::from_iter([(name, value)])))
}

fn xml_name(name: &str) -> Result<&str, ToolError> {
    let valid = name.starts_with(|c: char| c.is_alphabetic() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'));
    if valid { Ok(name) } else { Err(err(format!("key `{name}` cannot be used as an XML element name"))) }
}

fn write_xml(out: &mut String, name: &str, value: &Value, depth: usize) -> Result<(), ToolError> {
    let pad = "  ".repeat(depth);
    let scalar = |v: &Value| -> Result<String, ToolError> {
        let text = match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
            return Err(err(format!("the value of `{name}` contains a control character that XML does not allow")));
        }
        Ok(text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))
    };
    match value {
        Value::Array(items) => {
            for item in items {
                // A list inside a list needs an element of its own.
                if item.is_array() { write_xml(out, name, &json!({ "item": item }), depth)? } else { write_xml(out, name, item, depth)? }
            }
        }
        Value::Object(map) => {
            out.push_str(&format!("{pad}<{}", xml_name(name)?));
            for (key, v) in map.iter().filter(|(k, _)| k.starts_with('@')) {
                if v.is_object() || v.is_array() {
                    return Err(err(format!("attribute `{key}` must be a simple value")));
                }
                out.push_str(&format!(" {}=\"{}\"", xml_name(&key[1..])?, scalar(v)?.replace('"', "&quot;").replace('\n', "&#10;")));
            }
            let text = map.get("#text").map(&scalar).transpose()?.unwrap_or_default();
            let children: Vec<_> = map.iter().filter(|(k, _)| !k.starts_with('@') && *k != "#text").collect();
            match (children.is_empty(), text.is_empty()) {
                (true, true) => out.push_str("/>\n"),
                (true, false) => out.push_str(&format!(">{text}</{name}>\n")),
                _ => {
                    out.push_str(&format!(">{text}\n"));
                    for (key, child) in children {
                        write_xml(out, key, child, depth + 1)?;
                    }
                    out.push_str(&format!("{pad}</{name}>\n"));
                }
            }
        }
        simple => {
            let (name, text) = (xml_name(name)?, scalar(simple)?);
            out.push_str(&if text.is_empty() { format!("{pad}<{name}/>\n") } else { format!("{pad}<{name}>{text}</{name}>\n") });
        }
    }
    Ok(())
}

tool! {
    NdjsonTool, Data, "ndjson", "NDJSON Converter",
    "Convert newline-delimited JSON (JSON Lines) to a JSON array and back, reporting the line of any error.",
    keywords: ["ndjson", "jsonl", "json lines", "logs", "array"],
    aliases: [
        ("jsonl-to-json", "Convert JSON Lines to a JSON array", [("mode", "to-array")]),
        ("json-to-jsonl", "Convert a JSON array to JSON Lines", [("mode", "to-lines")]),
    ],
    sample: "{\"id\":1,\"ok\":true}\n{\"id\":2,\"ok\":false}",
    inputs: [choice("mode", "Mode", "`auto` turns an array into lines and lines into an array", &["auto", "to-array", "to-lines"])],
    output: MultilineText "Result",
    run: ndjson,
}

fn ndjson(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let array = || serde_json::from_str::<Vec<Value>>(text);
    let (to_lines, parsed) = match pick(input, "mode", "auto") {
        "auto" => array().map_or((false, None), |a| (true, Some(a))),
        "to-array" => (false, None),
        "to-lines" => (true, None),
        other => return unsupported("mode", other),
    };
    if to_lines {
        let items = parsed.map_or_else(array, Ok).map_err(|e| err(format!("expected a JSON array: {e}")))?;
        return Ok(ToolOutput::text_only(items.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).with_meta("records", items.len().to_string()));
    }
    let items: Vec<Value> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| serde_json::from_str(l).map_err(|e| err(format!("line {} is not valid JSON: {e}", i + 1))))
        .collect::<Result<_, _>>()?;
    Ok(ToolOutput::text_only(serde_json::to_string_pretty(&items).map_err(failed)?).with_meta("records", items.len().to_string()))
}

tool! {
    Json5Tool, Data, "json5-to-json", "JSON5 to JSON",
    "Turn JSON5 and commented JSON (comments, trailing commas, single quotes, unquoted keys) into strict JSON. NaN and Infinity become null.",
    keywords: ["json5", "jsonc", "comments", "trailing comma", "tsconfig"],
    aliases: [("jsonc-to-json", "Strip comments and trailing commas from JSON", [])],
    sample: "// settings\n{\n  name: 'fk',\n  ports: [8080, 0xFF,],\n}",
    inputs: [],
    output: MultilineText "JSON",
    run: json5_to_json,
}

fn json5_to_json(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    // ponytail: counts brackets inside strings too; fine until a string holds 200 unclosed ones.
    let (mut depth, mut deepest) = (0i64, 0i64);
    for b in text.bytes() {
        depth += match b { b'[' | b'{' => 1, b']' | b'}' => -1, _ => 0 };
        deepest = deepest.max(depth);
    }
    if deepest > 200 {
        return Err(err("the document is nested too deeply"));
    }
    let value: Value = json5::from_str(text).map_err(|e| err(format!("invalid JSON5: {e}")))?;
    Ok(ToolOutput::text_only(serde_json::to_string_pretty(&value).map_err(failed)?))
}

tool! {
    JsonSchemaGenTool, Data, "json-schema-gen", "JSON Schema Generator",
    "Create a JSON Schema from an example document, merging array items to find optional fields, mixed types, and date, email, or link formats.",
    keywords: ["json", "schema", "generate", "infer", "validation", "openapi"],
    aliases: [],
    sample: "{\n  \"id\": 1,\n  \"email\": \"ana@example.com\",\n  \"tags\": [\"a\", \"b\"],\n  \"orders\": [{\"total\": 9.5, \"note\": null}, {\"total\": 12}]\n}",
    inputs: [
        text_field("title", "Title", "Optional schema title", None),
        choice("extra", "Extra Fields", "Whether fields not in the example are accepted", &["allow", "reject"]),
    ],
    output: MultilineText "JSON Schema",
    run: json_schema_gen,
}

fn json_schema_gen(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let value: Value = serde_json::from_str(text(input)?).map_err(|e| err(format!("invalid JSON: {e}")))?;
    let mut schema = Map::new();
    schema.insert("$schema".into(), json!("https://json-schema.org/draft/2020-12/schema"));
    if !param(input, "title").is_empty() {
        schema.insert("title".into(), json!(param(input, "title")));
    }
    schema.extend(infer(&[&value], param(input, "extra") == "reject"));
    Ok(ToolOutput::text_only(serde_json::to_string_pretty(&schema).map_err(failed)?))
}

fn infer(values: &[&Value], closed: bool) -> Map<String, Value> {
    let mut schema = Map::new();
    let mut types: Vec<&str> = Vec::new();
    for v in values {
        let name = match v {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(n) if n.is_f64() => "number",
            Value::Number(_) => "integer",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        if !types.contains(&name) {
            types.push(name);
        }
    }
    if types.contains(&"number") {
        types.retain(|t| *t != "integer");
    }
    match types.as_slice() {
        [] => return schema,
        [one] => schema.insert("type".into(), json!(one)),
        many => schema.insert("type".into(), json!(many)),
    };
    let strings: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
    let all = |test: &dyn Fn(&str) -> bool| !strings.is_empty() && strings.iter().all(|s| test(s));
    let format = if all(&|s| s.len() == 10 && s.parse::<jiff::civil::Date>().is_ok()) {
        Some("date")
    } else if all(&|s| s.contains(['T', 't']) && s.parse::<jiff::Timestamp>().is_ok()) {
        Some("date-time")
    } else if all(&|s| s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !s.contains(char::is_whitespace) && !b.contains('@'))) {
        Some("email")
    } else if all(&|s| (s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace)) {
        Some("uri")
    } else {
        None
    };
    if let Some(format) = format {
        schema.insert("format".into(), json!(format));
    }
    let objects: Vec<&Map<String, Value>> = values.iter().filter_map(|v| v.as_object()).collect();
    if !objects.is_empty() {
        let mut fields: Vec<(&String, Vec<&Value>)> = Vec::new();
        let mut index = HashMap::new();
        for (key, value) in objects.iter().flat_map(|o| o.iter()) {
            let at = *index.entry(key).or_insert_with(|| {
                fields.push((key, Vec::new()));
                fields.len() - 1
            });
            fields[at].1.push(value);
        }
        let required: Vec<&String> = fields.iter().filter(|(_, v)| v.len() == objects.len()).map(|(k, _)| *k).collect();
        schema.insert("properties".into(), Value::Object(fields.iter().map(|(k, v)| ((*k).clone(), Value::Object(infer(v, closed)))).collect()));
        if !required.is_empty() {
            schema.insert("required".into(), json!(required));
        }
        if closed {
            schema.insert("additionalProperties".into(), json!(false));
        }
    }
    let items: Vec<&Value> = values.iter().filter_map(|v| v.as_array()).flatten().collect();
    if !items.is_empty() {
        schema.insert("items".into(), Value::Object(infer(&items, closed)));
    }
    schema
}

const FIRST: &[&str] = &["Ana", "Ben", "Chloe", "Dev", "Elena", "Farid", "Grace", "Hugo", "Ines", "Jonas", "Kiran", "Lena", "Mateo", "Nora", "Omar", "Priya", "Quinn", "Rosa", "Sam", "Tara"];
const LAST: &[&str] = &["Silva", "Okafor", "Novak", "Patel", "Rossi", "Haddad", "Kim", "Larsen", "Moreau", "Nguyen", "Olsen", "Perez", "Schmidt", "Tanaka", "Walker", "Young"];
const CITIES: &[(&str, &str)] = &[("Lisbon", "Portugal"), ("Oslo", "Norway"), ("Nairobi", "Kenya"), ("Mumbai", "India"), ("Toronto", "Canada"), ("Osaka", "Japan"), ("Lima", "Peru"), ("Leeds", "United Kingdom"), ("Austin", "United States"), ("Lyon", "France")];
const COMPANIES: &[&str] = &["Northwind", "Bluebird Labs", "Copper & Co", "Driftwood", "Evergreen Foods", "Foxglove", "Granite Works", "Harbor Supply"];
const WORDS: &[&str] = &["amber", "bridge", "cloud", "delta", "ember", "forest", "garden", "harbor", "island", "jungle", "kettle", "lantern", "meadow", "north", "ocean", "pebble", "river", "silver", "timber", "valley"];
const MOCK_TYPES: &str = "id, uuid, first_name, last_name, name, email, phone, company, city, country, date, datetime, bool, int, price, word, sentence, url";

tool! {
    MockDataTool, Data, "mock-data", "Mock Data Generator",
    "Generate realistic but fictional test records as JSON, CSV, or SQL-ready rows. Emails use example.com and phones the reserved 555-01 range, so they reach nobody.",
    keywords: ["mock", "fake", "test data", "seed", "sample", "generator"],
    aliases: [],
    sample: "",
    inputs: [
        text_field("fields", "Fields", "Names from: id, uuid, first_name, last_name, name, email, phone, company, city, country, date, datetime, bool, int, price, word, sentence, url. Rename with `label:type`", Some("id, name, email, city, signed_up:date, active:bool")),
        number("count", "Records", "1 to 10,000", Some("10")),
        choice("format", "Format", "Output format", &["json", "csv"]),
        text_field("seed", "Seed", "Any text gives the same records every time. Blank is random", None),
    ],
    output: MultilineText "Records",
    run: mock_data,
}

fn mock_data(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let count = int(input, "count", 10, 1, 10_000)?;
    let seed = param(input, "seed");
    let mut state = if seed.is_empty() { random_below(u64::MAX) } else { seed.bytes().fold(0xcbf2_9ce4_8422_2325, |h: u64, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) };
    // SplitMix64: repeatable test data, not for secrets.
    let mut next = move |limit: u64| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % limit
    };
    let fields: Vec<(String, String)> = pick(input, "fields", "id, name, email")
        .split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| f.split_once(':').map_or((f.to_string(), f.to_lowercase()), |(label, kind)| (label.trim().to_string(), kind.trim().to_lowercase())))
        .collect();
    let mut labels = HashSet::new();
    if let Some((label, _)) = fields.iter().find(|(label, _)| !labels.insert(label.as_str())) {
        return Err(err(format!("field `{label}` is listed twice; rename one with `label:type`")));
    }
    let start = jiff::civil::date(2024, 1, 1);
    let mut records = Vec::new();
    for id in 1..=count {
        let (first, last) = (FIRST[next(FIRST.len() as u64) as usize], LAST[next(LAST.len() as u64) as usize]);
        let (city, country) = CITIES[next(CITIES.len() as u64) as usize];
        let mut record = Map::new();
        for (label, kind) in &fields {
            let mut word = || WORDS[next(WORDS.len() as u64) as usize];
            let value = match kind.as_str() {
                "id" => json!(id),
                "first_name" => json!(first),
                "last_name" => json!(last),
                "name" => json!(format!("{first} {last}")),
                "email" => json!(format!("{}.{}{id}@example.com", first.to_lowercase(), last.to_lowercase())),
                "city" => json!(city),
                "country" => json!(country),
                "word" => json!(word()),
                "url" => json!(format!("https://example.com/{}/{}", word(), word())),
                "sentence" => {
                    let words: Vec<&str> = (0..6).map(|_| word()).collect();
                    let text = words.join(" ");
                    json!(format!("{}{}.", text[..1].to_uppercase(), &text[1..]))
                }
                "uuid" => json!(uuid::Builder::from_random_bytes((((next(u64::MAX) as u128) << 64) | next(u64::MAX) as u128).to_be_bytes()).into_uuid().to_string()),
                "phone" => json!(format!("+1 202-555-01{:02}", next(100))),
                "company" => json!(COMPANIES[next(COMPANIES.len() as u64) as usize]),
                "date" | "datetime" => {
                    let day = start.checked_add(jiff::Span::new().days(next(1096) as i64)).map_err(failed)?;
                    json!(if kind == "date" { day.to_string() } else { format!("{day}T{:02}:{:02}:{:02}Z", next(24), next(60), next(60)) })
                }
                "bool" => json!(next(2) == 1),
                "int" => json!(next(1000) + 1),
                "price" => json!((next(50_000) + 100) as f64 / 100.0),
                other => return Err(err(format!("unknown field type `{other}`. Types: {MOCK_TYPES}"))),
            };
            record.insert(label.clone(), value);
        }
        records.push(Value::Object(record));
    }
    let out = match pick(input, "format", "json") {
        "json" => serde_json::to_string_pretty(&records).map_err(failed)?,
        "csv" => {
            let cell = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from);
            let rows: Vec<Vec<String>> = records.iter().filter_map(|r| r.as_object()).map(|r| r.values().map(cell).collect()).collect();
            write_rows(std::iter::once(&fields.iter().map(|f| f.0.clone()).collect()).chain(&rows), b',')?
        }
        other => return unsupported("format", other),
    };
    Ok(ToolOutput::text_only(out).with_meta("records", count.to_string()))
}

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

tool! {
    XlsxToCsvTool, Data, "xlsx-to-csv", "Excel to CSV",
    "Convert every sheet of an Excel workbook (.xlsx or .xlsm) to CSV, or pick one. Dates become ISO dates and formulas their last saved result.",
    keywords: ["xlsx", "excel", "csv", "spreadsheet", "convert", "sheet"],
    aliases: [],
    sample: "",
    inputs: [
        FieldSpec::new("files", "Excel Workbook", "XLSX or XLSM file", FieldKind::File { accept: vec![XLSX.into(), ".xlsx".into(), ".xlsm".into()] }, true, None),
        text_field("sheet", "Sheet", "Sheet name or number. Blank converts them all", None),
        choice("delimiter", "Delimiter", "Character between cells", &["comma", "tab", "semicolon", "pipe"]),
    ],
    output: MultilineText "Summary",
    run: xlsx_to_csv,
}

fn xlsx_to_csv(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let file = input.files.first().ok_or_else(|| err("provide an Excel file"))?;
    let unreadable = |e: &dyn std::fmt::Display| err(format!("`{}` is not a readable XLSX workbook: {e}", file.name));
    let mut archive = zip::ZipArchive::new(Cursor::new(&file.bytes)).map_err(|e| unreadable(&e))?;
    let mut unpacked = 0u64;
    for i in 0..archive.len() {
        unpacked = unpacked.saturating_add(archive.by_index_raw(i).map_err(|e| unreadable(&e))?.size());
    }
    if unpacked > 512 * 1024 * 1024 {
        return Err(err("the workbook unpacks to more than 512 MB"));
    }
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(&file.bytes)).map_err(|e| unreadable(&e))?;
    let names = book.sheet_names();
    let wanted = param(input, "sheet");
    let chosen: Vec<String> = if wanted.is_empty() {
        names
    } else {
        let found = names.iter().find(|n| n.eq_ignore_ascii_case(wanted)).or_else(|| wanted.parse::<usize>().ok().and_then(|n| names.get(n.checked_sub(1)?)));
        vec![found.cloned().ok_or_else(|| err(format!("sheet `{wanted}` not found. Sheets: {}", names.join(", "))))?]
    };
    let delimiter = delimiter("", pick(input, "delimiter", "comma"))?;
    let (mut files, mut lines, mut used) = (Vec::new(), Vec::new(), HashSet::new());
    for sheet in &chosen {
        // Reading cells one by one avoids allocating the full declared sheet size.
        // Chart sheets have no cells to read.
        let Ok(mut reader) = book.worksheet_cells_reader(sheet) else {
            lines.push(format!("{sheet}: skipped, not a worksheet"));
            continue;
        };
        let mut cells: BTreeMap<u32, BTreeMap<u32, String>> = BTreeMap::new();
        while let Some(cell) = reader.next_cell().map_err(|e| unreadable(&e))? {
            let value = cell_text(cell.get_value());
            if !value.is_empty() {
                let (row, column) = cell.get_position();
                cells.entry(row).or_default().insert(column, value);
            }
        }
        drop(reader);
        // Programs that write a workbook without opening it in Excel leave formulas with no saved result.
        let mut unsolved = 0;
        if let Ok(mut reader) = book.worksheet_cells_reader(sheet) {
            while let Some(cell) = reader.next_formula().map_err(|e| unreadable(&e))? {
                let (row, column) = cell.get_position();
                unsolved += (!cell.get_value().is_empty() && !cells.get(&row).is_some_and(|r| r.contains_key(&column))) as usize;
            }
        }
        let height = cells.keys().next_back().map_or(0, |r| *r as usize + 1);
        let width = cells.values().filter_map(|r| r.keys().next_back()).max().map_or(0, |c| *c as usize + 1);
        if height.saturating_mul(width) > MAX_CELLS {
            return Err(err(format!("sheet `{sheet}` spans too many cells ({height} rows by {width} columns)")));
        }
        let rows: Vec<Vec<String>> = (0..height as u32)
            .map(|r| {
                let mut row = vec![String::new(); width];
                cells.remove(&r).into_iter().flatten().for_each(|(c, v)| row[c as usize] = v);
                row
            })
            .collect();
        let mut name = format!("{}-{}", stem(&safe_name(&file.name, "workbook")), safe_name(sheet, "sheet"));
        while !used.insert(name.to_lowercase()) {
            name.push('_');
        }
        files.push(FilePayload { name: format!("{name}.csv"), mime: "text/csv".into(), bytes: write_rows(rows.iter(), delimiter)?.into_bytes() });
        let note = if unsolved > 0 { format!(" (blank: {unsolved} formula cells with no saved result; open and save the file in Excel first)") } else { String::new() };
        lines.push(format!("{sheet}: {height} rows, {width} columns{note}"));
    }
    if files.is_empty() {
        return Err(err("the workbook has no worksheets to convert"));
    }
    let count = files.len();
    Ok(ToolOutput { files, ..ToolOutput::text_only(lines.join("\n")) }.with_meta("sheets", count.to_string()))
}

fn cell_text(value: &DataRef) -> String {
    match value {
        DataRef::Int(n) => n.to_string(),
        DataRef::Float(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{n:.0}"),
        // Shortest text that reads back as the same number.
        DataRef::Float(n) => n.to_string(),
        DataRef::String(s) => s.clone(),
        DataRef::SharedString(s) => s.to_string(),
        DataRef::Bool(b) => b.to_string().to_uppercase(),
        DataRef::DateTime(d) if d.is_duration() => {
            let seconds = (d.as_f64() * 86_400.0).round() as i64;
            format!("{}{}:{:02}:{:02}", if seconds < 0 { "-" } else { "" }, seconds.abs() / 3600, seconds.abs() / 60 % 60, seconds.abs() % 60)
        }
        DataRef::DateTime(d) => {
            let (year, month, day, hour, minute, second, _) = d.to_ymd_hms_milli();
            let time = format!("{hour:02}:{minute:02}:{second:02}");
            match (d.as_f64() < 1.0, d.as_f64().fract() == 0.0) {
                (true, _) => time,
                (_, true) => format!("{year:04}-{month:02}-{day:02}"),
                _ => format!("{year:04}-{month:02}-{day:02} {time}"),
            }
        }
        DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => s.clone(),
        DataRef::Error(e) => e.to_string(),
        DataRef::Empty => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::XLSX;
    use crate::tool::{FilePayload, ToolInput};
    use crate::tools::util::testing::*;
    use crate::ToolRegistry;
    use std::io::Write;

    #[test]
    fn csv_clean_sort_and_reshape() {
        assert_eq!(out("csv-clean", "a,b,c\n x ,1,\n,,\nx,1,\n", &[]), "a,b\nx,1\n");
        assert_eq!(out("csv-dedupe", "a;b\n1;x\n1;y\n", &[("key", "A")]), "a;b\n1;x\n");
        bad("csv-clean", "a,b\n1,2,3", &[]);

        let people = "name,age\nAna,9\nBen,41\nCleo,\ndan,10";
        assert_eq!(out("csv-sort", people, &[("sort", "age desc")]), "name,age\nBen,41\ndan,10\nAna,9\nCleo,\n");
        assert_eq!(out("csv-filter", people, &[("filter", "age >= 10; name contains A"), ("columns", "age,name")]), "age,name\n10,dan\n");
        assert_eq!(out("csv-filter", people, &[("filter", "age =")]), "name,age\nCleo,\"\"\n".replace("\"\"", ""));
        bad("csv-sort", people, &[("sort", "height")]);
        bad("csv-filter", people, &[("filter", "age")]);

        assert_eq!(out("csv-transpose", "a,b\n1,2\n3,4", &[]), "a,1,3\nb,2,4\n");
        bad("csv-transpose", "", &[]);
        let sales = "city,month,sales\nOslo,Jan,10.1\nOslo,Feb,15\nRome,Jan,7\nOslo,Jan,0.2";
        assert_eq!(out("csv-pivot", sales, &[("rows", "city"), ("columns", "month"), ("values", "sales")]), "city,Feb,Jan\nOslo,15,10.3\nRome,,7\n");
        assert_eq!(out("csv-group-by", sales, &[("rows", "city"), ("agg", "count")]), "city,count\nOslo,3\nRome,1\n");
        bad("csv-pivot", sales, &[("rows", "city"), ("values", "month")]);
    }

    #[test]
    fn csv_split_join_diff_validate() {
        let split = call("csv-split", "t,n\na/b,1\nc,2\na/b,3", &[("by", "t")]).unwrap();
        assert_eq!(split.files.iter().map(|f| (f.name.as_str(), f.bytes.as_slice())).collect::<Vec<_>>(), [("a-b.csv", &b"t,n\na/b,1\na/b,3\n"[..]), ("c.csv", b"t,n\nc,2\n")]);
        assert_eq!(call("csv-split", "n\n1\n2\n3", &[("rows", "2")]).unwrap().files.len(), 2);
        bad("csv-split", "n\n1", &[("rows", "0")]);

        let (a, b) = ("id,v\n1,a\n2,b\n2,c", "key,v\n2,x\n3,y");
        let join = |kind| out("csv-join", a, &[("right", b), ("right_key", "key"), ("kind", kind)]);
        assert_eq!(join("inner"), "id,v,v_right\n2,b,x\n2,c,x\n");
        assert_eq!(join("full"), "id,v,v_right\n1,a,\n2,b,x\n2,c,x\n3,,y\n");
        bad("csv-join", a, &[("right", b)]);

        let diff = out("csv-diff", "id,n\n1,a\n2,b", &[("right", "id,n\n3,c\n1,z")]);
        assert_eq!(diff, "~ id=1  n: a -> z\n- id=2, n=b\n+ id=3, n=c");
        bad("csv-diff", "id\n1\n1", &[("right", "id\n1")]);

        has("csv-validate", "id,name,name\n1,Ana,x\n2,Ben\n1,Ana,x", &[], &["3 problems", "`name` is repeated", "Row 3 has 2 cells", "Row 4 repeats row 2", "id: whole numbers"]);
        has("csv-validate", "a\tb\n1\t2", &[], &["delimiter tab", "No problems"]);
        bad("csv-validate", "", &[]);
    }

    #[test]
    fn sql_is_typed_and_escaped() {
        let sql = out("csv-to-sql", "id,name,zip,ok,when\n1,O'Hara,007,true,2027-01-01\n3000000000,,12,FALSE,2027-01-02", &[("table", "shop.t")]);
        assert_eq!(
            sql,
            "CREATE TABLE \"shop\".\"t\" (\n  \"id\" BIGINT,\n  \"name\" TEXT,\n  \"zip\" TEXT,\n  \"ok\" BOOLEAN,\n  \"when\" DATE\n);\n\nINSERT INTO \"shop\".\"t\" (\"id\", \"name\", \"zip\", \"ok\", \"when\") VALUES\n  (1, 'O''Hara', '007', TRUE, '2027-01-01'),\n  (3000000000, NULL, '12', FALSE, '2027-01-02');"
        );
        has("json-to-sql", r#"[{"b":1.5,"a":"x\\'; --"},{"a":null,"c":[1]}]"#, &[("dialect", "mysql"), ("create", "no")], &["(`b`, `a`, `c`)", r"(1.5, 'x\\''; --', NULL)", "(NULL, NULL, '[1]')"]);
        bad("csv-to-sql", "a,A\n1,2", &[]);
        bad("json-to-sql", "[1]", &[]);
    }

    #[test]
    fn xml_and_json_variants() {
        let xml = "<?xml version=\"1.0\"?><!-- c --><s k=\"a&amp;b\"><i>1</i><i><![CDATA[<x>]]></i><e/>t &lt; &#233;</s>";
        let json: serde_json::Value = serde_json::from_str(&out("xml-to-json", xml, &[])).unwrap();
        assert_eq!(json, serde_json::json!({"s": {"@k": "a&b", "i": ["1", "<x>"], "e": null, "#text": "t < é"}}));
        let back = out("json-to-xml", &json.to_string(), &[]);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&out("xml-json", &back, &[])).unwrap(), json);
        has("json-to-xml", "[1,2]", &[], &["<root>\n  <item>1</item>\n  <item>2</item>\n</root>"]);
        for broken in ["<a><b></a>", "<a>", "<a/><b/>", "<a>&nope;</a>", "text"] {
            bad("xml-to-json", broken, &[]);
        }
        bad("xml-to-json", &"<a>".repeat(100_000), &[]);
        bad("json-to-xml", r#"{"a b": 1}"#, &[]);

        assert_eq!(out("json-to-jsonl", "[{\"b\":1,\"a\":2}, 3]", &[]), "{\"b\":1,\"a\":2}\n3");
        assert_eq!(out("ndjson", "1\n\n2", &[]), "[\n  1,\n  2\n]");
        bad("jsonl-to-json", "{}\n{", &[]);
        assert_eq!(out("json5-to-json", "{a: 'x', /* c */ n: +0x10,}", &[]), "{\n  \"a\": \"x\",\n  \"n\": 16\n}");
        bad("json5-to-json", "{a:", &[]);
        bad("json5-to-json", &"[".repeat(100_000), &[]);

        let schema: serde_json::Value = serde_json::from_str(&out("json-schema-gen", r#"[{"id":1,"d":"2027-01-01"},{"id":1.5,"x":null}]"#, &[])).unwrap();
        assert_eq!(schema["items"]["required"], serde_json::json!(["id"]));
        assert_eq!(schema["items"]["properties"]["id"]["type"], "number");
        assert_eq!(schema["items"]["properties"]["d"]["format"], "date");
        bad("json-schema-gen", "{", &[]);
    }

    #[test]
    fn json_query_modes() {
        let doc = r#"{"s":{"b":[{"t":"x","p":8},{"t":"y","p":12}]}}"#;
        assert_eq!(out("jsonpath", doc, &[("path", "$.s.b[?@.p > 10].t")]), "[\n  \"y\"\n]");
        let flat = out("json-flatten", doc, &[]);
        assert!(flat.contains("\"s.b[1].p\": 12"));
        let back: serde_json::Value = serde_json::from_str(&out("json-unflatten", &flat, &[])).unwrap();
        assert_eq!(back, serde_json::from_str::<serde_json::Value>(doc).unwrap());
        bad("jsonpath", doc, &[("path", "$[")]);
        bad("json-unflatten", r#"{"a":1,"a.b":2}"#, &[]);
        bad("json-unflatten", r#"{"a[999999999]":1}"#, &[]);
    }

    #[test]
    fn mock_data_is_repeatable() {
        let params = [("fields", "id, name, mail:email, uuid, d:datetime, price"), ("count", "3"), ("seed", "x"), ("format", "csv")];
        let first = out("mock-data", "", &params);
        assert_eq!(first, out("mock-data", "", &params));
        assert!(first.starts_with("id,name,mail,uuid,d,price\n1,") && first.lines().count() == 4);
        bad("mock-data", "", &[("fields", "id, shoe_size")]);
        bad("mock-data", "", &[("count", "0")]);
    }

    #[test]
    fn reads_an_xlsx_workbook() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        for (name, body) in [
            ("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>".to_string()),
            ("_rels/.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")),
            ("xl/workbook.xml", format!("<workbook {ns} xmlns:r=\"{rel}\"><sheets><sheet name=\"My Data\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>")),
            ("xl/_rels/workbook.xml.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>")),
            ("xl/styles.xml", format!("<styleSheet {ns}><cellXfs count=\"2\"><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/></cellXfs></styleSheet>")),
            // The declared size is a whole sheet, which must not be allocated.
            ("xl/worksheets/sheet1.xml", format!("<worksheet {ns}><dimension ref=\"A1:XFD1048576\"/><sheetData><row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>a,b</t></is></c><c r=\"C2\"><v>1.5</v></c><c r=\"D2\"><f>1+1</f></c></row><row r=\"3\"><c r=\"A3\" s=\"1\"><v>46023</v></c><c r=\"B3\" t=\"b\"><v>1</v></c></row></sheetData></worksheet>")),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let run = |bytes: Vec<u8>, sheet: &str| ToolRegistry::new().execute("xlsx-to-csv", ToolInput::default().with_param("sheet", sheet).with_file(FilePayload { name: "b.xlsx".into(), mime: XLSX.into(), bytes }));
        let mut output = run(bytes.clone(), "").unwrap();
        assert!(output.text.unwrap().contains("1 formula cells"));
        let file = output.files.remove(0);
        assert_eq!((file.name.as_str(), String::from_utf8(file.bytes).unwrap().as_str()), ("b-My Data.csv", ",,\n\"a,b\",,1.5\n2026-01-01,TRUE,\n"));
        assert!(run(bytes, "Other").is_err());
        assert!(run(b"not a zip".to_vec(), "").is_err());
    }
}
