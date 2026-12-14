use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use gmed_pdf_core::patient_pdf_brand::PatientPdfBrand;
use gmed_shared::money::{self, CommercialRounding};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::Value;

use super::types::{
    InvoicePdfAgency, InvoicePdfContext, InvoicePdfLineDiscount, InvoicePdfLineItem,
    stored_line_discount,
};

const COUNTERPARTY_LINE_SOURCE: &str = "counterparty_manual";

fn invoice_json_decimal(item: &Value, key: &str) -> Option<Decimal> {
    match item.get(key) {
        Some(Value::String(value)) => Decimal::from_str(value.trim()).ok(),
        Some(Value::Number(value)) => Decimal::from_str(&value.to_string()).ok(),
        _ => None,
    }
}

fn line_comment(item: &Value) -> Option<String> {
    item.get("comment")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|comment| !comment.is_empty())
        .map(str::to_string)
}

/// «Rabatt 10 %: −36,00 € netto», the line printed under a discounted
/// position of an invoice or credit note.
pub fn invoice_pdf_discount_text(
    language: &str,
    discount: InvoicePdfLineDiscount,
    currency: &str,
) -> String {
    format!(
        "{} {} %: {} {}",
        invoice_pdf_label(language, "line_discount"),
        format_invoice_pdf_number(language, &discount.percent.to_string()),
        format_invoice_pdf_deduction(&discount.amount.to_string(), currency),
        invoice_pdf_label(language, "net_suffix"),
    )
}

