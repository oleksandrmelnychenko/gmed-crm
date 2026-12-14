use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use gmed_doc_engine::app_time;
use gmed_doc_engine::order_document_texts;
use gmed_doc_engine::service_description::ServiceDescriptionItem;
use gmed_ops_core::contracting_party::{
    self, ContractingParty, CourtGuardian, PartyKind, Representative,
};
use gmed_shared::money;
use gmed_shared::pep_review::{PepReview, PersonAnswers};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

use super::formatting::{format_eur_decimal, parse_eur_decimal};
use super::pdf_admin_layout::admin_heading;
use super::pdf_layout::TreatmentPlanPdfLayout;
use super::single_order_pdf::{contracting_representative_lines, single_order_party_lines};
use crate::country::german_document_country;

#[derive(Clone, Copy)]
pub struct DocumentTemplateDefinition {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub art: &'static str,
    pub category: &'static str,
    pub default_auto_name: &'static str,
    pub default_status: &'static str,
    pub default_visibility: &'static str,
    pub mime_type: &'static str,
    pub file_extension: &'static str,
    pub is_medical: bool,
    pub languages: &'static [&'static str],
    pub text_block_keys: &'static [&'static str],
}

#[derive(Clone)]
pub struct ProviderDocumentTemplate {
    pub id: Uuid,
    pub provider_id: Uuid,
    pub provider_name: String,
    pub doctor_id: Option<Uuid>,
    pub doctor_name: Option<String>,
    pub label: String,
    pub description: Option<String>,
    pub art: String,
    pub category: String,
    pub default_auto_name: String,
    pub default_status: String,
    pub default_visibility: String,
    pub is_medical: bool,
    pub supported_languages: Vec<String>,
    pub body_de: Option<String>,
}

#[derive(Clone, Copy)]
pub struct TextBlockDefinition {
    pub key: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub de: &'static str,
    pub en: &'static str,
    pub uk: &'static str,
}

#[derive(Clone)]
pub struct GeneratedAppointmentLine {
    pub date: NaiveDate,
    pub time_start: Option<NaiveTime>,
    pub end_date: Option<NaiveDate>,
    pub time_end: Option<NaiveTime>,
    pub kind: TreatmentPlanLineKind,
    pub title: String,
    pub category: Option<String>,
    pub specialization: Option<String>,
    pub patient_plan_text: Option<String>,
    pub patient_preparation_note: Option<String>,
    pub private_names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreatmentPlanLineKind {
    MedicalVisit,
    OtherAppointment,
    ConciergeService(&'static str),
}

#[derive(Clone)]
pub struct GeneratedMedicationLine {
    pub trade_name: String,
    pub ingredient: Option<String>,
    pub dose: Option<String>,
    pub dose_unit: Option<String>,
    pub schedule: Option<String>,
    pub dosage_form: Option<String>,
    pub unit: Option<String>,
    pub note: Option<String>,
    pub reason: Option<String>,
    pub since: Option<String>,
    pub expiry_date: Option<NaiveDate>,
    pub prescribing_doctor: Option<String>,
    pub medication_type: String,
    pub source_case_id: String,
    pub source_case_reason: Option<String>,
}

pub struct GeneratedTreatmentPlanContext {
    pub patient_pid: String,
    pub patient_name: String,
    pub patient_title: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub order_number: Option<String>,
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub introduction: Option<String>,
    pub closing_note: Option<String>,
    pub treatment_plan_note: Option<String>,
    pub weekday_second_language: Option<String>,
    pub machine_translated: bool,
    pub appointments: Vec<GeneratedAppointmentLine>,
    pub text_blocks: Vec<String>,
    pub agency: AgencyContractSettings,
    pub generated_at: chrono::DateTime<chrono::Utc>,
}

pub struct GeneratedMedicationSummaryContext {
    pub patient_pid: String,
    pub patient_name: String,
    pub patient_title: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub introduction: Option<String>,
    pub closing_note: Option<String>,
    pub scope_note: String,
    pub medications: Vec<GeneratedMedicationLine>,
    pub text_blocks: Vec<String>,
    pub agency: AgencyContractSettings,
    pub generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone)]
pub struct GeneratedContractLineItem {
    pub description_items: Option<Vec<ServiceDescriptionItem>>,
    pub localized_sections: Vec<(String, String)>,
    pub description: String,
    pub quantity: String,
    pub unit_price: String,
    pub line_gross: String,
    pub vat_rate: Option<String>,
    pub is_cost_passthrough: bool,
    pub notes: Option<String>,
    pub tax_profile_id: Option<Uuid>,
    pub vat_category: Option<String>,
    pub exemption_reason: Option<String>,
}

#[allow(dead_code)]
pub struct GeneratedFrameworkContractContext {
    pub patient_pid: String,
    pub patient_name: String,
    pub patient_title: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub patient_address: Option<String>,
    pub patient_email: Option<String>,
    pub patient_phone: Option<String>,
    pub patient_salutation: Option<String>,
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub introduction: Option<String>,
    pub closing_note: Option<String>,
    pub agency: AgencyContractSettings,
    pub party_sign_place: Option<String>,
    pub party_sign_date: Option<NaiveDate>,
    pub agency_sign_place: Option<String>,
    pub agency_sign_date: Option<NaiveDate>,
    pub effective_date: Option<NaiveDate>,
    pub cost_threshold: Option<String>,
    pub order_sequence: i64,
    pub extra_release_recipients: Option<String>,
    pub contract_number: String,
    pub contract_status: String,
    pub valid_from: Option<NaiveDate>,
    pub signed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub order_number: Option<String>,
    pub quote_number: Option<String>,
    pub quote_valid_until: Option<NaiveDate>,
    pub quote_total_net: Option<String>,
    pub quote_total_vat: Option<String>,
    pub quote_total_gross: Option<String>,
    pub quote_notes: Option<String>,
    pub conditions: Vec<(String, String)>,
    pub line_items: Vec<GeneratedContractLineItem>,
    pub text_blocks: Vec<String>,
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub contracting: ContractingDoc,
}

pub struct GeneratedVisaInvitationContext {
    pub patient_pid: String,
    pub patient_name: String,
    pub patient_title: Option<String>,
    pub patient: DocPartyBlock,
    pub birth_date: Option<NaiveDate>,
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub introduction: Option<String>,
    pub closing_note: Option<String>,
    pub agency: AgencyContractSettings,
    pub nationality: Option<String>,
    pub residence_country: Option<String>,
    pub passport_number: Option<String>,
    pub passport_valid_until: Option<NaiveDate>,
    pub recipient_block: Option<String>,
    pub clinics: Vec<ClinicInput>,
    pub contact_phones: Option<String>,
    pub sign_place: Option<String>,
    pub sign_date: Option<NaiveDate>,
    pub provider_name: Option<String>,
    pub doctor_name: Option<String>,
    pub appointment_title: Option<String>,
    pub appointment_date: Option<NaiveDate>,
    pub appointment_time: Option<NaiveTime>,
    pub location: Option<String>,
    pub order_number: Option<String>,
    pub generated_at: chrono::DateTime<chrono::Utc>,
}

pub struct GeneratedProviderTemplateContext {
    pub patient_pid: String,
    pub patient_name: String,
    pub patient_title: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub language: String,
    pub auto_name: String,
    pub title: String,
    pub description: Option<String>,
    pub provider_name: String,
    pub doctor_name: Option<String>,
    pub appointment_title: Option<String>,
    pub appointment_date: Option<NaiveDate>,
    pub appointment_time: Option<NaiveTime>,
    pub location: Option<String>,
    pub order_number: Option<String>,
    pub body_paragraphs: Vec<String>,
    pub agency: AgencyContractSettings,
    pub generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Default)]
