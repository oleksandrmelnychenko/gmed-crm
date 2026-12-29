use crate::pdf_text::{
    add_onest_pdf_fonts, apply_onest_glyph_fallback, onest_text_width_mm, pdf_text_save_options,
    unicode_show_text_op,
};
use printpdf::{
    Color, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage, Point, Pt, Rect, Rgb,
    WindingOrder,
};
use serde_json::Value;

use crate::allergy_categories::{
    NO_KNOWN_ALLERGIES, allergy_category_sort_rank, is_critical_allergy_category,
};
use crate::patient_pdf_brand::{self as brand, PatientPdfBrand};
use crate::specialization_labels::SpecializationLabels;
use gmed_shared::medication_labels::{dosage_form_label, route_label};

const LEFT: f32 = brand::A4_LETTERHEAD.left;
const RIGHT: f32 = brand::A4_LETTERHEAD.right;
const WIDTH: f32 = RIGHT - LEFT;
const CONTINUATION_TOP: f32 = 262.5;
const BOTTOM: f32 = 34.0;

pub struct ClinicalReportContext {
    pub russian: bool,
    pub data: Value,
    pub printed_on: String,
    pub printed_by: String,
    pub brand: PatientPdfBrand,
    pub included_sections: Option<Vec<String>>,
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
#[derive(Default)]
struct Section {
    title: String,
    entries: Vec<Entry>,
    tables: Vec<Table>,
}

/// A table in the manner of the medication plan.
struct Table {
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
}
struct TableColumn {
    title: String,
    width: f32,
    centered: bool,
}
#[derive(Default)]
struct TableCell {
    strong: String,
    text: String,
}
#[derive(Default)]
struct TableRow {
    /// The heading this row stands under; a new one opens a band.
    group: String,
    cells: Vec<TableCell>,
    /// Where the row comes from, below it over the whole width.
    source: Vec<String>,
}
const TABLE_SIZE: f32 = 8.0;
const TABLE_LINE: f32 = 3.7;
const TABLE_SOURCE_SIZE: f32 = 7.0;
const TABLE_SOURCE_LINE: f32 = 3.2;
const TABLE_PAD: f32 = 1.4;
const TABLE_BAND: f32 = 6.2;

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

pub fn without_unfilled_template_labels(text: &str) -> String {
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

pub fn localize_checklist_answers(text: &str, russian: bool) -> String {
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
            ..Section::default()
        });
    }
}

fn plain(text: impl Into<String>) -> TableCell {
    TableCell {
        text: text.into(),
        ..TableCell::default()
    }
}

