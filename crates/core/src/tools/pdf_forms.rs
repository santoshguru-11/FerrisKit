//! PDF form tools: listing, filling, and flattening AcroForm fields.
use crate::tool::{FieldKind, FieldSpec, Tool, ToolError, ToolInput, ToolMetadata, ToolOutput, ToolSchema};
use crate::tools::pdf_util::*;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const MULTILINE: i64 = 1 << 12;
const PASSWORD: i64 = 1 << 13;
const RADIO: i64 = 1 << 15;
const PUSH_BUTTON: i64 = 1 << 16;
const COMBO_EDIT: i64 = 1 << 18;
const COMB: i64 = 1 << 24;

struct Field {
    id: ObjectId,
    name: String,
    kind: Vec<u8>,
    flags: i64,
    /// Inheritable attributes resolved for this field.
    attrs: Dictionary,
    widgets: Vec<ObjectId>,
}

impl Field {
    fn kind_name(&self) -> &'static str {
        match self.kind.as_slice() {
            b"Tx" => "text",
            b"Ch" => "choice",
            b"Btn" if self.flags & PUSH_BUTTON != 0 => "button",
            b"Btn" if self.flags & RADIO != 0 => "radio",
            b"Btn" => "checkbox",
            b"Sig" => "signature",
            _ => "unknown",
        }
    }

    /// `(stored value, shown label)` pairs of a choice field.
    fn options(&self, doc: &Document) -> Vec<(String, String)> {
        let items = lookup(doc, &self.attrs, b"Opt").and_then(|o| o.as_array().ok()).map(Vec::as_slice).unwrap_or_default();
        items
            .iter()
            .map(|o| match resolve(doc, o).as_array().map(Vec::as_slice) {
                Ok([value, label, ..]) => (string_value(doc, value), string_value(doc, label)),
                _ => (string_value(doc, o), string_value(doc, o)),
            })
            .collect()
    }

    fn value(&self, doc: &Document) -> String {
        match lookup(doc, &self.attrs, b"V") {
            Some(Object::Name(n)) => String::from_utf8_lossy(n).into_owned(),
            Some(o) => string_value(doc, o),
            None => String::new(),
        }
    }
}

fn acro_form(doc: &Document) -> Option<Dictionary> {
    lookup_dict(doc, doc.catalog().ok()?, b"AcroForm")
}

fn collect_fields(doc: &Document) -> Vec<Field> {
    let Some(form) = acro_form(doc) else { return Vec::new() };
    let mut base = Dictionary::new();
    for key in [&b"DA"[..], b"Q"] {
        if let Ok(v) = form.get(key) {
            base.set(key, v.clone());
        }
    }
    let (mut out, mut seen) = (Vec::new(), BTreeSet::new());
    for root in refs(doc, &form, b"Fields") {
        walk(doc, root, "", &base, &mut seen, &mut out);
    }
    out
}

fn refs(doc: &Document, dict: &Dictionary, key: &[u8]) -> Vec<ObjectId> {
    lookup(doc, dict, key).and_then(|a| a.as_array().ok()).map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect()).unwrap_or_default()
}

fn walk(doc: &Document, id: ObjectId, prefix: &str, parent: &Dictionary, seen: &mut BTreeSet<ObjectId>, out: &mut Vec<Field>) {
    // `seen` stops reference loops in damaged files.
    let Ok(dict) = doc.get_dictionary(id) else { return };
    if !seen.insert(id) || seen.len() > 50_000 {
        return;
    }
    let mut attrs = parent.clone();
    for key in [&b"FT"[..], b"Ff", b"V", b"DA", b"Q", b"Opt", b"MaxLen"] {
        if let Ok(v) = dict.get(key) {
            attrs.set(key, v.clone());
        }
    }
    let own = dict.get(b"T").map(|t| string_value(doc, t)).unwrap_or_default();
    let name = match (prefix, own.as_str()) {
        ("", own) => own.to_string(),
        (prefix, "") => prefix.to_string(),
        (prefix, own) => format!("{prefix}.{own}"),
    };
    let kids = refs(doc, dict, b"Kids");
    let (children, widgets): (Vec<_>, Vec<_>) = kids.iter().partition(|k| doc.get_dictionary(**k).is_ok_and(|d| d.has(b"T")));
    if !children.is_empty() {
        for child in children {
            walk(doc, child, &name, &attrs, seen, out);
        }
        return;
    }
    let Some(kind) = lookup(doc, &attrs, b"FT").and_then(|t| t.as_name().ok()).map(<[u8]>::to_vec) else { return };
    let flags = lookup(doc, &attrs, b"Ff").and_then(|f| f.as_i64().ok()).unwrap_or(0);
    out.push(Field { id, name, kind, flags, attrs, widgets: if widgets.is_empty() { vec![id] } else { widgets } });
}

