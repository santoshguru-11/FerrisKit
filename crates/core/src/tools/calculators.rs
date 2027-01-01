use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolCategory, ToolError, ToolInput, ToolMetadata, ToolOutput,
    ToolSchema,
};

pub struct UnitConvertTool;

impl Tool for UnitConvertTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "unit-convert",
            name: "Unit Converter",
            category: ToolCategory::Calculators,
            description: "Convert across Length, Mass, Temperature, Data Storage (B/KB/MB/GB/TB), Speed, Time, Area, and Volume units.",
            keywords: &["unit", "convert", "length", "temperature", "bytes", "mb", "gb", "kg", "miles", "area", "volume", "acres", "litres"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "1024",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("category", "Measurement Group", "Choose unit family", FieldKind::Select { options: vec!["data".into(), "length".into(), "mass".into(), "temperature".into(), "speed".into(), "time".into(), "area".into(), "volume".into()] }, false, Some("data")),
                FieldSpec::new("from", "From Unit", "e.g. mb, gb, km, mi, kg, lb, c, f, k, mps, kmh, mph, sec, min, hr. Area: m2, km2, ha, acre, ft2. Volume: ml, l, m3, tsp, cup, gal", FieldKind::Text, false, Some("mb")),
            ],
            outputs: vec![FieldSpec::new("text", "Converted Table", "All equivalent values in this unit family", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let val: f64 = input.text.as_deref().unwrap_or("1").trim().parse().map_err(|_| ToolError::InvalidInput("enter a valid numeric value".into()))?;
        let cat = input.param("category").unwrap_or("data").to_ascii_lowercase();
        let from = input.param("from").unwrap_or("mb").trim().to_ascii_lowercase();

        let out = match cat.as_str() {
            "data" => {
                let bytes = match from.as_str() {
                    "b" | "byte" | "bytes" => val,
                    "kb" | "kib" => val * 1024.0,
                    "mb" | "mib" => val * 1024.0_f64.powi(2),
                    "gb" | "gib" => val * 1024.0_f64.powi(3),
                    "tb" | "tib" => val * 1024.0_f64.powi(4),
                    _ => val * 1024.0_f64.powi(2),
                };
                format!(
                    "Bytes (B)   : {:.0}\nKiB (1024)  : {:.4}\nMiB         : {:.4}\nGiB         : {:.6}\nTiB         : {:.8}\nBits        : {:.0}",
                    bytes, bytes / 1024.0, bytes / 1024.0_f64.powi(2), bytes / 1024.0_f64.powi(3), bytes / 1024.0_f64.powi(4), bytes * 8.0
                )
            }
            "length" => {
                let meters = match from.as_str() {
                    "mm" => val / 1000.0,
                    "cm" => val / 100.0,
                    "m" => val,
                    "km" => val * 1000.0,
                    "in" => val * 0.0254,
                    "ft" => val * 0.3048,
                    "mi" => val * 1609.344,
                    _ => val,
                };
                format!(
                    "Millimeters : {:.2}\nCentimeters : {:.4}\nMeters      : {:.4}\nKilometers  : {:.6}\nInches      : {:.4}\nFeet        : {:.4}\nMiles       : {:.6}",
                    meters * 1000.0, meters * 100.0, meters, meters / 1000.0, meters / 0.0254, meters / 0.3048, meters / 1609.344
                )
            }
            "mass" => {
                let kg = match from.as_str() {
                    "mg" => val / 1_000_000.0,
                    "g" => val / 1000.0,
                    "kg" => val,
                    "lb" | "lbs" => val * 0.45359237,
                    "oz" => val * 0.028349523125,
                    _ => val,
                };
                format!(
                    "Grams     : {:.2}\nKilograms : {:.4}\nPounds    : {:.4}\nOunces    : {:.4}",
                    kg * 1000.0, kg, kg / 0.45359237, kg / 0.028349523125
                )
            }
            "temperature" => {
                let c = match from.as_str() {
                    "f" | "fahrenheit" => (val - 32.0) * 5.0 / 9.0,
                    "k" | "kelvin" => val - 273.15,
                    _ => val,
                };
                format!(
                    "Celsius (°C)    : {:.2}\nFahrenheit (°F) : {:.2}\nKelvin (K)      : {:.2}",
                    c, c * 9.0 / 5.0 + 32.0, c + 273.15
                )
            }
            "speed" => {
                let mps = match from.as_str() {
                    "kmh" | "kph" => val / 3.6,
                    "mph" => val * 0.44704,
                    "kt" | "knots" => val * 0.514444,
                    _ => val,
                };
                format!(
                    "m/s   : {:.4}\nkm/h  : {:.4}\nmph   : {:.4}\nknots : {:.4}",
                    mps, mps * 3.6, mps / 0.44704, mps / 0.514444
                )
            }
            "time" => {
                let secs = match from.as_str() {
                    "ms" => val / 1000.0,
                    "s" | "sec" => val,
                    "m" | "min" => val * 60.0,
                    "h" | "hr" => val * 3600.0,
                    "d" | "day" => val * 86400.0,
                    _ => val,
                };
                format!(
                    "Milliseconds : {:.0}\nSeconds      : {:.4}\nMinutes      : {:.4}\nHours        : {:.4}\nDays         : {:.6}",
                    secs * 1000.0, secs, secs / 60.0, secs / 3600.0, secs / 86400.0
                )
            }
            "area" => convert_by_factor(val, &from, AREA)?,
            "volume" => convert_by_factor(val, &from, VOLUME)?,
            other => return Err(ToolError::UnsupportedFormat(format!("unsupported unit category `{other}`"))),
        };
        Ok(ToolOutput::text_only(out).with_meta("category", cat))
    }
}

