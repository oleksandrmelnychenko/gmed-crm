use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate, Weekday};
use gmed_doc_engine::order_document_texts;
use gmed_shared::money;
use rust_decimal::Decimal;
use rust_decimal::prelude::FromPrimitive;
use serde_json::Value;
use uuid::Uuid;

use super::legal_forms_contracts::contract_line_vat_rate;
use super::types::{
    GeneratedAppointmentLine, GeneratedContractLineItem, GeneratedMedicationLine,
    GeneratedTreatmentPlanContext, GwgIdentityDocument, PaperIdentityNotes, TreatmentPlanLineKind,
};
use crate::country::german_document_country;

/// Shared base for the printable HTML previews. Do not fetch remote fonts
/// from a document containing patient information.
pub(super) const PREVIEW_STYLE: &str = r#"
    :root { color-scheme: light; }
    * { box-sizing: border-box; }
    body { margin: 0; background: #f3f5f7; color: #14171a; font-family: 'Onest Variable', Onest, Arial, sans-serif; }
    h1, h2, h3, strong { font-weight: 600; }
    .sheet, article { background: white; padding: clamp(18px, 4vw, 38px); }
    .badge { color: #474f5c; font-size: 12px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; }
    .meta-card { border-bottom: 1px solid #d6dbe0; padding: 10px 0; }
    .meta-card .label { display: block; margin-bottom: 6px; color: #474f5c; font-size: 11px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; }
    .footer { margin-top: 28px; padding-top: 12px; border-top: 1px solid #ccd1d9; color: #60646a; font-size: 12px; line-height: 1.5; }
"#;

pub fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub fn parse_eur_amount(value: &str) -> Option<f64> {
    normalized_eur_amount(value)?.parse::<f64>().ok()
}

pub fn parse_eur_decimal(value: &str) -> Option<Decimal> {
    normalized_eur_amount(value)?.parse::<Decimal>().ok()
}

pub fn normalized_eur_amount(value: &str) -> Option<String> {
    let mut cleaned = String::new();
    for ch in value.chars() {
        if ch.is_ascii_digit() || ch == ',' || ch == '.' {
            cleaned.push(ch);
        } else if !cleaned.is_empty() {
            break;
        }
    }
    let cleaned = cleaned.trim_matches(|c| c == ',' || c == '.');
    if cleaned.is_empty() {
        return None;
    }
    Some(if cleaned.contains(',') {
        cleaned.replace('.', "").replace(',', ".")
    } else {
        cleaned.to_string()
    })
}

pub fn parse_single_eur_amount(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    let mut numeric_end = 0;
    for (index, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() || ch == ',' || ch == '.' {
            numeric_end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if numeric_end == 0 {
        return None;
    }
    let suffix = trimmed[numeric_end..].trim();
    if !matches!(suffix, "" | "EUR" | "€") {
        return None;
    }
    parse_eur_amount(&trimmed[..numeric_end])
}

pub fn framework_contract_additional_costs_clause(cost_threshold: Option<&str>) -> String {
    let threshold = cost_threshold
        .map(str::trim)
        .and_then(money::parse_non_negative_amount)
        .map(format_eur_decimal);
    let condition = match threshold {
        Some(threshold) => format!(
            "Zusätzliche Kosten, die im Kostenvoranschlag nicht aufgeführt waren, und {threshold} der Gesamtsumme übersteigen,"
        ),
        None => "Zusätzliche Kosten, die im Kostenvoranschlag nicht aufgeführt waren,".to_string(),
    };
    format!(
        "{condition} bedürfen der schriftlichen Zustimmung des Auftraggebers. Schriftliche Zustimmung bedeutet, schriftlich gem. §126 BGB und Textform gem. §126 b BGB, sofern in dieser Vereinbarung nichts Abweichendes geregelt ist."
    )
}

pub fn doc_salutation(gender: &str) -> Option<String> {
    match gender {
        "male" => Some("Herr".to_string()),
        "female" => Some("Frau".to_string()),
        _ => None,
    }
}

pub fn format_eur(value: f64) -> String {
    format_eur_decimal(Decimal::from_f64(value).unwrap_or_default())
}

pub fn format_eur_decimal(value: Decimal) -> String {
    order_document_texts::format_money_de(value, "EUR")
}

pub fn fmt_money_de(raw: &str) -> String {
    match parse_eur_decimal(raw) {
        Some(amount) => format_eur_decimal(amount),
        None => raw.trim().to_string(),
    }
}

pub fn compute_line_item_totals(
    items: &[GeneratedContractLineItem],
) -> Option<(String, String, String)> {
    let mut net = Decimal::ZERO;
    let mut vat = Decimal::ZERO;
    for item in items {
        let line_net = if let Some(amount) = parse_eur_decimal(&item.line_gross) {
            money::round_cents(amount)
        } else if let Some(unit_price) = parse_eur_decimal(&item.unit_price) {
            let quantity = parse_eur_decimal(&item.quantity)
                .filter(|value| *value > Decimal::ZERO)
                .unwrap_or(Decimal::ONE);
            money::round_cents(unit_price * quantity)
        } else {
            continue;
        };
        let vat_rate = contract_line_vat_rate(item);
        net += line_net;
        vat += money::vat_amount(line_net, vat_rate);
    }
    if net <= Decimal::ZERO {
        return None;
    }
    Some((
        format_eur_decimal(net),
        format_eur_decimal(vat),
        format_eur_decimal(net + vat),
    ))
}

pub fn quantity_text_de(raw: &str) -> String {
    let trimmed = raw.trim();
    let plain = !trimmed.is_empty()
        && trimmed.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && trimmed.matches('.').count() <= 1;
    match plain.then(|| trimmed.parse::<Decimal>().ok()).flatten() {
        Some(value) => order_document_texts::format_quantity_de(value),
        None => trimmed.to_string(),
    }
}

pub fn translated_label(language: &str, key: &str) -> &'static str {
    match (language, key) {
        ("uk", "framework_contract_title") => "Рамковий договір для",
        ("uk", "visa_invitation_title") => "Лист-запрошення для візи для",
        ("uk", "contract_data_heading") => "Договірні реквізити",
        ("uk", "contract_terms_heading") => "Стандартні умови",
        ("uk", "contract_conditions_heading") => "Додаткові умови",
        ("uk", "quote_heading") => "Комерційний контекст",
        ("uk", "services_heading") => "Погоджені позиції",
        ("uk", "contract_number") => "Номер договору",
        ("uk", "contract_status") => "Статус договору",
        ("uk", "valid_from") => "Набрав чинності",
        ("uk", "signed_at") => "Підписано",
        ("uk", "quote_number") => "Кошторис",
        ("uk", "quote_valid_until") => "Діє до",
        ("uk", "total_net") => "Нетто",
        ("uk", "total_vat") => "ПДВ",
        ("uk", "total_gross") => "Брутто",
        ("uk", "service_quantity") => "Кількість",
        ("uk", "service_unit_price") => "Ціна за одиницю",
        ("uk", "service_total") => "Разом",
        ("uk", "no_services") => "Для вибраного контексту ще немає комерційних позицій.",
        ("ru", "no_services") => "Медицинские услуги ещё не добавлены.",
        ("de-ru", "no_services") => {
            "Noch keine medizinischen Leistungen / Медицинские услуги ещё не добавлены."
        }
        ("uk", "sticker_title") => "Пацієнтський стікер",
        ("uk", "sticker_dob") => "Дата народження",
        ("uk", "sticker_country") => "Країна",
        ("uk", "sticker_insurance") => "Страховик",
        ("uk", "sticker_generated") => "Згенеровано",
        ("uk", "medication_title") => "Зведений медикаментозний план для",
        ("uk", "medication_heading") => "Поточні медикаменти",
        ("uk", "medication_permanent") => "Постійні медикаменти",
        ("uk", "medication_temporary") => "Тимчасові медикаменти",
        ("uk", "medication_name") => "Препарат",
        ("uk", "ingredient") => "Діюча речовина",
        ("uk", "dose") => "Доза",
        ("uk", "schedule") => "Схема прийому",
        ("uk", "dosage_form") => "Форма",
        ("uk", "prescribed_by") => "Призначив",
        ("uk", "medication_reason") => "Показання",
        ("uk", "since") => "З",
        ("uk", "expiry_date") => "До",
        ("uk", "source_case") => "Джерело",
        ("uk", "medication_note") => "Примітка",
        ("uk", "medication_scope_active") => "Включено всі активні кейси пацієнта.",
        ("uk", "medication_scope_latest") => {
            "Активних кейсів не знайдено, використано останній кейс пацієнта."
        }
        ("uk", "medication_scope_patient") => "Джерело: медикаційний план пацієнта.",
        ("uk", "medication_source_patient") => "Карта пацієнта",
        ("uk", "document_title") => "План обстеження та лікування для",
        ("uk", "created_on") => "Дата створення",
        ("uk", "patient_id") => "ID пацієнта",
        ("uk", "birth_date") => "Дата народження",
        ("uk", "order_number") => "Замовлення",
        ("uk", "nationality") => "Громадянство",
        ("uk", "citizenship") => "Громадянство",
        ("uk", "residence_country") => "Країна проживання",
        ("uk", "appointment") => "Візит",
        ("uk", "intro_heading") => "Короткий вступ",
        ("uk", "program_heading") => "Програма по днях",
        ("uk", "notes_heading") => "Важливі вказівки",
        ("uk", "appointment_notes") => "Коментар до візиту",
        ("uk", "treatment_plan_note") => "Нотатка планування",
        ("uk", "generated_footer") => "Згенеровано",
        ("uk", "provider") => "Провайдер",
        ("uk", "doctor") => "Лікар",
        ("uk", "location") => "Місце",
        ("uk", "category") => "Категорія",
        ("uk", "no_items") => "Для вибраного контексту ще немає термінів.",
        ("uk", "no_medications") => "У вибраному контексті ще немає медикаментів.",
        ("uk", "draft_badge") => "Робочий документ",
        ("en", "framework_contract_title") => "Framework contract for",
        ("en", "visa_invitation_title") => "Visa invitation letter for",
        ("en", "contract_data_heading") => "Contract details",
        ("en", "contract_terms_heading") => "Standard clauses",
        ("en", "contract_conditions_heading") => "Additional conditions",
        ("en", "quote_heading") => "Commercial context",
        ("en", "services_heading") => "Agreed positions",
        ("en", "contract_number") => "Contract number",
        ("en", "contract_status") => "Contract status",
        ("en", "valid_from") => "In force since",
        ("en", "signed_at") => "Signed at",
        ("en", "quote_number") => "Quote",
        ("en", "quote_valid_until") => "Valid until",
        ("en", "total_net") => "Net",
        ("en", "total_vat") => "VAT",
        ("en", "total_gross") => "Gross",
        ("en", "service_quantity") => "Quantity",
        ("en", "service_unit_price") => "Unit price",
        ("en", "service_total") => "Total",
        ("en", "no_services") => {
            "No commercial line items are available for the selected context yet."
        }
        ("en", "sticker_title") => "Patient sticker",
        ("en", "sticker_dob") => "DOB",
        ("en", "sticker_country") => "Country",
        ("en", "sticker_insurance") => "Insurance",
        ("en", "sticker_generated") => "Generated",
        ("en", "medication_title") => "Medication summary for",
        ("en", "medication_heading") => "Current medication",
        ("en", "medication_permanent") => "Permanent medication",
        ("en", "medication_temporary") => "Temporary medication",
        ("en", "medication_name") => "Medication",
        ("en", "ingredient") => "Ingredient",
        ("en", "dose") => "Dose",
        ("en", "schedule") => "Schedule",
        ("en", "dosage_form") => "Form",
        ("en", "prescribed_by") => "Prescribed by",
        ("en", "medication_reason") => "Reason",
        ("en", "since") => "Since",
        ("en", "expiry_date") => "Until",
        ("en", "source_case") => "Source",
        ("en", "medication_note") => "Note",
        ("en", "medication_scope_active") => "Includes all active patient cases.",
        ("en", "medication_scope_latest") => {
            "No active case was found, so the latest patient case was used."
        }
        ("en", "medication_scope_patient") => "Source: the patient's medication plan.",
        ("en", "medication_source_patient") => "Patient record",
        ("en", "document_title") => "Treatment plan for",
        ("en", "created_on") => "Created on",
        ("en", "patient_id") => "Patient ID",
        ("en", "birth_date") => "Date of birth",
        ("en", "order_number") => "Order",
        ("en", "nationality") => "Nationality",
        ("en", "citizenship") => "Citizenship",
        ("en", "residence_country") => "Country of residence",
        ("en", "appointment") => "Appointment",
        ("en", "intro_heading") => "Introduction",
        ("en", "program_heading") => "Schedule by day",
        ("en", "notes_heading") => "Important notes",
        ("en", "appointment_notes") => "Visit note",
        ("en", "treatment_plan_note") => "Planning note",
        ("en", "generated_footer") => "Generated",
        ("en", "provider") => "Provider",
        ("en", "doctor") => "Doctor",
        ("en", "location") => "Location",
        ("en", "category") => "Category",
        ("en", "no_items") => "No appointments are available for the selected context yet.",
        ("en", "no_medications") => "No medication is available for the selected context yet.",
        ("en", "draft_badge") => "Working document",
        (_, "framework_contract_title") => "Rahmenvertrag für",
        (_, "visa_invitation_title") => "Einladungsschreiben (Visum) für",
        (_, "contract_data_heading") => "Vertragsdaten",
        (_, "contract_terms_heading") => "Standardklauseln",
        (_, "contract_conditions_heading") => "Zusätzliche Bedingungen",
        (_, "quote_heading") => "Kaufmännischer Kontext",
        (_, "services_heading") => "Vereinbarte Positionen",
        (_, "contract_number") => "Vertragsnummer",
        (_, "contract_status") => "Vertragsstatus",
        (_, "valid_from") => "In Kraft seit",
        (_, "signed_at") => "Unterzeichnet am",
        (_, "quote_number") => "Kostenvoranschlag",
        (_, "quote_valid_until") => "Gültig bis",
        (_, "total_net") => "Netto",
        (_, "total_vat") => "MwSt.",
        (_, "total_gross") => "Brutto",
        (_, "service_quantity") => "Menge",
        (_, "service_unit_price") => "Einzelpreis",
        (_, "service_total") => "Gesamt",
        (_, "no_services") => {
            "Für den gewählten Kontext liegen noch keine kaufmännischen Positionen vor."
        }
        (_, "sticker_title") => "Patientenaufkleber",
        (_, "sticker_dob") => "Geburtsdatum",
        (_, "sticker_country") => "Land",
        (_, "sticker_insurance") => "Versicherer",
        (_, "sticker_generated") => "Erstellt",
        (_, "medication_title") => "Medikamentenübersicht für",
        (_, "medication_heading") => "Aktuelle Medikation",
        (_, "medication_permanent") => "Dauermedikation",
        (_, "medication_temporary") => "Temporäre Medikation",
        (_, "medication_name") => "Medikament",
        (_, "ingredient") => "ACT-Bedeutung",
        (_, "dose") => "Dosis",
        (_, "schedule") => "Einnahmeschema",
        (_, "dosage_form") => "Darreichungsform",
        (_, "prescribed_by") => "Verordnet von",
        (_, "medication_reason") => "Indikation",
        (_, "since") => "Seit",
        (_, "expiry_date") => "Bis",
        (_, "source_case") => "Quelle",
        (_, "medication_note") => "Anmerkung",
        (_, "medication_scope_active") => {
            "Alle aktiven Patientencases sind in dieser Zusammenfassung enthalten."
        }
        (_, "medication_scope_latest") => {
            "Kein aktives Case gefunden, daher wurde das zuletzt erfasste Patientencase verwendet."
        }
        (_, "medication_scope_patient") => "Quelle: Medikationsplan der Patientenakte.",
        (_, "medication_source_patient") => "Patientenakte",
        (_, "document_title") => "Behandlungsplan für",
        (_, "created_on") => "Datum",
        (_, "patient_id") => "Patienten-ID",
        (_, "birth_date") => "Geburtsdatum",
        (_, "order_number") => "Auftrag",
        (_, "nationality") => "Nationalität",
        (_, "citizenship") => "Staatsangehörigkeit",
        (_, "residence_country") => "Wohnsitzland",
        (_, "appointment") => "Termin",
        (_, "intro_heading") => "Einleitung",
        (_, "program_heading") => "Programm nach Tagen",
        (_, "notes_heading") => "Wichtige Hinweise",
        (_, "appointment_notes") => "Terminnotiz",
        (_, "treatment_plan_note") => "Planungsnotiz",
        (_, "generated_footer") => "Erstellt",
        (_, "provider") => "Leistungserbringer",
        (_, "doctor") => "Arzt",
        (_, "location") => "Ort",
        (_, "category") => "Kategorie",
        (_, "no_items") => "Für den gewählten Kontext liegen noch keine Termine vor.",
        (_, "no_medications") => "Für den gewählten Kontext liegt noch keine Medikation vor.",
        _ => "Arbeitsdokument",
    }
}

pub fn humanize_contract_condition_key(key: &str) -> String {
    key.split('_')
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut value = first.to_uppercase().collect::<String>();
                    value.push_str(chars.as_str());
                    value
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_contract_conditions(value: &Value) -> Vec<(String, String)> {
    let Some(object) = value.as_object() else {
        return Vec::new();
    };

    object
        .iter()
        .filter_map(|(key, value)| {
            let rendered = match value {
                Value::Null => None,
                Value::Bool(value) => Some(value.to_string()),
                Value::Number(value) => Some(value.to_string()),
                Value::String(value) => Some(value.trim().to_string()),
                Value::Array(items) => {
                    let joined = items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::trim))
                        .filter(|item| !item.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if joined.is_empty() {
                        None
                    } else {
                        Some(joined)
                    }
                }
                Value::Object(_) => Some(value.to_string()),
            }?;

            if rendered.is_empty() {
                None
            } else {
                Some((humanize_contract_condition_key(key), rendered))
            }
        })
        .collect()
}

pub fn parse_quote_line_items(value: &Value) -> Vec<GeneratedContractLineItem> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let mut item = item.clone();
            order_document_texts::germanize_legacy_catalog_line(&mut item);
            let object = item.as_object()?;
            let description = object
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            if description.is_empty() {
                return None;
            }
            Some(GeneratedContractLineItem {
                description_items: object
                    .get("description_items")
                    .and_then(|value| serde_json::from_value(value.clone()).ok()),
                localized_sections: Vec::new(),
                description,
                quantity: quantity_text_de(
                    object
                        .get("quantity")
                        .and_then(Value::as_str)
                        .unwrap_or("1"),
                ),
                unit_price: match (
                    money::json_discount_percent(&item),
                    object
                        .get("unit_price")
                        .and_then(Value::as_str)
                        .and_then(parse_eur_decimal),
                ) {
                    (discount, Some(price)) if discount > Decimal::ZERO => {
                        order_document_texts::discounted_line_price_label_de(
                            price,
                            "EUR",
                            "",
                            discount,
                            object
                                .get("quantity")
                                .and_then(Value::as_str)
                                .and_then(|text| text.trim().parse::<Decimal>().ok()),
                        )
                    }
                    _ => object
                        .get("unit_price")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                },
                line_gross: object
                    .get("line_net")
                    .or_else(|| object.get("line_gross"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                vat_rate: object
                    .get("vat_rate")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                is_cost_passthrough: money::json_line_pass_through(&object),
                notes: object
                    .get("notes")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                tax_profile_id: object
                    .get("tax_profile_id")
                    .and_then(Value::as_str)
                    .and_then(|id| Uuid::parse_str(id).ok()),
                vat_category: object
                    .get("vat_category")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                exemption_reason: None,
            })
        })
        .collect()
}

pub fn treatment_plan_visit_kind(language: &str, category: Option<&str>) -> Option<&'static str> {
    let category = category?.trim().to_ascii_lowercase();
    let kind = match (category.as_str(), language) {
        ("consultation", "ru") => "Консультация",
        ("consultation", "uk") => "Консультація",
        ("consultation", "en") => "Consultation",
        ("consultation", _) => "Beratung",
        ("examination", "ru") => "Обследование",
        ("examination", "uk") => "Обстеження",
        ("examination", "en") => "Examination",
        ("examination", _) => "Untersuchung",
        ("screening", "ru") => "Профилактическое обследование",
        ("screening", "uk") => "Профілактичне обстеження",
        ("screening", "en") => "Check-up",
        ("screening", _) => "Vorsorgeuntersuchung",
        ("diagnostics" | "imaging", "ru") => "Диагностика",
        ("diagnostics" | "imaging", "uk") => "Діагностика",
        ("diagnostics" | "imaging", "en") => "Diagnostics",
        ("diagnostics" | "imaging", _) => "Diagnostik",
        ("treatment", "ru") => "Лечение",
        ("treatment", "uk") => "Лікування",
        ("treatment", "en") => "Treatment",
        ("treatment", _) => "Behandlung",
        ("surgery", "ru") => "Операция",
        ("surgery", "uk") => "Операція",
        ("surgery", "en") => "Surgery",
        ("surgery", _) => "Operation",
        ("followup" | "follow_up", "ru") => "Контрольный осмотр",
        ("followup" | "follow_up", "uk") => "Контрольний огляд",
        ("followup" | "follow_up", "en") => "Follow-up visit",
        ("followup" | "follow_up", _) => "Kontrolluntersuchung",
        _ => return None,
    };
    Some(kind)
}

pub fn treatment_plan_default_visit_kind(language: &str) -> &'static str {
    match language {
        "ru" => "Обследование и консультация",
        "uk" => "Обстеження та консультація",
        "en" => "Examination and consultation",
        _ => "Untersuchung und Beratung",
    }
}

pub fn treatment_plan_neutral_visit(language: &str) -> &'static str {
    match language {
        "ru" => "Приём у врача",
        "uk" => "Прийом у лікаря",
        "en" => "Medical appointment",
        _ => "Ärztlicher Termin",
    }
}

pub fn treatment_plan_concierge_line(language: &str, service_kind: &str) -> &'static str {
    match (service_kind, language) {
        ("transfer", "ru") => "Трансфер",
        ("transfer", "uk") => "Трансфер",
        ("transfer", _) => "Transfer",
        ("vip_terminal", "ru") => "VIP-сервис в аэропорту",
        ("vip_terminal", "uk") => "VIP-сервіс в аеропорту",
        ("vip_terminal", "en") => "VIP airport service",
        ("vip_terminal", _) => "VIP-Service am Flughafen",
        (_, "ru") => "Встреча",
        (_, "uk") => "Зустріч",
        (_, "en") => "Meeting",
        _ => "Treffen",
    }
}

pub const TREATMENT_PLAN_CONCIERGE_KINDS: [&str; 4] = [
    "transfer",
    "chauffeur",
    "vip_terminal",
    "translation_support",
];

pub fn treatment_plan_concierge_kind(service_kind: &str) -> Option<&'static str> {
    TREATMENT_PLAN_CONCIERGE_KINDS
        .iter()
        .copied()
        .find(|kind| *kind == service_kind)
}

