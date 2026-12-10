//! A printable clinical summary of saved patient records. Formatting only:
//! no generated diagnoses, medication changes, or implied physician signature.
use crate::pdf_text::{
    add_unicode_pdf_fonts, pdf_text_save_options, unicode_pdf_font_face, unicode_show_text_op,
};
use printpdf::{
    Color, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage, Point, Pt, Rect, Rgb,
    WindingOrder,
};
use serde_json::Value;

use super::medication_labels::{dosage_form_label, route_label};
use super::patient_pdf_brand::{PatientPdfBrand, append_company_chrome, append_company_footer};
use super::specialization_labels::SpecializationLabels;

const LEFT: f32 = 25.0;
const RIGHT: f32 = 185.0;
const WIDTH: f32 = RIGHT - LEFT;
const CONTINUATION_TOP: f32 = 277.0;
const BOTTOM: f32 = 34.0;

pub struct ClinicalReportContext {
    pub russian: bool,
    pub data: Value,
    pub printed_on: String,
    pub printed_by: String,
    pub brand: PatientPdfBrand,
    /// Stable section keys selected in the download dialog. `None` means all sections.
    pub included_sections: Option<Vec<String>>,
    /// Catalogue names for a doctor's stored specialisation key.
    pub specialization_labels: SpecializationLabels,
}

impl ClinicalReportContext {
    fn tx<'a>(&self, ru: &'a str, de: &'a str) -> &'a str {
        if self.russian { ru } else { de }
    }

    fn includes(&self, key: &str) -> bool {
        self.included_sections
            .as_ref()
            .is_none_or(|sections| sections.iter().any(|section| section == key))
    }
}

#[derive(Default)]
struct Entry {
    title: String,
    lines: Vec<String>,
    source: Vec<String>,
    indent: f32,
    critical: bool,
}
struct Section {
    title: String,
    entries: Vec<Entry>,
}

fn value(row: &Value, key: &str) -> String {
    match &row[key] {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Array(values) => values
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
        _ => String::new(),
    }
}
fn records<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn clean_note(text: &str) -> String {
    text.lines()
        .filter(|line| {
            let line = line.trim();
            !(line.starts_with("[clinical-import:") && line.ends_with(']'))
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}
/// The labels the anamnesis form pre-fills its blocks with
/// (`NARRATIVE_FIELD_TEMPLATES` in `anamnese-section.tsx`).
const ANAMNESIS_TEMPLATE_LABELS: &[&str] = &[
    "Vorerkrankungen",
    "Risikofaktoren",
    "Appetit",
    "Trinkmenge",
    "Wasserlassen",
    "Stuhlgang",
    "Schlaf",
    "Familienstand",
    "Kinder",
    "Wohnsituation",
    "Bildung",
    "Beruf",
];

fn is_template_label(line: &str) -> bool {
    line.trim().strip_suffix(':').is_some_and(|label| {
        ANAMNESIS_TEMPLATE_LABELS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(label.trim()))
    })
}

/// An anamnesis block without the template labels nobody filled in. A label
/// counts as filled when text follows it on its line or on the lines below
/// (before the next template label). A block of unfilled labels only becomes
/// empty and is left out of the summary (QA B-04, 2026-10-11).
pub(crate) fn without_unfilled_template_labels(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut kept: Vec<&str> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if is_template_label(line) {
            let next = lines[index + 1..]
                .iter()
                .copied()
                .find(|candidate| !candidate.trim().is_empty());
            if next.is_none_or(is_template_label) {
                continue;
            }
        }
        if line.trim().is_empty() && kept.last().is_none_or(|last| last.trim().is_empty()) {
            continue;
        }
        kept.push(line);
    }
    kept.join("\n").trim().to_owned()
}