pub struct DocPartyBlock {
    pub name: String,
    pub title: Option<String>,
    pub salutation: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
}

#[allow(dead_code)]
impl DocPartyBlock {
    pub fn payer_fingerprint(&self) -> String {
        let mut snapshot = json!({
            "name": self.name, "birth_date": self.birth_date, "street": self.street,
            "zip": self.zip, "city": self.city, "country": self.country,
            "email": self.email, "phone": self.phone,
        });
        if let Some(supplement) = self
            .address_supplement
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            snapshot["address_supplement"] = json!(supplement);
        }
        sha256_hex(snapshot.to_string().as_bytes())
    }

    pub fn address_lines(&self) -> Vec<String> {
        let text = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let locality = [text(&self.zip), text(&self.city)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        [
            text(&self.address_supplement),
            text(&self.street),
            (!locality.is_empty()).then_some(locality),
            text(&self.country).map(|country| german_document_country(&country)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub fn address_line(&self) -> Option<String> {
        let supplement = self
            .address_supplement
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let street = self
            .street
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let city = {
            let zip = self.zip.as_deref().map(str::trim).filter(|v| !v.is_empty());
            let city = self
                .city
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty());
            match (zip, city) {
                (Some(zip), Some(city)) => Some(format!("{zip} {city}")),
                (Some(zip), None) => Some(zip.to_string()),
                (None, Some(city)) => Some(city.to_string()),
                (None, None) => None,
            }
        };
        let country = self
            .country
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(german_document_country);
        let parts: Vec<String> = [
            supplement.map(ToOwned::to_owned),
            street.map(ToOwned::to_owned),
            city,
            country,
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" | "))
        }
    }

    pub fn name_with_title(&self) -> String {
        match self
            .title
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(title) => format!("{title} {}", self.name).trim().to_string(),
            None => self.name.clone(),
        }
    }

    pub fn clean_salutation(&self) -> Option<&str> {
        self.salutation
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
    }

    pub fn address_salutation(&self) -> Option<&str> {
        if contracting_party::is_minor_on(self.birth_date, app_time::today()) {
            return None;
        }
        self.clean_salutation()
    }

    pub fn name_with_salutation(&self) -> String {
        match self.address_salutation() {
            Some(salutation) => format!("{salutation} {}", self.name).trim().to_string(),
            None => self.name.clone(),
        }
    }

    pub fn name_with_salutation_declined(&self) -> String {
        match self.address_salutation() {
            Some("Herr") => format!("Herrn {}", self.name).trim().to_string(),
            _ => self.name_with_salutation(),
        }
    }

    pub fn name_last_comma_first(&self) -> String {
        let first = self
            .first_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let last = self
            .last_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        match (last, first) {
            (Some(last), Some(first)) => format!("{last}, {first}"),
            (Some(last), None) => last.to_string(),
            _ => {
                let trimmed = self.name.trim();
                match trimmed.rsplit_once(' ') {
                    Some((first, last)) => format!("{}, {}", last.trim(), first.trim()),
                    None => trimmed.to_string(),
                }
            }
        }
    }
}

