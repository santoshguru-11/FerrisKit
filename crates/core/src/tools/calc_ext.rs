//! Date, math, number, health, and education calculators.
use super::util::*;
use crate::tool::{ToolError, ToolInput, ToolOutput};
use jiff::civil::{Date, DateTime, Weekday};
use jiff::{Span, Timestamp, Unit};
use regex::Regex;
use std::collections::HashSet;

/// Reads `2027-01-31`, `2027/01/31`, or `today` (in UTC).
pub fn parse_date(raw: &str) -> Result<Date, ToolError> {
    if raw.eq_ignore_ascii_case("today") {
        return Ok(Timestamp::now().in_tz("UTC").map_err(failed)?.date());
    }
    // Only year-first dates: 01/02/2027 means different days in different countries.
    raw.replace('/', "-").parse().map_err(|_| err(format!("`{raw}` is not a date; use YYYY-MM-DD or `today`")))
}

fn is_weekday(d: Date) -> bool {
    !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday)
}

fn holidays(input: &ToolInput) -> Result<HashSet<Date>, ToolError> {
    param(input, "holidays").split([',', '\n']).map(str::trim).filter(|d| !d.is_empty()).map(parse_date).collect()
}

pub fn days_between(from: Date, to: Date) -> Result<i64, ToolError> {
    Ok(from.until((Unit::Day, to)).map_err(failed)?.get_days() as i64)
}

pub fn plural(n: i64, unit: &str) -> String {
    format!("{n} {unit}{}", if n.abs() == 1 { "" } else { "s" })
}

tool! {
    DateDiffTool, Calculators, "date-diff", "Date Difference & Age",
    "Count the years, months, days, and working days between two dates, or work out someone's age and next birthday.",
    keywords: ["date", "difference", "age", "days between", "working days", "birthday", "calendar"],
    aliases: [
        ("age-calc", "Work out an age from a date of birth", [("end", "today")]),
        ("working-days", "Count the working days between two dates", []),
    ],
    sample: "",
    inputs: [
        text_field("start", "From", "YYYY-MM-DD, such as a date of birth", Some("2000-02-29")),
        text_field("end", "To", "YYYY-MM-DD or `today`", Some("today")),
        text_field("holidays", "Holidays", "Dates to leave out of the working days, separated by commas", None),
    ],
    output: MultilineText "Difference",
    run: date_diff,
}

fn date_diff(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let (start, end) = (parse_date(param(input, "start"))?, parse_date(pick(input, "end", "today"))?);
    let (from, to) = (start.min(end), start.max(end));
    let span = from.until((Unit::Year, to)).map_err(failed)?;
    let days = days_between(from, to)?;
    let off = holidays(input)?;
    let weeks = (days + 1) / 7;
    // Whole weeks hold five working days each; only the remainder needs counting.
    let rest = to.checked_sub(Span::new().days((days + 1) % 7)).map_err(failed)?;
    let tail = (1..=(days + 1) % 7).filter_map(|n| rest.checked_add(Span::new().days(n)).ok()).filter(|d| is_weekday(*d)).count() as i64;
    let working = weeks * 5 + tail - off.iter().filter(|d| is_weekday(**d) && (from..=to).contains(d)).count() as i64;
    let mut next = span.get_years() as i64;
    // 29 February falls on 28 February in ordinary years.
    let anniversary = loop {
        let date = from.checked_add(Span::new().years(next)).map_err(|_| err("the dates are too far in the future"))?;
        if date > to {
            break date;
        }
        next += 1;
    };
    let exact = [(span.get_years() as i64, "year"), (span.get_months() as i64, "month"), (span.get_days() as i64, "day")];
    let exact: Vec<String> = exact.iter().filter(|(n, _)| *n != 0).map(|(n, u)| plural(*n, u)).collect();
    let rows = [
        ("Difference", if exact.is_empty() { "0 days".into() } else { exact.join(", ") }),
        ("Total days", format!("{}{}", group(&days.to_string()), if start > end { " (the first date is later)" } else { "" })),
        ("Weeks", format!("{}, {}", plural(days / 7, "week"), plural(days % 7, "day"))),
        ("Working days", format!("{} (Monday to Friday, counting both dates)", group(&working.to_string()))),
        ("Weekdays", format!("{:?} to {:?}", from.weekday(), to.weekday())),
        ("Next anniversary", format!("{anniversary}, number {next}, in {}", plural(days_between(to, anniversary)?, "day"))),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("days", days.to_string()).with_meta("working_days", working.to_string()).with_meta("years", span.get_years().to_string()))
}

tool! {
    DateAddTool, Calculators, "date-add", "Add or Subtract Days",
    "Find the date a number of days, working days, weeks, months, or years before or after another date.",
    keywords: ["date", "add", "subtract", "deadline", "working days", "due date"],
    aliases: [],
    sample: "",
    inputs: [
        text_field("date", "Start Date", "YYYY-MM-DD or `today`", Some("today")),
        number("amount", "Amount", "Use a negative number to go back", Some("30")),
        choice("unit", "Unit", "Working days skip weekends and holidays", &["days", "working-days", "weeks", "months", "years"]),
        text_field("holidays", "Holidays", "Dates that are not working days, separated by commas", None),
    ],
    output: MultilineText "Result",
    run: date_add,
}

fn date_add(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let start = parse_date(pick(input, "date", "today"))?;
    let amount = int(input, "amount", 30, -4_000_000, 4_000_000)?;
    let span = Span::new();
    let add = |span: Span| start.checked_add(span).map_err(|_| err("the result is outside the years -9999 to 9999"));
    let limited = |max: i64| if amount.abs() > max { Err(err("the amount is too large for this unit")) } else { Ok(amount) };
    let end = match pick(input, "unit", "days") {
        "days" => add(span.days(amount))?,
        "weeks" => add(span.weeks(limited(1_000_000)?))?,
        "months" => add(span.months(limited(200_000)?))?,
        "years" => add(span.years(limited(19_000)?))?,
        "working-days" => {
            let off = holidays(input)?;
            let (mut date, mut left) = (start, limited(1_000_000)?.abs());
            while left > 0 {
                date = date.checked_add(span.days(amount.signum())).map_err(|_| err("the result is outside the years -9999 to 9999"))?;
                left -= (is_weekday(date) && !off.contains(&date)) as i64;
            }
            date
        }
        other => return unsupported("unit", other),
    };
    let days = if end >= start { days_between(start, end)? } else { -days_between(end, start)? };
    Ok(ToolOutput::text_only(format!("{end}\n{:?}, {} from {start}", end.weekday(), plural(days, "day"))).with_meta("date", end.to_string()))
}

tool! {
    TimeZoneTool, Calculators, "time-zone", "Time Zone Converter",
    "Convert a time between cities and time zones, with daylight saving handled for that date. The time zone rules are built in, so it works offline.",
    keywords: ["time zone", "timezone", "convert", "utc", "world clock", "meeting", "dst"],
    aliases: [],
    sample: "2027-07-01 09:00",
    inputs: [
        text_field("from", "From Zone", "Such as `Europe/London`, `New York`, or `UTC`", Some("UTC")),
        text_field("to", "To Zones", "One or more zones, separated by commas", Some("America/New_York, Europe/London, Asia/Kolkata, Asia/Tokyo")),
    ],
    output: MultilineText "Times",
    run: time_zone,
}

