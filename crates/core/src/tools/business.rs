use crate::tool::{
    FieldKind, FieldSpec, Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata, ToolOutput,
    ToolSchema,
};

pub struct MarginCalcTool;

impl Tool for MarginCalcTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "margin-calc",
            name: "Profit Margin, Markup & ROI",
            category: ToolCategory::Business,
            description: "Calculate gross profit, profit margin %, markup %, and ROI from unit cost, revenue, and ad/marketing spend.",
            keywords: &["margin", "markup", "profit", "roi", "roas", "pricing", "business"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("cost", "Cost (COGS)", "Unit or total cost", FieldKind::Number, true, Some("40")),
                FieldSpec::new("revenue", "Selling Price / Revenue", "Sale price or total revenue", FieldKind::Number, true, Some("100")),
                FieldSpec::new("ad_spend", "Marketing / Ad Spend (optional)", "Optional ad spend for ROAS", FieldKind::Number, false, Some("20")),
            ],
            outputs: vec![FieldSpec::new("text", "Profitability Report", "Gross profit, margin, markup, ROI, ROAS", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let cost = input.param_f64("cost", 40.0)?;
        let rev = input.param_f64("revenue", 100.0)?;
        let ad = input.param_f64("ad_spend", 0.0)?;
        let gross = rev - cost;
        let net = gross - ad;
        let margin = if rev != 0.0 { (gross / rev) * 100.0 } else { 0.0 };
        let markup = if cost != 0.0 { (gross / cost) * 100.0 } else { 0.0 };
        let total_invested = cost + ad;
        let roi = if total_invested != 0.0 { (net / total_invested) * 100.0 } else { 0.0 };
        let roas = if ad > 0.0 { format!("{:.2}x", rev / ad) } else { "N/A".into() };

        let out = format!(
            "Revenue       : ${rev:.2}\nCost (COGS)   : ${cost:.2}\nAd Spend      : ${ad:.2}\n----------------------------\nGross Profit  : ${gross:.2}\nNet Profit    : ${net:.2}\nGross Margin  : {margin:.2}%\nMarkup        : {markup:.2}%\nROI           : {roi:.2}%\nROAS          : {roas}"
        );
        Ok(ToolOutput::text_only(out)
            .with_meta("margin_pct", format!("{margin:.2}%"))
            .with_meta("roi_pct", format!("{roi:.2}%")))
    }
}

pub struct LoanCalcTool;

impl Tool for LoanCalcTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "loan-calc",
            name: "Loan / Mortgage / EMI Calculator",
            category: ToolCategory::Business,
            description: "Calculate monthly EMI payments, total interest paid, and total repayment for mortgages or business loans.",
            keywords: &["loan", "mortgage", "emi", "interest", "amortization", "finance"],
            aliases: &[],
            supports_stdin: false,
            heavy_native: false,
            sample_input: "",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("principal", "Loan Principal", "Borrowed amount", FieldKind::Number, true, Some("250000")),
                FieldSpec::new("annual_rate", "Annual Interest Rate (%)", "APR percentage (e.g. 6.5)", FieldKind::Number, true, Some("6.5")),
                FieldSpec::new("years", "Loan Term (Years)", "Repayment duration in years", FieldKind::Number, true, Some("30")),
            ],
            outputs: vec![FieldSpec::new("text", "Loan Schedule Summary", "Monthly EMI, total interest, and total repayment", FieldKind::MultilineText, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let p = input.param_f64("principal", 250_000.0)?;
        let apr = input.param_f64("annual_rate", 6.5)?;
        let years = input.param_f64("years", 30.0)?;
        if p <= 0.0 || years <= 0.0 || apr < 0.0 {
            return Err(ToolError::InvalidInput("principal and years must be positive, rate >= 0".into()));
        }
        let n = (years * 12.0).round();
        let r = (apr / 100.0) / 12.0;
        let monthly = if r == 0.0 {
            p / n
        } else {
            let pow = (1.0 + r).powf(n);
            p * (r * pow) / (pow - 1.0)
        };
        let total_paid = monthly * n;
        let total_interest = total_paid - p;
        let out = format!(
            "Principal       : ${p:.2}\nAPR             : {apr:.2}%\nTerm            : {years:.1} years ({:.0} months)\n-------------------------------\nMonthly Payment : ${monthly:.2}\nTotal Interest  : ${total_interest:.2}\nTotal Repayment : ${total_paid:.2}",
            n
        );
        Ok(ToolOutput::text_only(out).with_meta("monthly_payment", format!("${monthly:.2}")))
    }
}