/// Label, accepted names, and size in the base unit (square metres or litres).
type Units = &'static [(&'static str, &'static [&'static str], f64)];

const AREA: Units = &[
    ("Square centimetres", &["cm2", "sqcm"], 0.0001),
    ("Square metres", &["m2", "sqm"], 1.0),
    ("Hectares", &["ha", "hectare", "hectares"], 10_000.0),
    ("Square kilometres", &["km2", "sqkm"], 1_000_000.0),
    ("Square inches", &["in2", "sqin"], 0.00064516),
    ("Square feet", &["ft2", "sqft"], 0.09290304),
    ("Square yards", &["yd2", "sqyd"], 0.83612736),
    ("Acres", &["ac", "acre", "acres"], 4046.8564224),
    ("Square miles", &["mi2", "sqmi"], 2_589_988.110336),
];

const VOLUME: Units = &[
    ("Millilitres", &["ml", "cc", "cm3"], 0.001),
    ("Litres", &["l", "litre", "liter", "litres", "liters"], 1.0),
    ("Cubic metres", &["m3"], 1000.0),
    ("Teaspoons (US)", &["tsp"], 0.00492892159375),
    ("Tablespoons (US)", &["tbsp"], 0.01478676478125),
    ("Fluid ounces (US)", &["floz", "fl-oz"], 0.0295735295625),
    ("Cups (US)", &["cup", "cups"], 0.2365882365),
    ("Pints (US)", &["pt", "pint"], 0.473176473),
    ("Quarts (US)", &["qt", "quart"], 0.946352946),
    ("Gallons (US)", &["gal", "gallon", "gallons"], 3.785411784),
    ("Gallons (UK)", &["ukgal", "impgal"], 4.54609),
    ("Cubic feet", &["ft3"], 28.316846592),
];

fn convert_by_factor(value: f64, from: &str, units: Units) -> Result<String, ToolError> {
    if !value.is_finite() {
        return Err(ToolError::InvalidInput("enter a valid numeric value".into()));
    }
    let names = || units.iter().map(|u| u.1[0]).collect::<Vec<_>>().join(", ");
    let unit = units.iter().find(|u| u.1.contains(&from)).ok_or_else(|| ToolError::InvalidInput(format!("unknown unit `{from}`; use one of {}", names())))?;
    let rows: Vec<(&str, String)> = units.iter().map(|u| (u.0, super::util::plain(value * unit.2 / u.2))).collect();
    Ok(super::util::report(&rows))
}

pub struct TimestampConvertTool;