/// Accepts a full zone name, or a city such as `new york` when only one zone ends with it.
fn zone(name: &str) -> Result<jiff::tz::TimeZone, ToolError> {
    let name = name.trim().replace(' ', "_");
    if let Ok(tz) = jiff::tz::TimeZone::get(&name) {
        return Ok(tz);
    }
    let suffix = format!("/{}", name.to_lowercase());
    jiff::tz::db()
        .available()
        .map(|n| n.to_string())
        .filter(|n| !name.is_empty() && n.to_lowercase().ends_with(&suffix))
        .min_by_key(String::len)
        .and_then(|n| jiff::tz::TimeZone::get(&n).ok())
        .ok_or_else(|| err(format!("unknown time zone `{name}`; use a name such as Europe/Paris")))
}

fn time_zone(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let raw = input.text.as_deref().unwrap_or("").trim();
    let from = zone(pick(input, "from", "UTC"))?;
    let (time, mut note) = if raw.is_empty() || raw.eq_ignore_ascii_case("now") {
        (Timestamp::now().to_zoned_datetime(from.clone()), None)
    } else if let Ok(instant) = raw.parse::<Timestamp>() {
        // The text already carries its own offset, such as a trailing Z.
        (instant.to_zoned_datetime(from.clone()), None)
    } else {
        let local: DateTime = raw.parse().map_err(|_| err(format!("`{raw}` is not a time; use YYYY-MM-DD HH:MM or `now`")))?;
        let ambiguous = from.to_ambiguous_zoned_datetime(local);
        let note = ambiguous.is_ambiguous().then_some("Note: clocks change at this time in the starting zone, so it is skipped or happens twice. The usual reading is shown.");
        (ambiguous.compatible().map_err(failed)?, note)
    };
    let mut rows = vec![(from.iana_name().unwrap_or("UTC").to_string(), time.clone())];
    for name in param(input, "to").split(',').filter(|n| !n.trim().is_empty()) {
        let tz = zone(name)?;
        rows.push((tz.iana_name().unwrap_or(name.trim()).to_string(), time.with_time_zone(tz)));
    }
    let lines: Vec<(&str, String)> = rows
        .iter()
        .map(|(name, t)| {
            let shift = days_between(time.date().min(t.date()), time.date().max(t.date())).unwrap_or(0);
            let day = if shift == 0 { String::new() } else { format!(" ({})", if t.date() > time.date() { "next day" } else { "previous day" }) };
            (name.as_str(), format!("{} UTC{}{day}", t.strftime("%a %Y-%m-%d %H:%M"), t.strftime("%:z")))
        })
        .collect();
    let out = report(&lines) + &note.take().map(|n| format!("\n\n{n}")).unwrap_or_default();
    Ok(ToolOutput::text_only(out).with_meta("utc", time.timestamp().to_string()))
}

tool! {
    DurationCalcTool, Calculators, "duration-calc", "Duration Calculator",
    "Add and subtract times such as `1h 30m`, `45 min`, or `01:15:30`, and see the total in every unit. Put one on each line, or join them with + and -.",
    keywords: ["duration", "time", "add", "timesheet", "hours", "minutes"],
    aliases: [],
    sample: "1h 30m + 45m\n02:15\n- 10 min",
    inputs: [],
    output: MultilineText "Total",
    run: duration_calc,
}

fn duration_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?;
    let part = Regex::new(r"(?i)^\s*(\d+(?:\.\d+)?)\s*(d|days?|h|hrs?|hours?|m|mins?|minutes?|s|secs?|seconds?|w|weeks?)\b\s*").map_err(failed)?;
    let clock = Regex::new(r"^(\d+):([0-5]\d)(?::([0-5]\d(?:\.\d+)?))?$").map_err(failed)?;
    let mut total = 0.0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let marked = line.replace('+', "\n+").replace(['-', '−'], "\n-");
        for term in marked.lines().filter(|t| !t.trim().is_empty()) {
            let (sign, body) = match term.trim().strip_prefix('-') {
                Some(rest) => (-1.0, rest.trim()),
                None => (1.0, term.trim().trim_start_matches('+').trim()),
            };
            let value = |s: Option<regex::Match>| s.map_or(0.0, |m| m.as_str().parse::<f64>().unwrap_or(0.0));
            let seconds = if let Some(c) = clock.captures(body) {
                value(c.get(1)) * 3600.0 + value(c.get(2)) * 60.0 + value(c.get(3))
            } else {
                let (mut rest, mut sum) = (body, 0.0);
                while let Some(c) = part.captures(rest) {
                    let scale = match c[2].to_lowercase().as_bytes()[0] { b'w' => 604_800.0, b'd' => 86_400.0, b'h' => 3600.0, b'm' => 60.0, _ => 1.0 };
                    sum += value(c.get(1)) * scale;
                    rest = &rest[c[0].len()..];
                }
                if !rest.is_empty() || body.is_empty() {
                    return Err(err(format!("cannot read `{}`; try `1h 30m` or `01:30`", term.trim())));
                }
                sum
            };
            total += sign * seconds;
        }
    }
    if !total.is_finite() || total.abs() > 1e14 {
        return Err(err("the total is too large"));
    }
    let (sign, abs) = (if total < 0.0 { "-" } else { "" }, total.abs());
    let whole = abs.floor() as u64;
    let seconds = plain((whole % 60) as f64 + (abs - abs.floor()));
    let rows = [
        ("Total", format!("{sign}{}d {}h {}m {seconds}s", whole / 86_400, whole / 3600 % 24, whole / 60 % 60)),
        ("Clock", format!("{sign}{}:{:02}:{:02}", whole / 3600, whole / 60 % 60, whole % 60)),
        ("Hours", plain((total / 3600.0 * 1e4).round() / 1e4)),
        ("Minutes", plain((total / 60.0 * 1e4).round() / 1e4)),
        ("Seconds", plain(total)),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("seconds", plain(total)))
}

tool! {
    SciCalcTool, Calculators, "sci-calc", "Scientific Calculator",
    "Work out expressions with powers, roots, trigonometry, logarithms, factorials, and constants. Write one expression per line; `ans` is the previous result.",
    keywords: ["calculator", "scientific", "math", "expression", "sin", "log", "sqrt"],
    aliases: [("calc", "Work out a math expression", [])],
    sample: "2 + 3 * 4^2\nsqrt(2) * sin(45)\nans * 2pi",
    inputs: [choice("angle", "Angles", "Unit for sin, cos, and tan", &["degrees", "radians"])],
    output: MultilineText "Result",
    run: sci_calc,
}

struct Calc<'a> {
    rest: &'a str,
    degrees: bool,
    ans: f64,
    depth: usize,
}

impl<'a> Calc<'a> {
    fn eat(&mut self, token: char) -> bool {
        self.rest = self.rest.trim_start();
        let hit = self.rest.starts_with(token);
        if hit {
            self.rest = &self.rest[token.len_utf8()..];
        }
        hit
    }

