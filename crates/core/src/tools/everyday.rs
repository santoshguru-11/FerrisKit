//! Advertising, pay, household, and everyday calculators.
use super::calc_ext::{days_between, parse_date, plural, shuffle};
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};
use std::collections::BTreeMap;

const MAX: f64 = 1e12;

/// Reads a plain number such as `1,299.50` or `$40`, from 0 to a trillion.
fn figure(raw: &str) -> Result<f64, ToolError> {
    let clean: String = raw.trim().trim_start_matches(['$', '€', '£', '₹', '¥']).chars().filter(|c| !matches!(c, ',' | ' ' | '_')).collect();
    clean.parse().ok().filter(|n: &f64| (0.0..=MAX).contains(n)).ok_or_else(|| err(format!("`{}` is not a number from 0 to a trillion", raw.trim())))
}

/// Comma-separated rows, skipping blank lines. Quotes protect commas inside a value.
fn rows(text: &str) -> Result<Vec<Vec<String>>, ToolError> {
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).trim(csv::Trim::All).from_reader(text.as_bytes());
    let all: Vec<Vec<String>> = reader.records().map(|r| r.map(|r| r.iter().map(String::from).collect())).collect::<Result<_, _>>().map_err(|e| err(format!("cannot read the list: {e}")))?;
    let all: Vec<Vec<String>> = all.into_iter().filter(|r| r.iter().any(|c| !c.is_empty())).collect();
    if all.is_empty() { Err(err("the list is empty")) } else { Ok(all) }
}

fn rounded(value: f64, decimals: i32) -> String {
    let k = 10f64.powi(decimals);
    plain((value * k).round() / k)
}

tool! {
    AdMetricsTool, Business, "ad-metrics", "Ad Metrics Calculator",
    "Work out CPM, CPC, click-through rate, conversion rate, cost per conversion, and return on ad spend from the campaign figures you have.",
    keywords: ["cpm", "cpc", "ctr", "roas", "cpa", "conversion rate", "advertising", "marketing"],
    aliases: [
        ("cpm-calc", "Cost per thousand impressions and related ad figures", []),
        ("cpc-calc", "Cost per click and related ad figures", []),
        ("ctr-calc", "Click-through rate and related ad figures", []),
        ("roas-calc", "Return on ad spend and related ad figures", []),
        ("conversion-rate", "Conversion rate and related ad figures", []),
    ],
    sample: "spend: 500\nimpressions: 100000\nclicks: 2000\nconversions: 50\nrevenue: 2000",
    inputs: [],
    output: MultilineText "Metrics",
    run: ad_metrics,
}

fn ad_metrics(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut given: BTreeMap<&str, f64> = BTreeMap::new();
    for line in text(input)?.lines().filter(|l| !l.trim().is_empty()) {
        let (name, value) = line.split_once([':', '=']).ok_or_else(|| err(format!("write `{}` as a name and a number, such as `clicks: 2000`", line.trim())))?;
        let key = match name.trim().to_lowercase().as_str() {
            "spend" | "cost" | "budget" => "spend",
            "impressions" | "views" => "impressions",
            "clicks" => "clicks",
            "conversions" | "sales" | "orders" => "conversions",
            "revenue" | "income" => "revenue",
            other => return Err(err(format!("unknown figure `{other}`; use spend, impressions, clicks, conversions, or revenue"))),
        };
        if given.insert(key, figure(value)?).is_some() {
            return Err(err(format!("`{key}` is given twice")));
        }
    }
    let over = |a: &str, b: &str| Some(given.get(a)? / given.get(b).filter(|v| **v > 0.0)?);
    let mut out: Vec<(&str, String)> = Vec::new();
    let mut add = |label, value: Option<String>| if let Some(v) = value { out.push((label, v)) };
    add("CPM (per 1,000 views)", over("spend", "impressions").map(|v| money(v * 1000.0)));
    add("CPC (per click)", over("spend", "clicks").map(money));
    add("CTR (click-through rate)", over("clicks", "impressions").map(|v| format!("{}%", rounded(v * 100.0, 2))));
    add("Conversion rate", over("conversions", "clicks").map(|v| format!("{}%", rounded(v * 100.0, 2))));
    add("Cost per conversion", over("spend", "conversions").map(money));
    add("Revenue per conversion", over("revenue", "conversions").map(money));
    add("ROAS (revenue / spend)", over("revenue", "spend").map(|v| format!("{}x", rounded(v, 2))));
    add("Profit after ad spend", given.get("revenue").zip(given.get("spend")).map(|(r, s)| money(r - s)));
    if out.is_empty() {
        return Err(err("give at least two figures above zero, such as spend and clicks"));
    }
    Ok(ToolOutput::text_only(report(&out)))
}

tool! {
    CommissionCalcTool, Business, "commission-calc", "Sales Commission Calculator",
    "Work out commission at one rate, or with higher rates for the part of sales above each threshold, plus base pay.",
    keywords: ["commission", "sales", "tiered", "bonus", "pay"],
    aliases: [],
    sample: "",
    inputs: [
        number("sales", "Sales", "Total sales for the period", Some("60000")),
        text_field("rates", "Rates", "One rate such as `5`, or `threshold: rate` pairs. `0: 5, 50000: 8` pays 8% only on sales above 50,000", Some("0: 5, 50000: 8")),
        number("base", "Base Pay", "Added to the commission", Some("0")),
    ],
    output: MultilineText "Commission",
    run: commission_calc,
}