pub fn invoice_pdf_label<'a>(language: &str, key: &'a str) -> &'a str {
    match (language, key) {
        ("uk", "invoice_title") => "Рахунок",
        ("ru", "invoice_title") => "Счёт",
        ("en", "invoice_title") => "Invoice",
        (_, "invoice_title") => "Rechnung",
        ("uk", "page_label") => "Сторінка",
        ("ru", "page_label") => "Страница",
        ("en", "page_label") => "Page",
        (_, "page_label") => "Seite",
        ("uk", "issued_on") => "Дата рахунку",
        ("ru", "issued_on") => "Дата счёта",
        ("en", "issued_on") => "Invoice date",
        (_, "issued_on") => "Rechnungsdatum",
        ("uk", "draft_number") => "Чернетка",
        ("ru", "draft_number") => "Черновик",
        ("en", "draft_number") => "Draft",
        (_, "draft_number") => "Entwurf",
        ("uk", "draft_notice") => {
            "ЧЕРНЕТКА — не є рахунком. Номер і дату рахунку буде присвоєно під час випуску."
        }
        ("ru", "draft_notice") => {
            "ЧЕРНОВИК — не является счётом. Номер и дата счёта присваиваются при выпуске."
        }
        ("en", "draft_notice") => {
            "DRAFT – not a valid invoice. The number and invoice date are assigned on release."
        }
        (_, "draft_notice") => {
            "ENTWURF – keine gültige Rechnung. Nummer und Rechnungsdatum werden bei der Ausstellung vergeben."
        }
        ("uk", "invoice_number") => "Номер рахунку",
        ("ru", "invoice_number") => "Номер счёта",
        ("en", "invoice_number") => "Invoice number",
        (_, "invoice_number") => "Rechnungsnummer",
        ("uk", "recipient_heading") => "Одержувач рахунку",
        ("ru", "recipient_heading") => "Получатель счёта",
        ("en", "recipient_heading") => "Bill to",
        (_, "recipient_heading") => "Rechnungsempfänger",
        ("uk", "service_period") => "Період надання послуг",
        ("ru", "service_period") => "Период оказания услуг",
        ("en", "service_period") => "Service period",
        (_, "service_period") => "Leistungszeitraum",
        ("uk", "service_date") => "Дата надання послуг",
        ("ru", "service_date") => "Дата оказания услуг",
        ("en", "service_date") => "Service date",
        (_, "service_date") => "Leistungsdatum",
        // § 14 Abs. 4 Nr. 6 UStG, UStAE 14.5 Abs. 17: an invoice for services
        // still ahead says so instead of a service date.
        ("uk", "service_not_rendered") => "послуги ще не надано (рахунок до надання послуг)",
        ("ru", "service_not_rendered") => "услуги ещё не оказаны (счёт до оказания услуг)",
        ("en", "service_not_rendered") => "not yet rendered (invoiced before the service)",
        (_, "service_not_rendered") => {
            "Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)"
        }
        // Next to the date of the rendered services: the services the same
        // invoice bills ahead of their delivery.
        ("uk", "service_remaining") => "Решта послуг",
        ("ru", "service_remaining") => "Остальные услуги",
        ("en", "service_remaining") => "Other services",
        (_, "service_remaining") => "Übrige Leistungen",
        ("uk", "service_date_is_invoice_date") => "відповідає даті рахунку",
        ("ru", "service_date_is_invoice_date") => "соответствует дате счёта",
        ("en", "service_date_is_invoice_date") => "same as the invoice date",
        (_, "service_date_is_invoice_date") => "entspricht dem Rechnungsdatum",
        ("uk", "column_net") => "Нетто",
        ("ru", "column_net") => "Нетто",
        ("en", "column_net") => "Net",
        (_, "column_net") => "Netto",
        ("uk", "column_vat") => "ПДВ",
        ("ru", "column_vat") => "НДС",
        ("en", "column_vat") => "VAT",
        (_, "column_vat") => "MwSt.",
        ("uk", "column_gross") => "Брутто",
        ("ru", "column_gross") => "Брутто",
        ("en", "column_gross") => "Gross",
        (_, "column_gross") => "Brutto",
        ("uk", "vat_group_zero_rated") => "0 % (звільнено від ПДВ)",
        ("ru", "vat_group_zero_rated") => "0 % (освобождено от НДС)",
        ("en", "vat_group_zero_rated") => "0 % (VAT exempt)",
        (_, "vat_group_zero_rated") => "0 % (steuerbefreit)",
        ("uk", "vat_group_passthrough") => "Перевиставлені витрати (0 %)",
        ("ru", "vat_group_passthrough") => "Перевыставленные расходы (0 %)",
        ("en", "vat_group_passthrough") => "Pass-through costs (0 %)",
        (_, "vat_group_passthrough") => "Durchlaufende Posten (0 %)",
        ("uk", "vat_total_row") => "Разом",
        ("ru", "vat_total_row") => "Итого",
        ("en", "vat_total_row") => "Total",
        (_, "vat_total_row") => "Summe",
        ("uk", "invoice_amount") => "Сума рахунку",
        ("ru", "invoice_amount") => "Сумма счёта",
        ("en", "invoice_amount") => "Invoice total",
        (_, "invoice_amount") => "Rechnungsbetrag",
        ("uk", "amount_payable") => "До сплати",
        ("ru", "amount_payable") => "К оплате",
        ("en", "amount_payable") => "Amount due",
        (_, "amount_payable") => "Zahlbetrag",
        ("uk", "vat_exemption_note") => "Звільнення від ПДВ",
        ("ru", "vat_exemption_note") => "Освобождение от НДС",
        ("en", "vat_exemption_note") => "VAT exemption",
        (_, "vat_exemption_note") => "Steuerbefreiung",
        // Owner 2026-11-16: issue date and «payable by» date are two rows.
        ("uk", "due_date") => "Сплатити до",
        ("ru", "due_date") => "Оплатить до",
        ("en", "due_date") => "Payable by",
        (_, "due_date") => "Zahlbar bis",
        // The invoice names the client «Kunde» (owner 2026-12-13).
        ("uk", "patient_id") => "ID клієнта",
        ("ru", "patient_id") => "ID клиента",
        ("en", "patient_id") => "Customer ID",
        (_, "patient_id") => "Kunden-ID",
        ("uk", "patient_name") => "Клієнт",
        ("ru", "patient_name") => "Клиент",
        ("en", "patient_name") => "Customer",
        (_, "patient_name") => "Kunde",
        // Owner 2026-12-13: the line above the positions, the note under
        // the totals and the label of the bank details, on every invoice.
        ("uk", "items_intro") => "За наші послуги дозвольте виставити:",
        ("ru", "items_intro") => "За наши услуги позвольте выставить:",
        ("en", "items_intro") => "For our services we charge:",
        (_, "items_intro") => "Für unsere Bemühungen erlauben wir uns zu berechnen:",
        ("uk", "service_date_note") => {
            "Якщо не вказано інше, дата надання послуг відповідає даті рахунку."
        }
        ("ru", "service_date_note") => {
            "Если не указано иное, дата оказания услуг соответствует дате счёта."
        }
        ("en", "service_date_note") => {
            "Unless stated otherwise, the service date is the invoice date."
        }
        (_, "service_date_note") => {
            "Wenn nicht anders angegeben entspricht das Leistungsdatum dem Rechnungsdatum."
        }
        ("uk", "bank_details") => "Банківські реквізити:",
        ("ru", "bank_details") => "Банковские реквизиты:",
        ("en", "bank_details") => "Bank details:",
        (_, "bank_details") => "Bankverbindung:",
        ("uk", "service_recipient") => "Отримувач послуг (Leistungsempfänger)",
        ("ru", "service_recipient") => "Получатель услуг (Leistungsempfänger)",
        ("en", "service_recipient") => "Service recipient (Leistungsempfänger)",
        (_, "service_recipient") => "Leistungsempfänger",
        ("uk", "order_number") => "Замовлення",
        ("ru", "order_number") => "Заказ",
        ("en", "order_number") => "Order",
        (_, "order_number") => "Auftrag",
        ("uk", "quote_number") => "Кошторис",
        ("ru", "quote_number") => "Смета",
        ("en", "quote_number") => "Quote",
        (_, "quote_number") => "Angebot",
        ("uk", "vat_id") => "ІПН ПДВ (USt-IdNr.)",
        ("ru", "vat_id") => "ИНН НДС (USt-IdNr.)",
        ("en", "vat_id") => "VAT ID",
        (_, "vat_id") => "USt-IdNr.",
        ("uk", "tax_number") => "Податковий номер",
        ("ru", "tax_number") => "Налоговый номер",
        ("en", "tax_number") => "Tax number",
        (_, "tax_number") => "Steuernummer",
        ("uk", "invoice_type") => "Тип рахунку",
        ("ru", "invoice_type") => "Тип счёта",
        ("en", "invoice_type") => "Invoice type",
        (_, "invoice_type") => "Rechnungstyp",
        ("uk", "totals_heading") => "Підсумки",
        ("ru", "totals_heading") => "Итоги",
        ("en", "totals_heading") => "Totals",
        (_, "totals_heading") => "Summen",
        ("uk", "total_net") => "Нетто",
        ("ru", "total_net") => "Нетто",
        ("en", "total_net") => "Net total",
        (_, "total_net") => "Netto",
        ("uk", "total_vat") => "ПДВ",
        ("ru", "total_vat") => "НДС",
        ("en", "total_vat") => "VAT",
        (_, "total_vat") => "MwSt.",
        ("uk", "total_gross") => "Брутто",
        ("ru", "total_gross") => "Итого",
        ("en", "total_gross") => "Gross total",
        (_, "total_gross") => "Brutto",
        ("uk", "paid_amount") => "Сплачено",
        ("ru", "paid_amount") => "Оплачено",
        ("en", "paid_amount") => "Paid amount",
        (_, "paid_amount") => "Bezahlt",
        ("uk", "credited_amount") => "Кредит-ноти",
        ("ru", "credited_amount") => "Кредит-ноты",
        ("en", "credited_amount") => "Credit notes",
        (_, "credited_amount") => "Gutschriften",
        // Short: a summary label (see `summary_row`).
        ("uk", "prepayment_applied") => "Передоплата",
        ("ru", "prepayment_applied") => "Предоплата",
        ("en", "prepayment_applied") => "Advance payments",
        (_, "prepayment_applied") => "Anzahlungen",
        // Settlement invoice: advances and the VAT they carried are deducted
        // (§ 14 Abs. 5 Satz 2 UStG).
        ("uk", "advances_heading") => "За вирахуванням отриманих передоплат",
        ("ru", "advances_heading") => "За вычетом полученных предоплат",
        ("en", "advances_heading") => "Less advance payments received",
        (_, "advances_heading") => "Abzüglich geleisteter Anzahlungen",
        ("uk", "advance_invoice") => "Авансовий рахунок",
        ("ru", "advance_invoice") => "Авансовый счёт",
        ("en", "advance_invoice") => "Advance invoice",
        (_, "advance_invoice") => "Anzahlungsrechnung",
        ("uk", "dated") => "від",
        ("ru", "dated") => "от",
        ("en", "dated") => "dated",
        (_, "dated") => "vom",
        ("uk", "advances_total") => "Разом передоплати",
        ("ru", "advances_total") => "Итого предоплаты",
        ("en", "advances_total") => "Total advance payments",
        (_, "advances_total") => "Summe Anzahlungen",
        ("uk", "remaining_amount") => "Залишок",
        ("ru", "remaining_amount") => "Остаток",
        ("en", "remaining_amount") => "Remaining amount",
        (_, "remaining_amount") => "Verbleibender Betrag",
        ("uk", "remaining_payable") => "Залишок до сплати",
        ("ru", "remaining_payable") => "Остаток к оплате",
        ("en", "remaining_payable") => "Remaining amount due",
        (_, "remaining_payable") => "Verbleibender Zahlbetrag",
        ("uk", "advance_rest_set_off") => "Залишок авансу",
        ("ru", "advance_rest_set_off") => "Остаток аванса",
        ("en", "advance_rest_set_off") => "Advance rest set off",
        (_, "advance_rest_set_off") => "Restbetrag Anzahlung",
        ("uk", "previous_interims") => "Уже виставлено проміжними рахунками (не входить у цю суму)",
        ("ru", "previous_interims") => {
            "Уже выставлено промежуточными счетами (не входит в эту сумму)"
        }
        ("en", "previous_interims") => {
            "Already billed by interim invoices (not included in this amount)"
        }
        (_, "previous_interims") => {
            "Bereits mit Zwischenrechnung abgerechnet (nicht in diesem Betrag enthalten)"
        }
        ("uk", "balance_due") => "До сплати",
        ("ru", "balance_due") => "Остаток",
        ("en", "balance_due") => "Balance due",
        (_, "balance_due") => "Offener Betrag",
        ("uk", "items_heading") => "Позиції",
        ("ru", "items_heading") => "Позиции",
        ("en", "items_heading") => "Line items",
        (_, "items_heading") => "Positionen",
        ("uk", "item_description") => "Позиція",
        ("ru", "item_description") => "Позиция",
        ("en", "item_description") => "Item",
        (_, "item_description") => "Leistung",
        ("uk", "item_date") | ("ru", "item_date") => "Дата",
        ("en", "item_date") => "Date",
        (_, "item_date") => "Datum",
        ("uk", "item_quantity") => "К-сть",
        ("ru", "item_quantity") => "Кол-во",
        ("en", "item_quantity") => "Qty",
        (_, "item_quantity") => "Menge",
        ("uk", "item_unit_price") => "Ціна нетто",
        ("ru", "item_unit_price") => "Цена нетто",
        ("en", "item_unit_price") => "Unit price net",
        (_, "item_unit_price") => "Einzelpreis netto",
        ("uk", "item_vat_rate") => "Ставка ПДВ",
        ("ru", "item_vat_rate") => "Ставка НДС",
        ("en", "item_vat_rate") => "VAT rate",
        (_, "item_vat_rate") => "MwSt.-Satz",
        ("uk", "item_total") => "Сума брутто",
        ("ru", "item_total") => "Сумма брутто",
        ("en", "item_total") => "Total gross",
        (_, "item_total") => "Gesamt brutto",
        ("uk", "item_net") => "Нетто рядка",
        ("ru", "item_net") => "Нетто позиции",
        ("en", "item_net") => "Line net",
        (_, "item_net") => "Position netto",
        ("uk", "item_vat") => "ПДВ рядка",
        ("ru", "item_vat") => "НДС позиции",
        ("en", "item_vat") => "Line VAT",
        (_, "item_vat") => "Position MwSt.",
        ("uk", "line_discount") => "Знижка",
        ("ru", "line_discount") => "Скидка",
        ("en", "line_discount") => "Discount",
        (_, "line_discount") => "Rabatt",
        ("uk", "net_suffix") => "нетто",
        ("ru", "net_suffix") => "нетто",
        ("en", "net_suffix") => "net",
        (_, "net_suffix") => "netto",
        ("uk", "cost_passthrough") => "Без ПДВ як перевиставлені витрати",
        ("ru", "cost_passthrough") => "Без НДС как перевыставленные расходы",
        ("en", "cost_passthrough") => "VAT-free cost passthrough item",
        (_, "cost_passthrough") => "MwSt-freie Durchlaufkostenposition",
        ("uk", "payment_details") => "Платіжні реквізити",
        ("ru", "payment_details") => "Платёжные реквизиты",
        ("en", "payment_details") => "Payment details",
        (_, "payment_details") => "Zahlungsdaten",
        ("uk", "pay_online") => "Оплатити онлайн",
        ("ru", "pay_online") => "Оплатить онлайн",
        ("en", "pay_online") => "Pay online",
        (_, "pay_online") => "Online bezahlen",
        ("uk", "pay_online_hint") => "Скануйте QR-код або відкрийте посилання",
        ("ru", "pay_online_hint") => "Отсканируйте QR-код или откройте ссылку",
        ("en", "pay_online_hint") => "Scan the QR code or open the link",
        (_, "pay_online_hint") => "QR-Code scannen oder Link öffnen",
        ("uk", "bank_holder") => "Одержувач",
        ("ru", "bank_holder") => "Получатель",
        ("en", "bank_holder") => "Account holder",
        (_, "bank_holder") => "Kontoinhaber",
        ("uk", "bank_name") => "Банк",
        ("ru", "bank_name") => "Банк",
        ("en", "bank_name") => "Bank",
        (_, "bank_name") => "Bank",
        ("uk", "bank_swift") => "SWIFT",
        ("ru", "bank_swift") => "SWIFT",
        ("en", "bank_swift") => "SWIFT",
        (_, "bank_swift") => "SWIFT-Code",
        ("uk", "bank_iban") => "IBAN",
        ("ru", "bank_iban") => "IBAN",
        ("en", "bank_iban") => "IBAN",
        (_, "bank_iban") => "IBAN",
        ("uk", "notes_heading") => "Примітки",
        ("ru", "notes_heading") => "Примечания",
        ("en", "notes_heading") => "Notes",
        (_, "notes_heading") => "Hinweise",
        ("uk", "note_label") => "Примітка",
        ("ru", "note_label") => "Примечание",
        ("en", "note_label") => "Note",
        (_, "note_label") => "Notiz",
        ("uk", "dunning_heading") => "Нагадування про оплату",
        ("ru", "dunning_heading") => "Напоминания об оплате",
        ("en", "dunning_heading") => "Dunning history",
        (_, "dunning_heading") => "Mahnverlauf",
        ("uk", "no_items") => "Позиції ще не матеріалізовані.",
        ("ru", "no_items") => "Позиции ещё не материализованы.",
        ("en", "no_items") => "No invoice items have been materialized yet.",
        (_, "no_items") => "Es wurden noch keine Rechnungspositionen materialisiert.",
        ("uk", "generated_footer") => "Згенеровано",
        ("ru", "generated_footer") => "Сгенерировано",
        ("en", "generated_footer") => "Generated",
        (_, "generated_footer") => "Erzeugt",
        // An advance bills services still ahead: their planned period.
        ("uk", "expected_service_period") => "Очікуваний період надання послуг",
        ("ru", "expected_service_period") => "Предполагаемый период оказания услуг",
        ("en", "expected_service_period") => "Expected service period",
        (_, "expected_service_period") => "Voraussichtlicher Leistungszeitraum",
        ("uk", "expected_service_date") => "Очікувана дата надання послуг",
        ("ru", "expected_service_date") => "Предполагаемая дата оказания услуг",
        ("en", "expected_service_date") => "Expected service date",
        (_, "expected_service_date") => "Voraussichtliches Leistungsdatum",
        // A period of which only the end is known: «bis 11.2026».
        ("uk", "period_until") => "до",
        ("ru", "period_until") => "до",
        ("en", "period_until") => "until",
        (_, "period_until") => "bis",
        // Money that arrived before the invoice was issued (owner 2026-11-17).
        ("uk", "payment_received_on") => "Оплату отримано",
        ("ru", "payment_received_on") => "Оплата получена",
        ("en", "payment_received_on") => "Payment received on",
        (_, "payment_received_on") => "Zahlung erhalten am",
        ("uk", "payment_status") => "Статус оплати",
        ("ru", "payment_status") => "Статус оплаты",
        ("en", "payment_status") => "Payment status",
        (_, "payment_status") => "Zahlungsstatus",
        ("uk", "already_paid") => "Вже сплачено",
        ("ru", "already_paid") => "Уже оплачено",
        ("en", "already_paid") => "Already paid",
        (_, "already_paid") => "Bereits bezahlt",
        // Received beyond the invoice amount: kept as the patient's credit.
        ("uk", "overpayment") => "Переплата (на балансі)",
        ("ru", "overpayment") => "Переплата (на балансе)",
        ("en", "overpayment") => "Overpayment (credit)",
        (_, "overpayment") => "Überzahlung (Guthaben)",
        ("uk", "received_applied") => "зараховано на рахунок",
        ("ru", "received_applied") => "зачтено в счёт",
        ("en", "received_applied") => "applied to the invoice",
        (_, "received_applied") => "auf die Rechnung angerechnet",
        _ => key,
    }
}