pub fn treatment_plan_title_is_printable(title: &str, private_names: &[String]) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return false;
    }
    let lowered = title.to_lowercase();
    const PERSON_PREFIXES: [&str; 12] = [
        "herr ",
        "frau ",
        "dr.",
        "dr ",
        "prof.",
        "prof ",
        "mr ",
        "mr.",
        "mrs ",
        "ms ",
        "г-н",
        "доктор",
    ];
    if PERSON_PREFIXES
        .iter()
        .any(|prefix| lowered.starts_with(prefix))
    {
        return false;
    }
    let words: Vec<&str> = lowered
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    !private_names.iter().any(|name| {
        let name = name.trim().to_lowercase();
        if name.chars().count() < 3 {
            return false;
        }
        if name.contains(' ') || name.contains('-') {
            lowered.contains(&name)
        } else {
            words.contains(&name.as_str())
        }
    })
}

pub fn treatment_plan_line_uses_title(item: &GeneratedAppointmentLine) -> bool {
    if item
        .patient_plan_text
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
    {
        return false;
    }
    match item.kind {
        TreatmentPlanLineKind::ConciergeService(_) => false,
        TreatmentPlanLineKind::OtherAppointment => {
            treatment_plan_title_is_printable(&item.title, &item.private_names)
        }
        TreatmentPlanLineKind::MedicalVisit => {
            let has_specialization = item
                .specialization
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty());
            !has_specialization
                && treatment_plan_title_is_printable(&item.title, &item.private_names)
        }
    }
}