fn commission_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (sales, base) = (num(input, "sales", 60_000.0, 0.0, MAX)?, num(input, "base", 0.0, 0.0, MAX)?);
    let mut tiers = Vec::new();
    for part in pick(input, "rates", "0: 5, 50000: 8").split(',').filter(|p| !p.trim().is_empty()) {
        let (from, rate) = part.split_once(':').unwrap_or(("0", part));
        let rate = figure(rate.trim().trim_end_matches('%'))?;
        if rate > 100.0 {
            return Err(err("a commission rate cannot be above 100%"));
        }
        tiers.push((figure(from)?, rate));
    }
    tiers.sort_by(|a, b| a.0.total_cmp(&b.0));
    if tiers.is_empty() || tiers.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(err("give one rate, or a different threshold for each rate"));
    }
    let (mut total, mut out) = (0.0, Vec::new());
    for (i, (from, rate)) in tiers.iter().enumerate() {
        let part = sales.min(tiers.get(i + 1).map_or(f64::INFINITY, |t| t.0)) - from;
        if part > 0.0 {
            total += part * rate / 100.0;
            out.push(format!("{} at {}% = {}", money(part), plain(*rate), money(part * rate / 100.0)));
        }
    }
    let share = if sales > 0.0 { total / sales * 100.0 } else { 0.0 };
    let summary = [("Commission", money(total)), ("Average rate", format!("{}%", rounded(share, 2))), ("With base pay", money(total + base))];
    out.extend([String::new(), report(&summary)]);
    Ok(ToolOutput::text_only(out.join("\n").trim_start().to_string()).with_meta("commission", money(total)))
}

tool! {
    FreelanceRateTool, Business, "freelance-rate", "Freelance Rate Calculator",
    "Find the hourly and daily rate that covers your target income, business costs, tax, and unpaid time.",
    keywords: ["freelance", "hourly rate", "day rate", "contractor", "billable"],
    aliases: [],
    sample: "",
    inputs: [
        number("income", "Income After Tax", "What you want to keep each year", Some("60000")),
        number("expenses", "Business Costs", "Software, equipment, and insurance per year", Some("6000")),
        number("tax", "Tax Rate (%)", "Average rate on your profit, 0 to 90", Some("25")),
        number("weeks_off", "Weeks Off", "Holidays and sick days, 0 to 51", Some("6")),
        number("hours", "Billable Hours a Week", "Hours you can charge for, usually fewer than you work", Some("25")),
    ],
    output: MultilineText "Rate",
    run: freelance_rate,
}

fn freelance_rate(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (income, costs) = (num(input, "income", 60_000.0, 0.0, MAX)?, num(input, "expenses", 6000.0, 0.0, MAX)?);
    let tax = num(input, "tax", 25.0, 0.0, 90.0)?;
    let weeks = 52.0 - num(input, "weeks_off", 6.0, 0.0, 51.0)?;
    let hours = num(input, "hours", 25.0, 0.5, 168.0)? * weeks;
    let revenue = income / (1.0 - tax / 100.0) + costs;
    let rate = revenue / hours;
    let rows = [
        ("Hourly rate", money(rate)),
        ("Day rate (8 hours)", money(rate * 8.0)),
        ("Revenue needed", format!("{} a year, {} a month", money(revenue), money(revenue / 12.0))),
        ("Tax set aside", money(income / (1.0 - tax / 100.0) - income)),
        ("Billable hours", format!("{} a year", group(&format!("{hours:.0}")))),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("hourly", money(rate)))
}

tool! {
    TimesheetTool, Business, "timesheet", "Timesheet & Invoice Hours",
    "Add up hours from start and end times, take off breaks, and price the total. Shifts past midnight work too.",
    keywords: ["timesheet", "hours", "time card", "work", "invoice", "billing"],
    aliases: [("invoice-hours", "Price the hours you worked", [])],
    sample: "Monday, 09:00-17:30, 30\nTuesday, 09:15-12:45\nNight shift, 22:00-06:00, 45",
    inputs: [number("rate", "Hourly Rate", "0 shows hours only", Some("40"))],
    output: MultilineText "Hours",
    run: timesheet,
}