/// Subtitle printed above «RECHNUNG» on the PDF: only advance invoices print
/// «Vorauszahlung»; regular/interim/final invoices simply print «RECHNUNG» so
/// a late follow-up invoice never contradicts a prior «Schlussrechnung» label
/// (client 2026-12-07).
pub fn invoice_pdf_type_label(language: &str, value: &str) -> Option<&'static str> {
    match (language, value) {
        ("uk", "advance") => Some("Авансовий"),
        ("ru", "advance") => Some("Авансовый"),
        ("en", "advance") => Some("Advance"),
        (_, "advance") => Some("Vorauszahlung"),
        _ => None,
    }
}

/// The language of an invoice, a correction and a dunning letter: always
/// German, whatever the patient speaks (client 2026-11-21: «Всі рахунки 100%
/// на німецькій»; another language only as a translated copy). The patient's
/// languages are kept in the signature for that copy.
pub fn resolve_invoice_pdf_language(_patient_languages: &[String]) -> String {
    "de".to_string()
}

/// Ukrainian is no document language any more (owner 2026-12-09, QA T9-15): a
/// `uk` recipient language saved before counts as none for every document
/// rendered from now on. An invoice issued in Ukrainian keeps its stored copy.
pub fn is_retired_document_language(language: &str) -> bool {
    matches!(language.trim().to_ascii_lowercase().as_str(), "uk" | "ua")
}