pub fn treatment_plan_line_text(item: &GeneratedAppointmentLine, language: &str) -> String {
    if let Some(text) = item
        .patient_plan_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return text.to_string();
    }
    match item.kind {
        TreatmentPlanLineKind::ConciergeService(service_kind) => {
            treatment_plan_concierge_line(language, service_kind).to_string()
        }
        TreatmentPlanLineKind::OtherAppointment
            if treatment_plan_title_is_printable(&item.title, &item.private_names) =>
        {
            item.title.trim().to_string()
        }
        TreatmentPlanLineKind::OtherAppointment => {
            treatment_plan_concierge_line(language, "meeting").to_string()
        }
        TreatmentPlanLineKind::MedicalVisit => {
            let specialization = item
                .specialization
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let kind = treatment_plan_visit_kind(language, item.category.as_deref());
            match (kind, specialization) {
                (Some(kind), Some(specialization)) => format!("{kind} – {specialization}"),
                (None, Some(specialization)) => format!(
                    "{} – {specialization}",
                    treatment_plan_default_visit_kind(language)
                ),
                _ if treatment_plan_title_is_printable(&item.title, &item.private_names) => {
                    item.title.trim().to_string()
                }
                (Some(kind), None) => kind.to_string(),
                (None, None) => treatment_plan_neutral_visit(language).to_string(),
            }
        }
    }
}