    fn sum(&mut self) -> Result<f64, ToolError> {
        self.depth += 1;
        if self.depth > 100 {
            return Err(err("the expression is nested too deeply"));
        }
        let mut value = self.product()?;
        loop {
            if self.eat('+') {
                value += self.product()?;
            } else if self.eat('-') || self.eat('−') {
                value -= self.product()?;
            } else {
                self.depth -= 1;
                return Ok(value);
            }
        }
    }

    fn product(&mut self) -> Result<f64, ToolError> {
        let mut value = self.signed()?;
        loop {
            if self.eat('*') || self.eat('×') || self.eat('·') {
                value *= self.signed()?;
            } else if self.eat('/') || self.eat('÷') {
                let by = self.signed()?;
                if by == 0.0 {
                    return Err(err("cannot divide by zero"));
                }
                value /= by;
            } else if self.eat('%') {
                let by = self.signed()?;
                if by == 0.0 {
                    return Err(err("cannot divide by zero"));
                }
                value = value.rem_euclid(by);
            } else if self.rest.starts_with(|c: char| c == '(' || c.is_alphabetic()) {
                // 2pi and 3(4 + 1) multiply without a sign.
                value *= self.power()?;
            } else {
                return Ok(value);
            }
        }
    }

    /// A leading minus binds looser than a power, so -2^2 is -4.
    fn signed(&mut self) -> Result<f64, ToolError> {
        let mut sign = 1.0;
        loop {
            if self.eat('-') || self.eat('−') {
                sign = -sign;
            } else if !self.eat('+') {
                return Ok(sign * self.power()?);
            }
        }
    }

    fn power(&mut self) -> Result<f64, ToolError> {
        self.depth += 1;
        if self.depth > 100 {
            return Err(err("the expression is nested too deeply"));
        }
        let mut base = self.atom()?;
        while self.eat('!') {
            if base < 0.0 || base.fract() != 0.0 || base > 170.0 {
                return Err(err("factorials need a whole number from 0 to 170"));
            }
            base = (1..=base as u32).map(f64::from).product();
        }
        let value = if self.eat('^') { base.powf(self.signed()?) } else { base };
        self.depth -= 1;
        Ok(value)
    }

    fn atom(&mut self) -> Result<f64, ToolError> {
        if self.eat('(') {
            let value = self.sum()?;
            return if self.eat(')') { Ok(value) } else { Err(err("a bracket is not closed")) };
        }
        let rest = self.rest;
        let bytes = rest.as_bytes();
        let digits = |mut i: usize| {
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            i
        };
        let mut end = digits(0);
        if bytes.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if end > 0 {
            if matches!(bytes.get(end), Some(b'e' | b'E')) {
                let from = end + 1 + matches!(bytes.get(end + 1), Some(b'+' | b'-')) as usize;
                if digits(from) > from {
                    end = digits(from);
                }
            }
            self.rest = &rest[end..];
            return rest[..end].parse().map_err(|_| err(format!("`{}` is not a number", &rest[..end])));
        }
        let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
        let name = rest[..end].to_lowercase();
        self.rest = &rest[end..];
        match name.as_str() {
            "pi" | "π" => return Ok(std::f64::consts::PI),
            "tau" => return Ok(std::f64::consts::TAU),
            "e" => return Ok(std::f64::consts::E),
            "ans" => return Ok(self.ans),
            "" => return Err(err(match rest.chars().next() { Some(c) => format!("unexpected `{c}`"), None => "the expression is incomplete".into() })),
            _ => {}
        }
        if !self.eat('(') {
            return Err(err(format!("unknown name `{name}`; functions need brackets, such as sqrt(2)")));
        }
        let x = self.sum()?;
        if !self.eat(')') {
            return Err(err("a bracket is not closed"));
        }
        let (into, out) = if self.degrees { (x.to_radians(), 180.0 / std::f64::consts::PI) } else { (x, 1.0) };
        // Multiples of 90 degrees are exact, rather than off by a rounding error.
        let quarter = (self.degrees && x % 90.0 == 0.0).then(|| (x / 90.0).rem_euclid(4.0) as usize);
        Ok(match name.as_str() {
            "sin" => quarter.map_or_else(|| into.sin(), |q| [0.0, 1.0, 0.0, -1.0][q]),
            "cos" => quarter.map_or_else(|| into.cos(), |q| [1.0, 0.0, -1.0, 0.0][q]),
            "tan" => match quarter {
                Some(1 | 3) => return Err(err("tan is not defined at this angle")),
                Some(_) => 0.0,
                None => into.tan(),
            },
            "asin" => x.asin() * out,
            "acos" => x.acos() * out,
            "atan" => x.atan() * out,
            "sinh" => x.sinh(),
            "cosh" => x.cosh(),
            "tanh" => x.tanh(),
            "ln" => x.ln(),
            "log" | "log10" => x.log10(),
            "log2" => x.log2(),
            "exp" => x.exp(),
            "sqrt" => x.sqrt(),
            "cbrt" => x.cbrt(),
            "abs" => x.abs(),
            "floor" => x.floor(),
            "ceil" => x.ceil(),
            "round" => x.round(),
            other => return Err(err(format!("unknown function `{other}`"))),
        })
    }
}

fn evaluate(line: &str, degrees: bool, ans: f64) -> Result<f64, ToolError> {
    let mut calc = Calc { rest: line, degrees, ans, depth: 0 };
    let value = calc.sum()?;
    if let Some(c) = calc.rest.trim().chars().next() {
        return Err(err(format!("unexpected `{c}`")));
    }
    if !value.is_finite() {
        return Err(err("the result is not a real number or is too large"));
    }
    Ok(value)
}

fn sci_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let degrees = pick(input, "angle", "degrees") == "degrees";
    let lines: Vec<&str> = text(input)?.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (mut ans, mut out) = (0.0, Vec::new());
    for line in &lines {
        ans = evaluate(line, degrees, ans).map_err(|e| if lines.len() > 1 { err(format!("`{line}`: {}", e.to_string().trim_start_matches("Invalid input: "))) } else { e })?;
        out.push(if lines.len() > 1 { format!("{line} = {}", plain(ans)) } else { plain(ans) });
    }
    Ok(ToolOutput::text_only(out.join("\n")).with_meta("result", plain(ans)))
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Simplified fraction; the denominator is always positive.
fn reduce(n: i128, d: i128) -> Option<(i128, i128)> {
    let g = gcd(n.unsigned_abs(), d.unsigned_abs()).max(1) as i128;
    let sign = if d < 0 { -1 } else { 1 };
    (d != 0).then_some(())?;
    Some(((n / g).checked_mul(sign)?, (d / g).checked_mul(sign)?))
}