/// The checklist answers of a specialty anamnesis ("CVRF: ja", "- art.
/// Hypertonie: nein (seit 2019)") are stored in German; a Russian summary
/// prints "да"/"нет". Mirrors `localizeChecklistAnswerText` of the card.
pub(crate) fn localize_checklist_answers(text: &str, russian: bool) -> String {
    if !russian {
        return text.to_owned();
    }
    text.lines()
        .map(|line| {
            for (position, _) in line.match_indices(": ") {
                let rest = &line[position + 2..];
                for (answer, translated) in [("ja", "да"), ("nein", "нет")] {
                    let Some(tail) = rest.strip_prefix(answer) else {
                        continue;
                    };
                    let detail = tail.trim_end();
                    if detail.is_empty() || (detail.starts_with(" (") && detail.ends_with(')')) {
                        return format!("{}{translated}{tail}", &line[..position + 2]);
                    }
                }
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn date(raw: &str) -> String {
    chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map(|d| d.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|_| raw.to_owned())
}
fn recorded_time(row: &Value, key: &str, precision: &str) -> String {
    let raw = value(row, key);
    if value(row, precision) == "date" {
        return date(raw.split('T').next().unwrap_or(&raw));
    }
    chrono::DateTime::parse_from_rfc3339(&raw)
        .map(|d| {
            d.with_timezone(&chrono_tz::Europe::Berlin)
                .format("%d.%m.%Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| date(&raw))
}
fn code(context: &ClinicalReportContext, raw: &str) -> String {
    let (ru, de) = match raw {
        "main" => ("Основной диагноз", "Hauptdiagnose"),
        "secondary" => ("Сопутствующий диагноз", "Nebendiagnose"),
        "prozedur" => ("Процедура", "Prozedur"),
        "verdacht" => ("Подозрение", "Verdacht"),
        "bestaetigt" => ("Подтверждено", "Bestätigt"),
        "zustand_nach" => ("Состояние после", "Zustand nach"),
        "akut" => ("Острый", "Akut"),
        "chronisch" | "chronic" => ("Хронический", "Chronisch"),
        "rezidivierend" => ("Рецидивирующий", "Rezidivierend"),
        "active" | "aktiv" => ("Активно", "Aktiv"),
        "resolved" => ("Завершён", "Abgeklungen"),
        "inactive" => ("Неактивно", "Inaktiv"),
        "historical" => ("В анамнезе", "Anamnestisch"),
        "completed" | "erfolg" => ("Выполнено", "Abgeschlossen"),
        "declined" => ("Отклонено", "Abgelehnt"),
        "cancelled" => ("Отменено", "Abgebrochen"),
        "superseded" => ("Заменено", "Ersetzt"),
        "nicht_erfolgt" => ("Не выполнено", "Nicht erfolgt"),
        "unbekannt" | "unknown" => ("Неизвестно", "Unbekannt"),
        "pending" => ("Ожидается результат", "Befund ausstehend"),
        "planned" => ("Запланировано", "Geplant"),
        "allergie" => ("Аллергия", "Allergie"),
        "cave" => ("CAVE", "CAVE"),
        "mild" => ("Лёгкая", "Leicht"),
        "moderate" => ("Умеренная", "Mittel"),
        "severe" => ("Тяжёлая", "Schwer"),
        "low" => ("Низкий", "Niedrig"),
        "normal" => ("Норма", "Normal"),
        "high" => ("Высокий", "Hoch"),
        "critical" => ("Критический", "Kritisch"),
        "abnormal" => ("Отклонение", "Auffällig"),
        "left" => ("Слева", "Links"),
        "right" => ("Справа", "Rechts"),
        "bilateral" => ("С обеих сторон", "Beidseits"),
        "dauer" => ("Постоянный приём", "Dauermedikation"),
        "besondere" => ("В особое время", "Zu besonderen Zeiten"),
        "selbst" => ("Самостоятельный приём", "Selbstmedikation"),
        _ => return raw.to_owned(),
    };
    context.tx(ru, de).to_owned()
}
/// The severity of an allergy in the document language: the fixed choices of
/// the form (`mild`, `moderate`, `severe`, `life_threatening`) and the free
/// texts older entries carry in German or Russian ("leicht", "средняя" …), so
/// a German PDF never prints "Schweregrad: средняя" (QA 2026-10-12 B3-03).
/// Any other text is printed as entered.
fn allergy_category_label(context: &ClinicalReportContext, raw: &str) -> Option<&'static str> {
    let (ru, de) = match raw.trim().to_ascii_lowercase().as_str() {
        "medication" => ("Медикаменты", "Medikamente"),
        "plaster" => ("Пластырь", "Pflaster"),
        "contrast_media" => ("Контрастное вещество", "Kontrastmittel"),
        "iodine" => ("Йод", "Jod"),
        "latex" => ("Латекс", "Latex"),
        "other" => ("Другие", "Sonstige"),
        _ => return None,
    };
    Some(context.tx(ru, de))
}

fn allergy_severity(context: &ClinicalReportContext, raw: &str) -> String {
    let (ru, de) = match raw.trim().to_lowercase().as_str() {
        "mild" | "leicht" | "лёгкая" | "легкая" | "слабая" => {
            ("Лёгкая", "Leicht")
        }
        "moderate" | "mittel" | "mittelschwer" | "средняя" | "умеренная" => {
            ("Средняя", "Mittel")
        }
        "severe" | "schwer" | "тяжёлая" | "тяжелая" => ("Тяжёлая", "Schwer"),
        "life_threatening" | "lebensbedrohlich" | "жизнеугрожающая" | "угрожающая жизни" => {
            ("Жизнеугрожающая", "Lebensbedrohlich")
        }
        _ => return raw.trim().to_owned(),
    };
    context.tx(ru, de).to_owned()
}
fn field(lines: &mut Vec<String>, label: &str, raw: impl AsRef<str>) {
    let text = clean_note(raw.as_ref());
    if !text.is_empty() {
        lines.push(format!("{label}: {text}"));
    }
}
fn fields(
    context: &ClinicalReportContext,
    row: &Value,
    labels: &[(&str, &str, &str)],
) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, ru, de) in labels {
        field(&mut lines, context.tx(ru, de), value(row, key));
    }
    lines
}
/// German order: salutation, title, name («Herr Dr. Thomas Platzer»). The
/// salutation is usually stored at the start of the doctor's name, so a plain
/// title + name gave «Dr. Herr Thomas Platzer» (owner 2026-12-10).
fn doctor_name_with_title(title: &str, name: &str) -> String {
    fn salutation(token: &str) -> Option<&'static str> {
        ["Herr", "Frau"]
            .into_iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(token))
    }
    let mut found: Option<&'static str> = None;
    let mut parts: Vec<&str> = Vec::new();
    for token in title.split_whitespace() {
        match salutation(token) {
            Some(value) => found = found.or(Some(value)),
            None => parts.push(token),
        }
    }
    let mut name_tokens = name.split_whitespace().peekable();
    if let Some(value) = name_tokens.peek().and_then(|token| salutation(token)) {
        found = Some(value);
        name_tokens.next();
    }
    found
        .into_iter()
        .chain(parts)
        .chain(name_tokens)
        .collect::<Vec<_>>()
        .join(" ")
}
fn source(context: &ClinicalReportContext, row: &Value) -> Vec<String> {
    let mut result = Vec::new();
    let doctor = doctor_name_with_title(&value(row, "doctor_title"), &value(row, "doctor_name"));
    // The stored key («innere_medizin») printed raw (owner 2026-12-10).
    let specialty = context
        .specialization_labels
        .label(&value(row, "doctor_fachbereich"), context.tx("ru", "de"));
    let attribution = [doctor, specialty, value(row, "provider_name")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    field(
        &mut result,
        context.tx("Врач / учреждение", "Arzt / Einrichtung"),
        attribution,
    );
    let external = [
        value(row, "external_doctor"),
        value(row, "external_clinic"),
        value(row, "external_country"),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" | ");
    field(
        &mut result,
        context.tx("Внешний источник", "Externe Quelle"),
        external,
    );
    let mut document = value(row, "source_document_name");
    let page = value(row, "source_page");
    if !document.is_empty() && !page.is_empty() {
        document.push_str(&format!(" · {} {page}", context.tx("стр.", "S.")));
    }
    field(&mut result, context.tx("Документ", "Dokument"), document);
    field(
        &mut result,
        context.tx("Дата анамнеза", "Anamnesedatum"),
        recorded_time(row, "anamnese_at", ""),
    );
    result
}
fn section(
    context: &ClinicalReportContext,
    sections: &mut Vec<Section>,
    key: &str,
    ru: &str,
    de: &str,
    entries: Vec<Entry>,
) {
    if context.includes(key) && !entries.is_empty() {
        sections.push(Section {
            title: context.tx(ru, de).to_owned(),
            entries,
        });
    }
}

fn report_sections(context: &ClinicalReportContext) -> Vec<Section> {
    let data = &context.data;
    let mut sections = Vec::new();
    let mut warning_rows: Vec<&Value> = records(data, "warnings").iter().collect();
    warning_rows.sort_by_key(|row| {
        let kind = value(row, "kind");
        let category = value(row, "allergy_category");
        let cat_opt = (!category.is_empty()).then_some(category.as_str());
        (
            u8::from(kind != "allergie"),
            crate::routes::patients::allergy_category_sort_rank(cat_opt),
        )
    });
    let mut warnings: Vec<_> = warning_rows
        .into_iter()
        .map(|row| {
            let kind = value(row, "kind");
            let label = value(row, "label");
            let category = value(row, "allergy_category");
            let cat_opt = (!category.is_empty()).then_some(category.as_str());
            let is_critical = kind == "allergie"
                && crate::routes::patients::is_critical_allergy_category(cat_opt);
            let title =
                if kind == "allergie" && category == crate::routes::patients::NO_KNOWN_ALLERGIES {
                    format!(
                        "{}: {}",
                        code(context, &kind),
                        context.tx("аллергий нет", "keine bekannten Allergien"),
                    )
                } else if kind == "allergie" {
                    match allergy_category_label(context, &category) {
                        Some(cat_label) if is_critical => format!(
                            "! {} — {} ({cat_label}): {label}",
                            context.tx("ВАЖНО", "WICHTIG"),
                            code(context, &kind),
                        ),
                        Some(cat_label) => {
                            format!("{} ({cat_label}): {label}", code(context, &kind))
                        }
                        None => format!("{}: {label}", code(context, &kind)),
                    }
                } else {
                    format!("{}: {label}", code(context, &kind))
                };
            Entry {
                title,
                lines: {
                    let mut lines = fields(
                        context,
                        row,
                        &[
                            ("reaction", "Реакция", "Reaktion"),
                            ("note", "Примечание", "Hinweis"),
                        ],
                    );
                    field(
                        &mut lines,
                        context.tx("Тяжесть", "Schweregrad"),
                        allergy_severity(context, &value(row, "severity")),
                    );
                    lines
                },
                critical: is_critical,
                ..Entry::default()
            }
        })
        .collect();
    let legacy_warning = value(&data["patient"], "clinical_warnings");
    if !legacy_warning.is_empty()
        && !records(data, "warnings")
            .iter()
            .any(|row| value(row, "kind") == "allergie")
    {
        warnings.push(Entry {
            lines: vec![legacy_warning],
            ..Entry::default()
        });
    }
    if warnings.is_empty() {
        warnings.push(Entry {
            lines: vec![
                context
                    .tx(
                        "Сведения не указаны в карточке.",
                        "Keine Angaben in der Patientenakte.",
                    )
                    .into(),
            ],
            ..Entry::default()
        });
    }
    section(
        context,
        &mut sections,
        "warnings",
        "Аллергии и CAVE",
        "Allergien und CAVE",
        warnings,
    );

    let diagnoses = records(data, "diagnoses");
    section(
        context,
        &mut sections,
        "diagnoses",
        "Диагнозы",
        "Diagnosen",
        diagnoses
            .iter()
            .filter(|row| value(row, "kind") != "prozedur")
            .map(|row| {
                let mut lines = fields(
                    context,
                    row,
                    &[
                        ("icd_code", "ICD", "ICD"),
                        ("grade", "Степень / стадия", "Grad / Stadium"),
                        ("note", "Примечание", "Hinweis"),
                        ("red_flags", "Важные признаки", "Warnhinweise"),
                    ],
                );
                for (key, ru, de) in [
                    ("certainty", "Достоверность", "Diagnosesicherheit"),
                    ("laterality", "Сторона", "Seite"),
                ] {
                    if key == "certainty"
                        && matches!(value(row, key).as_str(), "zustand_nach" | "bestaetigt")
                    {
                        continue;
                    }
                    field(
                        &mut lines,
                        context.tx(ru, de),
                        code(context, &value(row, key)),
                    );
                }
                field(
                    &mut lines,
                    context.tx("Дата установления", "Diagnosedatum"),
                    date(&value(row, "diagnosed_on")),
                );
                Entry {
                    title: format!(
                        "{}{}",
                        if value(row, "certainty") == "zustand_nach" {
                            "Z.n. "
                        } else {
                            ""
                        },
                        value(row, "label")
                    ),
                    lines,
                    source: source(context, row),
                    indent: if value(row, "kind") == "secondary" {
                        6.0
                    } else {
                        0.0
                    },
                    critical: false,
                }
            })
            .collect(),
    );

    let mut procedures = diagnoses
        .iter()
        .filter(|row| value(row, "kind") == "prozedur")
        .map(|row| {
            let mut lines = fields(
                context,
                row,
                &[
                    ("ops_code", "OPS", "OPS"),
                    ("note", "Примечание", "Hinweis"),
                    ("red_flags", "Важные признаки", "Warnhinweise"),
                ],
            );
            field(
                &mut lines,
                context.tx("Статус", "Status"),
                code(context, &value(row, "status")),
            );
            field(
                &mut lines,
                context.tx("Дата", "Datum"),
                date(&value(row, "diagnosed_on")),
            );
            let parent = value(row, "parent_id");
            if !parent.is_empty()
                && let Some(parent_row) = diagnoses.iter().find(|item| value(item, "id") == parent)
            {
                field(
                    &mut lines,
                    context.tx("Связано с диагнозом", "Zugeordnet zu Diagnose"),
                    value(parent_row, "label"),
                );
            }
            Entry {
                title: value(row, "label"),
                lines,
                source: source(context, row),
                indent: 0.0,
                critical: false,
            }
        })
        .collect::<Vec<_>>();
    procedures.extend(records(data, "procedures").iter().map(|row| {
        let mut lines = fields(
            context,
            row,
            &[
                ("ops_code", "OPS", "OPS"),
                ("note", "Примечание", "Hinweis"),
            ],
        );
        field(
            &mut lines,
            context.tx("Дата", "Datum"),
            date(&value(row, "performed_on")),
        );
        Entry {
            title: value(row, "label"),
            lines,
            source: source(context, row),
            indent: 0.0,
            critical: false,
        }
    }));
    section(
        context,
        &mut sections,
        "procedures",
        "Процедуры",
        "Prozeduren",
        procedures,
    );

    let narrative = &data["narrative"];
    let mut history = Vec::new();
    for (key, ru, de) in [
        (
            "anamnese_aktuelle",
            "Актуальный анамнез",
            "Aktuelle Anamnese",
        ),
        (
            "anamnese_vorgeschichte",
            "Предшествующий анамнез",
            "Vorgeschichte",
        ),
        (
            "anamnese_vegetative",
            "Вегетативный анамнез",
            "Vegetative Anamnese",
        ),
        ("anamnese_sozial", "Социальный анамнез", "Sozialanamnese"),
        ("anamnese_familie", "Семейный анамнез", "Familienanamnese"),
        (
            "untersuchungsbefund",
            "Данные осмотра",
            "Untersuchungsbefund",
        ),
        ("red_flags", "Важные признаки", "Warnhinweise"),
    ] {
        let text = without_unfilled_template_labels(&clean_note(&value(narrative, key)));
        if !text.is_empty() {
            history.push(Entry {
                title: context.tx(ru, de).into(),
                lines: vec![text],
                ..Entry::default()
            });
        }
    }
    for row in records(narrative, "specializations") {
        let text =
            localize_checklist_answers(&clean_note(&value(row, "narrative_text")), context.russian);
        if !text.is_empty() {
            history.push(Entry {
                title: specialization_name(context, row),
                lines: vec![text],
                ..Entry::default()
            });
        }
    }
    // Every block belongs to the same anamnesis version: its source and
    // "Anamnesedatum" are printed once above the blocks instead of under
    // each one (QA B-04 found a block without it after a page break).
    let anamnesis_source = source(context, narrative);
    if !history.is_empty() && !anamnesis_source.is_empty() {
        history.insert(
            0,
            Entry {
                source: anamnesis_source,
                ..Entry::default()
            },
        );
    }
    section(
        context,
        &mut sections,
        "anamnesis",
        "Анамнез и осмотр",
        "Anamnese und Untersuchung",
        history,
    );

    section(
        context,
        &mut sections,
        "examinations",
        "Обследования и результаты",
        "Untersuchungen und Befunde",
        records(data, "examinations")
            .iter()
            .filter(|row| value(row, "status") == "final")
            .map(|row| {
                let mut lines = fields(
                    context,
                    row,
                    &[
                        ("result", "Результат", "Befund"),
                        ("note", "Примечание", "Hinweis"),
                        ("red_flags", "Важные признаки", "Warnhinweise"),
                    ],
                );
                field(
                    &mut lines,
                    context.tx("Дата", "Datum"),
                    date(&value(row, "performed_on")),
                );
                Entry {
                    title: value(row, "title"),
                    lines,
                    source: source(context, row),
                    indent: 0.0,
                    critical: false,
                }
            })
            .collect(),
    );

    let mut follow_up: Vec<_> = records(data, "verlauf")
        .iter()
        .map(|row| Entry {
            title: date(&value(row, "occurred_on")),
            lines: vec![clean_note(&value(row, "note"))],
            source: source(context, row),
            indent: 0.0,
            critical: false,
        })
        .collect();
    let legacy_follow_up = clean_note(&value(narrative, "verlauf"));
    if !legacy_follow_up.is_empty()
        && !follow_up
            .iter()
            .any(|entry| entry.lines.contains(&legacy_follow_up))
    {
        follow_up.push(Entry {
            lines: vec![legacy_follow_up],
            source: source(context, narrative),
            ..Entry::default()
        });
    }
    section(
        context,
        &mut sections,
        "follow_up",
        "Динамика и наблюдение",
        "Verlauf",
        follow_up,
    );

    let mut assessment = Vec::new();
    let text = clean_note(&value(narrative, "beurteilung"));
    if !text.is_empty() {
        assessment.push(Entry {
            lines: vec![text],
            source: source(context, narrative),
            ..Entry::default()
        });
    }
    for row in records(narrative, "specializations") {
        let text = clean_note(&value(row, "assessment_text"));
        if !text.is_empty() {
            assessment.push(Entry {
                title: specialization_name(context, row),
                lines: vec![text],
                source: source(context, narrative),
                indent: 0.0,
                critical: false,
            });
        }
    }
    // Without an assessment the section is left out like the other empty
    // sections (procedures, examinations, recommendations, vitals).
    section(
        context,
        &mut sections,
        "assessment",
        "Оценка и заключение врача",
        "Ärztliche Beurteilung",
        assessment,
    );

    section(
        context,
        &mut sections,
        "recommendations",
        "Рекомендации",
        "Empfehlungen",
        records(data, "recommendations")
            .iter()
            .filter(|row| {
                value(row, "lifecycle_status") != "erfolg" && value(row, "status") != "completed"
            })
            .map(|row| {
                let mut lines = fields(
                    context,
                    row,
                    &[
                        ("description", "Рекомендация", "Empfehlung"),
                        ("outcome_note", "Результат", "Ergebnis"),
                    ],
                );
                for (key, ru, de) in [
                    ("recommended_on", "Рекомендовано", "Empfohlen am"),
                    ("valid_from", "Действует с", "Gültig ab"),
                    ("valid_to", "Действует до", "Gültig bis"),
                    ("outcome_at", "Дата результата", "Ergebnisdatum"),
                ] {
                    field(&mut lines, context.tx(ru, de), date(&value(row, key)));
                }
                field(
                    &mut lines,
                    context.tx("Срок", "Termin"),
                    recorded_time(row, "due_at", ""),
                );
                Entry {
                    title: value(row, "title"),
                    lines,
                    source: source(context, row),
                    indent: 0.0,
                    critical: false,
                }
            })
            .collect(),
    );

    let mut medications = records(data, "medications")
        .iter()
        .map(|row| {
            let mut lines = fields(
                context,
                row,
                &[
                    // The owner renamed the field "ACT-Bedeutung" /
                    // "ACT-значение" everywhere (commit 0809211e,
                    // 2026-09-17); QA 2026-10-12 B3-04 restores it here.
                    ("wirkstoff", "ACT-значение", "ACT-Bedeutung"),
                    ("staerke", "Дозировка", "Stärke"),
                ],
            );
            field(
                &mut lines,
                context.tx("Форма", "Darreichungsform"),
                dosage_form_label(&value(row, "form"), context.russian),
            );
            field(
                &mut lines,
                context.tx("Способ применения", "Anwendung"),
                route_label(&value(row, "einnahmeform"), context.russian),
            );
            lines.extend(fields(
                context,
                row,
                &[
                    ("einheit", "Единица", "Einheit"),
                    ("hinweis", "Указания", "Hinweise"),
                    ("grund", "Показание", "Grund"),
                    ("sonstige_vermerke", "Примечание", "Weitere Hinweise"),
                ],
            ));
            let doses = [
                ("dose_morgens", "Утро", "Morgens"),
                ("dose_mittags", "День", "Mittags"),
                ("dose_abends", "Вечер", "Abends"),
                ("dose_nachts", "Ночь", "Zur Nacht"),
            ]
            .into_iter()
            .map(|(key, ru, de)| {
                let dose = value(row, key);
                format!(
                    "{}: {}",
                    context.tx(ru, de),
                    if dose.is_empty() { "-" } else { &dose }
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
            lines.insert(0, doses);
            for (key, ru, de) in [
                ("einnahme_von", "Приём с", "Einnahme ab"),
                ("einnahme_bis", "Приём до", "Einnahme bis"),
            ] {
                field(&mut lines, context.tx(ru, de), date(&value(row, key)));
            }
            field(
                &mut lines,
                context.tx("Категория", "Kategorie"),
                code(context, &value(row, "category")),
            );
            let name = value(row, "handelsname");
            Entry {
                title: if name.is_empty() {
                    value(row, "wirkstoff")
                } else {
                    name
                },
                lines,
                source: source(context, row),
                indent: 0.0,
                critical: false,
            }
        })
        .collect::<Vec<_>>();
    if medications.is_empty() {
        medications.push(Entry {
            lines: vec![
                context
                    .tx(
                        "Актуальные назначения не указаны.",
                        "Keine aktuellen Verordnungen hinterlegt.",
                    )
                    .into(),
            ],
            ..Entry::default()
        });
    }
    section(
        context,
        &mut sections,
        "medications",
        "Актуальная медикация",
        "Aktuelle Medikation",
        medications,
    );

    section(
        context,
        &mut sections,
        "vitals",
        "Последние витальные показатели",
        "Letzte Vitalparameter",
        records(data, "vitals")
            .iter()
            .map(|row| Entry {
                title: recorded_time(row, "measured_at", "measured_at_precision"),
                lines: fields(
                    context,
                    row,
                    &[
                        (
                            "bp_systolic",
                            "Систолическое АД, мм рт. ст.",
                            "Systolischer Blutdruck, mmHg",
                        ),
                        (
                            "bp_diastolic",
                            "Диастолическое АД, мм рт. ст.",
                            "Diastolischer Blutdruck, mmHg",
                        ),
                        ("heart_rate", "Пульс, /мин", "Puls, /min"),
                        ("temperature_c", "Температура, °C", "Temperatur, °C"),
                        ("oxygen_saturation", "SpO2, %", "SpO2, %"),
                        (
                            "respiratory_rate",
                            "Частота дыхания, /мин",
                            "Atemfrequenz, /min",
                        ),
                        ("weight_kg", "Масса, кг", "Gewicht, kg"),
                        ("height_cm", "Рост, см", "Größe, cm"),
                        ("bmi", "ИМТ, кг/м²", "BMI, kg/m²"),
                        ("notes", "Примечание", "Hinweis"),
                    ],
                ),
                source: source(context, row),
                indent: 0.0,
                critical: false,
            })
            .collect(),
    );

    let vaccination = value(&data["impfstatus"], "status_text");
    if !vaccination.is_empty() {
        section(
            context,
            &mut sections,
            "vaccination",
            "Прививочный статус",
            "Impfstatus",
            vec![Entry {
                lines: vec![vaccination],
                ..Entry::default()
            }],
        );
    }
    sections
}

fn specialization_name(context: &ClinicalReportContext, row: &Value) -> String {
    [
        if context.russian {
            "name_ru"
        } else {
            "name_de"
        },
        "name_de",
        "code",
    ]
    .iter()
    .map(|key| value(row, key))
    .find(|s| !s.is_empty())
    .unwrap_or_default()
}

fn color(r: f32, g: f32, b: f32) -> Color {
    Color::Rgb(Rgb::new(r, g, b, None))
}
struct Layout<'a> {
    context: &'a ClinicalReportContext,
    regular: PdfFontHandle,
    bold: PdfFontHandle,
    metrics: [ttf_parser::Face<'static>; 2],
    ops: Vec<Op>,
    pages: Vec<PdfPage>,
    y: f32,
    current_section: String,
}

impl Layout<'_> {
    fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let face = &self.metrics[usize::from(bold)];
        let units: f32 = text
            .chars()
            .map(|c| {
                face.glyph_index(c)
                    .and_then(|g| face.glyph_hor_advance(g))
                    .unwrap_or(face.units_per_em()) as f32
            })
            .sum();
        units / face.units_per_em() as f32 * size * 25.4 / 72.0
    }
    fn wrap(&self, text: &str, size: f32, width: f32, bold: bool) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.trim().lines() {
            let mut current = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if current.is_empty() {
                    word.to_owned()
                } else {
                    format!("{current} {word}")
                };
                if self.width(&candidate, size, bold) <= width {
                    current = candidate;
                    continue;
                }
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                for c in word.chars() {
                    let next = format!("{current}{c}");
                    if !current.is_empty() && self.width(&next, size, bold) > width {
                        lines.push(std::mem::take(&mut current));
                    }
                    current.push(c);
                }
            }
            lines.push(current);
        }
        lines
    }
    fn text_with_color(&mut self, x: f32, y: f32, text: &str, size: f32, bold: bool, col: Color) {
        if text.is_empty() {
            return;
        }
        self.ops.extend([
            Op::StartTextSection,
            Op::SetFont {
                font: if bold {
                    self.bold.clone()
                } else {
                    self.regular.clone()
                },
                size: Pt(size),
            },
            Op::SetTextCursor {
                pos: Point::new(Mm(x), Mm(y)),
            },
            Op::SetFillColor { col },
            unicode_show_text_op(text),
            Op::EndTextSection,
        ]);
    }
    fn text(&mut self, x: f32, y: f32, text: &str, size: f32, bold: bool, muted: bool) {
        let col = if muted {
            color(0.38, 0.39, 0.41)
        } else {
            color(0.08, 0.09, 0.10)
        };
        self.text_with_color(x, y, text, size, bold, col);
    }
    fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, col: Color) {
        self.ops.push(Op::SetFillColor { col });
        self.ops.push(Op::DrawPolygon {
            polygon: Rect {
                x: Mm(x).into(),
                y: Mm(y).into(),
                width: Mm(width).into(),
                height: Mm(height).into(),
                mode: Some(PaintMode::Fill),
                winding_order: Some(WindingOrder::NonZero),
            }
            .to_polygon(),
        });
    }
    fn header(&mut self) -> Result<(), &'static str> {
        append_company_chrome(
            &mut self.ops,
            &self.context.brand,
            &self.regular,
            LEFT,
            RIGHT,
            274.5,
            21.5,
            18.5,
        );
        let patient = &self.context.data["patient"];
        let identifier = value(patient, "patient_id");
        if !identifier.is_empty() {
            let reference = format!(
                "{}: {identifier}",
                self.context.tx("ID пациента", "Patienten-ID")
            );
            self.text(
                RIGHT - self.width(&reference, 8.5, false),
                278.0,
                &reference,
                8.5,
                false,
                false,
            );
        }
        let title = self
            .context
            .tx("Медицинская сводка", "Medizinische Zusammenfassung");
        self.text(
            (210.0 - self.width(title, 17.0, true)) / 2.0,
            258.5,
            title,
            17.0,
            true,
            false,
        );
        let name = format!(
            "{} {}",
            value(patient, "first_name"),
            value(patient, "last_name")
        )
        .trim()
        .to_owned();
        let birth = date(&value(patient, "birth_date"));
        let meta = format!(
            "{}: {}\n{}: {} | ID: {}\n{}: {} | {}: {}",
            self.context.tx("Пациент", "Patient"),
            if name.is_empty() { "-" } else { &name },
            self.context.tx("Дата рождения", "Geburtsdatum"),
            if birth.is_empty() { "-" } else { &birth },
            if identifier.is_empty() {
                "-"
            } else {
                &identifier
            },
            self.context.tx("Сформировано", "Stand"),
            self.context.printed_on,
            self.context.tx("Сформировал", "Erstellt von"),
            self.context.printed_by
        );
        let lines = self.wrap(&meta, 9.0, WIDTH - 8.0, false);
        if lines.len() > 12 {
            return Err("Clinical PDF patient header is too large");
        }
        let card_top = 249.5;
        let card_height = lines.len() as f32 * 4.3 + 7.0;
        self.rect(
            LEFT,
            card_top - card_height,
            WIDTH,
            card_height,
            color(0.975, 0.975, 0.978),
        );
        self.y = card_top - 5.0;
        for line in lines {
            self.text(LEFT + 4.0, self.y, &line, 9.0, false, false);
            self.y -= 4.3;
        }
        self.y -= 8.0;
        Ok(())
    }
    fn new_page(&mut self) -> Result<(), &'static str> {
        self.pages.push(PdfPage::new(
            Mm(210.0),
            Mm(297.0),
            std::mem::take(&mut self.ops),
        ));
        append_company_footer(
            &mut self.ops,
            &self.context.brand,
            &self.regular,
            LEFT,
            RIGHT,
            21.5,
            18.5,
        );
        self.y = CONTINUATION_TOP;
        if !self.current_section.is_empty() {
            let title = format!(
                "{} ({})",
                self.current_section,
                self.context.tx("продолжение", "Fortsetzung")
            );
            self.section_heading(&title);
        }
        Ok(())
    }
    fn ensure(&mut self, height: f32) -> Result<(), &'static str> {
        if self.y - height < BOTTOM {
            self.new_page()?;
        }
        Ok(())
    }
    fn section_heading(&mut self, title: &str) {
        self.rect(LEFT, self.y - 6.0, WIDTH, 8.0, color(0.97, 0.97, 0.97));
        self.rect(LEFT, self.y - 6.0, 0.8, 8.0, color(1.0, 0.43, 0.06));
        self.text(LEFT + 3.0, self.y - 3.0, title, 10.5, true, false);
        self.y -= 12.0;
    }
    fn indented_paragraph(
        &mut self,
        text: &str,
        size: f32,
        bold: bool,
        muted: bool,
        indent: f32,
    ) -> Result<(), &'static str> {
        for line in self.wrap(text, size, WIDTH - 6.0 - indent, bold) {
            self.ensure(5.0)?;
            self.text(LEFT + 3.0 + indent, self.y, &line, size, bold, muted);
            self.y -= if muted { 4.1 } else { 4.8 };
        }
        Ok(())
    }
    fn critical_title(&mut self, text: &str, indent: f32) -> Result<(), &'static str> {
        for line in self.wrap(text, 10.5, WIDTH - 6.0 - indent, true) {
            self.ensure(5.0)?;
            self.rect(
                LEFT + indent,
                self.y - 1.2,
                1.2,
                4.4,
                color(0.76, 0.14, 0.16),
            );
            self.text_with_color(
                LEFT + 3.0 + indent,
                self.y,
                &line,
                10.5,
                true,
                color(0.68, 0.10, 0.13),
            );
            self.y -= 4.8;
        }
        Ok(())
    }
    /// The height an entry needs on the current page before it starts: a
    /// short entry stays on one page with its source lines; a long one
    /// starts where its title and first lines still fit.
    fn entry_start_height(&self, entry: &Entry) -> f32 {
        let text_width = WIDTH - 6.0 - entry.indent;
        let title_height = if entry.title.is_empty() {
            0.0
        } else {
            self.wrap(&entry.title, 10.5, text_width, true).len() as f32 * 4.8
        };
        let body_height: f32 = entry
            .lines
            .iter()
            .map(|line| self.wrap(line, 10.0, text_width, false).len() as f32 * 4.8)
            .chain(
                entry
                    .source
                    .iter()
                    .map(|line| self.wrap(line, 8.3, text_width, false).len() as f32 * 4.1),
            )
            .sum();
        let entry_height = title_height + body_height + 1.0;
        if entry_height <= 60.0 {
            entry_height.max(14.0)
        } else {
            (title_height + 5.0).clamp(14.0, 50.0)
        }
    }
    fn section(&mut self, section: Section) -> Result<(), &'static str> {
        self.current_section.clear();
        // The heading stays with its first entry: it never ends a page alone
        // while its content starts on the next one as "(continued)" (QA
        // 2026-10-12 B2-03).
        let first_entry = section
            .entries
            .first()
            .map_or(0.0, |entry| self.entry_start_height(entry));
        self.ensure((12.0 + first_entry).max(30.0))?;
        self.current_section = section.title.clone();
        self.section_heading(&section.title);
        for entry in section.entries {
            let start_height = self.entry_start_height(&entry);
            self.ensure(start_height)?;
            if !entry.title.is_empty() {
                if entry.critical {
                    self.critical_title(&entry.title, entry.indent)?;
                } else {
                    self.indented_paragraph(&entry.title, 10.5, true, false, entry.indent)?;
                }
            }
            for line in entry.lines {
                self.indented_paragraph(&line, 10.0, false, false, entry.indent)?;
            }
            for line in entry.source {
                self.indented_paragraph(&line, 8.3, false, true, entry.indent)?;
            }
            self.y -= 3.0;
        }
        self.y -= 2.0;
        Ok(())
    }
    fn finish(mut self) -> Vec<PdfPage> {
        self.pages.push(PdfPage::new(
            Mm(210.0),
            Mm(297.0),
            std::mem::take(&mut self.ops),
        ));
        let count = self.pages.len();
        for index in 0..count {
            let page = format!(
                "{} {} / {count}",
                self.context.tx("Страница", "Seite"),
                index + 1
            );
            self.text(
                RIGHT - self.width(&page, 8.0, false),
                16.8,
                &page,
                8.0,
                false,
                true,
            );
            self.pages[index].ops.append(&mut self.ops);
        }
        self.pages
    }
}