pub fn short_weekday(language: &str, weekday: Weekday) -> &'static str {
    match (language, weekday) {
        ("ru", Weekday::Mon) => "Пн.",
        ("ru", Weekday::Tue) => "Вт.",
        ("ru", Weekday::Wed) => "Ср.",
        ("ru", Weekday::Thu) => "Чт.",
        ("ru", Weekday::Fri) => "Пт.",
        ("ru", Weekday::Sat) => "Сб.",
        ("ru", Weekday::Sun) => "Вс.",
        ("uk", Weekday::Mon) => "Пн.",
        ("uk", Weekday::Tue) => "Вт.",
        ("uk", Weekday::Wed) => "Ср.",
        ("uk", Weekday::Thu) => "Чт.",
        ("uk", Weekday::Fri) => "Пт.",
        ("uk", Weekday::Sat) => "Сб.",
        ("uk", Weekday::Sun) => "Нд.",
        ("en", Weekday::Mon) => "Mon.",
        ("en", Weekday::Tue) => "Tue.",
        ("en", Weekday::Wed) => "Wed.",
        ("en", Weekday::Thu) => "Thu.",
        ("en", Weekday::Fri) => "Fri.",
        ("en", Weekday::Sat) => "Sat.",
        ("en", Weekday::Sun) => "Sun.",
        (_, Weekday::Mon) => "Mo.",
        (_, Weekday::Tue) => "Di.",
        (_, Weekday::Wed) => "Mi.",
        (_, Weekday::Thu) => "Do.",
        (_, Weekday::Fri) => "Fr.",
        (_, Weekday::Sat) => "Sa.",
        (_, Weekday::Sun) => "So.",
    }
}