fn timesheet(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let rate = num(input, "rate", 0.0, 0.0, 1e6)?;
    let clock = |raw: &str| -> Option<i64> {
        let (h, m) = raw.trim().split_once(':')?;
        let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
        (h == 24 && m == 0 || (0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
    };
    let (mut total, mut out) = (0, Vec::new());
    for row in rows(text(input)?)? {
        let bad = || err(format!("cannot read `{}`; write `Monday, 09:00-17:30, 30`, where 30 is the break in minutes", row.join(", ")));
        let at = row.iter().position(|c| c.replace(['–', '—'], "-").split_once('-').is_some_and(|(a, b)| clock(a).is_some() && clock(b).is_some())).ok_or_else(bad)?;
        let span = row[at].replace(['–', '—'], "-");
        let (start, end) = span.split_once('-').and_then(|(a, b)| clock(a).zip(clock(b))).ok_or_else(bad)?;
        let rest: i64 = match &row[at + 1..] {
            [] => 0,
            [b] if b.is_empty() => 0,
            [b] => b.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ').parse().ok().filter(|b| *b >= 0).ok_or_else(bad)?,
            _ => return Err(bad()),
        };
        let worked = if end > start { end - start } else { end + 1440 - start } - rest;
        if start == end || worked < 0 {
            return Err(err(format!("`{}` has no time left to count", row.join(", "))));
        }
        total += worked;
        let label = if at == 0 { format!("Entry {}", out.len() + 1) } else { row[..at].join(", ") };
        out.push((label, format!("{}h {:02}m", worked / 60, worked % 60)));
    }
    let hours = total as f64 / 60.0;
    out.push(("Total".into(), format!("{}h {:02}m ({} hours)", total / 60, total % 60, rounded(hours, 2))));
    if rate > 0.0 {
        out.push(("Amount".into(), money(hours * rate)));
    }
    let lines: Vec<(&str, String)> = out.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    Ok(ToolOutput::text_only(report(&lines)).with_meta("hours", rounded(hours, 2)))
}

tool! {
    ExpenseReportTool, Business, "expense-report", "Expense Report",
    "Turn a list of expenses into a printable report with a total for each category.",
    keywords: ["expense", "report", "receipts", "reimbursement", "category", "travel"],
    aliases: [],
    sample: "2027-01-04, Travel, Train to Leeds, 48.20\n2027-01-04, Meals, Lunch with client, 31.50\n2027-01-05, Travel, Taxi, 14.00",
    inputs: [
        text_field("name", "Name", "Who is claiming", Some("Ana Silva")),
        text_field("title", "Title", "Heading of the report", Some("Expense Report")),
        text_field("currency", "Currency Symbol", "e.g. $, €, £, ₹", Some("$")),
    ],
    output: HtmlPreview "Report",
    run: expense_report,
}

fn expense_report(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (title, name, currency) = (pick(input, "title", "Expense Report"), param(input, "name"), pick(input, "currency", "$"));
    let cell = |s: &str, right: bool| format!("<td style=\"padding:8px;border-bottom:1px solid #e7e5e4;{}\">{}</td>", if right { "text-align:right;" } else { "" }, escape_html(s));
    let (mut total, mut body, mut categories, mut count) = (0.0, String::new(), BTreeMap::<String, f64>::new(), 0);
    for (i, row) in rows(text(input)?)?.iter().enumerate() {
        let [date, category, description, amount] = &row[..] else {
            return Err(err(format!("line {} needs a date, category, description, and amount. Put quotes around a value that contains a comma", i + 1)));
        };
        if i == 0 && amount.eq_ignore_ascii_case("amount") {
            continue;
        }
        let value = figure(amount.trim_start_matches(currency))?;
        total += value;
        count += 1;
        *categories.entry(category.clone()).or_default() += value;
        body.push_str(&format!("<tr>{}{}{}{}</tr>", cell(date, false), cell(category, false), cell(description, false), cell(&format!("{currency}{}", money(value)), true)));
    }
    let sums: Vec<(&str, String)> = categories.iter().map(|(c, v)| (c.as_str(), format!("{currency}{}", money(*v)))).collect();
    let sums_html: String = sums.iter().map(|(c, v)| format!("<div>{}: <strong>{}</strong></div>", escape_html(c), escape_html(v))).collect();
    let all = format!("{currency}{}", money(total));
    let head = |label: &str, right: bool| format!("<th style=\"padding:8px;text-align:{};\">{label}</th>", if right { "right" } else { "left" });
    let html = format!(
        "<div style=\"background:#fff;color:#1c1917;padding:20px;border-radius:12px;border:1px solid #d6d3d1;font-family:sans-serif;font-size:13px;\"><div style=\"font-size:18px;font-weight:700;\">{}</div><div style=\"color:#78716c;margin-bottom:14px;\">{}</div><table style=\"width:100%;border-collapse:collapse;margin-bottom:14px;\"><thead><tr style=\"background:#f5f5f4;\">{}{}{}{}</tr></thead><tbody>{body}</tbody></table><div style=\"text-align:right;line-height:1.8;\">{sums_html}<div style=\"font-size:16px;color:#c2410c;\">Total: <strong>{}</strong></div></div></div>",
        escape_html(title), escape_html(name), head("Date", false), head("Category", false), head("Description", false), head("Amount", true), escape_html(&all)
    );
    let mut lines = vec![("Expenses", count.to_string())];
    lines.extend(sums.iter().cloned());
    lines.push(("Total", all.clone()));
    Ok(ToolOutput::text_only(format!("{title}{}{name}\n{}", if name.is_empty() { "" } else { " - " }, report(&lines))).with_html(html).with_meta("total", all))
}

tool! {
    InflationCalcTool, Business, "inflation-calc", "Inflation & Rule of 72",
    "See what a price becomes after years of steady growth, what today's money will buy by then, and how long it takes to double.",
    keywords: ["inflation", "purchasing power", "rule of 72", "doubling time", "price"],
    aliases: [("rule-of-72", "See how long a growing amount takes to double", [])],
    sample: "",
    inputs: [
        number("amount", "Amount Today", "Price or savings", Some("1000")),
        number("rate", "Yearly Rate (%)", "Average inflation or growth, -50 to 1000", Some("3")),
        number("years", "Years", "0 to 200", Some("10")),
    ],
    output: MultilineText "Result",
    run: inflation_calc,
}

fn inflation_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (amount, rate, years) = (num(input, "amount", 1000.0, 0.0, MAX)?, num(input, "rate", 3.0, -50.0, 1000.0)?, num(input, "years", 10.0, 0.0, 200.0)?);
    let factor = (1.0 + rate / 100.0).powf(years);
    let sum = |v: f64| if v < 1e15 { money(v) } else { plain(v) };
    let mut rows = vec![
        ("Costs later", sum(amount * factor)),
        ("Money kept today buys", sum(amount / factor)),
        ("Total change", format!("{}%", rounded((factor - 1.0) * 100.0, 2))),
    ];
    if rate > 0.0 {
        rows.push(("Doubles in", format!("{} years", rounded(2f64.ln() / (1.0 + rate / 100.0).ln(), 1))));
        rows.push(("Rule of 72 estimate", format!("{} years", rounded(72.0 / rate, 1))));
    }
    Ok(ToolOutput::text_only(report(&rows)))
}

tool! {
    UnitPriceTool, Calculators, "unit-price", "Unit Price Comparison",
    "Compare products of different sizes and find the best value. Mixed units such as g and lb are converted.",
    keywords: ["unit price", "compare", "best value", "grocery", "shopping", "price per"],
    aliases: [],
    sample: "Small jar, 2.50, 250 g\nLarge jar, 6.80, 1 kg\nMultipack, 5.40, 3 x 200 g",
    inputs: [],
    output: MultilineText "Comparison",
    run: unit_price,
}

const SIZES: &[(&str, &str, f64)] = &[
    ("g", "kg", 0.001), ("kg", "kg", 1.0), ("mg", "kg", 1e-6), ("oz", "kg", 0.028349523125), ("lb", "kg", 0.45359237),
    ("ml", "litre", 0.001), ("cl", "litre", 0.01), ("l", "litre", 1.0), ("litre", "litre", 1.0), ("liter", "litre", 1.0), ("fl oz", "litre", 0.0295735295625), ("gal", "litre", 3.785411784),
    ("cm", "metre", 0.01), ("m", "metre", 1.0), ("ft", "metre", 0.3048), ("", "item", 1.0), ("pcs", "item", 1.0), ("items", "item", 1.0), ("sheets", "item", 1.0),
];

fn unit_price(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut found: Vec<(String, f64, &str)> = Vec::new();
    for row in rows(text(input)?)? {
        let [name, price, size] = &row[..] else {
            return Err(err(format!("`{}` needs a name, price, and size, such as `Small jar, 2.50, 250 g`", row.join(", "))));
        };
        let lower = size.to_lowercase().replace('×', "x");
        let (packs, one) = lower.split_once('x').map_or((1.0, lower.as_str()), |(n, s)| (n.trim().parse().unwrap_or(f64::NAN), s));
        let one = one.trim();
        let digits = one.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(one.len());
        let amount: f64 = one[..digits].parse().unwrap_or(f64::NAN);
        let unit = one[digits..].trim();
        let (_, base, scale) = SIZES.iter().find(|s| s.0 == unit).ok_or_else(|| err(format!("unknown unit `{unit}` in `{size}`; use g, kg, oz, lb, ml, l, fl oz, gal, cm, m, ft, or a plain count")))?;
        let total = packs * amount * scale;
        if !(total > 0.0 && total.is_finite()) {
            return Err(err(format!("`{size}` is not a size")));
        }
        if found.first().is_some_and(|f| f.2 != *base) {
            return Err(err("these products are measured in different ways, such as weight and volume, so they cannot be compared"));
        }
        found.push((name.clone(), figure(price)? / total, base));
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    let best = found[0].1;
    let price = |v: f64| if v < 0.1 { rounded(v, 5) } else { money(v) };
    let lines: Vec<(&str, String)> = found
        .iter()
        .map(|(name, per, base)| (name.as_str(), format!("{} per {base}{}", price(*per), if *per == best { "  best value".into() } else if best > 0.0 { format!("  {}% more", rounded((per / best - 1.0) * 100.0, 1)) } else { String::new() })))
        .collect();
    Ok(ToolOutput::text_only(report(&lines)).with_meta("best", found[0].0.clone()))
}

tool! {
    ElectricityCostTool, Calculators, "electricity-cost", "Electricity Cost Calculator",
    "Estimate what appliances cost to run each day, month, and year from their power and hours of use.",
    keywords: ["electricity", "energy", "kwh", "watts", "power", "bill", "appliance"],
    aliases: [],
    sample: "Heater, 1500, 3\nFridge, 40, 24\nLaptop, 60, 8",
    inputs: [number("price", "Price per kWh", "From your electricity bill", Some("0.25"))],
    output: MultilineText "Cost",
    run: electricity_cost,
}

fn electricity_cost(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let price = num(input, "price", 0.25, 0.0, 1e6)?;
    let (mut total, mut lines) = (0.0, Vec::new());
    let cost = |kwh: f64| format!("{} kWh a day, {} a month, {} a year", rounded(kwh, 2), money(kwh * price * 365.0 / 12.0), money(kwh * price * 365.0));
    for row in rows(text(input)?)? {
        let [name, watts, hours] = &row[..] else {
            return Err(err(format!("`{}` needs a name, watts, and hours a day, such as `Heater, 1500, 3`", row.join(", "))));
        };
        let hours = figure(hours)?;
        if hours > 24.0 {
            return Err(err(format!("`{name}` runs for more than 24 hours a day")));
        }
        let kwh = figure(watts.to_lowercase().trim_end_matches('w'))? * hours / 1000.0;
        total += kwh;
        lines.push((name.clone(), cost(kwh)));
    }
    lines.push(("Total".into(), cost(total)));
    let lines: Vec<(&str, String)> = lines.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    Ok(ToolOutput::text_only(report(&lines)).with_meta("yearly", money(total * price * 365.0)))
}

tool! {
    FuelCostTool, Calculators, "fuel-cost", "Fuel Cost Calculator",
    "Work out the fuel and money a trip needs, and each person's share.",
    keywords: ["fuel", "petrol", "gas", "diesel", "trip", "mpg", "road trip"],
    aliases: [],
    sample: "",
    inputs: [
        number("distance", "Distance", "One way", Some("250")),
        choice("distance_unit", "Distance Unit", "Kilometres or miles", &["km", "miles"]),
        number("economy", "Fuel Economy", "From your car's display or manual", Some("6.5")),
        choice("economy_unit", "Economy Unit", "UK and US gallons differ", &["l/100km", "km/l", "mpg-us", "mpg-uk"]),
        number("price", "Fuel Price", "For one litre or gallon", Some("1.60")),
        choice("price_unit", "Price Is Per", "Unit at the pump", &["litre", "gallon-us", "gallon-uk"]),
        number("people", "People Sharing", "1 to 100", Some("1")),
        choice("round_trip", "Return Trip", "Doubles the distance", &["no", "yes"]),
    ],
    output: MultilineText "Cost",
    run: fuel_cost,
}

fn fuel_cost(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const MILE: f64 = 1.609344;
    let gallon = |unit: &str| if unit.ends_with("uk") { 4.54609 } else { 3.785411784 };
    let trips = if pick(input, "round_trip", "no") == "yes" { 2.0 } else { 1.0 };
    let distance = num(input, "distance", 250.0, 0.0, 1e6)? * trips * match pick(input, "distance_unit", "km") { "km" => 1.0, "miles" => MILE, other => return unsupported("distance unit", other) };
    let economy = num(input, "economy", 6.5, 0.1, 1000.0)?;
    let litres = match pick(input, "economy_unit", "l/100km") {
        "l/100km" => distance * economy / 100.0,
        "km/l" => distance / economy,
        unit @ ("mpg-us" | "mpg-uk") => distance / MILE / economy * gallon(unit),
        other => return unsupported("economy unit", other),
    };
    let per_litre = num(input, "price", 1.6, 0.0, 1e6)? / match pick(input, "price_unit", "litre") { "litre" => 1.0, unit @ ("gallon-us" | "gallon-uk") => gallon(unit), other => return unsupported("price unit", other) };
    let (people, cost) = (int(input, "people", 1, 1, 100)?, litres * per_litre);
    let mut rows = vec![
        ("Total cost", money(cost)),
        ("Fuel needed", format!("{} litres ({} US gal, {} UK gal)", rounded(litres, 2), rounded(litres / 3.785411784, 2), rounded(litres / 4.54609, 2))),
        ("Distance", format!("{} km ({} miles)", rounded(distance, 1), rounded(distance / MILE, 1))),
    ];
    if people > 1 {
        rows.push(("Each person pays", money(cost / people as f64)));
    }
    Ok(ToolOutput::text_only(report(&rows)).with_meta("cost", money(cost)))
}

tool! {
    PaceCalcTool, Calculators, "pace-calc", "Running Pace Calculator",
    "Turn a distance and time into pace and speed, or a target pace into a finish time, with times for common races.",
    keywords: ["running", "pace", "speed", "marathon", "5k", "10k", "race", "cycling"],
    aliases: [],
    sample: "",
    inputs: [
        number("distance", "Distance", "Length of the run", Some("10")),
        choice("unit", "Unit", "Kilometres or miles", &["km", "miles"]),
        text_field("time", "Time", "h:mm:ss or mm:ss", Some("50:00")),
        text_field("pace", "Pace", "mm:ss for each km or mile. When filled in, it replaces the time", None),
    ],
    output: MultilineText "Pace",
    run: pace_calc,
}

fn pace_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let distance = num(input, "distance", 10.0, 0.01, 100_000.0)?;
    let scale = match pick(input, "unit", "km") { "km" => 1.0, "miles" => 1.609344, other => return unsupported("unit", other) };
    let seconds = |raw: &str| -> Result<f64, ToolError> {
        let parts: Option<Vec<u32>> = raw.split(':').map(|p| p.trim().parse().ok()).collect();
        let total = match parts.as_deref() {
            Some([h, m, s]) if *m < 60 && *s < 60 => f64::from(*h) * 3600.0 + f64::from(m * 60 + s),
            Some([m, s]) if *s < 60 => f64::from(*m) * 60.0 + f64::from(*s),
            _ => 0.0,
        };
        if total > 0.0 { Ok(total) } else { Err(err(format!("`{raw}` is not a time; use mm:ss or h:mm:ss"))) }
    };
    let time = match param(input, "pace") {
        "" => seconds(pick(input, "time", "50:00"))?,
        pace => seconds(pace)? * distance,
    };
    let km = distance * scale;
    let clock = |s: f64| { let s = s.round() as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } };
    let per_km = time / km;
    let rows = [
        ("Time", clock(time)),
        ("Pace", format!("{} per km, {} per mile", clock(per_km), clock(per_km * 1.609344))),
        ("Speed", format!("{} km/h, {} mph", rounded(3600.0 / per_km, 2), rounded(3600.0 / per_km / 1.609344, 2))),
        ("5 km", clock(per_km * 5.0)),
        ("10 km", clock(per_km * 10.0)),
        ("Half marathon", clock(per_km * 21.0975)),
        ("Marathon", clock(per_km * 42.195)),
    ];
    Ok(ToolOutput::text_only(format!("{}\n\nRace times assume the same pace throughout.", report(&rows))))
}

