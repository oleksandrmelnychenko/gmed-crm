//! ZUGFeRD / Factur-X output for outgoing invoices: an EN 16931 invoice in
//! UN/CEFACT CII syntax, embedded as `factur-x.xml` into the human-readable PDF.
//!
//! The XML describes the invoice as issued. Receipts recorded afterwards live in
//! the payment journal and are deliberately not part of the document.

use chrono::NaiveDate;
use lopdf::{Dictionary, Object, Stream, StringFormat, dictionary};
use rust_decimal::Decimal;

// VAT per breakdown is the sum of the per-line VAT the invoice stores and
// prints (see `crate::money` and `TaxGroup::vat`); round(basis × rate / 100)
// only for lines without stored VAT.
use crate::money::{cents_string, round_cents, vat_amount};

pub(super) const ZUGFERD_XML_FILENAME: &str = "factur-x.xml";
/// sRGB profile for the PDF/A output intent (CC0, see assets/icc/README.md).
const SRGB_ICC_PROFILE: &[u8] = include_bytes!("../../../assets/icc/sRGB-v2-micro.icc");
const EN16931_GUIDELINE: &str = "urn:cen.eu:en16931:2017";
const PASSTHROUGH_EXEMPTION: &str = crate::tax_exemptions::PASSTHROUGH_REASON;
/// Medical care is exempt under § 4 Nr. 14 UStG (Art. 132 VAT Directive); the
/// VATEX code is only written when every exempt line shares it.
const ZERO_RATE_EXEMPTION: &str = crate::tax_exemptions::MEDICAL_REASON;
const ZERO_RATE_EXEMPTION_CODE: &str = crate::tax_exemptions::MEDICAL_REASON_CODE;

#[derive(Debug, Clone, Default)]
pub(super) struct EInvoiceParty {
    pub name: String,
    pub address_line: Option<String>,
    pub address_line_two: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    /// ISO 3166-1 alpha-2.
    pub country_code: Option<String>,
    pub email: Option<String>,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
}

/// Maps `(street, address_supplement)` to CII `(LineOne, LineTwo)`:
/// street goes into `LineOne` and supplement into `LineTwo`; if street is blank
/// and supplement is set, supplement occupies `LineOne` so `LineTwo` is never emitted alone.
pub(super) fn party_address_lines(
    street: Option<String>,
    address_supplement: Option<String>,
) -> (Option<String>, Option<String>) {
    let clean = |value: Option<String>| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    match (clean(street), clean(address_supplement)) {
        (Some(street), supplement) => (Some(street), supplement),
        (None, Some(supplement)) => (Some(supplement), None),
        (None, None) => (None, None),
    }
}

#[derive(Debug, Clone)]
pub(super) struct EInvoiceLine {
    pub name: String,
    /// Invoice line note (BT-127): the remark on the position.
    pub note: Option<String>,
    /// The day the position was rendered (`line_dates`): the invoice line
    /// period (BG-26, BT-134 and BT-135), as «Datum» of the printed row.
    pub service_day: Option<NaiveDate>,
    /// The last day of a position rendered over a period (basket item,
    /// 2026-12-01): BT-135 instead of the same day.
    pub service_day_end: Option<NaiveDate>,
    pub quantity: Decimal,
    pub unit_net: Decimal,
    pub line_net: Decimal,
    /// The VAT of the line as stored and printed (per-line rounding, see
    /// `crate::money`). `None` for lines stored without it.
    pub line_vat: Option<Decimal>,
    pub vat_rate: Decimal,
    pub is_cost_passthrough: bool,
    /// UN/ECE Rec. 20 unit code of the quantity (BT-130), see [`unit_code`].
    pub unit_code: &'static str,
    /// The line's discount (owner 2026-11-18): a line allowance (BG-27) of
    /// `amount` (BT-136) at `percent` (BT-138) on the list net (BT-137), so
    /// that quantity × net price − allowance = line net (BT-131).
    pub discount: Option<LineDiscount>,
    /// The reason of the line's tax profile for a line without VAT (QA3
    /// B S2-2); `None` keeps the former classification
    /// ([`line_exemption_reason`]).
    pub exemption: Option<crate::tax_exemptions::Exemption>,
}

/// UN/ECE Rec. 20 code of a line's unit label (QA 2026-11-19, S3-9; QA3):
/// hours `HUR`, days `DAY`, months `MON`, anything else one piece `C62`.
pub(super) fn unit_code(label: Option<&str>) -> &'static str {
    let Some(label) = label else {
        return "C62";
    };
    let label = label.trim().to_lowercase();
    let label = label
        .trim_start_matches("pro ")
        .trim_start_matches("per ")
        .trim_start_matches("за ")
        .trim_end_matches('.')
        .trim_end_matches("(n)")
        .trim();
    match label {
        "hour" | "hours" | "hr" | "hrs" | "stunde" | "stunden" | "std" | "h" | "час" | "часа"
        | "часов" | "ч" | "година" | "годин" => "HUR",
        "day" | "days" | "tag" | "tage" | "tagen" | "день" | "дня" | "дней" | "дн" | "сутки" => {
            "DAY"
        }
        "month" | "months" | "monat" | "monate" | "monaten" | "mon" | "месяц" | "месяца"
        | "месяцев" | "мес" | "місяць" => "MON",
        _ => "C62",
    }
}

/// Discount of one invoice line, see [`EInvoiceLine::discount`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LineDiscount {
    pub percent: Decimal,
    pub amount: Decimal,
}

/// The discount a stored invoice line carries (`discount_percent`,
/// `discount_amount`), the same the printed invoice shows.
pub(super) fn stored_line_discount(line: &serde_json::Value) -> Option<LineDiscount> {
    let percent = crate::money::json_discount_percent(line);
    if percent <= Decimal::ZERO {
        return None;
    }
    let amount = match line.get("discount_amount")? {
        serde_json::Value::String(text) => text.trim().parse::<Decimal>().ok()?,
        serde_json::Value::Number(number) => number.to_string().parse::<Decimal>().ok()?,
        _ => return None,
    };
    (amount > Decimal::ZERO).then_some(LineDiscount {
        percent,
        amount: round_cents(amount),
    })
}

/// An earlier invoice this one refers to (BG-3): the advance invoices a
/// settlement invoice deducts, or the document a correction corrects.
#[derive(Debug, Clone)]
pub(super) struct EInvoiceReference {
    pub number: String,
    pub issue_date: NaiveDate,
}

/// `invoice_type` of a Rechnungskorrektur (credit note on an invoice).
pub(super) const CREDIT_NOTE: &str = "credit_note";
/// `invoice_type` of a Stornorechnung (an invoice cancelled in full).
pub(super) const STORNO: &str = "storno";
/// `invoice_type` of the reversal of a credit note (Storno der
/// Rechnungskorrektur): the credited amount is owed again.
pub(super) const CREDIT_NOTE_REVERSAL: &str = "credit_note_reversal";

/// Document type (BT-3, UNTDID 1001): 386 prepayment invoice, 380
/// commercial invoice. A Rechnungskorrektur and a Stornorechnung are both 381
/// "credit note" with positive amounts — the code carries the direction, and
/// neither restates the invoice as a whole (that is 384 "corrected
/// invoice"). The reversal of a credit note charges the amount again: an
/// invoice (380) that refers to the reversed credit note.
pub(super) fn type_code(invoice_type: &str) -> &'static str {
    match invoice_type {
        "advance" => "386",
        CREDIT_NOTE | STORNO => "381",
        _ => "380",
    }
}

#[derive(Debug, Clone)]
pub(super) struct EInvoice {
    pub number: String,
    /// `advance`, `interim` or `final`; a correction document is
    /// [`CREDIT_NOTE`], [`STORNO`] or [`CREDIT_NOTE_REVERSAL`].
    pub invoice_type: String,
    pub issue_date: NaiveDate,
    pub due_date: Option<NaiveDate>,
    /// First and last service day, as printed on the invoice.
    pub service_period: Option<(NaiveDate, NaiveDate)>,
    /// The printed statement that services are billed ahead of their
    /// delivery (§ 14 Abs. 4 Nr. 6 UStG), written as a note.
    pub service_note: Option<String>,
    pub currency: String,
    pub order_number: Option<String>,
    /// Buyer reference / Leitweg-ID / purchase order reference (EN 16931 BT-10).
    pub buyer_reference: Option<String>,
    pub note: Option<String>,
    pub seller: EInvoiceParty,
    pub buyer: EInvoiceParty,
    pub lines: Vec<EInvoiceLine>,
    pub total_gross: Decimal,
    /// Advance payments already applied when the invoice was issued.
    pub prepaid_amount: Decimal,
    /// Preceding invoices (BG-3): the advance invoices behind
    /// `prepaid_amount`; for a correction first the corrected document.
    pub prepaid_invoices: Vec<EInvoiceReference>,
    /// Net and VAT per rate of the deducted advances (§ 14 Abs. 5 Satz 2
    /// UStG) as text: EN 16931 has no structured field for the VAT of a
    /// prepayment, only its gross (BT-113).
    pub prepayment_note: Option<String>,
    /// Money received before the invoice (part of BT-113): its day, the part
    /// the invoice takes and an excess kept as credit, as printed.
    pub received_note: Option<String>,
    pub bank_iban: Option<String>,
    pub bank_bic: Option<String>,
    pub bank_holder: Option<String>,
    /// Payment terms (BT-20). A correction has no due date, and EN 16931
    /// (BR-CO-25) wants terms whenever an amount is stated: the statement the
    /// printed document makes about the amount.
    pub payment_terms: Option<String>,
}

/// Machine-readable gaps that stop a valid EN 16931 invoice from being built.
pub(super) fn missing_requirements(invoice: &EInvoice) -> Vec<&'static str> {
    let blank = |value: &Option<String>| value.as_deref().is_none_or(|v| v.trim().is_empty());
    let mut missing = Vec::new();
    if invoice.number.trim().is_empty() {
        missing.push("invoice_number");
    }
    if invoice.seller.name.trim().is_empty() {
        missing.push("seller_name");
    }
    if blank(&invoice.seller.country_code) {
        missing.push("seller_country");
    }
    if blank(&invoice.seller.vat_id) && blank(&invoice.seller.tax_number) {
        missing.push("seller_tax_registration");
    }
    if invoice.buyer.name.trim().is_empty() {
        missing.push("buyer_name");
    }
    if blank(&invoice.buyer.country_code) {
        missing.push("buyer_country");
    }
    if invoice.lines.is_empty() {
        missing.push("invoice_lines");
    }
    if invoice.lines.iter().any(|line| line.name.trim().is_empty()) {
        missing.push("line_name");
    }
    missing
}