pub fn treatment_plan_day_heading(
    date: NaiveDate,
    language: &str,
    second_language: Option<&str>,
) -> String {
    let mut weekdays = vec![short_weekday("de", date.weekday())];
    for extra in [Some(language), second_language].into_iter().flatten() {
        let label = short_weekday(extra, date.weekday());
        if !weekdays.contains(&label) {
            weekdays.push(label);
        }
    }
    let weekdays = weekdays
        .iter()
        .enumerate()
        .map(|(index, label)| {
            if index + 1 < weekdays.len() {
                label.trim_end_matches('.')
            } else {
                *label
            }
        })
        .collect::<Vec<_>>()
        .join("./");
    format!("{weekdays}, {}", date.format("%d.%m.%Y"))
}

pub fn treatment_plan_day_notes(items: &[&GeneratedAppointmentLine]) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    for item in items {
        if let Some(note) = item
            .patient_preparation_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            && !notes.iter().any(|known| known == note)
        {
            notes.push(note.to_string());
        }
    }
    notes
}

pub fn treatment_plan_time(item: &GeneratedAppointmentLine) -> String {
    item.time_start
        .map(|value| value.format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn treatment_plan_until(
    item: &GeneratedAppointmentLine,
    second_language: Option<&str>,
) -> Option<String> {
    let end_date = item.end_date.filter(|end| *end > item.date)?;
    let word = match second_language {
        Some("ru" | "uk") => "bis/до",
        Some("en") => "bis/until",
        _ => "bis",
    };
    let day = end_date.format("%d.%m.%Y");
    Some(match item.time_end {
        Some(time) => format!("{word} {day} {}", time.format("%H:%M")),
        None => format!("{word} {day}"),
    })
}

pub fn treatment_plan_printed_line(
    item: &GeneratedAppointmentLine,
    context: &GeneratedTreatmentPlanContext,
) -> String {
    let line = treatment_plan_line_text(item, treatment_plan_line_language(context));
    match treatment_plan_until(item, context.weekday_second_language.as_deref()) {
        Some(until) => format!("{line} ({until})"),
        None => line,
    }
}

pub fn treatment_plan_second_language(
    document_language: &str,
    patient_languages: &[String],
) -> Option<String> {
    let languages = patient_languages
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .collect::<Vec<_>>();
    if languages.iter().any(|value| value == document_language) {
        return None;
    }
    languages
        .into_iter()
        .find(|value| matches!(value.as_str(), "ru" | "uk" | "en"))
}

pub fn treatment_plan_line_language(context: &GeneratedTreatmentPlanContext) -> &str {
    context
        .weekday_second_language
        .as_deref()
        .unwrap_or(&context.language)
}

pub fn treatment_plan_machine_translation_note(second_language: Option<&str>) -> &'static str {
    match second_language {
        Some("ru") => "Часть текста переведена автоматически.",
        Some("uk") => "Частину тексту перекладено автоматично.",
        Some("en") => "Part of the text was translated automatically.",
        Some("es") => "Parte del texto fue traducida automáticamente.",
        _ => "Ein Teil des Textes wurde maschinell übersetzt.",
    }
}

pub fn treatment_plan_title(second_language: Option<&str>) -> &'static str {
    match second_language {
        Some("ru") => "Untersuchungsplan / Программа медицинских обследований",
        Some("uk") => "Untersuchungsplan / Програма медичних обстежень",
        Some("en") => "Untersuchungsplan / Medical examination programme",
        Some("es") => "Untersuchungsplan / Plan de exámenes médicos",
        _ => "Untersuchungsplan",
    }
}