tool! {
    WeightedAverageTool, Calculators, "weighted-average", "Weighted Average Calculator",
    "Average values that count for different amounts, such as graded work, ratings, or shares bought at different prices.",
    keywords: ["weighted", "average", "mean", "grade", "score"],
    aliases: [("grade-calc", "Work out a course grade from marks and their weights", [])],
    sample: "85, 40\n72, 35\n90, 25",
    inputs: [],
    output: MultilineText "Average",
    run: weighted_average,
}

fn weighted_average(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (mut sum, mut weights, mut plain_sum, mut count) = (0.0, 0.0, 0.0, 0);
    for row in rows(text(input)?)? {
        let bad = || err(format!("`{}` needs a value and a weight, such as `85, 40`", row.join(", ")));
        let [.., value, weight] = &row[..] else { return Err(bad()) };
        let read = |s: &str| s.trim_end_matches('%').trim().parse::<f64>().ok().filter(|n| n.abs() <= MAX).ok_or_else(bad);
        let (value, weight) = (read(value)?, read(weight)?);
        if weight < 0.0 {
            return Err(err("a weight cannot be negative"));
        }
        (sum, weights, plain_sum, count) = (sum + value * weight, weights + weight, plain_sum + value, count + 1);
    }
    if weights == 0.0 {
        return Err(err("at least one weight must be above zero"));
    }
    let average = rounded(sum / weights, 4);
    let rows = [("Weighted average", average.clone()), ("Simple average", rounded(plain_sum / f64::from(count), 4)), ("Total weight", plain(weights)), ("Values", count.to_string())];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("average", average))
}