/// Splits "Musterstraße 1, 80331 München" into street, postcode and city.
pub(super) fn split_german_address(raw: &str) -> (Option<String>, Option<String>, Option<String>) {
    let parts: Vec<&str> = raw
        .split([',', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    for (index, part) in parts.iter().enumerate().rev() {
        let mut words = part.splitn(2, char::is_whitespace);
        let (Some(first), Some(rest)) = (words.next(), words.next()) else {
            continue;
        };
        if (4..=5).contains(&first.len()) && first.chars().all(|c| c.is_ascii_digit()) {
            let street = parts[..index].join(", ");
            return (
                (!street.is_empty()).then_some(street),
                Some(first.to_string()),
                Some(rest.trim().to_string()),
            );
        }
    }
    let line = parts.join(", ");
    ((!line.is_empty()).then_some(line), None, None)
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML 1.0 forbids most control characters.
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

/// A zero without a sign: amounts negated from stored negative rows (a
/// Stornorechnung) can be -0, which EN 16931 reads as a non-zero VAT of an
/// exempt breakdown (BR-E-09).
fn unsigned(value: Decimal) -> Decimal {
    if value.is_zero() {
        Decimal::ZERO
    } else {
        value
    }
}

/// Fixed two-decimal amount (BT-106 ff.), commercially rounded.
fn money(value: Decimal) -> String {
    cents_string(unsigned(round_cents(value)))
}

fn plain(value: Decimal) -> String {
    unsigned(value).normalize().to_string()
}

fn date(value: NaiveDate) -> String {
    format!(
        r#"<udt:DateTimeString format="102">{}</udt:DateTimeString>"#,
        value.format("%Y%m%d")
    )
}

fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

struct TaxGroup {
    category: &'static str,
    rate: Decimal,
    /// Every exemption reason that applies to lines of this group, in line
    /// order.
    exemptions: Vec<String>,
    /// The VATEX code of each line of the group (`None` for a line without).
    codes: Vec<Option<String>>,
    basis: Decimal,
    /// Sum of the stored line VAT, `None` once a line comes without it.
    line_vat: Option<Decimal>,
}

impl TaxGroup {
    /// VAT of the breakdown (BT-117): the sum of the line VAT, the amount the
    /// printed invoice states per rate and the books carry. Per-line rounding
    /// can differ from round(basis × rate) by a few cents, which BR-CO-17
    /// tolerates (up to one currency unit); beyond that, or without stored
    /// line VAT, the standard formula applies.
    fn vat(&self) -> Decimal {
        let standard = vat_amount(self.basis, self.rate);
        match self.line_vat {
            Some(sum) if (sum - standard).abs() < Decimal::ONE => sum,
            _ => standard,
        }
    }
    fn exemption_reason(&self) -> Option<String> {
        (!self.exemptions.is_empty()).then(|| self.exemptions.join("; "))
    }
    /// BT-121 is one code for the whole breakdown: written only when every
    /// exempt line carries the same one.
    fn exemption_code(&self) -> Option<&str> {
        let first = self.codes.first()?.as_deref()?;
        self.codes
            .iter()
            .all(|code| code.as_deref() == Some(first))
            .then_some(first)
    }
}

/// Why a line carries no VAT, as the e-invoice states it. The printed invoice
/// and the order documents (Einzelauftrag, Kostenvoranschlag) use the same
/// wording so the visible documents and the embedded XML agree.
pub(crate) fn line_exemption_reason(
    vat_rate: Decimal,
    is_cost_passthrough: bool,
) -> Option<&'static str> {
    if vat_rate > Decimal::ZERO {
        None
    } else if is_cost_passthrough {
        Some(PASSTHROUGH_EXEMPTION)
    } else {
        Some(ZERO_RATE_EXEMPTION)
    }
}

/// The line net amount (BT-131) in cents, as written: the sums (BT-106,
/// BT-116) add exactly these amounts (BR-CO-10).
fn line_net(line: &EInvoiceLine) -> Decimal {
    round_cents(line.line_net)
}

/// The line allowance (BG-27) of a discounted line: BT-136 amount, BT-137
/// base (the list net: line net + allowance), BT-138 percentage, BT-139/140
/// reason «Rabatt» / UNTDID 5189 code 95 (discount).
fn line_allowance_xml(line: &EInvoiceLine) -> String {
    let Some(discount) = line.discount else {
        return String::new();
    };
    format!(
        concat!(
            "<ram:SpecifiedTradeAllowanceCharge>",
            "<ram:ChargeIndicator><udt:Indicator>false</udt:Indicator></ram:ChargeIndicator>",
            "<ram:CalculationPercent>{percent}</ram:CalculationPercent>",
            "<ram:BasisAmount>{basis}</ram:BasisAmount>",
            "<ram:ActualAmount>{amount}</ram:ActualAmount>",
            "<ram:ReasonCode>95</ram:ReasonCode>",
            "<ram:Reason>Rabatt</ram:Reason>",
            "</ram:SpecifiedTradeAllowanceCharge>",
        ),
        percent = plain(discount.percent),
        basis = money(line_net(line) + round_cents(discount.amount)),
        amount = money(discount.amount),
    )
}

fn line_tax(line: &EInvoiceLine) -> (&'static str, Option<(String, Option<String>)>) {
    if line.vat_rate > Decimal::ZERO {
        return ("S", None);
    }
    if let Some(exemption) = &line.exemption {
        return (
            "E",
            Some((exemption.reason.clone(), exemption.code.clone())),
        );
    }
    match line_exemption_reason(line.vat_rate, line.is_cost_passthrough) {
        None => ("S", None),
        Some(reason) => (
            "E",
            Some((
                reason.to_string(),
                (reason == ZERO_RATE_EXEMPTION).then(|| ZERO_RATE_EXEMPTION_CODE.to_string()),
            )),
        ),
    }
}

/// One breakdown per category and rate. EN 16931 allows exactly one exempt
/// breakdown (BR-E-01: an invoice with category E lines has exactly one E
/// breakdown), so medical care, other exempt services and pass-through items
/// share it and its reason (BT-120) names each of their reasons; category O
/// cannot carry them either, it excludes every other category (BR-O-11..14).
/// The printed invoice shows the same reasons per 0 % row.
fn tax_groups(lines: &[EInvoiceLine]) -> Vec<TaxGroup> {
    let mut groups: Vec<TaxGroup> = Vec::new();
    for line in lines {
        let (category, exemption) = line_tax(line);
        let group = match groups
            .iter_mut()
            .position(|group| group.category == category && group.rate == line.vat_rate)
        {
            Some(index) => &mut groups[index],
            None => {
                groups.push(TaxGroup {
                    category,
                    rate: line.vat_rate,
                    exemptions: Vec::new(),
                    codes: Vec::new(),
                    basis: Decimal::ZERO,
                    line_vat: Some(Decimal::ZERO),
                });
                groups.last_mut().expect("just pushed")
            }
        };
        group.basis += line_net(line);
        group.line_vat = group
            .line_vat
            .zip(line.line_vat)
            .map(|(sum, vat)| sum + round_cents(vat));
        if let Some((reason, code)) = exemption {
            if !group.exemptions.contains(&reason) {
                group.exemptions.push(reason);
            }
            group.codes.push(code);
        }
    }
    groups
}

/// The buyer's USt-IdNr. as the e-invoice carries it (BT-48): spaces, dots
/// and dashes removed, upper case. `None` unless it starts with a two-letter
/// country prefix (BR-CO-09) — the printed invoice still shows the entered
/// value, the XML stays valid.
pub(super) fn buyer_vat_identifier(value: Option<&str>) -> Option<String> {
    let compact = value?
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-'))
        .collect::<String>()
        .to_uppercase();
    let mut chars = compact.chars();
    let prefixed = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    (prefixed && compact.len() > 2).then_some(compact)
}

fn party_xml(tag: &str, party: &EInvoiceParty) -> String {
    let mut xml = format!("<ram:{tag}>");
    // BR-CO-26: a seller without a VAT id still needs an identifier (BT-29);
    // the tax number serves as one and is repeated as BT-32 below.
    if tag == "SellerTradeParty"
        && text(&party.vat_id).is_none()
        && let Some(tax_number) = text(&party.tax_number)
    {
        xml.push_str(&format!("<ram:ID>{}</ram:ID>", escape(tax_number)));
    }
    xml.push_str(&format!(
        "<ram:Name>{}</ram:Name>",
        escape(party.name.trim())
    ));
    xml.push_str("<ram:PostalTradeAddress>");
    if let Some(postcode) = text(&party.postcode) {
        xml.push_str(&format!(
            "<ram:PostcodeCode>{}</ram:PostcodeCode>",
            escape(postcode)
        ));
    }
    if let Some(line) = text(&party.address_line) {
        xml.push_str(&format!("<ram:LineOne>{}</ram:LineOne>", escape(line)));
    }
    if let Some(line_two) = text(&party.address_line_two) {
        xml.push_str(&format!("<ram:LineTwo>{}</ram:LineTwo>", escape(line_two)));
    }
    if let Some(city) = text(&party.city) {
        xml.push_str(&format!("<ram:CityName>{}</ram:CityName>", escape(city)));
    }
    xml.push_str(&format!(
        "<ram:CountryID>{}</ram:CountryID></ram:PostalTradeAddress>",
        escape(text(&party.country_code).unwrap_or_default())
    ));
    if let Some(email) = text(&party.email) {
        xml.push_str(&format!(
            r#"<ram:URIUniversalCommunication><ram:URIID schemeID="EM">{}</ram:URIID></ram:URIUniversalCommunication>"#,
            escape(email)
        ));
    }
    // VAT id (BT-31 / BT-48) and, for the seller only, the tax number
    // (BT-32): EN 16931 has no tax number of the buyer.
    for (scheme, value) in [("VA", &party.vat_id), ("FC", &party.tax_number)] {
        if scheme == "FC" && tag != "SellerTradeParty" {
            continue;
        }
        if let Some(value) = text(value) {
            xml.push_str(&format!(
                r#"<ram:SpecifiedTaxRegistration><ram:ID schemeID="{scheme}">{}</ram:ID></ram:SpecifiedTaxRegistration>"#,
                escape(value)
            ));
        }
    }
    xml.push_str(&format!("</ram:{tag}>"));
    xml
}

/// EN 16931 invoice in CII syntax. Call `missing_requirements` first.
pub(super) fn build_cii_xml(invoice: &EInvoice) -> String {
    let currency = escape(invoice.currency.trim());
    let groups = tax_groups(&invoice.lines);
    let line_total: Decimal = invoice.lines.iter().map(line_net).sum();
    let tax_total: Decimal = groups.iter().map(TaxGroup::vat).sum();
    let grand_total = line_total + tax_total;
    // The breakdowns carry the stored line VAT, so this is zero unless the
    // stored total itself differs from its lines (or line VAT is missing).
    let rounding = invoice.total_gross - grand_total;
    let due = grand_total - invoice.prepaid_amount + rounding;

    let mut xml = String::from(concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<rsm:CrossIndustryInvoice"#,
        r#" xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100""#,
        r#" xmlns:qdt="urn:un:unece:uncefact:data:standard:QualifiedDataType:100""#,
        r#" xmlns:ram="urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100""#,
        r#" xmlns:udt="urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100">"#,
    ));
    xml.push_str(&format!(
        "<rsm:ExchangedDocumentContext><ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>{EN16931_GUIDELINE}</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter></rsm:ExchangedDocumentContext>"
    ));
    let type_code = type_code(&invoice.invoice_type);
    xml.push_str(&format!(
        "<rsm:ExchangedDocument><ram:ID>{}</ram:ID><ram:TypeCode>{type_code}</ram:TypeCode><ram:IssueDateTime>{}</ram:IssueDateTime>",
        escape(invoice.number.trim()),
        date(invoice.issue_date)
    ));
    for note in [
        &invoice.note,
        &invoice.service_note,
        &invoice.prepayment_note,
        &invoice.received_note,
    ] {
        if let Some(note) = text(note) {
            xml.push_str(&format!(
                "<ram:IncludedNote><ram:Content>{}</ram:Content></ram:IncludedNote>",
                escape(note)
            ));
        }
    }
    xml.push_str("</rsm:ExchangedDocument><rsm:SupplyChainTradeTransaction>");

    for (index, line) in invoice.lines.iter().enumerate() {
        let (category, _) = line_tax(line);
        let note = text(&line.note)
            .map(|note| {
                format!(
                    "<ram:IncludedNote><ram:Content>{}</ram:Content></ram:IncludedNote>",
                    escape(note)
                )
            })
            .unwrap_or_default();
        xml.push_str(&format!(
            concat!(
                "<ram:IncludedSupplyChainTradeLineItem>",
                "<ram:AssociatedDocumentLineDocument><ram:LineID>{id}</ram:LineID>{note}</ram:AssociatedDocumentLineDocument>",
                "<ram:SpecifiedTradeProduct><ram:Name>{name}</ram:Name></ram:SpecifiedTradeProduct>",
                "<ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{price}</ram:ChargeAmount></ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>",
                "<ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"{unit}\">{quantity}</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>",
                "<ram:SpecifiedLineTradeSettlement>",
                "<ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{category}</ram:CategoryCode><ram:RateApplicablePercent>{rate}</ram:RateApplicablePercent></ram:ApplicableTradeTax>",
                "{period}",
                "{allowance}",
                "<ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{net}</ram:LineTotalAmount></ram:SpecifiedTradeSettlementLineMonetarySummation>",
                "</ram:SpecifiedLineTradeSettlement>",
                "</ram:IncludedSupplyChainTradeLineItem>",
            ),
            id = index + 1,
            note = note,
            period = line
                .service_day
                .map(|day| format!(
                    "<ram:BillingSpecifiedPeriod><ram:StartDateTime>{}</ram:StartDateTime><ram:EndDateTime>{}</ram:EndDateTime></ram:BillingSpecifiedPeriod>",
                    date(day),
                    date(line.service_day_end.filter(|end| *end > day).unwrap_or(day))
                ))
                .unwrap_or_default(),
            name = escape(line.name.trim()),
            price = plain(line.unit_net),
            quantity = plain(line.quantity),
            unit = line.unit_code,
            category = category,
            rate = plain(line.vat_rate),
            allowance = line_allowance_xml(line),
            net = money(line_net(line)),
        ));
    }

    xml.push_str("<ram:ApplicableHeaderTradeAgreement>");
    if let Some(buyer_reference) = text(&invoice.buyer_reference) {
        xml.push_str(&format!(
            "<ram:BuyerReference>{}</ram:BuyerReference>",
            escape(buyer_reference)
        ));
    }
    xml.push_str(&party_xml("SellerTradeParty", &invoice.seller));
    xml.push_str(&party_xml("BuyerTradeParty", &invoice.buyer));
    // GMED's own order number: the sales order reference (BT-14), issued by
    // the seller, not a purchase order of the buyer (BT-13).
    if let Some(order_number) = text(&invoice.order_number) {
        xml.push_str(&format!(
            "<ram:SellerOrderReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID></ram:SellerOrderReferencedDocument>",
            escape(order_number)
        ));
    }
    xml.push_str("</ram:ApplicableHeaderTradeAgreement>");
    // Leistungsdatum (§ 14 Abs. 4 Nr. 6 UStG): a single service day is the
    // actual delivery date (BT-72); a longer period, or the services an
    // advance invoice bills ahead, is the invoicing period (BG-14) below.
    let service_period = invoice.service_period.filter(|(first, last)| first <= last);
    let billing_period = match service_period {
        Some((first, last)) if first == last && invoice.invoice_type != "advance" => {
            xml.push_str(&format!(
                "<ram:ApplicableHeaderTradeDelivery><ram:ActualDeliverySupplyChainEvent><ram:OccurrenceDateTime>{}</ram:OccurrenceDateTime></ram:ActualDeliverySupplyChainEvent></ram:ApplicableHeaderTradeDelivery>",
                date(first)
            ));
            None
        }
        period => {
            xml.push_str("<ram:ApplicableHeaderTradeDelivery/>");
            period
        }
    };

    // A credit document is not paid to GMED: no remittance reference and no
    // account to pay into.
    let credit = type_code == "381";
    xml.push_str("<ram:ApplicableHeaderTradeSettlement>");
    if !credit {
        xml.push_str(&format!(
            "<ram:PaymentReference>{}</ram:PaymentReference>",
            escape(invoice.number.trim())
        ));
    }
    xml.push_str(&format!(
        "<ram:InvoiceCurrencyCode>{currency}</ram:InvoiceCurrencyCode>"
    ));
    if let Some(iban) = text(&invoice.bank_iban).filter(|_| !credit) {
        // 58 = SEPA credit transfer.
        xml.push_str(&format!(
            "<ram:SpecifiedTradeSettlementPaymentMeans><ram:TypeCode>58</ram:TypeCode><ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID>",
            escape(&iban.replace(char::is_whitespace, ""))
        ));
        if let Some(holder) = text(&invoice.bank_holder) {
            xml.push_str(&format!(
                "<ram:AccountName>{}</ram:AccountName>",
                escape(holder)
            ));
        }
        xml.push_str("</ram:PayeePartyCreditorFinancialAccount>");
        if let Some(bic) = text(&invoice.bank_bic) {
            xml.push_str(&format!(
                "<ram:PayeeSpecifiedCreditorFinancialInstitution><ram:BICID>{}</ram:BICID></ram:PayeeSpecifiedCreditorFinancialInstitution>",
                escape(bic)
            ));
        }
        xml.push_str("</ram:SpecifiedTradeSettlementPaymentMeans>");
    }
    for group in &groups {
        xml.push_str(&format!(
            "<ram:ApplicableTradeTax><ram:CalculatedAmount>{}</ram:CalculatedAmount><ram:TypeCode>VAT</ram:TypeCode>",
            money(group.vat())
        ));
        if let Some(reason) = group.exemption_reason() {
            xml.push_str(&format!(
                "<ram:ExemptionReason>{}</ram:ExemptionReason>",
                escape(&reason)
            ));
        }
        xml.push_str(&format!(
            "<ram:BasisAmount>{}</ram:BasisAmount><ram:CategoryCode>{}</ram:CategoryCode>",
            money(group.basis),
            group.category,
        ));
        if let Some(code) = group.exemption_code() {
            xml.push_str(&format!(
                "<ram:ExemptionReasonCode>{}</ram:ExemptionReasonCode>",
                escape(code)
            ));
        }
        xml.push_str(&format!(
            "<ram:RateApplicablePercent>{}</ram:RateApplicablePercent></ram:ApplicableTradeTax>",
            plain(group.rate)
        ));
    }
    if let Some((first, last)) = billing_period {
        xml.push_str(&format!(
            "<ram:BillingSpecifiedPeriod><ram:StartDateTime>{}</ram:StartDateTime><ram:EndDateTime>{}</ram:EndDateTime></ram:BillingSpecifiedPeriod>",
            date(first),
            date(last)
        ));
    }
    let terms = text(&invoice.payment_terms);
    if invoice.due_date.is_some() || terms.is_some() {
        xml.push_str("<ram:SpecifiedTradePaymentTerms>");
        if let Some(terms) = terms {
            xml.push_str(&format!(
                "<ram:Description>{}</ram:Description>",
                escape(terms)
            ));
        }
        if let Some(due_date) = invoice.due_date {
            xml.push_str(&format!(
                "<ram:DueDateDateTime>{}</ram:DueDateDateTime>",
                date(due_date)
            ));
        }
        xml.push_str("</ram:SpecifiedTradePaymentTerms>");
    }
    xml.push_str(&format!(
        "<ram:SpecifiedTradeSettlementHeaderMonetarySummation><ram:LineTotalAmount>{line}</ram:LineTotalAmount><ram:TaxBasisTotalAmount>{line}</ram:TaxBasisTotalAmount><ram:TaxTotalAmount currencyID=\"{currency}\">{tax}</ram:TaxTotalAmount>",
        line = money(line_total),
        tax = money(tax_total),
    ));
    if !round_cents(rounding).is_zero() {
        xml.push_str(&format!(
            "<ram:RoundingAmount>{}</ram:RoundingAmount>",
            money(rounding)
        ));
    }
    xml.push_str(&format!(
        "<ram:GrandTotalAmount>{}</ram:GrandTotalAmount><ram:TotalPrepaidAmount>{}</ram:TotalPrepaidAmount><ram:DuePayableAmount>{}</ram:DuePayableAmount></ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
        money(grand_total),
        money(invoice.prepaid_amount),
        money(due)
    ));
    // BG-3: every advance invoice the prepaid amount comes from. The EN 16931
    // profile of ZUGFeRD 2.5 / Factur-X 1.09 (the schema of the CI validator)
    // allows several references; older schemas take one, which is why the
    // prepayment note names every advance invoice as well.
    for reference in &invoice.prepaid_invoices {
        if reference.number.trim().is_empty() {
            continue;
        }
        xml.push_str(&format!(
            r#"<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID><ram:FormattedIssueDateTime><qdt:DateTimeString format="102">{}</qdt:DateTimeString></ram:FormattedIssueDateTime></ram:InvoiceReferencedDocument>"#,
            escape(reference.number.trim()),
            reference.issue_date.format("%Y%m%d")
        ));
    }
    xml.push_str(
        "</ram:ApplicableHeaderTradeSettlement></rsm:SupplyChainTradeTransaction></rsm:CrossIndustryInvoice>",
    );
    xml
}

fn xmp_metadata(invoice_number: &str, created_at: &str) -> String {
    format!(
        concat!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>",
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
            r#"<rdf:Description rdf:about="" xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"><pdfaid:part>3</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance></rdf:Description>"#,
            r#"<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">{title}</rdf:li></rdf:Alt></dc:title></rdf:Description>"#,
            r#"<rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><xmp:CreateDate>{created}</xmp:CreateDate><xmp:ModifyDate>{created}</xmp:ModifyDate><xmp:CreatorTool>GMED</xmp:CreatorTool></rdf:Description>"#,
            r#"<rdf:Description rdf:about="" xmlns:pdfaExtension="http://www.aiim.org/pdfa/ns/extension/" xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#" xmlns:pdfaProperty="http://www.aiim.org/pdfa/ns/property#">"#,
            r#"<pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType="Resource">"#,
            r#"<pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>"#,
            r#"<pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>"#,
            r#"<pdfaSchema:prefix>fx</pdfaSchema:prefix><pdfaSchema:property><rdf:Seq>"#,
            r#"<rdf:li rdf:parseType="Resource"><pdfaProperty:name>DocumentFileName</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Name of the embedded XML invoice file</pdfaProperty:description></rdf:li>"#,
            r#"<rdf:li rdf:parseType="Resource"><pdfaProperty:name>DocumentType</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>INVOICE</pdfaProperty:description></rdf:li>"#,
            r#"<rdf:li rdf:parseType="Resource"><pdfaProperty:name>Version</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Version of the Factur-X XML schema</pdfaProperty:description></rdf:li>"#,
            r#"<rdf:li rdf:parseType="Resource"><pdfaProperty:name>ConformanceLevel</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>Conformance level of the embedded XML invoice</pdfaProperty:description></rdf:li>"#,
            r#"</rdf:Seq></pdfaSchema:property></rdf:li></rdf:Bag></pdfaExtension:schemas></rdf:Description>"#,
            r#"<rdf:Description rdf:about="" xmlns:fx="urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#"><fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{file}</fx:DocumentFileName><fx:Version>1.0</fx:Version><fx:ConformanceLevel>EN 16931</fx:ConformanceLevel></rdf:Description>"#,
            r#"</rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#,
        ),
        title = escape(invoice_number),
        created = created_at,
        file = ZUGFERD_XML_FILENAME,
    )
}