pub fn treatment_plan_label(key: &str, second_language: Option<&str>) -> String {
    let german = match key {
        "patient" => "Patient",
        "birth_date" => "Geb. am",
        "date" => "Datum",
        _ => "Wichtige Hinweise",
    };
    let second = match (key, second_language) {
        ("patient", Some("ru")) => "Пациент",
        ("patient", Some("uk")) => "Пацієнт",
        ("birth_date", Some("ru")) => "дата рождения",
        ("birth_date", Some("uk")) => "дата народження",
        ("birth_date", Some("en")) => "date of birth",
        ("date", Some("ru" | "uk")) => "дата",
        ("date", Some("en")) => "date",
        ("notes", Some("ru")) => "Важные указания",
        ("notes", Some("uk")) => "Важливі вказівки",
        ("notes", Some("en")) => "Important notes",
        _ => return german.to_string(),
    };
    format!("{german}/{second}")
}

pub fn localized_weekday(language: &str, weekday: Weekday) -> &'static str {
    match (language, weekday) {
        ("uk", Weekday::Mon) => "Понеділок",
        ("uk", Weekday::Tue) => "Вівторок",
        ("uk", Weekday::Wed) => "Середа",
        ("uk", Weekday::Thu) => "Четвер",
        ("uk", Weekday::Fri) => "П’ятниця",
        ("uk", Weekday::Sat) => "Субота",
        ("uk", Weekday::Sun) => "Неділя",
        ("en", Weekday::Mon) => "Monday",
        ("en", Weekday::Tue) => "Tuesday",
        ("en", Weekday::Wed) => "Wednesday",
        ("en", Weekday::Thu) => "Thursday",
        ("en", Weekday::Fri) => "Friday",
        ("en", Weekday::Sat) => "Saturday",
        ("en", Weekday::Sun) => "Sunday",
        (_, Weekday::Mon) => "Montag",
        (_, Weekday::Tue) => "Dienstag",
        (_, Weekday::Wed) => "Mittwoch",
        (_, Weekday::Thu) => "Donnerstag",
        (_, Weekday::Fri) => "Freitag",
        (_, Weekday::Sat) => "Samstag",
        (_, Weekday::Sun) => "Sonntag",
    }
}

pub fn format_localized_date(date: NaiveDate, language: &str) -> String {
    match language {
        "uk" | "en" => format!(
            "{}, {}",
            localized_weekday(language, date.weekday()),
            date.format("%d.%m.%Y")
        ),
        _ => format!(
            "{}, den {}",
            localized_weekday(language, date.weekday()),
            date.format("%d.%m.%Y")
        ),
    }
}

pub fn format_medication_dose(item: &GeneratedMedicationLine) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(dose) = item
        .dose
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(dose.to_string());
    }
    if let Some(unit) = item
        .dose_unit
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(unit.to_string());
    }
    if let Some(extra_unit) = item
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(extra_unit.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

pub fn normalized_medication_type(value: &str) -> &str {
    match value {
        "temporary" => "temporary",
        _ => "permanent",
    }
}

pub fn medication_type_rank(value: &str) -> i32 {
    match normalized_medication_type(value) {
        "permanent" => 0,
        _ => 1,
    }
}

pub fn medication_heading(language: &str, medication_type: &str) -> &'static str {
    match normalized_medication_type(medication_type) {
        "temporary" => translated_label(language, "medication_temporary"),
        _ => translated_label(language, "medication_permanent"),
    }
}