impl Tool for TimestampConvertTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "timestamp-convert",
            name: "Unix Timestamp ↔ ISO-8601",
            category: ToolCategory::Calculators,
            description: "Convert Unix epoch seconds/milliseconds to ISO-8601 UTC dates and back using exact Gregorian calendar math.",
            keywords: &["timestamp", "unix", "epoch", "date", "utc", "iso8601", "time"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "1735689600",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("text", "Unix Epoch or ISO-8601 UTC", "Enter seconds (`1735689600`), ms, or `2025-01-01T00:00:00Z`", FieldKind::Text, true, Some("1735689600"))],
            outputs: vec![FieldSpec::new("text", "Converted Timestamps", "UTC ISO-8601, epoch seconds, and epoch ms", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("enter a Unix timestamp or ISO-8601 UTC string".into()));
        }
        let secs: i64 = if let Ok(n) = raw.parse::<i64>() {
            if n.abs() >= 100_000_000_000 { n / 1000 } else { n }
        } else {
            parse_iso8601_utc(raw)?
        };
        let (y, m, d, hh, mm, ss) = unix_to_utc(secs);
        let iso = format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z");
        let out = format!(
            "ISO-8601 UTC   : {iso}\nDate (UTC)     : {y:04}-{m:02}-{d:02}\nTime (UTC)     : {hh:02}:{mm:02}:{ss:02}\nEpoch Seconds  : {secs}\nEpoch Millis   : {}",
            secs * 1000
        );
        Ok(ToolOutput::text_only(out).with_meta("iso8601", iso).with_meta("epoch", secs.to_string()))
    }
}