pub struct InvoiceGenTool;

impl Tool for InvoiceGenTool {
    fn metadata(&self) -> ToolMetadata {
        ToolMetadata {
            id: "invoice-gen",
            name: "Invoice & Business Document Builder",
            category: ToolCategory::Business,
            description: "Generate printable invoices, receipts, quotes, purchase orders, credit notes, and packing slips from line items (`Description, Qty, Unit Price`), with tax and discount.",
            keywords: &["invoice", "receipt", "quote", "billing", "business", "html", "purchase order", "credit note", "packing slip", "proforma", "bill"],
            aliases: &[
                ToolAlias { id: "receipt-gen", description: "Generate a printable HTML receipt", preset_params: &[("doc", "receipt"), ("invoice_no", "REC-001")] },
                ToolAlias { id: "quote-gen", description: "Generate a printable HTML quote", preset_params: &[("doc", "quote"), ("invoice_no", "QUO-001")] },
                ToolAlias { id: "proforma-invoice", description: "Generate a printable proforma invoice", preset_params: &[("doc", "proforma"), ("invoice_no", "PRO-001")] },
                ToolAlias { id: "bill-gen", description: "Generate a printable bill", preset_params: &[("doc", "bill"), ("invoice_no", "BILL-001")] },
                ToolAlias { id: "credit-note", description: "Generate a printable credit note", preset_params: &[("doc", "credit-note"), ("invoice_no", "CN-001")] },
                ToolAlias { id: "purchase-order", description: "Generate a printable purchase order", preset_params: &[("doc", "purchase-order"), ("invoice_no", "PO-001")] },
                ToolAlias { id: "packing-slip", description: "Generate a printable packing slip without prices", preset_params: &[("doc", "packing-slip"), ("invoice_no", "PS-001")] },
            ],
            supports_stdin: true,
            heavy_native: false,
            sample_input: "Rust Core Architecture, 1, 2400\nLeptos WASM UI Polish, 2, 650\nCI/CD & Docs Setup, 1, 400",
        }
    }

    fn schema(&self) -> ToolSchema {
        ToolSchema {
            inputs: vec![
                FieldSpec::new("doc", "Document", "Type of document", FieldKind::Select { options: ["invoice", "receipt", "quote", "proforma", "bill", "credit-note", "purchase-order", "packing-slip"].map(String::from).to_vec() }, false, Some("invoice")),
                FieldSpec::new("from", "From (Sender)", "Your business or name", FieldKind::Text, false, Some("FerrisKit Studio")),
                FieldSpec::new("to", "Bill To (Client)", "Client name", FieldKind::Text, false, Some("Acme Corp")),
                FieldSpec::new("invoice_no", "Document #", "Number printed on the document", FieldKind::Text, false, Some("INV-2027-001")),
                FieldSpec::new("discount_pct", "Discount %", "Taken off the subtotal before tax", FieldKind::Number, false, Some("0")),
                FieldSpec::new("tax_pct", "Tax %", "Sales tax / VAT percentage", FieldKind::Number, false, Some("10")),
                FieldSpec::new("currency", "Currency Symbol", "e.g. $, €, £, ₹", FieldKind::Text, false, Some("$")),
            ],
            outputs: vec![FieldSpec::new("html", "Printable Document", "Rendered HTML preview", FieldKind::HtmlPreview, true, None)],
        }
    }

