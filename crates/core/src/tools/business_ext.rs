//! Tax, pricing, interest, and investment calculators, and retail barcodes.
use super::util::*;
use crate::tool::{FieldKind, FieldSpec, FilePayload, ToolError, ToolInput, ToolOutput};

const MAX: f64 = 1e15;

fn amount(input: &ToolInput, key: &str, default: f64) -> Result<f64, ToolError> {
    num(input, key, default, 0.0, MAX)
}

/// Rounds to whole cents.
fn cents(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

tool! {
    VatCalcTool, Business, "vat-calc", "VAT & Sales Tax Calculator",
    "Add VAT, GST, or sales tax to a price, or find how much tax is already included in it.",
    keywords: ["vat", "gst", "sales tax", "tax", "gross", "net"],
    aliases: [("sales-tax", "Add sales tax to a price", [("mode", "add")])],
    sample: "",
    inputs: [
        number("amount", "Amount", "Price before or after tax", Some("100")),
        number("rate", "Tax Rate (%)", "Such as 20", Some("20")),
        choice("mode", "Mode", "`add` tax to a net price, or `remove` it from a gross price", &["add", "remove"]),
    ],
    output: MultilineText "Result",
    run: vat_calc,
}

fn vat_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (amount, rate) = (amount(input, "amount", 100.0)?, num(input, "rate", 20.0, 0.0, 1000.0)?);
    let (net, gross) = match pick(input, "mode", "add") {
        "add" => (cents(amount), cents(amount * (1.0 + rate / 100.0))),
        "remove" => (cents(amount / (1.0 + rate / 100.0)), cents(amount)),
        other => return unsupported("mode", other),
    };
    let tax = money(gross - net);
    let rows = [("Net (before tax)", money(net)), ("Tax", format!("{tax} ({}%)", plain(rate))), ("Gross (with tax)", money(gross))];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("tax", tax))
}

tool! {
    DiscountCalcTool, Business, "discount-calc", "Discount Calculator",
    "Find the sale price and savings from one discount or several applied in a row, and the single discount they equal.",
    keywords: ["discount", "sale", "price", "percent off", "coupon", "savings"],
    aliases: [],
    sample: "",
    inputs: [
        number("price", "Original Price", "Price before the discount", Some("80")),
        text_field("discounts", "Discounts (%)", "One or more, applied in order, such as `20, 10`", Some("20, 10")),
    ],
    output: MultilineText "Result",
    run: discount_calc,
}

fn discount_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let price = amount(input, "price", 80.0)?;
    let mut factor = 1.0;
    for raw in pick(input, "discounts", "0").split(',').map(|d| d.trim().trim_end_matches('%').trim()) {
        let percent: f64 = raw.parse().ok().filter(|p| (0.0..=100.0).contains(p)).ok_or_else(|| err(format!("discount `{raw}` must be from 0 to 100")))?;
        factor *= 1.0 - percent / 100.0;
    }
    let last = cents(price * factor);
    let rows = [("Final price", money(last)), ("You save", money(price - last)), ("Total discount", format!("{}%", plain(cents((1.0 - factor) * 100.0))))];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("final_price", money(last)))
}

fn periods(name: &str) -> Result<f64, ToolError> {
    Ok(match name {
        "yearly" => 1.0,
        "half-yearly" => 2.0,
        "quarterly" => 4.0,
        "monthly" => 12.0,
        "daily" => 365.0,
        other => return unsupported("compounding", other),
    })
}

tool! {
    InterestCalcTool, Business, "interest-calc", "Compound & Simple Interest",
    "See how savings grow with compound or simple interest and optional monthly deposits, year by year. Assumes a fixed rate.",
    keywords: ["interest", "compound", "simple", "savings", "investment", "apy"],
    aliases: [
        ("compound-interest", "Calculate compound interest", [("mode", "compound")]),
        ("simple-interest", "Calculate simple interest", [("mode", "simple")]),
    ],
    sample: "",
    inputs: [
        choice("mode", "Interest", "Compound interest also earns interest", &["compound", "simple"]),
        number("principal", "Starting Amount", "Amount at the start", Some("10000")),
        number("rate", "Yearly Rate (%)", "Such as 5", Some("5")),
        number("years", "Years", "Part years are allowed", Some("10")),
        number("deposit", "Monthly Deposit", "Added at the end of each month (compound only)", Some("0")),
        choice("compounding", "Compounding", "How often interest is added (compound only)", &["monthly", "yearly", "half-yearly", "quarterly", "daily"]),
    ],
    output: MultilineText "Growth",
    run: interest_calc,
}