/// Names of the "on" appearance states of a checkbox or radio widget.
fn on_state(doc: &Document, widget: ObjectId) -> Option<String> {
    let ap = lookup_dict(doc, doc.get_dictionary(widget).ok()?, b"AP")?;
    let normal = lookup(doc, &ap, b"N")?.as_dict().ok()?;
    normal.iter().map(|(k, _)| String::from_utf8_lossy(k).into_owned()).find(|k| k != "Off")
}

pub struct PdfFillTool;

impl Tool for PdfFillTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-fill", "Fill PDF Form", "List a PDF form's fields, then fill text, checkbox, radio, and dropdown fields from JSON.", &["pdf", "form", "fill", "fields", "acroform", "json", "checkbox"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                pdf_field("PDF form"),
                FieldSpec::new("data", "Field Values (JSON)", "Leave blank to list the fields, e.g. {\"Name\": \"Ferris\", \"Agree\": true}", FieldKind::Code { language: "json".into() }, false, None),
                choice("flatten", "Flatten", "Make the filled values permanent and uneditable", &["no", "yes"]),
            ],
            outputs: pdf_out("Filled PDF"),
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let fields = collect_fields(&doc);
        if fields.is_empty() {
            return Err(err("this PDF has no fillable form fields"));
        }
        let data = input.param("data").unwrap_or("").trim();
        if data.is_empty() {
            return Ok(ToolOutput::text_only(describe(&doc, &fields)).with_meta("fields", fields.len().to_string()));
        }
        let data: Value = serde_json::from_str(data).map_err(|e| err(format!("field values are not valid JSON: {e}")))?;
        let data = data.as_object().ok_or_else(|| err("field values must be a JSON object of name and value pairs"))?;
        if data.is_empty() {
            return Err(err("the JSON object has no field values"));
        }
        for (name, value) in data {
            let matches: Vec<&Field> = fields.iter().filter(|f| f.name == *name).collect();
            if matches.is_empty() {
                return Err(err(format!("there is no field named `{name}`; run without values to list the fields")));
            }
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                Value::Bool(_) | Value::Number(_) => value.to_string(),
                _ => return Err(err(format!("the value for `{name}` must be text, a number, or true/false"))),
            };
            for field in matches {
                fill_field(&mut doc, field, &text)?;
            }
        }
        // XFA copies of the form would override the new values in Acrobat.
        let mut form = acro_form(&doc).unwrap_or_default();
        form.remove(b"XFA");
        form.remove(b"NeedAppearances");
        doc.catalog_mut().map_err(failed)?.set("AcroForm", form);
        let signed = fields.iter().any(|f| f.kind == b"Sig" && f.attrs.has(b"V"));
        let note = if signed { "; the existing digital signature is no longer valid" } else { "" };
        if input.param("flatten") == Some("yes") {
            let pages = localise_pages(&mut doc)?;
            flatten_annotations(&mut doc, &pages, true)?;
            doc.catalog_mut().map_err(failed)?.remove(b"AcroForm");
        }
        Ok(ToolOutput::text_only(format!("Filled {} field(s){note}", data.len())).with_meta("filled", data.len().to_string()).with_file(finish(doc, file, "filled")?))
    }
}