#[derive(Clone, Default)]
#[allow(dead_code)]
pub struct AgencyContractSettings {
    pub name: String,
    pub care_of: Option<String>,
    pub principal_birth_date: Option<NaiveDate>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    pub privacy_email: Option<String>,
    pub sign_place: String,
    pub data_system_name: String,
    pub data_controller_statement: String,
    pub data_processor_notice: Option<String>,
    pub bank_holder: Option<String>,
    pub bank_name: Option<String>,
    pub bank_swift: Option<String>,
    pub bank_iban: Option<String>,
}

#[allow(dead_code)]
pub struct GeneratedSingleOrderContext {
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub patient_pid: String,
    pub party: DocPartyBlock,
    pub agency: AgencyContractSettings,
    pub order_number: String,
    pub contract_number: Option<String>,
    pub order_sequence: i64,
    pub order_date: Option<NaiveDate>,
    pub document_date: Option<NaiveDate>,
    pub contract_date: Option<NaiveDate>,
    pub specialties: Option<String>,
    pub examination_purpose: Option<String>,
    pub treatment_purpose: Option<String>,
    pub order_components: Option<String>,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub payer: Option<DocPartyBlock>,
    pub quote_number: Option<String>,
    pub line_items: Vec<GeneratedContractLineItem>,
    pub total_net: Option<String>,
    pub total_vat: Option<String>,
    pub total_gross: Option<String>,
    pub party_sign_place: Option<String>,
    pub party_sign_date: Option<NaiveDate>,
    pub agency_sign_place: Option<String>,
    pub agency_sign_date: Option<NaiveDate>,
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub contracting: ContractingDoc,
    pub has_flat_fee: bool,
}

#[allow(dead_code)]
pub struct GeneratedCostCoverageContext {
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub patient: DocPartyBlock,
    pub payer: DocPartyBlock,
    pub agency: AgencyContractSettings,
    pub order_number: String,
    pub order_sequence: i64,
    pub order_date: Option<NaiveDate>,
    pub document_date: Option<NaiveDate>,
    pub contract_date: Option<NaiveDate>,
    pub quote_number: Option<String>,
    pub line_items: Vec<GeneratedContractLineItem>,
    pub service_catalog: Vec<(String, String)>,
    pub total_net: Option<String>,
    pub total_vat: Option<String>,
    pub total_gross: Option<String>,
    pub payer_sign_place: Option<String>,
    pub payer_sign_date: Option<NaiveDate>,
    pub agency_sign_place: Option<String>,
    pub agency_sign_date: Option<NaiveDate>,
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub contracting: ContractingDoc,
}

#[allow(dead_code)]
pub struct GeneratedCostEstimateContext {
    pub language: String,
    pub auto_name: String,
    pub title_override: Option<String>,
    pub patient: DocPartyBlock,
    pub patient_pid: String,
    pub order_number: Option<String>,
    pub estimate_date: Option<NaiveDate>,
    pub line_items: Vec<GeneratedContractLineItem>,
    pub total_range: Option<String>,
    pub agency: AgencyContractSettings,
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub contracting: ContractingDoc,
}

pub struct GeneratedAppointmentConfirmationContext {
    pub language: String,
    pub title_override: Option<String>,
    pub doc_id: Option<String>,
    pub patient: DocPartyBlock,
    pub passport_number: Option<String>,
    pub passport_valid_until: Option<NaiveDate>,
    pub recipient_block: Option<String>,
    pub clinics: Vec<ClinicInput>,
    pub first_examination: Option<NaiveDate>,
    pub examination_weeks: Option<String>,
    pub continuation_statement: Option<String>,
    pub contact_phones: Option<String>,
    pub agency: AgencyContractSettings,
    pub sign_place: Option<String>,
    pub sign_date: Option<NaiveDate>,
    pub generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Default)]
