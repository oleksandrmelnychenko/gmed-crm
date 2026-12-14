use std::collections::BTreeMap;

use chrono::NaiveDate;
use gmed_doc_engine::app_time;
use gmed_pdf_core::pdf_text::{pdf_text_save_options, unicode_text_width_mm};
use gmed_shared::medication_labels;
use printpdf::{Mm, PdfDocument, PdfPage, PdfWarnMsg};

use super::formatting::{
    escape_html, format_medication_dose, grouped_treatment_plan_appointments, medication_heading,
    normalized_medication_type, translated_label, treatment_plan_day_heading,
    treatment_plan_day_notes, treatment_plan_label, treatment_plan_machine_translation_note,
    treatment_plan_printed_line, treatment_plan_time, treatment_plan_title,
};
use super::legal_forms_patient::{legal_document_pdf_layout, normalized_agency_person};
use super::pdf_admin_layout::add_unicode_pdf_fonts;
use super::pdf_layout::{
    TreatmentPlanPdfColor, append_pdf_text_line, pdf_line_height_mm, pt_to_mm, wrap_text_measured,
};
use super::types::{
    GeneratedMedicationSummaryContext, GeneratedProviderTemplateContext,
    GeneratedTreatmentPlanContext, PatientStickerInput, ProviderDocumentTemplate,
};

