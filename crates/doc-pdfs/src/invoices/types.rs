use chrono::{DateTime, Days, NaiveDate, Utc};
use gmed_billing_core::credit_notes::{CreditNoteLine, ExistingCredit, creditable_lines};
use gmed_pdf_core::patient_pdf_brand::PatientPdfBrand;
use gmed_shared::money::{CommercialRounding, json_discount_percent, round_cents};
use gmed_shared::tax_exemptions::{Exemption, MEDICAL_REASON, PASSTHROUGH_REASON};
use printpdf::{Op, PdfFontHandle, PdfPage};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::country::{country_code, german_document_country};

pub const STORNO_DOCUMENT: &str = "storno";
pub const DEFAULT_DUNNING_PAYMENT_TERM_DAYS: u64 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvoicePdfLineDiscount {
    pub percent: Decimal,
    pub amount: Decimal,
}

pub fn stored_line_discount(line: &Value) -> Option<InvoicePdfLineDiscount> {
    let percent = json_discount_percent(line);
    if percent <= Decimal::ZERO {
        return None;
    }
    let amount = match line.get("discount_amount")? {
        Value::String(text) => text.trim().parse::<Decimal>().ok()?,
        Value::Number(number) => number.to_string().parse::<Decimal>().ok()?,
        _ => return None,
    };
    (amount > Decimal::ZERO).then_some(InvoicePdfLineDiscount {
        percent,
        amount: round_cents(amount),
    })
}