fn medication_table(context: &ClinicalReportContext, rows: &[Value]) -> Table {
    let columns = [
        (
            "Торговое название / ACT-значение",
            "Handelsname / ACT-Bedeutung",
            33.4,
        ),
        ("Дозировка", "Stärke", 15.4),
        ("Форма / применение", "Form / Anwendung", 22.6),
        ("Утро", "Morgens", 10.8),
        ("День", "Mittags", 10.8),
        ("Вечер", "Abends", 10.8),
        ("Ночь", "Zur Nacht", 10.8),
        ("Указания / период приёма", "Hinweise / Zeitraum", 31.4),
        ("Показание", "Grund", 28.0),
    ]
    .into_iter()
    .map(|(ru, de, width)| TableColumn {
        title: context.tx(ru, de).to_owned(),
        width,
        centered: width < 12.0,
    })
    .collect();
    let groups = [
        ("dauer", "Постоянная терапия", "Dauermedikation"),
        ("besondere", "В особое время", "Zu besonderen Zeiten"),
        ("selbst", "Самолечение", "Selbstmedikation"),
        ("", "Другие препараты", "Weitere Medikamente"),
    ];
    let place = |row: &Value| {
        let category = value(row, "category");
        groups
            .iter()
            .position(|(key, ..)| *key == category)
            .unwrap_or(groups.len() - 1)
    };
    let mut ordered: Vec<&Value> = rows.iter().collect();
    ordered.sort_by_key(|row| place(row));
    let rows = ordered
        .into_iter()
        .map(|row| {
            let name = value(row, "handelsname");
            let agent = value(row, "wirkstoff");
            let unit = value(row, "einheit");
            let dose = |key: &str| {
                let dose = value(row, key);
                plain(if dose.is_empty() { "–".into() } else { dose })
            };
            let form = [
                dosage_form_label(&value(row, "form"), context.russian),
                route_label(&value(row, "einnahmeform"), context.russian),
            ]
            .into_iter()
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            let mut notes: Vec<String> = ["hinweis", "sonstige_vermerke"]
                .into_iter()
                .map(|key| clean_note(&value(row, key)))
                .filter(|text| !text.is_empty())
                .collect();
            field(&mut notes, context.tx("Единица", "Einheit"), unit);
            for (key, ru, de) in [
                ("einnahme_von", "Приём с", "Einnahme ab"),
                ("einnahme_bis", "Приём до", "Einnahme bis"),
            ] {
                field(&mut notes, context.tx(ru, de), date(&value(row, key)));
            }
            let (_, ru, de) = groups[place(row)];
            TableRow {
                group: context.tx(ru, de).to_owned(),
                cells: vec![
                    if name.is_empty() {
                        TableCell {
                            strong: agent,
                            ..TableCell::default()
                        }
                    } else {
                        TableCell {
                            strong: name,
                            text: agent,
                        }
                    },
                    plain(value(row, "staerke")),
                    plain(form),
                    dose("dose_morgens"),
                    dose("dose_mittags"),
                    dose("dose_abends"),
                    dose("dose_nachts"),
                    plain(notes.join("\n")),
                    plain(clean_note(&value(row, "grund"))),
                ],
                source: source(context, row),
            }
        })
        .collect();
    Table { columns, rows }
}

const VITAL_KEYS: &[&str] = &[
    "bp_systolic",
    "bp_diastolic",
    "heart_rate",
    "temperature_c",
    "oxygen_saturation",
    "respiratory_rate",
    "weight_kg",
    "height_cm",
    "bmi",
];

/// An import writes the values it read into the note once more; the table shows them already.
fn repeats_the_values(row: &Value, note: &str) -> bool {
    const LABELS: &[&str] = &[
        "rr",
        "systolisch",
        "diastolisch",
        "herzfrequenz",
        "puls",
        "temperatur",
        "c",
        "spo",
        "atemfrequenz",
        "gewicht",
        "kg",
        "größe",
        "cm",
        "ад",
        "систолическое",
        "диастолическое",
        "пульс",
        "температура",
        "частота",
        "дыхания",
        "вес",
        "масса",
        "кг",
        "рост",
        "см",
    ];
    let known: Vec<f64> = VITAL_KEYS
        .iter()
        .filter_map(|key| value(row, key).parse().ok())
        .collect();
    let mut numbers = 0;
    let only_values = note.split_whitespace().all(|token| {
        let token = token.trim_matches(|c: char| !c.is_alphanumeric());
        if let Ok(number) = token.replace(',', ".").parse::<f64>() {
            numbers += 1;
            return known.contains(&number);
        }
        let word: String = token
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect::<String>()
            .to_lowercase();
        word.is_empty() || LABELS.contains(&word.as_str())
    });
    numbers > 0 && only_values
}