tool! {
    CalorieCalcTool, Calculators, "calorie-calc", "Calorie Needs Calculator",
    "Estimate the energy an adult uses each day with the Mifflin-St Jeor equation. Individual needs vary, so treat it as a starting point and not as medical advice.",
    keywords: ["calorie", "bmr", "tdee", "energy", "metabolism", "nutrition"],
    aliases: [("bmr-calc", "Estimate the energy your body uses at rest", [])],
    sample: "",
    inputs: [
        number("age", "Age", "18 to 120. The equation is for adults", Some("35")),
        choice("sex", "Sex", "The equation has one version for each", &["female", "male"]),
        number("weight", "Weight (kg)", "20 to 500", Some("70")),
        number("height", "Height (cm)", "100 to 250", Some("170")),
        choice("activity", "Activity", "Typical week", &["light", "none", "moderate", "high", "very-high"]),
    ],
    output: MultilineText "Estimate",
    run: calorie_calc,
}

fn calorie_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (age, weight, height) = (num(input, "age", 35.0, 18.0, 120.0)?, num(input, "weight", 70.0, 20.0, 500.0)?, num(input, "height", 170.0, 100.0, 250.0)?);
    let offset = match pick(input, "sex", "female") { "female" => -161.0, "male" => 5.0, other => return unsupported("sex", other) };
    let (factor, label) = match pick(input, "activity", "light") {
        "none" => (1.2, "little or no exercise"),
        "light" => (1.375, "exercise 1 to 3 days a week"),
        "moderate" => (1.55, "exercise 3 to 5 days a week"),
        "high" => (1.725, "exercise 6 or 7 days a week"),
        "very-high" => (1.9, "hard training or physical work every day"),
        other => return unsupported("activity", other),
    };
    let rest = (10.0 * weight + 6.25 * height - 5.0 * age + offset).max(0.0);
    let show = |v: f64| format!("{} kcal ({} kJ)", group(&format!("{v:.0}")), group(&format!("{:.0}", v * 4.184)));
    let rows = [("At rest (BMR)", show(rest)), ("Each day", show(rest * factor)), ("Activity", label.into())];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("daily_kcal", format!("{:.0}", rest * factor)))
}