fn describe(doc: &Document, fields: &[Field]) -> String {
    let list: Vec<Value> = fields
        .iter()
        .map(|f| {
            let value = if f.flags & PASSWORD != 0 && f.kind == b"Tx" { "(hidden)".into() } else { f.value(doc) };
            let mut item = json!({ "name": f.name, "type": f.kind_name(), "value": value });
            let options: Vec<String> = match f.kind_name() {
                "choice" => f.options(doc).into_iter().map(|(v, _)| v).collect(),
                "radio" => f.widgets.iter().filter_map(|w| on_state(doc, *w)).collect(),
                _ => Vec::new(),
            };
            if !options.is_empty() {
                item["options"] = json!(options);
            }
            item
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

fn fill_field(doc: &mut Document, field: &Field, text: &str) -> Result<(), ToolError> {
    match field.kind_name() {
        "checkbox" | "radio" => {
            let states: Vec<(ObjectId, Option<String>)> = field.widgets.iter().map(|w| (*w, on_state(doc, *w))).collect();
            let on = match text.to_ascii_lowercase().as_str() {
                "false" | "off" | "no" | "" => "Off".to_string(),
                "true" | "on" if field.kind_name() == "checkbox" => states.iter().find_map(|(_, s)| s.clone()).unwrap_or("Yes".into()),
                _ => {
                    let known: Vec<String> = states.iter().filter_map(|(_, s)| s.clone()).collect();
                    known.iter().find(|s| *s == text).cloned().ok_or_else(|| err(format!("`{text}` is not an option for `{}`; use one of: {}", field.name, known.join(", "))))?
                }
            };
            for (widget, state) in states {
                let shown = if state.as_deref() == Some(&on) { on.as_str() } else { "Off" };
                doc.get_dictionary_mut(widget).map_err(failed)?.set("AS", shown);
            }
            doc.get_dictionary_mut(field.id).map_err(failed)?.set("V", on.as_str());
        }
        "text" | "choice" => {
            let mut shown = text.to_string();
            let mut stored = text.to_string();
            if field.kind == b"Ch" {
                let options = field.options(doc);
                match options.iter().find(|(v, l)| v == text || l == text) {
                    Some((value, label)) => (stored, shown) = (value.clone(), label.clone()),
                    None if field.flags & COMBO_EDIT != 0 || text.is_empty() => {}
                    None => {
                        let known: Vec<String> = options.into_iter().map(|(v, _)| v).collect();
                        return Err(err(format!("`{text}` is not an option for `{}`; use one of: {}", field.name, known.join(", "))));
                    }
                }
            }
            let max = lookup(doc, &field.attrs, b"MaxLen").and_then(|m| m.as_i64().ok()).filter(|m| *m > 0);
            if let Some(max) = max.filter(|m| shown.chars().count() as i64 > *m) {
                return Err(err(format!("`{}` accepts at most {max} characters", field.name)));
            }
            for widget in &field.widgets {
                draw_text_widget(doc, field, *widget, &shown, max)?;
            }
            let dict = doc.get_dictionary_mut(field.id).map_err(failed)?;
            dict.set("V", lopdf::text_string(&stored));
            dict.remove(b"RV");
            dict.remove(b"I");
        }
        other => return Err(err(format!("`{}` is a {other} field, which cannot be filled", field.name))),
    }
    Ok(())
}

/// Builds the visible appearance of a text or choice widget.
fn draw_text_widget(doc: &mut Document, field: &Field, widget: ObjectId, text: &str, max: Option<i64>) -> Result<(), ToolError> {
    let dict = doc.get_dictionary(widget).map_err(failed)?;
    let rect = dict.get(b"Rect").ok().and_then(|r| Rect::from_slice(&numbers(doc, r))).ok_or_else(|| failed(format!("field `{}` has no position", field.name)))?;
    let (w, h) = (rect.width(), rect.height());
    let da = dict.get(b"DA").ok().or_else(|| field.attrs.get(b"DA").ok()).map(|d| string_value(doc, d)).unwrap_or_default();
    let align = lookup(doc, dict, b"Q").or_else(|| lookup(doc, &field.attrs, b"Q")).and_then(|q| q.as_i64().ok()).unwrap_or(0);
    let style = lookup_dict(doc, dict, b"MK").unwrap_or_default();
    let paint = |key: &[u8], ops: [&str; 3]| {
        let c = style.get(key).map(|c| numbers(doc, c)).unwrap_or_default();
        let op = match c.len() { 1 => ops[0], 3 => ops[1], 4 => ops[2], _ => return None };
        Some(format!("{} {op}\n", c.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" ")))
    };
    let (fill, border) = (paint(b"BG", ["g", "rg", "k"]), paint(b"BC", ["G", "RG", "K"]));

    // The default appearance is a tiny content stream: `/Helv 12 Tf 0 0 1 rg`.
    let tokens: Vec<&str> = da.split_whitespace().collect();
    let before = |op: &str, n: usize| tokens.iter().position(|t| *t == op).filter(|i| *i >= n).map(|i| tokens[i - n..i].to_vec());
    let declared = before("Tf", 1).and_then(|t| t[0].parse::<f64>().ok()).unwrap_or(0.0).abs();
    let color = [("g", 1), ("rg", 3), ("k", 4)]
        .iter()
        .find_map(|(op, n)| before(op, *n).filter(|t| t.iter().all(|v| v.parse::<f64>().is_ok())).map(|t| format!("{} {op}", t.join(" "))))
        .unwrap_or("0 g".into());

    let multiline = field.kind == b"Tx" && field.flags & MULTILINE != 0;
    let usable = (w - 4.0).max(1.0);
    let whole = win_ansi(&text.replace(['\r', '\n'], " "))?;
    let size = match declared {
        s if s > 0.0 => s,
        _ if multiline => 12f64.min(h * 0.7),
        _ => (h * 0.7).min(12.0).min(usable / helvetica_width(&whole, 1.0).max(0.01)).max(4.0),
    };
    let lines = if multiline { wrap_lines(text, usable, |s| helvetica_width(&win_ansi(s).unwrap_or_default(), size)) } else { vec![text.replace(['\r', '\n'], " ")] };
    let mut y = if multiline { h - 2.0 - size * 0.9 } else { (h - size * 0.72) / 2.0 };
    let mut ops = String::new();
    if let Some(c) = fill {
        ops.push_str(&format!("q {c}0 0 {w:.2} {h:.2} re f Q\n"));
    }
    if let Some(c) = border {
        ops.push_str(&format!("q {c}1 w 0.5 0.5 {:.2} {:.2} re S Q\n", w - 1.0, h - 1.0));
    }
    ops.push_str(&format!("/Tx BMC\nq 1 1 {:.2} {:.2} re W n\nBT {color} /Helv {size:.2} Tf\n", (w - 2.0).max(0.0), (h - 2.0).max(0.0)));
    let (mut pen_x, mut pen_y) = (0.0, 0.0);
    let mut show = |x: f64, y: f64, bytes: &[u8]| {
        ops.push_str(&format!("{:.2} {:.2} Td {} Tj\n", x - pen_x, y - pen_y, hex_string(bytes)));
        (pen_x, pen_y) = (x, y);
    };
    for line in &lines {
        let bytes = win_ansi(line.trim_end())?;
        match max.filter(|_| field.flags & COMB != 0 && !multiline) {
            Some(cells) => {
                let cell = w / cells as f64;
                for (i, b) in bytes.iter().enumerate() {
                    show(i as f64 * cell + (cell - helvetica_width(&[*b], size)) / 2.0, y, &[*b]);
                }
            }
            None => {
                let slack = w - helvetica_width(&bytes, size);
                show(match align { 1 => slack / 2.0, 2 => slack - 2.0, _ => 2.0 }, y, &bytes);
            }
        }
        y -= size * 1.15;
    }
    ops.push_str("ET\nQ\nEMC\n");
    // ponytail: always Helvetica; reuse the form's own font from /DR if exact styling matters.
    let font = builtin_font(doc, "Helvetica");
    let form = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "Helv" => font } },
        },
        ops.into_bytes(),
    ));
    doc.get_dictionary_mut(widget).map_err(failed)?.set("AP", dictionary! { "N" => form });
    Ok(())
}