fn vitals_tables(context: &ClinicalReportContext, rows: &[Value]) -> Vec<Table> {
    let pressure = |row: &Value| {
        let (upper, lower) = (value(row, "bp_systolic"), value(row, "bp_diastolic"));
        if upper.is_empty() && lower.is_empty() {
            String::new()
        } else {
            let part = |text: String| if text.is_empty() { "–".into() } else { text };
            format!("{}/{}", part(upper), part(lower))
        }
    };
    let shown = |row: &Value, key: &str| {
        let text = if key == "bp" {
            pressure(row)
        } else {
            value(row, key)
        };
        text.replace('.', ",")
    };
    let parameters: Vec<_> = [
        ("bp", "АД, мм рт. ст.", "Blutdruck, mmHg"),
        ("heart_rate", "Пульс, /мин", "Puls, /min"),
        ("temperature_c", "Темп., °C", "Temp., °C"),
        ("oxygen_saturation", "SpO2, %", "SpO2, %"),
        ("respiratory_rate", "Дыхание, /мин", "Atmung, /min"),
        ("weight_kg", "Масса, кг", "Gewicht, kg"),
        ("height_cm", "Рост, см", "Größe, cm"),
        ("bmi", "ИМТ, кг/м²", "BMI, kg/m²"),
        ("waist_cm", "Талия, см", "Taille, cm"),
        ("glucose_mmol", "Сахар, ммоль/л", "Zucker, mmol/l"),
        ("steps", "Шаги", "Schritte"),
        ("sleep_hours", "Сон, ч", "Schlaf, Std."),
    ]
    .into_iter()
    .filter(|(key, ..)| rows.iter().any(|row| !shown(row, key).is_empty()))
    .collect();
    const DATE_WIDTH: f32 = 30.0;
    let mut tables: Vec<Table> = parameters
        .chunks(8)
        .map(|part| {
            let width = (WIDTH - DATE_WIDTH) / part.len().max(6) as f32;
            let mut columns = vec![TableColumn {
                title: context.tx("Дата", "Datum").to_owned(),
                width: WIDTH - width * part.len() as f32,
                centered: false,
            }];
            columns.extend(part.iter().map(|(_, ru, de)| TableColumn {
                title: context.tx(ru, de).to_owned(),
                width,
                centered: true,
            }));
            Table {
                columns,
                rows: rows
                    .iter()
                    .filter(|row| part.iter().any(|(key, ..)| !shown(row, key).is_empty()))
                    .map(|row| {
                        let mut cells = vec![TableCell {
                            strong: recorded_time(row, "measured_at", "measured_at_precision"),
                            ..TableCell::default()
                        }];
                        cells.extend(part.iter().map(|(key, ..)| {
                            let text = shown(row, key);
                            plain(if text.is_empty() { "–".into() } else { text })
                        }));
                        TableRow {
                            cells,
                            ..TableRow::default()
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    // Note and origin stand once, below the last part that names the day.
    for row in rows {
        let day = recorded_time(row, "measured_at", "measured_at_precision");
        let note = clean_note(&value(row, "notes"));
        let mut lines = Vec::new();
        if !repeats_the_values(row, &note) {
            field(&mut lines, context.tx("Примечание", "Hinweis"), note);
        }
        lines.extend(source(context, row));
        if let Some(target) = tables
            .iter_mut()
            .rev()
            .flat_map(|table| table.rows.iter_mut())
            .find(|target| target.source.is_empty() && target.cells[0].strong == day)
        {
            target.source = lines;
        }
    }
    tables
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
            allergy_category_sort_rank(cat_opt),
        )
    });
    let mut warnings: Vec<_> = warning_rows
        .into_iter()
        .map(|row| {
            let kind = value(row, "kind");
            let label = value(row, "label");
            let category = value(row, "allergy_category");
            let cat_opt = (!category.is_empty()).then_some(category.as_str());
            let is_critical = kind == "allergie" && is_critical_allergy_category(cat_opt);
            let title = if kind == "allergie" && category == NO_KNOWN_ALLERGIES {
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

    let mut medications = Vec::new();
    if records(data, "medications").is_empty() {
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
    if context.includes("medications") && !records(data, "medications").is_empty() {
        sections.push(Section {
            title: context
                .tx("Актуальная медикация", "Aktuelle Medikation")
                .to_owned(),
            tables: vec![medication_table(context, records(data, "medications"))],
            ..Section::default()
        });
    }

    let vitals = vitals_tables(context, records(data, "vitals"));
    if context.includes("vitals") && !vitals.is_empty() {
        sections.push(Section {
            title: context
                .tx("Последние витальные показатели", "Letzte Vitalparameter")
                .to_owned(),
            tables: vitals,
            ..Section::default()
        });
    }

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
    ops: Vec<Op>,
    pages: Vec<PdfPage>,
    y: f32,
    current_section: String,
}

impl Layout<'_> {
    fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        onest_text_width_mm(text, size, bold)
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
            brand::graphite()
        } else {
            brand::ink()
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
        let patient = &self.context.data["patient"];
        let identifier = value(patient, "patient_id");
        let title = self
            .context
            .tx("Медицинская сводка", "Medizinische Zusammenfassung");
        self.text(LEFT, 258.5, title, 19.5, true, false);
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
            brand::paper_tint(),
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
        self.rect(LEFT, self.y - 6.0, WIDTH, 0.25, brand::graphite());
        self.text(LEFT, self.y - 3.0, title, 11.0, true, false);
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
        let first_entry = section
            .entries
            .first()
            .map_or(0.0, |entry| self.entry_start_height(entry))
            .max(
                section
                    .tables
                    .first()
                    .map_or(0.0, |table| self.table_start_height(table)),
            );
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
        if !section.tables.is_empty() {
            // The head of a table brings its own air.
            self.y += 3.5;
        }
        for table in &section.tables {
            self.table(table)?;
            self.y -= 5.0;
        }
        self.y -= 2.0;
        Ok(())
    }

    fn table_header(&mut self, table: &Table) {
        let titles: Vec<Vec<String>> = table
            .columns
            .iter()
            .map(|column| {
                let margin = if column.centered { 0.9 } else { 2.4 };
                self.wrap(&column.title, 6.6, column.width - margin, true)
            })
            .collect();
        let height = titles.iter().map(Vec::len).max().unwrap_or(1) as f32 * 3.0 + 3.0;
        self.rect(LEFT, self.y - height, WIDTH, height, brand::paper_tint());
        let mut x = LEFT;
        for (column, lines) in table.columns.iter().zip(&titles) {
            for (index, line) in lines.iter().enumerate() {
                let left = if column.centered {
                    x + (column.width - self.width(line, 6.6, true)) / 2.0
                } else {
                    x + TABLE_PAD
                };
                self.text(
                    left,
                    self.y - 3.6 - index as f32 * 3.0,
                    line,
                    6.6,
                    true,
                    true,
                );
            }
            x += column.width;
        }
        self.y -= height;
        self.rect(LEFT, self.y, WIDTH, 0.3, brand::graphite());
    }

    fn table_band(&mut self, title: &str) {
        if title.is_empty() {
            return;
        }
        self.rect(
            LEFT,
            self.y - TABLE_BAND,
            WIDTH,
            TABLE_BAND,
            brand::paper_tint(),
        );
        self.text(LEFT + TABLE_PAD, self.y - 4.2, title, 8.4, true, false);
        self.y -= TABLE_BAND;
    }

    /// A word wider than its column is divided with a hyphen.
    fn cell_lines(&self, text: &str, width: f32, bold: bool) -> Vec<String> {
        let fits = |text: &str| self.width(text, TABLE_SIZE, bold) <= width;
        let divided = text
            .lines()
            .map(|line| {
                line.split_whitespace()
                    .flat_map(|word| {
                        let mut parts = Vec::new();
                        let mut part = String::new();
                        for character in word.chars() {
                            if !part.is_empty()
                                && !fits(word)
                                && !fits(&format!("{part}{character}-"))
                            {
                                part.push('-');
                                parts.push(std::mem::take(&mut part));
                            }
                            part.push(character);
                        }
                        parts.push(part);
                        parts
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.wrap(&divided, TABLE_SIZE, width, bold)
    }

    /// The lines of every cell; `true`: in bold.
    fn table_cells(&self, table: &Table, row: &TableRow) -> Vec<Vec<(String, bool)>> {
        table
            .columns
            .iter()
            .zip(&row.cells)
            .map(|(column, cell)| {
                let width = column.width - TABLE_PAD * 2.0;
                let mut lines: Vec<(String, bool)> = self
                    .cell_lines(&cell.strong, width, true)
                    .into_iter()
                    .map(|line| (line, true))
                    .collect();
                lines.extend(
                    self.cell_lines(&cell.text, width, false)
                        .into_iter()
                        .map(|line| (line, false)),
                );
                lines
            })
            .collect()
    }

    fn table_source(&self, row: &TableRow) -> Vec<String> {
        row.source
            .iter()
            .flat_map(|line| self.wrap(line, TABLE_SOURCE_SIZE, WIDTH - TABLE_PAD * 2.0, false))
            .collect()
    }

    fn table_source_height(&self, lines: &[String]) -> f32 {
        if lines.is_empty() {
            0.0
        } else {
            lines.len() as f32 * TABLE_SOURCE_LINE + 0.8
        }
    }

    fn table_row_height(&self, table: &Table, row: &TableRow) -> f32 {
        let lines = self
            .table_cells(table, row)
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(1)
            .max(1);
        let source = self.table_source_height(&self.table_source(row));
        lines as f32 * TABLE_LINE + source + TABLE_PAD * 2.0
    }

    fn table_start_height(&self, table: &Table) -> f32 {
        let first = table
            .rows
            .first()
            .map_or(0.0, |row| self.table_row_height(table, row));
        (first + TABLE_BAND + 12.0).min(120.0)
    }

    fn table(&mut self, table: &Table) -> Result<(), &'static str> {
        self.ensure(self.table_start_height(table))?;
        self.table_header(table);
        let mut group = String::new();
        for (index, row) in table.rows.iter().enumerate() {
            let band = if row.group == group { 0.0 } else { TABLE_BAND };
            let height = self.table_row_height(table, row);
            // A row stays whole as long as a page can hold it.
            if self.y - band - height < BOTTOM && height < CONTINUATION_TOP - BOTTOM - 40.0 {
                self.new_page()?;
                self.table_header(table);
                self.table_band(&row.group);
            } else if band > 0.0 {
                self.ensure(band + 12.0)?;
                self.table_band(&row.group);
            }
            group.clone_from(&row.group);
            let cells = self.table_cells(table, row);
            let source = self.table_source(row);
            let total = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let mut offset = 0;
            while offset < total {
                let room = ((self.y - BOTTOM - TABLE_PAD * 2.0) / TABLE_LINE)
                    .floor()
                    .max(0.0) as usize;
                if room == 0 {
                    self.new_page()?;
                    self.table_header(table);
                    self.table_band(&row.group);
                    continue;
                }
                let take = room.min(total - offset);
                let mut height = take as f32 * TABLE_LINE + TABLE_PAD * 2.0;
                let ends = offset + take == total;
                let source_height = self.table_source_height(&source);
                let source_fits = ends && self.y - height - source_height >= BOTTOM;
                if source_fits {
                    height += source_height;
                }
                self.table_row_part(table, &cells, offset, take, height, index);
                if source_fits {
                    self.table_source_lines(&source, self.y - height + source_height);
                }
                self.y -= height;
                self.rect(LEFT, self.y, WIDTH, 0.2, brand::hairline());
                offset += take;
                if ends && !source_fits {
                    self.new_page()?;
                    self.table_source_lines(&source, self.y);
                    self.y -= source_height + TABLE_PAD;
                    if index + 1 < table.rows.len() {
                        self.table_header(table);
                        self.table_band(&row.group);
                    }
                } else if offset < total {
                    self.new_page()?;
                    self.table_header(table);
                    self.table_band(&row.group);
                }
            }
        }
        Ok(())
    }

    fn table_source_lines(&mut self, lines: &[String], top: f32) {
        for (index, line) in lines.iter().enumerate() {
            self.text(
                LEFT + TABLE_PAD,
                top - 2.0 - index as f32 * TABLE_SOURCE_LINE,
                line,
                TABLE_SOURCE_SIZE,
                false,
                true,
            );
        }
    }

    fn table_row_part(
        &mut self,
        table: &Table,
        cells: &[Vec<(String, bool)>],
        offset: usize,
        take: usize,
        height: f32,
        index: usize,
    ) {
        if index % 2 == 1 {
            self.rect(
                LEFT,
                self.y - height,
                WIDTH,
                height,
                color(0.985, 0.985, 0.985),
            );
        }
        let body = take as f32 * TABLE_LINE + TABLE_PAD * 2.0;
        let mut x = LEFT;
        for (column, lines) in table.columns.iter().zip(cells) {
            for (line_index, (line, bold)) in lines.iter().skip(offset).take(take).enumerate() {
                let left = if column.centered {
                    x + (column.width - self.width(line, TABLE_SIZE, *bold)) / 2.0
                } else {
                    x + TABLE_PAD
                };
                self.text(
                    left,
                    self.y - TABLE_PAD - 2.6 - line_index as f32 * TABLE_LINE,
                    line,
                    TABLE_SIZE,
                    *bold,
                    false,
                );
            }
            self.rect(x, self.y - body, 0.15, body, brand::hairline());
            x += column.width;
        }
        self.rect(RIGHT, self.y - height, 0.15, height, brand::hairline());
        if height > body {
            self.rect(
                LEFT,
                self.y - height,
                0.15,
                height - body,
                brand::hairline(),
            );
        }
    }
    fn finish(mut self) -> Vec<PdfPage> {
        self.pages.push(PdfPage::new(
            Mm(210.0),
            Mm(297.0),
            std::mem::take(&mut self.ops),
        ));
        let id = value(&self.context.data["patient"], "patient_id");
        let reference = if id.is_empty() {
            String::new()
        } else {
            format!("{}: {id}", self.context.tx("ID пациента", "Patienten-ID"))
        };
        brand::A4_LETTERHEAD.report_pages(
            &mut self.pages,
            &self.regular,
            &self.bold,
            &self.context.brand,
            &reference,
            self.context.tx("Страница", "Seite"),
        );
        self.pages
    }
}

pub fn build_clinical_report_pdf(context: &ClinicalReportContext) -> Result<Vec<u8>, &'static str> {
    let mut document =
        PdfDocument::new(context.tx("Медицинская сводка", "Medizinische Zusammenfassung"));
    let (regular, bold) = add_onest_pdf_fonts(&mut document)?;
    let onest_fonts = (regular.clone(), bold.clone());
    let mut layout = Layout {
        context,
        regular,
        bold,
        ops: Vec::new(),
        pages: Vec::new(),
        y: 0.0,
        current_section: String::new(),
    };
    layout.header()?;
    for section in report_sections(context) {
        layout.section(section)?;
    }
    let mut pages = layout.finish();
    apply_onest_glyph_fallback(&mut document, &mut pages, &onest_fonts.0, &onest_fonts.1)?;
    Ok(document
        .with_pages(pages)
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

    #[test]
    fn a_section_heading_stays_with_its_first_entry() {
        let context = example(false);
        let mut document = PdfDocument::new("Medizinische Zusammenfassung");
        let (regular, bold) = add_onest_pdf_fonts(&mut document).unwrap();
        let mut layout = Layout {
            context: &context,
            regular,
            bold,
            ops: Vec::new(),
            pages: Vec::new(),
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
                ..Section::default()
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
        assert!(report.contains("ACT-Bedeutung"), "{report}");
        assert!(!report.contains("Wirkstoff:"), "{report}");
        let russian =
            pdf_extract::extract_text_from_mem(&build_clinical_report_pdf(&example(true)).unwrap())
                .unwrap();
        assert!(russian.contains("ACT-значение"), "{russian}");
        assert!(!russian.contains("Действующее вещество"), "{russian}");
    }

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
            let flowing = text.split_whitespace().collect::<Vec<_>>().join(" ");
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
                assert!(
                    text.contains(expected) || flowing.contains(expected),
                    "Missing {expected}"
                );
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
            assert!(text.contains(context.tx("День", "Mittags")));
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
            assert!(text.contains(context.tx("Таблетки", "Tabletten")));
            assert!(text.contains(context.tx("Перорально", "Oral")));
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
    fn medications_and_vitals_stand_in_tables() {
        for russian in [false, true] {
            let mut context = example(russian);
            context.included_sections = Some(vec!["medications".into(), "vitals".into()]);
            context.data["medications"] = json!([
                {"category": "besondere", "handelsname": "Tadalafil DEMO", "wirkstoff": "Tadalafil", "staerke": "5 mg", "form": "FTBL", "einnahmeform": "Oral", "hinweis": "bei Bedarf", "grund": "Erektionsstörung"},
                {"category": "dauer", "handelsname": "Ketozolin 2% DEMO", "wirkstoff": "Ketoconazol", "staerke": "2%", "dose_morgens": "1", "hinweis": "für Haarboden und Rücken; erste 5 Tage 1x tgl., danach 1x monatlich (prophylaktisch)", "grund": "Hefepilzinfektion am Haarboden und Rücken", "doctor_name": "Erika Beispiel", "source_document_name": "DERMA-DEMO.pdf"},
            ]);
            context.data["vitals"] = json!([{
                "measured_at": "2025-10-29T00:00:00+01:00", "measured_at_precision": "date",
                "bp_systolic": 100, "bp_diastolic": 80, "heart_rate": 65, "oxygen_saturation": 98, "weight_kg": 94, "height_cm": 192, "bmi": 25.5,
                "notes": "RR systolisch: 100, RR diastolisch: 80, Herzfrequenz: 65, SpO2, %: 98, Gewicht, kg: 94, Größe, cm: 192",
                "source_document_name": "ENDO-DEMO.pdf"
            }]);
            let bytes = build_clinical_report_pdf(&context).unwrap();
            if let Ok(dir) = std::env::var("GMED_CLINICAL_PDF_QA_DIR") {
                let name = if russian {
                    "tables-ru.pdf"
                } else {
                    "tables-de.pdf"
                };
                std::fs::write(std::path::Path::new(&dir).join(name), &bytes).unwrap();
            }
            let text = pdf_extract::extract_text_from_mem(&bytes)
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            for expected in [
                "100/80",
                "25,5",
                "Erektionsstörung",
                "DERMA-DEMO.pdf",
                "ENDO-DEMO.pdf",
                context.tx("Постоянная терапия", "Dauermedikation"),
            ] {
                assert!(text.contains(expected), "missing {expected}: {text}");
            }
            assert!(!text.contains("Herzfrequenz: 65"), "{text}");
            assert!(text.find("Ketozolin").unwrap() < text.find("Tadalafil").unwrap());
        }
    }

    #[test]
    fn a_vital_note_is_dropped_only_where_it_repeats_the_values() {
        let row = json!({"bp_systolic": 100, "bp_diastolic": 80, "weight_kg": 94.5});
        for (note, repeats) in [
            (
                "RR systolisch: 100, RR diastolisch: 80, Gewicht, kg: 94,5",
                true,
            ),
            ("АД систолическое: 100, АД диастолическое: 80", true),
            ("RR systolisch: 120", false),
            ("RR 100/80 nach Belastung", false),
            ("", false),
        ] {
            assert_eq!(repeats_the_values(&row, note), repeats, "{note}");
        }
    }

    #[test]
    fn long_medication_tables_break_over_pages_without_loss() {
        let mut context = example(false);
        context.included_sections = Some(vec!["medications".into()]);
        context.data["medications"] = Value::Array(
            (0..45)
                .map(|index| {
                    json!({
                        "category": "dauer", "handelsname": format!("Praep{index:02}"), "wirkstoff": "Stoff",
                        "source_document_name": format!("Quelle{index:02}.pdf"),
                        "hinweis": if index == 7 { format!("{}ENDE", "Anweisung ".repeat(400)) } else { "täglich".into() },
                    })
                })
                .collect(),
        );
        let bytes = build_clinical_report_pdf(&context).unwrap();
        if let Ok(dir) = std::env::var("GMED_CLINICAL_PDF_QA_DIR") {
            std::fs::write(std::path::Path::new(&dir).join("tables-long.pdf"), &bytes).unwrap();
        }
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        for index in 0..45 {
            assert!(text.contains(&format!("Praep{index:02}")));
            assert!(text.contains(&format!("Quelle{index:02}.pdf")));
        }
        assert_eq!(text.matches("Anweisung").count(), 400);
        assert!(text.contains("ENDE"));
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
        let (regular, bold) = add_onest_pdf_fonts(&mut doc).unwrap();
        {
            let layout = Layout {
                context: &context,
                regular,
                bold,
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