pub fn build_treatment_plan_html(context: &GeneratedTreatmentPlanContext) -> String {
    let appointments_by_day = grouped_treatment_plan_appointments(context);

    let second_language = context.weekday_second_language.as_deref();
    let title = context
        .title_override
        .clone()
        .unwrap_or_else(|| treatment_plan_title(second_language).to_string());
    let intro = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let closing = context
        .closing_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let treatment_plan_note = context
        .treatment_plan_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let mut schedule_markup = String::new();
    if appointments_by_day.is_empty() {
        schedule_markup.push_str(&format!(
            "<p class=\"empty\">{}</p>",
            escape_html(translated_label(&context.language, "no_items"))
        ));
    } else {
        for (date, items) in appointments_by_day {
            schedule_markup.push_str(&format!(
                "<section class=\"day\"><h3><u>{}</u></h3>",
                escape_html(&treatment_plan_day_heading(
                    date,
                    &context.language,
                    context.weekday_second_language.as_deref(),
                ))
            ));
            for note in treatment_plan_day_notes(&items) {
                schedule_markup.push_str(&format!(
                    "<p class=\"day-note\"><strong><u>{}</u></strong></p>",
                    escape_html(&note)
                ));
            }
            schedule_markup.push_str("<div class=\"entries\">");
            for item in items {
                schedule_markup.push_str(&format!(
                    "<article class=\"entry\"><div class=\"time\">{}</div><div class=\"content\"><div class=\"headline\">{}</div></div></article>",
                    escape_html(&treatment_plan_time(item)),
                    escape_html(&treatment_plan_printed_line(item, context)),
                ));
            }
            schedule_markup.push_str("</div></section>");
        }
    }

    let note_items =
        if context.text_blocks.is_empty() && closing.is_none() && treatment_plan_note.is_none() {
            String::new()
        } else {
            let mut markup = String::from("<section class=\"notes\"><h2>");
            markup.push_str(&escape_html(&treatment_plan_label(
                "notes",
                second_language,
            )));
            markup.push_str("</h2><ul>");
            for block in &context.text_blocks {
                markup.push_str(&format!("<li>{}</li>", escape_html(block)));
            }
            if let Some(treatment_plan_note) = treatment_plan_note {
                markup.push_str(&format!(
                    "<li><strong>{}:</strong> {}</li>",
                    escape_html(translated_label(&context.language, "treatment_plan_note")),
                    escape_html(treatment_plan_note)
                ));
            }
            if let Some(closing) = closing {
                markup.push_str(&format!("<li>{}</li>", escape_html(closing)));
            }
            markup.push_str("</ul></section>");
            markup
        };

    let patient_title = context
        .patient_title
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("{} ", escape_html(value.trim())))
        .unwrap_or_default();
    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let order_number = context
        .order_number
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(escape_html)
        .unwrap_or_else(|| "n/a".to_string());
    let intro_section = intro
        .map(|value| {
            format!(
                "<section class=\"intro\"><h2>{}</h2><p>{}</p></section>",
                escape_html(translated_label(&context.language, "intro_heading")),
                escape_html(value)
            )
        })
        .unwrap_or_default();

    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\" /><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" /><title>{title}</title><style>
        :root {{ color-scheme: light; }}
        * {{ box-sizing: border-box; }}
        body {{ margin: 0; background: #e8eef5; color: #0f172a; font-family: Georgia, 'Times New Roman', serif; }}
        main {{ max-width: 960px; margin: 0 auto; padding: 28px; }}
        .sheet {{ background: #fff; border-radius: 24px; padding: 32px; box-shadow: 0 18px 60px rgba(15, 23, 42, 0.12); }}
        .badge {{ display: inline-block; border-radius: 999px; background: #dbeafe; color: #1d4ed8; padding: 6px 12px; font: 600 12px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        h1 {{ margin: 18px 0 10px; font-size: 34px; line-height: 1.15; }}
        h2 {{ margin: 0 0 10px; font-size: 18px; line-height: 1.3; }}
        h3 {{ margin: 0 0 14px; font-size: 22px; line-height: 1.25; }}
        p {{ margin: 0; line-height: 1.6; }}
        .meta-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 14px; margin-top: 22px; }}
        .meta-card {{ border: 1px solid #d7dee7; border-radius: 18px; padding: 14px 16px; background: #f8fafc; }}
        .meta-card .label {{ display: block; margin-bottom: 6px; color: #475569; font: 600 11px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        .intro, .notes {{ margin-top: 24px; padding: 20px 22px; border-radius: 20px; background: #f8fafc; border: 1px solid #d7dee7; }}
        .notes ul {{ margin: 0; padding-left: 22px; }}
        .notes li + li {{ margin-top: 10px; }}
        .day {{ margin-top: 28px; padding-top: 20px; border-top: 1px solid #e2e8f0; }}
        .entries {{ display: grid; gap: 14px; }}
        .entry {{ display: grid; grid-template-columns: 118px minmax(0, 1fr); gap: 16px; align-items: start; padding: 16px 18px; border-radius: 18px; background: #f8fafc; border: 1px solid #d7dee7; }}
        .time {{ font: 700 16px/1.3 Arial, sans-serif; color: #0f172a; }}
        .headline {{ font-weight: 700; font-size: 18px; line-height: 1.35; }}
        .meta {{ margin-top: 8px; color: #475569; font: 500 13px/1.5 Arial, sans-serif; }}
        .note {{ margin-top: 10px; color: #334155; font: 400 14px/1.55 Arial, sans-serif; }}
        .note span {{ font-weight: 700; }}
        .footer {{ margin-top: 28px; color: #64748b; font: 500 12px/1.5 Arial, sans-serif; }}
        .empty {{ margin-top: 18px; color: #64748b; font: 500 15px/1.5 Arial, sans-serif; }}
        @media print {{
          body {{ background: #fff; }}
          main {{ max-width: none; padding: 0; }}
          .sheet {{ box-shadow: none; border-radius: 0; padding: 0; }}
        }}
        @media (max-width: 720px) {{
          main {{ padding: 0; }}
          .sheet {{ border-radius: 0; padding: 22px; }}
          .entry {{ grid-template-columns: 1fr; }}
        }}
        </style></head><body><main><div class=\"sheet\"><h1>{title}</h1><div class=\"meta-grid\">
        <div class=\"meta-card\"><span class=\"label\">{created_on}</span><strong>{created_value}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{patient_label}</span><strong>{patient_title}{patient_name}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{birth_date_label}</span><strong>{birth_date}</strong></div>
        </div>
        <div class=\"meta-grid\">
        <div class=\"meta-card\"><span class=\"label\">{patient_id_label}</span><strong>{patient_pid}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{order_number_label}</span><strong>{order_number}</strong></div>
        </div>
        {intro_section}
        {schedule_markup}
        {note_items}
        <div class=\"footer\">{machine_note}{generated_footer}: {generated_at}</div>
        </div></main></body></html>",
        lang = escape_html(&context.language),
        title = escape_html(&title),
        created_on = escape_html(&treatment_plan_label("date", second_language)),
        patient_label = escape_html(&treatment_plan_label("patient", second_language)),
        created_value = escape_html(&app_time::local(context.generated_at).format("%d.%m.%Y").to_string()),
        patient_id_label = escape_html(translated_label(&context.language, "patient_id")),
        patient_pid = escape_html(&context.patient_pid),
        birth_date_label = escape_html(&treatment_plan_label("birth_date", second_language)),
        birth_date = escape_html(&birth_date),
        order_number_label = escape_html(translated_label(&context.language, "order_number")),
        order_number = order_number,
        patient_title = patient_title,
        patient_name = escape_html(&context.patient_name),
        intro_section = intro_section,
        schedule_markup = schedule_markup,
        note_items = note_items,
        machine_note = if context.machine_translated {
            format!(
                "{} · ",
                escape_html(treatment_plan_machine_translation_note(second_language))
            )
        } else {
            String::new()
        },
        generated_footer = escape_html(translated_label(&context.language, "generated_footer")),
        generated_at = escape_html(&context.generated_at.to_rfc3339()),
    )
}

pub fn build_treatment_plan_pdf(
    context: &GeneratedTreatmentPlanContext,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let mut document = PdfDocument::new(&context.auto_name);
    let (regular_handle, bold_handle) = add_unicode_pdf_fonts(&mut document)?;

    let second_language = context.weekday_second_language.as_deref();
    let title = context
        .title_override
        .clone()
        .unwrap_or_else(|| treatment_plan_title(second_language).to_string());
    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let order_number = context
        .order_number
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "n/a".to_string());
    let patient_line = match context
        .patient_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(title_prefix) => format!("{title_prefix} {}", context.patient_name),
        None => context.patient_name.clone(),
    };

    let mut layout = legal_document_pdf_layout(
        document_reference,
        &context.agency,
        regular_handle,
        bold_handle,
    );

    let title_size = if second_language.is_some() {
        16.0
    } else {
        22.0
    };
    layout.text_block(
        &title,
        title_size,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        6.0,
    );
    layout.text_block(
        &format!(
            "{}: {}",
            treatment_plan_label("date", second_language),
            app_time::local(context.generated_at).format("%d.%m.%Y")
        ),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        3.0,
    );
    layout.text_block(
        &format!(
            "{}: {patient_line}",
            treatment_plan_label("patient", second_language)
        ),
        12.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    layout.text_block(
        &format!(
            "{}: {}",
            treatment_plan_label("birth_date", second_language),
            birth_date
        ),
        12.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        2.0,
    );
    layout.text_block(
        &format!(
            "{}: {} · {}: {}",
            translated_label(&context.language, "patient_id"),
            context.patient_pid,
            translated_label(&context.language, "order_number"),
            order_number
        ),
        9.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        6.0,
    );

    if let Some(introduction) = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            translated_label(&context.language, "intro_heading"),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            2.0,
            2.0,
        );
        layout.text_block(
            introduction,
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            4.0,
        );
    }

    for (date, items) in grouped_treatment_plan_appointments(context) {
        layout.text_block(
            &treatment_plan_day_heading(
                date,
                &context.language,
                context.weekday_second_language.as_deref(),
            ),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Primary,
            3.0,
            2.0,
        );
        for note in treatment_plan_day_notes(&items) {
            layout.text_block(
                &note,
                11.5,
                true,
                0.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.5,
            );
        }

        for item in items {
            let time = treatment_plan_time(item);
            let line = treatment_plan_printed_line(item, context);
            layout.text_block(
                &if time.is_empty() {
                    line
                } else {
                    format!("{time}  {line}")
                },
                11.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );
            layout.spacer(1.0);
        }
    }

    if !context.text_blocks.is_empty()
        || context
            .closing_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_some()
        || context
            .treatment_plan_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_some()
    {
        layout.text_block(
            &treatment_plan_label("notes", second_language),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            4.0,
            2.0,
        );

        for block in &context.text_blocks {
            layout.text_block(
                &format!("- {block}"),
                10.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );
        }
        if let Some(treatment_plan_note) = context
            .treatment_plan_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            layout.text_block(
                &format!(
                    "- {}: {}",
                    translated_label(&context.language, "treatment_plan_note"),
                    treatment_plan_note
                ),
                10.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );
        }
        if let Some(closing) = context
            .closing_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            layout.text_block(
                &format!("- {closing}"),
                10.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );
        }
    }

    if context.machine_translated {
        layout.text_block(
            treatment_plan_machine_translation_note(second_language),
            9.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            4.0,
            1.0,
        );
    }

    let pages = layout.finish();
    let mut save_warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    Ok(document
        .with_pages(pages)
        .save(&save_options, &mut save_warnings))
}

pub fn medication_summary_dosage_form(raw: &str, language: &str) -> String {
    medication_labels::dosage_form_label(raw, language == "ru")
}

pub fn build_medication_summary_html(context: &GeneratedMedicationSummaryContext) -> String {
    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{} {}",
            translated_label(&context.language, "medication_title"),
            context.patient_name
        )
    });
    let intro = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let closing = context
        .closing_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let render_section = |medication_type: &str| {
        let items = context
            .medications
            .iter()
            .filter(|item| normalized_medication_type(&item.medication_type) == medication_type)
            .collect::<Vec<_>>();
        if items.is_empty() {
            return String::new();
        }

        let mut markup = format!(
            "<section class=\"day\"><h2>{}</h2><div class=\"entries\">",
            escape_html(medication_heading(&context.language, medication_type))
        );
        for item in items {
            let has_trade_name = !item.trade_name.trim().is_empty();
            let ingredient = item
                .ingredient
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let dose = format_medication_dose(item);
            let schedule = item
                .schedule
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let dosage_form = item
                .dosage_form
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let reason = item
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let prescribing_doctor = item
                .prescribing_doctor
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let since = item
                .since
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let expiry_date = item
                .expiry_date
                .map(|value| value.format("%d.%m.%Y").to_string());
            let note = item
                .note
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let source_label = item
                .source_case_reason
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!("{} · {}", item.source_case_id, value))
                .unwrap_or_else(|| item.source_case_id.clone());

            let mut meta = Vec::new();
            if has_trade_name && let Some(ingredient) = ingredient {
                meta.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "ingredient"),
                    escape_html(ingredient)
                ));
            }
            if let Some(dose) = dose.as_deref() {
                meta.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "dose"),
                    escape_html(dose)
                ));
            }
            if let Some(schedule) = schedule {
                meta.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "schedule"),
                    escape_html(schedule)
                ));
            }
            if let Some(dosage_form) = dosage_form {
                meta.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "dosage_form"),
                    escape_html(&medication_summary_dosage_form(
                        dosage_form,
                        &context.language
                    ))
                ));
            }

            let mut secondary = Vec::new();
            if let Some(reason) = reason {
                secondary.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "medication_reason"),
                    escape_html(reason)
                ));
            }
            if let Some(prescribing_doctor) = prescribing_doctor {
                secondary.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "prescribed_by"),
                    escape_html(prescribing_doctor)
                ));
            }
            if let Some(since) = since {
                secondary.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "since"),
                    escape_html(since)
                ));
            }
            if let Some(expiry_date) = expiry_date.as_deref() {
                secondary.push(format!(
                    "{}: {}",
                    translated_label(&context.language, "expiry_date"),
                    escape_html(expiry_date)
                ));
            }
            secondary.push(format!(
                "{}: {}",
                translated_label(&context.language, "source_case"),
                escape_html(&source_label)
            ));

            markup.push_str(&format!(
                "<article class=\"entry medication-entry\"><div class=\"content\"><div class=\"headline\">{}</div>{}{}{}</div></article>",
                escape_html(if has_trade_name {
                    item.trade_name.trim()
                } else {
                    ingredient.unwrap_or("—")
                }),
                if meta.is_empty() {
                    String::new()
                } else {
                    format!("<div class=\"meta\">{}</div>", meta.join(" · "))
                },
                if secondary.is_empty() {
                    String::new()
                } else {
                    format!("<div class=\"meta secondary\">{}</div>", secondary.join(" · "))
                },
                note
                    .map(|value| {
                        format!(
                            "<div class=\"note\"><span>{}:</span> {}</div>",
                            escape_html(translated_label(&context.language, "medication_note")),
                            escape_html(value)
                        )
                    })
                    .unwrap_or_default()
            ));
        }
        markup.push_str("</div></section>");
        markup
    };

    let medications_markup = {
        let permanent = render_section("permanent");
        let temporary = render_section("temporary");
        if permanent.is_empty() && temporary.is_empty() {
            format!(
                "<p class=\"empty\">{}</p>",
                escape_html(translated_label(&context.language, "no_medications"))
            )
        } else {
            format!("{permanent}{temporary}")
        }
    };

    let note_items = if context.text_blocks.is_empty() && closing.is_none() {
        String::new()
    } else {
        let mut markup = String::from("<section class=\"notes\"><h2>");
        markup.push_str(&escape_html(translated_label(
            &context.language,
            "notes_heading",
        )));
        markup.push_str("</h2><ul>");
        for block in &context.text_blocks {
            markup.push_str(&format!("<li>{}</li>", escape_html(block)));
        }
        if let Some(closing) = closing {
            markup.push_str(&format!("<li>{}</li>", escape_html(closing)));
        }
        markup.push_str("</ul></section>");
        markup
    };

    let patient_title = context
        .patient_title
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("{} ", escape_html(value.trim())))
        .unwrap_or_default();
    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let intro_section = intro
        .map(|value| {
            format!(
                "<section class=\"intro\"><h2>{}</h2><p>{}</p></section>",
                escape_html(translated_label(&context.language, "intro_heading")),
                escape_html(value)
            )
        })
        .unwrap_or_default();

    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\" /><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" /><title>{title}</title><style>
        :root {{ color-scheme: light; }}
        * {{ box-sizing: border-box; }}
        body {{ margin: 0; background: #e8eef5; color: #0f172a; font-family: Georgia, 'Times New Roman', serif; }}
        main {{ max-width: 960px; margin: 0 auto; padding: 28px; }}
        .sheet {{ background: #fff; border-radius: 24px; padding: 32px; box-shadow: 0 18px 60px rgba(15, 23, 42, 0.12); }}
        .badge {{ display: inline-block; border-radius: 999px; background: #dbeafe; color: #1d4ed8; padding: 6px 12px; font: 600 12px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        h1 {{ margin: 18px 0 10px; font-size: 34px; line-height: 1.15; }}
        h2 {{ margin: 0 0 10px; font-size: 18px; line-height: 1.3; }}
        p {{ margin: 0; line-height: 1.6; }}
        .meta-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 14px; margin-top: 22px; }}
        .meta-card {{ border: 1px solid #d7dee7; border-radius: 18px; padding: 14px 16px; background: #f8fafc; }}
        .meta-card .label {{ display: block; margin-bottom: 6px; color: #475569; font: 600 11px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        .intro, .notes {{ margin-top: 24px; padding: 20px 22px; border-radius: 20px; background: #f8fafc; border: 1px solid #d7dee7; }}
        .notes ul {{ margin: 0; padding-left: 22px; }}
        .notes li + li {{ margin-top: 10px; }}
        .day {{ margin-top: 28px; padding-top: 20px; border-top: 1px solid #e2e8f0; }}
        .entries {{ display: grid; gap: 14px; }}
        .entry {{ padding: 16px 18px; border-radius: 18px; background: #f8fafc; border: 1px solid #d7dee7; }}
        .headline {{ font-weight: 700; font-size: 18px; line-height: 1.35; }}
        .meta {{ margin-top: 8px; color: #475569; font: 500 13px/1.5 Arial, sans-serif; }}
        .meta.secondary {{ color: #334155; }}
        .note {{ margin-top: 10px; color: #334155; font: 400 14px/1.55 Arial, sans-serif; }}
        .note span {{ font-weight: 700; }}
        .footer {{ margin-top: 28px; color: #64748b; font: 500 12px/1.5 Arial, sans-serif; }}
        .empty {{ margin-top: 18px; color: #64748b; font: 500 15px/1.5 Arial, sans-serif; }}
        @media print {{
          body {{ background: #fff; }}
          main {{ max-width: none; padding: 0; }}
          .sheet {{ box-shadow: none; border-radius: 0; padding: 0; }}
        }}
        </style></head><body><main><div class=\"sheet\"><div class=\"badge\">{draft_badge}</div><h1>{title}</h1><div class=\"meta-grid\">
        <div class=\"meta-card\"><span class=\"label\">{created_on}</span><strong>{created_value}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{patient_id_label}</span><strong>{patient_pid}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{birth_date_label}</span><strong>{birth_date}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">Scope</span><strong>{scope_note}</strong></div>
        </div>
        <div class=\"meta-grid\">
        <div class=\"meta-card\"><span class=\"label\">Patient</span><strong>{patient_title}{patient_name}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">Template</span><strong>{auto_name}</strong></div>
        </div>
        {intro_section}
        <section class=\"day\"><h2>{medication_heading}</h2></section>
        {medications_markup}
        {note_items}
        <div class=\"footer\">{generated_footer}: {generated_at}</div>
        </div></main></body></html>",
        lang = escape_html(&context.language),
        title = escape_html(&title),
        draft_badge = escape_html(translated_label(&context.language, "draft_badge")),
        created_on = escape_html(translated_label(&context.language, "created_on")),
        created_value = escape_html(&app_time::local(context.generated_at).format("%d.%m.%Y").to_string()),
        patient_id_label = escape_html(translated_label(&context.language, "patient_id")),
        patient_pid = escape_html(&context.patient_pid),
        birth_date_label = escape_html(translated_label(&context.language, "birth_date")),
        birth_date = escape_html(&birth_date),
        scope_note = escape_html(&context.scope_note),
        patient_title = patient_title,
        patient_name = escape_html(&context.patient_name),
        auto_name = escape_html(&context.auto_name),
        intro_section = intro_section,
        medication_heading = escape_html(translated_label(&context.language, "medication_heading")),
        medications_markup = medications_markup,
        note_items = note_items,
        generated_footer = escape_html(translated_label(&context.language, "generated_footer")),
        generated_at = escape_html(&context.generated_at.to_rfc3339()),
    )
}

pub fn build_medication_summary_pdf(
    context: &GeneratedMedicationSummaryContext,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let mut document = PdfDocument::new(&context.auto_name);
    let (regular_handle, bold_handle) = add_unicode_pdf_fonts(&mut document)?;

    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{} {}",
            translated_label(&context.language, "medication_title"),
            context.patient_name
        )
    });
    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let patient_line = match context
        .patient_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(title_prefix) => format!("{title_prefix} {}", context.patient_name),
        None => context.patient_name.clone(),
    };

    let mut layout = legal_document_pdf_layout(
        document_reference,
        &context.agency,
        regular_handle,
        bold_handle,
    );

    layout.text_block(
        translated_label(&context.language, "draft_badge"),
        10.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Primary,
        0.0,
        4.0,
    );
    layout.text_block(
        &title,
        22.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        6.0,
    );
    layout.text_block(
        &format!(
            "{}: {}",
            translated_label(&context.language, "created_on"),
            app_time::local(context.generated_at).format("%d.%m.%Y")
        ),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.0,
    );
    layout.text_block(
        &format!(
            "{}: {}",
            translated_label(&context.language, "patient_id"),
            context.patient_pid
        ),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.0,
    );
    layout.text_block(
        &format!(
            "{}: {}",
            translated_label(&context.language, "birth_date"),
            birth_date
        ),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.0,
    );
    layout.text_block(
        &context.scope_note,
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        4.0,
    );
    layout.text_block(
        &format!("Patient: {patient_line}"),
        12.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        6.0,
    );

    if let Some(introduction) = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            translated_label(&context.language, "intro_heading"),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            2.0,
            2.0,
        );
        layout.text_block(
            introduction,
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            4.0,
        );
    }

    layout.text_block(
        translated_label(&context.language, "medication_heading"),
        14.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        2.0,
        4.0,
    );

    for medication_type in ["permanent", "temporary"] {
        let items = context
            .medications
            .iter()
            .filter(|item| normalized_medication_type(&item.medication_type) == medication_type)
            .collect::<Vec<_>>();
        if items.is_empty() {
            continue;
        }

        layout.text_block(
            medication_heading(&context.language, medication_type),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Primary,
            3.0,
            2.0,
        );

        for item in items {
            let has_trade_name = !item.trade_name.trim().is_empty();
            let ingredient = item
                .ingredient
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            layout.text_block(
                if has_trade_name {
                    item.trade_name.trim()
                } else {
                    ingredient.unwrap_or("—")
                },
                11.5,
                true,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );

            let schedule = item
                .schedule
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let dosage_form = item
                .dosage_form
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let reason = item
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let prescribing_doctor = item
                .prescribing_doctor
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let since = item
                .since
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let expiry_date = item
                .expiry_date
                .map(|value| value.format("%d.%m.%Y").to_string());
            let note = item
                .note
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());

            if has_trade_name && let Some(ingredient) = ingredient {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "ingredient"),
                        ingredient
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Muted,
                    0.0,
                    0.8,
                );
            }
            if let Some(dose) = format_medication_dose(item) {
                layout.text_block(
                    &format!("{}: {}", translated_label(&context.language, "dose"), dose),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Muted,
                    0.0,
                    0.8,
                );
            }
            if let Some(schedule) = schedule {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "schedule"),
                        schedule
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Muted,
                    0.0,
                    0.8,
                );
            }
            if let Some(dosage_form) = dosage_form {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "dosage_form"),
                        medication_summary_dosage_form(dosage_form, &context.language)
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Muted,
                    0.0,
                    0.8,
                );
            }
            if let Some(reason) = reason {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "medication_reason"),
                        reason
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    0.8,
                );
            }
            if let Some(prescribing_doctor) = prescribing_doctor {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "prescribed_by"),
                        prescribing_doctor
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    0.8,
                );
            }
            if let Some(since) = since {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "since"),
                        since
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    0.8,
                );
            }
            if let Some(expiry_date) = expiry_date.as_deref() {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "expiry_date"),
                        expiry_date
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    0.8,
                );
            }
            let source_label = item
                .source_case_reason
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!("{} · {}", item.source_case_id, value))
                .unwrap_or_else(|| item.source_case_id.clone());
            layout.text_block(
                &format!(
                    "{}: {}",
                    translated_label(&context.language, "source_case"),
                    source_label
                ),
                10.0,
                false,
                10.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                0.8,
            );
            if let Some(note) = note {
                layout.text_block(
                    &format!(
                        "{}: {}",
                        translated_label(&context.language, "medication_note"),
                        note
                    ),
                    10.0,
                    false,
                    10.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    1.0,
                );
            }
            layout.spacer(1.0);
        }
    }

    if !context.text_blocks.is_empty()
        || context
            .closing_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_some()
    {
        layout.text_block(
            translated_label(&context.language, "notes_heading"),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            4.0,
            2.0,
        );

        for block in &context.text_blocks {
            layout.text_block(
                &format!("- {block}"),
                10.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );
        }
        if let Some(closing) = context
            .closing_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            layout.text_block(
                &format!("- {closing}"),
                10.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                1.0,
            );
        }
    }

    let pages = layout.finish();
    let mut save_warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    Ok(document
        .with_pages(pages)
        .save(&save_options, &mut save_warnings))
}