/// Balance after `months`, growing at `rate` a month with a deposit at each month's end.
fn balance(start: f64, rate: f64, months: f64, deposit: f64) -> f64 {
    let growth = (1.0 + rate).powf(months);
    start * growth + if rate == 0.0 { deposit * months } else { deposit * (growth - 1.0) / rate }
}

fn interest_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (principal, rate) = (amount(input, "principal", 10_000.0)?, num(input, "rate", 5.0, 0.0, 1000.0)? / 100.0);
    let (years, deposit) = (num(input, "years", 10.0, 0.0, 200.0)?, amount(input, "deposit", 0.0)?);
    let simple = param(input, "mode") == "simple";
    if simple && deposit > 0.0 {
        return Err(err("monthly deposits only work with compound interest"));
    }
    let n = periods(pick(input, "compounding", "monthly"))?;
    let monthly = (1.0 + rate / n).powf(n / 12.0) - 1.0;
    let at = |years: f64| if simple { principal * (1.0 + rate * years) } else { balance(principal, monthly, years * 12.0, deposit) };
    let end = at(years);
    if !end.is_finite() || end > 1e18 {
        return Err(err("the result is too large"));
    }
    let paid = principal + deposit * years * 12.0;
    let mut rows = vec![("Final balance", money(end)), ("You put in", money(paid)), ("Interest", money(end - paid))];
    if !simple {
        rows.push(("Effective yearly rate", format!("{:.3}%", ((1.0 + rate / n).powf(n) - 1.0) * 100.0)));
    }
    let table: Vec<String> = (1..=years.floor() as u32).map(|y| format!("{y:>4}  {:>20}", money(at(y as f64)))).collect();
    let table = if table.is_empty() { String::new() } else { format!("\n\nYear  {:>20}\n{}", "Balance", table.join("\n")) };
    Ok(ToolOutput::text_only(report(&rows) + &table).with_meta("final_balance", money(end)).with_meta("interest", money(end - paid)))
}

tool! {
    SavingsGoalTool, Business, "savings-goal", "Savings Goal Calculator",
    "Find how much to save each month to reach a goal in time, or how long it takes with a fixed monthly amount.",
    keywords: ["savings", "goal", "monthly", "target", "budget", "deposit"],
    aliases: [],
    sample: "",
    inputs: [
        number("goal", "Goal", "Amount to reach", Some("20000")),
        number("current", "Saved So Far", "Amount you already have", Some("2000")),
        number("rate", "Yearly Rate (%)", "Interest, added monthly", Some("3")),
        number("months", "Months", "Time available", Some("36")),
        number("monthly", "Monthly Saving", "Fill this in to find the time needed instead", None),
    ],
    output: MultilineText "Plan",
    run: savings_goal,
}

fn savings_goal(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (goal, current) = (amount(input, "goal", 20_000.0)?, amount(input, "current", 2_000.0)?);
    let rate = num(input, "rate", 3.0, 0.0, 1000.0)? / 1200.0;
    if current >= goal {
        return Ok(ToolOutput::text_only("You have already reached this goal."));
    }
    let monthly = amount(input, "monthly", 0.0)?;
    if monthly > 0.0 {
        let months = (1..=1200).find(|m| balance(current, rate, *m as f64, monthly) + 0.005 >= goal).ok_or_else(|| err("this would take more than 100 years"))?;
        let end = balance(current, rate, months as f64, monthly);
        let rows = [("Time needed", format!("{} years {} months ({months} months)", months / 12, months % 12)), ("Balance then", money(end)), ("Interest", money(end - current - monthly * months as f64))];
        return Ok(ToolOutput::text_only(report(&rows)).with_meta("months", months.to_string()));
    }
    let months = int(input, "months", 36, 1, 1200)? as f64;
    let short = goal - balance(current, rate, months, 0.0);
    if short <= 0.0 {
        return Ok(ToolOutput::text_only("Interest alone reaches this goal in time. No monthly saving is needed."));
    }
    // Round up, or the plan would end a few cents short.
    let needed = (short / balance(0.0, rate, months, 1.0) * 100.0 - 1e-6).ceil() / 100.0;
    let rows = [("Save each month", money(needed)), ("Months", plain(months)), ("You put in", money(current + needed * months)), ("Interest", money(balance(current, rate, months, needed) - current - needed * months))];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("monthly", money(needed)))
}