/// Turns `-1.25` into 125/100 before simplifying.
fn decimal_fraction(raw: &str) -> Option<(i128, i128)> {
    let (sign, body) = raw.strip_prefix('-').map_or((1, raw), |r| (-1, r));
    let (whole, part) = body.split_once('.').unwrap_or((body, ""));
    if part.len() > 18 || (whole.is_empty() && part.is_empty()) || !whole.bytes().chain(part.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    reduce(format!("{whole}{part}").parse::<i128>().ok()? * sign, 10i128.pow(part.len() as u32))
}

tool! {
    FractionCalcTool, Calculators, "fraction-calc", "Fraction Calculator",
    "Add, subtract, multiply, and divide exact fractions, mixed numbers, and decimals. Put spaces around the operators.",
    keywords: ["fraction", "mixed number", "simplify", "add", "math", "decimal"],
    aliases: [],
    sample: "1/2 + 2 3/4 * (5/6 - 0.5)",
    inputs: [],
    output: MultilineText "Result",
    run: fraction_calc,
}

fn fraction_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?.trim();
    let token = Regex::new(r"^\s*(?:(\d+)\s+(\d+)/(\d+)|(\d+)/(\d+)|(\d*\.?\d+)|([-+*/()×÷−]))").map_err(failed)?;
    enum Token {
        Value((i128, i128)),
        Op(char),
    }
    let too_big = || err("the numbers are too large");
    let (mut rest, mut tokens) = (text, Vec::new());
    while !rest.trim().is_empty() {
        let c = token.captures(rest).ok_or_else(|| err(format!("cannot read `{}`", rest.trim())))?;
        let n = |i: usize| c[i].parse::<i128>().map_err(|_| too_big());
        let ratio = |n: i128, d: i128| if d == 0 { Err(err("a fraction cannot have 0 below the line")) } else { reduce(n, d).ok_or_else(too_big) };
        tokens.push(if c.get(1).is_some() {
            let d = n(3)?;
            Token::Value(ratio(n(1)?.checked_mul(d).and_then(|v| v.checked_add(n(2).ok()?)).ok_or_else(too_big)?, d)?)
        } else if c.get(4).is_some() {
            Token::Value(ratio(n(4)?, n(5)?)?)
        } else if let Some(d) = c.get(6) {
            Token::Value(decimal_fraction(d.as_str()).ok_or_else(too_big)?)
        } else {
            Token::Op(match &c[7] { "×" => '*', "÷" => '/', "−" => '-', op => op.chars().next().unwrap_or('+') })
        });
        rest = &rest[c[0].len()..];
    }
    // Two stacks; `~` is a leading minus.
    let (mut values, mut ops): (Vec<(i128, i128)>, Vec<char>) = (Vec::new(), Vec::new());
    let rank = |op: char| match op { '+' | '-' => 1, '*' | '/' => 2, '~' => 3, _ => 0 };
    let apply = |values: &mut Vec<(i128, i128)>, op: char| -> Result<(), ToolError> {
        let incomplete = || err("the expression is incomplete");
        let (c, d) = values.pop().ok_or_else(incomplete)?;
        if op == '~' {
            values.push((-c, d));
            return Ok(());
        }
        let (a, b) = values.pop().ok_or_else(incomplete)?;
        if op == '/' && c == 0 {
            return Err(err("cannot divide by zero"));
        }
        let cross = |x: i128, y: i128| x.checked_mul(y);
        let result = match op {
            '+' => cross(a, d).and_then(|x| x.checked_add(cross(c, b)?)).and_then(|n| reduce(n, cross(b, d)?)),
            '-' => cross(a, d).and_then(|x| x.checked_sub(cross(c, b)?)).and_then(|n| reduce(n, cross(b, d)?)),
            '*' => cross(a, c).and_then(|n| reduce(n, cross(b, d)?)),
            '/' => cross(a, d).and_then(|n| reduce(n, cross(b, c)?)),
            _ => return Err(err("a bracket is not closed")),
        };
        values.push(result.ok_or_else(too_big)?);
        Ok(())
    };
    let mut expect_value = true;
    for t in tokens {
        match t {
            Token::Value(v) if expect_value => {
                values.push(v);
                expect_value = false;
            }
            Token::Op('(') if expect_value => ops.push('('),
            Token::Op('-') if expect_value => ops.push('~'),
            Token::Op('+') if expect_value => {}
            Token::Op(')') if !expect_value => loop {
                match ops.pop() {
                    Some('(') => break,
                    Some(op) => apply(&mut values, op)?,
                    None => return Err(err("there is an extra closing bracket")),
                }
            },
            Token::Op(op @ ('+' | '-' | '*' | '/')) if !expect_value => {
                while ops.last().is_some_and(|last| rank(*last) >= rank(op)) {
                    apply(&mut values, ops.pop().unwrap_or(op))?;
                }
                ops.push(op);
                expect_value = true;
            }
            _ => return Err(err("two values or two operators are next to each other")),
        }
    }
    while let Some(op) = ops.pop() {
        apply(&mut values, op)?;
    }
    let (n, d) = values.pop().ok_or_else(|| err("the expression is incomplete"))?;
    let fraction = if d == 1 { n.to_string() } else { format!("{n}/{d}") };
    let mut rows = vec![("Fraction", fraction.clone())];
    if d > 1 && n.abs() > d {
        rows.push(("Mixed number", format!("{} {}/{d}", n / d, n.abs() % d)));
    }
    rows.push(("Decimal", plain(n as f64 / d as f64)));
    Ok(ToolOutput::text_only(report(&rows)).with_meta("fraction", fraction))
}

tool! {
    GcdLcmTool, Calculators, "gcd-lcm", "GCD & LCM Calculator",
    "Find the greatest common divisor and least common multiple of two or more whole numbers.",
    keywords: ["gcd", "lcm", "hcf", "divisor", "multiple", "math"],
    aliases: [],
    sample: "12, 18, 30",
    inputs: [],
    output: MultilineText "Result",
    run: gcd_lcm,
}

fn gcd_lcm(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let numbers: Vec<u128> = text(input)?
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok().filter(|n| *n > 0).ok_or_else(|| err(format!("`{s}` is not a positive whole number"))))
        .collect::<Result<_, _>>()?;
    if numbers.len() < 2 {
        return Err(err("enter at least two numbers"));
    }
    let g = numbers.iter().copied().fold(0, gcd);
    let l = numbers.iter().try_fold(1u128, |l, n| (l / gcd(l, *n)).checked_mul(*n));
    Ok(ToolOutput::text_only(report(&[("GCD", g.to_string()), ("LCM", l.map_or("too large to show".into(), |l| l.to_string()))])).with_meta("gcd", g.to_string()))
}

tool! {
    PrimeCheckTool, Calculators, "prime-check", "Prime Checker & Factorizer",
    "Check whether a whole number is prime, break it into prime factors, and find the primes on either side. Handles numbers up to 18 quintillion.",
    keywords: ["prime", "factor", "factorize", "divisors", "math", "number theory"],
    aliases: [],
    sample: "360",
    inputs: [],
    output: MultilineText "Result",
    run: prime_check,
}

fn mul_mod(a: u64, b: u64, m: u64) -> u64 {
    (a as u128 * b as u128 % m as u128) as u64
}