/// Howard Hinnant's exact civil-from-days algorithm (zero external dependencies, works identically on wasm32).
fn unix_to_utc(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

fn parse_iso8601_utc(s: &str) -> Result<i64, ToolError> {
    let cleaned = s.trim().trim_end_matches('Z');
    let (date_s, time_s) = cleaned.split_once('T').or_else(|| cleaned.split_once(' ')).unwrap_or((cleaned, "00:00:00"));
    let d: Vec<&str> = date_s.split('-').collect();
    let t: Vec<&str> = time_s.split(':').collect();
    if d.len() != 3 || t.len() < 2 {
        return Err(ToolError::ParseError { message: "expected YYYY-MM-DD[THH:MM:SSZ]".into(), line: None, column: None });
    }
    let year: i64 = d[0].parse().map_err(|_| ToolError::InvalidInput("invalid year".into()))?;
    let month: i64 = d[1].parse().map_err(|_| ToolError::InvalidInput("invalid month".into()))?;
    let day: i64 = d[2].parse().map_err(|_| ToolError::InvalidInput("invalid day".into()))?;
    let hh: i64 = t[0].parse().map_err(|_| ToolError::InvalidInput("invalid hour".into()))?;
    let mm: i64 = t[1].parse().map_err(|_| ToolError::InvalidInput("invalid minute".into()))?;
    let ss: i64 = t.get(2).unwrap_or(&"0").split('.').next().unwrap_or("0").parse().map_err(|_| ToolError::InvalidInput("invalid second".into()))?;
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    Ok(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

pub struct NumberBaseTool;

impl Tool for NumberBaseTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "number-base",
            name: "Number Base Converter",
            category: ToolCategory::Calculators,
            description: "Convert integers across Binary (base 2), Octal (base 8), Decimal (base 10), and Hexadecimal (base 16).",
            keywords: &["base", "binary", "octal", "decimal", "hex", "radix", "bits"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "255",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![FieldSpec::new("radix", "Input Base", "2, 8, 10, or 16", FieldKind::Select { options: vec!["10".into(), "16".into(), "2".into(), "8".into()] }, false, Some("10"))],
            outputs: vec![FieldSpec::new("text", "Converted Bases", "All 4 radix representations", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default().trim().replace('_', "");
        if raw.is_empty() {
            return Err(ToolError::InvalidInput("enter an integer to convert".into()));
        }
        let radix = input.param_usize("radix", 10)? as u32;
        let cleaned = raw.trim_start_matches("0x").trim_start_matches("0X").trim_start_matches("0b").trim_start_matches("0o");
        let n = u128::from_str_radix(cleaned, radix).map_err(|_| ToolError::ParseError { message: format!("`{raw}` is not a valid base-{radix} integer"), line: None, column: None })?;
        let out = format!("Decimal (10) : {n}\nHex     (16) : 0x{n:X}\nBinary  (2)  : 0b{n:b}\nOctal   (8)  : 0o{n:o}");
        Ok(ToolOutput::text_only(out).with_meta("decimal", n.to_string()).with_meta("hex", format!("0x{n:X}")))
    }
}

pub struct PercentageCalcTool;

impl Tool for PercentageCalcTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "percentage-calc",
            name: "Percentage & Ratio Calculator",
            category: ToolCategory::Calculators,
            description: "Calculate X% of Y, percentage change/growth between two numbers, and simplified aspect ratios.",
            keywords: &["percentage", "percent", "ratio", "growth", "change", "math"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("a", "Value A (or %)", "First value", FieldKind::Number, true, Some("120")),
                FieldSpec::new("b", "Value B (or Base)", "Second value", FieldKind::Number, true, Some("150")),
            ],
            outputs: vec![FieldSpec::new("text", "Calculations", "Percentage & growth summary", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let a = input.param_f64("a", 120.0)?;
        let b = input.param_f64("b", 150.0)?;
        let pct_of = (a / 100.0) * b;
        let a_is_pct_of_b = if b != 0.0 { (a / b) * 100.0 } else { 0.0 };
        let change = if a != 0.0 { ((b - a) / a) * 100.0 } else { 0.0 };
        let out = format!(
            "{a}% of {b}          : {pct_of:.4}\n{a} is what % of {b} : {a_is_pct_of_b:.2}%\nChange ({a} -> {b})  : {:+.2}% (delta {:+.4})",
            change,
            b - a
        );
        Ok(ToolOutput::text_only(out).with_meta("change_pct", format!("{change:+.2}%")))
    }
}

pub struct MathStatsTool;

impl Tool for MathStatsTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "math-stats",
            name: "Descriptive Statistics",
            category: ToolCategory::Calculators,
            description: "Compute count, sum, mean, median, min, max, variance, standard deviation, and P90/P95 percentiles on number lists.",
            keywords: &["stats", "statistics", "mean", "median", "stddev", "percentile", "p95"],
            aliases: &[],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "12, 15, 18, 22, 22, 25, 31, 45, 58, 92",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![],
            outputs: vec![FieldSpec::new("text", "Statistics Summary", "Computed statistical measures", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let raw = input.text.as_deref().unwrap_or_default();
        let mut nums: Vec<f64> = raw
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<f64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ToolError::ParseError { message: "input must contain only numbers separated by spaces, commas, or newlines".into(), line: None, column: None })?;
        if nums.is_empty() {
            return Err(ToolError::InvalidInput("provide at least one number".into()));
        }
        nums.sort_by(|a, b| a.total_cmp(b));
        let n = nums.len() as f64;
        let sum: f64 = nums.iter().sum();
        let mean = sum / n;
        let median = if nums.len() % 2 == 1 {
            nums[nums.len() / 2]
        } else {
            (nums[nums.len() / 2 - 1] + nums[nums.len() / 2]) / 2.0
        };
        let variance = nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let stddev = variance.sqrt();
        let p90 = nums[((0.90 * (nums.len() - 1) as f64).round() as usize).min(nums.len() - 1)];
        let p95 = nums[((0.95 * (nums.len() - 1) as f64).round() as usize).min(nums.len() - 1)];

        let out = format!(
            "Count    : {}\nSum      : {sum:.4}\nMean     : {mean:.4}\nMedian   : {median:.4}\nMin      : {:.4}\nMax      : {:.4}\nVariance : {variance:.4}\nStd Dev  : {stddev:.4}\nP90      : {p90:.4}\nP95      : {p95:.4}",
            nums.len(), nums[0], nums[nums.len() - 1]
        );
        Ok(ToolOutput::text_only(out).with_meta("count", nums.len().to_string()).with_meta("mean", format!("{mean:.4}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculator_tools_accuracy() {
        let u = UnitConvertTool.execute(ToolInput::from_text("100").with_param("category", "temperature").with_param("from", "c")).unwrap();
        assert!(u.text.unwrap().contains("212.00"));

        let ts = TimestampConvertTool.execute(ToolInput::from_text("1735689600")).unwrap();
        assert_eq!(ts.metadata.get("iso8601").map(String::as_str), Some("2025-01-01T00:00:00Z"));
        let back = TimestampConvertTool.execute(ToolInput::from_text("2025-01-01T00:00:00Z")).unwrap();
        assert_eq!(back.metadata.get("epoch").map(String::as_str), Some("1735689600"));

        let nb = NumberBaseTool.execute(ToolInput::from_text("255").with_param("radix", "10")).unwrap();
        assert_eq!(nb.metadata.get("hex").map(String::as_str), Some("0xFF"));

        let st = MathStatsTool.execute(ToolInput::from_text("10, 20, 30")).unwrap();
        assert_eq!(st.metadata.get("mean").map(String::as_str), Some("20.0000"));
    }
}