pub struct PdfFlattenTool;

impl Tool for PdfFlattenTool {
    fn metadata(&self) -> ToolMetadata {
        meta("pdf-flatten", "Flatten PDF", "Turn form fields, and optionally comments and stamps, into permanent page content that can no longer be edited as fields.", &["pdf", "flatten", "form", "fields", "annotations", "comments", "lock"], &[])
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema { inputs: vec![pdf_field("PDF to flatten"), choice("scope", "Flatten", "Form fields only, or comments and stamps too", &["forms", "everything"])], outputs: pdf_out("Flattened PDF") }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (file, mut doc) = first_pdf(&input)?;
        let forms_only = match input.param("scope").unwrap_or("forms") {
            "forms" => true,
            "everything" => false,
            other => return Err(err(format!("unsupported scope `{other}`"))),
        };
        // Some files store values without drawing them; create those appearances first.
        for field in collect_fields(&doc) {
            let value = field.value(&doc);
            if matches!(field.kind_name(), "text" | "choice") && !value.is_empty() && field.flags & PASSWORD == 0 {
                let max = lookup(&doc, &field.attrs, b"MaxLen").and_then(|m| m.as_i64().ok()).filter(|m| *m > 0);
                let shown = field.options(&doc).into_iter().find(|(v, _)| *v == value).map(|(_, l)| l).unwrap_or(value);
                for widget in &field.widgets {
                    if !doc.get_dictionary(*widget).is_ok_and(|d| d.has(b"AP")) {
                        draw_text_widget(&mut doc, &field, *widget, &shown, max)?;
                    }
                }
            }
        }
        let pages = localise_pages(&mut doc)?;
        let count = flatten_annotations(&mut doc, &pages, forms_only)?;
        if count == 0 {
            return Err(err("there is nothing to flatten in this PDF"));
        }
        doc.catalog_mut().map_err(failed)?.remove(b"AcroForm");
        Ok(ToolOutput::text_only(format!("Flattened {count} item(s)")).with_meta("flattened", count.to_string()).with_file(finish(doc, file, "flattened")?))
    }
}