pub struct CostEstimateQuoteTerms {
    pub valid_until: Option<NaiveDate>,
    pub client_note: Option<String>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct DocumentBindingOverrides {
    pub party_address_supplement: Option<String>,
    pub party_street: Option<String>,
    pub party_zip: Option<String>,
    pub party_city: Option<String>,
    pub party_country: Option<String>,
    pub party_email: Option<String>,
    pub party_phone: Option<String>,
    pub payer_name: Option<String>,
    pub payer_salutation: Option<String>,
    pub payer_birth_date: Option<NaiveDate>,
    pub payer_address_supplement: Option<String>,
    pub payer_street: Option<String>,
    pub payer_zip: Option<String>,
    pub payer_city: Option<String>,
    pub payer_country: Option<String>,
    pub payer_email: Option<String>,
    pub bank_holder: Option<String>,
    pub bank_name: Option<String>,
    pub bank_swift: Option<String>,
    pub bank_iban: Option<String>,
    pub contract_date: Option<NaiveDate>,
    pub order_number: Option<String>,
    pub order_sequence: Option<i64>,
    pub order_date: Option<NaiveDate>,
    pub quote_number: Option<String>,
    pub doc_id: Option<String>,
    pub sign_place: Option<String>,
    pub sign_date: Option<NaiveDate>,
    pub party_sign_place: Option<String>,
    pub party_sign_date: Option<NaiveDate>,
    pub agency_sign_place: Option<String>,
    pub agency_sign_date: Option<NaiveDate>,
    pub payer_sign_place: Option<String>,
    pub payer_sign_date: Option<NaiveDate>,
    pub cost_threshold: Option<String>,
    pub order_components: Option<String>,
    pub examination_purpose: Option<String>,
    pub treatment_purpose: Option<String>,
    pub specialties: Option<String>,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub estimate_total: Option<String>,
    #[serde(default)]
    pub service_lines: Vec<ServiceLineInput>,
    pub passport_number: Option<String>,
    pub passport_valid_until: Option<NaiveDate>,
    #[serde(default)]
    pub clinics: Vec<ClinicInput>,
    pub examination_weeks: Option<String>,
    pub continuation_statement: Option<String>,
    pub recipient_block: Option<String>,
    pub contact_phones: Option<String>,
    pub kt1: Option<String>,
    pub kt2: Option<String>,
    pub cost_code: Option<String>,
    pub child_name: Option<String>,
    pub child_birth_date: Option<NaiveDate>,
    pub child_address: Option<String>,
    pub guardian_name: Option<String>,
    pub guardian_label: Option<String>,
    pub guardian_birth_date: Option<NaiveDate>,
    pub guardian_address: Option<String>,
    pub guardian2_name: Option<String>,
    pub guardian2_label: Option<String>,
    pub guardian2_birth_date: Option<NaiveDate>,
    pub extra_release_recipients: Option<String>,
    #[serde(default)]
    pub aml_enhanced_due_diligence: Option<AmlEnhancedDueDiligenceBindings>,
    #[serde(default)]
    pub gwg_identification: Option<GwgIdentificationBindings>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GwgIdentificationBindings {
    pub subject: Option<String>,
}

#[derive(Default, Clone)]
pub struct GwgSheetActingPerson {
    pub role: &'static str,
    pub legal_guardian: bool,
    pub name: String,
    pub birth_date: Option<NaiveDate>,
    pub address: Option<String>,
    pub identity_document: Option<String>,
    pub identity_document_valid_until: Option<NaiveDate>,
    pub identity_document_on_file: bool,
    pub authority_on_file: bool,
}

#[derive(Debug, Default, Clone)]
pub struct GwgPaymentRoute {
    pub method: Option<String>,
    pub details: Option<String>,
    pub account_country: Option<String>,
    pub account_holder: Option<String>,
    pub bank_name: Option<String>,
    pub via_third_party: Option<bool>,
    pub via_third_party_details: Option<String>,
    pub flags: Vec<&'static str>,
    pub answered_by_payer: bool,
}

impl GwgPaymentRoute {
    pub fn label(&self) -> &'static str {
        if self.answered_by_payer {
            "Angaben zum Zahlungsweg (Angaben der zahlenden Person)"
        } else {
            "Angaben zum Zahlungsweg (Patientenformular, Abschnitt „Rechnung und Zahlung“)"
        }
    }

    pub fn line(&self) -> String {
        let method = self.method.as_deref().map(|method| match method {
            "bank_transfer" => "Überweisung".to_string(),
            "card" => "Kartenzahlung".to_string(),
            "cash" => "Barzahlung".to_string(),
            "crypto" => "Kryptowährung".to_string(),
            "other" => match self.details.as_deref().map(str::trim) {
                Some(details) if !details.is_empty() => {
                    format!("Sonstiger Zahlungsweg: {details}")
                }
                _ => "Sonstiger Zahlungsweg".to_string(),
            },
            other => other.to_string(),
        });
        let value = |label: &str, value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!("{label}{value}"))
        };
        let parts = [
            method,
            self.account_country
                .as_deref()
                .map(|code| format!("Konto in {}", german_document_country(code))),
            value("Kontoinhaber/in: ", self.account_holder.as_deref()),
            value("Bank: ", self.bank_name.as_deref()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        if parts.is_empty() {
            "keine Angabe".to_string()
        } else {
            parts.join(" · ")
        }
    }

    pub fn third_party_line(&self) -> String {
        match self.via_third_party {
            Some(true) => match self.via_third_party_details.as_deref().map(str::trim) {
                Some(details) if !details.is_empty() => format!("ja – {details}"),
                _ => "ja".to_string(),
            },
            Some(false) => "nein".to_string(),
            None => "keine Angabe".to_string(),
        }
    }

    pub fn hint(&self) -> Option<String> {
        let labels = self
            .flags
            .iter()
            .map(|flag| match *flag {
                "cash_payment" => "Barzahlung",
                "crypto_payment" => "Kryptowährung",
                "other_method" => "sonstiger Zahlungsweg",
                "third_party_payment" => "Zahlung über Dritte",
                other => other,
            })
            .collect::<Vec<_>>();
        (!labels.is_empty()).then(|| format!("{} – gesonderte Prüfung", labels.join(" / ")))
    }
}

#[derive(Default, Clone)]
pub struct GwgIdentificationSheet {
    pub role: &'static str,
    pub first_name: String,
    pub last_name: String,
    pub birth_date: Option<NaiveDate>,
    pub birth_place: Option<String>,
    pub birth_country: Option<String>,
    pub citizenships: Vec<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub identity_document_type: Option<String>,
    pub identity_document_number: Option<String>,
    pub identity_document_authority: Option<String>,
    pub identity_document_country: Option<String>,
    pub identity_document_issued_on: Option<NaiveDate>,
    pub identity_document_valid_until: Option<NaiveDate>,
    pub identity_document_on_file: bool,
    pub qualified_signature: Option<(NaiveDate, bool)>,
    pub own_account_payment_confirmed_on: Option<NaiveDate>,
    pub payment_route: Option<GwgPaymentRoute>,
    pub acting_persons: Vec<GwgSheetActingPerson>,
    pub treated_person: Option<String>,
    pub acts_for_adult: bool,
    pub legal_guardian: bool,
    pub also_payer: bool,
    pub other_representatives: Vec<String>,
    pub authority_on_file: bool,
    pub acts_on_own_account: Option<bool>,
    pub beneficial_owner_name: Option<String>,
    pub beneficial_owner_note: Option<String>,
    pub beneficial_owner_measures: Option<String>,
    pub third_party_payer: Option<String>,
    pub funds_source: Option<String>,
    pub increased_risk: bool,
    pub politically_exposed: bool,
    pub high_risk_third_country: bool,
    pub unusual_transaction: bool,
    pub person_answers: PersonAnswers,
    pub pep_review: PepReview,
    pub risk_level: Option<i16>,
    pub review_open: bool,
    pub reviewer_name: String,
    pub review_date: NaiveDate,
}

impl GwgIdentificationSheet {
    pub fn gmed_review_line(&self) -> String {
        if self.pep_review.reviewed() {
            return self.pep_review.line();
        }
        let claims = self.person_answers.pep_self == Some(true)
            || self.person_answers.pep_related == Some(true)
            || self.person_answers.sanctions_links == Some(true);
        match self.risk_level {
            Some(level)
                if !self.review_open
                    && !claims
                    && !self.increased_risk
                    && !self.politically_exposed
                    && !self.high_risk_third_country
                    && !self.unusual_transaction =>
            {
                format!(
                    "Risikostufe {level} – keine erhöhten Risiken (Risikobewertung, Stand {})",
                    self.review_date.format("%d.%m.%Y")
                )
            }
            _ => "noch nicht geprüft".to_string(),
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct GwgIdentityDocument<'a> {
    pub kind: Option<&'a str>,
    pub number: Option<&'a str>,
    pub authority: Option<&'a str>,
    pub country: Option<&'a str>,
    pub issued_on: Option<NaiveDate>,
    pub valid_until: Option<NaiveDate>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PaperIdentityNotes {
    pub kind: Option<String>,
    pub number: Option<String>,
    pub country: Option<String>,
    pub valid_until: Option<NaiveDate>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AmlEnhancedDueDiligenceBindings {
    pub risk_tier: Option<String>,
    #[serde(default)]
    pub triggered_countries: Vec<String>,
    pub internal_risk_analysis: bool,
    pub individual_review: bool,
    pub risk_reason: Option<String>,
    pub asset_origin: Option<String>,
    #[serde(default)]
    pub asset_origin_evidence: Vec<AmlAssetOriginEvidence>,
    pub pep_contract_partner: bool,
    pub pep_beneficial_owner: bool,
    pub pep_office_function: Option<String>,
    pub pep_asset_origin: Option<String>,
    #[serde(default)]
    pub sanctions_links: Option<String>,
    pub high_risk_country_transaction: bool,
    pub high_risk_country_resident: bool,
    pub affected_third_country: Option<String>,
    pub additional_contract_partner_info: Option<String>,
    pub additional_beneficial_owner_info: Option<String>,
    pub intended_business_relationship_info: Option<String>,
    pub contract_partner_asset_info: Option<String>,
    pub beneficial_owner_asset_info: Option<String>,
    pub transaction_reasons: Option<String>,
    pub planned_asset_use: Option<String>,
    pub manager_approval_name: Option<String>,
    pub unusual_complex_or_large: bool,
    pub unusual_pattern: bool,
    pub no_lawful_purpose: bool,
    pub investigation_results: Option<String>,
    pub continuous_monitoring: Option<String>,
    pub additional_measures: Option<String>,
    pub reviewer_name: Option<String>,
    pub review_date: Option<NaiveDate>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AmlAssetOriginEvidence {
    pub document_id: Uuid,
    #[serde(default)]
    pub filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploaded_on: Option<NaiveDate>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct ServiceLineInput {
    #[serde(default)]
    pub description_items: Option<Vec<ServiceDescriptionItem>>,
    pub description: String,
    #[serde(default)]
    pub fee: Option<String>,
    #[serde(default)]
    pub quantity: Option<String>,
    #[serde(default)]
    pub line_total: Option<String>,
    #[serde(default)]
    pub vat_rate: Option<String>,
    #[serde(default)]
    pub is_cost_passthrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_profile_id: Option<Uuid>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_price: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discount_percent: Option<Value>,
}

impl ServiceLineInput {
    pub fn discounted_texts(&self) -> Result<Option<(String, String)>, &'static str> {
        let discount = money::discount_percent_input(self.discount_percent.as_ref())?;
        if discount <= Decimal::ZERO {
            return Ok(None);
        }
        if self.is_cost_passthrough == Some(true) {
            return Err("A pass-through cost cannot have a discount");
        }
        let price = match self.unit_price.as_ref() {
            Some(Value::String(text)) => parse_eur_decimal(text),
            Some(Value::Number(number)) => number.to_string().parse::<Decimal>().ok(),
            _ => None,
        }
        .filter(|price| *price >= Decimal::ZERO)
        .ok_or("A discounted service line needs its unit price")?;
        let quantity = self
            .quantity
            .as_deref()
            .and_then(|text| text.split_whitespace().next())
            .and_then(parse_eur_decimal)
            .filter(|quantity| *quantity > Decimal::ZERO)
            .ok_or("A discounted service line needs its quantity")?;
        let price = money::round_cents(price);
        let net = money::line_list_net(quantity, price)
            - money::line_discount_amount(quantity, price, discount);
        Ok(Some((
            order_document_texts::discounted_line_price_label_de(
                price,
                "EUR",
                self.unit.as_deref().unwrap_or_default(),
                discount,
                Some(quantity),
            ),
            format_eur_decimal(net),
        )))
    }
}

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct ClinicInput {
    pub name: String,
    #[serde(default)]
    pub address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GwgStaffReliability {
    LongStanding,
    NewEmployee {
        interview: bool,
        certificate: bool,
        other: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct GwgStaffTrainingSheet {
    pub last_name: String,
    pub first_name: String,
    pub employment_start: Option<NaiveDate>,
    pub position: String,
    pub department: String,
    pub instructed_on: NaiveDate,
    pub delivered_by_other: Option<String>,
    pub form_oral: bool,
    pub form_material: bool,
    pub form_other: Option<String>,
    pub instructions: Vec<String>,
    pub reliability: GwgStaffReliability,
    pub management_name: String,
}

#[derive(Clone)]
pub struct ContractingDoc {
    pub kind: PartyKind,
    pub representatives: Vec<DocPartyBlock>,
    pub guardian: Option<CourtGuardian>,
}

impl Default for ContractingDoc {
    fn default() -> Self {
        Self {
            kind: PartyKind::Patient,
            representatives: Vec::new(),
            guardian: None,
        }
    }
}

pub struct ContractSigner {
    pub name: String,
    pub role: &'static str,
    pub anchor: String,
    pub place: Option<String>,
}

pub fn explicit_representative_sign_place<'a>(
    explicit: Option<&'a str>,
    patient_city: Option<&str>,
) -> Option<&'a str> {
    let explicit = explicit.map(str::trim).filter(|value| !value.is_empty())?;
    if patient_city
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some_and(|city| explicit.to_lowercase() == city.to_lowercase())
    {
        return None;
    }
    Some(explicit)
}

pub fn resolve_contract_party_sign_place(
    contracting: &ContractingDoc,
    explicit_party_sign_place: Option<&str>,
    patient_city: Option<&str>,
) -> Option<String> {
    if contracting.parents_contract() || contracting.represented() {
        explicit_representative_sign_place(explicit_party_sign_place, patient_city)
            .map(str::to_string)
    } else {
        explicit_party_sign_place
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| {
                patient_city
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
            })
    }
}

impl ContractingDoc {
    pub fn fingerprint(&self) -> String {
        let mut snapshot = json!({
            "version": 1,
            "kind": self.kind.as_str(),
            "representatives": self.representatives.iter().map(|person| {
                let mut item = json!({
                    "name": person.name, "first_name": person.first_name, "last_name": person.last_name,
                    "birth_date": person.birth_date, "street": person.street, "zip": person.zip,
                    "city": person.city, "country": person.country, "email": person.email, "phone": person.phone
                });
                if let Some(supplement) = person.address_supplement.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                    item["address_supplement"] = json!(supplement);
                }
                item
            }).collect::<Vec<_>>()
        });
        if let Some(guardian) = self.guardian {
            snapshot["guardian"] = json!(match guardian {
                CourtGuardian::Vormund => "vormund",
                CourtGuardian::Betreuer => "betreuer",
            });
        }
        sha256_hex(snapshot.to_string().as_bytes())
    }

    pub fn from_party(party: &ContractingParty) -> Self {
        let guardian = party.court_guardian();
        Self {
            kind: if guardian.is_some() {
                PartyKind::PatientRepresented
            } else {
                party.kind
            },
            representatives: party
                .representatives
                .iter()
                .map(contracting_representative_block)
                .collect(),
            guardian,
        }
    }

    pub fn frame_emails(&self) -> Vec<Option<String>> {
        self.representatives
            .iter()
            .map(|person| person.email.clone())
            .collect()
    }

    pub fn parents_contract(&self) -> bool {
        self.kind == PartyKind::LegalRepresentatives && !self.representatives.is_empty()
    }

    pub fn represented(&self) -> bool {
        self.kind == PartyKind::PatientRepresented && !self.representatives.is_empty()
    }

    pub fn for_child(&self) -> bool {
        self.parents_contract()
            || (self.represented() && self.guardian != Some(CourtGuardian::Betreuer))
    }

    pub fn representation_label(&self, with_article: bool) -> String {
        let several = self.representatives.len() > 1;
        let (article, title) = match (self.guardian, several) {
            (Some(CourtGuardian::Vormund), false) => ("den", "Vormund"),
            (Some(CourtGuardian::Vormund), true) => ("die", "Vormünder"),
            (Some(CourtGuardian::Betreuer), false) => ("die/den", "rechtliche(n) Betreuer/in"),
            (Some(CourtGuardian::Betreuer), true) => ("die", "rechtlichen Betreuer"),
            (None, true) => ("die", "Sorgeberechtigten"),
            (None, false) => ("die/den", "Sorgeberechtigte(n)"),
        };
        let title = if with_article {
            format!("{article} {title}")
        } else {
            match title {
                "rechtliche(n) Betreuer/in" => "rechtliche/r Betreuer/in".to_string(),
                "Sorgeberechtigte(n)" => "Sorgeberechtigte/r".to_string(),
                "rechtlichen Betreuer" => "rechtliche Betreuer".to_string(),
                other => other.to_string(),
            }
        };
        format!("{title} {}", self.representative_names())
    }

    pub fn representative_names(&self) -> String {
        contracting_party::join_names(
            &self
                .representatives
                .iter()
                .map(DocPartyBlock::name_with_salutation)
                .collect::<Vec<_>>(),
        )
    }

    pub fn debtor_name(&self, patient: &DocPartyBlock) -> String {
        if self.parents_contract() {
            self.representative_names()
        } else {
            patient.name_with_salutation()
        }
    }

    pub fn represented_by_line(&self) -> Option<String> {
        self.represented().then(|| {
            format!(
                "gesetzlich vertreten durch {}",
                self.representation_label(true)
            )
        })
    }

    pub fn beneficiary_lines(&self, patient: &DocPartyBlock) -> Vec<String> {
        if !self.parents_contract() {
            return Vec::new();
        }
        let beneficiary = if patient.clean_salutation() == Some("Frau") {
            "der Patientin"
        } else {
            "des Patienten"
        };
        let mut lines = vec![format!(
            "im eigenen Namen zugunsten {beneficiary} {}{} (Vertrag zugunsten Dritter, § 328 BGB)",
            patient.name_with_salutation_declined(),
            patient
                .birth_date
                .map(|date| format!(", geb. am {}", date.format("%d.%m.%Y")))
                .unwrap_or_default()
        )];
        if self.representatives.len() > 1 {
            lines.push("Mehrere Auftraggeber haften als Gesamtschuldner (§ 421 BGB).".to_string());
        }
        lines
    }

    pub fn role_line(&self) -> &'static str {
        if self.parents_contract() && self.representatives.len() > 1 {
            "– nachfolgend gemeinsam „Auftraggeber“ genannt –"
        } else {
            "– nachfolgend „Auftraggeber“ genannt –"
        }
    }

    pub fn party_line_groups(&self, patient: &DocPartyBlock) -> Vec<Vec<String>> {
        if self.parents_contract() {
            self.representatives
                .iter()
                .map(contracting_representative_lines)
                .collect()
        } else {
            let mut lines = single_order_party_lines(patient);
            if let Some(line) = self.represented_by_line() {
                lines.push(line);
            }
            vec![lines]
        }
    }

    pub fn signers(&self, patient_name: &str) -> Vec<ContractSigner> {
        if self.parents_contract() || self.represented() {
            let role = match (self.parents_contract(), self.guardian) {
                (true, _) => "Auftraggeber",
                (false, Some(CourtGuardian::Vormund)) => "Vormund (ges. Vertreter)",
                (false, Some(CourtGuardian::Betreuer)) => "Betreuer/in (ges. Vertreter)",
                (false, None) => "gesetzl. Vertreter/in",
            };
            return self
                .representatives
                .iter()
                .enumerate()
                .map(|(index, representative)| ContractSigner {
                    name: representative.name_with_salutation(),
                    role,
                    anchor: format!("guardian_{}", index + 1),
                    place: representative
                        .city
                        .as_deref()
                        .map(str::trim)
                        .filter(|city| !city.is_empty())
                        .map(str::to_string),
                })
                .collect();
        }
        vec![ContractSigner {
            name: patient_name.to_string(),
            role: "Auftraggeber",
            anchor: "client".to_string(),
            place: None,
        }]
    }
}

pub fn contracting_representative_block(representative: &Representative) -> DocPartyBlock {
    DocPartyBlock {
        name: representative.name.clone(),
        first_name: representative.first_name.clone(),
        last_name: representative.last_name.clone(),
        birth_date: representative.birth_date,
        address_supplement: representative.address_supplement.clone(),
        street: representative.street.clone(),
        zip: representative.zip.clone(),
        city: representative.city.clone(),
        country: representative.country.clone(),
        email: representative.email.clone(),
        phone: representative.phone.clone(),
        ..DocPartyBlock::default()
    }
}

pub struct PatientPayerStatement {
    pub organisation: bool,
    pub payer_type: String,
    pub payer_name: Option<String>,
    pub relationship: Option<String>,
    pub contact_consent_at: Option<chrono::DateTime<chrono::Utc>>,
    pub payment_background: Option<String>,
    pub request_sent_at: Option<chrono::DateTime<chrono::Utc>>,
    pub signer: Option<String>,
}

pub struct PayerSectionCounter(pub usize);

impl PayerSectionCounter {
    pub fn heading(&mut self, layout: &mut TreatmentPlanPdfLayout, title: &str) {
        self.0 += 1;
        admin_heading(layout, &format!("{}. {title}", self.0));
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PatientStickerFormat {
    pub id: &'static str,
    pub label: &'static str,
    pub width_mm: i32,
    pub height_mm: i32,
}

#[derive(Debug, Clone)]
pub struct PatientStickerAgency {
    pub name: String,
    pub care_of: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
}

#[allow(dead_code)]
pub struct PatientStickerInput {
    pub patient_pid: String,
    pub patient_title: Option<String>,
    pub patient_salutation: String,
    pub patient_first_name: String,
    pub patient_last_name: String,
    pub birth_date: NaiveDate,
    pub country_code: Option<String>,
    pub insurance_provider: Option<String>,
    pub kt1: Option<String>,
    pub kt2: Option<String>,
    pub cost_code: Option<String>,
    pub agency: PatientStickerAgency,
    pub format: PatientStickerFormat,
    pub auto_name: String,
    pub language: String,
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConsentPdfChoices {
    pub agency_processing: bool,
    pub doctors_to_agency: bool,
    pub data_system: bool,
    pub named_recipients: bool,
    pub channel_email: bool,
    pub channel_threema: bool,
    pub channel_whatsapp: bool,
    pub channel_telegram: bool,
}

impl ConsentPdfChoices {
    pub fn any_channel(&self) -> bool {
        self.channel_email || self.channel_threema || self.channel_whatsapp || self.channel_telegram
    }
}

#[derive(Debug, Clone, Default)]
pub struct ConsentDisclosurePdfView {
    pub access_kind: String,
    pub allow_disclosure: bool,
    pub consent_given: bool,
    pub recipient_lines: Vec<String>,
    pub consent_text_de: String,
}

#[derive(Debug, Clone, Default)]
pub struct ConsentPdfSelection {
    pub choices: ConsentPdfChoices,
    pub recipient_lines: Vec<String>,
    pub named_recipients_consent_text_de: Option<String>,
    pub named_recipients_guardian_intro: bool,
}

#[allow(dead_code)]
pub struct ConsentPdfInput {
    pub sole_guardian: bool,
    pub court_guardian: bool,
    pub auto_name: String,
    pub document_reference: String,
    pub child_name: Option<String>,
    pub child_birth_date: Option<NaiveDate>,
    pub child_address: Option<String>,
    pub guardian_name: Option<String>,
    pub guardian_label: Option<String>,
    pub guardian_birth_date: Option<NaiveDate>,
    pub guardian_address: Option<String>,
    pub guardian2_name: Option<String>,
    pub guardian2_label: Option<String>,
    pub guardian2_birth_date: Option<NaiveDate>,
    pub extra_release_recipients: Option<String>,
    pub own_choice: Option<ConsentPdfSelection>,
    pub agency: AgencyContractSettings,
    pub generated_at: DateTime<Utc>,
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn payer_fingerprint_matches_canonical_json_digest() {
        let payer = DocPartyBlock {
            name: "Anna Zahler".into(),
            birth_date: NaiveDate::from_ymd_opt(1980, 1, 15),
            street: Some("Ringstr. 9".into()),
            zip: Some("1010".into()),
            city: Some("Wien".into()),
            country: Some("AT".into()),
            email: Some("anna.zahler@example.com".into()),
            ..Default::default()
        };
        let canonical = r#"{"birth_date":"1980-01-15","city":"Wien","country":"AT","email":"anna.zahler@example.com","name":"Anna Zahler","phone":null,"street":"Ringstr. 9","zip":"1010"}"#;
        assert_eq!(payer.payer_fingerprint(), sha256_hex(canonical.as_bytes()));
    }
}
