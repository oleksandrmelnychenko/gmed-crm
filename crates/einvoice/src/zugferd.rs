use chrono::NaiveDate;
use lopdf::{Dictionary, Object, Stream, StringFormat, dictionary};
use rust_decimal::Decimal;

use gmed_shared::money::{cents_string, round_cents, vat_amount};

pub const ZUGFERD_XML_FILENAME: &str = "factur-x.xml";
const SRGB_ICC_PROFILE: &[u8] = include_bytes!("../assets/icc/sRGB-v2-micro.icc");
const EN16931_GUIDELINE: &str = "urn:cen.eu:en16931:2017";
const PASSTHROUGH_EXEMPTION: &str = gmed_shared::tax_exemptions::PASSTHROUGH_REASON;
const ZERO_RATE_EXEMPTION: &str = gmed_shared::tax_exemptions::MEDICAL_REASON;
const ZERO_RATE_EXEMPTION_CODE: &str = gmed_shared::tax_exemptions::MEDICAL_REASON_CODE;

#[derive(Debug, Clone, Default)]
pub struct EInvoiceParty {
    pub name: String,
    pub address_line: Option<String>,
    pub address_line_two: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub country_code: Option<String>,
    pub email: Option<String>,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
}

pub fn party_address_lines(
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
pub struct EInvoiceLine {
    pub name: String,
    pub note: Option<String>,
    pub service_day: Option<NaiveDate>,
    pub service_day_end: Option<NaiveDate>,
    pub quantity: Decimal,
    pub unit_net: Decimal,
    pub line_net: Decimal,
    pub line_vat: Option<Decimal>,
    pub vat_rate: Decimal,
    pub is_cost_passthrough: bool,
    pub unit_code: &'static str,
    pub discount: Option<LineDiscount>,
    pub exemption: Option<gmed_shared::tax_exemptions::Exemption>,
}

pub fn unit_code(label: Option<&str>) -> &'static str {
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineDiscount {
    pub percent: Decimal,
    pub amount: Decimal,
}

pub fn stored_line_discount(line: &serde_json::Value) -> Option<LineDiscount> {
    let percent = gmed_shared::money::json_discount_percent(line);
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

#[derive(Debug, Clone)]
pub struct EInvoiceReference {
    pub number: String,
    pub issue_date: NaiveDate,
}

pub const CREDIT_NOTE: &str = "credit_note";
pub const STORNO: &str = "storno";
pub const CREDIT_NOTE_REVERSAL: &str = "credit_note_reversal";

pub fn type_code(invoice_type: &str) -> &'static str {
    match invoice_type {
        "advance" => "386",
        CREDIT_NOTE | STORNO => "381",
        _ => "380",
    }
}

#[derive(Debug, Clone)]
pub struct EInvoice {
    pub number: String,
    pub invoice_type: String,
    pub issue_date: NaiveDate,
    pub due_date: Option<NaiveDate>,
    pub service_period: Option<(NaiveDate, NaiveDate)>,
    pub service_note: Option<String>,
    pub currency: String,
    pub order_number: Option<String>,
    pub buyer_reference: Option<String>,
    pub note: Option<String>,
    pub seller: EInvoiceParty,
    pub buyer: EInvoiceParty,
    pub lines: Vec<EInvoiceLine>,
    pub total_gross: Decimal,
    pub prepaid_amount: Decimal,
    pub prepaid_invoices: Vec<EInvoiceReference>,
    pub prepayment_note: Option<String>,
    pub received_note: Option<String>,
    pub bank_iban: Option<String>,
    pub bank_bic: Option<String>,
    pub bank_holder: Option<String>,
    pub payment_terms: Option<String>,
}

pub fn missing_requirements(invoice: &EInvoice) -> Vec<&'static str> {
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

pub fn split_german_address(raw: &str) -> (Option<String>, Option<String>, Option<String>) {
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
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

fn unsigned(value: Decimal) -> Decimal {
    if value.is_zero() {
        Decimal::ZERO
    } else {
        value
    }
}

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
    exemptions: Vec<String>,
    codes: Vec<Option<String>>,
    basis: Decimal,
    line_vat: Option<Decimal>,
}

impl TaxGroup {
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
    fn exemption_code(&self) -> Option<&str> {
        let first = self.codes.first()?.as_deref()?;
        self.codes
            .iter()
            .all(|code| code.as_deref() == Some(first))
            .then_some(first)
    }
}

pub fn line_exemption_reason(vat_rate: Decimal, is_cost_passthrough: bool) -> Option<&'static str> {
    if vat_rate > Decimal::ZERO {
        None
    } else if is_cost_passthrough {
        Some(PASSTHROUGH_EXEMPTION)
    } else {
        Some(ZERO_RATE_EXEMPTION)
    }
}

fn line_net(line: &EInvoiceLine) -> Decimal {
    round_cents(line.line_net)
}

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