tool! {
    BreakEvenTool, Business, "break-even", "Break-Even Calculator",
    "Find how many units you must sell to cover your costs, or to reach a target profit.",
    keywords: ["break even", "fixed costs", "contribution margin", "units", "profit"],
    aliases: [],
    sample: "",
    inputs: [
        number("fixed", "Fixed Costs", "Costs that do not change with sales", Some("5000")),
        number("price", "Price per Unit", "Selling price", Some("25")),
        number("variable", "Cost per Unit", "Cost of making or buying one unit", Some("15")),
        number("profit", "Target Profit", "Optional profit to reach", Some("0")),
    ],
    output: MultilineText "Result",
    run: break_even,
}

fn break_even(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (fixed, price) = (amount(input, "fixed", 5000.0)?, amount(input, "price", 25.0)?);
    let (variable, profit) = (amount(input, "variable", 15.0)?, amount(input, "profit", 0.0)?);
    let margin = price - variable;
    if margin <= 0.0 {
        return Err(err("the price must be higher than the cost per unit, or every sale loses money"));
    }
    // The small allowance stops 500.0000000001 from rounding up to 501.
    let units = |target: f64| (target / margin - 1e-9).ceil().max(0.0);
    let even = units(fixed);
    let count = |n: f64| group(&format!("{n:.0}"));
    let mut rows = vec![("Break-even units", count(even)), ("Break-even sales", money(even * price)), ("Earned per unit", format!("{} ({:.1}% of the price)", money(margin), margin / price * 100.0))];
    if profit > 0.0 {
        let n = units(fixed + profit);
        rows.push(("For target profit", format!("{} units, {} in sales", count(n), money(n * price))));
    }
    Ok(ToolOutput::text_only(report(&rows)).with_meta("units", format!("{even:.0}")))
}

tool! {
    TipSplitTool, Business, "tip-split", "Tip & Bill Splitter",
    "Add a tip and split the bill so the shares add up to the exact total, down to the last cent.",
    keywords: ["tip", "split", "bill", "restaurant", "share", "gratuity"],
    aliases: [],
    sample: "",
    inputs: [
        number("bill", "Bill", "Total before the tip", Some("100")),
        number("tip", "Tip (%)", "Such as 15", Some("15")),
        number("people", "People", "How many are paying", Some("3")),
    ],
    output: MultilineText "Shares",
    run: tip_split,
}

fn tip_split(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let bill = num(input, "bill", 100.0, 0.0, 1e12)?;
    let tip = num(input, "tip", 15.0, 0.0, 1000.0)?;
    let people = int(input, "people", 3, 1, 10_000)? as u64;
    let bill_cents = (bill * 100.0).round() as u64;
    let tip_cents = (bill * tip).round() as u64;
    let total = bill_cents + tip_cents;
    let (share, extra) = (total / people, total % people);
    let show = |cents: u64| money(cents as f64 / 100.0);
    let each = if extra == 0 { format!("{} each", show(share)) } else { format!("{extra} pay {}, {} pay {}", show(share + 1), people - extra, show(share)) };
    let rows = [("Tip", show(tip_cents)), ("Total", show(total)), ("Split", each)];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("total", show(total)))
}

tool! {
    CagrCalcTool, Business, "cagr-calc", "CAGR Calculator",
    "Find the compound annual growth rate between a starting and an ending value.",
    keywords: ["cagr", "growth", "annual", "return", "investment", "rate"],
    aliases: [],
    sample: "",
    inputs: [
        number("start", "Starting Value", "Value at the start", Some("1000")),
        number("end", "Ending Value", "Value at the end", Some("2000")),
        number("years", "Years", "Part years are allowed", Some("5")),
    ],
    output: MultilineText "Result",
    run: cagr_calc,
}

fn cagr_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (start, end) = (amount(input, "start", 1000.0)?, amount(input, "end", 2000.0)?);
    let years = num(input, "years", 5.0, 0.01, 1000.0)?;
    if start == 0.0 {
        return Err(err("the starting value must be above zero"));
    }
    let rate = ((end / start).powf(1.0 / years) - 1.0) * 100.0;
    if !rate.is_finite() {
        return Err(err("the result is too large"));
    }
    let mut rows = vec![("CAGR", format!("{rate:.2}%")), ("Total growth", format!("{:.2}%", (end / start - 1.0) * 100.0))];
    if rate > 0.0 {
        rows.push(("Time to double", format!("{:.1} years at this rate", 2f64.ln() / (1.0 + rate / 100.0).ln())));
    }
    Ok(ToolOutput::text_only(report(&rows)).with_meta("cagr", format!("{rate:.2}%")))
}