pub fn invoice_pdf_value_to_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        _ => String::new(),
    }
}

pub fn parse_invoice_pdf_line_items(line_items: &Value) -> Vec<InvoicePdfLineItem> {
    let Some(items) = line_items.as_array() else {
        return Vec::new();
    };

    items
        .iter()
        .map(|item| {
            let vat_rate_value = invoice_json_decimal(item, "vat_rate").unwrap_or(Decimal::ZERO);
            // Legacy lines may lack stored amounts; derive them the way new
            // lines are computed.
            let amounts = money::line_amounts(
                invoice_json_decimal(item, "quantity").unwrap_or(Decimal::ONE),
                invoice_json_decimal(item, "unit_price").unwrap_or(Decimal::ZERO),
                vat_rate_value,
                money::json_discount_percent(item),
            );
            let (net, vat, gross) = (amounts.net, amounts.vat, amounts.gross);
            let line_net = invoice_json_decimal(item, "line_net").unwrap_or(net);
            let line_vat = invoice_json_decimal(item, "line_vat").unwrap_or(vat);
            let line_gross_value = invoice_json_decimal(item, "line_gross").unwrap_or(gross);
            InvoicePdfLineItem {
                description: invoice_pdf_value_to_string(item.get("description")),
                comment: line_comment(item),
                service_day: None,
                quantity: invoice_pdf_value_to_string(item.get("quantity")),
                unit: (item.get("source").and_then(Value::as_str)
                    == Some(COUNTERPARTY_LINE_SOURCE))
                .then(|| item.get("unit").and_then(Value::as_str))
                .flatten()
                .map(str::trim)
                .filter(|unit| !unit.is_empty())
                .map(str::to_string),
                unit_price: invoice_pdf_value_to_string(item.get("unit_price")),
                vat_rate: invoice_pdf_value_to_string(item.get("vat_rate")),
                vat_rate_value,
                is_cost_passthrough: money::json_line_pass_through(item),
                line_gross: invoice_pdf_value_to_string(item.get("line_gross")),
                line_net,
                line_vat,
                line_gross_value,
                discount: stored_line_discount(item),
                exemption_reason: None,
            }
        })
        .collect()
}