pub fn buyer_vat_identifier(value: Option<&str>) -> Option<String> {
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

pub fn build_cii_xml(invoice: &EInvoice) -> String {
    let currency = escape(invoice.currency.trim());
    let groups = tax_groups(&invoice.lines);
    let line_total: Decimal = invoice.lines.iter().map(line_net).sum();
    let tax_total: Decimal = groups.iter().map(TaxGroup::vat).sum();
    let grand_total = line_total + tax_total;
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
    if let Some(order_number) = text(&invoice.order_number) {
        xml.push_str(&format!(
            "<ram:SellerOrderReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID></ram:SellerOrderReferencedDocument>",
            escape(order_number)
        ));
    }
    xml.push_str("</ram:ApplicableHeaderTradeAgreement>");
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

pub fn embed_xml_in_pdf(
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
    let metadata_id = document.add_object(
        Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            xmp.into_bytes(),
        )
        .with_compression(false),
    );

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

pub fn extract_xml_from_pdf(pdf: &[u8]) -> Option<String> {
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

#[doc(hidden)]
pub fn test_sample() -> EInvoice {
    crate::samples::sample()
}

#[doc(hidden)]
pub fn export_samples_for_external_validation() {
    crate::samples::export_samples_for_external_validation();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::*;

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
        assert!(!xml.contains("<ram:ExemptionReasonCode>"));
        assert!(xml.contains("<ram:IBANID>DE02120300000000202051</ram:IBANID>"));
        assert!(xml.contains("Danke &amp; bis bald &lt;GMed&gt;"));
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

        let xml = build_cii_xml(&sample_concierge_without_line_vat());
        assert!(xml.contains("<ram:CalculatedAmount>5.72</ram:CalculatedAmount>"));
        assert!(xml.contains("<ram:RoundingAmount>0.01</ram:RoundingAmount>"));
        assert!(xml.contains("<ram:DuePayableAmount>35.82</ram:DuePayableAmount>"));

        let mut unrounded = sample_concierge_cents();
        unrounded.lines[0].quantity = dec("1.5");
        unrounded.lines[0].unit_net = dec("6.685");
        unrounded.lines[0].line_net = dec("10.0275");
        let xml = build_cii_xml(&unrounded);
        assert!(xml.contains("<ram:LineTotalAmount>30.09</ram:LineTotalAmount><ram:TaxBasisTotalAmount>30.09</ram:TaxBasisTotalAmount>"));
    }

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
        let mut invoice = sample();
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
        assert!(xml.contains("<ram:LineTotalAmount>524.00</ram:LineTotalAmount><ram:TaxBasisTotalAmount>524.00</ram:TaxBasisTotalAmount>"));
        assert!(xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">61.56</ram:TaxTotalAmount>"#));
        assert!(xml.contains("<ram:GrandTotalAmount>585.56</ram:GrandTotalAmount>"));
        assert!(!xml.contains("RoundingAmount"));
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
        assert!(xml.contains("<ram:LineTotalAmount>3360.00</ram:LineTotalAmount><ram:TaxBasisTotalAmount>3360.00</ram:TaxBasisTotalAmount>"));
        assert!(
            xml.contains(r#"<ram:TaxTotalAmount currencyID="EUR">248.90</ram:TaxTotalAmount>"#)
        );
        assert!(xml.contains("<ram:GrandTotalAmount>3608.90</ram:GrandTotalAmount><ram:TotalPrepaidAmount>1000.00</ram:TotalPrepaidAmount><ram:DuePayableAmount>2608.90</ram:DuePayableAmount>"));
        assert!(!xml.contains("RoundingAmount"));
        assert!(xml.contains(concat!(
            "</ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
            "<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>INV-2026-0002</ram:IssuerAssignedID>",
            r#"<ram:FormattedIssueDateTime><qdt:DateTimeString format="102">20260920</qdt:DateTimeString></ram:FormattedIssueDateTime>"#,
            "</ram:InvoiceReferencedDocument></ram:ApplicableHeaderTradeSettlement>"
        )));
        assert!(xml.contains("MwSt. 59,85 €"));
        assert_eq!(xml.matches("<ram:IncludedNote>").count(), 1);
        assert!(xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(xml.contains(concat!(
            "</ram:ApplicableTradeTax><ram:BillingSpecifiedPeriod>",
            r#"<ram:StartDateTime><udt:DateTimeString format="102">20260921</udt:DateTimeString></ram:StartDateTime>"#,
            r#"<ram:EndDateTime><udt:DateTimeString format="102">20260928</udt:DateTimeString></ram:EndDateTime>"#,
            "</ram:BillingSpecifiedPeriod><ram:SpecifiedTradePaymentTerms>"
        )));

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
        let mut advance = sample();
        advance.invoice_type = "advance".to_string();
        let xml = build_cii_xml(&advance);
        assert!(!xml.contains("ActualDeliverySupplyChainEvent"));
        assert!(xml.contains("<ram:BillingSpecifiedPeriod>"));
        let xml = build_cii_xml(&sample_exempt_only());
        assert!(xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(!xml.contains("BillingSpecifiedPeriod"));
        assert!(!xml.contains("InvoiceReferencedDocument"));
    }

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

    #[test]
    fn the_exempt_breakdown_names_each_profile_reason() {
        let generic = gmed_shared::tax_exemptions::Exemption {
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
        invoice.lines[1].exemption = Some(gmed_shared::tax_exemptions::Exemption::medical());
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

    #[test]
    fn samples_can_be_exported_for_external_validation() {
        super::export_samples_for_external_validation();
    }

    #[test]
    fn a_line_unit_label_gives_its_un_ece_code() {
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