fn pdf_string(value: &str) -> Object {
    Object::String(value.as_bytes().to_vec(), StringFormat::Literal)
}

fn is_cid_font_type2(dict: &Dictionary) -> bool {
    dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"CIDFontType2".as_slice())
}

/// PDF/A-3 (ISO 19005-3, 6.2.11.3.2): every embedded Type 2 CIDFont declares
/// its CID-to-glyph mapping. The renderer writes the descendant font inline in
/// the Type0 font's `DescendantFonts` array, so both inline and referenced
/// dictionaries are patched; the TrueType subsets use the identity mapping.
fn declare_cid_to_gid_maps(document: &mut lopdf::Document) {
    let ids: Vec<lopdf::ObjectId> = document.objects.keys().copied().collect();
    let mut referenced = Vec::new();
    for id in ids {
        let Some(Object::Dictionary(dict)) = document.objects.get_mut(&id) else {
            continue;
        };
        if is_cid_font_type2(dict) && dict.get(b"CIDToGIDMap").is_err() {
            dict.set("CIDToGIDMap", "Identity");
        }
        if let Ok(Object::Array(descendants)) = dict.get_mut(b"DescendantFonts") {
            for descendant in descendants.iter_mut() {
                match descendant {
                    Object::Dictionary(inline)
                        if is_cid_font_type2(inline) && inline.get(b"CIDToGIDMap").is_err() =>
                    {
                        inline.set("CIDToGIDMap", "Identity");
                    }
                    Object::Reference(reference) => referenced.push(*reference),
                    _ => {}
                }
            }
        }
    }
    for id in referenced {
        if let Some(Object::Dictionary(dict)) = document.objects.get_mut(&id)
            && is_cid_font_type2(dict)
            && dict.get(b"CIDToGIDMap").is_err()
        {
            dict.set("CIDToGIDMap", "Identity");
        }
    }
}