pub fn format_sticker_birth_date(value: NaiveDate) -> String {
    value.format("%d.%m.%Y").to_string()
}

pub fn patient_sticker_salutation_line(context: &PatientStickerInput) -> String {
    context.patient_salutation.trim().to_string()
}

pub fn patient_sticker_title_line(context: &PatientStickerInput) -> String {
    let last = context.patient_last_name.trim();
    let first = context.patient_first_name.trim();
    match (last.is_empty(), first.is_empty()) {
        (false, false) => format!("{last}, {first}"),
        (false, true) => last.to_string(),
        (true, false) => first.to_string(),
        (true, true) => context.patient_pid.clone(),
    }
}

pub fn patient_sticker_meta_lines(context: &PatientStickerInput) -> Vec<String> {
    let mut lines = vec![format!(
        "geb. am {}",
        format_sticker_birth_date(context.birth_date)
    )];
    lines.push(format!(
        "KT1: {}",
        context.kt1.as_deref().map(str::trim).unwrap_or_default()
    ));
    lines.push(format!(
        "KT2: {}",
        context.kt2.as_deref().map(str::trim).unwrap_or_default()
    ));
    if let Some(code) = context
        .cost_code
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(code.to_string());
    }
    lines
}

pub fn patient_sticker_agency_line(context: &PatientStickerInput) -> String {
    let name = context.agency.name.trim();
    let care_of = context.agency.care_of.trim();
    let comparable_care_of = normalized_agency_person(care_of).unwrap_or_default();
    let mut parts = Vec::new();
    if !name.is_empty() {
        parts.push(name.to_string());
    }
    if !care_of.is_empty()
        && !name
            .to_lowercase()
            .contains(&comparable_care_of.to_lowercase())
    {
        parts.push(comparable_care_of.to_string());
    }
    for value in [
        context.agency.address.as_deref(),
        context.agency.phone.as_deref(),
        context.agency.email.as_deref(),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            parts.push(value.to_string());
        }
    }
    parts.join("  ·  ")
}