/// Miller-Rabin with bases proven sufficient for every 64-bit number.
fn is_prime(n: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if n < 2 {
        return false;
    }
    if let Some(p) = BASES.iter().find(|p| n % **p == 0) {
        return n == *p;
    }
    let shift = (n - 1).trailing_zeros();
    BASES.iter().all(|base| {
        let (mut x, mut b, mut e) = (1, *base, (n - 1) >> shift);
        while e > 0 {
            if e & 1 == 1 {
                x = mul_mod(x, b, n);
            }
            b = mul_mod(b, b, n);
            e >>= 1;
        }
        x == 1 || (0..shift).any(|_| {
            let hit = x == n - 1;
            x = mul_mod(x, x, n);
            hit
        })
    })
}

/// Pollard's rho, falling back to another sequence when one finds nothing.
fn factorise(n: u64, out: &mut Vec<u64>) {
    if n < 2 {
        return;
    }
    if is_prime(n) {
        return out.push(n);
    }
    if let Some(p) = [2, 3, 5, 7, 11, 13].into_iter().find(|p| n % p == 0) {
        out.push(p);
        return factorise(n / p, out);
    }
    for c in 1.. {
        let step = |x: u64| ((x as u128 * x as u128 + c as u128) % n as u128) as u64;
        let (mut slow, mut fast, mut d) = (2, 2, 1);
        while d == 1 {
            slow = step(slow);
            fast = step(step(fast));
            d = gcd(slow.abs_diff(fast) as u128, n as u128) as u64;
        }
        if d != n {
            factorise(d, out);
            return factorise(n / d, out);
        }
    }
}

fn prime_check(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let raw = text(input)?.trim().replace([',', '_', ' '], "");
    let n: u64 = raw.parse().ok().filter(|n| *n > 0).ok_or_else(|| err(format!("`{raw}` must be a whole number from 1 to {}", u64::MAX)))?;
    let mut factors = Vec::new();
    factorise(n, &mut factors);
    factors.sort_unstable();
    let mut powers: Vec<(u64, u32)> = Vec::new();
    for f in factors {
        match powers.last_mut() {
            Some((p, e)) if *p == f => *e += 1,
            _ => powers.push((f, 1)),
        }
    }
    let prime = is_prime(n);
    let none = || "none".to_string();
    let rows = [
        ("Prime", if prime { "yes" } else { "no" }.to_string()),
        ("Factors", if n == 1 { none() } else { powers.iter().map(|(p, e)| if *e > 1 { format!("{p}^{e}") } else { p.to_string() }).collect::<Vec<_>>().join(" × ") }),
        ("Number of divisors", powers.iter().map(|(_, e)| *e as u64 + 1).product::<u64>().to_string()),
        ("Previous prime", (2..n).rev().find(|p| is_prime(*p)).map_or_else(none, |p| p.to_string())),
        ("Next prime", (n..=u64::MAX).skip(1).take(2000).find(|p| is_prime(*p)).map_or_else(|| "beyond the supported range".into(), |p| p.to_string())),
    ];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("prime", prime.to_string()))
}

const ROMAN: [(u32, &str); 13] =
    [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];

fn to_roman(mut n: u32) -> String {
    let mut out = String::new();
    for (value, letters) in ROMAN {
        while n >= value {
            out.push_str(letters);
            n -= value;
        }
    }
    out
}

tool! {
    RomanNumeralsTool, Calculators, "roman-numerals", "Roman Numeral Converter",
    "Convert numbers from 1 to 3999 to Roman numerals and back. The direction is detected, and badly formed numerals such as IIX are rejected.",
    keywords: ["roman", "numerals", "convert", "mcmxcix", "numbers"],
    aliases: [],
    sample: "2027",
    inputs: [],
    output: MultilineText "Result",
    run: roman_numerals,
}

fn roman_numerals(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let convert = |raw: &str| -> Result<String, ToolError> {
        if raw.bytes().all(|b| b.is_ascii_digit()) {
            return raw.parse().ok().filter(|n| (1..=3999).contains(n)).map(to_roman).ok_or_else(|| err(format!("{raw} must be from 1 to 3999")));
        }
        let upper = raw.to_uppercase();
        let (mut rest, mut total) = (upper.as_str(), 0);
        for (value, letters) in ROMAN {
            while let Some(next) = rest.strip_prefix(letters) {
                total += value;
                rest = next;
            }
        }
        // Writing it back catches numerals that only look right.
        if rest.is_empty() && total <= 3999 && to_roman(total) == upper { Ok(total.to_string()) } else { Err(err(format!("`{raw}` is not a valid Roman numeral"))) }
    };
    let out: Result<Vec<String>, ToolError> = text(input)?.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).map(convert).collect();
    Ok(ToolOutput::text_only(out?.join("\n")))
}

tool! {
    NumberToWordsTool, Calculators, "number-to-words", "Number to Words",
    "Write a number in English words, as an ordinal (twenty-first), or as an amount for a cheque.",
    keywords: ["number", "words", "spell", "cheque", "check", "ordinal", "english"],
    aliases: [],
    sample: "1234.56",
    inputs: [choice("style", "Style", "How to write the number", &["words", "ordinal", "cheque"])],
    output: MultilineText "Words",
    run: number_to_words,
}

fn number_words(n: u64) -> String {
    const SMALL: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen",
        "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    const SCALES: [&str; 7] = ["", " thousand", " million", " billion", " trillion", " quadrillion", " quintillion"];
    let below_thousand = |n: u64| {
        let mut parts = Vec::new();
        if n >= 100 {
            parts.push(format!("{} hundred", SMALL[(n / 100) as usize]));
        }
        match n % 100 {
            0 => {}
            r @ 1..=19 => parts.push(SMALL[r as usize].into()),
            r if r % 10 == 0 => parts.push(TENS[(r / 10) as usize].into()),
            r => parts.push(format!("{}-{}", TENS[(r / 10) as usize], SMALL[(r % 10) as usize])),
        }
        parts.join(" ")
    };
    if n == 0 {
        return SMALL[0].into();
    }
    let groups = (0..SCALES.len()).rev().map(|i| (n / 1000u64.pow(i as u32) % 1000, SCALES[i])).filter(|(g, _)| *g > 0);
    groups.map(|(g, scale)| format!("{}{scale}", below_thousand(g))).collect::<Vec<_>>().join(" ")
}

