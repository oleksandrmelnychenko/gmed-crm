use super::*;

use gmed_doc_pdfs::documents::clinical_pdfs as pdf;
use gmed_doc_pdfs::documents::types::{
    PatientStickerAgency, PatientStickerFormat, PatientStickerInput,
};

#[allow(unused_imports)]
pub(super) use pdf::{
    PATIENT_STICKER_TOO_MUCH_TEXT, PatientStickerLayout, PatientStickerLine,
    apply_provider_template_placeholders, build_medication_summary_html,
    build_medication_summary_pdf, build_provider_template_html, build_provider_template_pdf,
    build_treatment_plan_html, build_treatment_plan_pdf, format_sticker_birth_date,
    medication_summary_dosage_form, provider_template_body_for_language,
    provider_template_paragraphs, translated_provider_template_label,
};

fn sticker_input(context: &GeneratedPatientStickerContext) -> PatientStickerInput {
    PatientStickerInput {
        patient_pid: context.patient_pid.clone(),
        patient_title: context.patient_title.clone(),
        patient_salutation: context.patient_salutation.clone(),
        patient_first_name: context.patient_first_name.clone(),
        patient_last_name: context.patient_last_name.clone(),
        birth_date: context.birth_date,
        country_code: context.country_code.clone(),
        insurance_provider: context.insurance_provider.clone(),
        kt1: context.kt1.clone(),
        kt2: context.kt2.clone(),
        cost_code: context.cost_code.clone(),
        agency: PatientStickerAgency {
            name: context.agency.name.clone(),
            care_of: context.agency.care_of.clone(),
            address: context.agency.address.clone(),
            phone: context.agency.phone.clone(),
            email: context.agency.email.clone(),
            website: context.agency.website.clone(),
        },
        format: PatientStickerFormat {
            id: context.format.id,
            label: context.format.label,
            width_mm: context.format.width_mm,
            height_mm: context.format.height_mm,
        },
        auto_name: context.auto_name.clone(),
        language: context.language.clone(),
        generated_at: context.generated_at,
    }
}

#[allow(dead_code)]
pub(super) fn patient_sticker_salutation_line(context: &GeneratedPatientStickerContext) -> String {
    pdf::patient_sticker_salutation_line(&sticker_input(context))
}

#[allow(dead_code)]
pub(super) fn patient_sticker_title_line(context: &GeneratedPatientStickerContext) -> String {
    pdf::patient_sticker_title_line(&sticker_input(context))
}

#[allow(dead_code)]
pub(super) fn patient_sticker_meta_lines(context: &GeneratedPatientStickerContext) -> Vec<String> {
    pdf::patient_sticker_meta_lines(&sticker_input(context))
}

#[allow(dead_code)]
pub(super) fn patient_sticker_agency_line(context: &GeneratedPatientStickerContext) -> String {
    pdf::patient_sticker_agency_line(&sticker_input(context))
}

pub(super) fn build_patient_sticker_html(context: &GeneratedPatientStickerContext) -> String {
    pdf::build_patient_sticker_html(&sticker_input(context))
}

#[allow(dead_code)]
pub(super) fn patient_sticker_layout(
    context: &GeneratedPatientStickerContext,
) -> Result<PatientStickerLayout, &'static str> {
    pdf::patient_sticker_layout(&sticker_input(context))
}

pub(super) fn build_patient_sticker_pdf(
    context: &GeneratedPatientStickerContext,
) -> Result<Vec<u8>, &'static str> {
    pdf::build_patient_sticker_pdf(&sticker_input(context))
}