tool! {
    NpvIrrTool, Business, "npv-irr", "NPV & IRR Calculator",
    "Work out the net present value, internal rate of return, and payback time of a series of yearly cash flows. The first is today's investment, usually negative.",
    keywords: ["npv", "irr", "cash flow", "investment", "payback", "discount rate"],
    aliases: [],
    sample: "-10000, 3000, 4000, 5000, 2000",
    inputs: [number("rate", "Discount Rate (%)", "Yearly return you could get elsewhere", Some("8"))],
    output: MultilineText "Result",
    run: npv_irr,
}

fn npv_irr(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let flows: Vec<f64> = text(input)?
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok().filter(|v: &f64| v.abs() <= MAX).ok_or_else(|| err(format!("`{s}` is not a plain number"))))
        .collect::<Result<_, _>>()?;
    if !(2..=1000).contains(&flows.len()) {
        return Err(err("enter between 2 and 1000 cash flows"));
    }
    let rate = num(input, "rate", 8.0, -99.0, 1000.0)? / 100.0;
    let npv = |rate: f64| flows.iter().rev().fold(0.0, |sum, flow| sum / (1.0 + rate) + flow);
    let signs: Vec<bool> = flows.iter().filter(|f| **f != 0.0).map(|f| *f > 0.0).collect();
    let changes = signs.windows(2).filter(|w| w[0] != w[1]).count();
    // Look for a sign change on a grid, then halve the gap around it.
    let grid: Vec<f64> = (0..=400).map(|i| -0.99 + (i as f64 / 400.0).powi(3) * 100.99).collect();
    let irr = (changes > 0).then(|| grid.windows(2).find(|w| npv(w[0]) * npv(w[1]) <= 0.0)).flatten().map(|w| {
        let (mut low, mut high) = (w[0], w[1]);
        for _ in 0..200 {
            let middle = (low + high) / 2.0;
            if npv(low) * npv(middle) <= 0.0 { high = middle } else { low = middle }
        }
        (low + high) / 2.0 * 100.0
    });
    let mut running = 0.0;
    let mut payback = None;
    for (year, flow) in flows.iter().enumerate() {
        if running < 0.0 && running + flow >= 0.0 {
            payback = Some(year as f64 - 1.0 - running / flow);
            break;
        }
        running += flow;
    }
    let present = npv(rate);
    let rows = [
        ("NPV", format!("{} at {}%", money(present), plain(rate * 100.0))),
        ("IRR", irr.map_or("none for these cash flows".into(), |r| format!("{r:.2}%{}", if changes > 1 { " (the flows change direction more than once, so there may be others)" } else { "" }))),
        ("Payback", payback.map_or("not reached".into(), |y| format!("{y:.1} years"))),
        ("Total", money(flows.iter().sum())),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("npv", money(present)))
}

tool! {
    SalaryConvertTool, Business, "salary-convert", "Salary Converter",
    "Convert pay between hourly, daily, weekly, monthly, and yearly amounts, before tax.",
    keywords: ["salary", "hourly", "wage", "pay", "annual", "monthly"],
    aliases: [],
    sample: "",
    inputs: [
        number("amount", "Pay", "Amount before tax", Some("25")),
        choice("per", "Per", "Period the amount covers", &["hour", "day", "week", "month", "year"]),
        number("hours", "Hours per Week", "Paid hours", Some("40")),
        number("days", "Days per Week", "Working days", Some("5")),
        number("weeks", "Weeks per Year", "Paid weeks, including paid leave", Some("52")),
    ],
    output: MultilineText "Pay",
    run: salary_convert,
}

fn salary_convert(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let pay = amount(input, "amount", 25.0)?;
    let (hours, days, weeks) = (num(input, "hours", 40.0, 0.1, 168.0)?, num(input, "days", 5.0, 0.5, 7.0)?, num(input, "weeks", 52.0, 1.0, 53.0)?);
    let yearly = match pick(input, "per", "hour") {
        "hour" => pay * hours * weeks,
        "day" => pay * days * weeks,
        "week" => pay * weeks,
        "month" => pay * 12.0,
        "year" => pay,
        other => return unsupported("period", other),
    };
    let rows = [
        ("Hourly", money(yearly / weeks / hours)), ("Daily", money(yearly / weeks / days)), ("Weekly", money(yearly / weeks)),
        ("Every two weeks", money(yearly / weeks * 2.0)), ("Monthly", money(yearly / 12.0)), ("Yearly", money(yearly)),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("yearly", money(yearly)))
}