/// German money notation for the printed invoice: two decimals, dot-grouped
/// thousands, the symbol for euro and the ISO code for anything else.
/// An amount subtracted from the total: printed negative, and "0,00" rather
/// than "-0,00" when nothing was deducted.
pub fn format_invoice_pdf_deduction(raw: &str, currency: &str) -> String {
    let amount = Decimal::from_str_exact(raw.trim()).unwrap_or(Decimal::ZERO);
    format_invoice_pdf_money(&(-amount).to_string(), currency)
}

/// A quantity or rate as printed: stored values use a decimal point ("2.5",
/// "7.00"); German, Russian and Ukrainian invoices write a decimal comma and
/// no trailing zeros ("2,5", "7").
pub fn format_invoice_pdf_number(language: &str, raw: &str) -> String {
    let Ok(value) = Decimal::from_str_exact(raw.trim()) else {
        return raw.trim().to_string();
    };
    let plain = value.normalize().to_string();
    if language == "en" {
        plain
    } else {
        plain.replace('.', ",")
    }
}

/// Whether a stored amount prints as zero ("0,00") on the invoice.
pub fn invoice_pdf_amount_is_zero(raw: &str) -> bool {
    Decimal::from_str_exact(raw.trim())
        .unwrap_or(Decimal::ZERO)
        .round_cents()
        .is_zero()
}