/// Attaches the CII XML to the rendered invoice PDF the way ZUGFeRD readers
/// expect it: an associated file named `factur-x.xml` plus the Factur-X XMP block.
pub(super) fn embed_xml_in_pdf(
    pdf: &[u8],
    xml: &str,
    invoice_number: &str,
    issued_at: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<u8>, String> {
    let mut document =
        lopdf::Document::load_mem(pdf).map_err(|error| format!("load invoice pdf: {error}"))?;
    let pdf_date = issued_at.format("D:%Y%m%d%H%M%S+00'00'").to_string();

    let mut file_dict = dictionary! {
        "Type" => "EmbeddedFile",
        "Subtype" => Object::Name(b"text/xml".to_vec()),
        "Params" => dictionary! {
            "ModDate" => pdf_string(&pdf_date),
            "Size" => xml.len() as i64,
        },
    };
    file_dict.set("Length", xml.len() as i64);
    let file_id = document.add_object(Stream::new(file_dict, xml.as_bytes().to_vec()));
    let filespec_id = document.add_object(dictionary! {
        "Type" => "Filespec",
        "F" => pdf_string(ZUGFERD_XML_FILENAME),
        "UF" => pdf_string(ZUGFERD_XML_FILENAME),
        "Desc" => pdf_string("Factur-X/ZUGFeRD invoice (EN 16931)"),
        "AFRelationship" => "Alternative",
        "EF" => dictionary! { "F" => file_id, "UF" => file_id },
    });

    let xmp = xmp_metadata(
        invoice_number,
        &issued_at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    );
    // XMP must stay readable without decompression.
    let metadata_id = document.add_object(
        Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            xmp.into_bytes(),
        )
        .with_compression(false),
    );

    // PDF/A-3 (ISO 19005-3, 6.2.4.3): device colour spaces need an output
    // intent with an embedded ICC profile; the pages draw in DeviceRGB.
    let icc_id = document.add_object(Stream::new(
        dictionary! { "N" => 3, "Alternate" => "DeviceRGB" },
        SRGB_ICC_PROFILE.to_vec(),
    ));
    let intent_id = document.add_object(dictionary! {
        "Type" => "OutputIntent",
        "S" => "GTS_PDFA1",
        "OutputConditionIdentifier" => pdf_string("sRGB"),
        "Info" => pdf_string("sRGB IEC61966-2.1"),
        "RegistryName" => pdf_string("http://www.color.org"),
        "DestOutputProfile" => icc_id,
    });
    declare_cid_to_gid_maps(&mut document);

    let catalog = document
        .catalog_mut()
        .map_err(|error| format!("read pdf catalog: {error}"))?;
    catalog.set("OutputIntents", vec![Object::Reference(intent_id)]);
    let mut names = match catalog.get(b"Names") {
        Ok(Object::Dictionary(existing)) => existing.clone(),
        _ => Dictionary::new(),
    };
    names.set(
        "EmbeddedFiles",
        dictionary! {
            "Names" => vec![pdf_string(ZUGFERD_XML_FILENAME), Object::Reference(filespec_id)],
        },
    );
    catalog.set("Names", names);
    catalog.set("AF", vec![Object::Reference(filespec_id)]);
    catalog.set("Metadata", metadata_id);

    let mut output = Vec::new();
    document
        .save_to(&mut output)
        .map_err(|error| format!("write zugferd pdf: {error}"))?;
    Ok(output)
}

fn follow<'a>(document: &'a lopdf::Document, object: &'a Object) -> Option<&'a Object> {
    match object {
        Object::Reference(id) => document.get_object(*id).ok(),
        other => Some(other),
    }
}

/// The e-invoice XML embedded in a (stored) hybrid PDF, if it carries one.
/// Serving it from the archived document keeps the XML identical to the
/// invoice as issued, whatever changed in the settings since.
pub(super) fn extract_xml_from_pdf(pdf: &[u8]) -> Option<String> {
    let document = lopdf::Document::load_mem(pdf).ok()?;
    let catalog = document.catalog().ok()?;
    let names = follow(&document, catalog.get(b"Names").ok()?)?
        .as_dict()
        .ok()?;
    let embedded = follow(&document, names.get(b"EmbeddedFiles").ok()?)?
        .as_dict()
        .ok()?;
    let entries = follow(&document, embedded.get(b"Names").ok()?)?
        .as_array()
        .ok()?;
    let filespec = entries.chunks(2).find_map(|pair| match pair {
        [name, spec] if name.as_str().ok()? == ZUGFERD_XML_FILENAME.as_bytes() => Some(spec),
        _ => None,
    })?;
    let filespec = follow(&document, filespec)?.as_dict().ok()?;
    let files = follow(&document, filespec.get(b"EF").ok()?)?
        .as_dict()
        .ok()?;
    let stream = follow(&document, files.get(b"F").ok()?)?.as_stream().ok()?;
    let bytes = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    String::from_utf8(bytes).ok()
}