pub fn grouped_treatment_plan_appointments(
    context: &GeneratedTreatmentPlanContext,
) -> BTreeMap<NaiveDate, Vec<&GeneratedAppointmentLine>> {
    let mut appointments_by_day: BTreeMap<NaiveDate, Vec<&GeneratedAppointmentLine>> =
        BTreeMap::new();
    for appointment in &context.appointments {
        appointments_by_day
            .entry(appointment.date)
            .or_default()
            .push(appointment);
    }
    appointments_by_day
}

pub fn gwg_address_line(
    address_supplement: Option<&str>,
    street: Option<&str>,
    zip: Option<&str>,
    city: Option<&str>,
    country: Option<&str>,
) -> String {
    [
        address_supplement.map(str::to_string),
        street.map(str::to_string),
        Some(
            [zip, city]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" "),
        )
        .filter(|value| !value.trim().is_empty()),
        country.map(german_document_country),
    ]
    .into_iter()
    .flatten()
    .map(|part| part.trim().to_string())
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(", ")
}

pub fn gwg_identity_copy_valid(
    on_file: bool,
    valid_until: Option<NaiveDate>,
    today: NaiveDate,
) -> bool {
    on_file && valid_until.is_some_and(|valid_until| valid_until >= today)
}

pub fn parse_payer_identity_notes(notes: &str) -> PaperIdentityNotes {
    let mut parsed = PaperIdentityNotes::default();
    for (index, part) in notes.split(", ").map(str::trim).enumerate() {
        if let Some(country) = part.strip_prefix("Ausstellungsstaat ") {
            let country = country.trim();
            if country.len() == 2 && country.chars().all(|c| c.is_ascii_alphabetic()) {
                parsed.country = Some(country.to_ascii_uppercase());
            }
        } else if let Some(day) = part.strip_prefix("gültig bis ") {
            parsed.valid_until = NaiveDate::parse_from_str(day.trim(), "%d.%m.%Y").ok();
        } else if index == 0 {
            let (kind, number) = match part.split_once(" Nr. ") {
                Some((kind, number)) => (kind.trim(), Some(number.trim())),
                None => (part, None),
            };
            let kind = match kind {
                "Reisepass" => Some("passport"),
                "Personalausweis" => Some("id_card"),
                "Aufenthaltstitel" => Some("residence_permit"),
                _ => None,
            };
            if kind.is_some() || part.starts_with("Ausweisdokument") {
                parsed.kind = kind.map(str::to_string);
                parsed.number = number
                    .filter(|number| !number.is_empty())
                    .map(str::to_string);
            }
        }
    }
    parsed
}

pub fn gwg_payer_paper_measures(signed_on: Option<NaiveDate>) -> String {
    match signed_on {
        Some(day) => format!(
            "Befragung der zahlenden Person: Selbstauskunft auf Papier, unterschrieben am {} (Angaben zur Herkunft der Mittel dort)",
            day.format("%d.%m.%Y")
        ),
        None => "Befragung der zahlenden Person: Selbstauskunft steht aus".to_string(),
    }
}