pub fn format_invoice_pdf_money(raw: &str, currency: &str) -> String {
    let parsed = Decimal::from_str_exact(raw.trim()).unwrap_or(Decimal::ZERO);
    let cents = (parsed.abs().round_cents() * Decimal::from(100))
        .to_u128()
        .unwrap_or(0);
    let whole = (cents / 100).to_string();
    let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    let sign = if parsed.is_sign_negative() && cents > 0 {
        "-"
    } else {
        ""
    };
    let unit = if currency.eq_ignore_ascii_case("EUR") {
        "€"
    } else {
        currency
    };
    format!("{sign}{grouped},{:02} {unit}", cents % 100)
}

/// Calendar date of an invoice instant as printed on the document. The agency
/// invoices from Germany, so an invoice released at 00:30 local time (22:30 UTC
/// the evening before) carries the local day.
pub fn invoice_document_date(value: DateTime<Utc>) -> NaiveDate {
    value.with_timezone(&chrono_tz::Europe::Berlin).date_naive()
}

pub fn format_invoice_pdf_date(value: Option<NaiveDate>) -> String {
    value
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "—".to_string())
}

pub fn invoice_pdf_brand(agency: &InvoicePdfAgency) -> PatientPdfBrand {
    PatientPdfBrand {
        name: agency.name.clone(),
        responsible_person: agency.care_of.clone().unwrap_or_default(),
        address: agency.address.clone(),
        phone: agency.phone.clone(),
        email: agency.email.clone(),
        website: agency.website.clone(),
    }
}