pub fn build_patient_sticker_html(context: &PatientStickerInput) -> String {
    let format = context.format;
    let label_width = (format.width_mm as f32 - 10.0).max(48.0);
    let label_height = (format.height_mm as f32 - 10.0).max(24.0);
    let salutation_line = patient_sticker_salutation_line(context);
    let title_line = patient_sticker_title_line(context);
    let meta_html = patient_sticker_meta_lines(context)
        .iter()
        .map(|line| format!("<div>{}</div>", escape_html(line)))
        .collect::<String>();
    let agency_line = patient_sticker_agency_line(context);
    let salutation_html = if salutation_line.is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"salutation\">{}</div>",
            escape_html(&salutation_line)
        )
    };

    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\" /><title>{title}</title><style>
        @page {{ size: {page_w}mm {page_h}mm; margin: 5mm; }}
        :root {{ color-scheme: light; }}
        * {{ box-sizing: border-box; }}
        html, body {{ margin: 0; padding: 0; width: 100%; min-height: 100%; background: #f3f4f6; font-family: Arial, sans-serif; color: #0f172a; }}
        body {{ display: grid; place-items: center; padding: 6mm; }}
        .label {{ width: {label_w}mm; min-height: {label_h}mm; border: 1px solid #cbd5e1; border-radius: 4mm; background: radial-gradient(circle at top right, rgba(15,23,42,0.06), transparent 42%), linear-gradient(180deg, #ffffff 0%, #f8fafc 100%); padding: 4mm; display: grid; gap: 1.6mm; box-shadow: 0 12px 30px rgba(15, 23, 42, 0.08); }}
        .patient-id {{ font-size: 12pt; font-weight: 700; letter-spacing: 0.04em; }}
        .salutation {{ font-size: {small_size}; color: #334155; }}
        .name {{ font-size: {name_size}; font-weight: 700; line-height: 1.15; }}
        .meta, .agency {{ font-size: {small_size}; line-height: 1.3; color: #334155; }}
        </style></head><body><article class=\"label\"><div class=\"patient-id\">ID: {patient_id}</div>{salutation}<div class=\"name\">{name}</div><div class=\"meta\">{meta}</div><div class=\"agency\">{agency}</div></article></body></html>",
        lang = escape_html(&context.language),
        title = escape_html(&format!("{} {}", context.patient_pid, translated_label(&context.language, "sticker_title"))),
        page_w = format.width_mm,
        page_h = format.height_mm,
        label_w = label_width,
        label_h = label_height,
        name_size = if format.height_mm <= 40 { "11.5pt" } else { "14pt" },
        small_size = if format.height_mm <= 40 { "7.5pt" } else { "8.5pt" },
        patient_id = escape_html(&context.patient_pid),
        salutation = salutation_html,
        name = escape_html(if title_line.is_empty() { &context.patient_pid } else { &title_line }),
        meta = meta_html,
        agency = escape_html(if agency_line.is_empty() { &context.agency.name } else { &agency_line }),
    )
}

pub const PATIENT_STICKER_TOO_MUCH_TEXT: &str =
    "Patient label content does not fit; choose a larger label format";

pub struct PatientStickerLine {
    pub text: String,
    pub size_pt: f32,
    pub bold: bool,
    pub muted: bool,
    pub baseline_mm: f32,
}

pub struct PatientStickerLayout {
    pub margin_mm: f32,
    pub width_mm: f32,
    pub cursor_mm: f32,
    pub lines: Vec<PatientStickerLine>,
}

impl PatientStickerLayout {
    pub fn push(&mut self, text: &str, size_pt: f32, bold: bool, muted: bool, gap_mm: f32) {
        let measure = |line: &str| unicode_text_width_mm(line, size_pt, bold);
        for text in wrap_text_measured(text, self.width_mm, measure) {
            self.lines.push(PatientStickerLine {
                text,
                size_pt,
                bold,
                muted,
                baseline_mm: self.cursor_mm - pt_to_mm(size_pt),
            });
            self.cursor_mm -= pdf_line_height_mm(size_pt, 1.25);
        }
        self.cursor_mm -= gap_mm;
    }
}

pub fn patient_sticker_layout(
    context: &PatientStickerInput,
) -> Result<PatientStickerLayout, &'static str> {
    let compact = context.format.height_mm <= 40;
    let margin_mm = if compact { 2.5 } else { 5.0 };
    let salutation = patient_sticker_salutation_line(context);
    let name = patient_sticker_title_line(context);
    let meta = patient_sticker_meta_lines(context);
    let agency = patient_sticker_agency_line(context);
    for step in 0..=14 {
        let scale = 1.0 - step as f32 * 0.025;
        let id_size = if compact { 10.0 } else { 11.5 } * scale;
        let name_size = if compact { 10.5 } else { 13.0 } * scale;
        let body_size = if compact { 6.5 } else { 7.8 } * scale;
        if body_size < 5.0 {
            break;
        }
        let mut layout = PatientStickerLayout {
            margin_mm,
            width_mm: context.format.width_mm as f32 - 2.0 * margin_mm,
            cursor_mm: context.format.height_mm as f32 - margin_mm,
            lines: Vec::new(),
        };
        layout.push(
            &format!("ID: {}", context.patient_pid),
            id_size,
            true,
            false,
            0.4 * scale,
        );
        layout.push(&salutation, body_size, false, false, 0.0);
        layout.push(&name, name_size, true, false, 0.5 * scale);
        for line in &meta {
            layout.push(line, body_size, false, false, 0.0);
        }
        layout.cursor_mm -= 0.5 * scale;
        layout.push(&agency, body_size, false, true, 0.0);
        if layout.cursor_mm >= margin_mm {
            return Ok(layout);
        }
    }
    Err(PATIENT_STICKER_TOO_MUCH_TEXT)
}

pub fn build_patient_sticker_pdf(context: &PatientStickerInput) -> Result<Vec<u8>, &'static str> {
    let layout = patient_sticker_layout(context)?;
    let mut document = PdfDocument::new(&context.auto_name);
    let (regular_handle, bold_handle) = add_unicode_pdf_fonts(&mut document)?;
    let mut ops = Vec::new();
    for line in &layout.lines {
        append_pdf_text_line(
            &mut ops,
            &line.text,
            layout.margin_mm,
            line.baseline_mm,
            line.size_pt,
            if line.bold {
                &bold_handle
            } else {
                &regular_handle
            },
            if line.muted {
                TreatmentPlanPdfColor::Muted
            } else {
                TreatmentPlanPdfColor::Body
            },
        );
    }
    let mut save_warnings: Vec<PdfWarnMsg> = Vec::new();
    Ok(document
        .with_pages(vec![PdfPage::new(
            Mm(context.format.width_mm as f32),
            Mm(context.format.height_mm as f32),
            ops,
        )])
        .save(&pdf_text_save_options(), &mut save_warnings))
}

pub fn provider_template_body_for_language<'a>(
    template: &'a ProviderDocumentTemplate,
    language: &str,
) -> Option<&'a str> {
    match language {
        "de" => template.body_de.as_deref(),
        _ => None,
    }
}

pub fn translated_provider_template_label(language: &str, key: &str) -> &'static str {
    match (language, key) {
        ("uk", "provider_template_title") => "Шаблон партнера",
        ("uk", "appointment") => "Візит",
        ("uk", "generated_on") => "Згенеровано",
        ("uk", "template_body_missing") => "У шаблоні немає тексту для вибраної мови.",
        ("ru", "provider_template_title") => "Шаблон партнера",
        ("ru", "appointment") => "Визит",
        ("ru", "generated_on") => "Сформировано",
        ("ru", "template_body_missing") => "Для выбранного языка в шаблоне нет текста.",
        ("en", "provider_template_title") => "Partner template",
        ("en", "appointment") => "Appointment",
        ("en", "generated_on") => "Generated on",
        ("en", "template_body_missing") => {
            "This template does not contain text for the selected language."
        }
        (_, "provider_template_title") => "Partnervorlage",
        (_, "appointment") => "Termin",
        (_, "generated_on") => "Erstellt am",
        (_, "template_body_missing") => {
            "Für die ausgewählte Sprache ist kein Vorlagentext hinterlegt."
        }
        _ => "",
    }
}

pub fn apply_provider_template_placeholders(
    body: &str,
    replacements: &BTreeMap<&str, String>,
) -> String {
    let mut rendered = body.to_string();
    for (key, value) in replacements {
        rendered = rendered.replace(&format!("{{{{{key}}}}}"), value);
    }
    rendered
}

pub fn provider_template_paragraphs(text: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    for chunk in text.replace("\r\n", "\n").split("\n\n") {
        let trimmed = chunk.trim();
        if !trimmed.is_empty() {
            paragraphs.push(trimmed.to_string());
        }
    }
    if paragraphs.is_empty() {
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                paragraphs.push(trimmed.to_string());
            }
        }
    }
    paragraphs
}