fn number_to_words(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let raw = text(input)?.trim().replace([',', '_', ' '], "");
    let (negative, body) = raw.strip_prefix('-').map_or((false, raw.as_str()), |r| (true, r));
    let (whole, decimals) = body.split_once('.').unwrap_or((body, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let n: u64 = Some(whole).filter(|w| digits(w) && digits(decimals)).and_then(|w| w.parse().ok()).ok_or_else(|| err(format!("`{raw}` must be a number below 18 quintillion")))?;
    let minus = if negative { "minus " } else { "" };
    let out = match pick(input, "style", "words") {
        "words" if decimals.is_empty() => format!("{minus}{}", number_words(n)),
        "words" => format!("{minus}{} point {}", number_words(n), decimals.bytes().map(|b| number_words((b - b'0') as u64)).collect::<Vec<_>>().join(" ")),
        "cheque" => {
            if negative || decimals.len() > 2 {
                return Err(err("a cheque needs a positive amount with at most two decimals"));
            }
            let words = number_words(n);
            format!("{}{} and {decimals:0<2}/100", words[..1].to_uppercase(), &words[1..])
        }
        "ordinal" => {
            if negative || !decimals.is_empty() {
                return Err(err("ordinals need a whole number"));
            }
            let words = number_words(n);
            let split = words.rfind([' ', '-']).map_or(0, |i| i + 1);
            let (head, last) = words.split_at(split);
            let last = match last {
                "one" => "first".into(),
                "two" => "second".into(),
                "three" => "third".into(),
                "five" => "fifth".into(),
                "eight" => "eighth".into(),
                "nine" => "ninth".into(),
                "twelve" => "twelfth".into(),
                other => other.strip_suffix('y').map_or_else(|| format!("{other}th"), |stem| format!("{stem}ieth")),
            };
            format!("{head}{last}")
        }
        other => return unsupported("style", other),
    };
    Ok(ToolOutput::text_only(out))
}

tool! {
    RandomNumberTool, Calculators, "random-number", "Random Number Generator",
    "Draw fair random whole numbers from your device's secure generator, with or without repeats. Good for dice, draws, and raffles.",
    keywords: ["random", "number", "dice", "lottery", "raffle", "generator"],
    aliases: [("dice-roll", "Roll six-sided dice", [("min", "1"), ("max", "6")])],
    sample: "",
    inputs: [
        number("min", "Smallest", "Lowest number that can appear", Some("1")),
        number("max", "Largest", "Highest number that can appear", Some("100")),
        number("count", "How Many", "1 to 10,000", Some("1")),
        choice("repeats", "Allow Repeats", "`no` draws each number at most once", &["yes", "no"]),
        choice("order", "Order", "As drawn or smallest first", &["drawn", "sorted"]),
    ],
    output: MultilineText "Numbers",
    run: random_number,
}

fn random_number(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    const EDGE: i64 = 1_000_000_000_000_000;
    let (min, max) = (int(input, "min", 1, -EDGE, EDGE)?, int(input, "max", 100, -EDGE, EDGE)?);
    let count = int(input, "count", 1, 1, 10_000)?;
    if min > max {
        return Err(err("the smallest number is larger than the largest"));
    }
    let range = (max - min + 1) as u64;
    let unique = param(input, "repeats") == "no";
    if unique && count as u64 > range {
        return Err(err(format!("only {range} different numbers are possible")));
    }
    let mut numbers = Vec::new();
    if unique {
        // Floyd's sampling needs no retries; the shuffle afterwards removes its ordering bias.
        let mut seen = HashSet::new();
        for top in range - count as u64..range {
            let pick = random_below(top + 1);
            let pick = if seen.insert(pick) { pick } else { seen.insert(top); top };
            numbers.push(min + pick as i64);
        }
        shuffle(&mut numbers);
    } else {
        numbers.extend((0..count).map(|_| min + random_below(range) as i64));
    }
    if param(input, "order") == "sorted" {
        numbers.sort_unstable();
    }
    let sum: i128 = numbers.iter().map(|n| *n as i128).sum();
    Ok(ToolOutput::text_only(numbers.iter().map(i64::to_string).collect::<Vec<_>>().join("\n")).with_meta("sum", sum.to_string()))
}

/// Fisher-Yates shuffle.
pub fn shuffle<T>(items: &mut [T]) {
    for i in (1..items.len()).rev() {
        items.swap(i, random_below(i as u64 + 1) as usize);
    }
}

tool! {
    BmiCalcTool, Calculators, "bmi-calc", "BMI Calculator",
    "Calculate body mass index in metric or imperial units with the World Health Organization adult ranges. A rough screening figure, not a diagnosis, and not for children.",
    keywords: ["bmi", "body mass index", "weight", "height", "health"],
    aliases: [],
    sample: "",
    inputs: [
        choice("units", "Units", "Kilograms and centimetres, or pounds and inches", &["metric", "imperial"]),
        number("weight", "Weight", "In kg or lb", Some("70")),
        number("height", "Height", "In cm or inches (5 ft 9 in is 69)", Some("175")),
    ],
    output: MultilineText "Result",
    run: bmi_calc,
}

fn bmi_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let imperial = param(input, "units") == "imperial";
    let (kg, cm, unit) = if imperial { (0.45359237, 2.54, "lb") } else { (1.0, 1.0, "kg") };
    let weight = num(input, "weight", 70.0, 1.0, 1500.0)? * kg;
    let metres = num(input, "height", 175.0, 10.0, 300.0)? * cm / 100.0;
    let bmi = weight / (metres * metres);
    let range = match bmi {
        b if b < 18.5 => "underweight",
        b if b < 25.0 => "healthy weight",
        b if b < 30.0 => "overweight",
        _ => "obesity",
    };
    let at = |bmi: f64| bmi * metres * metres / kg;
    let rows = [("BMI", format!("{bmi:.1}")), ("Adult range", range.into()), ("Healthy weight", format!("{:.1} to {:.1} {unit} at this height", at(18.5), at(24.9)))];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("bmi", format!("{bmi:.1}")))
}

tool! {
    GpaCalcTool, Calculators, "gpa-calc", "GPA Calculator",
    "Work out a credit-weighted grade point average on the US 4.0 scale from `Course, Grade, Credits` lines. Grades can be letters or points.",
    keywords: ["gpa", "grade", "average", "college", "credits", "school"],
    aliases: [],
    sample: "Calculus, A-, 4\nHistory, B+, 3\nBiology, 3.5, 4",
    inputs: [choice("a_plus", "A+ Is Worth", "Most schools count A+ as 4.0", &["4.0", "4.3"])],
    output: MultilineText "GPA",
    run: gpa_calc,
}

fn gpa_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let top: f64 = if param(input, "a_plus") == "4.3" { 4.3 } else { 4.0 };
    let (mut points, mut credits, mut courses) = (0.0, 0.0, 0);
    for line in text(input)?.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut cells = line.rsplitn(3, ',').map(str::trim);
        let (Some(credit), Some(grade)) = (cells.next(), cells.next()) else {
            return Err(err(format!("line `{line}` must be `Course, Grade, Credits`")));
        };
        let credit: f64 = credit.parse().ok().filter(|c| (0.0..=1000.0).contains(c)).ok_or_else(|| err(format!("`{credit}` is not a number of credits")))?;
        let value = match grade.to_uppercase().replace('−', "-").as_str() {
            "A+" => top,
            "A" => 4.0,
            "A-" => 3.7,
            "B+" => 3.3,
            "B" => 3.0,
            "B-" => 2.7,
            "C+" => 2.3,
            "C" => 2.0,
            "C-" => 1.7,
            "D+" => 1.3,
            "D" => 1.0,
            "D-" => 0.7,
            "F" => 0.0,
            other => other.parse::<f64>().ok().filter(|g| (0.0..=top).contains(g)).ok_or_else(|| err(format!("`{grade}` is not a letter grade or a number from 0 to {top:.1}")))?,
        };
        points += value * credit;
        credits += credit;
        courses += 1;
    }
    if credits == 0.0 {
        return Err(err("the credits add up to zero"));
    }
    let gpa = points / credits;
    let rows = [("GPA", format!("{gpa:.2}")), ("Credits", plain(credits)), ("Grade points", plain(points)), ("Courses", courses.to_string())];
    Ok(ToolOutput::text_only(report(&rows)).with_meta("gpa", format!("{gpa:.2}")))
}