tool! {
    BarcodeTool, Business, "barcode", "EAN-13 & UPC-A Barcode Generator",
    "Create sharp, scannable SVG retail barcodes. The check digit is added for you, or verified if you include it. To sell products you need numbers issued by GS1.",
    keywords: ["barcode", "ean", "ean-13", "upc", "gtin", "retail", "svg"],
    aliases: [],
    sample: "400638133393",
    inputs: [
        choice("kind", "Type", "`auto` picks by length: 11 or 12 digits could be either, so choose UPC-A for US codes", &["auto", "ean-13", "upc-a"]),
        number("scale", "Bar Width (px)", "Width of the thinnest bar, 1 to 10", Some("3")),
        FieldSpec::new("dark", "Bar Colour", "Keep the contrast high so scanners can read it", FieldKind::Color, false, Some("#000000")),
    ],
    output: HtmlPreview "Barcode",
    run: barcode,
}

fn check_digit(digits: &[u8]) -> u8 {
    let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| *d as u32 * if i % 2 == 0 { 3 } else { 1 }).sum();
    ((10 - sum % 10) % 10) as u8
}

/// 95 modules, `true` for a bar.
fn ean_modules(digits: &[u8; 13]) -> Vec<bool> {
    const LEFT: [u8; 10] = [0b0001101, 0b0011001, 0b0010011, 0b0111101, 0b0100011, 0b0110001, 0b0101111, 0b0111011, 0b0110111, 0b0001011];
    // Which left digits use the mirrored pattern; this is how the first digit is stored.
    const PARITY: [u8; 10] = [0b000000, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110, 0b011010];
    let mut bits = vec![true, false, true];
    let mut push = |pattern: u8, width: u32| bits.extend((0..width).rev().map(|i| pattern >> i & 1 == 1));
    for (i, d) in digits[1..7].iter().enumerate() {
        let normal = LEFT[*d as usize];
        let mirrored = PARITY[digits[0] as usize] >> (5 - i) & 1 == 1;
        // The mirrored pattern is the right-hand one read backwards.
        push(if mirrored { (!normal & 0x7f).reverse_bits() >> 1 } else { normal }, 7);
    }
    push(0b01010, 5);
    digits[7..].iter().for_each(|d| push(!LEFT[*d as usize] & 0x7f, 7));
    push(0b101, 3);
    bits
}