pub fn build_provider_template_html(context: &GeneratedProviderTemplateContext) -> String {
    let mut meta_items = vec![
        format!(
            "{}: {}",
            escape_html(translated_label(&context.language, "patient_id")),
            escape_html(&context.patient_pid)
        ),
        format!(
            "{}: {}",
            escape_html(translated_label(&context.language, "provider")),
            escape_html(&context.provider_name)
        ),
    ];
    if let Some(doctor_name) = context
        .doctor_name
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        meta_items.push(format!(
            "{}: {}",
            escape_html(translated_label(&context.language, "doctor")),
            escape_html(doctor_name)
        ));
    }
    if let Some(birth_date) = context.birth_date {
        meta_items.push(format!(
            "{}: {}",
            escape_html(translated_label(&context.language, "birth_date")),
            escape_html(&birth_date.to_string())
        ));
    }
    if let Some(order_number) = context
        .order_number
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        meta_items.push(format!(
            "{}: {}",
            escape_html(translated_label(&context.language, "order_number")),
            escape_html(order_number)
        ));
    }
    if let Some(appointment_title) = context
        .appointment_title
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        let mut appointment_parts = Vec::new();
        appointment_parts.push(appointment_title.to_string());
        if let Some(appointment_date) = context.appointment_date {
            appointment_parts.push(appointment_date.to_string());
        }
        if let Some(appointment_time) = context.appointment_time {
            appointment_parts.push(appointment_time.format("%H:%M").to_string());
        }
        meta_items.push(format!(
            "{}: {}",
            escape_html(translated_provider_template_label(
                &context.language,
                "appointment"
            )),
            escape_html(&appointment_parts.join(" · "))
        ));
    }
    if let Some(location) = context
        .location
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        meta_items.push(format!(
            "{}: {}",
            escape_html(translated_label(&context.language, "location")),
            escape_html(location)
        ));
    }

    let body_markup = if context.body_paragraphs.is_empty() {
        format!(
            "<p class=\"empty\">{}</p>",
            escape_html(translated_provider_template_label(
                &context.language,
                "template_body_missing"
            ))
        )
    } else {
        context
            .body_paragraphs
            .iter()
            .map(|paragraph| format!("<p>{}</p>", escape_html(paragraph)))
            .collect::<Vec<_>>()
            .join("")
    };

    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\" /><title>{title}</title><style>
        :root {{ color-scheme: light; }}
        * {{ box-sizing: border-box; }}
        body {{ margin: 0; font-family: Arial, sans-serif; background: linear-gradient(180deg, #f8fafc 0%, #eef2ff 100%); color: #0f172a; }}
        main {{ max-width: 820px; margin: 0 auto; padding: 28px; }}
        article {{ background: white; border: 1px solid #cbd5e1; border-radius: 24px; padding: 28px; box-shadow: 0 20px 60px rgba(15, 23, 42, 0.08); }}
        .eyebrow {{ font-size: 11px; font-weight: 700; letter-spacing: 0.14em; text-transform: uppercase; color: #475569; }}
        h1 {{ margin: 8px 0 0; font-size: 30px; line-height: 1.1; }}
        .description {{ margin: 10px 0 0; font-size: 14px; color: #475569; }}
        .meta {{ display: grid; gap: 8px; margin: 20px 0 24px; padding: 16px; border-radius: 18px; background: #f8fafc; border: 1px solid #e2e8f0; font-size: 13px; color: #334155; }}
        .body {{ display: grid; gap: 14px; font-size: 15px; line-height: 1.68; color: #0f172a; }}
        .body p {{ margin: 0; white-space: pre-wrap; }}
        .empty {{ color: #64748b; font-style: italic; }}
        .footer {{ margin-top: 24px; font-size: 12px; color: #64748b; }}
        </style></head><body><main><article><div class=\"eyebrow\">{eyebrow}</div><h1>{title}</h1>{description}<div class=\"meta\">{meta}</div><div class=\"body\">{body}</div><div class=\"footer\">{footer}</div></article></main></body></html>",
        lang = escape_html(&context.language),
        title = escape_html(&context.title),
        eyebrow = escape_html(translated_provider_template_label(
            &context.language,
            "provider_template_title"
        )),
        description = context.description.as_deref().filter(|value| !value.is_empty()).map(|value| {
            format!("<p class=\"description\">{}</p>", escape_html(value))
        }).unwrap_or_default(),
        meta = meta_items
            .into_iter()
            .map(|value| format!("<div>{value}</div>"))
            .collect::<Vec<_>>()
            .join(""),
        body = body_markup,
        footer = escape_html(&format!(
            "{} {}",
            translated_provider_template_label(&context.language, "generated_on"),
            app_time::local(context.generated_at).format("%d.%m.%Y %H:%M")
        )),
    )
}

pub fn build_provider_template_pdf(
    context: &GeneratedProviderTemplateContext,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let mut document = PdfDocument::new(&context.auto_name);
    let (regular_handle, bold_handle) = add_unicode_pdf_fonts(&mut document)?;

    let mut layout = legal_document_pdf_layout(
        document_reference,
        &context.agency,
        regular_handle,
        bold_handle,
    );

    layout.text_block(
        &context.title,
        21.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Primary,
        0.0,
        3.0,
    );
    if let Some(description) = context
        .description
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            description,
            10.5,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            5.0,
        );
    }

    let patient_line = match context
        .patient_title
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        Some(title) => format!("{title} {}", context.patient_name),
        None => context.patient_name.clone(),
    };
    layout.text_block(
        &patient_line,
        12.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.5,
    );
    layout.text_block(
        &format!(
            "{}: {}",
            translated_label(&context.language, "patient_id"),
            context.patient_pid
        ),
        10.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.0,
    );
    if let Some(birth_date) = context.birth_date {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "birth_date"),
                birth_date
            ),
            10.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }
    layout.text_block(
        &format!(
            "{}: {}",
            translated_label(&context.language, "provider"),
            context.provider_name
        ),
        10.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.0,
    );
    if let Some(doctor_name) = context
        .doctor_name
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "doctor"),
                doctor_name
            ),
            10.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }
    if let Some(order_number) = context
        .order_number
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "order_number"),
                order_number
            ),
            10.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }
    if let Some(appointment_title) = context
        .appointment_title
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        let mut parts = vec![appointment_title.to_string()];
        if let Some(appointment_date) = context.appointment_date {
            parts.push(appointment_date.to_string());
        }
        if let Some(appointment_time) = context.appointment_time {
            parts.push(appointment_time.format("%H:%M").to_string());
        }
        layout.text_block(
            &format!(
                "{}: {}",
                translated_provider_template_label(&context.language, "appointment"),
                parts.join(" · ")
            ),
            10.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }
    if let Some(location) = context
        .location
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "location"),
                location
            ),
            10.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            4.0,
        );
    } else {
        layout.spacer(3.0);
    }

    if context.body_paragraphs.is_empty() {
        layout.text_block(
            translated_provider_template_label(&context.language, "template_body_missing"),
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            0.0,
        );
    } else {
        for paragraph in &context.body_paragraphs {
            layout.text_block(
                paragraph,
                11.0,
                false,
                0.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                3.2,
            );
        }
    }

    let mut save_warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    Ok(document
        .with_pages(layout.finish())
        .save(&save_options, &mut save_warnings))
}