    fn execute(&self, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let from = escape_html(input.param("from").unwrap_or("FerrisKit Studio"));
        let to = escape_html(input.param("to").unwrap_or("Client"));
        let inv_no = escape_html(input.param("invoice_no").unwrap_or("INV-001"));
        let tax_pct = input.param_f64("tax_pct", 0.0)?;
        let discount_pct = input.param_f64("discount_pct", 0.0)?;
        if !(0.0..=100.0).contains(&discount_pct) || !tax_pct.is_finite() {
            return Err(ToolError::InvalidInput("the discount must be from 0 to 100 and the tax a number".into()));
        }
        let (title, recipient, total_label) = match input.param("doc").unwrap_or("invoice") {
            "invoice" => ("Invoice", "Bill To", "Total Due"),
            "receipt" => ("Receipt", "Received From", "Total Paid"),
            "quote" => ("Quote", "Prepared For", "Quoted Total"),
            "proforma" => ("Proforma Invoice", "Bill To", "Total"),
            "bill" => ("Bill", "Bill To", "Total Due"),
            "credit-note" => ("Credit Note", "Credit To", "Total Credit"),
            "purchase-order" => ("Purchase Order", "Supplier", "Order Total"),
            "packing-slip" => ("Packing Slip", "Ship To", "Items"),
            other => return Err(ToolError::InvalidInput(format!("unsupported document `{other}`"))),
        };
        let heading = title.to_uppercase();
        // A packing slip travels with the goods, so it leaves prices out.
        let prices = title != "Packing Slip";
        let cur = escape_html(input.param("currency").unwrap_or("$"));

        let mut rows_html = String::new();
        let mut subtotal = 0.0f64;
        let mut item_count = 0usize;
        for line in input.text.as_deref().unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()) {
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() < if prices { 3 } else { 2 } {
                return Err(ToolError::ParseError { message: format!("line `{line}` must follow `Description, Qty{}`", if prices { ", UnitPrice" } else { "" }), line: None, column: None });
            }
            let desc = escape_html(parts[0]);
            let qty: f64 = parts[1].parse().map_err(|_| ToolError::InvalidInput(format!("invalid qty `{}`", parts[1])))?;
            if !prices {
                subtotal += qty;
                item_count += 1;
                rows_html.push_str(&format!("<tr><td style=\"padding:8px;border-bottom:1px solid #e7e5e4;\">{desc}</td><td style=\"padding:8px;border-bottom:1px solid #e7e5e4;text-align:right;\">{qty}</td></tr>"));
                continue;
            }
            let price: f64 = parts[2].parse().map_err(|_| ToolError::InvalidInput(format!("invalid price `{}`", parts[2])))?;
            let line_total = qty * price;
            subtotal += line_total;
            item_count += 1;
            rows_html.push_str(&format!(
                "<tr><td style=\"padding:8px;border-bottom:1px solid #e7e5e4;\">{desc}</td><td style=\"padding:8px;border-bottom:1px solid #e7e5e4;text-align:right;\">{qty}</td><td style=\"padding:8px;border-bottom:1px solid #e7e5e4;text-align:right;\">{cur}{price:.2}</td><td style=\"padding:8px;border-bottom:1px solid #e7e5e4;text-align:right;font-weight:600;\">{cur}{line_total:.2}</td></tr>"
            ));
        }
        let discount = subtotal * (discount_pct / 100.0);
        let tax = (subtotal - discount) * (tax_pct / 100.0);
        let total = subtotal - discount + tax;
        let (discount_html, discount_text) = if discount_pct > 0.0 {
            (format!("<div>Discount ({discount_pct:.1}%): <strong>-{cur}{discount:.2}</strong></div>"), format!("\nDiscount ({discount_pct:.1}%): -{cur}{discount:.2}"))
        } else {
            Default::default()
        };