fn barcode(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let raw: String = text(input)?.chars().filter(|c| !matches!(c, ' ' | '-')).filter(|c| !c.is_whitespace()).collect();
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err("retail barcodes hold digits only"));
    }
    let mut digits: Vec<u8> = raw.bytes().map(|b| b - b'0').collect();
    let upc = match pick(input, "kind", "auto") {
        "auto" => digits.len() == 11,
        "upc-a" => true,
        "ean-13" => false,
        other => return unsupported("barcode type", other),
    };
    let length = if upc { 12 } else { 13 };
    if digits.len() == length - 1 {
        digits.push(check_digit(&digits));
    } else if digits.len() != length {
        return Err(err(format!("{} needs {} or {length} digits, got {}", if upc { "UPC-A" } else { "EAN-13" }, length - 1, digits.len())));
    }
    let expected = check_digit(&digits[..length - 1]);
    if digits[length - 1] != expected {
        return Err(err(format!("the check digit should be {expected}, not {}; check the number for a typo", digits[length - 1])));
    }
    let code: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    // UPC-A is EAN-13 with a leading zero.
    let mut full = [0u8; 13];
    full[13 - length..].copy_from_slice(&digits);
    let bits = ean_modules(&full);
    let scale = int(input, "scale", 3, 1, 10)?;
    let dark = pick(input, "dark", "#000000");
    if !(dark.starts_with('#') && dark.len() == 7 && dark[1..].bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(err("the bar colour must look like #000000"));
    }
    let mut bars = String::new();
    let mut i = 0;
    while i < bits.len() {
        let run = bits[i..].iter().take_while(|b| **b == bits[i]).count();
        if bits[i] {
            let guard = i < 3 || (45..50).contains(&i) || i >= 92;
            bars.push_str(&format!("M{} 5h{run}v{}h-{run}z", i + 11, if guard { 65 } else { 60 }));
        }
        i += run;
    }
    // Each digit sits under its own bars; the outer digits stand beside them.
    let centre = |i: usize| match i {
        0 => 6.0,
        1..=6 => 14.0 + 7.0 * (i as f64 - 1.0) + 3.5,
        _ => 61.0 + 7.0 * (i as f64 - 7.0) + 3.5,
    };
    let labels: String = (0..13)
        .filter(|i| !(upc && *i == 0))
        .map(|i| {
            let x = match (upc, i) { (true, 1) => 6.0, (true, 12) => 111.0, _ => centre(i) };
            format!("<text x=\"{x}\" y=\"74\">{}</text>", full[i])
        })
        .collect();
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 117 78\" width=\"{}\" height=\"{}\" role=\"img\" aria-label=\"Barcode {code}\">\
         <rect width=\"117\" height=\"78\" fill=\"#ffffff\"/><path d=\"{bars}\" fill=\"{dark}\" shape-rendering=\"crispEdges\"/>\
         <g font-family=\"monospace\" font-size=\"9\" text-anchor=\"middle\" fill=\"{dark}\">{labels}</g></svg>",
        117 * scale, 78 * scale
    );
    let bytes = svg.clone().into_bytes();
    Ok(ToolOutput::text_only(svg.clone())
        .with_html(format!("<div style=\"display:flex;justify-content:center;padding:12px;background:#ffffff;border-radius:12px;\">{svg}</div>"))
        .with_meta("code", code.clone())
        .with_file(FilePayload { name: format!("{code}.svg"), mime: "image/svg+xml".into(), bytes }))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn prices_and_tax() {
        has("vat-calc", "", &[("amount", "19.99")], &["19.99", "4.00 (20%)", "23.99"]);
        has("vat-calc", "", &[("amount", "120"), ("mode", "remove")], &["100.00", "20.00"]);
        bad("vat-calc", "", &[("amount", "NaN")]);
        has("discount-calc", "", &[("discounts", "20, 10%")], &["57.60", "22.40", "28%"]);
        bad("discount-calc", "", &[("discounts", "120")]);
        has("tip-split", "", &[("bill", "100"), ("tip", "0")], &["1 pay 33.34, 2 pay 33.33"]);
        bad("tip-split", "", &[("people", "0")]);
        has("break-even", "", &[("profit", "1000")], &["500", "12,500.00", "600 units, 15,000.00"]);
        bad("break-even", "", &[("price", "10")]);
        has("salary-convert", "", &[], &["1,000.00", "4,333.33", "52,000.00"]);
        bad("salary-convert", "", &[("hours", "0")]);
    }

    #[test]
    fn growth() {
        has("compound-interest", "", &[], &["16,470.09", "5.116%", "  10             16,470.09"]);
        has("simple-interest", "", &[], &["15,000.00"]);
        // 100 a month for a year at 12% compounded monthly.
        has("interest-calc", "", &[("principal", "0"), ("rate", "12"), ("years", "1"), ("deposit", "100")], &["1,268.25"]);
        bad("simple-interest", "", &[("deposit", "5")]);
        has("savings-goal", "", &[("goal", "1200"), ("current", "0"), ("rate", "0"), ("months", "12")], &["100.00"]);
        has("savings-goal", "", &[("goal", "1000"), ("current", "0"), ("rate", "0"), ("monthly", "300")], &["(4 months)"]);
        bad("savings-goal", "", &[("months", "0")]);
        has("cagr-calc", "", &[], &["14.87%", "5.0 years"]);
        bad("cagr-calc", "", &[("start", "0")]);
        // NPV checked by hand: -100 + 60/1.1 + 60/1.21.
        has("npv-irr", "-100, 60, 60", &[("rate", "10")], &["4.13 at 10%", "13.07%", "1.7 years"]);
        has("npv-irr", "100, 50", &[], &["none for these"]);
        bad("npv-irr", "-100, abc", &[]);
    }

    #[test]
    fn barcodes() {
        let codes = [("400638133393", "ean-13", "4006381333931"), ("03600029145", "auto", "036000291452"), ("036000291452", "upc-a", "036000291452")];
        for (input, kind, code) in codes {
            assert_eq!(call("barcode", input, &[("kind", kind)]).unwrap().metadata["code"], code);
        }
        let bits: String = super::ean_modules(&[4, 0, 0, 6, 3, 8, 1, 3, 3, 3, 9, 3, 1]).iter().map(|b| if *b { '1' } else { '0' }).collect();
        assert_eq!(bits, "10100011010100111010111101111010001001011001101010100001010000101000010111010010000101100110101");
        bad("barcode", "4006381333932", &[]);
        bad("barcode", "12345", &[]);
        bad("barcode", "40063813339a", &[]);
    }
}