pub fn gwg_identity_document_line(document: GwgIdentityDocument<'_>) -> String {
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%d.%m.%Y").to_string());
    let issued = {
        let authority = document
            .authority
            .map(str::trim)
            .filter(|authority| !authority.is_empty());
        let country = document.country.map(german_document_country);
        let by = match (authority, country) {
            (Some(authority), Some(country)) => Some(format!("von {authority} ({country})")),
            (Some(authority), None) => Some(format!("von {authority}")),
            (None, Some(country)) => Some(format!("in {country}")),
            (None, None) => None,
        };
        let on = date(document.issued_on).map(|day| format!("am {day}"));
        let parts = [by, on].into_iter().flatten().collect::<Vec<_>>();
        (!parts.is_empty()).then(|| format!("ausgestellt {}", parts.join(" ")))
    };
    [
        document
            .kind
            .map(|kind| match kind {
                "passport" => "Reisepass",
                "id_card" => "Personalausweis",
                "residence_permit" => "Aufenthaltstitel",
                other => other,
            })
            .map(str::to_string),
        document
            .number
            .map(str::trim)
            .filter(|number| !number.is_empty())
            .map(|number| format!("Nr. {number}")),
        issued,
        date(document.valid_until).map(|day| format!("gültig bis {day}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

#[cfg(test)]
mod treatment_plan_line_tests {
    use super::{
        GeneratedAppointmentLine, TreatmentPlanLineKind, treatment_plan_day_heading,
        treatment_plan_day_notes, treatment_plan_line_text, treatment_plan_second_language,
        treatment_plan_title_is_printable, treatment_plan_until,
    };
    use chrono::{NaiveDate, NaiveTime};

    fn visit(title: &str) -> GeneratedAppointmentLine {
        GeneratedAppointmentLine {
            date: NaiveDate::from_ymd_opt(2026, 4, 20).unwrap(),
            time_start: NaiveTime::from_hms_opt(10, 0, 0),
            end_date: None,
            time_end: None,
            kind: TreatmentPlanLineKind::MedicalVisit,
            title: title.to_string(),
            category: None,
            specialization: None,
            patient_plan_text: None,
            patient_preparation_note: None,
            private_names: vec![
                "Herr Ulrich Hölzenbein".to_string(),
                "Hölzenbein".to_string(),
                "Klinik am See".to_string(),
            ],
        }
    }

    #[test]
    fn a_visit_over_several_days_says_until_when_it_lasts() {
        let mut item = visit("Operation");
        assert_eq!(treatment_plan_until(&item, Some("ru")), None);
        item.end_date = Some(item.date);
        assert_eq!(treatment_plan_until(&item, Some("ru")), None);

        item.time_start = NaiveTime::from_hms_opt(20, 0, 0);
        item.end_date = NaiveDate::from_ymd_opt(2026, 4, 21);
        item.time_end = NaiveTime::from_hms_opt(10, 0, 0);
        assert_eq!(
            treatment_plan_until(&item, Some("ru")).as_deref(),
            Some("bis/до 21.04.2026 10:00")
        );
        assert_eq!(
            treatment_plan_until(&item, Some("uk")).as_deref(),
            Some("bis/до 21.04.2026 10:00")
        );
        assert_eq!(
            treatment_plan_until(&item, Some("en")).as_deref(),
            Some("bis/until 21.04.2026 10:00")
        );
        assert_eq!(
            treatment_plan_until(&item, None).as_deref(),
            Some("bis 21.04.2026 10:00")
        );
        item.time_start = None;
        item.time_end = None;
        assert_eq!(
            treatment_plan_until(&item, None).as_deref(),
            Some("bis 21.04.2026")
        );
    }

    #[test]
    fn a_title_naming_the_doctor_or_the_clinic_is_never_printed() {
        let names = visit("").private_names;
        assert!(!treatment_plan_title_is_printable(
            "Herr Ulrich Hölzenbein",
            &names
        ));
        assert!(!treatment_plan_title_is_printable(
            "Termin Hölzenbein",
            &names
        ));
        assert!(!treatment_plan_title_is_printable("Dr. Muster", &names));
        assert!(!treatment_plan_title_is_printable(
            "Vorgespräch Klinik am See",
            &names
        ));
        assert!(!treatment_plan_title_is_printable("  ", &names));
        assert!(treatment_plan_title_is_printable("Belastungs-EKG", &names));
    }

    #[test]
    fn a_medical_visit_is_named_by_its_specialization_never_by_the_doctor() {
        let mut item = visit("Herr Ulrich Hölzenbein");
        item.specialization = Some("Kardiologie".to_string());
        assert_eq!(
            treatment_plan_line_text(&item, "de"),
            "Untersuchung und Beratung – Kardiologie"
        );
        item.category = Some("consultation".to_string());
        assert_eq!(
            treatment_plan_line_text(&item, "de"),
            "Beratung – Kardiologie"
        );
        assert_eq!(
            treatment_plan_line_text(&item, "ru"),
            "Консультация – Kardiologie"
        );

        item.specialization = None;
        assert_eq!(treatment_plan_line_text(&item, "de"), "Beratung");
        item.category = None;
        assert_eq!(treatment_plan_line_text(&item, "de"), "Ärztlicher Termin");
        item.title = "Belastungs-EKG".to_string();
        assert_eq!(treatment_plan_line_text(&item, "de"), "Belastungs-EKG");

        item.patient_plan_text = Some("Предоперационное обследование кардиолога (ЭКГ)".to_string());
        assert_eq!(
            treatment_plan_line_text(&item, "de"),
            "Предоперационное обследование кардиолога (ЭКГ)"
        );
    }

    #[test]
    fn title_is_not_translated_when_overridden_by_patient_text_or_specialization() {
        let mut item = visit("Belastungs-EKG");
        assert!(super::treatment_plan_line_uses_title(&item));

        item.specialization = Some("Kardiologie".to_string());
        assert!(!super::treatment_plan_line_uses_title(&item));

        item.specialization = None;
        item.patient_plan_text = Some("ЭКГ с нагрузкой".to_string());
        assert!(!super::treatment_plan_line_uses_title(&item));

        item.patient_plan_text = None;
        item.kind = TreatmentPlanLineKind::ConciergeService("transfer");
        assert!(!super::treatment_plan_line_uses_title(&item));

        item.kind = TreatmentPlanLineKind::OtherAppointment;
        assert!(super::treatment_plan_line_uses_title(&item));
    }

    #[test]
    fn concierge_services_and_other_appointments_name_no_person() {
        let mut item = visit("");
        item.kind = TreatmentPlanLineKind::ConciergeService("chauffeur");
        assert_eq!(treatment_plan_line_text(&item, "ru"), "Встреча");
        assert_eq!(treatment_plan_line_text(&item, "de"), "Treffen");
        item.kind = TreatmentPlanLineKind::ConciergeService("transfer");
        assert_eq!(treatment_plan_line_text(&item, "de"), "Transfer");
        item.kind = TreatmentPlanLineKind::OtherAppointment;
        item.title = "Reisebriefing".to_string();
        assert_eq!(treatment_plan_line_text(&item, "de"), "Reisebriefing");
        item.title = "Herr Ulrich Hölzenbein".to_string();
        assert_eq!(treatment_plan_line_text(&item, "de"), "Treffen");
    }

    #[test]
    fn the_day_heading_names_the_weekday_in_german_and_in_the_patients_language() {
        let monday = NaiveDate::from_ymd_opt(2026, 4, 20).unwrap();
        assert_eq!(
            treatment_plan_day_heading(monday, "de", None),
            "Mo., 20.04.2026"
        );
        assert_eq!(
            treatment_plan_day_heading(monday, "de", Some("ru")),
            "Mo./Пн., 20.04.2026"
        );
        assert_eq!(
            treatment_plan_day_heading(monday, "ru", None),
            "Mo./Пн., 20.04.2026"
        );
        assert_eq!(
            treatment_plan_second_language("de", &["uk".to_string(), "en".to_string()]),
            Some("uk".to_string())
        );
        assert_eq!(
            treatment_plan_second_language("de", &["ar".to_string(), "en".to_string()]),
            Some("en".to_string())
        );
        assert_eq!(
            treatment_plan_second_language("de", &["de".to_string(), "en".to_string()]),
            None
        );
    }

    #[test]
    fn the_preparation_notes_of_a_day_are_printed_once() {
        let mut first = visit("");
        first.patient_preparation_note = Some("Пожалуйста, не завтракайте!".to_string());
        let mut second = visit("");
        second.patient_preparation_note = Some(" Пожалуйста, не завтракайте! ".to_string());
        let third = visit("");
        assert_eq!(
            treatment_plan_day_notes(&[&first, &second, &third]),
            vec!["Пожалуйста, не завтракайте!".to_string()]
        );
    }
}