        let money_heads = if prices { "<th style=\"padding:8px;text-align:right;\">Rate</th><th style=\"padding:8px;text-align:right;\">Amount</th>" } else { "" };
        let totals = if prices {
            format!("<div>Subtotal: <strong>{cur}{subtotal:.2}</strong></div>{discount_html}<div>Tax ({tax_pct:.1}%): <strong>{cur}{tax:.2}</strong></div><div style=\"font-size:16px;margin-top:4px;color:#ea580c;\">{total_label}: <strong>{cur}{total:.2}</strong></div>")
        } else {
            format!("<div>Total quantity: <strong>{subtotal}</strong></div>")
        };
        let html = format!(
            "<div style=\"background:#ffffff;color:#1c1917;padding:20px;border-radius:12px;border:1px solid #d6d3d1;font-family:sans-serif;font-size:13px;\">\
             <div style=\"display:flex;justify-content:space-between;align-items:flex-start;margin-bottom:16px;\">\
               <div><div style=\"font-size:18px;font-weight:700;\">{from}</div><div style=\"color:#78716c;\">{recipient}: {to}</div></div>\
               <div style=\"text-align:right;\"><div style=\"font-weight:700;color:#ea580c;\">{heading}</div><div style=\"font-family:monospace;\">{inv_no}</div></div>\
             </div>\
             <table style=\"width:100%;border-collapse:collapse;margin-bottom:14px;\">\
               <thead><tr style=\"background:#f5f5f4;\"><th style=\"padding:8px;text-align:left;\">Item</th><th style=\"padding:8px;text-align:right;\">Qty</th>{money_heads}</tr></thead>\
               <tbody>{rows_html}</tbody>\
             </table>\
             <div style=\"text-align:right;line-height:1.8;\">\
               {totals}\
             </div></div>"
        );
        if !prices {
            return Ok(ToolOutput::text_only(format!("{title} {inv_no} ({item_count} items)\nTotal quantity: {subtotal}")).with_html(html).with_meta("total_quantity", subtotal.to_string()));
        }
        let summary = format!("{title} {inv_no} ({item_count} items)\nSubtotal: {cur}{subtotal:.2}{discount_text}\nTax ({tax_pct:.1}%): {cur}{tax:.2}\nTotal: {cur}{total:.2}");
        Ok(ToolOutput::text_only(summary)
            .with_html(html)
            .with_meta("total", format!("{cur}{total:.2}")))
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn business_tools_calculations() {
        let m = MarginCalcTool.execute(ToolInput::default().with_param("cost", "50").with_param("revenue", "100")).unwrap();
        assert_eq!(m.metadata.get("margin_pct").map(String::as_str), Some("50.00%"));

        let l = LoanCalcTool.execute(ToolInput::default().with_param("principal", "120000").with_param("annual_rate", "0").with_param("years", "10")).unwrap();
        assert_eq!(l.metadata.get("monthly_payment").map(String::as_str), Some("$1000.00"));

        let inv = InvoiceGenTool.execute(ToolInput::from_text("Dev, 2, 100").with_param("tax_pct", "10")).unwrap();
        assert_eq!(inv.metadata.get("total").map(String::as_str), Some("$220.00"));

        use crate::tools::util::testing::*;
        let quote = call("quote-gen", "Dev, 2, 100", &[("discount_pct", "25"), ("tax_pct", "10")]).unwrap();
        assert_eq!(quote.metadata["total"], "$165.00");
        assert!(quote.html.unwrap().contains("QUOTE"));
        has("receipt-gen", "Mug, 1, 5", &[], &["Receipt REC-001"]);
        bad("invoice-gen", "Dev, 2, 100", &[("discount_pct", "101")]);
        has("purchase-order", "Bolts, 10, 0.5", &[], &["Purchase Order PO-001", "$5.00"]);
        has("credit-note", "Mug, 1, 5", &[], &["Credit Note CN-001"]);
        let slip = call("packing-slip", "Bolts, 10, 99\nNuts, 5", &[]).unwrap();
        assert!(slip.text.unwrap().contains("Total quantity: 15"));
        let html = slip.html.unwrap();
        assert!(html.contains("Nuts") && !html.contains("99") && !html.contains("Amount"));
    }
}