tool! {
    RatioCalcTool, Calculators, "ratio-calc", "Ratio Calculator",
    "Simplify a ratio such as `1920:1080`, or find the missing value in a proportion such as `16:9 = x:1080`.",
    keywords: ["ratio", "proportion", "simplify", "aspect ratio", "scale"],
    aliases: [("aspect-ratio", "Simplify or scale an aspect ratio", [])],
    sample: "16:9 = x:1080",
    inputs: [],
    output: MultilineText "Result",
    run: ratio_calc,
}

fn ratio_calc(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let text = text(input)?.trim();
    let terms = |side: &str| -> Vec<String> { side.split(':').map(|t| t.trim().to_lowercase()).collect() };
    let value = |t: &str| decimal_fraction(t).filter(|(n, _)| *n > 0).ok_or_else(|| err(format!("`{t}` must be a positive number")));
    let too_big = || err("the numbers are too large");
    let Some((left, right)) = text.split_once('=') else {
        let parts: Vec<(i128, i128)> = terms(text).iter().map(|t| value(t)).collect::<Result<_, _>>()?;
        if parts.len() < 2 {
            return Err(err("write a ratio such as 1920:1080"));
        }
        // Bring every part to whole numbers, then divide by what they share.
        let scale = parts.iter().try_fold(1i128, |l, (_, d)| (l / gcd(l as u128, *d as u128) as i128).checked_mul(*d)).ok_or_else(too_big)?;
        let whole: Vec<i128> = parts.iter().map(|(n, d)| (scale / d).checked_mul(*n)).collect::<Option<_>>().ok_or_else(too_big)?;
        let shared = whole.iter().fold(0, |g, n| gcd(g, *n as u128)) as i128;
        let simple = whole.iter().map(|n| (n / shared).to_string()).collect::<Vec<_>>().join(":");
        let mut rows = vec![("Simplified", simple.clone())];
        if let [a, b] = whole.as_slice() {
            rows.push(("As 1:n", format!("1:{}", plain(*b as f64 / *a as f64))));
            rows.push(("As n:1", format!("{}:1", plain(*a as f64 / *b as f64))));
        }
        return Ok(ToolOutput::text_only(report(&rows)).with_meta("ratio", simple));
    };
    let all: Vec<String> = terms(left).into_iter().chain(terms(right)).collect();
    if all.len() != 4 || all.iter().filter(|t| ["x", "?"].contains(&t.as_str())).count() != 1 {
        return Err(err("write a proportion with one unknown, such as 16:9 = x:1080"));
    }
    let missing = all.iter().position(|t| ["x", "?"].contains(&t.as_str())).unwrap_or(0);
    // In a:b = c:d, a*d equals b*c.
    let (up1, up2, down) = match missing { 0 => (1, 2, 3), 1 => (0, 3, 2), 2 => (0, 3, 1), _ => (1, 2, 0) };
    let ((a, b), (c, d), (e, f)) = (value(&all[up1])?, value(&all[up2])?, value(&all[down])?);
    let product = |list: [i128; 3]| list.iter().try_fold(1i128, |p, n| p.checked_mul(*n)).ok_or_else(too_big);
    let (n, d) = reduce(product([a, c, f])?, product([b, d, e])?).ok_or_else(too_big)?;
    let x = plain(n as f64 / d as f64);
    let filled: Vec<&str> = all.iter().enumerate().map(|(i, t)| if i == missing { x.as_str() } else { t.as_str() }).collect();
    Ok(ToolOutput::text_only(format!("x = {x}\n{}:{} = {}:{}", filled[0], filled[1], filled[2], filled[3])).with_meta("x", x.clone()))
}

tool! {
    QuadraticSolverTool, Calculators, "quadratic-solver", "Quadratic Equation Solver",
    "Solve ax² + bx + c = 0 for real or complex roots, and find the discriminant and turning point.",
    keywords: ["quadratic", "equation", "roots", "algebra", "parabola", "solver"],
    aliases: [],
    sample: "",
    inputs: [
        number("a", "a", "Coefficient of x²", Some("1")),
        number("b", "b", "Coefficient of x", Some("-3")),
        number("c", "c", "Constant", Some("2")),
    ],
    output: MultilineText "Solution",
    run: quadratic,
}

fn quadratic(input: &ToolInput) -> Result<ToolOutput, ToolError> {
    let get = |key, default| num(input, key, default, -1e100, 1e100);
    let (a, b, c) = (get("a", 1.0)?, get("b", -3.0)?, get("c", 2.0)?);
    if a == 0.0 {
        if b == 0.0 {
            return Err(err("a and b cannot both be zero"));
        }
        return Ok(ToolOutput::text_only(format!("x = {}\nThis is a linear equation because a is 0.", plain(-c / b))));
    }
    let discriminant = b * b - 4.0 * a * c;
    let middle = -b / (2.0 * a);
    let roots = if discriminant > 0.0 {
        // Avoids subtracting two nearly equal numbers, which would lose digits.
        let q = -0.5 * (b + discriminant.sqrt().copysign(b));
        let (x1, x2) = (q / a, c / q);
        format!("x = {} or x = {}", plain(x1.min(x2)), plain(x1.max(x2)))
    } else if discriminant == 0.0 {
        format!("x = {} (one repeated root)", plain(middle))
    } else {
        let imaginary = (-discriminant).sqrt() / (2.0 * a.abs());
        format!("x = {} ± {}i (no real roots)", plain(middle), plain(imaginary))
    };
    let turning = format!("({}, {})", plain(middle), plain(c - b * b / (4.0 * a)));
    Ok(ToolOutput::text_only(report(&[("Roots", roots), ("Discriminant", plain(discriminant)), ("Turning point", turning)])))
}

#[cfg(test)]
mod tests {
    use crate::tools::util::testing::*;

    #[test]
    fn dates() {
        has("date-diff", "", &[("start", "2000-02-29"), ("end", "2027-01-01")], &["26 years, 10 months, 3 days", "9,803", "2027-02-28, number 27, in 58 days"]);
        // January 2027 has 21 weekdays; two of these holidays fall on weekdays.
        has("working-days", "", &[("start", "2027-01-01"), ("end", "2027-01-31"), ("holidays", "2027-01-01, 2027-01-02, 2027-01-18")], &["Working days     : 19 "]);
        has("date-diff", "", &[("start", "2027-01-02"), ("end", "2027-01-03")], &["Working days     : 0 "]);
        has("age-calc", "", &[("start", "1990-05-05")], &["years"]);
        bad("date-diff", "", &[("start", "01/02/2027")]);

        assert!(out("date-add", "", &[("date", "2027-01-31"), ("amount", "1"), ("unit", "months")]).starts_with("2027-02-28\nSunday, 28 days"));
        assert!(out("date-add", "", &[("date", "2027-01-01"), ("amount", "-3"), ("unit", "working-days"), ("holidays", "2026-12-25")]).starts_with("2026-12-29"));
        assert!(out("date-add", "", &[("date", "2027-01-01"), ("amount", "5"), ("unit", "working-days")]).starts_with("2027-01-08"));
        bad("date-add", "", &[("date", "2027-02-30")]);
        bad("date-add", "", &[("amount", "4000000"), ("unit", "years")]);
    }