tool! {
    ScreenDpiTool, Calculators, "screen-dpi", "DPI, PPI & Print Size",
    "Find a screen's pixel density, or how large a picture prints at a given DPI.",
    keywords: ["dpi", "ppi", "resolution", "print size", "megapixels", "screen", "pixels"],
    aliases: [("print-size", "See how large a picture prints", [])],
    sample: "",
    inputs: [
        number("width", "Width (px)", "1 to 1,000,000", Some("2560")),
        number("height", "Height (px)", "1 to 1,000,000", Some("1440")),
        number("diagonal", "Screen Diagonal (inches)", "Blank skips the screen figures", Some("27")),
        number("dpi", "Print DPI", "300 suits photos, 150 suits posters", Some("300")),
    ],
    output: MultilineText "Result",
    run: screen_dpi,
}

fn screen_dpi(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (w, h) = (int(input, "width", 2560, 1, 1_000_000)? as f64, int(input, "height", 1440, 1, 1_000_000)? as f64);
    let dpi = num(input, "dpi", 300.0, 1.0, 10_000.0)?;
    let mut rows = vec![("Megapixels", rounded(w * h / 1e6, 2)), ("Print size", format!("{} x {} in, {} x {} cm at {} DPI", rounded(w / dpi, 2), rounded(h / dpi, 2), rounded(w / dpi * 2.54, 2), rounded(h / dpi * 2.54, 2), plain(dpi)))];
    if !param(input, "diagonal").is_empty() {
        let ppi = w.hypot(h) / num(input, "diagonal", 27.0, 0.1, 10_000.0)?;
        rows.push(("Screen density", format!("{} PPI", rounded(ppi, 1))));
        rows.push(("Dot pitch", format!("{} mm", rounded(25.4 / ppi, 4))));
    }
    Ok(ToolOutput::text_only(report(&rows)))
}