pub fn build_clinical_report_pdf(context: &ClinicalReportContext) -> Result<Vec<u8>, &'static str> {
    let mut document =
        PdfDocument::new(context.tx("Медицинская сводка", "Medizinische Zusammenfassung"));
    let (regular, bold) = add_unicode_pdf_fonts(&mut document)?;
    let mut layout = Layout {
        context,
        regular,
        bold,
        metrics: [unicode_pdf_font_face(false)?, unicode_pdf_font_face(true)?],
        ops: Vec::new(),
        pages: Vec::new(),
        y: 0.0,
        current_section: String::new(),
    };
    layout.header()?;
    for section in report_sections(context) {
        layout.section(section)?;
    }
    Ok(document
        .with_pages(layout.finish())
        .save(&pdf_text_save_options(), &mut Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn doctor_salutation_comes_before_the_title() {
        assert_eq!(
            doctor_name_with_title("Dr.", "Herr Thomas Michael Platzer"),
            "Herr Dr. Thomas Michael Platzer"
        );
        assert_eq!(
            doctor_name_with_title("Prof. Dr. med. Frau", "Anna Weber"),
            "Frau Prof. Dr. med. Anna Weber"
        );
        assert_eq!(
            doctor_name_with_title("Dr.", "Max Muster"),
            "Dr. Max Muster"
        );
        assert_eq!(
            doctor_name_with_title("", "Herr Max Muster"),
            "Herr Max Muster"
        );
    }

    #[test]
    fn doctor_specialty_key_prints_its_catalogue_name() {
        let row = json!({
            "doctor_title": "Dr.",
            "doctor_name": "Herr Thomas Platzer",
            "doctor_fachbereich": "innere_medizin",
            "provider_name": "Klinikum DEMO",
        });
        for (russian, expected) in [
            (
                false,
                "Herr Dr. Thomas Platzer | Innere Medizin | Klinikum DEMO",
            ),
            (
                true,
                "Herr Dr. Thomas Platzer | Внутренние болезни | Klinikum DEMO",
            ),
        ] {
            let lines = source(&example(russian), &row).join("\n");
            assert!(lines.contains(expected), "{lines}");
            assert!(!lines.contains("innere_medizin"), "{lines}");
        }
        let free_text =
            json!({"doctor_name": "Max Muster", "doctor_fachbereich": "Sportmedizin (privat)"});
        let lines = source(&example(true), &free_text).join("\n");
        assert!(
            lines.contains("Max Muster | Sportmedizin (privat)"),
            "{lines}"
        );
    }

    /// QA 2026-10-12 B2-03: a heading near the page bottom moves to the next
    /// page with its first entry instead of ending the page alone while the
    /// entry starts there as "(Fortsetzung)"; the ingredient reads
    /// "ACT-Bedeutung" / "ACT-значение", the owner's term (QA B3-04).
    #[test]
    fn a_section_heading_stays_with_its_first_entry() {
        let context = example(false);
        let mut document = PdfDocument::new("Medizinische Zusammenfassung");
        let (regular, bold) = add_unicode_pdf_fonts(&mut document).unwrap();
        let mut layout = Layout {
            context: &context,
            regular,
            bold,
            metrics: [
                unicode_pdf_font_face(false).unwrap(),
                unicode_pdf_font_face(true).unwrap(),
            ],
            ops: Vec::new(),
            pages: Vec::new(),
            // Room for the heading, not for the heading and the entry.
            y: BOTTOM + 40.0,
            current_section: String::new(),
        };
        let entry = Entry {
            title: "Präparat - DEMO".into(),
            lines: (1..=6).map(|line| format!("Zeile {line}")).collect(),
            ..Entry::default()
        };
        layout
            .section(Section {
                title: "Aktuelle Medikation".into(),
                entries: vec![entry],
            })
            .unwrap();
        assert_eq!(layout.pages.len(), 1, "one page break before the heading");
        let bytes = document
            .with_pages(layout.finish())
            .save(&pdf_text_save_options(), &mut Vec::new());
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(text.contains("Aktuelle Medikation"), "{text}");
        assert!(!text.contains("Fortsetzung"), "{text}");

        let report = pdf_extract::extract_text_from_mem(
            &build_clinical_report_pdf(&example(false)).unwrap(),
        )
        .unwrap();
        assert!(report.contains("ACT-Bedeutung:"), "{report}");
        assert!(!report.contains("Wirkstoff:"), "{report}");
        let russian =
            pdf_extract::extract_text_from_mem(&build_clinical_report_pdf(&example(true)).unwrap())
                .unwrap();
        assert!(russian.contains("ACT-значение"), "{russian}");
        assert!(!russian.contains("Действующее вещество"), "{russian}");
    }

    /// QA 2026-10-12 B3-03: the allergy severity is a fixed choice printed in
    /// the document language; old free texts are translated when known.
    #[test]
    fn allergy_severity_prints_in_the_document_language() {
        let german = example(false);
        let russian = example(true);
        assert_eq!(allergy_severity(&german, "средняя"), "Mittel");
        assert_eq!(allergy_severity(&german, "moderate"), "Mittel");
        assert_eq!(
            allergy_severity(&german, "life_threatening"),
            "Lebensbedrohlich"
        );
        assert_eq!(allergy_severity(&russian, "schwer"), "Тяжёлая");
        assert_eq!(allergy_severity(&russian, "mild"), "Лёгкая");
        assert_eq!(
            allergy_severity(&german, " nur bei Kontakt "),
            "nur bei Kontakt"
        );
        let report = pdf_extract::extract_text_from_mem(
            &build_clinical_report_pdf(&example(false)).unwrap(),
        )
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
        assert!(report.contains("Schweregrad: Mittel"), "{report}");
    }

    #[test]
    fn clinical_report_sorts_critical_allergies_first_with_localized_categories() {
        for (russian, expected_med, expected_km, expected_other) in [
            (
                false,
                "! WICHTIG — Allergie (Medikamente): Penicillin",
                "! WICHTIG — Allergie (Kontrastmittel): Jod-KM",
                "Allergie (Sonstige): Birkenpollen",
            ),
            (
                true,
                "! ВАЖНО — Аллергия (Медикаменты): Penicillin",
                "! ВАЖНО — Аллергия (Контрастное вещество): Jod-KM",
                "Аллергия (Другие): Birkenpollen",
            ),
        ] {
            let mut context = example(russian);
            context.data["warnings"] = json!([
                {"kind": "allergie", "label": "Birkenpollen", "allergy_category": "other", "severity": "mild"},
                {"kind": "allergie", "label": "Jod-KM", "allergy_category": "contrast_media", "severity": "severe"},
                {"kind": "allergie", "label": "Penicillin", "allergy_category": "medication", "severity": "life_threatening"},
            ]);
            let report =
                pdf_extract::extract_text_from_mem(&build_clinical_report_pdf(&context).unwrap())
                    .unwrap()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
            let med_pos = report
                .find(expected_med)
                .unwrap_or_else(|| panic!("missing {expected_med:?} in {report}"));
            let km_pos = report
                .find(expected_km)
                .unwrap_or_else(|| panic!("missing {expected_km:?} in {report}"));
            let other_pos = report
                .find(expected_other)
                .unwrap_or_else(|| panic!("missing {expected_other:?} in {report}"));
            assert!(med_pos < km_pos && km_pos < other_pos, "{report}");
        }
    }

    fn example(russian: bool) -> ClinicalReportContext {
        ClinicalReportContext {
            russian,
            printed_on: "06.09.2026 15:00".into(),
            printed_by: "GMED DEMO".into(),
            included_sections: None,
            specialization_labels: SpecializationLabels::from_rows([(
                "innere_medizin".to_string(),
                Some("Innere Medizin".to_string()),
                Some("Internal medicine".to_string()),
                Some("Внутренние болезни".to_string()),
            )]),
            brand: PatientPdfBrand {
                name: "GMED - Agentur für Patientenbetreuung".into(),
                responsible_person: "Heorhii Hudiiev".into(),
                address: Some("Albert-Schweitzer-Straße 56 · 81735 München · Deutschland".into()),
                phone: Some("+49 151 20943768".into()),
                email: Some("contact@gmed-health.com".into()),
                website: Some("https://gmed-health.com".into()),
            },
            data: json!({
                "patient": {"first_name":"Anna / Анна", "last_name":"Beispiel", "birth_date":"1974-03-12", "patient_id":"P-DEMO-0042"},
                "warnings":[{"kind":"allergie", "label":"Penicillin - DEMO", "reaction":"Hautausschlag / Висип", "severity":"moderate"}],
                "diagnoses":[
                    {"id":"main-1", "kind":"main", "label":"Klinischer Befund - DEMO", "certainty":"verdacht", "status":"active", "diagnosed_on":"2026-09-01", "note":"Опис збережений лікарем.\nДругий абзац.", "source_document_name":"Befund-DEMO.pdf", "doctor_name":"Erika Beispiel", "doctor_title":"Dr. med."},
                    {"id":"child-1", "parent_id":"main-1", "kind":"prozedur", "label":"Kontrolluntersuchung - DEMO", "ops_code":"DEMO-OPS", "status":"completed"},
                    {"id":"secondary-1", "parent_id":"main-1", "kind":"secondary", "label":"Zusätzlicher Eintrag", "certainty":"zustand_nach", "status":"resolved", "chronifizierung":"chronisch"},
                    {"id":"confirmed-1", "kind":"main", "label":"Dokumentierte Diagnose - DEMO", "certainty":"bestaetigt", "status":"active"}
                ],
                "narrative":{"anamnese_aktuelle":"Gespeicherte Angaben zum aktuellen Anlass.\nЗбережений опис скарг.", "specializations":[{"name_ru":"Кардиология", "name_de":"Kardiologie", "narrative_text":"Fachspezifische Anamnese - DEMO", "assessment_text":"Fachspezifische Beurteilung - DEMO"}], "source_document_name":"Anamnese-DEMO.pdf"},
                "examinations":[
                    {"title":"Geplante Untersuchung - NICHT EXPORTIEREN", "performed_on":"2026-09", "status":"pending", "result":"Geplanter Inhalt."},
                    {"title":"Abgeschlossene Untersuchung - DEMO", "performed_on":"2026-09-02", "status":"final", "result":"Ergebnistext aus der Akte."}
                ],
                "procedures":[{"label":"Dokumentierte Behandlung - DEMO", "performed_on":"2026", "note":"Vollständige gespeicherte Therapienotiz."}],
                "recommendations":[
                    {"title":"Erledigte Empfehlung - NICHT EXPORTIEREN", "description":"Bereits umgesetzt.", "lifecycle_status":"erfolg", "status":"completed", "note_intern":"PRIVATE_INTERNAL_NOTE_NEVER_EXPORT"},
                    {"title":"Offene Empfehlung - DEMO", "description":"Noch durchzuführen.", "lifecycle_status":"aktiv", "status":"active"}
                ],
                "medications":[{"category":"besondere", "handelsname":"Präparat - DEMO", "wirkstoff":"Wirkstoff - DEMO", "staerke":"5 mg", "dose_morgens":"1/2", "einheit":"Tablette", "hinweis":"Nur die gespeicherte Einnahmeanweisung.", "grund":"Dokumentierter Grund"}],
                "vitals":[{"measured_at":"2026-09-05T22:00:00Z", "measured_at_precision":"date", "heart_rate":72}],
                "labs":[{"analyte_name":"Laborwert - NICHT IN DER ZUSAMMENFASSUNG", "result_text":"<0,5", "unit":"mg/l", "reference_text":"0-5", "abnormal_flag":"normal", "measured_at":"2026-09-01T10:30:00Z", "source_document_name":"Labor-DEMO.pdf"}],
                "impfstatus":{"status_text":"Impfstatus gemäß Akte - DEMO"}
            }),
        }
    }

    #[test]
    fn clinical_report_preserves_records_and_localizes_labels() {
        for russian in [false, true] {
            let context = example(russian);
            let bytes = build_clinical_report_pdf(&context).unwrap();
            let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
            for expected in [
                "Анна",
                "P-DEMO-0042",
                "Hautausschlag / Висип",
                "Другий абзац.",
                "DEMO-OPS",
                "Zusätzlicher Eintrag",
                "Dokumentierte Diagnose - DEMO",
                "Z.n. Zusätzlicher Eintrag",
                "Fachspezifische Anamnese - DEMO",
                "Fachspezifische Beurteilung - DEMO",
                "Vollständige gespeicherte Therapienotiz.",
                "Befund-DEMO.pdf",
                "Erika Beispiel",
                "Nur die gespeicherte Einnahmeanweisung.",
                "Offene Empfehlung - DEMO",
                "Abgeschlossene Untersuchung - DEMO",
                "Impfstatus gemäß Akte - DEMO",
            ] {
                assert!(text.contains(expected), "Missing {expected}");
            }
            assert!(
                text.contains(context.tx("Медицинская сводка", "Medizinische Zusammenfassung"))
            );
            assert!(text.contains("GMED - Agentur für Patientenbetreuung Heorhii Hudiiev"));
            assert!(text.contains("contact@gmed-health.com"));
            assert!(
                text.contains(context.tx("ID пациента: P-DEMO-0042", "Patienten-ID: P-DEMO-0042"))
            );
            assert!(text.contains(context.tx("Подозрение", "Verdacht")));
            assert!(!text.contains(context.tx(
                "Достоверность: Подтверждено",
                "Diagnosesicherheit: Bestätigt"
            )));
            assert!(text.contains(context.tx("День: -", "Mittags: -")));
            assert!(!text.contains("PRIVATE_INTERNAL_NOTE_NEVER_EXPORT"));
            assert!(!text.contains("Erledigte Empfehlung - NICHT EXPORTIEREN"));
            assert!(!text.contains(context.tx("Основной диагноз:", "Hauptdiagnose:")));
            assert!(!text.contains(context.tx("Сопутствующий диагноз:", "Nebendiagnose:")));
            assert!(!text.contains(context.tx("Состояние после", "Zustand nach")));
            assert!(!text.contains(context.tx("Течение:", "Verlaufstyp:")));
            assert!(!text.contains(context.tx("Статус: Активно", "Status: Aktiv")));
            assert!(!text.contains(context.tx("Выполнение:", "Umsetzung:")));
            assert!(!text.contains("Geplante Untersuchung - NICHT EXPORTIEREN"));
            assert!(!text.contains("Laborwert - NICHT IN DER ZUSAMMENFASSUNG"));
            assert!(!text.contains("1/2-0-0-0"));
            if let Ok(dir) = std::env::var("GMED_CLINICAL_PDF_QA_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(
                    std::path::Path::new(&dir).join(if russian {
                        "clinical-report-ru.pdf"
                    } else {
                        "clinical-report-de.pdf"
                    }),
                    &bytes,
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn clinical_report_recommendations_omit_workflow_labels_but_keep_open_items() {
        for russian in [false, true] {
            let mut context = example(russian);
            context.included_sections = Some(vec!["recommendations".into()]);
            let bytes = build_clinical_report_pdf(&context).unwrap();
            let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
            assert!(text.contains(context.tx("Рекомендации", "Empfehlungen")));
            assert!(text.contains("Offene Empfehlung - DEMO"));
            assert!(text.contains("Noch durchzuführen."));
            assert!(!text.contains("Erledigte Empfehlung - NICHT EXPORTIEREN"));
            assert!(!text.contains(context.tx("Статус:", "Status:")));
            assert!(!text.contains(context.tx("Выполнение:", "Umsetzung:")));
        }
    }

    #[test]
    fn clinical_report_prints_patient_header_only_on_first_page() {
        for russian in [false, true] {
            let mut context = example(russian);
            context.data["narrative"]["anamnese_aktuelle"] =
                json!("Gespeicherter Verlauf / Збережені дані.\n".repeat(60));
            let bytes = build_clinical_report_pdf(&context).unwrap();
            let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).unwrap();
            assert!(pages.len() > 1);
            for (index, page) in pages.iter().enumerate() {
                for label in [
                    context.tx("Медицинская сводка", "Medizinische Zusammenfassung"),
                    "P-DEMO-0042",
                    context.tx("Дата рождения:", "Geburtsdatum:"),
                    context.tx("Сформировал:", "Erstellt von:"),
                ] {
                    assert_eq!(
                        page.contains(label),
                        index == 0,
                        "page {}: {label}",
                        index + 1
                    );
                }
                assert!(page.contains("contact@gmed-health.com"));
                assert!(page.contains(&format!(
                    "{} {} / {}",
                    context.tx("Страница", "Seite"),
                    index + 1,
                    pages.len()
                )));
            }
            if let Ok(dir) = std::env::var("GMED_CLINICAL_PDF_QA_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(
                    std::path::Path::new(&dir).join(if russian {
                        "clinical-multipage-ru.pdf"
                    } else {
                        "clinical-multipage-de.pdf"
                    }),
                    bytes,
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn clinical_report_retains_legacy_follow_up_once() {
        let mut context = example(false);
        context.data["patient"]["clinical_warnings"] = json!("Penicillin - DEMO");
        context.data["narrative"]["verlauf"] = json!("LEGACY_FOLLOW_UP");
        context.data["narrative"]["anamnese_at"] = json!("2026-09-01T12:00:00Z");
        for rows in [
            json!([]),
            json!([{"note":"LEGACY_FOLLOW_UP", "occurred_on":"2026-09-01"}]),
        ] {
            context.data["verlauf"] = rows;
            let bytes = build_clinical_report_pdf(&context).unwrap();
            let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
            assert_eq!(text.matches("LEGACY_FOLLOW_UP").count(), 1);
            assert_eq!(text.matches("Penicillin - DEMO").count(), 1);
            assert!(text.contains("Anamnesedatum: 01.09.2026 14:00"));
        }
    }

    #[test]
    fn unfilled_template_labels_are_dropped_and_filled_ones_kept() {
        assert_eq!(
            without_unfilled_template_labels(
                "Appetit:\nTrinkmenge:\nWasserlassen:\nStuhlgang:\nSchlaf:"
            ),
            ""
        );
        assert_eq!(
            without_unfilled_template_labels("Vorerkrankungen:\n\nRisikofaktoren:"),
            ""
        );
        assert_eq!(
            without_unfilled_template_labels(
                "Familienstand: verheiratet\nKinder:\nWohnsituation:\nmit Familie\nBildung:\nBeruf:"
            ),
            "Familienstand: verheiratet\nWohnsituation:\nmit Familie"
        );
        // Labels of the clinic's own text are not template labels.
        assert_eq!(
            without_unfilled_template_labels("Beschwerden:\nThoraxschmerz seit 2 Tagen"),
            "Beschwerden:\nThoraxschmerz seit 2 Tagen"
        );
    }

    #[test]
    fn checklist_answers_are_printed_in_the_document_language() {
        let text = "Kardiovaskuläre Risikofaktoren:\nCVRF: ja\n- art. Hypertonie: ja\n- Nikotin: nein\n- Antikoagulation: ja (Apixaban)\n\nPatient: ja, kommt wieder";
        assert_eq!(
            localize_checklist_answers(text, true),
            "Kardiovaskuläre Risikofaktoren:\nCVRF: да\n- art. Hypertonie: да\n- Nikotin: нет\n- Antikoagulation: да (Apixaban)\n\nPatient: ja, kommt wieder"
        );
        assert_eq!(localize_checklist_answers(text, false), text);
    }

    #[test]
    fn clinical_report_omits_template_skeleton_and_empty_assessment_and_prints_readable_forms() {
        for russian in [false, true] {
            let mut context = example(russian);
            context.data["narrative"] = json!({
                "anamnese_aktuelle": "Belastungsdyspnoe seit 3 Wochen.",
                "anamnese_vorgeschichte": "Vorerkrankungen:\n\nRisikofaktoren:",
                "anamnese_vegetative": "Appetit:\nTrinkmenge:\nWasserlassen:\nStuhlgang:\nSchlaf:",
                "anamnese_sozial": "Familienstand: verheiratet\nKinder:\nWohnsituation:\nBildung:\nBeruf:",
                "anamnese_at": "2026-10-05T08:30:00Z",
                "specializations": [{"name_ru":"Кардиология", "name_de":"Kardiologie", "narrative_text":"CVRF: ja\n- art. Hypertonie: ja"}]
            });
            context.data["medications"] = json!([{
                "category":"dauer", "handelsname":"Ramipril - DEMO", "wirkstoff":"Ramipril",
                "staerke":"5 mg", "form":"TABL", "einnahmeform":"Oral", "dose_morgens":"1"
            }]);
            let bytes = build_clinical_report_pdf(&context).unwrap();
            let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
            for label in [
                "Vorerkrankungen:",
                "Appetit:",
                "Trinkmenge:",
                "Kinder:",
                "Beruf:",
            ] {
                assert!(!text.contains(label), "template label {label} printed");
            }
            assert!(text.contains("Familienstand: verheiratet"));
            assert!(!text.contains(context.tx("Вегетативный анамнез", "Vegetative Anamnese")));
            assert!(!text.contains(context.tx("Предшествующий анамнез", "Vorgeschichte")));
            assert!(text.contains(context.tx("Социальный анамнез", "Sozialanamnese")));
            assert_eq!(
                text.matches(context.tx("Дата анамнеза:", "Anamnesedatum:"))
                    .count(),
                1
            );
            assert!(text.contains(context.tx("CVRF: да", "CVRF: ja")));
            assert!(text.contains(context.tx("art. Hypertonie: да", "art. Hypertonie: ja")));
            assert!(
                !text.contains(context.tx("Оценка и заключение врача", "Ärztliche Beurteilung"))
            );
            assert!(
                !text
                    .contains(context.tx("Оценка врача не внесена", "Keine ärztliche Beurteilung"))
            );
            assert!(text.contains(context.tx("Форма: Таблетки", "Darreichungsform: Tabletten")));
            assert!(text.contains(context.tx("Способ применения: Перорально", "Anwendung: Oral")));
            assert!(!text.contains("TABL"));
        }
    }

    #[test]
    fn clinical_report_paginates_long_unicode_records_without_loss() {
        let mut context = example(true);
        let unbroken = "Ж".repeat(700);
        context.data["narrative"]["beurteilung"] = json!(format!(
            "{}\n{}\nEND_OF_LONG_ASSESSMENT",
            "Довгий текст висновку без скорочень. ".repeat(750),
            unbroken
        ));
        let bytes = build_clinical_report_pdf(&context).unwrap();
        let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).unwrap();
        assert!(pages.len() > 4);
        for (index, page) in pages.iter().enumerate() {
            assert_eq!(page.contains("P-DEMO-0042"), index == 0);
            assert!(page.contains("Страница"));
            assert!(page.contains("contact@gmed-health.com"));
        }
        let text = pages.join("\n");
        // Headers interrupt sentences at page breaks, so count individual
        // words as well as the unbroken Unicode token after PDF extraction.
        for word in ["Довгий", "текст", "висновку", "без", "скорочень."]
        {
            assert_eq!(
                text.split_whitespace()
                    .filter(|token| *token == word)
                    .count(),
                750
            );
        }
        assert_eq!(text.chars().filter(|ch| *ch == 'Ж').count(), 700);
        assert!(text.contains("END_OF_LONG_ASSESSMENT"));
        assert!(!text.contains("Laborwert - NICHT IN DER ZUSAMMENFASSUNG"));
        if let Ok(path) = std::env::var("GMED_CLINICAL_PDF_STRESS_PATH") {
            std::fs::write(path, bytes).unwrap();
        }
    }

    #[test]
    fn clinical_report_exports_only_selected_sections() {
        let mut context = example(false);
        context.included_sections = Some(vec!["diagnoses".into(), "procedures".into()]);
        let bytes = build_clinical_report_pdf(&context).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(text.contains("Diagnosen"));
        assert!(text.contains("Klinischer Befund - DEMO"));
        assert!(text.contains("Prozeduren"));
        assert!(text.contains("Kontrolluntersuchung - DEMO"));
        assert!(text.contains("Dokumentierte Behandlung - DEMO"));
        assert!(!text.contains("Anamnese und Untersuchung"));
        assert!(!text.contains("Abgeschlossene Untersuchung - DEMO"));
        assert!(!text.contains("Aktuelle Medikation"));
    }

    #[test]
    fn clinical_report_wraps_exact_font_width_and_rejects_unbounded_header() {
        let mut context = example(true);
        let mut doc = PdfDocument::new("test");
        let (regular, bold) = add_unicode_pdf_fonts(&mut doc).unwrap();
        {
            let layout = Layout {
                context: &context,
                regular,
                bold,
                metrics: [
                    unicode_pdf_font_face(false).unwrap(),
                    unicode_pdf_font_face(true).unwrap(),
                ],
                ops: Vec::new(),
                pages: Vec::new(),
                y: 0.0,
                current_section: String::new(),
            };
            for line in layout.wrap(
                &format!("{}\n\nSecond paragraph", "ШирокийТекст".repeat(100)),
                10.5,
                172.0,
                false,
            ) {
                assert!(layout.width(&line, 10.5, false) <= 172.01);
            }
        }
        context.data["patient"]["first_name"] = json!("Дуже довге ім'я ".repeat(700));
        assert!(build_clinical_report_pdf(&context).is_err());
    }
}