    #[test]
    fn zones_and_durations() {
        let zones = [("from", "new york"), ("to", "Europe/London, Asia/Kolkata")];
        has("time-zone", "2027-07-01 20:30", &zones, &["America/New_York : Thu 2027-07-01 20:30 UTC-04:00", "Fri 2027-07-02 01:30 UTC+01:00 (next day)", "06:00 UTC+05:30"]);
        has("time-zone", "2027-01-01T00:00:00Z", &zones, &["2026-12-31 19:00 UTC-05:00"]);
        has("time-zone", "2027-03-14 02:30", &zones, &["Note: clocks change"]);
        has("time-zone", "now", &[], &["UTC"]);
        bad("time-zone", "2027-01-01 09:00", &[("from", "Atlantis")]);
        bad("time-zone", "noon", &[]);

        has("duration-calc", "1h 30m + 45m\n02:15\n- 10 min", &[], &["0d 4h 20m 0s", "4:20:00", "4.3333", "15600"]);
        has("duration-calc", "1:00 - 1.5h", &[], &["-0:30:00"]);
        bad("duration-calc", "1 parsec", &[]);
    }

    #[test]
    fn expressions() {
        for (expression, expected) in [
            ("2 + 3 * 4^2", "50"), ("-2^2", "-4"), ("2^3^2", "512"), ("2^-1", "0.5"), ("0.1 + 0.2", "0.3"), ("sin(30) + cos(180)", "-0.5"), ("2pi", "6.28318530718"),
            ("3(4+1)!", "360"), ("10 % 4 - -1", "3"), ("log(1000) + ln(e)", "4"), ("1e3/8", "125"), ("2e", "5.436563656918"), ("sqrt(16) 2", ""),
        ] {
            if expected.is_empty() { bad("calc", expression, &[]) } else { assert_eq!(out("calc", expression, &[]), expected, "{expression}") }
        }
        assert_eq!(out("sci-calc", "2*3\nans+1", &[]), "2*3 = 6\nans+1 = 7");
        for broken in ["1/0", "sqrt(-1)", "(1", "1+", "foo(1)", "tan(90)", "171!", "1 $ 2"] {
            bad("sci-calc", broken, &[]);
        }
        bad("sci-calc", &"(".repeat(100_000), &[]);
        bad("sci-calc", &"2^".repeat(100_000), &[]);

        has("fraction-calc", "1/2 + 2 3/4 * (5/6 - 0.5)", &[], &["17/12", "1 5/12", "1.41666"]);
        has("fraction-calc", "-1/2 / 1/4", &[], &["Fraction : -2\n"]);
        has("fraction-calc", "3/4 - 1 3/4", &[], &["-1"]);
        for broken in ["1/0", "1/2 +", "(1/2", "1/2)", "1/2 / (1 - 1)", "x"] {
            bad("fraction-calc", broken, &[]);
        }
    }

    #[test]
    fn number_theory_and_words() {
        assert_eq!(out("gcd-lcm", "12, 18 30", &[]), "GCD : 6\nLCM : 180");
        bad("gcd-lcm", "12", &[]);
        bad("gcd-lcm", "12 0", &[]);
        has("prime-check", "360", &[], &["2^3 × 3^2 × 5", "divisors : 24", "359", "367"]);
        has("prime-check", "18446744073709551557", &[], &["Prime              : yes", "beyond"]);
        has("prime-check", "18446744030759878681", &[], &["4294967291^2"]);
        has("prime-check", "1", &[], &["no", "Next prime         : 2"]);
        bad("prime-check", "0", &[]);

        assert_eq!(out("roman-numerals", "1999, 4 mmxxvii", &[]), "MCMXCIX\nIV\n2027");
        bad("roman-numerals", "IIX", &[]);
        bad("roman-numerals", "4000", &[]);
        assert_eq!(out("number-to-words", "1,000,021.05", &[]), "one million twenty-one point zero five");
        assert_eq!(out("number-to-words", "120", &[("style", "ordinal")]), "one hundred twentieth");
        assert_eq!(out("number-to-words", "42", &[("style", "ordinal")]), "forty-second");
        assert_eq!(out("number-to-words", "1234.5", &[("style", "cheque")]), "One thousand two hundred thirty-four and 50/100");
        bad("number-to-words", "12x", &[]);
    }

    #[test]
    fn random_draws() {
        let draw = out("random-number", "", &[("min", "-2"), ("max", "2"), ("count", "5"), ("repeats", "no"), ("order", "sorted")]);
        assert_eq!(draw, "-2\n-1\n0\n1\n2");
        assert!(out("dice-roll", "", &[("count", "500")]).lines().all(|n| (1..=6).contains(&n.parse::<i32>().unwrap())));
        bad("random-number", "", &[("min", "5"), ("max", "1")]);
        bad("random-number", "", &[("max", "3"), ("count", "4"), ("repeats", "no")]);
    }

    #[test]
    fn everyday_math() {
        has("bmi-calc", "", &[], &["22.9", "healthy weight", "56.7 to 76.3 kg"]);
        has("bmi-calc", "", &[("units", "imperial"), ("weight", "200"), ("height", "69")], &["29.5", "overweight"]);
        bad("bmi-calc", "", &[("height", "0")]);
        has("gpa-calc", "Calc, advanced, A-, 4\nHistory, B+, 3\nBio, 3.5, 4", &[], &["GPA          : 3.52"]);
        bad("gpa-calc", "Math, Z, 3", &[]);
        has("ratio-calc", "1920:1080", &[], &["16:9", "1:0.5625"]);
        has("ratio-calc", "0.5:1.5:2", &[], &["1:3:4"]);
        has("aspect-ratio", "16:9 = x:1080", &[], &["x = 1920"]);
        has("ratio-calc", "3:4 = 7.5:?", &[], &["x = 10"]);
        bad("ratio-calc", "1:0", &[]);
        bad("ratio-calc", "1:2 = 3:4", &[]);
        has("quadratic-solver", "", &[], &["x = 1 or x = 2", "(1.5, -0.25)"]);
        has("quadratic-solver", "", &[("b", "1e8"), ("c", "1")], &["x = -100000000 or x = -1e-8"]);
        has("quadratic-solver", "", &[("b", "2"), ("c", "5")], &["-1 ± 2i"]);
        has("quadratic-solver", "", &[("a", "0"), ("b", "2"), ("c", "-4")], &["x = 2"]);
        bad("quadratic-solver", "", &[("a", "0"), ("b", "0")]);
        has("unit-convert", "1", &[("category", "area"), ("from", "ha")], &["10000", "2.471"]);
        has("unit-convert", "1", &[("category", "volume"), ("from", "gal")], &["3.785411784", "Gallons (US)"]);
        bad("unit-convert", "1", &[("category", "volume"), ("from", "km")]);
    }
}