pub fn invoice_pdf_bank_cells(
    language: &str,
    agency: &InvoicePdfAgency,
) -> Vec<(&'static str, String)> {
    let mut cells = Vec::new();
    for (key, value) in [
        ("bank_holder", agency.bank_holder.as_deref()),
        ("bank_name", agency.bank_name.as_deref()),
        ("bank_swift", agency.bank_swift.as_deref()),
        ("bank_iban", agency.bank_iban.as_deref()),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            cells.push((invoice_pdf_label(language, key), value.to_string()));
        }
    }
    cells
}

/// The right footer column of an invoice (client 2026-12-01): account
/// holder and bank, IBAN and BIC, the issuer's USt-IdNr. and Steuernummer.
pub fn invoice_pdf_footer_side_lines(language: &str, agency: &InvoicePdfAgency) -> Vec<String> {
    let clean = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let join = |parts: Vec<Option<String>>| {
        let parts = parts.into_iter().flatten().collect::<Vec<_>>();
        (!parts.is_empty()).then(|| parts.join(" · "))
    };
    let labelled = |key: &str, value: Option<&str>| {
        clean(value).map(|value| format!("{} {value}", invoice_pdf_label(language, key)))
    };
    [
        join(vec![
            clean(agency.bank_holder.as_deref()),
            clean(agency.bank_name.as_deref()),
        ])
        .map(|account| format!("{} {account}", invoice_pdf_label(language, "bank_details"))),
        labelled("bank_iban", agency.bank_iban.as_deref()),
        clean(agency.bank_swift.as_deref()).map(|swift| format!("BIC {swift}")),
        join(vec![
            labelled("vat_id", agency.vat_id.as_deref()),
            labelled("tax_number", agency.tax_number.as_deref()),
        ]),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn invoice_pdf_filename(context: &InvoicePdfContext) -> String {
    if !context.released {
        let id = context.invoice_id.simple().to_string();
        return format!("RECHNUNG-ENTWURF-{}.pdf", &id[..8]);
    }
    let base = context
        .invoice_number
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => ch,
        })
        .collect::<String>();
    format!("RECHNUNG-{}.pdf", base.trim())
}

pub fn previous_interims_text(
    language: &str,
    interims: &[(String, Decimal)],
    currency: &str,
) -> Option<String> {
    if interims.is_empty() {
        return None;
    }
    let list = interims
        .iter()
        .map(|(number, gross)| {
            format!(
                "{} ({})",
                number.trim(),
                format_invoice_pdf_money(&gross.to_string(), currency)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "{}: {list}",
        invoice_pdf_label(language, "previous_interims")
    ))
}