tool! {
    RandomPickTool, Calculators, "random-pick", "Random Picker & Team Maker",
    "Pick names from a list, or split everyone into even random teams, using your device's secure random generator.",
    keywords: ["random", "picker", "raffle", "winner", "teams", "groups", "draw", "names"],
    aliases: [("random-teams", "Split a list into random teams", [("mode", "teams"), ("count", "2")])],
    sample: "Ana\nBen\nChidi\nDevi\nEmil\nFatima",
    inputs: [
        choice("mode", "Mode", "`pick` draws from the list, `teams` splits it", &["pick", "teams"]),
        number("count", "How Many", "Names to pick, or teams to make", Some("1")),
    ],
    output: MultilineText "Result",
    run: random_pick,
}

fn random_pick(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let mut names: Vec<&str> = text(input)?.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let count = int(input, "count", 1, 1, 100_000)? as usize;
    let teams = match pick(input, "mode", "pick") { "pick" => false, "teams" => true, other => return unsupported("mode", other) };
    if count > names.len() {
        return Err(err(format!("the list has only {} entries", names.len())));
    }
    shuffle(&mut names);
    if !teams {
        return Ok(ToolOutput::text_only(names[..count].join("\n")).with_meta("from", names.len().to_string()));
    }
    let out: Vec<String> = (0..count).map(|t| format!("Team {}\n{}", t + 1, names.iter().skip(t).step_by(count).map(|n| format!("  {n}\n")).collect::<String>())).collect();
    Ok(ToolOutput::text_only(out.join("\n").trim_end().to_string()).with_meta("teams", count.to_string()))
}

tool! {
    DateInfoTool, Calculators, "date-info", "Week Number & Date Facts",
    "Find the weekday, ISO week number, day of the year, and quarter of any date, and how far away it is.",
    keywords: ["week number", "iso week", "day of week", "day of year", "quarter", "leap year", "relative"],
    aliases: [("week-number", "Find the ISO week number of a date", []), ("day-of-week", "Find the weekday of a date", [])],
    sample: "",
    inputs: [text_field("date", "Date", "YYYY-MM-DD or `today`", Some("today"))],
    output: MultilineText "Facts",
    run: date_info,
}