/// Reference invoice for the PDF tests and the CI validator run.
#[cfg(test)]
pub(super) fn test_sample() -> EInvoice {
    tests::sample()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).unwrap()
    }

    pub(super) fn sample() -> EInvoice {
        EInvoice {
            number: "INV-2026-0001".to_string(),
            invoice_type: "final".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            due_date: NaiveDate::from_ymd_opt(2026, 10, 1),
            service_period: Some((
                NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
                NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
            )),
            service_note: None,
            currency: "EUR".to_string(),
            order_number: Some("ORD-1".to_string()),
            buyer_reference: None,
            note: Some("Danke & bis bald <GMed>".to_string()),
            seller: EInvoiceParty {
                name: "GMed".to_string(),
                address_line: Some("Musterstraße 1".to_string()),
                address_line_two: None,
                postcode: Some("80331".to_string()),
                city: Some("München".to_string()),
                country_code: Some("DE".to_string()),
                email: Some("billing@example.com".to_string()),
                vat_id: Some("DE123456789".to_string()),
                tax_number: None,
            },
            buyer: EInvoiceParty {
                name: "Test Patient".to_string(),
                country_code: Some("UA".to_string()),
                ..EInvoiceParty::default()
            },
            lines: vec![
                EInvoiceLine {
                    name: "Koordination".to_string(),
                    quantity: dec("2"),
                    unit_net: dec("50"),
                    line_net: dec("100"),
                    line_vat: Some(dec("19")),
                    vat_rate: dec("19"),
                    is_cost_passthrough: false,
                    unit_code: "C62",
                    exemption: None,
                    discount: None,
                    note: Some("2. & 3. Quartal 2026".to_string()),
                    service_day: None,
                    service_day_end: None,
                },
                EInvoiceLine {
                    name: "Klinikrechnung".to_string(),
                    quantity: dec("1"),
                    unit_net: dec("200"),
                    line_net: dec("200"),
                    line_vat: Some(Decimal::ZERO),
                    vat_rate: dec("0"),
                    is_cost_passthrough: true,
                    unit_code: "C62",
                    exemption: None,
                    discount: None,
                    note: None,
                    service_day: None,
                    service_day_end: None,
                },
            ],
            total_gross: dec("319"),
            prepaid_amount: dec("50"),
            prepaid_invoices: vec![EInvoiceReference {
                number: "INV-2026-0000".to_string(),
                issue_date: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
            }],
            prepayment_note: Some(
                "Abzüglich geleisteter Anzahlungen: Anzahlungsrechnung INV-2026-0000 vom 01.09.2026: Durchlaufende Posten (0 %): Netto 50,00 €, MwSt. 0,00 €, Brutto 50,00 €".to_string(),
            ),
            received_note: None,
            bank_iban: Some("DE02 1203 0000 0000 2020 51".to_string()),
            bank_bic: Some("BYLADEM1001".to_string()),
            bank_holder: Some("GMed".to_string()),
            payment_terms: None,
        }
    }

    #[test]
    fn xml_carries_en16931_totals_that_add_up() {
        let invoice = sample();
        assert!(missing_requirements(&invoice).is_empty());
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains("<ram:ID>urn:cen.eu:en16931:2017</ram:ID>"));
        assert!(xml.contains("<ram:TypeCode>380</ram:TypeCode>"));
        assert!(xml.contains("<ram:LineTotalAmount>300.00</ram:LineTotalAmount><ram:TaxBasisTotalAmount>300.00</ram:TaxBasisTotalAmount>"));
        assert!(xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">19.00</ram:TaxTotalAmount>"#));
        assert!(xml.contains("<ram:GrandTotalAmount>319.00</ram:GrandTotalAmount><ram:TotalPrepaidAmount>50.00</ram:TotalPrepaidAmount><ram:DuePayableAmount>269.00</ram:DuePayableAmount>"));
        assert!(!xml.contains("RoundingAmount"));
        assert!(xml.contains("<ram:CategoryCode>E</ram:CategoryCode>"));
        assert!(xml.contains(PASSTHROUGH_EXEMPTION));
        // Pass-through only: no medical exemption code on the exempt breakdown.
        assert!(!xml.contains("<ram:ExemptionReasonCode>"));
        assert!(xml.contains("<ram:IBANID>DE02120300000000202051</ram:IBANID>"));
        assert!(xml.contains("Danke &amp; bis bald &lt;GMed&gt;"));
        // The remark on a position is the invoice line note (BT-127); a line
        // without one carries no empty element.
        assert!(xml.contains(concat!(
            "<ram:AssociatedDocumentLineDocument><ram:LineID>1</ram:LineID>",
            "<ram:IncludedNote><ram:Content>2. &amp; 3. Quartal 2026</ram:Content></ram:IncludedNote>",
            "</ram:AssociatedDocumentLineDocument>"
        )));
        assert!(xml.contains(
            "<ram:AssociatedDocumentLineDocument><ram:LineID>2</ram:LineID></ram:AssociatedDocumentLineDocument>"
        ));
        assert!(xml.contains(r#"<udt:DateTimeString format="102">20260917</udt:DateTimeString>"#));
    }

    #[test]
    fn a_stored_total_off_its_lines_goes_into_rounding() {
        let mut invoice = sample();
        invoice.total_gross = dec("319.01");
        invoice.prepaid_amount = Decimal::ZERO;
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains("<ram:RoundingAmount>0.01</ram:RoundingAmount>"));
        assert!(xml.contains("<ram:DuePayableAmount>319.01</ram:DuePayableAmount>"));
    }

    /// Three concierge services of 10.03 net at 19 %: 1.91 VAT each, 5.73 on
    /// the printed invoice and in the books, where round(30.09 × 19 %) would
    /// be 5.72. The breakdown states the 5.73 the invoice charges; no rounding
    /// amount is needed.
    fn sample_concierge_cents() -> EInvoice {
        let mut invoice = sample();
        invoice.number = "INV-2026-0007".to_string();
        invoice.note = None;
        invoice.prepaid_amount = Decimal::ZERO;
        invoice.prepaid_invoices.clear();
        invoice.prepayment_note = None;
        invoice.lines = ["Transfer Flughafen", "Hotelbuchung", "SIM-Karte"]
            .into_iter()
            .map(|name| EInvoiceLine {
                name: name.to_string(),
                note: None,
                service_day: None,
                service_day_end: None,
                quantity: Decimal::ONE,
                unit_net: dec("10.03"),
                line_net: dec("10.03"),
                line_vat: Some(dec("1.91")),
                vat_rate: dec("19"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
            })
            .collect();
        invoice.total_gross = dec("35.82");
        invoice
    }

    /// The same invoice with lines stored without VAT: the breakdown takes
    /// round(basis × rate) and the cent to the stored total is the rounding
    /// amount (BT-114).
    fn sample_concierge_without_line_vat() -> EInvoice {
        let mut invoice = sample_concierge_cents();
        invoice.number = "INV-2026-0009".to_string();
        for line in &mut invoice.lines {
            line.line_vat = None;
        }
        invoice
    }

    #[test]
    fn the_vat_breakdown_states_the_line_vat_the_invoice_prints() {
        let xml = build_cii_xml(&sample_concierge_cents());
        assert!(xml.contains("<ram:CalculatedAmount>5.73</ram:CalculatedAmount>"));
        assert!(xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">5.73</ram:TaxTotalAmount>"#));
        assert!(xml.contains("<ram:GrandTotalAmount>35.82</ram:GrandTotalAmount><ram:TotalPrepaidAmount>0.00</ram:TotalPrepaidAmount><ram:DuePayableAmount>35.82</ram:DuePayableAmount>"));
        assert!(!xml.contains("RoundingAmount"));
        assert_eq!(
            xml.matches("<ram:CategoryCode>S</ram:CategoryCode>")
                .count(),
            4
        );

        // Lines stored without VAT fall back to round(basis × rate).
        let xml = build_cii_xml(&sample_concierge_without_line_vat());
        assert!(xml.contains("<ram:CalculatedAmount>5.72</ram:CalculatedAmount>"));
        assert!(xml.contains("<ram:RoundingAmount>0.01</ram:RoundingAmount>"));
        assert!(xml.contains("<ram:DuePayableAmount>35.82</ram:DuePayableAmount>"));

        // An unrounded stored line net is written and summed in cents.
        let mut unrounded = sample_concierge_cents();
        unrounded.lines[0].quantity = dec("1.5");
        unrounded.lines[0].unit_net = dec("6.685");
        unrounded.lines[0].line_net = dec("10.0275");
        let xml = build_cii_xml(&unrounded);
        assert!(xml.contains("<ram:LineTotalAmount>30.09</ram:LineTotalAmount><ram:TaxBasisTotalAmount>30.09</ram:TaxBasisTotalAmount>"));
    }

    /// GMED's order number is the seller's order reference (BT-14).
    #[test]
    fn the_order_number_is_the_sales_order_reference() {
        let xml = build_cii_xml(&sample());
        assert!(xml.contains(concat!(
            "</ram:BuyerTradeParty><ram:SellerOrderReferencedDocument>",
            "<ram:IssuerAssignedID>ORD-1</ram:IssuerAssignedID>",
            "</ram:SellerOrderReferencedDocument></ram:ApplicableHeaderTradeAgreement>"
        )));
        assert!(!xml.contains("BuyerOrderReferencedDocument"));
    }

    #[test]
    fn a_dated_position_states_its_line_period() {
        // «Datum» of the printed row is the invoice line period (BG-26),
        // between the line's tax and its allowance; an undated row has none.
        let mut invoice = sample();
        // The invoice's own period (BG-14) is there with and without it.
        let periods = |xml: &str| xml.matches("<ram:BillingSpecifiedPeriod>").count();
        let undated = periods(&build_cii_xml(&invoice));
        invoice.lines[0].service_day = NaiveDate::from_ymd_opt(2026, 11, 27);
        let xml = build_cii_xml(&invoice);
        assert_eq!(periods(&xml), undated + 1);
        assert!(
            xml.contains(concat!(
                "</ram:ApplicableTradeTax><ram:BillingSpecifiedPeriod>",
                r#"<ram:StartDateTime><udt:DateTimeString format="102">20261127</udt:DateTimeString></ram:StartDateTime>"#,
                r#"<ram:EndDateTime><udt:DateTimeString format="102">20261127</udt:DateTimeString></ram:EndDateTime>"#,
                "</ram:BillingSpecifiedPeriod>",
            )),
            "{xml}"
        );
    }

    #[test]
    fn a_position_over_a_period_states_its_last_day() {
        // A basket item over a period (2026-12-01): BT-135 is its last day.
        let mut invoice = sample();
        invoice.lines[0].service_day = NaiveDate::from_ymd_opt(2026, 11, 30);
        invoice.lines[0].service_day_end = NaiveDate::from_ymd_opt(2026, 12, 8);
        let xml = build_cii_xml(&invoice);
        assert!(
            xml.contains(concat!(
                r#"<ram:StartDateTime><udt:DateTimeString format="102">20261130</udt:DateTimeString></ram:StartDateTime>"#,
                r#"<ram:EndDateTime><udt:DateTimeString format="102">20261208</udt:DateTimeString></ram:EndDateTime>"#,
            )),
            "{xml}"
        );
    }

    #[test]
    fn midpoint_vat_matches_the_stored_invoice_without_rounding_amount() {
        // 2.5 h x 95 EUR: 237.50 net, 19 % VAT 45.125 -> 45.13, gross 282.63,
        // exactly what the stored invoice line and total carry.
        let mut invoice = sample();
        invoice.lines = vec![EInvoiceLine {
            name: "Dolmetscherleistung".to_string(),
            quantity: dec("2.5"),
            unit_net: dec("95"),
            line_net: dec("237.50"),
            line_vat: Some(dec("45.13")),
            vat_rate: dec("19"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
            note: None,
            service_day: None,
            service_day_end: None,
        }];
        invoice.total_gross = dec("282.63");
        invoice.prepaid_amount = Decimal::ZERO;
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">45.13</ram:TaxTotalAmount>"#));
        assert!(xml.contains("<ram:GrandTotalAmount>282.63</ram:GrandTotalAmount>"));
        assert!(xml.contains("<ram:DuePayableAmount>282.63</ram:DuePayableAmount>"));
        assert!(!xml.contains("RoundingAmount"));
    }

    /// A final invoice with a line of 2 × 180,00 less 10 % and a pass-through line.
    fn sample_discounted() -> EInvoice {
        let mut invoice = sample();
        invoice.number = "INV-2026-0108".to_string();
        invoice.lines[0] = EInvoiceLine {
            name: "Beratungsleistungen".to_string(),
            quantity: dec("2"),
            unit_net: dec("180"),
            line_net: dec("324"),
            line_vat: Some(dec("61.56")),
            vat_rate: dec("19"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: Some(LineDiscount {
                percent: dec("10"),
                amount: dec("36"),
            }),
            note: None,
            service_day: None,
            service_day_end: None,
        };
        invoice.total_gross = dec("585.56");
        invoice.prepaid_amount = Decimal::ZERO;
        invoice.prepaid_invoices.clear();
        invoice.prepayment_note = None;
        invoice
    }

    /// QA2 D S2-2: the closing final after interims billed everything — one
    /// informational line at 0,00 € (S 19 %), payable 0.
    fn sample_closing_final() -> EInvoice {
        let mut invoice = sample();
        invoice.number = "INV-2026-0113".to_string();
        invoice.lines = vec![EInvoiceLine {
            name: "Schlussrechnung zu Auftrag ORD-1 — bereits abgerechnet mit INV-2026-0111, INV-2026-0112"
                .to_string(),
            quantity: dec("1"),
            unit_net: Decimal::ZERO,
            line_net: Decimal::ZERO,
            line_vat: Some(Decimal::ZERO),
            vat_rate: dec("19"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
            note: None,
            service_day: None,
            service_day_end: None,
        }];
        invoice.total_gross = Decimal::ZERO;
        invoice.prepaid_amount = Decimal::ZERO;
        invoice.prepaid_invoices.clear();
        invoice.prepayment_note = None;
        invoice
    }

    #[test]
    fn a_closing_final_without_anything_left_is_a_zero_invoice() {
        let xml = build_cii_xml(&sample_closing_final());
        assert!(missing_requirements(&sample_closing_final()).is_empty());
        assert!(
            xml.contains("<ram:CategoryCode>S</ram:CategoryCode>"),
            "{xml}"
        );
        assert!(
            xml.contains("<ram:GrandTotalAmount>0.00</ram:GrandTotalAmount>"),
            "{xml}"
        );
        assert!(
            xml.contains("<ram:DuePayableAmount>0.00</ram:DuePayableAmount>"),
            "{xml}"
        );
    }

    #[test]
    fn a_discounted_line_carries_its_allowance_and_the_totals_still_add_up() {
        // 2 × 180,00 at 10 %: 360,00 − 36,00 = 324,00 net, 61,56 VAT; plus
        // the 200,00 pass-through line: 524,00 net, 585,56 gross.
        let stored = serde_json::json!({
            "quantity": "2", "unit_price": "180", "vat_rate": "19",
            "discount_percent": "10", "discount_amount": "36",
            "line_net": "324", "line_vat": "61.56", "line_gross": "385.56"
        });
        let discount = stored_line_discount(&stored).expect("discounted line");
        assert_eq!(discount.percent, dec("10"));
        assert_eq!(discount.amount, dec("36"));
        assert_eq!(
            stored_line_discount(&serde_json::json!({"line_net": "10"})),
            None
        );
        let invoice = sample_discounted();
        assert_eq!(invoice.lines[0].discount, Some(discount));
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains(concat!(
            "<ram:SpecifiedTradeAllowanceCharge>",
            "<ram:ChargeIndicator><udt:Indicator>false</udt:Indicator></ram:ChargeIndicator>",
            "<ram:CalculationPercent>10</ram:CalculationPercent>",
            "<ram:BasisAmount>360.00</ram:BasisAmount>",
            "<ram:ActualAmount>36.00</ram:ActualAmount>",
            "<ram:ReasonCode>95</ram:ReasonCode><ram:Reason>Rabatt</ram:Reason>",
            "</ram:SpecifiedTradeAllowanceCharge>",
            "<ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>324.00</ram:LineTotalAmount>"
        )));
        // BR-CO-10: the line nets add up to BT-106; BR-CO-15: + VAT = gross.
        assert!(xml.contains("<ram:LineTotalAmount>524.00</ram:LineTotalAmount><ram:TaxBasisTotalAmount>524.00</ram:TaxBasisTotalAmount>"));
        assert!(xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">61.56</ram:TaxTotalAmount>"#));
        assert!(xml.contains("<ram:GrandTotalAmount>585.56</ram:GrandTotalAmount>"));
        assert!(!xml.contains("RoundingAmount"));
        // The pass-through line without a discount has no allowance.
        assert_eq!(xml.matches("SpecifiedTradeAllowanceCharge>").count(), 2);
    }

    #[test]
    fn advance_invoices_use_the_prepayment_type_code() {
        let mut invoice = sample();
        invoice.invoice_type = "advance".to_string();
        assert!(build_cii_xml(&invoice).contains("<ram:TypeCode>386</ram:TypeCode>"));
    }

    #[test]
    fn reports_every_missing_mandatory_field() {
        let mut invoice = sample();
        invoice.seller.vat_id = None;
        invoice.buyer.country_code = Some(" ".to_string());
        invoice.lines.clear();
        assert_eq!(
            missing_requirements(&invoice),
            vec!["seller_tax_registration", "buyer_country", "invoice_lines"]
        );
    }

    #[test]
    fn splits_a_german_address_line() {
        assert_eq!(
            split_german_address("Musterstraße 1, 80331 München"),
            (
                Some("Musterstraße 1".to_string()),
                Some("80331".to_string()),
                Some("München".to_string())
            )
        );
        assert_eq!(
            split_german_address("Somewhere"),
            (Some("Somewhere".to_string()), None, None)
        );
    }
    #[test]
    fn embeds_the_xml_as_an_associated_file() {
        let mut source = lopdf::Document::with_version("1.7");
        let pages_id = source.new_object_id();
        let page_id = source.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id });
        source.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
            }),
        );
        let catalog_id =
            source.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        source.trailer.set("Root", catalog_id);
        let mut pdf = Vec::new();
        source.save_to(&mut pdf).unwrap();

        let xml = build_cii_xml(&sample());
        let issued_at = chrono::DateTime::from_timestamp(1_789_000_000, 0).unwrap();
        let hybrid = embed_xml_in_pdf(&pdf, &xml, "INV-2026-0001", issued_at).unwrap();

        let reloaded = lopdf::Document::load_mem(&hybrid).unwrap();
        let catalog = reloaded.catalog().unwrap();
        assert!(catalog.get(b"AF").is_ok());
        assert!(catalog.get(b"Metadata").is_ok());
        // PDF/A-3 output intent with the embedded sRGB profile.
        let intents = catalog.get(b"OutputIntents").unwrap().as_array().unwrap();
        let intent = reloaded
            .get_object(intents[0].as_reference().unwrap())
            .unwrap();
        assert_eq!(
            intent
                .as_dict()
                .unwrap()
                .get(b"S")
                .unwrap()
                .as_name()
                .unwrap(),
            b"GTS_PDFA1"
        );
        let profile_id = intent
            .as_dict()
            .unwrap()
            .get(b"DestOutputProfile")
            .unwrap()
            .as_reference()
            .unwrap();
        assert_eq!(
            reloaded
                .get_object(profile_id)
                .unwrap()
                .as_stream()
                .unwrap()
                .content,
            SRGB_ICC_PROFILE
        );
        let embedded = reloaded
            .objects
            .values()
            .filter_map(|object| object.as_stream().ok())
            .find(|stream| {
                stream.dict.get(b"Type").and_then(Object::as_name).ok()
                    == Some(b"EmbeddedFile".as_slice())
            })
            .expect("embedded file stream");
        let content = embedded
            .decompressed_content()
            .unwrap_or_else(|_| embedded.content.clone());
        assert_eq!(String::from_utf8(content).unwrap(), xml);
    }

    /// Exempt-only invoice from a seller without a USt-IdNr., the situation
    /// of a provider whose turnover is § 4 Nr. 14 UStG medical care.
    fn sample_exempt_only() -> EInvoice {
        let mut invoice = sample();
        invoice.number = "INV-2026-0002".to_string();
        invoice.seller.vat_id = None;
        invoice.seller.tax_number = Some("143/123/45678".to_string());
        invoice.lines = vec![
            EInvoiceLine {
                name: "Ärztliche Konsultation".to_string(),
                quantity: dec("1"),
                unit_net: dec("145"),
                line_net: dec("145"),
                line_vat: None,
                vat_rate: dec("0"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
                note: None,
                service_day: None,
                service_day_end: None,
            },
            EInvoiceLine {
                name: "Klinikanzahlung".to_string(),
                quantity: dec("1"),
                unit_net: dec("1000"),
                line_net: dec("1000"),
                line_vat: None,
                vat_rate: dec("0"),
                is_cost_passthrough: true,
                unit_code: "C62",
                exemption: None,
                discount: None,
                note: None,
                service_day: None,
                service_day_end: None,
            },
        ];
        invoice.total_gross = dec("1145");
        invoice.prepaid_amount = Decimal::ZERO;
        invoice.prepaid_invoices.clear();
        invoice.prepayment_note = None;
        invoice.service_period = None;
        invoice
    }

    /// Schlussrechnung of the QA walkthrough (order A-20260928-0005): 1,310
    /// net at 19 % plus 2,050 medical care (0 %), with the paid advance invoice
    /// of 1,000 (374.83 of it in the 19 % group) credited, services over
    /// several days.
    fn sample_final_with_advances() -> EInvoice {
        let mut invoice = sample();
        invoice.number = "INV-2026-0003".to_string();
        // A company receives the invoice with its USt-IdNr. (BT-48).
        invoice.buyer = EInvoiceParty {
            name: "Beispiel GmbH".to_string(),
            address_line: Some("Industriestraße 9".to_string()),
            address_line_two: None,
            postcode: Some("50667".to_string()),
            city: Some("Köln".to_string()),
            country_code: Some("DE".to_string()),
            email: Some("rechnung@example.com".to_string()),
            vat_id: buyer_vat_identifier(Some("de 987.654.321")),
            tax_number: Some("214/5678/9012".to_string()),
        };
        invoice.issue_date = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
        invoice.due_date = NaiveDate::from_ymd_opt(2026, 10, 12);
        invoice.service_period = Some((
            NaiveDate::from_ymd_opt(2026, 9, 21).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(),
        ));
        invoice.note = None;
        invoice.lines = vec![
            EInvoiceLine {
                name: "Dolmetscherleistung".to_string(),
                quantity: dec("13.1"),
                unit_net: dec("100"),
                line_net: dec("1310"),
                line_vat: Some(dec("248.90")),
                vat_rate: dec("19"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
                note: None,
                service_day: None,
                service_day_end: None,
            },
            EInvoiceLine {
                name: "Organisation der Behandlung".to_string(),
                quantity: dec("1"),
                unit_net: dec("2050"),
                line_net: dec("2050"),
                line_vat: Some(Decimal::ZERO),
                vat_rate: dec("0"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
                note: None,
                service_day: None,
                service_day_end: None,
            },
        ];
        invoice.total_gross = dec("3608.90");
        invoice.prepaid_amount = dec("1000");
        invoice.prepaid_invoices = vec![EInvoiceReference {
            number: "INV-2026-0002".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
        }];
        invoice.prepayment_note = Some(
            "Abzüglich geleisteter Anzahlungen (§ 14 Abs. 5 Satz 2 UStG): Anzahlungsrechnung INV-2026-0002 vom 20.09.2026: 19 %: Netto 314,98 €, MwSt. 59,85 €, Brutto 374,83 €; 0 % (steuerbefreit): Netto 625,17 €, MwSt. 0,00 €, Brutto 625,17 €".to_string(),
        );
        invoice
    }

    /// Anzahlungsrechnung (386) for the 1,000 the final above deducts: split
    /// over the quote's VAT groups, services billed ahead of their delivery
    /// over a period.
    fn sample_advance() -> EInvoice {
        let mut invoice = sample_final_with_advances();
        invoice.number = "INV-2026-0004".to_string();
        invoice.invoice_type = "advance".to_string();
        invoice.issue_date = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
        invoice.due_date = NaiveDate::from_ymd_opt(2026, 10, 4);
        invoice.service_note =
            Some("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)".to_string());
        invoice.lines = vec![
            EInvoiceLine {
                name: "Anzahlung Dolmetscherleistung".to_string(),
                note: None,
                service_day: None,
                service_day_end: None,
                quantity: Decimal::ONE,
                unit_net: dec("314.98"),
                line_net: dec("314.98"),
                line_vat: Some(dec("59.85")),
                vat_rate: dec("19"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
            },
            EInvoiceLine {
                name: "Anzahlung Organisation der Behandlung".to_string(),
                note: None,
                service_day: None,
                service_day_end: None,
                quantity: Decimal::ONE,
                unit_net: dec("625.17"),
                line_net: dec("625.17"),
                line_vat: Some(Decimal::ZERO),
                vat_rate: dec("0"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
            },
        ];
        invoice.total_gross = dec("1000");
        invoice.prepaid_amount = Decimal::ZERO;
        invoice.prepaid_invoices.clear();
        invoice.prepayment_note = None;
        invoice
    }

    /// Zwischenrechnung for one interpreter day, with a clinic invoice passed
    /// through.
    fn sample_interim() -> EInvoice {
        let mut invoice = sample();
        invoice.number = "INV-2026-0005".to_string();
        invoice.invoice_type = "interim".to_string();
        invoice.note = None;
        invoice.lines[0].note = None;
        invoice.prepaid_amount = Decimal::ZERO;
        invoice.prepaid_invoices.clear();
        invoice.prepayment_note = None;
        invoice
    }

    /// Invoice to a third party who pays (buyer = payer, abroad, without
    /// e-mail or VAT id); the lines name the type of service only.
    fn sample_payer() -> EInvoice {
        let mut invoice = sample_interim();
        invoice.number = "INV-2026-0006".to_string();
        invoice.invoice_type = "final".to_string();
        invoice.buyer = EInvoiceParty {
            name: "Ivan Zahler".to_string(),
            address_line: Some("Kyivska 5".to_string()),
            postcode: Some("01001".to_string()),
            city: Some("Kyiv".to_string()),
            country_code: Some("UA".to_string()),
            ..EInvoiceParty::default()
        };
        invoice.seller.vat_id = None;
        invoice.seller.tax_number = Some("143/999/00001".to_string());
        invoice.lines[0].name = "Dolmetscherleistung".to_string();
        invoice.lines[1].name = "Durchlaufender Posten".to_string();
        invoice
    }

    /// Schlussrechnung entirely covered by two advance invoices: nothing is
    /// left to pay.
    fn sample_final_fully_prepaid() -> EInvoice {
        let mut invoice = sample_final_with_advances();
        invoice.number = "INV-2026-0008".to_string();
        invoice.prepaid_amount = invoice.total_gross;
        invoice.prepaid_invoices.push(EInvoiceReference {
            number: "INV-2026-0005".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 9, 25).unwrap(),
        });
        invoice
    }

    #[test]
    fn every_invoice_kind_adds_up() {
        let advance = build_cii_xml(&sample_advance());
        assert!(advance.contains("<ram:TypeCode>386</ram:TypeCode>"));
        assert!(advance.contains("<ram:GrandTotalAmount>1000.00</ram:GrandTotalAmount><ram:TotalPrepaidAmount>0.00</ram:TotalPrepaidAmount><ram:DuePayableAmount>1000.00</ram:DuePayableAmount>"));
        assert!(advance.contains("<ram:CalculatedAmount>59.85</ram:CalculatedAmount>"));
        assert!(advance.contains("<ram:BillingSpecifiedPeriod>"));
        assert!(!advance.contains("InvoiceReferencedDocument"));

        let interim = build_cii_xml(&sample_interim());
        assert!(interim.contains("<ram:TypeCode>380</ram:TypeCode>"));
        assert!(interim.contains("<ram:DuePayableAmount>319.00</ram:DuePayableAmount>"));

        let payer = build_cii_xml(&sample_payer());
        assert!(payer.contains("<ram:Name>Ivan Zahler</ram:Name>"));
        assert!(payer.contains("<ram:CountryID>UA</ram:CountryID>"));

        let prepaid = build_cii_xml(&sample_final_fully_prepaid());
        assert!(prepaid.contains("<ram:GrandTotalAmount>3608.90</ram:GrandTotalAmount><ram:TotalPrepaidAmount>3608.90</ram:TotalPrepaidAmount><ram:DuePayableAmount>0.00</ram:DuePayableAmount>"));
        assert_eq!(
            prepaid.matches("<ram:InvoiceReferencedDocument>").count(),
            2
        );
    }

    #[test]
    fn settlement_invoice_references_its_advance_invoices_and_the_service_period() {
        let invoice = sample_final_with_advances();
        assert!(missing_requirements(&invoice).is_empty());
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains("<ram:TypeCode>380</ram:TypeCode>"));
        // Totals of the delivery in full; the advance is prepaid (BT-113).
        assert!(xml.contains("<ram:LineTotalAmount>3360.00</ram:LineTotalAmount><ram:TaxBasisTotalAmount>3360.00</ram:TaxBasisTotalAmount>"));
        assert!(
            xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">248.90</ram:TaxTotalAmount>"#)
        );
        assert!(xml.contains("<ram:GrandTotalAmount>3608.90</ram:GrandTotalAmount><ram:TotalPrepaidAmount>1000.00</ram:TotalPrepaidAmount><ram:DuePayableAmount>2608.90</ram:DuePayableAmount>"));
        assert!(!xml.contains("RoundingAmount"));
        // BG-3 after the monetary summation, as the CII schema orders it.
        assert!(xml.contains(concat!(
            "</ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
            "<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>INV-2026-0002</ram:IssuerAssignedID>",
            r#"<ram:FormattedIssueDateTime><qdt:DateTimeString format="102">20260920</qdt:DateTimeString></ram:FormattedIssueDateTime>"#,
            "</ram:InvoiceReferencedDocument></ram:ApplicableHeaderTradeSettlement>"
        )));
        // The VAT of the advance is stated in the note.
        assert!(xml.contains("MwSt. 59,85 €"));
        assert_eq!(xml.matches("<ram:IncludedNote>").count(), 1);
        // A service period is the invoicing period (BG-14), between the VAT
        // breakdown and the payment terms.
        assert!(xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(xml.contains(concat!(
            "</ram:ApplicableTradeTax><ram:BillingSpecifiedPeriod>",
            r#"<ram:StartDateTime><udt:DateTimeString format="102">20260921</udt:DateTimeString></ram:StartDateTime>"#,
            r#"<ram:EndDateTime><udt:DateTimeString format="102">20260928</udt:DateTimeString></ram:EndDateTime>"#,
            "</ram:BillingSpecifiedPeriod><ram:SpecifiedTradePaymentTerms>"
        )));

        // The buyer's VAT id (BT-48) and e-mail (BT-49); its tax number has
        // no place in EN 16931.
        let buyer = xml
            .split("<ram:BuyerTradeParty>")
            .nth(1)
            .and_then(|rest| rest.split("</ram:BuyerTradeParty>").next())
            .unwrap();
        assert!(
            buyer.contains(concat!(
                r#"<ram:URIUniversalCommunication><ram:URIID schemeID="EM">rechnung@example.com</ram:URIID></ram:URIUniversalCommunication>"#,
                r#"<ram:SpecifiedTaxRegistration><ram:ID schemeID="VA">DE987654321</ram:ID></ram:SpecifiedTaxRegistration>"#,
            )),
            "{buyer}"
        );
        assert!(!buyer.contains("FC"), "{buyer}");
        assert!(!buyer.contains("214/5678/9012"), "{buyer}");

        // Two advances: one reference each.
        let mut two = invoice.clone();
        two.prepaid_invoices.push(EInvoiceReference {
            number: "INV-2026-0005".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 9, 25).unwrap(),
        });
        assert_eq!(
            build_cii_xml(&two)
                .matches("<ram:InvoiceReferencedDocument>")
                .count(),
            2
        );
    }

    #[test]
    fn a_single_service_day_is_the_delivery_date() {
        let xml = build_cii_xml(&sample());
        assert!(xml.contains(concat!(
            "<ram:ApplicableHeaderTradeDelivery><ram:ActualDeliverySupplyChainEvent><ram:OccurrenceDateTime>",
            r#"<udt:DateTimeString format="102">20260915</udt:DateTimeString>"#,
            "</ram:OccurrenceDateTime></ram:ActualDeliverySupplyChainEvent></ram:ApplicableHeaderTradeDelivery>"
        )));
        assert!(!xml.contains("BillingSpecifiedPeriod"));
        // An advance invoice bills services ahead: a period, not a delivery.
        let mut advance = sample();
        advance.invoice_type = "advance".to_string();
        let xml = build_cii_xml(&advance);
        assert!(!xml.contains("ActualDeliverySupplyChainEvent"));
        assert!(xml.contains("<ram:BillingSpecifiedPeriod>"));
        // Without a known service day the delivery stays empty.
        let xml = build_cii_xml(&sample_exempt_only());
        assert!(xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(!xml.contains("BillingSpecifiedPeriod"));
        assert!(!xml.contains("InvoiceReferencedDocument"));
    }

    /// Services billed ahead of their delivery (§ 14 Abs. 4 Nr. 6 UStG): the
    /// XML carries the statement of the printed invoice as a note and, when
    /// no service is rendered, no delivery date at all.
    #[test]
    fn services_billed_ahead_are_stated_in_a_note() {
        let mut invoice = sample_exempt_only();
        invoice.note = None;
        invoice.service_note =
            Some("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)".to_string());
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains(concat!(
            "<ram:IncludedNote><ram:Content>",
            "Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)",
            "</ram:Content></ram:IncludedNote></rsm:ExchangedDocument>"
        )));
        assert!(xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(!xml.contains("BillingSpecifiedPeriod"));
        assert!(!xml.contains("ActualDeliverySupplyChainEvent"));

        // Without the statement there is no such note.
        invoice.service_note = None;
        assert!(!build_cii_xml(&invoice).contains("noch nicht erbracht"));
    }

    #[test]
    fn exempt_lines_share_one_breakdown_and_a_seller_without_vat_id_is_identified() {
        let xml = build_cii_xml(&sample_exempt_only());
        assert_eq!(
            xml.matches("<ram:CategoryCode>E</ram:CategoryCode>")
                .count(),
            3
        );
        assert_eq!(xml.matches("<ram:ExemptionReason>").count(), 1);
        assert!(xml.contains(&format!("{ZERO_RATE_EXEMPTION}; {PASSTHROUGH_EXEMPTION}")));
        assert!(!xml.contains("<ram:ExemptionReasonCode>"));
        assert!(xml.contains("<ram:BasisAmount>1145.00</ram:BasisAmount>"));
        assert!(xml.contains("<ram:SellerTradeParty><ram:ID>143/123/45678</ram:ID>"));
        assert!(xml.contains(r#"<ram:ID schemeID="FC">143/123/45678</ram:ID>"#));
        let mut medical_only = sample_exempt_only();
        medical_only.lines.truncate(1);
        medical_only.total_gross = dec("145");
        let xml = build_cii_xml(&medical_only);
        assert!(xml.contains("<ram:ExemptionReasonCode>VATEX-EU-132</ram:ExemptionReasonCode>"));
        let with_vat_id = sample();
        assert!(!build_cii_xml(&with_vat_id).contains("<ram:SellerTradeParty><ram:ID>"));
    }

    /// QA3 B S2-2 / C S3-11: one E breakdown (BR-E-01) names the reason of
    /// each line's tax profile; its VATEX code only when every line shares it.
    #[test]
    fn the_exempt_breakdown_names_each_profile_reason() {
        let generic = crate::tax_exemptions::Exemption {
            reason: "Steuerfreie Leistung".to_string(),
            code: None,
            pass_through: false,
        };
        let mut invoice = sample_exempt_only();
        invoice.lines.truncate(1);
        invoice.total_gross = dec("145");
        invoice.lines.push(EInvoiceLine {
            exemption: Some(generic.clone()),
            ..invoice.lines[0].clone()
        });
        invoice.total_gross = dec("290");
        let xml = build_cii_xml(&invoice);
        assert_eq!(
            xml.matches("<ram:CategoryCode>E</ram:CategoryCode>")
                .count(),
            3
        );
        assert_eq!(xml.matches("<ram:ExemptionReason>").count(), 1);
        assert!(xml.contains(&format!("{ZERO_RATE_EXEMPTION}; Steuerfreie Leistung")));
        assert!(!xml.contains("<ram:ExemptionReasonCode>"));
        // Every line of the group carries the § 4 Nr. 14 profile: one code.
        invoice.lines[1].exemption = Some(crate::tax_exemptions::Exemption::medical());
        let xml = build_cii_xml(&invoice);
        assert!(xml.contains("<ram:ExemptionReasonCode>VATEX-EU-132</ram:ExemptionReasonCode>"));
    }

    #[test]
    fn unit_codes_cover_hours_days_and_months() {
        assert_eq!(unit_code(Some("pro Stunde")), "HUR");
        assert_eq!(unit_code(Some("Stunde(n)")), "HUR");
        assert_eq!(unit_code(Some("Monat")), "MON");
        assert_eq!(unit_code(Some("month")), "MON");
        assert_eq!(unit_code(Some("Tag")), "DAY");
        assert_eq!(unit_code(Some("item")), "C62");
    }

    #[test]
    fn the_buyer_vat_id_needs_a_country_prefix() {
        assert_eq!(
            buyer_vat_identifier(Some(" de 987.654-321 ")).as_deref(),
            Some("DE987654321")
        );
        assert_eq!(
            buyer_vat_identifier(Some("ATU12345678")).as_deref(),
            Some("ATU12345678")
        );
        assert_eq!(buyer_vat_identifier(Some("987654321")), None);
        assert_eq!(buyer_vat_identifier(Some("DE")), None);
        assert_eq!(buyer_vat_identifier(Some("  ")), None);
        assert_eq!(buyer_vat_identifier(None), None);
    }

    #[test]
    fn every_cid_font_gets_a_cid_to_gid_map() {
        let mut document = lopdf::Document::with_version("1.7");
        let referenced =
            document.add_object(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType2" });
        let type0 = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0",
            "DescendantFonts" => vec![
                Object::Dictionary(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType2" }),
                Object::Reference(referenced),
            ],
        });
        declare_cid_to_gid_maps(&mut document);
        let identity = Object::Name(b"Identity".to_vec());
        let type0 = document.get_object(type0).unwrap().as_dict().unwrap();
        let inline = type0.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
            .as_dict()
            .unwrap();
        assert_eq!(inline.get(b"CIDToGIDMap").unwrap(), &identity);
        let referenced = document.get_object(referenced).unwrap().as_dict().unwrap();
        assert_eq!(referenced.get(b"CIDToGIDMap").unwrap(), &identity);
    }

    /// CI validates these files with the official EN 16931 rules (Mustang).
    #[test]
    fn samples_can_be_exported_for_external_validation() {
        let Ok(dir) = std::env::var("EINVOICE_SAMPLE_DIR") else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();
        for invoice in [
            sample(),
            sample_exempt_only(),
            sample_final_with_advances(),
            sample_advance(),
            sample_interim(),
            sample_payer(),
            sample_concierge_cents(),
            sample_concierge_without_line_vat(),
            sample_final_fully_prepaid(),
            sample_discounted(),
            sample_closing_final(),
            // A dated position with its allowance: the line period (BG-26)
            // stands between the line's tax and the allowance.
            {
                let mut dated = sample_discounted();
                dated.number = format!("{}-LINE-DAY", dated.number);
                dated.lines[0].service_day = NaiveDate::from_ymd_opt(2026, 9, 15);
                dated
            },
        ] {
            assert!(missing_requirements(&invoice).is_empty());
            let path = std::path::Path::new(&dir).join(format!("{}.xml", invoice.number));
            std::fs::write(path, build_cii_xml(&invoice)).unwrap();
        }
    }

    #[test]
    fn a_line_unit_label_gives_its_un_ece_code() {
        // QA 2026-11-19, S3-9: hours and days, not always one piece.
        assert_eq!(unit_code(Some("hour")), "HUR");
        assert_eq!(unit_code(Some("Std.")), "HUR");
        assert_eq!(unit_code(Some("Stunden")), "HUR");
        assert_eq!(unit_code(Some("day")), "DAY");
        assert_eq!(unit_code(Some("Tage")), "DAY");
        assert_eq!(unit_code(Some("unit")), "C62");
        assert_eq!(unit_code(None), "C62");
    }

    #[test]
    fn counterparty_b2b_invoice_emits_bt10_before_seller_and_bt48_vat_id() {
        let mut invoice = sample();
        invoice.order_number = None;
        invoice.buyer_reference = Some("04011000-12345-67".to_string());
        invoice.buyer = EInvoiceParty {
            name: "Universitätsklinikum Beispiel GmbH".to_string(),
            address_line: Some("Klinikstraße 12".to_string()),
            address_line_two: None,
            postcode: Some("80336".to_string()),
            city: Some("München".to_string()),
            country_code: Some("DE".to_string()),
            email: Some("finance@klinik.example".to_string()),
            vat_id: Some("DE987654321".to_string()),
            tax_number: None,
        };
        assert!(missing_requirements(&invoice).is_empty());
        let xml = build_cii_xml(&invoice);
        let buyer_ref_pos = xml
            .find("<ram:BuyerReference>04011000-12345-67</ram:BuyerReference>")
            .expect("BT-10 BuyerReference must be emitted");
        let seller_pos = xml
            .find("<ram:SellerTradeParty>")
            .expect("SellerTradeParty must be emitted");
        assert!(
            buyer_ref_pos < seller_pos,
            "EN 16931 CII requires ram:BuyerReference before ram:SellerTradeParty"
        );
        assert!(
            xml.contains(r#"<ram:ID schemeID="VA">DE987654321</ram:ID>"#),
            "BT-48 buyer VAT ID must be emitted: {xml}"
        );
    }

    #[test]
    fn buyer_address_supplement_writes_line_two_in_cii_xsd_order() {
        assert_eq!(
            party_address_lines(
                Some("Rosenbergstrasse 60".into()),
                Some("Institut auf dem Rosenberg".into())
            ),
            (
                Some("Rosenbergstrasse 60".into()),
                Some("Institut auf dem Rosenberg".into())
            )
        );
        assert_eq!(
            party_address_lines(None, Some("Institut auf dem Rosenberg".into())),
            (Some("Institut auf dem Rosenberg".into()), None)
        );

        let mut invoice = sample();
        let (line_one, line_two) = party_address_lines(
            Some("Rosenbergstrasse 60".into()),
            Some("Institut auf dem Rosenberg".into()),
        );
        invoice.buyer.address_line = line_one;
        invoice.buyer.address_line_two = line_two;
        invoice.buyer.postcode = Some("9000".into());
        invoice.buyer.city = Some("St. Gallen".into());
        invoice.buyer.country_code = Some("CH".into());

        let xml = build_cii_xml(&invoice);
        assert!(
            xml.contains(
                "<ram:PostalTradeAddress><ram:PostcodeCode>9000</ram:PostcodeCode><ram:LineOne>Rosenbergstrasse 60</ram:LineOne><ram:LineTwo>Institut auf dem Rosenberg</ram:LineTwo><ram:CityName>St. Gallen</ram:CityName><ram:CountryID>CH</ram:CountryID></ram:PostalTradeAddress>"
            ),
            "{xml}"
        );
    }
}