pub fn line_exemption_reason(vat_rate: Decimal, is_cost_passthrough: bool) -> Option<&'static str> {
    if vat_rate > Decimal::ZERO {
        None
    } else if is_cost_passthrough {
        Some(PASSTHROUGH_REASON)
    } else {
        Some(MEDICAL_REASON)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServiceDays {
    pub day: NaiveDate,
    pub until: Option<NaiveDate>,
}

impl ServiceDays {
    pub fn single(day: NaiveDate) -> Self {
        Self { day, until: None }
    }

    pub fn label_de(&self) -> String {
        let day = self.day.format("%d.%m.%Y").to_string();
        match self.until {
            Some(until) => format!("{day}–{}", until.format("%d.%m.%Y")),
            None => day,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InvoiceLineTerms {
    pub unit: Option<String>,
    pub exemption: Option<Exemption>,
    pub german_description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InvoiceRecipient {
    pub name: String,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub email: Option<String>,
    pub is_payer: bool,
    pub kind: String,
    pub frozen: bool,
    pub service_recipient_name: Option<String>,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
    pub buyer_reference: Option<String>,
    pub provider_id: Option<Uuid>,
    pub provider_doctor_id: Option<Uuid>,
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
}

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

pub fn missing_address_parts(recipient: &InvoiceRecipient) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if recipient.name.trim().is_empty() {
        missing.push("name");
    }
    if recipient.street.is_none() {
        missing.push("street");
    }
    if recipient.zip.is_none() {
        missing.push("zip");
    }
    if recipient.city.is_none() {
        missing.push("city");
    }
    if recipient.country_code.is_none() {
        missing.push("country");
    }
    missing
}

impl InvoiceRecipient {
    pub fn from_json(value: &Value, frozen: bool) -> Self {
        let text = |key: &str| clean(value.get(key).and_then(Value::as_str));
        let uuid = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw.trim()).ok())
        };
        let country = text("country");
        Self {
            name: text("name").unwrap_or_default(),
            address_supplement: text("address_supplement"),
            street: text("street"),
            zip: text("zip"),
            city: text("city"),
            country_code: country_code(country.as_deref(), text("residence_country").as_deref()),
            country,
            email: text("email"),
            is_payer: value
                .get("is_payer")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            kind: text("kind").unwrap_or_else(|| "patient".to_string()),
            frozen,
            service_recipient_name: text("service_recipient_name"),
            vat_id: text("vat_id"),
            tax_number: text("tax_number"),
            buyer_reference: text("buyer_reference"),
            provider_id: uuid("provider_id"),
            provider_doctor_id: uuid("provider_doctor_id"),
            entity_type: text("entity_type"),
            entity_id: uuid("entity_id"),
        }
    }

    pub fn address_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(supplement) = clean(self.address_supplement.as_deref()) {
            lines.push(supplement);
        }
        if let Some(street) = &self.street {
            lines.push(street.clone());
        }
        let locality = [self.zip.as_deref(), self.city.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if !locality.is_empty() {
            lines.push(locality);
        }
        if let Some(country) = &self.country {
            lines.push(german_document_country(country));
        }
        lines
    }

    pub fn is_third_party_payer(&self) -> bool {
        self.is_payer && self.service_recipient_name.is_some()
    }

    pub fn has_postal_address(&self) -> bool {
        self.street.is_some() && (self.zip.is_some() || self.city.is_some())
    }

    pub fn has_complete_address(&self) -> bool {
        missing_address_parts(self).is_empty()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "email": self.email,
            "is_payer": self.is_payer,
            "kind": self.kind,
            "frozen": self.frozen,
            "service_recipient_name": self.service_recipient_name,
            "vat_id": self.vat_id,
            "tax_number": self.tax_number,
            "buyer_reference": self.buyer_reference,
            "provider_id": self.provider_id,
            "provider_doctor_id": self.provider_doctor_id,
            "entity_type": self.entity_type,
            "entity_id": self.entity_id,
            "has_postal_address": self.has_postal_address(),
            "has_complete_address": self.has_complete_address(),
            "missing_address_parts": missing_address_parts(self),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatedServicePeriod {
    pub from: Option<NaiveDate>,
    pub to: NaiveDate,
}

impl StatedServicePeriod {
    pub fn from_columns(from: Option<NaiveDate>, to: Option<NaiveDate>) -> Option<Self> {
        to.map(|to| Self { from, to })
    }

    pub fn range(self) -> Option<(NaiveDate, NaiveDate)> {
        self.from.map(|from| (from, self.to))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivedPayment {
    pub received_on: NaiveDate,
    pub amount: Decimal,
}

impl ReceivedPayment {
    pub fn from_columns(on: Option<NaiveDate>, amount: Option<Decimal>) -> Option<Self> {
        on.zip(amount).map(|(received_on, amount)| Self {
            received_on,
            amount,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetOffAdvanceRest {
    pub invoice_number: String,
    pub amount: Decimal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServicesNotRendered {
    #[default]
    None,
    Some,
    All,
}

impl ServicesNotRendered {
    pub fn any(self) -> bool {
        self != Self::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VatGroupKind {
    Taxed,
    ZeroRated,
    Passthrough,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VatBreakdownRow {
    pub kind: VatGroupKind,
    pub rate: Decimal,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
}

fn vat_group_kind(vat_rate: Decimal, is_cost_passthrough: bool) -> VatGroupKind {
    if vat_rate > Decimal::ZERO {
        VatGroupKind::Taxed
    } else if is_cost_passthrough {
        VatGroupKind::Passthrough
    } else {
        VatGroupKind::ZeroRated
    }
}

fn add_to_vat_rows(
    rows: &mut Vec<VatBreakdownRow>,
    kind: VatGroupKind,
    rate: Decimal,
    (net, vat, gross): (Decimal, Decimal, Decimal),
) {
    let rate = rate.normalize();
    match rows
        .iter_mut()
        .find(|row| row.kind == kind && row.rate == rate)
    {
        Some(row) => {
            row.net += net;
            row.vat += vat;
            row.gross += gross;
        }
        None => rows.push(VatBreakdownRow {
            kind,
            rate,
            net,
            vat,
            gross,
        }),
    }
}

pub fn finish_vat_rows(mut rows: Vec<VatBreakdownRow>) -> Vec<VatBreakdownRow> {
    for row in &mut rows {
        row.net = row.net.round_cents();
        row.vat = row.vat.round_cents();
        row.gross = row.gross.round_cents();
    }
    rows.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| right.rate.cmp(&left.rate))
    });
    rows
}

pub fn vat_breakdown(lines: &[InvoicePdfLineItem]) -> Vec<VatBreakdownRow> {
    let mut rows: Vec<VatBreakdownRow> = Vec::new();
    for line in lines {
        add_to_vat_rows(
            &mut rows,
            vat_group_kind(line.vat_rate_value, line.is_cost_passthrough),
            line.vat_rate_value,
            (line.line_net, line.line_vat, line.line_gross_value),
        );
    }
    finish_vat_rows(rows)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeductedAdvance {
    pub invoice_number: String,
    pub issue_date: NaiveDate,
    pub rows: Vec<VatBreakdownRow>,
}

pub fn advance_vat_rows(line_items: &Value, credits: &[ExistingCredit]) -> Vec<VatBreakdownRow> {
    let mut rows: Vec<VatBreakdownRow> = Vec::new();
    for line in creditable_lines(line_items, credits) {
        add_to_vat_rows(
            &mut rows,
            vat_group_kind(line.vat_rate, line.is_cost_passthrough),
            line.vat_rate,
            (
                line.net - line.credited_net,
                line.vat - line.credited_vat,
                line.gross - line.credited_gross,
            ),
        );
    }
    let mut rows = finish_vat_rows(rows);
    rows.retain(|row| row.gross > Decimal::ZERO);
    rows
}

pub fn deducted_advance_rows(
    advance_rows: &[VatBreakdownRow],
    amount: Decimal,
) -> Vec<VatBreakdownRow> {
    let amount = amount.round_cents();
    let total: Decimal = advance_rows.iter().map(|row| row.gross).sum();
    if amount <= Decimal::ZERO || total <= Decimal::ZERO {
        return Vec::new();
    }
    if amount >= total {
        return advance_rows.to_vec();
    }
    let share = |part: Decimal| (amount * part / total).round_cents();
    let mut rows = advance_rows
        .iter()
        .map(|row| {
            let (gross, vat) = (share(row.gross), share(row.vat));
            VatBreakdownRow {
                kind: row.kind,
                rate: row.rate,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect::<Vec<_>>();
    let rest = amount - rows.iter().map(|row| row.gross).sum::<Decimal>();
    if !rest.is_zero() {
        let index = rows
            .iter()
            .position(|row| row.kind != VatGroupKind::Passthrough)
            .unwrap_or(0);
        rows[index].gross += rest;
        rows[index].net += rest;
    }
    rows.retain(|row| !row.gross.is_zero() || !row.vat.is_zero());
    rows
}

pub fn zero_rate_exemption_note(lines: &[InvoicePdfLineItem]) -> Option<String> {
    let mut reasons: Vec<String> = Vec::new();
    for line in lines
        .iter()
        .filter(|line| !line.is_cost_passthrough && line.vat_rate_value <= Decimal::ZERO)
    {
        let reason = line
            .exemption_reason
            .clone()
            .or_else(|| line_exemption_reason(line.vat_rate_value, false).map(str::to_string));
        if let Some(reason) = reason
            && !reasons.contains(&reason)
        {
            reasons.push(reason);
        }
    }
    (!reasons.is_empty()).then(|| reasons.join("; "))
}

#[derive(Clone)]
pub struct InvoicePdfLineItem {
    pub description: String,
    pub comment: Option<String>,
    pub service_day: Option<ServiceDays>,
    pub quantity: String,
    pub unit: Option<String>,
    pub unit_price: String,
    pub vat_rate: String,
    pub vat_rate_value: Decimal,
    pub is_cost_passthrough: bool,
    pub line_gross: String,
    pub line_net: Decimal,
    pub line_vat: Decimal,
    pub line_gross_value: Decimal,
    pub discount: Option<InvoicePdfLineDiscount>,
    pub exemption_reason: Option<String>,
}

#[derive(Clone)]
pub struct InvoicePdfAgency {
    pub name: String,
    pub care_of: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    pub bank_holder: Option<String>,
    pub bank_name: Option<String>,
    pub bank_swift: Option<String>,
    pub bank_iban: Option<String>,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
}

pub struct InvoicePdfContext {
    pub currency: String,
    pub invoice_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub invoice_number: String,
    pub invoice_type: String,
    pub released: bool,
    pub portal_visible: bool,
    pub hide_amounts_from_patient: bool,
    pub pdf_visible_to_patient: bool,
    pub issued_at: DateTime<Utc>,
    pub due_date: Option<NaiveDate>,
    pub payment_term_days: u64,
    pub total_net: String,
    pub total_vat: String,
    pub total_gross: String,
    pub prepayment_applied_amount: String,
    pub deducted_advances: Vec<DeductedAdvance>,
    pub advance_rests: Vec<SetOffAdvanceRest>,
    pub previous_interims: Vec<(String, Decimal)>,
    pub advance_cover_numbers: Vec<String>,
    pub notes: Option<String>,
    pub patient_pid: String,
    pub patient_name: String,
    pub patient_title: Option<String>,
    pub recipient: InvoiceRecipient,
    pub service_period: Option<(NaiveDate, NaiveDate)>,
    pub services_not_rendered: ServicesNotRendered,
    pub expected_service_period: Option<(NaiveDate, NaiveDate)>,
    pub stated_service_period: Option<StatedServicePeriod>,
    pub received_payment: Option<ReceivedPayment>,
    pub quote_number: Option<String>,
    pub language: String,
    pub pay_link_url: Option<String>,
    pub line_items: Vec<InvoicePdfLineItem>,
    pub agency: InvoicePdfAgency,
}

#[derive(Clone, Copy)]
pub enum InvoicePdfColor {
    Primary,
    Body,
    Muted,
}

#[derive(Clone, Copy)]
pub enum InvoicePdfCellAlign {
    Left,
    Right,
}

pub struct InvoicePdfLayout {
    pub pages: Vec<PdfPage>,
    pub page_ops: Vec<Op>,
    pub y_mm: f32,
    pub document_reference: String,
    pub brand: PatientPdfBrand,
    pub page_label: String,
    pub regular_font: PdfFontHandle,
    pub bold_font: PdfFontHandle,
    pub footer_side_lines: Vec<String>,
    pub active_table_header: Option<Vec<(String, f32, InvoicePdfCellAlign)>>,
    pub use_onest: bool,
    pub show_fold_marks: bool,
    pub is_probe: bool,
}

pub struct CreditNotePdfContext {
    pub credit_note_id: Uuid,
    pub invoice_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub transaction_type: String,
    pub document_number: String,
    pub reversed_document_number: Option<String>,
    pub reversed_issued_on: Option<NaiveDate>,
    pub reason: String,
    pub issued_on: NaiveDate,
    pub currency: String,
    pub amount_net: Decimal,
    pub amount_vat: Decimal,
    pub amount_gross: Decimal,
    pub lines: Option<Vec<CreditNoteLine>>,
    pub credit_portal_visible: bool,
    pub invoice_number: String,
    pub invoice_date: NaiveDate,
    pub invoice_status: String,
    pub invoice_portal_visible: bool,
    pub hide_amounts_from_patient: bool,
    pub pdf_visible_to_patient: bool,
    pub order_number: Option<String>,
    pub patient_pid: String,
    pub patient_name: String,
    pub language: String,
    pub agency: PatientPdfBrand,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
    pub recipient: Option<InvoiceRecipient>,
    pub deducted_advances: Vec<DeductedAdvance>,
    pub agency_country_code: Option<String>,
    pub invoice_line_terms: Vec<InvoiceLineTerms>,
}

pub fn dunning_payment_due_date(letter_date: NaiveDate, term_days: u64) -> NaiveDate {
    letter_date
        .checked_add_days(Days::new(term_days))
        .unwrap_or(letter_date)
}

pub struct DunningLetterContext {
    pub level: String,
    pub letter_date: NaiveDate,
    pub payment_due_date: NaiveDate,
    pub invoice_number: String,
    pub invoice_date: NaiveDate,
    pub invoice_due_date: Option<NaiveDate>,
    pub currency: String,
    pub total_gross: Decimal,
    pub balance_due: Decimal,
    pub available_credit: Decimal,
    pub patient_name: String,
    pub patient_pid: String,
    pub language: String,
    pub recipient: InvoiceRecipient,
    pub agency: InvoicePdfAgency,
}