/// Draws annotation appearances into the page and removes the annotations. Links are kept.
/// Returns how many were removed. Pages must already be localised.
pub fn flatten_annotations(doc: &mut Document, pages: &[ObjectId], forms_only: bool) -> Result<usize, ToolError> {
    let mut count = 0;
    for &page in pages {
        let page_dict_ref = doc.get_dictionary(page).map_err(failed)?;
        let annots = lookup(doc, page_dict_ref, b"Annots").and_then(|a| a.as_array().ok()).cloned().unwrap_or_default();
        let (mut keep, mut draws) = (Vec::new(), Vec::new());
        for annot in annots {
            let Ok(dict) = resolve(doc, &annot).as_dict() else { continue };
            let subtype = lookup(doc, dict, b"Subtype").and_then(|s| s.as_name().ok()).unwrap_or_default();
            if subtype == b"Link" || (forms_only && subtype != b"Widget") {
                keep.push(annot);
                continue;
            }
            count += 1;
            let flags = lookup(doc, dict, b"F").and_then(|f| f.as_i64().ok()).unwrap_or(0);
            // Hidden (2) and NoView (32) annotations are not visible, so nothing is drawn.
            if flags & (2 | 32) != 0 || subtype == b"Popup" {
                continue;
            }
            if let Some(draw) = appearance(doc, dict) {
                draws.push(draw);
            }
        }
        if keep.is_empty() {
            page_dict(doc, page)?.remove(b"Annots");
        } else {
            page_dict(doc, page)?.set("Annots", keep);
        }
        let mut ops = String::new();
        for (form, matrix) in draws {
            if let Ok(stream) = doc.get_object_mut(form).and_then(Object::as_stream_mut) {
                stream.dict.set("Type", "XObject");
                stream.dict.set("Subtype", "Form");
            }
            let name = add_resource(doc, page, "XObject", form)?;
            ops.push_str(&format!("q {}/{name} Do Q\n", matrix_ops(&matrix)));
        }
        if !ops.is_empty() {
            draw_over(doc, page, ops)?;
        }
    }
    Ok(count)
}