fn date_info(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (date, today) = (parse_date(pick(input, "date", "today"))?, parse_date("today")?);
    let week = date.iso_week_date();
    let length = if date.in_leap_year() { 366 } else { 365 };
    let away = if date >= today { days_between(today, date)? } else { days_between(date, today)? };
    let rows = [
        ("Date", date.to_string()),
        ("Weekday", format!("{:?}", date.weekday())),
        ("ISO week", format!("{}-W{:02}", week.year(), week.week())),
        ("Day of the year", format!("{} of {length}", date.day_of_year())),
        ("Quarter", format!("Q{}", (date.month() - 1) / 3 + 1)),
        ("Days in the month", date.days_in_month().to_string()),
        ("From today (UTC)", match away { 0 => "today".into(), n if date > today => format!("in {}", plural(n, "day")), n => format!("{} ago", plural(n, "day")) }),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("week", week.week().to_string()))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn list_of_empty_cells() {
        bad("unit-price", "\"", &[]);
    }

    #[test]
    fn business_figures() {
        has("ad-metrics", "spend: $500\nimpressions: 100,000\nclicks: 2000\nconversions: 50\nrevenue: 2000", &[], &["5.00", "0.25", ": 2%", "2.5%", "10.00", "40.00", "4x", "1,500.00"]);
        bad("roas-calc", "spend: 5", &[]);
        bad("roas-calc", "spend: 5\nclicks: 0", &[]);
        bad("roas-calc", "mood: 5", &[]);
        has("commission-calc", "", &[], &["50,000.00 at 5% = 2,500.00", "10,000.00 at 8% = 800.00", "3,300.00", "5.5%"]);
        has("commission-calc", "", &[("rates", "10%"), ("sales", "200"), ("base", "5")], &["25.00"]);
        bad("commission-calc", "", &[("rates", "0: 5, 0: 6")]);
        // (60000 / 0.75 + 6000) / (46 * 25)
        has("freelance-rate", "", &[], &["74.78", "86,000.00", "20,000.00", "1,150"]);
        bad("freelance-rate", "", &[("hours", "0")]);
        has("timesheet", "Monday, 09:00-17:30, 30\n22:00–06:00, 45 min", &[("rate", "40")], &["Monday  : 8h 00m", "Entry 2 : 7h 15m", "15.25 hours", "610.00"]);
        bad("timesheet", "Monday, 9 to 5", &[]);
        bad("timesheet", "Monday, 09:00-09:20, 30", &[]);
        let r = call("expense-report", "date,category,description,amount\n2027-01-04,Travel,\"<b>, taxi\",\"$1,048.20\"\n2027-01-05,Meals,Lunch,1.80", &[]).unwrap();
        assert_eq!(r.metadata["total"], "$1,050.00");
        assert!(r.html.unwrap().contains("&lt;b&gt;, taxi"));
        bad("expense-report", "Travel, 5", &[]);
        has("inflation-calc", "", &[], &["1,343.92", "744.09", "34.39%", "23.4 years", "24 years"]);
        bad("inflation-calc", "", &[("rate", "-60")]);
    }

    #[test]
    fn everyday_figures() {
        has("unit-price", "A, 2.50, 250 g\nB, 6.80, 1 kg\nC, 5.40, 3 x 200 g", &[], &["6.80 per kg  best value", "9.00 per kg", "47.1% more"]);
        bad("unit-price", "A, 2, 1 kg\nB, 2, 1 l", &[]);
        bad("unit-price", "A, 2, 0 kg", &[]);
        has("electricity-cost", "Heater, 1500W, 2", &[("price", "0.2")], &["3 kWh a day", "18.25 a month", "219.00 a year"]);
        bad("electricity-cost", "Heater, 1500, 25", &[]);
        has("fuel-cost", "", &[("distance", "100"), ("economy", "5"), ("price", "2"), ("people", "4"), ("round_trip", "yes")], &["20.00", "10 litres", "5.00"]);
        // 235.215 / mpg gives litres per 100 km.
        has("fuel-cost", "", &[("distance", "100"), ("economy", "23.5215"), ("economy_unit", "mpg-us"), ("price", "1")], &["10 litres"]);
        bad("fuel-cost", "", &[("economy", "0")]);
        has("pace-calc", "", &[], &["5:00 per km, 8:03 per mile", "12 km/h", "1:45:29", "3:30:59"]);
        has("pace-calc", "", &[("pace", "6:00"), ("distance", "5")], &["30:00"]);
        bad("pace-calc", "", &[("time", "5:75")]);
        has("weighted-average", "Exam, 85%, 40\n72, 35\n90, 25", &[], &["81.7", "82.3333"]);
        bad("weighted-average", "5, 0", &[]);
        has("calorie-calc", "", &[("age", "30"), ("sex", "male"), ("weight", "80"), ("height", "180"), ("activity", "none")], &["1,780 kcal", "2,136 kcal"]);
        bad("calorie-calc", "", &[("age", "12")]);
        has("screen-dpi", "", &[("diagonal", "27")], &["3.69", "8.53 x 4.8 in", "108.8 PPI"]);
        bad("screen-dpi", "", &[("width", "0")]);
        let team = out("random-teams", "a\nb\nc\nd\ne", &[]);
        assert!(team.contains("Team 2") && ["a", "b", "c", "d", "e"].iter().all(|n| team.contains(&format!("  {n}"))));
        assert_eq!(out("random-pick", "a\nb\nc", &[("count", "2")]).lines().count(), 2);
        bad("random-pick", "a", &[("count", "2")]);
        has("date-info", "", &[("date", "2027-01-01")], &["Friday", "2026-W53", "1 of 365", "Q1", "31"]);
        has("date-info", "", &[("date", "2028-12-31")], &["Sunday", "2028-W52", "366 of 366"]);
        bad("date-info", "", &[("date", "01/02/2027")]);
    }
}