/// The appearance stream to draw and the matrix that fits it to the annotation rectangle
/// (ISO 32000-1, 12.5.5, algorithm 8.1).
fn appearance(doc: &Document, annot: &Dictionary) -> Option<(ObjectId, Matrix)> {
    let ap = lookup(doc, annot, b"AP")?.as_dict().ok()?;
    let mut normal = ap.get(b"N").ok()?;
    if let Ok(states) = resolve(doc, normal).as_dict() {
        normal = states.get(lookup(doc, annot, b"AS")?.as_name().ok()?).ok()?;
    }
    let id = normal.as_reference().ok()?;
    let form = doc.get_object(id).ok()?.as_stream().ok()?;
    let rect = Rect::from_slice(&numbers(doc, annot.get(b"Rect").ok()?))?;
    let bbox = Rect::from_slice(&numbers(doc, form.dict.get(b"BBox").ok()?))?;
    let matrix = form.dict.get(b"Matrix").ok().and_then(|m| Matrix::try_from(numbers(doc, m)).ok()).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let corners = [(bbox.x0, bbox.y0), (bbox.x1, bbox.y0), (bbox.x0, bbox.y1), (bbox.x1, bbox.y1)].map(|(x, y)| apply(&matrix, x, y));
    let low = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::INFINITY, f64::min);
    let high = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    let (x0, y0, x1, y1) = (low(|c| c.0), low(|c| c.1), high(|c| c.0), high(|c| c.1));
    if x1 - x0 <= 0.0 || y1 - y0 <= 0.0 {
        return None;
    }
    let (sx, sy) = (rect.width() / (x1 - x0), rect.height() / (y1 - y0));
    Some((id, [sx, 0.0, 0.0, sy, rect.x0 - x0 * sx, rect.y0 - y0 * sy]))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::tool::FilePayload;
    use crate::tools::pdf_util::testing::*;

    /// A one-page form with a text field, a checkbox, a dropdown, and a radio pair.
    pub fn form() -> FilePayload {
        let mut doc = load(&sample(1)).unwrap();
        let page = doc.page_iter().next().unwrap();
        let blank = doc.add_object(Stream::new(dictionary! { "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()] }, vec![]));
        let mark = doc.add_object(Stream::new(dictionary! { "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()] }, b"0 0 20 20 re f".to_vec()));
        let rect = |y: i64, w: i64| vec![72.into(), y.into(), (72 + w).into(), (y + 20).into()];
        let text = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("Name"), "MaxLen" => 20,
            "Rect" => rect(600, 200), "DA" => Object::string_literal("/Helv 0 Tf 0 0 1 rg"),
        });
        let check = |on: &str| dictionary! { "N" => dictionary! { on => mark, "Off" => blank } };
        let tick = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("Agree"), "Rect" => rect(560, 20), "AS" => "Off", "AP" => check("Yes"),
        });
        let pick = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Ch", "Ff" => 1 << 17, "T" => Object::string_literal("Size"), "Rect" => rect(520, 100),
            "Opt" => vec![Object::Array(vec![Object::string_literal("s"), Object::string_literal("Small")]), Object::string_literal("L")],
        });
        let group = doc.new_object_id();
        let radios: Vec<ObjectId> = ["A", "B"]
            .iter()
            .zip([480, 440])
            .map(|(on, y)| doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => group, "Rect" => rect(y, 20), "AS" => "Off", "AP" => check(on) }))
            .collect();
        doc.set_object(group, dictionary! { "FT" => "Btn", "Ff" => RADIO, "T" => Object::string_literal("Plan"), "Kids" => radios.iter().map(|r| Object::Reference(*r)).collect::<Vec<_>>() });
        let widgets: Vec<Object> = [text, tick, pick].iter().chain(&radios).map(|r| Object::Reference(*r)).collect();
        doc.get_dictionary_mut(page).unwrap().set("Annots", widgets);
        let fields: Vec<Object> = [text, tick, pick, group].map(Object::Reference).to_vec();
        doc.catalog_mut().unwrap().set("AcroForm", dictionary! { "Fields" => fields });
        to_file(doc)
    }

    #[test]
    fn lists_then_fills_every_field_type() {
        let listing = run(&PdfFillTool, vec![form()], &[]).unwrap().text.unwrap();
        let listing: Value = serde_json::from_str(&listing).unwrap();
        assert_eq!(listing[2]["options"], json!(["s", "L"]));
        assert_eq!(listing[3]["options"], json!(["A", "B"]));
        let out = run(&PdfFillTool, vec![form()], &[("data", r#"{"Name":"Zoë","Agree":true,"Size":"Small","Plan":"B"}"#)]).unwrap();
        let doc = load(&out.files[0]).unwrap();
        let values: Vec<String> = collect_fields(&doc).iter().map(|f| f.value(&doc)).collect();
        assert_eq!(values, ["Zoë", "Yes", "s", "B"]);
    }

    #[test]
    fn rejects_bad_values() {
        for data in ["{", "[]", "{}", r#"{"Nope":"x"}"#, r#"{"Size":"XL"}"#, r#"{"Plan":"C"}"#, r#"{"Name":"123456789012345678901"}"#, r#"{"Name":"漢"}"#, r#"{"Name":[1]}"#] {
            assert!(run(&PdfFillTool, vec![form()], &[("data", data)]).is_err(), "{data}");
        }
        assert!(run(&PdfFillTool, vec![sample(1)], &[]).is_err());
    }

    #[test]
    fn flatten_makes_values_page_text() {
        let filled = run(&PdfFillTool, vec![form()], &[("data", r#"{"Name":"Ferris","Size":"s"}"#)]).unwrap().files;
        assert!(!page_texts(&filled[0])[0].contains("Ferris"));
        let flat = run(&PdfFlattenTool, filled, &[]).unwrap().files;
        let text = &page_texts(&flat[0])[0];
        assert!(text.contains("Ferris") && text.contains("Small"), "{text}");
        assert!(collect_fields(&load(&flat[0]).unwrap()).is_empty());
        assert!(run(&PdfFlattenTool, flat, &[]).is_err());
    }
}
