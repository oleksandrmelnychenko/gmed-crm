#[cfg(unix)]
use super::create_private_ocr_temp_file;
use super::{
    AdminSignatureParty, AgencyContractSettings, AmlEnhancedDueDiligenceBindings,
    COST_ESTIMATE_MEDICAL_LINES_REQUIRED, COST_ESTIMATE_WORK_TYPES_REQUIRED, CostEstimateLines,
    DOCUMENT_TEMPLATES, DocPartyBlock, DocumentBindingOverrides, GeneratedConsentContext,
    GeneratedContractLineItem, GeneratedCostEstimateCatalogSelection, GeneratedCostEstimateContext,
    GeneratedFrameworkContractContext, GeneratedPatientStickerContext, GeneratedSingleOrderContext,
    PDF_LEGAL_CONTENT_BOTTOM_MM, PDF_PAGE_WIDTH_MM, ServiceLineInput, TreatmentPlanPdfColor,
    TreatmentPlanPdfLayout, admin_signature_grid, adult_legal_agency_identity, agency_block_lines,
    agency_identity_profile_lines, build_adult_confidentiality_release_pdf,
    build_adult_privacy_consents_pdf, build_adult_privacy_information_pdf,
    build_agency_free_text_document_pdf, build_agency_template_document_pdf, build_consent_pdf,
    build_cost_estimate_pdf, build_enhanced_due_diligence_pdf, build_framework_contract_pdf,
    build_manual_generated_text_pdf, build_order_cost_estimate_pdf, build_patient_sticker_pdf,
    build_single_order_pdf, compute_line_item_totals, consent_type_for_compliance_kind,
    cost_coverage_money_cell, cost_estimate_price_text, document_attachment_response,
    document_satisfies_compliance_kind, document_template_by_id, finalize_admin_pdf,
    generated_binding_snapshot, generated_cost_estimate_document_number,
    generated_document_number_for_template, generated_order_reference,
    generated_typed_document_number, german_document_country, is_fixed_legal_document_template,
    is_lead_allowed_document_template, is_structured_generated_document_template,
    legal_agency_block_lines, legal_document_reference, localized_estimate_work_type_sections,
    new_admin_pdf, parse_document_ocr_max_concurrency, parse_document_ocr_timeout_seconds,
    patient_sticker_agency_line, pdf_mm_to_pt, resolve_cost_estimate_lines,
    single_order_scope_points, tesseract_input_extension, valid_tesseract_language_spec,
};
use super::{GeneratedAppointmentConfirmationContext, build_appointment_confirmation_pdf};
use crate::routes::patients::{PATIENT_LABEL_FORMATS, PatientLabelAgencySettings};
use chrono::{NaiveDate, TimeZone, Utc};
use printpdf::{Op, PdfFontHandle};
use serde_json::json;
use uuid::Uuid;

const LEGAL_COMPANY_IDENTITY: &str = "Test Agentur - Agentur für Patientenbetreuung";
const LEGAL_OWNER: &str = "Configured Owner";
const LEGAL_FULL_IDENTITY: &str = "Test Agentur - Agentur für Patientenbetreuung Configured Owner";
const LEGAL_ADDRESS_STREET: &str = "Albert-Schweitzer-Straße 56";
const LEGAL_ADDRESS_CITY: &str = "81735 München";
const LEGAL_PHONE: &str = "+49 176 22570962";
const LEGAL_EMAIL: &str = "office@gmed-health.com";
const LEGAL_WEBSITE: &str = "gmed-health.com";
const LEGAL_DATA_CONTROLLER_STATEMENT: &str = "Verantwortlich für die Verarbeitung Ihrer Daten ist Configured Owner, Teststraße 1, Deutschland";

#[test]
fn generated_order_reference_uses_crm_number_and_preserves_manual_override() {
    assert_eq!(
        generated_order_reference(None, Some("ORD-20260904-0001")),
        Some("ORD-20260904-0001")
    );
    assert_eq!(
        generated_order_reference(Some(" RE-20260904-0042 "), Some("ORD-20260904-0001")),
        Some("RE-20260904-0042")
    );
    assert_eq!(
        generated_order_reference(Some("   "), Some("ORD-20260904-0001")),
        Some("ORD-20260904-0001")
    );
}

#[test]
fn document_attachment_response_disables_caching() {
    let response = document_attachment_response(
        "application/pdf",
        "attachment; filename=\"report.pdf\"".to_string(),
        b"%PDF-1.7\n".to_vec(),
    );

    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("private, no-store, max-age=0")
    );
    assert_eq!(
        response
            .headers()
            .get("pragma")
            .and_then(|value| value.to_str().ok()),
        Some("no-cache")
    );
}

#[test]
fn tesseract_language_spec_rejects_cli_like_or_malformed_values() {
    assert!(valid_tesseract_language_spec("deu+eng+ukr+rus"));
    assert!(valid_tesseract_language_spec("deu_frak"));
    assert!(!valid_tesseract_language_spec(""));
    assert!(!valid_tesseract_language_spec("deu++eng"));
    assert!(!valid_tesseract_language_spec("deu --psm 12"));
    assert!(!valid_tesseract_language_spec("../../tmp/model"));
}

#[test]
fn document_ocr_timeout_rejects_zero_invalid_and_excessive_values() {
    assert_eq!(parse_document_ocr_timeout_seconds(Some("45")), 45);
    assert_eq!(parse_document_ocr_timeout_seconds(Some(" 120 ")), 120);
    assert_eq!(parse_document_ocr_timeout_seconds(Some("0")), 30);
    assert_eq!(parse_document_ocr_timeout_seconds(Some("121")), 30);
    assert_eq!(parse_document_ocr_timeout_seconds(Some("invalid")), 30);
    assert_eq!(parse_document_ocr_timeout_seconds(None), 30);
}

#[test]
fn document_ocr_concurrency_is_small_and_bounded() {
    assert_eq!(parse_document_ocr_max_concurrency(Some("1")), 1);
    assert_eq!(parse_document_ocr_max_concurrency(Some(" 8 ")), 8);
    assert_eq!(parse_document_ocr_max_concurrency(Some("0")), 2);
    assert_eq!(parse_document_ocr_max_concurrency(Some("9")), 2);
    assert_eq!(parse_document_ocr_max_concurrency(Some("invalid")), 2);
    assert_eq!(parse_document_ocr_max_concurrency(None), 2);
}

#[test]
fn tesseract_temp_extension_is_restricted_to_supported_images() {
    assert_eq!(tesseract_input_extension(Some("scan.JPEG")), "jpg");
    assert_eq!(tesseract_input_extension(Some("scan.tif")), "tiff");
    assert_eq!(tesseract_input_extension(Some("scan.webp")), "webp");
    assert_eq!(tesseract_input_extension(Some("scan.exe")), "png");
    assert_eq!(tesseract_input_extension(None), "png");
}

#[cfg(unix)]
#[test]
fn tesseract_temp_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let path = std::env::temp_dir().join(format!("gmed-ocr-mode-test-{}", Uuid::new_v4()));
    create_private_ocr_temp_file(&path).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    std::fs::remove_file(&path).unwrap();

    assert_eq!(mode, 0o600);
}

fn legal_test_agency() -> AgencyContractSettings {
    AgencyContractSettings {
        name: LEGAL_COMPANY_IDENTITY.to_string(),
        care_of: Some("Configured Owner".to_string()),
        principal_birth_date: NaiveDate::from_ymd_opt(1975, 6, 3),
        address: Some(format!("{LEGAL_ADDRESS_STREET}\n{LEGAL_ADDRESS_CITY}")),
        phone: Some(LEGAL_PHONE.to_string()),
        email: Some(LEGAL_EMAIL.to_string()),
        website: Some(LEGAL_WEBSITE.to_string()),
        privacy_email: Some("datenschutz@example.test".to_string()),
        sign_place: "Köln".to_string(),
        data_system_name: "GMED-EDV-System".to_string(),
        data_controller_statement: LEGAL_DATA_CONTROLLER_STATEMENT.to_string(),
        data_processor_notice: Some(
            "Ein beauftragter Auftragsverarbeiter kann technisch beteiligt sein.".to_string(),
        ),
        ..Default::default()
    }
}

fn legal_test_party(country: &str) -> DocPartyBlock {
    DocPartyBlock {
        name: "Anna Beispiel".to_string(),
        salutation: Some("Frau".to_string()),
        first_name: Some("Anna".to_string()),
        last_name: Some("Beispiel".to_string()),
        birth_date: NaiveDate::from_ymd_opt(1988, 4, 12),
        street: Some("Musterstr. 1".to_string()),
        zip: Some("10115".to_string()),
        city: Some("Berlin".to_string()),
        country: Some(country.to_string()),
        email: Some("anna@example.test".to_string()),
        phone: Some("+49 30 123456".to_string()),
        ..Default::default()
    }
}

fn normalized_pdf_text(bytes: &[u8]) -> String {
    pdf_extract::extract_text_from_mem(bytes)
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn assert_signature_frames_detected(generated: &super::GeneratedPdf) {
    let recorded = &generated.signature_anchors;
    let detected = crate::document_signatures::frames::detect_signature_anchors(&generated.bytes);
    assert!(!recorded.is_empty(), "no signature anchors recorded");
    assert_eq!(
        detected.len(),
        recorded.len(),
        "detected {detected:?}, recorded {recorded:?}"
    );
    for anchor in recorded {
        assert!(
            detected.iter().any(|found| {
                found.role == anchor.role
                    && found.page == anchor.page
                    && (found.y_mm - anchor.y_mm).abs() < 1.5
                    && (found.x_mm - anchor.x_mm).abs() < 6.0
            }),
            "no frame detected for {anchor:?} in {detected:?}"
        );
    }
}

#[test]
fn signature_frames_are_found_in_documents_generated_without_anchors() {
    let (document, regular, bold) = new_admin_pdf().unwrap();
    let mut layout = TreatmentPlanPdfLayout::new("Old consent".to_string(), regular, bold);
    super::admin_block(
        &mut layout,
        "Mit meiner Unterschrift bestätige ich die Angaben. Die Unterschrift beider Personensorgeberechtigten ist erforderlich.",
        0.0,
        6.0,
    );
    super::admin_block(
        &mut layout,
        "Ort, Datum: _________________   Unterschrift: ____________________ (Personensorgeberechtigte/r 1)",
        4.0,
        2.0,
    );
    super::admin_block(
        &mut layout,
        "Ort, Datum: _________________   Unterschrift: ____________________ (Personensorgeberechtigte/r 2)",
        0.0,
        2.0,
    );
    layout.text_block(
        "Datum: 01.08.2026     Bearbeiter/in: Bearbeiter Beispiel     Unterschrift: ____________________",
        10.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        6.0,
        1.0,
    );
    let bytes = finalize_admin_pdf(document, layout);

    let detected = crate::document_signatures::frames::detect_signature_anchors(&bytes);
    let roles = detected
        .iter()
        .map(|anchor| anchor.role.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        roles,
        ["guardian_1", "guardian_2", "agency"],
        "{detected:?}"
    );
    assert!(detected[0].y_mm > detected[1].y_mm && detected[1].y_mm > detected[2].y_mm);
    assert!(
        detected[..2].iter().all(|anchor| anchor.x_mm > 90.0),
        "{detected:?}"
    );
    for anchor in &detected {
        assert_eq!(anchor.page, 0);
        assert!((30.0..=60.0).contains(&anchor.width_mm), "{anchor:?}");
        assert!(anchor.x_mm >= super::PDF_LEFT_MARGIN_MM - 0.5, "{anchor:?}");
        assert!(
            anchor.x_mm + anchor.width_mm <= PDF_PAGE_WIDTH_MM,
            "{anchor:?}"
        );
    }
}

fn normalized_pdf_pages(bytes: &[u8]) -> Vec<String> {
    pdf_extract::extract_text_from_mem_by_pages(bytes)
        .unwrap()
        .into_iter()
        .map(|page| page.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

fn assert_legal_pdf_chrome(bytes: &[u8], document_reference: &str) -> String {
    let raw_pdf = String::from_utf8_lossy(bytes);
    assert!(raw_pdf.contains("/BaseFont/Onest/"));
    assert!(raw_pdf.contains("/BaseFont/Onest#20SemiBold/"));
    let text = normalized_pdf_text(bytes);
    let pages = normalized_pdf_pages(bytes);
    let page_count = pages.len();
    assert!(page_count > 0);
    for page in &pages {
        assert!(page.contains("Dokument-Nr."));
        assert!(page.contains(document_reference));
    }
    for page_number in 1..=page_count {
        assert!(
            text.contains(&format!("Seite: {page_number}/{page_count}")),
            "missing total-aware legal page number {page_number}/{page_count}"
        );
    }
    assert!(text.matches(LEGAL_FULL_IDENTITY).count() >= page_count);
    assert!(text.matches(LEGAL_ADDRESS_STREET).count() >= page_count);
    assert!(text.matches(LEGAL_ADDRESS_CITY).count() >= page_count);
    assert!(text.matches(LEGAL_PHONE).count() >= page_count);
    assert!(text.matches(LEGAL_EMAIL).count() >= page_count);
    assert!(text.matches(LEGAL_WEBSITE).count() >= page_count);
    assert!(!text.contains("Patientenbetreuung /"));
    assert!(!text.to_ascii_lowercase().contains("c/o"));
    assert!(!text.contains("UTC"));
    text
}

#[test]
fn appointment_confirmation_reads_correctly_without_a_date_and_for_a_woman() {
    let reference = "DOC-20261012-000100";
    let context = |first_examination: Option<NaiveDate>, salutation: Option<&str>| {
        GeneratedAppointmentConfirmationContext {
            language: "de".to_string(),
            title_override: None,
            doc_id: Some(reference.to_string()),
            patient: DocPartyBlock {
                salutation: salutation.map(ToOwned::to_owned),
                ..legal_test_party("DE")
            },
            passport_number: None,
            passport_valid_until: None,
            recipient_block: None,
            clinics: Vec::new(),
            first_examination,
            examination_weeks: None,
            continuation_statement: None,
            contact_phones: None,
            agency: legal_test_agency(),
            sign_place: None,
            sign_date: NaiveDate::from_ymd_opt(2026, 10, 12),
            generated_at: Utc.with_ymd_and_hms(2026, 10, 12, 9, 0, 0).unwrap(),
        }
    };

    let text = normalized_pdf_text(
        &build_appointment_confirmation_pdf(&context(None, Some("Frau")), reference).unwrap(),
    );
    assert!(
        text.contains("Die ersten Untersuchungen finden in Kürze statt."),
        "{text}"
    );
    assert!(!text.contains("am in Kürze"), "{text}");
    assert!(
        text.contains("In München wird die Patientin von unserer Agentur"),
        "{text}"
    );
    assert!(
        text.contains("Die Kostenfrage wurde mit der Patientin geklärt."),
        "{text}"
    );
    assert!(!text.contains("der Patient "), "{text}");
    assert!(!text.contains("Project"), "{text}");
    assert!(!text.contains("TB-V2"), "{text}");
    assert!(!text.contains("Doc.-ID"), "{text}");
    assert!(text.contains(reference), "{text}");

    let text = normalized_pdf_text(
        &build_appointment_confirmation_pdf(
            &context(NaiveDate::from_ymd_opt(2026, 11, 17), Some("Herr")),
            reference,
        )
        .unwrap(),
    );
    assert!(
        text.contains("Die ersten Untersuchungen finden am 17.11.2026 statt."),
        "{text}"
    );
    assert!(
        text.contains("In München wird der Patient von unserer Agentur"),
        "{text}"
    );
    assert!(text.contains("mit dem Patienten geklärt"), "{text}");
}

#[test]
fn compliance_document_numbers_encode_type_date_and_stable_id() {
    let document_id = Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
    let generated_at = Utc.with_ymd_and_hms(2026, 7, 13, 9, 30, 0).unwrap();

    assert_eq!(
        generated_typed_document_number("confidentiality_release", document_id, generated_at,)
            .as_deref(),
        Some("SE-20260713-0123456789AB")
    );
    assert_eq!(
        generated_typed_document_number("privacy_consents", document_id, generated_at).as_deref(),
        Some("EW-20260713-0123456789AB")
    );
    assert_eq!(
        generated_typed_document_number("privacy_information", document_id, generated_at,)
            .as_deref(),
        Some("DS-20260713-0123456789AB")
    );
    assert!(generated_typed_document_number("cost_estimate", document_id, generated_at).is_none());
    assert_eq!(
        generated_cost_estimate_document_number(generated_at, 19),
        "VKS-20260713-0019"
    );
    for template_id in ["framework_contract", "single_order", "order_cost_estimate"] {
        assert!(generated_typed_document_number(template_id, document_id, generated_at).is_none());
    }
    assert_eq!(
        generated_document_number_for_template("framework_contract", document_id, generated_at,),
        "DOC-01234567"
    );
}

#[test]
fn privacy_information_template_is_fixed_legal_but_not_consent_evidence() {
    let template = document_template_by_id("privacy_information").unwrap();
    assert_eq!(template.art, "privacy_information");
    assert_eq!(template.label, "Informationsblatt zum Datenschutz");
    assert_eq!(
        template.default_auto_name,
        "Informationsblatt zum Datenschutz"
    );
    assert_eq!(template.default_visibility, "patient_visible");
    assert!(is_fixed_legal_document_template(template.id));
    assert!(is_lead_allowed_document_template(template.id));

    assert!(!document_satisfies_compliance_kind(
        "dsgvo",
        Some("privacy_information"),
        "privacy_information"
    ));
    assert!(!document_satisfies_compliance_kind(
        "dsgvo",
        Some("privacy_information"),
        "consent"
    ));
    assert!(document_satisfies_compliance_kind("dsgvo", None, "consent"));
    assert!(document_satisfies_compliance_kind(
        "dsgvo",
        Some("privacy_consents"),
        "privacy_consents"
    ));
    assert!(document_satisfies_compliance_kind(
        "dsgvo",
        Some("consent_data_release_child"),
        "consent_data_release"
    ));
    assert!(document_satisfies_compliance_kind(
        "confidentiality_release",
        Some("confidentiality_release"),
        "confidentiality_release"
    ));
    assert!(!document_satisfies_compliance_kind(
        "confidentiality_release",
        Some("privacy_consents"),
        "privacy_consents"
    ));
}

#[test]
fn signed_legal_documents_map_to_patient_consent_types() {
    assert_eq!(
        consent_type_for_compliance_kind("dsgvo"),
        Some("dsgvo_data_transfer")
    );
    assert_eq!(
        consent_type_for_compliance_kind("confidentiality_release"),
        Some("schweigepflicht_release")
    );
    assert_eq!(
        consent_type_for_compliance_kind("framework_contract"),
        Some("treatment_contract")
    );
    assert_eq!(consent_type_for_compliance_kind("identity"), None);
    assert_eq!(
        consent_type_for_compliance_kind("enhanced_due_diligence"),
        None
    );
}

#[test]
fn canonical_lead_documents_keep_the_designed_pdf_renderer() {
    for template_id in [
        "framework_contract",
        "single_order",
        "order_cost_estimate",
        "cost_estimate",
        "confidentiality_release",
        "privacy_consents",
        "privacy_information",
    ] {
        assert!(is_fixed_legal_document_template(template_id));
    }
    assert!(!is_fixed_legal_document_template(
        "appointment_confirmation"
    ));
}

#[test]
fn every_builtin_except_free_text_is_a_protected_structured_template() {
    for template in DOCUMENT_TEMPLATES {
        assert_eq!(
            is_structured_generated_document_template(template.id),
            template.id != "free_text_document",
            "unexpected structured-template classification for {}",
            template.id
        );
    }
    assert!(!is_structured_generated_document_template(
        "provider_template:demo"
    ));
}

#[test]
fn german_document_addresses_translate_known_countries_and_keep_free_text() {
    assert_eq!(german_document_country("DE"), "Deutschland");
    assert_eq!(german_document_country("Germany"), "Deutschland");
    assert_eq!(german_document_country("Austria"), "Österreich");
    assert_eq!(german_document_country("FR"), "Frankreich");
    assert_eq!(german_document_country("NL"), "Niederlande");
    assert_eq!(german_document_country("ES"), "Spanien");
    assert_eq!(german_document_country("IT"), "Italien");
    assert_eq!(german_document_country("US"), "Vereinigte Staaten");
    assert_eq!(german_document_country("Freitextland"), "Freitextland");
    assert_eq!(
        legal_test_party("Germany").address_line().as_deref(),
        Some("Musterstr. 1 | 10115 Berlin | Deutschland")
    );
}

#[test]
fn agency_identity_profile_keeps_company_and_owner_separate() {
    let agency = legal_test_agency();
    let lines = agency_identity_profile_lines(&agency);

    assert_eq!(
        lines,
        vec![LEGAL_COMPANY_IDENTITY.to_string(), LEGAL_OWNER.to_string()]
    );
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.as_str() == LEGAL_OWNER)
            .count(),
        1
    );
    let block_lines = agency_block_lines(&agency);
    assert_eq!(&block_lines[..2], lines.as_slice());
    assert_eq!(
        block_lines.get(2).map(String::as_str),
        Some("Albert-Schweitzer-Straße 56 | 81735 München")
    );
    assert_eq!(
        legal_agency_block_lines(&agency).get(2).map(String::as_str),
        Some("Albert-Schweitzer-Straße 56 | 81735 München")
    );
    assert_eq!(
        block_lines
            .iter()
            .filter(|line| line.as_str() == LEGAL_OWNER)
            .count(),
        1
    );
    assert!(
        !block_lines
            .iter()
            .any(|line| { line.contains(LEGAL_COMPANY_IDENTITY) && line.contains(LEGAL_OWNER) })
    );
    assert_eq!(adult_legal_agency_identity(&agency), LEGAL_FULL_IDENTITY);
    assert_eq!(
        adult_legal_agency_identity(&agency)
            .matches(LEGAL_OWNER)
            .count(),
        1
    );

    let mut duplicated_profile = agency.clone();
    duplicated_profile.name = LEGAL_FULL_IDENTITY.to_string();
    assert_eq!(
        agency_identity_profile_lines(&duplicated_profile),
        vec![LEGAL_COMPANY_IDENTITY.to_string(), LEGAL_OWNER.to_string()]
    );
    assert_eq!(
        adult_legal_agency_identity(&duplicated_profile),
        LEGAL_FULL_IDENTITY
    );
    assert_eq!(
        adult_legal_agency_identity(&duplicated_profile)
            .matches(LEGAL_OWNER)
            .count(),
        1
    );

    let mut legacy_profile = agency;
    legacy_profile.care_of = Some("c/o Test Agentur".to_string());
    assert_eq!(
        agency_identity_profile_lines(&legacy_profile),
        vec![LEGAL_COMPANY_IDENTITY.to_string()]
    );
}

#[test]
fn child_consent_uses_legal_chrome_without_relationship_labels() {
    let context = GeneratedConsentContext {
        sole_guardian: false,
        court_guardian: false,
        auto_name: "Einverständniserklärung".to_string(),
        document_reference: "EW-20260721-UNITTEST0001".to_string(),
        child_name: Some("Kind Beispiel".to_string()),
        child_birth_date: NaiveDate::from_ymd_opt(2014, 5, 6),
        child_address: Some("Musterstr. 1 | 10115 Berlin | Deutschland".to_string()),
        guardian_name: Some("Alex Beispiel".to_string()),
        guardian_label: Some("Vater".to_string()),
        guardian_birth_date: NaiveDate::from_ymd_opt(1989, 2, 3),
        guardian_address: Some("Musterstr. 1, Berlin".to_string()),
        guardian2_name: Some("Maria Beispiel".to_string()),
        guardian2_label: Some("Hut".to_string()),
        guardian2_birth_date: NaiveDate::from_ymd_opt(1990, 4, 5),
        extra_release_recipients: None,
        own_choice: None,
        agency: legal_test_agency(),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 21, 12, 0, 0).unwrap(),
    };

    let bytes = build_consent_pdf(&context).unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, &context.document_reference);
    assert!(text.contains("Alex Beispiel, geb. am 03.02.1989"));
    assert!(text.contains("Maria Beispiel, geb. am 05.04.1990"));
    assert!(!text.contains("Vater"));
    assert!(!text.contains("Hut"));
    assert!(!text.to_ascii_lowercase().contains("c/o"));
    assert!(
        text.contains("sind damit einverstanden (bitte ankreuzen)"),
        "{text}"
    );
    assert!(!text.contains("[x]"), "{text}");
    assert!(text.contains("[ ] dass alle behandelnden"), "{text}");
    assert!(text.contains("[ ] WhatsApp-Messenger"), "{text}");
    assert!(text.contains("Personensorgeberechtigte/r 2"), "{text}");
    assert!(
        text.contains("Personensorgeberechtigte/r 1 Alex Beispiel"),
        "{text}"
    );
    assert!(
        text.contains("Personensorgeberechtigte/r 2 Maria Beispiel"),
        "{text}"
    );
    assert!(!text.contains("GMED-Kundenkabinett"), "{text}");
}

fn write_consent_review_sample(name: &str, pdf: &super::GeneratedPdf) {
    for page in normalized_pdf_pages(pdf) {
        if page.contains("Soll eine weitere Person") {
            assert!(
                [
                    "Nein, nur ich selbst.",
                    "Nein, nur ich selbst und meine Vertretung.",
                    "Nein, nur die vertretene Person selbst und ich als ihre Vertretung.",
                    "Nein, nur wir als Eltern.",
                    "Nein, nur ich als allein sorgeberechtigter Elternteil.",
                    "Nein, nur ich als Vormund.",
                ]
                .iter()
                .any(|no| page.contains(no)),
                "{page}"
            );
            assert!(page.contains("Ja, folgende Person(en)"), "{page}");
        }
    }
    write_pdf_review_sample(name, pdf);
}

fn write_pdf_review_sample(name: &str, pdf: &[u8]) {
    if let Ok(dir) = std::env::var("GMED_SAMPLE_PDF_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(name), pdf).unwrap();
    }
}

fn disclosure_test_receipt(
    choice: &crate::consent_choices::OwnConsentChoice,
) -> crate::consent_choices::DisclosureDecision {
    crate::consent_choices::DisclosureDecision {
        allow_disclosure: true,
        consent_given: true,
        version: crate::consent_choices::DISCLOSURE_VERSION.into(),
        language: "de".into(),
        chosen_at: choice.chosen_at,
        chosen_by: choice.chosen_by.unwrap_or_default(),
        chosen_by_name: Some("Original Disclosure Chooser".into()),
        access_kind: choice.access_kind.clone().unwrap_or_else(|| "self".into()),
        company_name: "GMED Test".into(),
        consent_text: crate::consent_choices::disclosure_consent_text("de", "GMED Test"),
    }
}

#[test]
fn child_consent_prints_the_parents_choice_without_system_notes() {
    let choice = crate::consent_choices::OwnConsentChoice {
        id: Uuid::nil(),
        choices: crate::consent_choices::ConsentChoices {
            agency_processing: true,
            doctors_to_agency: true,
            data_system: true,
            channel_email: true,
            ..Default::default()
        },
        recipients: Vec::new(),
        disclosure: None,
        chosen_at: Utc.with_ymd_and_hms(2026, 10, 12, 9, 6, 0).unwrap(),
        source: "lead_portal".into(),
        access_kind: Some("guardian".into()),
        chosen_by: Some(Uuid::nil()),
        chosen_by_name: Some("Maria MusterAR".into()),
        chosen_by_role: Some("Personensorgeberechtigte/r".into()),
        chosen_by_emails: vec!["maria.parent@example.com".into()],
        lead_id: None,
    };
    let mut context = GeneratedConsentContext {
        sole_guardian: true,
        court_guardian: false,
        auto_name: "Einverständniserklärung".to_string(),
        document_reference: "EW-20261012-UNITTEST0003".to_string(),
        child_name: Some("Mia MusterAR".to_string()),
        child_birth_date: NaiveDate::from_ymd_opt(2015, 5, 10),
        child_address: None,
        guardian_name: Some("Maria MusterAR".to_string()),
        guardian_label: None,
        guardian_birth_date: NaiveDate::from_ymd_opt(1985, 2, 1),
        guardian_address: None,
        guardian2_name: None,
        guardian2_label: None,
        guardian2_birth_date: None,
        extra_release_recipients: Some("Oma Beispiel, geb. am 01.01.1950".to_string()),
        own_choice: Some(choice),
        agency: legal_test_agency(),
        generated_at: Utc.with_ymd_and_hms(2026, 10, 12, 9, 10, 0).unwrap(),
    };
    let bytes = build_consent_pdf(&context).unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, &context.document_reference);
    assert!(
        text.contains("Maria MusterAR, geb. am 01.02.1985"),
        "{text}"
    );
    assert!(
        text.contains("von meinem Kind: Mia MusterAR, geb. am 10.05.2015"),
        "{text}"
    );
    assert!(text.contains("bin damit einverstanden:"), "{text}");
    assert!(text.contains("[x] dass alle behandelnden Ärzte"), "{text}");
    assert!(
        text.contains("[ ] dass personenbezogene und medizinische Daten von meinem Kind an"),
        "{text}"
    );
    assert!(!text.contains("Oma Beispiel"), "{text}");
    assert!(text.contains("[x] E-mail"), "{text}");
    assert!(text.contains("[ ] WhatsApp-Messenger"), "{text}");
    assert!(!text.contains("GMED-Kundenkabinett"), "{text}");
    assert!(
        text.contains("Personensorgeberechtigte/r Maria MusterAR"),
        "{text}"
    );
    context.court_guardian = true;
    let guardian = normalized_pdf_text(&build_consent_pdf(&context).unwrap());
    context.court_guardian = false;
    for expected in [
        "Ich (Vormund/in):",
        "von dem von mir vertretenen Kind: Mia MusterAR, geb. am 10.05.2015",
        "Einrichtungen des von mir vertretenen Kindes dessen Behandlungsunterlagen",
        "Vormund/in (ges. Vertreter) Maria MusterAR",
    ] {
        assert!(guardian.contains(expected), "{expected}: {guardian}");
    }
    assert!(!guardian.contains("meinem Kind"), "{guardian}");
    assert!(!guardian.contains("meines Kindes"), "{guardian}");
    assert!(!text.contains("Die Auswahl hat"), "{text}");
    assert!(!text.contains("Ich, Mia MusterAR"), "{text}");
    assert!(!text.contains("meine eigene Auswahl"), "{text}");
    assert!(!text.contains("unterzeichnende Person"), "{text}");
    assert!(
        text.contains("Personensorgeberechtigte/r Maria MusterAR"),
        "{text}"
    );
    assert!(text.contains("entbinde alle nach § 203 StGB"), "{text}");
    let selected = context.own_choice.as_mut().unwrap();
    selected.choices.named_recipients = true;
    selected.recipients = vec![crate::consent_choices::ConsentRecipient {
        name: "Chosen Clinic".into(),
        relation: "clinic".into(),
        contact: Some("chosen@example.test".into()),
        phone: None,
        birth_date: None,
        citizenships: Vec::new(),
        scope: None,
        scope_codes: vec!["organisational".into(), "medical".into()],
    }];
    selected.disclosure = Some(disclosure_test_receipt(selected));
    let selected_pdf = build_consent_pdf(&context).unwrap();
    write_consent_review_sample("child-consent-third-parties-yes.pdf", &selected_pdf);
    let selected_text = normalized_pdf_text(&selected_pdf);
    assert!(
        selected_text
            .contains("[x] dass personenbezogene und medizinische Daten von meinem Kind an"),
        "{selected_text}"
    );
    assert!(!selected_text.contains("Kundenkabinett"), "{selected_text}");
    assert!(!selected_text.contains("Textversion"), "{selected_text}");
    assert!(selected_text.contains("Chosen Clinic"), "{selected_text}");
    assert!(
        selected_text.contains("chosen@example.test"),
        "{selected_text}"
    );
    assert!(!selected_text.contains("Oma Beispiel"), "{selected_text}");
    assert!(
        selected_text
            .contains("Umfang der Auskunft: medizinische und organisatorische Informationen"),
        "{selected_text}"
    );
    assert_anlage1_has_no_separate_disclosure_block(&selected_text);
    assert!(
        selected_text.contains("Ich willige ausdrücklich ein, dass GMED Test den genannten"),
        "{selected_text}"
    );
    assert_eq!(selected_text.matches("Chosen Clinic").count(), 1);
    assert!(
        !selected_text.contains("(Vorname, Name)"),
        "{selected_text}"
    );
    assert!(
        selected_text.contains("(Straße und Hausnummer"),
        "{selected_text}"
    );
    context.sole_guardian = false;
    context.guardian2_name = Some("Ben MusterAR".to_string());
    context.guardian2_birth_date = NaiveDate::from_ymd_opt(1983, 4, 6);
    let both = normalized_pdf_text(&build_consent_pdf(&context).unwrap());
    context.sole_guardian = true;
    context.guardian2_name = None;
    context.guardian2_birth_date = None;
    assert!(
        both.contains(
            "Wir willigen ausdrücklich ein, dass GMED Test den genannten Personen im angegebenen Umfang Auskunft über die personenbezogenen Daten unseres Kindes"
        ),
        "{both}"
    );
    for absent in [
        "Ich willige",
        "meines Kindes",
        "meinem Kind",
        "Ich kann diese Einwilligung",
        "erklärt die vertretende Person",
        "(Vorname, Name)",
    ] {
        assert!(!both.contains(absent), "{absent}: {both}");
    }
    let disclosure = context
        .own_choice
        .as_mut()
        .unwrap()
        .disclosure
        .as_mut()
        .unwrap();
    disclosure.allow_disclosure = false;
    disclosure.consent_given = false;
    context
        .own_choice
        .as_mut()
        .unwrap()
        .choices
        .named_recipients = false;
    let unchecked_pdf = build_consent_pdf(&context).unwrap();
    write_consent_review_sample("child-consent-third-parties-no.pdf", &unchecked_pdf);
    let unchecked = normalized_pdf_text(&unchecked_pdf);
    assert!(
        unchecked.contains("[ ] dass personenbezogene und medizinische Daten von meinem Kind an"),
        "{unchecked}"
    );
    assert!(!unchecked.contains("Chosen Clinic"), "{unchecked}");
    assert!(
        !unchecked.contains("Ich willige ausdrücklich"),
        "{unchecked}"
    );
    assert_anlage1_has_no_separate_disclosure_block(&unchecked);
}

fn assert_anlage1_has_no_separate_disclosure_block(text: &str) {
    for removed in [
        "Auskunft an Dritte",
        "Wir geben Auskunft über Ihre persönlichen",
        "Soll eine weitere Person",
        "Nein, nur ich selbst.",
        "Ja, folgende Person(en)",
        "nur auszufüllen, wenn Sie oben",
        "Nur die hier genannten Personen",
        "den oben genannten Personen",
    ] {
        assert!(!text.contains(removed), "{removed}: {text}");
    }
}

#[test]
fn both_parents_sign_the_childs_form_on_one_page() {
    for recipients in 0..40 {
        let context = GeneratedConsentContext {
            sole_guardian: false,
            court_guardian: false,
            auto_name: "Einverständniserklärung".to_string(),
            document_reference: "EW-20261012-UNITTEST0004".to_string(),
            child_name: Some("Mia Muster".to_string()),
            child_birth_date: NaiveDate::from_ymd_opt(2015, 5, 10),
            child_address: None,
            guardian_name: Some("Maria Muster".to_string()),
            guardian_label: None,
            guardian_birth_date: NaiveDate::from_ymd_opt(1985, 2, 1),
            guardian_address: None,
            guardian2_name: Some("Ben Muster".to_string()),
            guardian2_label: None,
            guardian2_birth_date: NaiveDate::from_ymd_opt(1983, 1, 2),
            extra_release_recipients: None,
            own_choice: Some(
                serde_json::from_value(json!({
                    "id": Uuid::nil(),
                    "choices": { "named_recipients": true },
                    "recipients": (0..recipients).map(|index| json!({
                        "name": format!("Beispiel Person {index}"), "relation": "relative",
                        "contact": "person@example.test"
                    })).collect::<Vec<_>>(),
                    "chosen_at": "2026-10-12T09:00:00Z", "source": "lead_portal"
                }))
                .unwrap(),
            ),
            agency: legal_test_agency(),
            generated_at: Utc.with_ymd_and_hms(2026, 10, 12, 9, 10, 0).unwrap(),
        };
        let generated = build_consent_pdf(&context).unwrap();
        let page_of = |role: &str| {
            generated
                .signature_anchors
                .iter()
                .find(|anchor| anchor.role == role)
                .map(|anchor| anchor.page)
                .unwrap_or_else(|| panic!("{role} missing"))
        };
        assert_eq!(
            page_of("guardian_1"),
            page_of("guardian_2"),
            "{recipients} recipients"
        );
    }
}

#[test]
fn the_closing_text_moves_with_its_signature_rows() {
    let (_document, regular, bold) = super::new_admin_pdf().unwrap();
    let mut layout =
        super::legal_document_pdf_layout("DOC-UNITTEST", &legal_test_agency(), regular, bold);
    let room = super::ADMIN_SIGNATURE_ROW_HEIGHT_MM + 12.0 + 20.0;
    layout.notice_box(&[("Test", "Inhalt")], 0.0);
    layout.y_mm = layout.content_bottom_mm() + room + 5.0;
    super::keep_closing_with_signature_rows(&mut layout, 20.0, 2);
    assert_eq!(layout.page_number, 1, "it fits");
    layout.notice_box(&[("Test", "Inhalt")], 0.0);
    layout.y_mm = layout.content_bottom_mm() + room - 5.0;
    super::keep_closing_with_signature_rows(&mut layout, 20.0, 1);
    assert_eq!(layout.page_number, 2, "a new page");
    layout.notice_box(&[("Test", "Inhalt")], 0.0);
    layout.y_mm = layout.content_bottom_mm() + room + 5.0;
    super::keep_closing_with_signature_rows(&mut layout, 20.0, 3);
    assert_eq!(layout.page_number, 3);
}

#[test]
fn empty_consent_fields_get_blanks_that_fit_the_line() {
    use super::{
        PDF_CONTENT_WIDTH_MM, consent_contact_line, consent_labelled_value, wrap_text_to_width,
        wrap_text_to_width_precise,
    };
    let width = PDF_CONTENT_WIDTH_MM;
    for line in [
        consent_labelled_value("Adresse: ", None, 11.0, width),
        consent_labelled_value("Adresse(n): ", Some("  "), 11.0, width),
        consent_contact_line(None, None, 11.0, width),
        consent_contact_line(Some("+49 30 1234567"), None, 11.0, width),
        consent_contact_line(None, Some("anna@example.com"), 11.0, width),
    ] {
        assert!(line.contains("________"), "{line}");
        assert_eq!(wrap_text_to_width(&line, 11.0, width).len(), 1, "{line}");
        assert_eq!(
            wrap_text_to_width_precise(&line, 11.0, width).len(),
            1,
            "{line}"
        );
    }
    assert_eq!(
        consent_labelled_value("Adresse: ", Some(" Musterweg 1 "), 11.0, width),
        "Adresse: Musterweg 1"
    );
    assert_eq!(
        consent_contact_line(Some("+49 1"), Some("a@example.com"), 11.0, width),
        "Telefonnummer: +49 1.   E-mail: a@example.com"
    );
}

#[test]
fn patient_sticker_pdf_uses_renderable_unicode_font_text() {
    let mut context = GeneratedPatientStickerContext {
        patient_pid: "PT-UNIT-1".to_string(),
        patient_title: Some("Dr.".to_string()),
        patient_salutation: "Herr".to_string(),
        patient_first_name: "Max".to_string(),
        patient_last_name: "Müller".to_string(),
        birth_date: NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
        country_code: Some("DE".to_string()),
        insurance_provider: Some("AOK Rheinland".to_string()),
        kt1: Some("KT1-UNIT".to_string()),
        kt2: Some("KT2-UNIT".to_string()),
        cost_code: Some("FRA".to_string()),
        agency: PatientLabelAgencySettings {
            name: "GMED Köln".to_string(),
            care_of: "c/o Ärzteteam".to_string(),
            address: Some("Agency Street 1, 50667 Cologne".to_string()),
            phone: Some("+49 221 123456".to_string()),
            email: Some("label@example.test".to_string()),
            website: Some("https://gmed-health.com".to_string()),
        },
        format: PATIENT_LABEL_FORMATS[1],
        auto_name: "Patientenetikett".to_string(),
        language: "de".to_string(),
        generated_at: chrono::Utc::now(),
    };

    let preview = super::build_patient_sticker_html(&context);
    assert!(preview.contains("Onest"));
    assert!(!preview.contains("gradient("));
    let bytes = build_patient_sticker_pdf(&context).unwrap();
    write_pdf_review_sample("sticker.pdf", &bytes);
    let raw_pdf = String::from_utf8_lossy(&bytes);

    assert!(raw_pdf.contains("/BaseFont/Onest/"));
    assert!(raw_pdf.contains("/BaseFont/Onest#20SemiBold/"));
    assert!(!raw_pdf.contains("[] TJ"));

    let extracted_text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(extracted_text.contains("ID: PT-UNIT-1"));
    assert!(extracted_text.contains("Müller"));
    assert!(extracted_text.contains("Agency Street 1"));

    context.agency.name = "GMED - Agentur für Patientenbetreuung Heorhii Hudiiev".to_string();
    context.agency.care_of = "Heorhii Hudiiev".to_string();
    let agency_line = patient_sticker_agency_line(&context);
    assert_eq!(agency_line.matches("Heorhii Hudiiev").count(), 1);
}

#[test]
fn patient_sticker_long_names_fit_all_physical_formats_without_dropping_fields() {
    for (tag, first, last) in [
        ("short", "Anna", "Testova"),
        ("middle", "Oleksandr Oleksandrovych", "Melnychenko"),
        (
            "long",
            "Alexandra Maria Katharina Elisabeth",
            "von Hohenlohe-Langenburg",
        ),
    ] {
        for format in PATIENT_LABEL_FORMATS.iter().copied() {
            let mut context = GeneratedPatientStickerContext {
                patient_pid: format!("PT-QA-{tag}"),
                patient_title: None,
                patient_salutation: "Frau".into(),
                patient_first_name: first.into(),
                patient_last_name: last.into(),
                birth_date: NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
                country_code: Some("DE".into()),
                insurance_provider: None,
                kt1: Some("TK".into()),
                kt2: Some("Privat".into()),
                cost_code: Some("FRA".into()),
                agency: PatientLabelAgencySettings {
                    name: "GMED - Agentur für Patientenbetreuung".into(),
                    care_of: "Heorhii Hudiiev".into(),
                    address: Some("Albert-Schweitzer-Straße 56 81735 München".into()),
                    phone: Some("+4917622570962".into()),
                    email: Some("office@gmed-health.com".into()),
                    website: None,
                },
                format,
                auto_name: format!("QA label {tag}"),
                language: "de".into(),
                generated_at: Utc::now(),
            };
            let layout = super::patient_sticker_layout(&context).unwrap();
            assert!(layout.cursor_mm >= layout.margin_mm);
            assert!(layout.lines.iter().all(|line| line.size_pt >= 5.0));
            for line in &layout.lines {
                assert!(
                    line.baseline_mm - super::pt_to_mm(line.size_pt) * 0.25
                        >= layout.margin_mm - 0.01
                );
                assert!(
                    line.baseline_mm + super::pt_to_mm(line.size_pt)
                        <= format.height_mm as f32 - layout.margin_mm + 0.01
                );
            }
            let bytes = build_patient_sticker_pdf(&context).unwrap();
            let text = normalized_pdf_text(&bytes);
            for required in [
                format!("ID: PT-QA-{tag}"),
                format!("{last}, {first}"),
                "01.01.1990".into(),
                "KT1: TK".into(),
                "KT2: Privat".into(),
                "FRA".into(),
                "Heorhii Hudiiev".into(),
                "Albert-Schweitzer-Straße 56 81735 München".into(),
                "+4917622570962".into(),
                "office@gmed-health.com".into(),
            ] {
                assert!(
                    text.contains(&required),
                    "{tag} {}x{} missing {required}: {text}",
                    format.width_mm,
                    format.height_mm
                );
            }
            if let Ok(directory) = std::env::var("GMED_STICKER_QA_DIR") {
                std::fs::create_dir_all(&directory).unwrap();
                std::fs::write(
                    std::path::Path::new(&directory).join(format!(
                        "label-{tag}-{}x{}.pdf",
                        format.width_mm, format.height_mm
                    )),
                    bytes,
                )
                .unwrap();
            }
            context.patient_first_name = "Longname ".repeat(300);
            assert_eq!(
                super::patient_sticker_layout(&context).err(),
                Some(super::PATIENT_STICKER_TOO_MUCH_TEXT)
            );
        }
    }
}

#[test]
fn document_pdf_font_handles_embed_unicode_fonts() {
    let (_, regular, bold) = new_admin_pdf().unwrap();

    assert!(matches!(regular, PdfFontHandle::External(_)));
    assert!(matches!(bold, PdfFontHandle::External(_)));
}

#[test]
fn manual_generated_document_pdf_preserves_editable_text() {
    let bytes = build_manual_generated_text_pdf(
        "Terminbestätigung",
        "Terminbestätigung",
        "Sehr geehrte Damen und Herren,\n\nIndividueller Text für den Patienten.",
        "DOC-MANUAL-1",
    )
    .unwrap();

    let raw_pdf = String::from_utf8_lossy(&bytes);
    assert!(raw_pdf.contains("/BaseFont/Onest/"));
    assert!(raw_pdf.contains("/BaseFont/Onest#20SemiBold/"));

    let extracted_text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(extracted_text.contains("Dokument-Nr."));
    assert!(extracted_text.contains("DOC-MANUAL-1"));
    assert!(extracted_text.contains("Sehr geehrte Damen und Herren"));
    assert!(extracted_text.contains("Individueller Text für den Patienten"));
}

#[test]
fn free_text_document_pdf_uses_lead_agency_template() {
    let agency = legal_test_agency();
    let bytes = build_agency_free_text_document_pdf(
        &agency,
        "Freies Dokument",
        "Sehr geehrte Damen und Herren,\n\nIndividueller Text für den Patienten.",
        "ADMIN-20260831-UNITTEST0001",
    )
    .unwrap();

    let extracted_text = assert_legal_pdf_chrome(&bytes, "ADMIN-20260831-UNITTEST0001");
    assert!(extracted_text.contains("Freies Dokument"));
    assert!(extracted_text.contains("Sehr geehrte Damen und Herren"));
    assert!(extracted_text.contains("Individueller Text für den Patienten"));
}

#[test]
fn agency_template_document_pdf_prints_marked_lines_without_marks() {
    let agency = legal_test_agency();
    let text = "# Bescheinigung\n>> Datum: 10.11.2026\n\nSehr geehrte Damen und Herren,\n\
                **Wichtiger Hinweis**\n>< Mit freundlichen Grüßen";
    let bytes = build_agency_template_document_pdf(
        &agency,
        "Name der Vorlage",
        text,
        "ADMIN-20261110-UNITTEST0002",
    )
    .unwrap();
    let extracted = assert_legal_pdf_chrome(&bytes, "ADMIN-20261110-UNITTEST0002");
    for expected in [
        "Bescheinigung",
        "Datum: 10.11.2026",
        "Sehr geehrte Damen und Herren",
        "Wichtiger Hinweis",
        "Mit freundlichen Grüßen",
    ] {
        assert!(
            extracted.contains(expected),
            "missing {expected}: {extracted}"
        );
    }
    assert!(!extracted.contains("Name der Vorlage"));
    for mark in ["# ", ">>", "><", "**"] {
        assert!(
            !extracted.contains(mark),
            "mark {mark} printed: {extracted}"
        );
    }

    let bytes = build_agency_template_document_pdf(
        &agency,
        "Name der Vorlage",
        "Nur Text.",
        "ADMIN-20261110-UNITTEST0003",
    )
    .unwrap();
    let extracted = assert_legal_pdf_chrome(&bytes, "ADMIN-20261110-UNITTEST0003");
    assert!(extracted.contains("Name der Vorlage"));
}

#[test]
fn adult_legal_documents_follow_reference_structure_and_bind_dynamic_data() {
    let party = legal_test_party("Germany");
    let agency = legal_test_agency();
    let bindings = DocumentBindingOverrides {
        party_sign_place: Some("Berlin".to_string()),
        party_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        extra_release_recipients: Some("Maria Beispiel, Vertrauenskontakt".to_string()),
        ..Default::default()
    };
    let legacy: DocumentBindingOverrides = serde_json::from_value(json!({
        "party_sign_place": "Berlin",
        "consent_email": true,
        "consent_whatsapp": true
    }))
    .unwrap();
    let legacy_snapshot = generated_binding_snapshot(&legacy).unwrap();
    assert_eq!(legacy_snapshot["party_sign_place"], "Berlin");
    assert!(legacy_snapshot.get("consent_email").is_none());
    assert!(legacy_snapshot.get("consent_whatsapp").is_none());

    let release = build_adult_confidentiality_release_pdf(
        &party,
        &agency,
        &bindings,
        "SE-20260716-UNITTEST0001",
    )
    .unwrap();
    assert_signature_frames_detected(&release);
    let release_text = assert_legal_pdf_chrome(&release, "SE-20260716-UNITTEST0001");
    assert!(release_text.contains("Schweigepflichtsentbindung"));
    assert!(release_text.contains("203 StGB"));
    assert!(release_text.contains("Anlage 2"));
    assert!(!release_text.contains("Anlage 1"));
    assert!(!release_text.contains("Anlage 3"));
    assert!(!release_text.contains("Anlage 4"));
    assert!(release_text.contains("Deutschland"));
    assert!(release_text.contains("den von der Agentur beauftragten Mitarbeitenden"));
    assert!(!release_text.contains("Maria Beispiel, Vertrauenskontakt"));
    assert!(!release_text.contains('?'));

    let consent = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20260716-UNITTEST0001",
        None,
    )
    .unwrap();
    assert_signature_frames_detected(&consent);
    let consent_text = assert_legal_pdf_chrome(&consent, "EW-20260716-UNITTEST0001");
    assert!(consent_text.contains("Anlage 1"));
    assert!(consent_text.contains("Einverständniserklärung zur Datenübermittlung"));
    assert!(!consent_text.contains("Anlage 3"));
    assert!(!consent_text.contains("Informationsblatt zum Datenschutz"));
    assert!(!consent_text.contains("Kategorien der verarbeiteten personenbezogenen Daten"));
    assert!(!consent_text.contains("datenschutz@example.test"));
    assert!(consent_text.contains("Deutschland"));
    assert!(consent_text.contains("anna@example.test"));
    assert!(consent_text.contains("GMED-EDV-System"));
    assert!(consent_text.contains("Maria Beispiel, Vertrauenskontakt"));
    assert!(!consent_text.contains("[x]"));
    assert!(consent_text.contains("[ ] dass alle meine behandelnden"));
    assert!(!consent_text.contains("Threema"));
    assert!(consent_text.contains("per E-mail, WhatsApp- oder Telegram-Messenger bewusst"));
    assert!(consent_text.contains("[ ] WhatsApp-Messenger"));
    assert!(consent_text.contains("[ ] Telegram-Messenger"));
    assert!(consent_text.contains("bitte ankreuzen"));
    assert!(!consent_text.contains("GMED-Kundenkabinett"));
    assert!(!consent_text.contains('?'));

    let own = crate::consent_choices::OwnConsentChoice {
        id: Uuid::nil(),
        choices: crate::consent_choices::ConsentChoices {
            agency_processing: true,
            doctors_to_agency: true,
            channel_whatsapp: true,
            ..Default::default()
        },
        recipients: Vec::new(),
        disclosure: None,
        chosen_at: chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2026, 10, 12, 8, 5, 0).unwrap(),
        source: "lead_portal".into(),
        access_kind: Some("self".into()),
        chosen_by: Some(Uuid::nil()),
        chosen_by_name: Some("Erika Beispiel".into()),
        chosen_by_role: None,
        chosen_by_emails: vec!["erika@example.test".into()],
        lead_id: None,
    };
    let chosen = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20261012-UNITTEST0002",
        Some(&own),
    )
    .unwrap();
    assert_signature_frames_detected(&chosen);
    let chosen_text = assert_legal_pdf_chrome(&chosen, "EW-20261012-UNITTEST0002");
    assert!(chosen_text.contains("[x] dass alle meine behandelnden"));
    assert!(chosen_text.contains("[ ] dass meine erforderlichen"));
    assert!(
        chosen_text
            .contains("[ ] dass meine personenbezogenen und medizinischen Daten an folgende")
    );
    assert!(chosen_text.contains("[x] dass meine personenbezogenen und medizinischen Daten sowie"));
    assert!(chosen_text.contains("[ ] E-mail"));
    assert!(!chosen_text.contains("Threema"));
    assert!(chosen_text.contains("[x] WhatsApp-Messenger"));
    assert!(chosen_text.contains("[ ] Telegram-Messenger"));
    let mut with_threema = own.clone();
    with_threema.choices.channel_threema = true;
    let legacy = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20261012-THREEMA",
        Some(&with_threema),
    )
    .unwrap();
    let legacy_text = normalized_pdf_text(&legacy);
    assert!(
        legacy_text.contains("[x] Threema-Messenger"),
        "{legacy_text}"
    );
    assert!(
        legacy_text.contains("WhatsApp-, Telegram- oder Threema-Messenger bewusst"),
        "{legacy_text}"
    );
    assert!(chosen_text.contains("bin damit einverstanden:"));
    assert!(!chosen_text.contains("angekreuzt ist"));
    assert!(!chosen_text.contains("GMED-Kundenkabinett"));
    assert!(!chosen_text.contains("Die Auswahl hat"));
    assert!(!chosen_text.contains("Maria Beispiel, Vertrauenskontakt"));
    assert!(!chosen_text.contains('?'));
    let mut named = own.clone();
    named.choices.named_recipients = true;
    named.recipients = vec![crate::consent_choices::ConsentRecipient {
        name: "Chosen Adult Recipient".into(),
        relation: "spouse".into(),
        contact: Some("chosen@example.test".into()),
        phone: None,
        birth_date: None,
        citizenships: Vec::new(),
        scope: Some("Nur Rechnungen".into()),
        scope_codes: Vec::new(),
    }];
    named.disclosure = Some(disclosure_test_receipt(&named));
    let selected = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20261012-SELECTED",
        Some(&named),
    )
    .unwrap();
    write_consent_review_sample("adult-consent-third-parties-yes.pdf", &selected);
    assert!(
        normalized_pdf_pages(&selected)
            .last()
            .unwrap()
            .contains("Die Aufklärung gemäß")
    );
    let selected_text = normalized_pdf_text(&selected);
    assert!(
        selected_text
            .contains("[x] dass meine personenbezogenen und medizinischen Daten an folgende"),
        "{selected_text}"
    );
    assert!(
        selected_text.contains("Umfang der Auskunft: Nur Rechnungen"),
        "{selected_text}"
    );
    assert_anlage1_has_no_separate_disclosure_block(&selected_text);
    let item4 = selected_text
        .find("[x] dass meine personenbezogenen und medizinischen Daten an folgende")
        .unwrap();
    let person = selected_text.find("Chosen Adult Recipient").unwrap();
    let consent = selected_text
        .find("Ich willige ausdrücklich ein, dass GMED Test den genannten Personen")
        .expect(&selected_text);
    let channels = selected_text
        .find("dass meine personenbezogenen und medizinischen Daten sowie")
        .unwrap();
    assert!(item4 < person && person < consent && consent < channels);
    assert!(
        selected_text.contains("Weitere Informationen finden Sie im Datenschutzhinweis."),
        "{selected_text}"
    );
    assert_eq!(selected_text.matches("Chosen Adult Recipient").count(), 1);
    assert!(
        !selected_text.contains("Original Disclosure Chooser"),
        "{selected_text}"
    );
    assert!(!selected_text.contains("Kundenkabinett"), "{selected_text}");
    assert!(!selected_text.contains("Textversion"), "{selected_text}");
    assert!(
        selected_text.contains("Chosen Adult Recipient"),
        "{selected_text}"
    );
    assert!(
        !selected_text.contains("Maria Beispiel, Vertrauenskontakt"),
        "{selected_text}"
    );
    named.choices.named_recipients = false;
    named.disclosure.as_mut().unwrap().allow_disclosure = false;
    named.disclosure.as_mut().unwrap().consent_given = false;
    let unchecked = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20261012-UNCHECKED",
        Some(&named),
    )
    .unwrap();
    write_consent_review_sample("adult-consent-third-parties-no.pdf", &unchecked);
    assert!(
        normalized_pdf_text(&unchecked)
            .contains("[ ] dass meine personenbezogenen und medizinischen Daten an folgende")
    );
    assert!(!normalized_pdf_text(&unchecked).contains("Chosen Adult Recipient"));
    assert!(!normalized_pdf_text(&unchecked).contains("Ich willige ausdrücklich ein"));
    assert_anlage1_has_no_separate_disclosure_block(&normalized_pdf_text(&unchecked));
    let represented = crate::consent_choices::OwnConsentChoice {
        access_kind: Some("guardian".into()),
        chosen_by_name: Some("Viktor Zahler".into()),
        chosen_by_role: Some("bevollmächtigte Person".into()),
        ..own.clone()
    };
    let represented_pdf = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20261012-UNITTEST0004",
        Some(&represented),
    )
    .unwrap();
    let represented_text = assert_legal_pdf_chrome(&represented_pdf, "EW-20261012-UNITTEST0004");
    assert!(
        !represented_text.contains("meine eigene Auswahl"),
        "{represented_text}"
    );
    assert!(
        !represented_text.contains("Die Auswahl hat"),
        "{represented_text}"
    );
    assert!(
        !represented_text.contains("Kundenkabinett"),
        "{represented_text}"
    );

    let privacy_information =
        build_adult_privacy_information_pdf(&agency, "DS-20260716-UNITTEST0001").unwrap();
    let privacy_information_text =
        assert_legal_pdf_chrome(&privacy_information, "DS-20260716-UNITTEST0001");
    assert!(privacy_information_text.contains("Anlage 3"));
    assert!(privacy_information_text.contains("Informationsblatt zum Datenschutz"));
    assert!(
        privacy_information_text.contains("Kategorien der verarbeiteten personenbezogenen Daten")
    );
    assert!(privacy_information_text.contains("Betroffenenrechte"));
    assert!(privacy_information_text.contains("datenschutz@example.test"));
    assert!(privacy_information_text.contains("Name des Verantwortlichen"));
    assert!(privacy_information_text.contains(LEGAL_DATA_CONTROLLER_STATEMENT));
    assert!(!privacy_information_text.contains("Heorhii Hudiiev, geb. am 12.12.1994"));
    assert!(!privacy_information_text.contains("Anna Beispiel"));
    assert!(!privacy_information_text.contains('?'));
}

#[test]
fn staff_contact_lines_name_the_scope_of_information() {
    let lines = crate::routes::documents::trusted_contact_recipients_binding(&json!([
        {"name": "Inga Kurz", "phone": "+49 170 1", "scope_codes": ["medical", "organisational"]},
        {"name": "Max Muster", "scope_codes": ["all"]},
        {"name": "Ohne Umfang"}
    ]))
    .expect("lines");
    let lines: Vec<&str> = lines.lines().collect();
    assert_eq!(
        lines[0],
        "Inga Kurz, Tel.: +49 170 1; Umfang der Auskunft: medizinische und organisatorische Informationen"
    );
    assert_eq!(
        lines[1],
        "Max Muster; Umfang der Auskunft: alle Informationen"
    );
    assert_eq!(lines[2], "Ohne Umfang");
}

#[test]
fn adult_privacy_consent_omits_recipient_placeholder_when_no_recipients_exist() {
    let party = legal_test_party("Germany");
    let agency = legal_test_agency();
    let bindings = DocumentBindingOverrides {
        party_sign_place: Some("Berlin".to_string()),
        party_sign_date: NaiveDate::from_ymd_opt(2026, 9, 4),
        extra_release_recipients: None,
        ..Default::default()
    };

    let bytes = build_adult_privacy_consents_pdf(
        &party,
        &agency,
        &bindings,
        "EW-20260904-NO-RECIPIENTS",
        None,
    )
    .unwrap();
    let text = normalized_pdf_text(&bytes);

    assert!(text.contains(
        "dass meine personenbezogenen und medizinischen Daten an folgende Personen oder Institutionen übermittelt werden:"
    ));
    assert!(!text.contains("______________________________"));

    write_pdf_review_sample("gmed-sample-data-consent-empty-recipients.pdf", &bytes);
}

#[test]
fn enhanced_due_diligence_pdf_binds_risk_data_and_legal_chrome() {
    let aml = AmlEnhancedDueDiligenceBindings {
        risk_tier: Some("blacklist".to_string()),
        triggered_countries: vec!["IR".to_string()],
        internal_risk_analysis: true,
        risk_reason: Some("Wohnsitz in einem Hochrisikoland".to_string()),
        asset_origin: Some("Verkauf einer Immobilie".to_string()),
        asset_origin_evidence: vec![
            super::AmlAssetOriginEvidence {
                document_id: Uuid::new_v4(),
                filename: "Kaufvertrag.pdf".to_string(),
                uploaded_on: NaiveDate::from_ymd_opt(2026, 7, 30),
            },
            super::AmlAssetOriginEvidence {
                document_id: Uuid::new_v4(),
                filename: " ".to_string(),
                uploaded_on: None,
            },
        ],
        high_risk_country_resident: true,
        affected_third_country: Some("Iran".to_string()),
        additional_contract_partner_info: Some("Identität geprüft".to_string()),
        intended_business_relationship_info: Some("Patientenbetreuung".to_string()),
        contract_partner_asset_info: Some("Eigenmittel".to_string()),
        transaction_reasons: Some("Medizinische Behandlung".to_string()),
        planned_asset_use: Some("Behandlungskosten".to_string()),
        manager_approval_name: Some("Leitung Beispiel".to_string()),
        continuous_monitoring: Some("Prüfung jeder Zahlung".to_string()),
        sanctions_links: Some("Beispiel GmbH (geschäftlich) – seit 2019".to_string()),
        reviewer_name: Some("Bearbeiter Beispiel".to_string()),
        review_date: NaiveDate::from_ymd_opt(2026, 8, 1),
        ..Default::default()
    };
    let bytes = build_enhanced_due_diligence_pdf(
        &legal_test_party("IR"),
        &[],
        &legal_test_agency(),
        &aml,
        true,
        Some("A-20260801-0001"),
        "AML-20260801-UNITTEST0001",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "AML-20260801-UNITTEST0001");
    assert!(
        text.contains("Vertragspartner Frau Anna Beispiel"),
        "{text}"
    );
    assert!(!text.contains("Patient/in"), "{text}");

    let child = DocPartyBlock {
        name: "Mia Muster".to_string(),
        salutation: None,
        ..legal_test_party("IR")
    };
    let parents = [
        "Frau Olena Шевченко".to_string(),
        "Herr Jürgen Muster".to_string(),
    ];
    let minor = build_enhanced_due_diligence_pdf(
        &child,
        &parents,
        &legal_test_agency(),
        &aml,
        true,
        None,
        "AML-20261023-UNITTEST0004",
    )
    .unwrap();
    let minor_text = normalized_pdf_text(&minor);
    for expected in [
        "Vertragspartner Frau Olena Шевченко, Herr Jürgen Muster",
        "Patient/in Mia Muster",
    ] {
        assert!(minor_text.contains(expected), "{expected}: {minor_text}");
    }
    assert!(
        !minor_text.contains("Vertragspartner Mia Muster"),
        "{minor_text}"
    );
    assert!(text.contains("Angaben zu Verbindungen zu sanktionierten Personen"));
    assert!(text.contains("Beispiel GmbH (geschäftlich) – seit 2019"));

    assert!(text.contains("Durchführung verstärkter Sorgfaltspflichten"));
    assert!(text.contains("Blacklist / besonders hohes Risiko"));
    assert!(text.contains("Frau Anna Beispiel"));
    assert!(text.contains("A-20260801-0001"));
    assert!(text.contains("Iran"));
    assert!(text.contains("Prüfung jeder Zahlung"));
    assert!(text.contains("Nachweise zur Herkunft der Vermögenswerte"));
    assert!(text.contains("1. Kaufvertrag.pdf (hochgeladen am 30.07.2026)"));
    assert!(text.contains("2. Dokument"));
    assert!(text.contains("[X] Feststellung aufgrund der internen Risikoanalyse"));
    assert!(text.contains("[ ] Feststellung aufgrund der individuellen Prüfung"));
}

#[test]
fn enhanced_due_diligence_pdf_of_a_voluntary_check_names_the_individual_review() {
    let voluntary = AmlEnhancedDueDiligenceBindings {
        risk_tier: Some("individual".to_string()),
        internal_risk_analysis: true,
        risk_reason: Some("Ungewöhnlich hohe Vorauszahlung".to_string()),
        manager_approval_name: Some("Leitung Beispiel".to_string()),
        continuous_monitoring: Some("Prüfung jeder Zahlung".to_string()),
        reviewer_name: Some("Bearbeiter Beispiel".to_string()),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 11),
        ..Default::default()
    };
    let boxes = super::aml_risk_finding_boxes(&voluntary, false);
    assert_eq!(boxes, (false, true));
    let bytes = build_enhanced_due_diligence_pdf(
        &legal_test_party("DE"),
        &[],
        &legal_test_agency(),
        &voluntary,
        false,
        None,
        "AML-20261011-UNITTEST0002",
    )
    .unwrap();
    let text = normalized_pdf_text(&bytes);
    assert!(text.contains("Einzelfallprüfung"));
    assert!(text.contains("[ ] Feststellung aufgrund der internen Risikoanalyse"));
    assert!(text.contains("[X] Feststellung aufgrund der individuellen Prüfung"));

    let bytes = build_enhanced_due_diligence_pdf(
        &legal_test_party("DE"),
        &[],
        &legal_test_agency(),
        &voluntary,
        true,
        None,
        "AML-20261011-UNITTEST0003",
    )
    .unwrap();
    let text = normalized_pdf_text(&bytes);
    assert!(text.contains("Risikobewertung Stufe 2 oder höher"));
    assert!(!text.contains("Einzelfallprüfung"));
    assert!(text.contains("[X] Feststellung aufgrund der internen Risikoanalyse"));
    assert!(text.contains("[ ] Feststellung aufgrund der individuellen Prüfung"));

    for (internal, individual) in [(true, false), (false, true), (false, false)] {
        let triggered = AmlEnhancedDueDiligenceBindings {
            risk_tier: Some("blacklist".to_string()),
            internal_risk_analysis: internal,
            individual_review: individual,
            ..voluntary.clone()
        };
        let boxes = super::aml_risk_finding_boxes(&triggered, true);
        assert_eq!(boxes, (internal, individual));
    }
}

#[test]
fn generated_document_file_name_joins_the_words_with_one_underscore() {
    let name = "Patientenformular – Angaben und Erklärungen · Anna MusterA · 2026-10-11";
    let file = super::generated_document_file_name(name, "pdf");
    assert_eq!(
        file,
        "Patientenformular_Angaben_und_Erklärungen_Anna_MusterA_2026-10-11.pdf"
    );

    let template = document_template_by_id("gwg_identification").unwrap();
    let at = Utc.with_ymd_and_hms(2026, 10, 11, 9, 30, 0).unwrap();
    let name = super::default_generated_document_name(template, "Maria MusterA", at, "de");
    assert_eq!(
        name,
        "Dokumentationsbogen natürliche Personen · Maria MusterA · 11.10.2026"
    );
    assert_eq!(
        super::generated_document_file_name(&name, "pdf"),
        "Dokumentationsbogen_natürliche_Personen_Maria_MusterA_11.10.2026.pdf"
    );

    let name = " Einladungsschreiben (Visum) - Ben__Muster / Kopie ";
    assert_eq!(
        super::generated_document_file_name(name, "docx"),
        "Einladungsschreiben_Visum_Ben_Muster_Kopie.docx"
    );
    assert_eq!(
        super::generated_document_file_name(" – · ", "pdf"),
        "Dokument.pdf"
    );
}

#[test]
fn gwg_increased_risk_needs_a_reason_for_the_internal_analysis() {
    let ticked = AmlEnhancedDueDiligenceBindings {
        internal_risk_analysis: true,
        ..Default::default()
    };
    assert!(!super::gwg_increased_risk(&ticked, false));
    let blank_reason = AmlEnhancedDueDiligenceBindings {
        individual_review: true,
        risk_reason: Some("  ".to_string()),
        ..ticked.clone()
    };
    assert!(!super::gwg_increased_risk(&blank_reason, false));
    let with_reason = AmlEnhancedDueDiligenceBindings {
        risk_reason: Some("Ungewöhnlich hohe Vorauszahlung".to_string()),
        ..ticked.clone()
    };
    assert!(super::gwg_increased_risk(&with_reason, false));
    let reviewed = AmlEnhancedDueDiligenceBindings {
        internal_risk_analysis: false,
        individual_review: true,
        ..with_reason.clone()
    };
    assert!(super::gwg_increased_risk(&reviewed, false));
    let reason_only = AmlEnhancedDueDiligenceBindings {
        internal_risk_analysis: false,
        ..with_reason
    };
    assert!(!super::gwg_increased_risk(&reason_only, false));
    assert!(super::gwg_increased_risk(&ticked, true));
}

#[test]
fn gwg_increased_risk_is_no_longer_set_by_the_risk_tier_or_a_pep() {
    for tier in ["blacklist", "high_risk", "pep"] {
        let tiered = AmlEnhancedDueDiligenceBindings {
            risk_tier: Some(tier.to_string()),
            pep_contract_partner: tier == "pep",
            high_risk_country_resident: tier == "high_risk",
            ..Default::default()
        };
        assert!(!super::gwg_increased_risk(&tiered, false), "{tier}");
        assert!(super::gwg_increased_risk(&tiered, true), "{tier}");
    }
}

#[test]
fn gwg_sheet_ignores_what_the_wizard_filled_in_for_a_parent_who_is_not_counted() {
    let automatic = AmlEnhancedDueDiligenceBindings {
        internal_risk_analysis: true,
        risk_reason: Some(super::AML_AUTOMATIC_BLACKLIST_REASON.to_string()),
        affected_third_country: Some("Iran".to_string()),
        high_risk_country_transaction: true,
        ..Default::default()
    };
    assert!(!super::gwg_increased_risk(&automatic, false));
    assert!(super::gwg_increased_risk(&automatic, true));
    let uncounted = vec!["IR".to_string()];
    assert!(super::aml_country_ticks_of_uncounted_parents(
        &automatic, &uncounted
    ));
    assert!(!super::aml_country_ticks_of_uncounted_parents(
        &automatic,
        &[]
    ));
    let other = AmlEnhancedDueDiligenceBindings {
        affected_third_country: Some("Iran, Nordkorea".to_string()),
        ..automatic.clone()
    };
    assert!(!super::aml_country_ticks_of_uncounted_parents(
        &other, &uncounted
    ));
    let unnamed = AmlEnhancedDueDiligenceBindings {
        affected_third_country: None,
        ..automatic
    };
    assert!(!super::aml_country_ticks_of_uncounted_parents(
        &unnamed, &uncounted
    ));
}

fn recorded_roles(generated: &super::GeneratedPdf) -> Vec<&str> {
    generated
        .signature_anchors
        .iter()
        .map(|anchor| anchor.role.as_str())
        .collect()
}

fn assert_nothing_medical_or_assessed(text: &str) {
    for word in [
        "Prüfstufe",
        "Diagnose",
        "Befund",
        "Klinik",
        "Arzt",
        "Behandlung",
        "Bearbeiter",
        "Risikostufe",
    ] {
        assert!(!text.contains(word), "{word} in {text}");
    }
}

fn viktor_disclosure() -> crate::routes::lead_payer_link::PayerSelfDisclosure {
    crate::routes::lead_payer_link::PayerSelfDisclosure {
        mode: "link",
        payer_type: "person".to_string(),
        submitted_at: Utc.with_ymd_and_hms(2026, 10, 6, 10, 2, 0).unwrap(),
        confirmed_email: Some("viktor.zahler@example.com".to_string()),
        salutation: Some("mr".to_string()),
        first_name: Some("Viktor".to_string()),
        last_name: Some("Zahler".to_string()),
        date_of_birth: NaiveDate::from_ymd_opt(1970, 5, 1),
        birth_place: Some("Graz".to_string()),
        birth_country: Some("AT".to_string()),
        citizenships: vec!["AT".to_string()],
        street: Some("Ringstraße 9".to_string()),
        zip: Some("1010".to_string()),
        city: Some("Wien".to_string()),
        country: Some("AT".to_string()),
        occupation: Some("Kaufmann".to_string()),
        id_document_type: Some("passport".to_string()),
        id_document_number: Some("P1234567".to_string()),
        id_issuing_authority: Some("BH Wien".to_string()),
        id_issuing_country: Some("AT".to_string()),
        id_valid_until: NaiveDate::from_ymd_opt(2031, 12, 31),
        id_copy_on_file: true,
        relationship_kind: Some("other".to_string()),
        relationship: Some("Onkel".to_string()),
        funds_sources: vec!["Ersparnisse".to_string()],
        payment_route: crate::routes::lead_payer::Declaration {
            payment_method: Some("bank_transfer".to_string()),
            account_country: Some("AT".to_string()),
            account_holder: Some("Viktor Zahler".to_string()),
            bank_name: Some("Beispielbank".to_string()),
            via_third_party: Some(false),
            ..Default::default()
        },
        pep_self: Some(false),
        pep_related: Some(true),
        pep_related_details: Some("Bruder, Bürgermeister".to_string()),
        high_risk_country: Some(false),
        sanctions_links: Some(false),
        privacy_ack_at: Some(Utc.with_ymd_and_hms(2026, 10, 6, 9, 0, 0).unwrap()),
        privacy_text_version: Some("payer-privacy-2026-10-06".to_string()),
        contact_channels: vec!["email".to_string(), "phone".to_string()],
        ..Default::default()
    }
}

#[test]
fn the_paper_self_disclosure_leaves_the_payers_answers_to_be_filled_in() {
    let paper = crate::routes::lead_payer_link::PayerSelfDisclosure {
        mode: "link",
        payer_type: "person".to_string(),
        first_name: Some("Viktor".to_string()),
        last_name: Some("Zahler".to_string()),
        citizenships: vec!["IR".to_string()],
        relationship_kind: Some("other".to_string()),
        relationship: Some("Onkel".to_string()),
        paper: true,
        ..Default::default()
    };
    let generated = super::build_payer_self_disclosure_pdf(
        &paper,
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-SD-PAPER",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["payer"]);
    let text = normalized_pdf_text(&generated);
    assert!(
        text.contains("auf Papier ausgefüllt und eigenhändig unterschrieben"),
        "{text}"
    );
    assert!(!text.contains("übermittelt am"), "{text}");
    assert!(text.contains("Viktor Zahler"), "{text}");
    assert!(text.contains("Onkel"), "{text}");
    assert!(text.contains("Kopie beigefügt"), "{text}");
    assert!(text.contains("Herr"), "{text}");
    assert!(text.contains("_____"), "{text}");
    assert!(!text.contains("keine Angabe"), "{text}");
    let sent = normalized_pdf_text(
        &super::build_payer_self_disclosure_pdf(
            &viktor_disclosure(),
            "Mia Muster",
            &legal_test_agency(),
            None,
            "DOC-PAYER-SD-SENT",
        )
        .unwrap(),
    );
    assert!(!sent.contains("auf Papier"), "{sent}");
    assert!(!sent.contains("Kopie beigefügt"), "{sent}");
}

#[test]
fn the_payers_self_disclosure_omits_the_high_risk_country_question_not_asked() {
    let not_asked = crate::routes::lead_payer_link::PayerSelfDisclosure {
        high_risk_country: None,
        high_risk_country_code: None,
        ..viktor_disclosure()
    };
    let generated = super::build_payer_self_disclosure_pdf(
        &not_asked,
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-SD-0003",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    assert!(!text.contains("Drittstaat mit hohem Risiko"), "{text}");
    assert!(!text.contains("keine Angabe"), "{text}");
    assert!(text.contains("Bezug zu Sanktionen nein"), "{text}");
    let answered = super::build_payer_self_disclosure_pdf(
        &viktor_disclosure(),
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-SD-0004",
    )
    .unwrap();
    assert!(
        normalized_pdf_text(&answered).contains("Bezug zu einem Drittstaat mit hohem Risiko nein")
    );
}

#[test]
fn the_payers_self_disclosure_prints_its_own_answers_and_one_payer_signature() {
    let generated = super::build_payer_self_disclosure_pdf(
        &viktor_disclosure(),
        "Mia Muster",
        &legal_test_agency(),
        Some("A-20261006-0001"),
        "DOC-PAYER-SD-0001",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["payer"]);
    assert_signature_frames_detected(&generated);
    let text = assert_legal_pdf_chrome(&generated, "DOC-PAYER-SD-0001");
    assert_nothing_medical_or_assessed(&text);
    for expected in [
        "Selbstauskunft",
        "der zahlenden Person (Zahler/in) – freiwillige Anwendung der GwG-Sorgfaltsmaßnahmen durch GMED (kein Verpflichteter nach § 2 GwG)",
        "Kostenübernahme für Mia Muster",
        "übermittelt am 06.10.2026 um 12:02 über den gesicherten Fragebogen (bestätigte E-Mail: viktor.zahler@example.com)",
        "A-20261006-0001",
        "1. Angaben zur Person",
        "Herr",
        "Viktor Zahler",
        "01.05.1970",
        "Graz (Österreich)",
        "Ringstraße 9, 1010 Wien, Österreich",
        "Kaufmann",
        "2. Ausweisdokument",
        "Reisepass",
        "P1234567",
        "Kopie übermittelt ja",
        "3. Beziehung zur Patientin / zum Patienten",
        "Onkel",
        "4. Herkunft der Mittel",
        "Ersparnisse",
        "Nachweis übermittelt nein",
        "5. Zahlungsweg",
        "Überweisung · Konto in Österreich · Kontoinhaber/in: Viktor Zahler · Bank: Beispielbank",
        "6. Erklärungen",
        "ja – Bruder, Bürgermeister",
        "7. Datenschutz",
        "Datenschutzhinweise zur Kenntnis genommen am 06.10.2026 (Fassung vom 06.10.2026)",
        "E-Mail, Telefon",
        "8. Versicherung",
        "Ich versichere, dass die vorstehenden Angaben vollständig und richtig sind",
        "teile ich dies GMED unverzüglich mit.",
        "Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist",
        "Unterschrift Zahlende Person (Zahler/in)",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("Wirtschaftlich Berechtigte"));
    assert!(!text.contains("§ 11 Abs. 6 GwG"), "{text}");
    assert!(!text.contains("nach dem Geldwäschegesetz"), "{text}");

    let company = crate::routes::lead_payer_link::PayerSelfDisclosure {
        organisation: true,
        payer_type: "company".to_string(),
        first_name: None,
        last_name: None,
        organisation_name: Some("Beispiel GmbH".to_string()),
        legal_form: Some("GmbH".to_string()),
        vat_id: Some("DE123456789".to_string()),
        payment_reason: Some("Arbeitgeber übernimmt die Kosten".to_string()),
        register_court: Some("Amtsgericht Köln".to_string()),
        register_number: Some("HRB 12345".to_string()),
        industry: Some("Handel".to_string()),
        representative_first_name: Some("Max".to_string()),
        representative_last_name: Some("Muster".to_string()),
        representative_role: Some("Geschäftsführer".to_string()),
        beneficial_owners: vec![crate::routes::lead_payer_link::PayerOwnerLine {
            name: "Erika Muster".to_string(),
            date_of_birth: NaiveDate::from_ymd_opt(1965, 3, 1),
            share_percent: "60.00".to_string(),
            ..Default::default()
        }],
        ..viktor_disclosure()
    };
    let generated = super::build_payer_self_disclosure_pdf(
        &company,
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-SD-0002",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["payer"]);
    let text = assert_legal_pdf_chrome(&generated, "DOC-PAYER-SD-0002");
    assert_nothing_medical_or_assessed(&text);
    for expected in [
        "1. Angaben zur Organisation",
        "Beispiel GmbH",
        "Unternehmen",
        "Rechtsform GmbH",
        "USt-IdNr. DE123456789",
        "Grund der Zahlung Arbeitgeber übernimmt die Kosten",
        "HRB 12345",
        "Max Muster, Geschäftsführer",
        "2. Ausweisdokument der vertretungsberechtigten Person",
        "3. Wirtschaftlich Berechtigte",
        "Erika Muster, geb. am 01.03.1965, Anteil 60,00 %",
        "Vertretungsberechtigte Personen oder wirtschaftlich Berechtigte",
        "Wir versichern",
        "teilen wir dies GMED unverzüglich mit",
        "Für Beispiel GmbH: Max Muster, Geschäftsführer",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }

    let parent = crate::routes::lead_payer_link::PayerSelfDisclosure {
        mode: "cabinet",
        ..viktor_disclosure()
    };
    let generated = super::build_payer_self_disclosure_pdf(
        &parent,
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-SD-0003",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    assert!(
        text.contains("um 12:02 über das Patientenportal."),
        "{text}"
    );
}

#[test]
fn the_statement_about_the_payer_is_confirmed_by_the_payer() {
    let statement = super::PatientPayerStatement {
        organisation: false,
        payer_type: "person".to_string(),
        payer_name: Some("Viktor Zahler".to_string()),
        relationship: super::payer_relationship_label(Some("friend"), Some("ignored")),
        contact_consent_at: Some(Utc.with_ymd_and_hms(2026, 10, 3, 8, 0, 0).unwrap()),
        payment_background: Some("Er unterstützt die Familie.".to_string()),
        request_sent_at: Some(Utc.with_ymd_and_hms(2026, 10, 4, 8, 0, 0).unwrap()),
        signer: Some("Viktor Zahler".to_string()),
    };
    let generated = super::build_patient_payer_statement_pdf(
        &statement,
        "Mia Muster",
        &legal_test_agency(),
        Some("A-20261006-0001"),
        "DOC-PAYER-ST-0001",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["payer"]);
    assert_signature_frames_detected(&generated);
    let text = assert_legal_pdf_chrome(&generated, "DOC-PAYER-ST-0001");
    assert_nothing_medical_or_assessed(&text);
    for expected in [
        "Erklärung zur Kostenübernahme durch Dritte",
        "Angaben der Patientenseite zur zahlenden Person und Bestätigung der zahlenden Person",
        "Anfrage gesendet am",
        "04.10.2026",
        "1. Angaben in der Anfrage",
        "Wer zahlt? Eine andere Person oder Organisation",
        "Art des Zahlers Person",
        "Viktor Zahler",
        "Freund/in",
        "erteilt am 03.10.2026",
        "2. Bestätigung der zahlenden Person",
        "Ich übernehme die Kosten aus eigenem Entschluss.",
        "Einzelheiten regelt die Kostenübernahmeerklärung.",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("Warum zahlt diese Person?"), "{text}");
    assert!(!text.contains("Er unterstützt die Familie."), "{text}");
    assert!(!text.contains("ignored"));

    let organisation = super::PatientPayerStatement {
        organisation: true,
        payer_type: "insurance".to_string(),
        payer_name: Some("Beispiel Versicherung AG".to_string()),
        payment_background: None,
        signer: super::payer_signer_line(
            Some("Max"),
            Some("Muster"),
            Some("Beispiel Versicherung AG"),
            Some("Vorstand"),
        ),
        ..statement
    };
    let generated = super::build_patient_payer_statement_pdf(
        &organisation,
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-ST-0002",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    assert!(text.contains("Art des Zahlers Versicherung"), "{text}");
    assert!(
        text.contains("Warum zahlt diese Person? keine Angabe"),
        "{text}"
    );
    assert!(text.contains("Wir übernehmen die Kosten"), "{text}");
    assert!(
        text.contains("Für Beispiel Versicherung AG: Max Muster, Vorstand"),
        "{text}"
    );
}

#[test]
fn the_payers_copy_of_the_cost_estimate_lists_service_types_only() {
    let line = |description: &str, notes: Option<&str>, gross: &str, vat: &str| {
        GeneratedContractLineItem {
            description_items: None,
            localized_sections: Vec::new(),
            description: description.to_string(),
            quantity: "1".to_string(),
            unit_price: gross.to_string(),
            line_gross: gross.to_string(),
            vat_rate: Some(vat.to_string()),
            is_cost_passthrough: false,
            notes: notes.map(str::to_string),
            tax_profile_id: None,
            vat_category: None,
            exemption_reason: None,
        }
    };
    let mut items = vec![
        GeneratedContractLineItem {
            description_items: Some(vec![crate::service_description::ServiceDescriptionItem {
                id: "scope".to_string(),
                text: "Begleitung zur Herzkatheteruntersuchung in der Beispielklinik".to_string(),
            }]),
            ..line(
                "Organisation der Kardiologie-Termine bei Dr. Beispiel",
                Some("Begleitung zur Herzkatheteruntersuchung in der Beispielklinik"),
                "1.000,00 €",
                "19",
            )
        },
        line(
            "Zweitmeinung Onkologie Beispielklinikum",
            None,
            "500,00 €",
            "19",
        ),
        line(
            "Interpreter support",
            Some("Dolmetscher im Herzzentrum"),
            "300,00 €",
            "19",
        ),
        line(super::ESTIMATED_OUTLAYS_DESCRIPTION, None, "50,00 €", "0"),
    ];
    items[3].is_cost_passthrough = true;
    let catalog = vec![(
        "interpreter support".to_string(),
        "interpreter_hours".to_string(),
    )];
    let rows = super::payer_estimate_rows(&items, &catalog);
    assert_eq!(
        rows.iter().map(|(label, _)| *label).collect::<Vec<_>>(),
        [
            "Leistungen der Agentur",
            "Dolmetscher- und Übersetzungsleistungen"
        ]
    );
    assert_eq!(super::format_eur_decimal(rows[0].1), "1.500,00 €");
    assert_eq!(super::format_eur_decimal(rows[1].1), "300,00 €");

    let context = GeneratedSingleOrderContext {
        has_flat_fee: true,
        language: "de".to_string(),
        auto_name: "Kostenvoranschlag (Ausfertigung Zahler/in)".to_string(),
        title_override: None,
        patient_pid: "LEAD-PAYER".to_string(),
        party: legal_test_party("DE"),
        agency: AgencyContractSettings {
            bank_holder: Some("GMED Testkonto".to_string()),
            bank_name: Some("Testbank".to_string()),
            bank_iban: Some("DE00 0000 0000 0000 0000 00".to_string()),
            ..legal_test_agency()
        },
        order_number: "EA-2026-0042".to_string(),
        contract_number: Some("RV-2026-0042".to_string()),
        order_sequence: 1,
        order_date: NaiveDate::from_ymd_opt(2026, 10, 6),
        document_date: NaiveDate::from_ymd_opt(2026, 10, 7),
        contract_date: None,
        specialties: Some("Kardiologie".to_string()),
        examination_purpose: Some("kardiologischen Untersuchung".to_string()),
        treatment_purpose: None,
        order_components: None,
        period_from: None,
        period_to: None,
        payer: Some(DocPartyBlock {
            name: "Viktor Zahler".to_string(),
            street: Some("Ringstraße 9".to_string()),
            zip: Some("1010".to_string()),
            city: Some("Wien".to_string()),
            country: Some("AT".to_string()),
            ..Default::default()
        }),
        quote_number: Some("KV-2026-0042".to_string()),
        line_items: items.clone(),
        total_net: Some("1.850,00 €".to_string()),
        total_vat: Some("342,00 €".to_string()),
        total_gross: Some("2.192,00 €".to_string()),
        party_sign_place: None,
        party_sign_date: None,
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: None,
        generated_at: Utc.with_ymd_and_hms(2026, 10, 6, 10, 0, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };
    let generated =
        super::build_payer_cost_estimate_pdf(&context, &catalog, "DOC-PAYER-KV").unwrap();
    assert_eq!(recorded_roles(&generated), ["payer", "agency"]);
    assert_signature_frames_detected(&generated);
    let text = assert_legal_pdf_chrome(&generated, "KV-2026-0042-Z");
    assert!(text.contains("Kostenvoranschlag Nr. :"), "{text}");
    assert!(text.contains("KV-2026-0042"), "{text}");
    assert!(text.contains("07.10.2026"), "{text}");
    for expected in [
        "Anlage zur Kostenübernahmeerklärung",
        "KOSTENVORANSCHLAG",
        "ZUM 1. EINZELAUFTRAG",
        "Ausfertigung für die zahlende Person (Zahler/in)",
        "Zahler/in: Viktor Zahler, Ringstraße 9, 1010 Wien, Österreich",
        "LEISTUNGSART",
        "Leistungen der Agentur",
        "1.500,00 €",
        "Dolmetscher- und Übersetzungsleistungen",
        "300,00 €",
        "Nettowert: 1.800,00 €",
        "MwSt. 19%: 342,00 €",
        "Voraussichtliche Auslagen: 50,00 €",
        "Gesamtsumme: 2.192,00 €",
        super::PAYER_COST_ESTIMATE_PRIVACY_SENTENCE,
        "IBAN",
        "Unterschrift Zahler/in",
        "Unterschrift, Stempel",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    for item in &items[..3] {
        assert!(!text.contains(&item.description), "{}", item.description);
        if let Some(notes) = &item.notes {
            assert!(!text.contains(notes.as_str()), "{notes}");
        }
    }
    for word in [
        "Herzkatheter",
        "Kardiologie",
        "Onkologie",
        "Beispielklinik",
        "Dr. Beispiel",
        "Herzzentrum",
        "12.04.1988",
        "Behandlungs-",
        "Komplikationen",
    ] {
        assert!(!text.contains(word), "{word} in {text}");
    }
}

#[test]
fn the_payers_signer_line_and_relationship_are_german() {
    assert_eq!(
        super::payer_signer_line(Some("Viktor"), Some("Zahler"), None, None).as_deref(),
        Some("Viktor Zahler")
    );
    assert_eq!(
        super::payer_signer_line(
            Some("Max"),
            Some("Muster"),
            Some("Beispiel GmbH"),
            Some("Geschäftsführer")
        )
        .as_deref(),
        Some("Für Beispiel GmbH: Max Muster, Geschäftsführer")
    );
    assert_eq!(super::payer_signer_line(None, None, None, None), None);
    assert_eq!(
        super::payer_relationship_label(Some("parent"), None).as_deref(),
        Some("Elternteil")
    );
    assert_eq!(
        super::payer_relationship_label(Some("other"), Some(" Onkel ")).as_deref(),
        Some("Onkel")
    );
    for template in [
        "payer_self_disclosure",
        "patient_payer_statement",
        "payer_cost_estimate",
    ] {
        let definition = document_template_by_id(template).unwrap();
        assert_eq!(definition.languages, ["de"]);
        assert_eq!(definition.default_status, "active");
        assert_eq!(definition.default_visibility, "internal");
        assert!(!definition.is_medical);
        assert!(is_fixed_legal_document_template(template));
        assert!(is_lead_allowed_document_template(template));
    }
}

fn assert_no_assessment_or_medical_data(text: &str) {
    let intros = [
        super::THIRD_PARTY_DISCLOSURE_INTRO,
        super::THIRD_PARTY_DISCLOSURE_INTRO_OWN_REPRESENTED,
        super::THIRD_PARTY_DISCLOSURE_INTRO_REPRESENTED,
        super::THIRD_PARTY_DISCLOSURE_INTRO_PARENTS,
        super::THIRD_PARTY_DISCLOSURE_INTRO_SOLE_PARENT,
        super::THIRD_PARTY_DISCLOSURE_INTRO_VORMUND,
    ];
    assert!(intros.iter().any(|intro| text.contains(intro)), "{text}");
    let text = &intros
        .iter()
        .fold(text.to_string(), |text, intro| text.replace(intro, ""));
    assert_nothing_medical_or_assessed(text);
    for word in [
        "Risiko",
        "Punkte",
        "Treffer",
        "Sanktionsliste",
        "Prüfung",
        "Verdacht",
        "Kostenvoranschlag",
        "Kostenkalkulation",
        "Zweitmeinung",
        "Anfragegrund",
    ] {
        assert!(!text.contains(word), "{word} in {text}");
    }
}

fn anna_lead_disclosure() -> super::LeadSelfDisclosure {
    super::LeadSelfDisclosure {
        submitted_at: Some(Utc.with_ymd_and_hms(2026, 10, 7, 8, 30, 0).unwrap()),
        salutation: Some("ms".to_string()),
        first_name: "Anna".to_string(),
        middle_name: Some("Maria".to_string()),
        last_name: "Muster".to_string(),
        former_names: Some("Anna Beispiel".to_string()),
        date_of_birth: NaiveDate::from_ymd_opt(1988, 4, 12),
        birth_place: Some("Kyiv".to_string()),
        birth_country: Some("UA".to_string()),
        citizenships: vec!["UA".to_string(), "DE".to_string()],
        street: Some("Musterweg 1".to_string()),
        zip: Some("10115".to_string()),
        city: Some("Berlin".to_string()),
        country: Some("DE".to_string()),
        habitual_residence_country: Some("AT".to_string()),
        email: Some("anna.muster@example.com".to_string()),
        phone: Some("+49 30 100001".to_string()),
        id_document_type: Some("passport".to_string()),
        id_document_number: Some("FA7654321".to_string()),
        id_issuing_authority: Some("Passamt 8031".to_string()),
        id_issuing_country: Some("UA".to_string()),
        id_issued_on: NaiveDate::from_ymd_opt(2021, 2, 1),
        id_valid_until: NaiveDate::from_ymd_opt(2031, 1, 31),
        has_representative: Some(true),
        under_guardianship: Some(false),
        acting_persons: vec![super::LeadDisclosurePerson {
            role: "Bevollmächtigte/r Vertreter/in",
            name: "Ben Muster".to_string(),
            ..Default::default()
        }],
        invoice_recipient: Some(super::LeadDisclosureRecipient {
            third_party: false,
            is_payer: Some(false),
            email: Some("rechnung.anna@example.com".to_string()),
            ..Default::default()
        }),
        payer: Some(super::LeadDisclosurePayer {
            payer_type: "person".to_string(),
            name: Some("Viktor Zahler".to_string()),
            relationship: Some("Onkel".to_string()),
            citizenships: vec!["AT".to_string()],
            country: Some("AT".to_string()),
            city: Some("Wien".to_string()),
            email: Some("viktor.zahler@example.com".to_string()),
            phone: Some("+43 1 234567".to_string()),
            ..Default::default()
        }),
        acts_on_own_account: Some(true),
        pep_self: Some(false),
        pep_related: Some(true),
        pep_related_details: Some("Bruder, Bürgermeister".to_string()),
        sanctions_links: Some(false),
        pep_office: Some("Bürgermeister".to_string()),
        pep_country: Some("UA".to_string()),
        pep_period: Some("2015 bis 2020".to_string()),
        pep_relationship: Some("Bruder".to_string()),
        payer_funds_source: Some("inheritance_gift".to_string()),
        payer_funds_description: Some("Erbe der Eltern".to_string()),
        occupation: Some("Lehrerin".to_string()),
        sector: Some("Bildung".to_string()),
        payment_background: Some("Der Onkel unterstützt die Familie.".to_string()),
        relationship_since: Some("seit der Geburt".to_string()),
        residence_since: Some("2019".to_string()),
        stay_reason: Some("work".to_string()),
        stay_reason_details: Some("Lehrerin an einer Schule".to_string()),
        former_citizenships: vec!["SY".to_string()],
        ..Default::default()
    }
}

#[test]
fn the_lead_self_disclosure_is_a_fixed_internal_lead_document() {
    let definition = document_template_by_id("lead_self_disclosure").unwrap();
    assert_eq!(definition.art, "lead_self_disclosure");
    assert_eq!(definition.category, "compliance_aml");
    assert_eq!(definition.default_visibility, "internal");
    assert_eq!(definition.default_status, "active");
    assert_eq!(definition.languages, ["de"]);
    assert_eq!(
        definition.label,
        "Patientenformular – Angaben und Erklärungen"
    );
    assert!(!definition.is_medical);
    assert!(is_fixed_legal_document_template("lead_self_disclosure"));
    assert!(is_lead_allowed_document_template("lead_self_disclosure"));
    assert_eq!(super::lead_funds_source_label("income"), "Einkommen");
    assert_eq!(
        super::lead_funds_source_label("inheritance_gift"),
        "Erbschaft / Schenkung"
    );
    assert_eq!(
        super::lead_funds_source_label("asset_sale"),
        "Verkauf von Vermögenswerten"
    );
}

#[test]
fn the_lead_self_disclosure_and_consent_print_the_same_named_people() {
    let mut choice: crate::consent_choices::OwnConsentChoice = serde_json::from_value(json!({
        "id": Uuid::nil(), "choices": { "agency_processing": true,
            "doctors_to_agency": true, "data_system": true, "named_recipients": true },
        "chosen_at": "2026-10-16T12:00:00Z", "source": "lead_portal",
        "recipients": [
            { "name": "Max Named", "relation": "friend", "contact": "max@example.test", "scope": "Nur Rechnungen" },
            { "name": "Olga Named", "relation": "relative", "contact": "+49 151 000000", "scope": "Nur Termine" }
        ]
    })).unwrap();
    choice.disclosure = Some(disclosure_test_receipt(&choice));
    let mut data = anna_lead_disclosure();
    data.consent_choice = Some(choice.clone());
    let agency = legal_test_agency();
    let form = super::build_lead_self_disclosure_pdf(&data, &agency, None, "FORM-NAMED").unwrap();
    let consent = build_adult_privacy_consents_pdf(
        &legal_test_party("Germany"),
        &agency,
        &DocumentBindingOverrides::default(),
        "CONSENT-NAMED",
        Some(&choice),
    )
    .unwrap();
    assert_signature_frames_detected(&form);
    for pdf in [&form, &consent] {
        let text = normalized_pdf_text(pdf);
        for line in choice.recipient_lines() {
            assert!(text.contains(&line), "{line}: {text}");
        }
        assert!(!text.contains("Kundenkabinett"), "{text}");
        assert!(!text.contains("Textversion"), "{text}");
    }
    assert!(
        normalized_pdf_text(&form).contains("[x] Ja, folgende Person(en)"),
        "the patient form keeps its own disclosure block"
    );
    let consent_text = normalized_pdf_text(&consent);
    assert_anlage1_has_no_separate_disclosure_block(&consent_text);
    assert_eq!(
        consent_text.matches("Max Named").count(),
        1,
        "the persons are printed once, under item 4: {consent_text}"
    );
    write_consent_review_sample("patient-form-third-parties-yes.pdf", &form);
    let mut legacy = data.clone();
    legacy.consent_choice.as_mut().unwrap().disclosure = None;
    let legacy_form =
        super::build_lead_self_disclosure_pdf(&legacy, &agency, None, "FORM-LEGACY").unwrap();
    let legacy_text = normalized_pdf_text(&legacy_form);
    for line in choice.recipient_lines() {
        assert!(legacy_text.contains(&line), "{legacy_text}");
    }
    assert!(
        !legacy_text.contains("Ich willige ausdrücklich ein"),
        "no fabricated new decision: {legacy_text}"
    );
    let choice = data.consent_choice.as_mut().unwrap();
    choice.choices.named_recipients = false;
    choice.disclosure.as_mut().unwrap().allow_disclosure = false;
    choice.disclosure.as_mut().unwrap().consent_given = false;
    let withdrawn = super::build_lead_self_disclosure_pdf(&data, &agency, None, "FORM-NO").unwrap();
    let text = normalized_pdf_text(&withdrawn);
    assert!(
        text.contains("[x] Nein, nur ich selbst und meine Vertretung."),
        "{text}"
    );
    assert!(
        text.contains(super::THIRD_PARTY_DISCLOSURE_INTRO_OWN_REPRESENTED),
        "{text}"
    );
    assert!(!text.contains("Max Named"), "{text}");
    assert!(!text.contains("Olga Named"), "{text}");
    data.consent_choice.as_mut().unwrap().disclosure = None;
    let unanswered =
        super::build_lead_self_disclosure_pdf(&data, &agency, None, "FORM-UNANSWERED").unwrap();
    let text = normalized_pdf_text(&unanswered);
    assert!(
        text.contains("[x] Nein, nur ich selbst und meine Vertretung."),
        "{text}"
    );
    assert!(text.contains("[ ] Ja, folgende Person(en)"), "{text}");
    data.consent_choice = None;
    let without_choice =
        super::build_lead_self_disclosure_pdf(&data, &agency, None, "FORM-NONE").unwrap();
    let text = normalized_pdf_text(&without_choice);
    assert!(
        text.contains("[x] Nein, nur ich selbst und meine Vertretung."),
        "{text}"
    );
    data.has_representative = Some(false);
    data.under_guardianship = None;
    data.acting_persons.clear();
    let alone = super::build_lead_self_disclosure_pdf(&data, &agency, None, "FORM-ALONE").unwrap();
    let text = normalized_pdf_text(&alone);
    assert!(text.contains("[x] Nein, nur ich selbst."), "{text}");
    assert!(text.contains(super::THIRD_PARTY_DISCLOSURE_INTRO), "{text}");
    assert!(!text.contains("meine Vertretung"), "{text}");
}

#[test]
fn the_lead_self_disclosure_prints_the_answers_and_one_patient_signature() {
    let generated = super::build_lead_self_disclosure_pdf(
        &super::LeadSelfDisclosure {
            sign_place: Some("Berlin".to_string()),
            ..anna_lead_disclosure()
        },
        &legal_test_agency(),
        Some("A-20261007-0001"),
        "DOC-LEAD-SD-0001",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["client"]);
    assert_signature_frames_detected(&generated);
    let text = assert_legal_pdf_chrome(&generated, "DOC-LEAD-SD-0001");
    assert_no_assessment_or_medical_data(&text);
    for expected in [
        "Patientenformular",
        "Angaben und Erklärungen – freiwillige GwG-Sorgfaltsmaßnahmen",
        "übermittelt am 07.10.2026 um 10:30 über das Patientenportal.",
        "A-20261007-0001",
        "1. Angaben zur Person",
        "Anrede Frau",
        "Vorname(n) Anna Maria",
        "Nachname Muster",
        "Frühere Namen Anna Beispiel",
        "12.04.1988",
        "Kyiv (Ukraine)",
        "Ukraine, Deutschland",
        "Musterweg 1, 10115 Berlin, Deutschland",
        "Österreich",
        "anna.muster@example.com",
        "+49 30 100001",
        "2. Ausweisdokument",
        "Reisepass",
        "FA7654321",
        "Passamt 8031",
        "31.01.2031",
        "3. Vertretung",
        "ja – Ben Muster",
        "Eine andere Person handelt in meinem Namen",
        "ja – Ben Muster",
        "(rechtliche Betreuung) nein",
        "4. Rechnung und Zahlung",
        "Wer ist Rechnungsempfänger? Ich selbst",
        "Der Rechnungsempfänger ist auch der Zahler nein",
        "E-Mail für Rechnungen rechnung.anna@example.com",
        "Eine andere Person",
        "Viktor Zahler",
        "Onkel",
        "Wien, Österreich",
        "viktor.zahler@example.com",
        "Handeln im eigenen wirtschaftlichen Interesse ja",
        "5. Erklärungen",
        "Ich bin eine politisch exponierte Person (PEP) nein",
        "ja – Bruder, Bürgermeister",
        "gegen die Sanktionen verhängt wurden nein",
        "Staat des Amtes Ukraine",
        "2015 bis 2020",
        "6. Ergänzende Angaben",
        "Erbschaft / Schenkung",
        "Erbe der Eltern",
        "Beruf Lehrerin",
        "Branche Bildung",
        "Der Onkel unterstützt die Familie.",
        "seit der Geburt",
        "Wohnsitz seit 2019",
        "Arbeit – Lehrerin an einer Schule",
        "Frühere Staatsangehörigkeiten Syrien",
        "7. Auskunft an Dritte",
        "8. Versicherung",
        "Ich versichere, dass meine Angaben richtig und vollständig sind. Änderungen teile ich der GMED unverzüglich mit.",
        "Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen.",
        "Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden",
        "Anna Maria Muster",
        "Unterschrift Patient/in",
        "Berlin, den ____________",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("Köln, den"), "{text}");
    assert!(!text.contains("gesetzl. Vertreter/in"), "{text}");
    assert!(!text.contains("wird von GMED erfasst"), "{text}");
}

#[test]
fn the_self_disclosure_names_when_the_follow_up_answers_came() {
    let later = super::LeadSelfDisclosure {
        follow_up_sent_at: Some(Utc.with_ymd_and_hms(2026, 10, 7, 10, 55, 0).unwrap()),
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &later,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0009",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated.bytes);
    for expected in [
        "übermittelt am 07.10.2026 um 10:30 über das Patientenportal; ergänzende Angaben übermittelt am 07.10.2026 um 12:55.",
        "Ergänzende Angaben gesendet",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    let without = super::build_lead_self_disclosure_pdf(
        &anna_lead_disclosure(),
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0010",
    )
    .unwrap();
    let text = normalized_pdf_text(&without.bytes);
    assert!(!text.contains("Ergänzende Angaben gesendet"), "{text}");
    assert!(!text.contains("ergänzende Angaben übermittelt"), "{text}");
}

#[test]
fn the_self_disclosure_names_staff_who_sent_it_for_the_client() {
    let by_staff = super::LeadSelfDisclosure {
        submitted_by_staff: Some(Some("in_person".into())),
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &by_staff,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0011",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated.bytes);
    assert!(
        text.contains("erfasst von GMED-Mitarbeitenden und am 07.10.2026 um 10:30 übermittelt; Bestätigung der Angaben: persönlich."),
        "{text}"
    );
    assert!(!text.contains("über das Patientenportal"), "{text}");

    let follow_up = super::LeadSelfDisclosure {
        submitted_by_staff: Some(None),
        follow_up_sent_at: Some(Utc.with_ymd_and_hms(2026, 10, 7, 10, 55, 0).unwrap()),
        follow_up_by_staff: Some(Some("phone".into())),
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &follow_up,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0012",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated.bytes);
    assert!(
        text.contains("erfasst von GMED-Mitarbeitenden und am 07.10.2026 um 10:30 übermittelt; ergänzende Angaben von GMED-Mitarbeitenden erfasst und am 07.10.2026 um 12:55 übermittelt (Bestätigung: telefonisch)."),
        "{text}"
    );
    assert!(!text.contains("über das Patientenportal"), "{text}");
}

#[test]
fn a_minors_self_disclosure_is_signed_by_the_legal_representatives() {
    let parents = super::LeadSelfDisclosure {
        first_name: "Mia".to_string(),
        middle_name: None,
        last_name: "Muster".to_string(),
        date_of_birth: NaiveDate::from_ymd_opt(2015, 6, 1),
        minor: true,
        custody: Some("joint".to_string()),
        has_representative: None,
        under_guardianship: None,
        acting_persons: vec![
            super::LeadDisclosurePerson {
                role: "Elternteil",
                name: "Anna Muster".to_string(),
                ..Default::default()
            },
            super::LeadDisclosurePerson {
                role: "Elternteil",
                name: "Ben Muster".to_string(),
                email: Some("ben@example.org".to_string()),
                ..Default::default()
            },
        ],
        signing_parent: Some(1),
        payer: Some(super::LeadDisclosurePayer {
            self_payer: true,
            ..Default::default()
        }),
        funds_source: Some("savings".to_string()),
        funds_description: Some("Ersparnisse der Familie".to_string()),
        payment_background: Some("bleibt unberücksichtigt".to_string()),
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &parents,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0002",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["guardian_1"]);
    assert_eq!(
        parents.frame_emails(),
        [Some("ben@example.org".to_string())]
    );
    assert_signature_frames_detected(&generated);
    let text = assert_legal_pdf_chrome(&generated, "DOC-LEAD-SD-0002");
    assert_no_assessment_or_medical_data(&text);
    for expected in [
        "machen die gesetzlichen Vertreter die Angaben",
        "3. Gesetzliche Vertretung",
        "Anna Muster (Elternteil), Ben Muster (Elternteil)",
        "gemeinsames Sorgerecht beider Elternteile",
        "Die Patientin / der Patient zahlt selbst.",
        "Die Patientin / der Patient ist eine politisch exponierte Person (PEP) nein",
        "Herkunft der Mittel Ersparnisse",
        "Ersparnisse der Familie",
        "Ich versichere als gesetzliche/r Vertreter/in, dass meine Angaben richtig und vollständig sind.",
        "Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen.",
        "Unterschrift gesetzl. Vertreter/in",
        "[x] Nein, nur wir als Eltern.",
        super::THIRD_PARTY_DISCLOSURE_INTRO_PARENTS,
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("Unterschrift Patient/in"), "{text}");
    assert_eq!(
        text.matches("Unterschrift gesetzl. Vertreter/in").count(),
        1,
        "{text}"
    );
    assert!(!text.contains("bleibt unberücksichtigt"), "{text}");
    assert!(
        text.contains("Für die minderjährige Patientin / den minderjährigen Patienten"),
        "the sex is unknown: {text}"
    );

    for (sex, expected, absent) in [
        (
            "female",
            [
                "Für die minderjährige Patientin machen die gesetzlichen Vertreter",
                "Die Patientin zahlt selbst.",
                "Die Patientin ist eine politisch exponierte Person (PEP) nein",
            ],
            "Patientin / ",
        ),
        (
            "male",
            [
                "Für den minderjährigen Patienten machen die gesetzlichen Vertreter",
                "Der Patient zahlt selbst.",
                "Der Patient ist eine politisch exponierte Person (PEP) nein",
            ],
            "Patientin / ",
        ),
    ] {
        let generated = super::build_lead_self_disclosure_pdf(
            &super::LeadSelfDisclosure {
                legal_sex: Some(sex.to_string()),
                ..parents.clone()
            },
            &legal_test_agency(),
            None,
            "DOC-LEAD-SD-0011",
        )
        .unwrap();
        let text = normalized_pdf_text(&generated);
        for expected in expected {
            assert!(text.contains(expected), "{expected} missing in {text}");
        }
        assert!(!text.contains(absent), "{sex}: {text}");
    }

    let sole = super::LeadSelfDisclosure {
        custody: Some("sole_parent".to_string()),
        acting_persons: vec![super::LeadDisclosurePerson {
            role: "Elternteil",
            name: "Anna Muster".to_string(),
            ..Default::default()
        }],
        ..parents.clone()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &sole,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0003",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["guardian_1"]);
    assert_signature_frames_detected(&generated);
    let text = normalized_pdf_text(&generated);
    assert!(
        text.contains("Ich versichere als gesetzliche/r Vertreter/in"),
        "{text}"
    );
    assert!(
        text.contains("7. Auskunft an Dritte") && text.contains("8. Versicherung"),
        "{text}"
    );
    assert!(
        text.contains("[x] Nein, nur ich als allein sorgeberechtigter Elternteil."),
        "{text}"
    );
    assert!(
        text.contains(super::THIRD_PARTY_DISCLOSURE_INTRO_SOLE_PARENT),
        "{text}"
    );
    assert!(!text.contains("nur ich selbst"), "{text}");
    assert!(!text.contains("ausschließlich an Sie selbst"), "{text}");

    let one_of_two = super::LeadSelfDisclosure {
        custody: Some("joint".to_string()),
        ..sole.clone()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &one_of_two,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0008",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["guardian_1"]);
    assert_signature_frames_detected(&generated);
    let text = normalized_pdf_text(&generated);
    assert!(
        text.contains("Ich versichere als gesetzliche/r Vertreter/in"),
        "{text}"
    );
    assert_eq!(
        text.matches("Unterschrift gesetzl. Vertreter/in").count(),
        1,
        "{text}"
    );
    let unnamed = super::LeadSelfDisclosure {
        custody: None,
        acting_persons: Vec::new(),
        ..parents
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &unnamed,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0004",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["guardian_1"]);
}

#[test]
fn the_patient_form_words_the_consent_by_custody_and_lets_the_betreuer_sign() {
    let mut choice: crate::consent_choices::OwnConsentChoice = serde_json::from_value(json!({
        "id": Uuid::nil(), "choices": { "agency_processing": true },
        "chosen_at": "2026-10-16T12:00:00Z", "source": "lead_portal",
        "access_kind": "guardian",
        "recipients": [
            { "name": "Max Named", "relation": "friend", "contact": "max@example.test", "scope": "Nur Termine" }
        ]
    }))
    .unwrap();
    choice.disclosure = Some(disclosure_test_receipt(&choice));
    let minor = |custody: &str, role: &'static str| super::LeadSelfDisclosure {
        first_name: "Mia".to_string(),
        middle_name: None,
        last_name: "Muster".to_string(),
        date_of_birth: NaiveDate::from_ymd_opt(2015, 6, 1),
        minor: true,
        custody: Some(custody.to_string()),
        has_representative: None,
        under_guardianship: None,
        acting_persons: vec![super::LeadDisclosurePerson {
            role,
            name: "Greta Vormund".to_string(),
            ..Default::default()
        }],
        consent_choice: Some(choice.clone()),
        ..anna_lead_disclosure()
    };
    let text_of = |data: &super::LeadSelfDisclosure| {
        normalized_pdf_text(
            &super::build_lead_self_disclosure_pdf(
                data,
                &legal_test_agency(),
                None,
                "DOC-LEAD-SD-0020",
            )
            .unwrap(),
        )
    };
    let ward = text_of(&minor("guardian", "Vormund"));
    assert!(
        ward.contains("Daten des von mir vertretenen Kindes"),
        "{ward}"
    );
    assert!(!ward.contains("meines Kindes"), "{ward}");
    let sole = text_of(&minor("sole_parent", "Elternteil"));
    assert!(sole.contains("Daten meines Kindes"), "{sole}");
    let joint = text_of(&minor("joint", "Elternteil"));
    assert!(joint.contains("Daten unseres Kindes"), "{joint}");
    assert!(!joint.contains("meines Kindes"), "{joint}");
    for text in [&ward, &sole, &joint] {
        assert!(
            text.contains("Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen.")
                || text.contains("Wir bestätigen, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen."),
            "{text}"
        );
    }
    let both = super::LeadSelfDisclosure {
        acting_persons: vec![
            super::LeadDisclosurePerson {
                role: "Vormund",
                name: "Greta Vormund".to_string(),
                ..Default::default()
            },
            super::LeadDisclosurePerson {
                role: "Vormund",
                name: "Hans Vormund".to_string(),
                ..Default::default()
            },
        ],
        ..minor("guardian", "Vormund")
    };
    let both = text_of(&both);
    assert!(
        both.contains("Wir versichern als gesetzliche Vertreter"),
        "{both}"
    );
    assert!(
        both.contains("Wir bestätigen, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Uns ist bekannt"),
        "{both}"
    );

    let betreut = super::LeadSelfDisclosure {
        has_representative: Some(true),
        under_guardianship: Some(true),
        acting_persons: vec![super::LeadDisclosurePerson {
            role: "Rechtliche/r Betreuer/in",
            name: "Ute Betreuerin".to_string(),
            email: Some("ute.betreuerin@example.org".to_string()),
            city: Some("Berlin".to_string()),
            birth_date: NaiveDate::from_ymd_opt(1970, 2, 1),
            address: Some("Lindenweg 2, 10115 Berlin, Deutschland".to_string()),
            identity_document: Some(
                "Personalausweis, Nr. L01X00T47, gültig bis 31.12.2030".to_string(),
            ),
        }],
        consent_choice: None,
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &betreut,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0021",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["guardian_1"]);
    assert_signature_frames_detected(&generated);
    let text = normalized_pdf_text(&generated);
    assert!(
        text.contains("Ich versichere als rechtliche/r Betreuer/in der oben bezeichneten Person"),
        "{text}"
    );
    assert!(
        text.contains("Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen."),
        "{text}"
    );
    assert!(
        text.contains("Unterschrift Betreuer/in (ges. Vertreter)"),
        "{text}"
    );
    assert!(!text.contains("Unterschrift Patient/in"), "{text}");
    for expected in [
        "3. Vertretung",
        "Geburtsdatum (Ute Betreuerin) 01.02.1970",
        "Anschrift (Ute Betreuerin) Lindenweg 2, 10115 Berlin, Deutschland",
        "Ausweisdokument (Ute Betreuerin) Personalausweis, Nr. L01X00T47, gültig bis 31.12.2030",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(
        text.contains("[x] Nein, nur ich selbst und meine Vertretung."),
        "{text}"
    );
    assert!(!text.contains("Nein, nur ich selbst. "), "{text}");
    let mut by_betreuer: crate::consent_choices::OwnConsentChoice = serde_json::from_value(json!({
        "id": Uuid::nil(), "choices": { "agency_processing": true },
        "chosen_at": "2026-10-16T12:00:00Z", "source": "lead_portal",
        "access_kind": "guardian", "recipients": []
    }))
    .unwrap();
    by_betreuer.disclosure = Some(crate::consent_choices::DisclosureDecision::default_no(
        "guardian",
    ));
    let text = normalized_pdf_text(
        &super::build_lead_self_disclosure_pdf(
            &super::LeadSelfDisclosure {
                consent_choice: Some(by_betreuer),
                ..betreut.clone()
            },
            &legal_test_agency(),
            None,
            "DOC-LEAD-SD-0023",
        )
        .unwrap(),
    );
    assert!(
        text.contains("[x] Nein, nur die vertretene Person selbst und ich als ihre Vertretung."),
        "{text}"
    );
    assert!(
        text.contains(super::THIRD_PARTY_DISCLOSURE_INTRO_REPRESENTED),
        "{text}"
    );
    assert!(
        text.contains(
            "gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in Ute Betreuerin"
        ),
        "{text}"
    );
    let own = normalized_pdf_text(
        &super::build_lead_self_disclosure_pdf(
            &anna_lead_disclosure(),
            &legal_test_agency(),
            None,
            "DOC-LEAD-SD-0022",
        )
        .unwrap(),
    );
    assert!(!own.contains("gesetzlich vertreten durch"), "{own}");
}

#[test]
fn the_lead_self_disclosure_prints_only_sections_with_content() {
    let minimal = super::LeadSelfDisclosure {
        submitted_at: Some(Utc.with_ymd_and_hms(2026, 10, 7, 8, 30, 0).unwrap()),
        first_name: "Anna".to_string(),
        last_name: "Muster".to_string(),
        ..Default::default()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &minimal,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0005",
    )
    .unwrap();
    assert_eq!(recorded_roles(&generated), ["client"]);
    let text = normalized_pdf_text(&generated);
    for expected in [
        "1. Angaben zur Person",
        "2. Ausweisdokument",
        "wird von GMED erfasst",
        "3. Auskunft an Dritte",
        "4. Versicherung",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    for absent in [
        "Vertretung",
        "Rechnung und Zahlung",
        ". Erklärungen",
        "Ergänzende Angaben",
        "Frühere Namen",
        "Anrede",
        "Auftrags-Nr.",
    ] {
        assert!(!text.contains(absent), "{absent} in {text}");
    }
}

#[test]
fn a_patient_form_recorded_by_gmed_says_so_instead_of_the_portal_time() {
    assert!(super::self_disclosure_source_ready(true, Some("patient")));
    assert!(super::self_disclosure_source_ready(false, None));
    assert!(super::self_disclosure_source_ready(false, Some("staff")));
    assert!(!super::self_disclosure_source_ready(false, Some("patient")));

    let recorded = super::LeadSelfDisclosure {
        submitted_at: None,
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &recorded,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-GMED",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    assert!(
        text.contains("Angaben aufgenommen durch GMED"),
        "missing GMED line in {text}"
    );
    for absent in ["über das Patientenportal", "Anfrage gesendet"] {
        assert!(!text.contains(absent), "{absent} in {text}");
    }
}

#[test]
fn the_lead_self_disclosure_prints_the_payment_route_and_a_paying_parent() {
    for (kind, label) in [("person", "Privatperson"), ("psp", "Zahlungsdienstleister")] {
        let data = super::LeadSelfDisclosure {
            payer: Some(super::LeadDisclosurePayer {
                self_payer: true,
                ..Default::default()
            }),
            payment_route: Some(super::GwgPaymentRoute {
                via_third_party: Some(true),
                ..Default::default()
            }),
            via_third_party_kind: Some(kind.to_string()),
            ..anna_lead_disclosure()
        };
        let pdf = super::build_lead_self_disclosure_pdf(
            &data,
            &legal_test_agency(),
            None,
            "DOC-TEST-INTERMEDIARY",
        )
        .unwrap();
        let text = normalized_pdf_text(&pdf);
        assert!(
            text.contains(&format!("Zahlung erfolgt über {label}")),
            "{text}"
        );
    }
    let cash = super::LeadSelfDisclosure {
        payer: Some(super::LeadDisclosurePayer {
            self_payer: true,
            ..Default::default()
        }),
        payment_route: Some(super::GwgPaymentRoute {
            method: Some("cash".to_string()),
            via_third_party: Some(false),
            flags: vec!["cash_payment"],
            ..Default::default()
        }),
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &cash,
        &legal_test_agency(),
        None,
        "DOC-LEAD-SD-0006",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    for expected in [
        "4. Rechnung und Zahlung",
        "Ich zahle selbst.",
        "Bevorzugte Zahlungsart für Rechnungen Barzahlung",
        "Zahlung über Dritte / Zahlungsdienstleister nein",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("Voraussichtlicher Gesamtbetrag"), "{text}");
    assert!(!text.contains("gesonderte Prüfung"), "{text}");
    assert!(!text.contains("Auftrags-Nr."), "{text}");

    let parent = super::LeadSelfDisclosure {
        minor: true,
        custody: Some("joint".to_string()),
        acting_persons: vec![super::LeadDisclosurePerson {
            role: "Elternteil",
            name: "Sofia Muster".to_string(),
            ..Default::default()
        }],
        payer: Some(super::LeadDisclosurePayer {
            representative_role: Some("Elternteil"),
            payer_type: "person".to_string(),
            name: Some("Sofia Muster".to_string()),
            relationship: Some("Elternteil".to_string()),
            ..Default::default()
        }),
        payment_route: Some(super::GwgPaymentRoute {
            method: Some("bank_transfer".to_string()),
            ..Default::default()
        }),
        payment_background: Some("bleibt unberücksichtigt".to_string()),
        ..anna_lead_disclosure()
    };
    let generated = super::build_lead_self_disclosure_pdf(
        &parent,
        &legal_test_agency(),
        Some("A-20261010-0001"),
        "DOC-LEAD-SD-0007",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    for expected in [
        "Auftrags-Nr.",
        "A-20261010-0001",
        "Ein Elternteil (gesetzliche Vertretung)",
        "Name Sofia Muster",
        "Bevorzugte Zahlungsart für Rechnungen Überweisung",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("Eine andere Person"), "{text}");
    assert!(!text.contains("bleibt unberücksichtigt"), "{text}");
}

#[test]
fn payer_sheet_beneficial_owner_follows_the_payer_statement() {
    let day = NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
    let own = super::gwg_payer_beneficial_owner(
        super::GWG_PAYER_STATEMENT_SOURCE,
        day,
        &[],
        &["employment".to_string(), "savings".to_string()],
        Some("Gehalt als Lehrerin"),
    )
    .unwrap();
    assert_eq!(own.acts_on_own_account, Some(true));
    assert!(
        own.measures.contains("abgesendet am 10.10.2026"),
        "{}",
        own.measures
    );
    assert!(
        own.measures
            .contains("Gehalt / nichtselbständige Arbeit, Ersparnisse – Gehalt als Lehrerin"),
        "{}",
        own.measures
    );
    let owners = [json!({
        "first_name": "Viktor",
        "last_name": "Zahler",
        "date_of_birth": "1970-02-03",
        "city": "Berlin",
        "country": "DE",
        "share_percent": 50.5,
    })];
    let named = super::gwg_payer_beneficial_owner(
        super::GWG_PAYER_STATEMENT_SOURCE,
        day,
        &owners,
        &[],
        None,
    )
    .unwrap();
    assert_eq!(named.acts_on_own_account, Some(false));
    assert_eq!(named.name.as_deref(), Some("Viktor Zahler"));
    let note = named.note.unwrap();
    assert!(note.contains("geb. 03.02.1970"), "{note}");
    assert!(note.contains("Anteil 50,5 %"), "{note}");
    let silent =
        super::gwg_payer_beneficial_owner(super::GWG_PAYER_STATEMENT_SOURCE, day, &[], &[], None)
            .unwrap();
    assert_eq!(silent.acts_on_own_account, None);

    let sheet = super::GwgIdentificationSheet {
        role: "Zahler/in (dritte Person)",
        first_name: "Zora".to_string(),
        last_name: "Muster".to_string(),
        acts_on_own_account: own.acts_on_own_account,
        beneficial_owner_measures: Some(own.measures.clone()),
        payment_route: Some(super::GwgPaymentRoute {
            method: Some("bank_transfer".to_string()),
            answered_by_payer: true,
            ..Default::default()
        }),
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: day,
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &sheet,
        &legal_test_agency(),
        None,
        "GWG-20261010-UNITTEST0002",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261010-UNITTEST0002");
    assert!(text.contains("[X] Der Vertragspartner handelt im eigenen wirtschaftlichen Interesse"));
    assert!(text.contains("Zahlung aus eigenen Mitteln"));
    assert!(text.contains("Angaben zum Zahlungsweg (Angaben der zahlenden Person)"));
    assert!(!text.contains("(Patientenformular"));
}

#[test]
fn the_patients_sheet_names_the_third_party_payer_and_the_funds() {
    let payer = crate::routes::lead_payer::Declaration {
        payer_kind: crate::routes::lead_payer::PAYER_KIND_THIRD_PARTY.to_string(),
        payer_type: Some("person".to_string()),
        first_name: Some("Viktor".to_string()),
        last_name: Some("Zahler".to_string()),
        relationship: Some("Onkel".to_string()),
        ..Default::default()
    };
    assert_eq!(
        super::gwg_third_party_payer_line(&payer).as_deref(),
        Some("Viktor Zahler (Onkel)")
    );
    let funds = |sources: &[&str], entered_by| crate::routes::lead_funds::PersonFunds {
        person: crate::routes::lead_funds::PERSON_PAYER,
        sources: sources.iter().map(|source| source.to_string()).collect(),
        description: Some("Verkauf einer Wohnung".to_string()),
        entered_by: Some(entered_by),
        proofs: Vec::new(),
    };
    let savings = super::gwg_funds_source_line(&funds(
        &["savings"],
        crate::routes::lead_funds::ENTERED_BY_PAYER,
    ))
    .unwrap();
    assert!(!savings.contains("Wohnung"), "{savings}");
    let other = super::gwg_funds_source_line(&funds(
        &["other"],
        crate::routes::lead_funds::ENTERED_BY_STAFF,
    ))
    .unwrap();
    assert!(
        other.ends_with(": Verkauf einer Wohnung (Angabe von GMED)"),
        "{other}"
    );
    assert_eq!(
        super::gwg_funds_source_line(&funds(&[], crate::routes::lead_funds::ENTERED_BY_PAYER)),
        None
    );

    let day = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
    let sheet = super::GwgIdentificationSheet {
        role: "Patient/in",
        first_name: "Hans".to_string(),
        last_name: "Muster".to_string(),
        acts_on_own_account: Some(true),
        third_party_payer: super::gwg_third_party_payer_line(&payer),
        funds_source: Some(savings.clone()),
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: day,
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &sheet,
        &legal_test_agency(),
        None,
        "GWG-20261025-UNITTEST0009",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261025-UNITTEST0009");
    assert!(text.contains("Zahlung durch Dritte"), "{text}");
    assert!(text.contains("Viktor Zahler (Onkel)"), "{text}");
    assert!(text.contains("Herkunft der Mittel"), "{text}");
    assert!(text.contains(&savings), "{text}");
    let plain = super::GwgIdentificationSheet {
        third_party_payer: None,
        funds_source: None,
        ..sheet
    };
    let bytes = super::build_gwg_identification_pdf(
        &plain,
        &legal_test_agency(),
        None,
        "GWG-20261025-UNITTEST0010",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261025-UNITTEST0010");
    assert!(!text.contains("Zahlung durch Dritte"), "{text}");
}

fn gwg_test_representative(
    n: u128,
    slot: Option<&'static str>,
    role: &'static str,
    first: &str,
    last: &str,
) -> crate::routes::lead_representatives::Representative {
    crate::routes::lead_representatives::Representative {
        id: Uuid::from_u128(n),
        slot,
        role,
        relation: Some("parent".to_string()),
        first_name: first.to_string(),
        last_name: last.to_string(),
        date_of_birth: None,
        email: None,
        phone: None,
        login_user_ids: Vec::new(),
        has_data: true,
        extras: Default::default(),
    }
}

#[test]
fn a_representatives_sheet_names_only_the_others_who_act_for_the_lead() {
    use crate::routes::lead_representatives::{
        ROLE_AUTHORISED_REPRESENTATIVE, ROLE_LEGAL_GUARDIAN, ROLE_LEGAL_REPRESENTATIVE,
        Representation, SLOT_AGENT, SLOT_GUARDIAN, SLOT_REP1, SLOT_REP2,
    };
    let sole = Representation {
        minor: true,
        representatives: vec![
            gwg_test_representative(
                1,
                Some(SLOT_REP1),
                ROLE_LEGAL_REPRESENTATIVE,
                "Olena",
                "Шевченко",
            ),
            gwg_test_representative(2, None, ROLE_LEGAL_REPRESENTATIVE, "Taras", "Шевченко"),
        ],
        ..Default::default()
    };
    assert!(super::gwg_other_representatives(&sole, Uuid::from_u128(1), false).is_empty());
    let joint = Representation {
        minor: true,
        representatives: vec![
            gwg_test_representative(
                1,
                Some(SLOT_REP1),
                ROLE_LEGAL_REPRESENTATIVE,
                "Olena",
                "Шевченко",
            ),
            gwg_test_representative(
                2,
                Some(SLOT_REP2),
                ROLE_LEGAL_REPRESENTATIVE,
                "Taras",
                "Шевченко",
            ),
            gwg_test_representative(3, None, ROLE_LEGAL_REPRESENTATIVE, "Dritter", "Elternteil"),
        ],
        ..Default::default()
    };
    assert_eq!(
        super::gwg_other_representatives(&joint, Uuid::from_u128(1), false),
        ["Taras Шевченко"]
    );
    let adult = Representation {
        minor: false,
        representatives: vec![
            gwg_test_representative(
                4,
                Some(SLOT_AGENT),
                ROLE_AUTHORISED_REPRESENTATIVE,
                "Ben",
                "Muster",
            ),
            gwg_test_representative(
                5,
                Some(SLOT_GUARDIAN),
                ROLE_LEGAL_GUARDIAN,
                "Clara",
                "Betreuer",
            ),
        ],
        ..Default::default()
    };
    assert_eq!(
        super::gwg_other_representatives(&adult, Uuid::from_u128(4), true),
        ["Clara Betreuer (Rechtliche/r Betreuer/in)"]
    );
}

#[test]
fn a_long_header_value_wraps_at_seven_points_instead_of_shrinking() {
    let width = (super::PDF_CONTENT_WIDTH_MM - 10.0) / 2.0 - 10.0;
    let short = super::legal_meta_cell("Datum", "23.10.2026", width);
    assert_eq!(short.value_size_pt, 9.5);
    assert_eq!(short.value_lines, ["23.10.2026"]);
    let long_name = "Olena Oleksandrivna Шевченко-Коваленко-Мельниченко, geb. 05.04.2016, Kyjiw";
    let long = super::legal_meta_cell("Behandelte Person", long_name, width);
    assert!(
        long.value_size_pt >= super::LEGAL_META_MIN_VALUE_PT,
        "{}",
        long.value_size_pt
    );
    assert!(long.value_lines.len() > 1, "{:?}", long.value_lines);
    assert_eq!(long.value_lines.join(" "), long_name);
    let label_width = super::approx_text_width_mm("Behandelte Person", long.label_size_pt);
    for line in &long.value_lines {
        assert!(
            gmed_pdf_core::pdf_text::onest_text_width_mm(line, long.value_size_pt, true)
                + label_width
                + 2.0
                <= width + 0.01,
            "{line}"
        );
    }
    let (document, regular, bold) = new_admin_pdf().unwrap();
    let mut layout = TreatmentPlanPdfLayout::new("Meta".to_string(), regular, bold);
    super::legal_meta_grid(
        &mut layout,
        &[
            ("Behandelte Person", long_name.to_string()),
            ("Datum", "23.10.2026".to_string()),
        ],
    );
    let text = normalized_pdf_text(&finalize_admin_pdf(document, layout));
    for word in long_name.split_whitespace() {
        assert!(text.contains(word), "{word}: {text}");
    }
}

#[test]
fn a_split_checkbox_or_label_moves_to_the_next_page_whole() {
    let (document, regular, bold) = new_admin_pdf().unwrap();
    let mut layout = TreatmentPlanPdfLayout::new("Keep".to_string(), regular, bold);
    let text = "Bei Betreuten: Kopie der Bestellungsurkunde des Betreuers sowie eine Kopie des Ausweisdokuments des Betreuers sind beigefügt.";
    let line = super::pdf_line_height_mm(10.0, 1.45);
    while layout.y_mm - layout.content_bottom_mm() > line * 1.5 {
        layout.text_block(
            "Füllzeile",
            10.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            0.0,
        );
    }
    super::aml_checkbox_line(&mut layout, false, text);
    super::aml_labeled_value(
        &mut layout,
        "Ausweisdokument (Art, Nummer)",
        Some("Reisepass, Nr. ФА123"),
    );
    let bytes = finalize_admin_pdf(document, layout);
    let pages = normalized_pdf_pages(&bytes);
    let last = pages.last().unwrap();
    assert!(
        last.contains("[ ] Bei Betreuten: Kopie der Bestellungsurkunde"),
        "{pages:?}"
    );
    assert!(
        last.contains("Ausweisdokument (Art, Nummer) Reisepass, Nr. ФА123"),
        "{pages:?}"
    );
    assert!(
        !pages[pages.len() - 2].contains("Bei Betreuten"),
        "{pages:?}"
    );
}

#[test]
fn signature_caption_stays_inside_the_right_margin() {
    let width =
        super::PDF_PAGE_WIDTH_MM - super::PDF_RIGHT_MARGIN_MM - super::LEGAL_SIGNATURE_FRAME_X_MM;
    let within = |size: f32, lines: &[String]| {
        lines
            .iter()
            .all(|line| gmed_pdf_core::pdf_text::onest_text_width_mm(line, size, true) <= width)
    };
    let (size, lines) = super::legal_signature_caption_lines("Anna Muster", width);
    assert_eq!(size, 9.0);
    assert_eq!(lines, vec!["Anna Muster".to_string()]);
    let long = "CEO e2e-04d38df1176a4ca68fd89858490c1234 Bearbeiterin Beispiel";
    let (size, lines) = super::legal_signature_caption_lines(long, width);
    assert_eq!(size, 7.0);
    assert!(!lines.is_empty() && lines.len() <= 2, "{lines:?}");
    assert!(within(size, &lines), "{lines:?}");
    assert!(lines[0].starts_with("CEO"));
    let (size, lines) = super::legal_signature_caption_lines(&long.repeat(4), width);
    assert_eq!(lines.len(), 2);
    assert!(lines[1].ends_with("..."));
    assert!(within(size, &lines), "{lines:?}");
}

#[test]
fn gwg_sheet_names_the_reviewer_in_full_beside_the_label() {
    let long = "CEO / e2e-02d9c944d40e488bb9ea60bb1234abcd Bearbeiterin Beispiel";
    for (reviewer, reference) in [
        ("Clara Chefin", "GWG-20261010-UNITTEST0010"),
        (long, "GWG-20261010-UNITTEST0011"),
    ] {
        let sheet = super::GwgIdentificationSheet {
            role: "Patient/in",
            first_name: "Anna".to_string(),
            last_name: "Muster".to_string(),
            reviewer_name: reviewer.to_string(),
            review_date: NaiveDate::from_ymd_opt(2026, 10, 10).unwrap(),
            ..Default::default()
        };
        let bytes =
            super::build_gwg_identification_pdf(&sheet, &legal_test_agency(), None, reference)
                .unwrap();
        assert_signature_frames_detected(&bytes);
        assert_eq!(recorded_roles(&bytes), ["agency"]);
        let text = normalized_pdf_text(&bytes);
        let start = text
            .find("Datum: 10.10.2026 Bearbeiter/in:")
            .unwrap_or_else(|| panic!("no reviewer line in {text}"));
        let compact = |value: &str| value.split_whitespace().collect::<String>();
        let tail = compact(&text[start..]).replace("Unterschrift:____________________", "");
        assert!(
            tail.contains(&compact(&format!("Bearbeiter/in: {reviewer}"))),
            "{reviewer} not in full in {text}"
        );
        assert!(!tail.contains("..."), "{text}");
    }
}

#[test]
fn enhanced_due_diligence_names_the_reviewer_in_full() {
    let reviewer = "Dr. Konstantin Geschäftsführer-Großmann";
    let aml = AmlEnhancedDueDiligenceBindings {
        risk_tier: Some("individual".to_string()),
        individual_review: true,
        risk_reason: Some("Einzelfall".to_string()),
        reviewer_name: Some(reviewer.to_string()),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 24),
        ..Default::default()
    };
    let bytes = build_enhanced_due_diligence_pdf(
        &legal_test_party("DE"),
        &[],
        &legal_test_agency(),
        &aml,
        false,
        None,
        "AML-20261024-UNITTEST0005",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    assert_eq!(recorded_roles(&bytes), ["agency"]);
    let text = normalized_pdf_text(&bytes);
    let start = text
        .find("Datum: 24.10.2026 Bearbeiter/in:")
        .unwrap_or_else(|| panic!("no reviewer line in {text}"));
    let compact = |value: &str| value.split_whitespace().collect::<String>();
    let tail = compact(&text[start..]).replace("Unterschrift:____________________", "");
    assert!(
        tail.contains(&compact(&format!("Bearbeiter/in: {reviewer}"))),
        "{text}"
    );
    assert!(!tail.contains("..."), "{text}");
}

#[test]
fn the_affected_third_country_reads_as_a_german_name() {
    assert_eq!(super::aml_affected_country_text("IR"), "Iran");
    assert_eq!(
        super::aml_affected_country_text("ir, AF"),
        "Iran, Afghanistan"
    );
    assert_eq!(super::aml_affected_country_text("Iran"), "Iran");
    assert_eq!(
        super::aml_affected_country_text("IR (Wohnsitz bis 2005)"),
        "IR (Wohnsitz bis 2005)"
    );
}

#[test]
fn the_aml_refusal_names_the_missing_fields() {
    let complete = AmlEnhancedDueDiligenceBindings {
        risk_reason: Some("Grund".to_string()),
        manager_approval_name: Some("Leitung".to_string()),
        continuous_monitoring: Some("Jährlich".to_string()),
        reviewer_name: Some("Bearbeiter".to_string()),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 24),
        ..Default::default()
    };
    assert!(super::aml_required_fields_missing(&complete).is_empty());
    let country = AmlEnhancedDueDiligenceBindings {
        risk_tier: Some("blacklist".to_string()),
        pep_contract_partner: true,
        affected_third_country: Some("IR".to_string()),
        review_date: None,
        ..complete.clone()
    };
    assert_eq!(
        super::aml_required_fields_missing(&country),
        [
            "additionalContractPartnerInfo",
            "intendedBusinessRelationshipInfo",
            "contractPartnerAssetInfo",
            "transactionReasons",
            "plannedAssetUse",
            "pepOfficeFunction",
            "pepAssetOrigin",
            "reviewDate",
        ]
    );
}

#[test]
fn an_organisations_signer_is_named_in_full_under_the_signature_line() {
    let company = crate::routes::lead_payer_link::PayerSelfDisclosure {
        organisation: true,
        payer_type: "company".to_string(),
        first_name: None,
        last_name: None,
        organisation_name: Some(
            "Müller & Söhne Präzisionstechnik GmbH & Co. KG – Niederlassung Süd".to_string(),
        ),
        representative_first_name: Some("Hans-Dieter".to_string()),
        representative_last_name: Some("Müller".to_string()),
        representative_role: Some("Geschäftsführer der Komplementär-GmbH".to_string()),
        ..viktor_disclosure()
    };
    let generated = super::build_payer_self_disclosure_pdf(
        &company,
        "Mia Muster",
        &legal_test_agency(),
        None,
        "DOC-PAYER-SD-0009",
    )
    .unwrap();
    let text = normalized_pdf_text(&generated);
    assert!(!text.contains("..."), "{text}");
    assert_eq!(text.matches("Komplementär-GmbH").count(), 3, "{text}");
    let (size, lines) = super::admin_signature_name_lines(
        "Hans-Dieter Müller, Geschäftsführer der Komplementär-GmbH",
        83.0,
    );
    assert!(size < 8.5 || lines.len() == 1, "{size} {lines:?}");
    assert!(
        lines.len() <= 2 && !lines.concat().contains("..."),
        "{lines:?}"
    );
}

#[test]
fn gwg_identification_sheet_carries_the_lead_data_and_the_answers() {
    let sheet = super::GwgIdentificationSheet {
        role: "Patient/in",
        first_name: "Anna".to_string(),
        last_name: "Beispiel".to_string(),
        birth_date: NaiveDate::from_ymd_opt(1988, 5, 1),
        birth_place: Some("Kyiv".to_string()),
        birth_country: Some("UA".to_string()),
        citizenships: vec!["UA".to_string(), "DE".to_string()],
        street: Some("Musterweg 1".to_string()),
        zip: Some("10115".to_string()),
        city: Some("Berlin".to_string()),
        country: Some("DE".to_string()),
        identity_document_type: Some("passport".to_string()),
        identity_document_number: Some("AB123456".to_string()),
        identity_document_authority: Some("Stadt Kyiv".to_string()),
        identity_document_country: Some("UA".to_string()),
        identity_document_issued_on: NaiveDate::from_ymd_opt(2021, 2, 1),
        identity_document_valid_until: NaiveDate::from_ymd_opt(2031, 2, 1),
        identity_document_on_file: true,
        qualified_signature: Some((NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(), false)),
        acts_on_own_account: Some(false),
        beneficial_owner_name: Some("Viktor Zahler".to_string()),
        increased_risk: true,
        politically_exposed: true,
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &sheet,
        &legal_test_agency(),
        Some("A-20261005-0001"),
        "GWG-20261005-UNITTEST0001",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0001");

    assert!(text.contains("Identifizierung natürlicher Personen"));
    assert!(text.contains("Beispiel, Anna"));
    assert!(text.contains("Patient/in"));
    assert!(text.contains("01.05.1988, Kyiv (Ukraine)"));
    assert!(text.contains("Ukraine, Deutschland"));
    assert!(text.contains("Musterweg 1"));
    assert!(text.contains("Reisepass, Nr. AB123456"));
    assert!(text.contains("ausgestellt von Stadt Kyiv (Ukraine) am 01.02.2021"));
    assert!(text.contains("gültig bis 01.02.2031"));
    assert!(text.contains("A-20261005-0001"));
    assert!(text.contains("Bearbeiter Beispiel"));
    assert!(text.contains("Viktor Zahler"));
    assert!(text.contains("ist zusätzlich auszufüllen"));
    assert!(text.contains("Begründung einer Geschäftsbeziehung"));
    assert!(text.contains("[X] Oder: Die Überprüfung der Identität"));
    assert!(text.contains("Qualifizierte elektronische Signatur vom 02.10.2026"));
    assert!(!text.contains("Testmodus"));
    assert!(text.contains(
        "Zahlung von einem Konto auf den Namen des Vertragspartners (§ 12 Abs. 1 GwG) ausstehend"
    ));

    let confirmed = super::GwgIdentificationSheet {
        qualified_signature: Some((NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(), true)),
        own_account_payment_confirmed_on: NaiveDate::from_ymd_opt(2026, 10, 4),
        ..sheet.clone()
    };
    let bytes = super::build_gwg_identification_pdf(
        &confirmed,
        &legal_test_agency(),
        Some("A-20261005-0001"),
        "GWG-20261005-UNITTEST0003",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0003");
    assert!(text.contains(
        "Qualifizierte elektronische Signatur vom 02.10.2026 (Testmodus, kein rechtswirksamer Nachweis)"
    ));
    assert!(text.contains("(§ 12 Abs. 1 GwG) bestätigt am 04.10.2026"));
    assert!(!text.contains("ausstehend"));

    let pep_only = super::GwgIdentificationSheet {
        increased_risk: false,
        ..sheet.clone()
    };
    let bytes = super::build_gwg_identification_pdf(
        &pep_only,
        &legal_test_agency(),
        Some("A-20261005-0001"),
        "GWG-20261005-UNITTEST0004",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0004");
    assert!(!text.contains("zusätzlich auszufüllen"));
    assert!(text.contains("Frage a) ist mit"));

    let plain = super::GwgIdentificationSheet {
        increased_risk: false,
        politically_exposed: false,
        acts_on_own_account: Some(true),
        beneficial_owner_name: None,
        birth_place: None,
        birth_country: None,
        identity_document_type: Some("residence_permit".to_string()),
        identity_document_number: None,
        identity_document_authority: None,
        identity_document_country: None,
        identity_document_issued_on: None,
        qualified_signature: None,
        own_account_payment_confirmed_on: NaiveDate::from_ymd_opt(2026, 10, 4),
        ..sheet
    };
    let bytes = super::build_gwg_identification_pdf(
        &plain,
        &legal_test_agency(),
        None,
        "GWG-20261005-UNITTEST0002",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0002");
    assert!(text.contains("der Vertragspartner handelt selbst"));
    assert!(text.contains("ist nicht erforderlich"));
    assert!(!text.contains("Viktor Zahler"));
    assert!(text.contains("01.05.1988, Geburtsort:"));
    assert!(!text.contains("Kyiv"));
    assert!(text.contains("Aufenthaltstitel, gültig bis 01.02.2031"));
    assert!(!text.contains("ausgestellt"));
    assert!(text.contains("[ ] Oder: Die Überprüfung der Identität"));
    assert!(!text.contains("Qualifizierte elektronische Signatur vom"));
    assert!(!text.contains("Zahlung von einem Konto"));
    assert!(!text.contains("Angaben zum Zahlungsweg"));
}

#[test]
fn gwg_parent_sheet_uses_the_parents_own_pep_answers_not_the_childs() {
    use crate::services::pep_review::{self, PersonAnswers};
    let parent_id = Uuid::new_v4();
    let child = PersonAnswers {
        pep_self: Some(true),
        pep_self_details: Some("Kinderparlament".to_string()),
        pep_related: Some(false),
        sanctions_links: Some(true),
        ..PersonAnswers::default()
    };
    let parent_block_r = json!({
        "pep_self": false,
        "pep_related": false,
        "sanctions_links": false,
    });
    let payer_statement = PersonAnswers {
        pep_self: Some(true),
        pep_related: Some(false),
        sanctions_links: Some(false),
        ..PersonAnswers::default()
    };
    let parent = super::gwg_sheet_person_answers(
        super::GwgSheetSubject::Representative(parent_id),
        &child,
        Some(&parent_block_r),
        Some(&payer_statement),
        true,
    );
    assert_eq!(parent.pep_self, Some(false));
    assert_eq!(parent.sanctions_links, Some(false));
    assert_eq!(parent.pep_line(), "nein");
    let open_block_r = json!({ "pep_self": null, "pep_related": null });
    let paying = super::gwg_sheet_person_answers(
        super::GwgSheetSubject::Representative(parent_id),
        &child,
        Some(&open_block_r),
        Some(&payer_statement),
        true,
    );
    assert_eq!(paying.pep_self, Some(true));
    let not_paying = super::gwg_sheet_person_answers(
        super::GwgSheetSubject::Representative(parent_id),
        &child,
        Some(&open_block_r),
        Some(&payer_statement),
        false,
    );
    assert_eq!(not_paying.pep_line(), "keine Angabe");
    let payer =
        super::gwg_sheet_person_answers(super::GwgSheetSubject::Payer, &child, None, None, false);
    assert_eq!(payer, PersonAnswers::default());
    assert_eq!(
        super::gwg_sheet_person_answers(
            super::GwgSheetSubject::ContractPartner,
            &child,
            Some(&parent_block_r),
            Some(&payer_statement),
            false,
        ),
        child
    );
    assert_eq!(
        super::gwg_sheet_review_subject(super::GwgSheetSubject::Representative(parent_id)),
        pep_review::representative_subject(parent_id)
    );
    assert_eq!(
        super::gwg_sheet_review_subject(super::GwgSheetSubject::ContractPartner),
        pep_review::SUBJECT_PATIENT
    );
    assert_eq!(
        super::gwg_sheet_review_subject(super::GwgSheetSubject::Payer),
        pep_review::SUBJECT_PAYER
    );
}

#[test]
fn gwg_identification_sheet_shows_the_answer_and_the_staff_review_separately() {
    use crate::services::pep_review::{PepReview, PersonAnswers};
    let answers = PersonAnswers {
        pep_self: Some(false),
        pep_related: Some(true),
        pep_related_details: Some("Bruder, Bürgermeister".to_string()),
        sanctions_links: Some(false),
        ..PersonAnswers::default()
    };
    let review = PepReview {
        checked: true,
        is_pep: false,
        checked_on: NaiveDate::from_ymd_opt(2026, 10, 23),
        checked_by: Some("Anna Prüferin".to_string()),
    };
    let sheet = super::GwgIdentificationSheet {
        role: "Gesetzliche/r Vertreter/in (Elternteil)",
        first_name: "Olga".to_string(),
        last_name: "Testova".to_string(),
        politically_exposed: crate::services::pep_review::politically_exposed(&answers, &review),
        person_answers: answers.clone(),
        pep_review: review,
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 23).unwrap(),
        ..Default::default()
    };
    assert!(!sheet.politically_exposed);
    let bytes = super::build_gwg_identification_pdf(
        &sheet,
        &legal_test_agency(),
        None,
        "GWG-20261023-UNITTEST0001",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261023-UNITTEST0001");
    let compact = |value: &str| value.split_whitespace().collect::<String>();
    let text = compact(&text);
    assert!(
        text.contains(&compact(
            "Angabe der Person ja – Familienmitglied oder nahestehende Person einer PeP (Bruder, Bürgermeister)"
        )),
        "{text}"
    );
    assert!(
        text.contains(&compact(
            "Prüfung durch GMED PEP-Status geprüft am 23.10.2026 von Anna Prüferin – Ergebnis: keine PeP"
        )),
        "{text}"
    );
    assert!(
        text.contains(&compact(
            "Verbindungen zu sanktionierten Personen (Angabe der Person) nein"
        )),
        "{text}"
    );
    assert!(text.contains(&compact("Keine Frage ist mit „Ja“ beantwortet")));

    let open = super::GwgIdentificationSheet {
        pep_review: PepReview::default(),
        politically_exposed: crate::services::pep_review::politically_exposed(
            &answers,
            &PepReview::default(),
        ),
        ..sheet
    };
    assert!(open.politically_exposed);
    let bytes = super::build_gwg_identification_pdf(
        &open,
        &legal_test_agency(),
        None,
        "GWG-20261023-UNITTEST0002",
    )
    .unwrap();
    let text = compact(&assert_legal_pdf_chrome(
        &bytes,
        "GWG-20261023-UNITTEST0002",
    ));
    assert!(
        text.contains(&compact("Prüfung durch GMED noch nicht geprüft")),
        "{text}"
    );
    assert!(
        text.contains(&compact("Frage a) ist mit „Nein“ beantwortet")),
        "{text}"
    );

    let unanswered = super::GwgIdentificationSheet {
        person_answers: PersonAnswers::default(),
        pep_review: PepReview::default(),
        politically_exposed: false,
        ..open
    };
    let bytes = super::build_gwg_identification_pdf(
        &unanswered,
        &legal_test_agency(),
        None,
        "GWG-20261030-UNITTEST0003",
    )
    .unwrap();
    let text = compact(&assert_legal_pdf_chrome(
        &bytes,
        "GWG-20261030-UNITTEST0003",
    ));
    assert!(
        text.contains(&compact("Angabe der Person keine Angabe")),
        "{text}"
    );
    assert_eq!(text.matches("[]Ja[]Nein").count(), 1, "{text}");
    assert_eq!(text.matches("[]Ja[X]Nein").count(), 3, "{text}");
}

#[test]
fn gwg_identification_sheet_prints_the_payment_route_of_the_one_who_pays() {
    let transfer = super::GwgIdentificationSheet {
        role: "Patient/in",
        first_name: "Anna".to_string(),
        last_name: "Muster".to_string(),
        payment_route: Some(super::GwgPaymentRoute {
            method: Some("bank_transfer".to_string()),
            account_country: Some("DE".to_string()),
            account_holder: Some("Anna Muster".to_string()),
            bank_name: Some("Musterbank".to_string()),
            via_third_party: Some(false),
            ..Default::default()
        }),
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 6).unwrap(),
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &transfer,
        &legal_test_agency(),
        None,
        "GWG-20261006-UNITTEST0007",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261006-UNITTEST0007");
    assert!(
        text.contains(
            "Angaben zum Zahlungsweg (Patientenformular, Abschnitt „Rechnung und Zahlung“)"
        ),
        "{text}"
    );
    assert!(!text.contains("Abschnitt 8"), "{text}");
    assert_eq!(
        transfer.payment_route.as_ref().unwrap().line(),
        "Überweisung · Konto in Deutschland · Kontoinhaber/in: Anna Muster · Bank: Musterbank"
    );
    for part in [
        "Überweisung",
        "Konto in Deutschland",
        "Kontoinhaber/in: Anna Muster",
        "Bank: Musterbank",
    ] {
        assert!(text.contains(part), "{part} missing in {text}");
    }
    assert!(text.contains("Zahlung über Dritte / Zahlungsdienstleister"));
    assert!(!text.contains("gesonderte Prüfung"));
    assert!(
        !text.contains("Zahlung von einem Konto"),
        "no QES, no § 12 line"
    );

    let cash = super::GwgIdentificationSheet {
        payment_route: Some(super::GwgPaymentRoute {
            method: Some("cash".to_string()),
            via_third_party: Some(true),
            via_third_party_details: Some("Mein Bruder bringt das Geld.".to_string()),
            flags: vec!["cash_payment", "third_party_payment"],
            ..Default::default()
        }),
        ..transfer.clone()
    };
    let bytes = super::build_gwg_identification_pdf(
        &cash,
        &legal_test_agency(),
        None,
        "GWG-20261006-UNITTEST0008",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261006-UNITTEST0008");
    assert_eq!(
        cash.payment_route.as_ref().unwrap().third_party_line(),
        "ja – Mein Bruder bringt das Geld."
    );
    assert_eq!(
        cash.payment_route.as_ref().unwrap().hint().as_deref(),
        Some("Barzahlung / Zahlung über Dritte – gesonderte Prüfung")
    );
    assert!(text.contains("Mein Bruder bringt das Geld."));
    assert!(text.contains("Barzahlung / Zahlung über Dritte"));
    assert!(text.contains("gesonderte Prüfung"));
    assert!(!text.contains("Kontoinhaber/in"));
    let other = super::GwgPaymentRoute {
        method: Some("other".to_string()),
        details: Some("Scheck".to_string()),
        flags: vec!["other_method"],
        ..Default::default()
    };
    assert_eq!(other.line(), "Sonstiger Zahlungsweg: Scheck");
    assert_eq!(other.third_party_line(), "keine Angabe");
    assert_eq!(
        other.hint().as_deref(),
        Some("sonstiger Zahlungsweg – gesonderte Prüfung")
    );
    let empty = super::GwgPaymentRoute::default();
    assert_eq!(empty.line(), "keine Angabe");
    assert_eq!(empty.hint(), None);
    let crypto = super::GwgPaymentRoute {
        method: Some("crypto".to_string()),
        via_third_party: Some(false),
        flags: vec!["crypto_payment"],
        ..Default::default()
    };
    assert_eq!(crypto.line(), "Kryptowährung");
    assert_eq!(crypto.third_party_line(), "nein");
    assert_eq!(
        crypto.hint().as_deref(),
        Some("Kryptowährung – gesonderte Prüfung")
    );

    let not_asked = super::GwgIdentificationSheet {
        payment_route: Some(super::GwgPaymentRoute {
            method: Some("bank_transfer".to_string()),
            account_holder: Some("Anna Muster".to_string()),
            ..Default::default()
        }),
        ..transfer.clone()
    };
    let bytes = super::build_gwg_identification_pdf(
        &not_asked,
        &legal_test_agency(),
        None,
        "GWG-20261010-UNITTEST0009",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261010-UNITTEST0009");
    assert!(text.contains("Kontoinhaber/in: Anna Muster"), "{text}");
    assert!(!text.contains("Zahlungsdienstleister"), "{text}");
}

#[test]
fn gwg_identification_sheet_of_a_representative_and_of_a_represented_adult() {
    let parent = super::GwgIdentificationSheet {
        role: "Gesetzliche/r Vertreter/in (Elternteil)",
        first_name: "Anna".to_string(),
        last_name: "Muster".to_string(),
        birth_date: NaiveDate::from_ymd_opt(1985, 3, 2),
        birth_place: Some("Berlin".to_string()),
        citizenships: vec!["DE".to_string()],
        street: Some("Musterweg 1".to_string()),
        zip: Some("10115".to_string()),
        city: Some("Berlin".to_string()),
        country: Some("DE".to_string()),
        identity_document_type: Some("id_card".to_string()),
        identity_document_number: Some("L01X00T47".to_string()),
        identity_document_valid_until: NaiveDate::from_ymd_opt(2031, 2, 1),
        identity_document_on_file: true,
        treated_person: Some("Mia Muster, geb. 05.04.2016".to_string()),
        also_payer: true,
        other_representatives: vec!["Ben Muster".to_string()],
        authority_on_file: false,
        acts_on_own_account: Some(true),
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &parent,
        &legal_test_agency(),
        None,
        "GWG-20261005-UNITTEST0004",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0004");
    assert!(text.contains("Muster, Anna"));
    assert!(text.contains("Gesetzliche/r Vertreter/in (Elternteil)"));
    assert!(text.contains("Behandelte Person"));
    assert!(text.contains("Mia Muster, geb. 05.04.2016"));
    assert!(text.contains("Zugleich Zahler/in"));
    assert!(text.contains("Personalausweis, Nr. L01X00T47, gültig bis 01.02.2031"));
    assert!(text.contains("[X] Die erforderliche Kopie/Fotografie"));
    assert!(text.contains("der Vertragspartner handelt selbst"));
    assert!(text.contains("Ben Muster (eigener Bogen)"));
    assert!(text.contains("[ ] Der Nachweis der Vertretungsberechtigung für das Kind"));

    let sole = super::GwgIdentificationSheet {
        also_payer: false,
        other_representatives: Vec::new(),
        authority_on_file: true,
        ..parent
    };
    let bytes = super::build_gwg_identification_pdf(
        &sole,
        &legal_test_agency(),
        None,
        "GWG-20261005-UNITTEST0005",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0005");
    assert!(!text.contains("Zugleich Zahler/in"));
    assert!(!text.contains("eigener Bogen"));
    assert!(text.contains("[X] Der Nachweis der Vertretungsberechtigung für das Kind"));

    let acting =
        |legal_guardian: bool, name: &str, authority_on_file: bool| super::GwgSheetActingPerson {
            identity_document_valid_until: if legal_guardian {
                NaiveDate::from_ymd_opt(2020, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(2099, 1, 1)
            },
            role: if legal_guardian {
                "Rechtliche/r Betreuer/in"
            } else {
                "Bevollmächtigte/r Vertreter/in"
            },
            legal_guardian,
            name: name.to_string(),
            birth_date: NaiveDate::from_ymd_opt(1984, 7, 9),
            address: Some("Nebenweg 2, 80331 München, Deutschland".to_string()),
            identity_document: Some("Reisepass, Nr. C01X00T47".to_string()),
            identity_document_on_file: true,
            authority_on_file,
        };
    let adult = super::GwgIdentificationSheet {
        role: "Patient/in",
        first_name: "Anna".to_string(),
        last_name: "Muster".to_string(),
        acting_persons: vec![
            acting(false, "Ben Muster", false),
            acting(true, "Carla Muster", true),
        ],
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &adult,
        &legal_test_agency(),
        None,
        "GWG-20261005-UNITTEST0006",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261005-UNITTEST0006");
    assert!(!text.contains("handelt selbst"));
    assert!(!text.contains("Behandelte Person"));
    assert!(text.contains("Ben Muster (Bevollmächtigte/r Vertreter/in)"));
    assert!(text.contains("Carla Muster (Rechtliche/r Betreuer/in)"));
    assert!(text.contains("09.07.1984"));
    assert!(text.contains("Nebenweg 2, 80331 München, Deutschland"));
    assert!(text.contains("Reisepass, Nr. C01X00T47"));
    assert!(text.contains("liegt vor (Bestellungsurkunde bzw. Betreuerausweis)"));
    assert!(!text.contains("liegt vor (Vollmacht)"));
    assert!(text.contains("[X] Bei Betreuten"));
    assert_eq!(
        text.matches("[X] Die erforderliche Kopie/Fotografie")
            .count(),
        1,
        "{text}"
    );
    assert_eq!(
        text.matches("[ ] Die erforderliche Kopie/Fotografie")
            .count(),
        2,
        "{text}"
    );
}

#[test]
fn gwg_identity_copy_is_valid_only_with_the_scan_and_a_current_date() {
    let today = NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
    let future = NaiveDate::from_ymd_opt(2030, 1, 1);
    let past = NaiveDate::from_ymd_opt(2020, 1, 1);
    assert!(super::gwg_identity_copy_valid(true, future, today));
    assert!(super::gwg_identity_copy_valid(true, Some(today), today));
    assert!(!super::gwg_identity_copy_valid(true, None, today));
    assert!(!super::gwg_identity_copy_valid(true, past, today));
    assert!(!super::gwg_identity_copy_valid(false, future, today));
}

#[test]
fn the_payers_paper_identity_notes_are_read_back() {
    let full = super::parse_payer_identity_notes(
        "Personalausweis Nr. L01X00T47, Ausstellungsstaat DE, gültig bis 31.12.2031",
    );
    assert_eq!(
        full,
        super::PaperIdentityNotes {
            kind: Some("id_card".to_string()),
            number: Some("L01X00T47".to_string()),
            country: Some("DE".to_string()),
            valid_until: NaiveDate::from_ymd_opt(2031, 12, 31),
        }
    );
    let line = super::gwg_identity_document_line(super::GwgIdentityDocument {
        kind: full.kind.as_deref(),
        number: full.number.as_deref(),
        country: full.country.as_deref(),
        valid_until: full.valid_until,
        ..Default::default()
    });
    assert_eq!(
        line,
        "Personalausweis, Nr. L01X00T47, ausgestellt in Deutschland, gültig bis 31.12.2031"
    );
    let partial =
        super::parse_payer_identity_notes("Ausweisdokument Nr. P7, gültig bis 01.02.2030");
    assert_eq!(partial.kind, None);
    assert_eq!(partial.number.as_deref(), Some("P7"));
    assert_eq!(partial.valid_until, NaiveDate::from_ymd_opt(2030, 2, 1));
    assert_eq!(
        super::parse_payer_identity_notes("Reisepass Nr. P7654321, gültig bis 31.12.2031")
            .kind
            .as_deref(),
        Some("passport")
    );
    assert_eq!(
        super::parse_payer_identity_notes("Kopie vom Termin, unscharf"),
        super::PaperIdentityNotes::default()
    );
    assert_eq!(
        super::gwg_payer_paper_measures(NaiveDate::from_ymd_opt(2026, 10, 29)),
        "Befragung der zahlenden Person: Selbstauskunft auf Papier, unterschrieben am 29.10.2026 (Angaben zur Herkunft der Mittel dort)"
    );
    assert_eq!(
        super::gwg_payer_paper_measures(None),
        "Befragung der zahlenden Person: Selbstauskunft steht aus"
    );
}

#[test]
fn gwg_identification_sheet_of_an_adults_representative_and_legal_guardian() {
    let agent = super::GwgIdentificationSheet {
        role: super::gwg_adult_acting_role(false),
        first_name: "Ben".to_string(),
        last_name: "Vertreter".to_string(),
        birth_date: NaiveDate::from_ymd_opt(1984, 7, 9),
        birth_place: Some("München".to_string()),
        citizenships: vec!["DE".to_string()],
        street: Some("Nebenweg 2".to_string()),
        zip: Some("80331".to_string()),
        city: Some("München".to_string()),
        country: Some("DE".to_string()),
        identity_document_type: Some("passport".to_string()),
        identity_document_number: Some("C01X00T47".to_string()),
        identity_document_valid_until: NaiveDate::from_ymd_opt(2031, 2, 1),
        identity_document_on_file: true,
        treated_person: Some("Anna Muster, geb. 03.02.1985".to_string()),
        acts_for_adult: true,
        other_representatives: vec!["Carla Muster (Rechtliche/r Betreuer/in)".to_string()],
        authority_on_file: true,
        acts_on_own_account: Some(true),
        reviewer_name: "Bearbeiter Beispiel".to_string(),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 10).unwrap(),
        ..Default::default()
    };
    let bytes = super::build_gwg_identification_pdf(
        &agent,
        &legal_test_agency(),
        None,
        "GWG-20261010-UNITTEST0001",
    )
    .unwrap();
    assert_signature_frames_detected(&bytes);
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261010-UNITTEST0001");
    assert!(text.contains("Vertreter, Ben"));
    assert!(text.contains("Bevollmächtigte/r Vertreter/in"));
    assert!(text.contains("Vertretene Person"));
    assert!(!text.contains("Behandelte Person"));
    assert!(text.contains("Anna Muster, geb. 03.02.1985"));
    assert!(text.contains("Reisepass, Nr. C01X00T47, gültig bis 01.02.2031"));
    assert!(text.contains("09.07.1984, München"));
    assert!(text.contains("Nebenweg 2, 80331 München"));
    assert!(text.contains("Carla Muster (Rechtliche/r Betreuer/in) (eigener Bogen)"));
    assert!(text.contains(
        "[X] Der Nachweis der Vertretungsberechtigung für die vertretene Person (Vollmacht)"
    ));
    assert!(!text.contains("für das Kind"));
    assert!(!text.contains("Bei Betreuten"), "{text}");

    let guardian = super::GwgIdentificationSheet {
        role: super::gwg_adult_acting_role(true),
        first_name: "Carla".to_string(),
        last_name: "Muster".to_string(),
        legal_guardian: true,
        other_representatives: Vec::new(),
        ..agent
    };
    let bytes = super::build_gwg_identification_pdf(
        &guardian,
        &legal_test_agency(),
        None,
        "GWG-20261010-UNITTEST0002",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261010-UNITTEST0002");
    assert!(text.contains("Rechtliche/r Betreuer/in"));
    assert!(!text.contains("eigener Bogen"));
    assert!(
        text.contains("[X] Der Nachweis der Vertretungsberechtigung für die vertretene Person")
    );
    assert!(text.contains("(Bestellungsurkunde bzw. Betreuerausweis) liegt vor"));
    assert!(!text.contains("Bei Betreuten"), "{text}");
    let without_deed = super::GwgIdentificationSheet {
        authority_on_file: false,
        ..guardian
    };
    let bytes = super::build_gwg_identification_pdf(
        &without_deed,
        &legal_test_agency(),
        None,
        "GWG-20261010-UNITTEST0003",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "GWG-20261010-UNITTEST0003");
    assert!(!text.contains("Bei Betreuten"), "{text}");
    assert!(
        text.contains("[ ] Der Nachweis der Vertretungsberechtigung für die vertretene Person")
    );
}

fn gwg_staff_sheet() -> super::GwgStaffTrainingSheet {
    super::GwgStaffTrainingSheet {
        last_name: "Muster".to_string(),
        first_name: "Anna".to_string(),
        employment_start: NaiveDate::from_ymd_opt(2019, 3, 1),
        position: "Dolmetscher/in".to_string(),
        department: "Dolmetscherdienst".to_string(),
        instructed_on: NaiveDate::from_ymd_opt(2026, 10, 7).unwrap(),
        delivered_by_other: None,
        form_oral: true,
        form_material: true,
        form_other: None,
        instructions: super::GWG_STAFF_INSTRUCTIONS
            .iter()
            .map(|(code, _)| code.to_string())
            .collect(),
        reliability: super::GwgStaffReliability::LongStanding,
        management_name: "Ben Beispiel".to_string(),
    }
}

#[test]
fn gwg_staff_training_sheet_prints_the_record_on_two_pages_without_the_goods_trader_rule() {
    let generated = super::build_gwg_staff_training_pdf(
        &gwg_staff_sheet(),
        &legal_test_agency(),
        "GWU-20261007-UNITTEST0001",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&generated.bytes, "GWU-20261007-UNITTEST0001");
    let pages = normalized_pdf_pages(&generated.bytes);
    assert_eq!(pages.len(), 2, "{pages:#?}");
    assert!(
        pages[0].contains("Unterschrift der/des Beschäftigten"),
        "{}",
        pages[0]
    );
    assert!(!pages[0].contains("3. Risikoangemessene"));
    assert!(pages[1].contains("3. Risikoangemessene"));
    assert!(pages[1].contains("Unterschrift der Geschäftsleitung"));

    assert!(text.contains("Risikomanagement (§ 6 Abs. 2 GwG)"));
    assert!(text.contains("Dokumentation interner Sicherungsmaßnahmen"));
    assert!(text.contains("Muster, Anna"));
    assert!(text.contains("01.03.2019"));
    assert!(text.contains("Dolmetscher/in"));
    assert!(text.contains("Dolmetscherdienst"));
    assert!(text.contains("unterrichtet am 07.10.2026."));
    assert!(text.contains("[X] betriebsintern"));
    assert!(text.contains("[ ] durch Sonstige: ____"));
    assert!(text.contains("[X] einer mündlichen Unterweisung"));
    assert!(text.contains("[X] der Aushändigung des von der zuständigen Aufsichtsbehörde"));
    assert!(text.contains("[ ] Sonstiges: ____"));
    assert!(text.contains("2. Die/Der Beschäftigte wurde gleichzeitig angewiesen,"));
    assert!(
        text.contains(
            "[X] den Geschäfts-/Vertragspartner zu identifizieren (§ 10 Abs. 1 Nr. 1 GwG)."
        )
    );
    assert!(text.contains("auftretende Person zu identifizieren"));
    assert!(
        text.contains("[X] den wirtschaftlich Berechtigten zu ermitteln (§ 10 Abs. 1 Nr. 2 GwG).")
    );
    assert!(text.contains("[X] verstärkte Sorgfaltspflichten zu erfüllen (§ 15 GwG), wenn"));
    assert!(text.contains("„Politisch exponierte Person“"));
    assert!(text.contains("Drittstaat mit hohem Risiko"));
    assert!(text.contains("außergewöhnliche Transaktion"));
    assert!(text.contains("Verdachtsmeldung abzugeben (§ 43 GwG)."));
    assert!(text.contains("5 Jahre aufzubewahren (§ 8 GwG)."));
    assert!(text.contains("Unterschrift der/des Beschäftigten"));
    assert!(text.contains("Name, Vorname in Druckbuchstaben"));
    assert!(text.contains("3. Risikoangemessene Kontrolle auf Zuverlässigkeit der Beschäftigten"));
    assert!(text.contains("[X] a) Nach erfolgter Überprüfung"));
    assert!(text.contains("[ ] b) Die Zuverlässigkeit neu eingestellter"));
    assert!(text.contains("kontinuierlich zu überwachen."));
    assert!(text.contains("Unterschrift der Geschäftsleitung"));
    assert!(text.contains("Ben Beispiel"));
    assert!(!text.contains("Güterhändler"));
    assert!(!text.contains("Bargeld"));
    assert!(!text.contains("10.000"));
}

#[test]
fn gwg_staff_training_sheet_of_a_new_employee_ticks_only_what_was_done() {
    let sheet = super::GwgStaffTrainingSheet {
        employment_start: NaiveDate::from_ymd_opt(2026, 9, 1),
        delivered_by_other: Some("Kanzlei Beispiel GmbH".to_string()),
        form_material: false,
        form_other: Some("Online-Schulung".to_string()),
        instructions: vec!["identify_partner".to_string(), "record_keeping".to_string()],
        reliability: super::GwgStaffReliability::NewEmployee {
            interview: false,
            certificate: true,
            other: Some("Referenz des Vorarbeitgebers".to_string()),
        },
        position: String::new(),
        ..gwg_staff_sheet()
    };
    let generated = super::build_gwg_staff_training_pdf(
        &sheet,
        &legal_test_agency(),
        "GWU-20261007-UNITTEST0002",
    )
    .unwrap();
    let text = assert_legal_pdf_chrome(&generated.bytes, "GWU-20261007-UNITTEST0002");
    assert_eq!(normalized_pdf_pages(&generated.bytes).len(), 2);
    assert!(text.contains("[ ] betriebsintern"));
    assert!(text.contains("[X] durch Sonstige: Kanzlei Beispiel GmbH"));
    assert!(text.contains("[ ] der Aushändigung"));
    assert!(text.contains("[X] Sonstiges: Online-Schulung"));
    assert!(text.contains("[X] den Geschäfts-/Vertragspartner zu identifizieren"));
    assert!(text.contains("[ ] den wirtschaftlich Berechtigten zu ermitteln"));
    assert!(text.contains("[ ] verstärkte Sorgfaltspflichten"));
    assert!(text.contains("[X] die erhobenen Angaben"));
    assert!(text.contains("[ ] a) Nach erfolgter Überprüfung"));
    assert!(text.contains("[X] b) Die Zuverlässigkeit neu eingestellter"));
    assert!(text.contains("[ ] die gezielte Nachfrage"));
    assert!(text.contains("[X] die Vorlage und Aufbewahrung eines Führungszeugnisses"));
    assert!(text.contains("[X] Sonstiges: Referenz des Vorarbeitgebers"));
    assert!(!text.contains("Güterhändler"));
}

#[test]
fn gwg_staff_training_sheets_are_numbered_from_their_record() {
    let record_id = Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
    let generated_at = Utc.with_ymd_and_hms(2026, 10, 7, 9, 30, 0).unwrap();
    assert_eq!(
        generated_document_number_for_template("gwg_staff_training", record_id, generated_at),
        "GWU-20261007-0123456789AB"
    );
}

fn parents_as_party() -> super::ContractingDoc {
    let parent = |first: &str| DocPartyBlock {
        name: format!("{first} Muster"),
        first_name: Some(first.to_string()),
        last_name: Some("Muster".to_string()),
        birth_date: NaiveDate::from_ymd_opt(1980, 2, 1),
        street: Some("Nebenweg 2".to_string()),
        zip: Some("80331".to_string()),
        city: Some("München".to_string()),
        country: Some("Deutschland".to_string()),
        email: Some(format!("{}@example.test", first.to_lowercase())),
        ..DocPartyBlock::default()
    };
    super::ContractingDoc {
        kind: super::PartyKind::LegalRepresentatives,
        representatives: vec![parent("Erika"), parent("Max")],
        guardian: None,
    }
}

fn ward_of(guardian: super::CourtGuardian, name: &str) -> super::ContractingDoc {
    super::ContractingDoc {
        kind: super::PartyKind::PatientRepresented,
        representatives: vec![DocPartyBlock {
            name: name.to_string(),
            ..DocPartyBlock::default()
        }],
        guardian: Some(guardian),
    }
}

#[test]
fn a_court_appointed_guardian_acts_in_the_wards_name() {
    let child = DocPartyBlock {
        name: "Mia Muster".to_string(),
        birth_date: NaiveDate::from_ymd_opt(2015, 3, 4),
        ..DocPartyBlock::default()
    };
    let ward = ward_of(super::CourtGuardian::Vormund, "Greta Vormund");
    assert!(!ward.parents_contract());
    assert!(ward.for_child());
    assert_eq!(ward.debtor_name(&child), "Mia Muster");
    assert!(ward.beneficiary_lines(&child).is_empty());
    assert_eq!(
        ward.represented_by_line().as_deref(),
        Some("gesetzlich vertreten durch den Vormund Greta Vormund")
    );
    assert_eq!(ward.role_line(), "– nachfolgend „Auftraggeber“ genannt –");
    let signers = ward.signers("Mia Muster");
    assert_eq!(signers.len(), 1);
    assert_eq!(signers[0].name, "Greta Vormund");
    assert_eq!(signers[0].anchor, "guardian_1");
    assert_eq!(signers[0].role, "Vormund (ges. Vertreter)");
    let groups = ward.party_line_groups(&child);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0][0], "Mia Muster");
    assert_eq!(
        groups[0].last().unwrap(),
        "gesetzlich vertreten durch den Vormund Greta Vormund"
    );

    let adult = ward_of(super::CourtGuardian::Betreuer, "Ute Betreuerin");
    assert!(!adult.for_child());
    assert_eq!(
        adult.represented_by_line().as_deref(),
        Some("gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in Ute Betreuerin")
    );
    assert_eq!(
        adult.signers("Karl Betreuter")[0].role,
        "Betreuer/in (ges. Vertreter)"
    );

    let party =
        |relation_type: &str, minor: bool| crate::services::contracting_party::ContractingParty {
            kind: super::PartyKind::LegalRepresentatives,
            explicit: false,
            patient_id: Uuid::nil(),
            patient_name: "Mia Muster".to_string(),
            patient_is_minor: minor,
            representatives: vec![crate::services::contracting_party::Representative {
                relation_type: relation_type.to_string(),
                name: "Greta Vormund".to_string(),
                ..Default::default()
            }],
        };
    let doc = super::ContractingDoc::from_party(&party("guardian", true));
    assert_eq!(doc.kind, super::PartyKind::PatientRepresented);
    assert_eq!(doc.guardian, Some(super::CourtGuardian::Vormund));
    let doc = super::ContractingDoc::from_party(&party("guardian", false));
    assert_eq!(doc.guardian, Some(super::CourtGuardian::Betreuer));
    let doc = super::ContractingDoc::from_party(&party("mother", true));
    assert_eq!(doc.kind, super::PartyKind::LegalRepresentatives);
    assert_eq!(doc.guardian, None);
    assert_ne!(
        ward.fingerprint(),
        super::ContractingDoc {
            guardian: None,
            ..ward.clone()
        }
        .fingerprint()
    );
}

#[test]
fn an_adults_consents_are_signed_by_the_betreuer() {
    let party = legal_test_party("Germany");
    let agency = legal_test_agency();
    let bindings = DocumentBindingOverrides::default();
    let betreuer = ward_of(super::CourtGuardian::Betreuer, "Ute Betreuerin");
    let consent = super::build_adult_privacy_consents_pdf_for(
        &party,
        &agency,
        &bindings,
        "EW-20261025-UNITTEST0001",
        None,
        Some(&betreuer),
    )
    .unwrap();
    let release = super::build_adult_confidentiality_release_pdf_for(
        &party,
        &agency,
        &bindings,
        "SE-20261025-UNITTEST0001",
        Some(&betreuer),
    )
    .unwrap();
    for generated in [&consent, &release] {
        assert_eq!(recorded_roles(generated), ["guardian_1"]);
        assert_signature_frames_detected(generated);
        let text = normalized_pdf_text(generated);
        assert!(
            text.contains(
                "gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in Ute Betreuerin,"
            ),
            "{text}"
        );
        assert!(text.contains("Ute Betreuerin"), "{text}");
        assert!(text.contains("Betreuer/in (ges. Vertreter)"), "{text}");
    }
    let own = super::build_adult_privacy_consents_pdf_for(
        &party,
        &agency,
        &bindings,
        "EW-20261025-UNITTEST0002",
        None,
        None,
    )
    .unwrap();
    assert_eq!(recorded_roles(&own), ["client"]);
    assert!(!normalized_pdf_text(&own).contains("vertreten durch"));
}

#[test]
fn minor_contract_names_both_parents_as_party_and_gives_each_a_signature_frame() {
    let contracting = parents_as_party();
    let child = DocPartyBlock {
        name: "Mia Muster".to_string(),
        birth_date: NaiveDate::from_ymd_opt(2015, 3, 4),
        ..DocPartyBlock::default()
    };
    assert_eq!(
        contracting.debtor_name(&child),
        "Erika Muster und Max Muster"
    );
    let beneficiary = contracting.beneficiary_lines(&child);
    assert!(beneficiary[0].contains("zugunsten des Patienten Mia Muster, geb. am 04.03.2015"));
    assert!(beneficiary[0].contains("§ 328 BGB"));
    let girl = DocPartyBlock {
        salutation: Some("Frau".to_string()),
        ..child.clone()
    };
    assert!(
        contracting.beneficiary_lines(&girl)[0]
            .contains("zugunsten der Patientin Mia Muster, geb. am 04.03.2015"),
        "{:?}",
        contracting.beneficiary_lines(&girl)
    );
    assert!(beneficiary[1].contains("Gesamtschuldner"));
    let signers = contracting.signers("Mia Muster");
    assert_eq!(
        signers
            .iter()
            .map(|signer| (signer.name.as_str(), signer.anchor.as_str()))
            .collect::<Vec<_>>(),
        vec![("Erika Muster", "guardian_1"), ("Max Muster", "guardian_2")]
    );

    let represented = super::ContractingDoc {
        kind: super::PartyKind::PatientRepresented,
        ..contracting.clone()
    };
    assert_eq!(represented.debtor_name(&child), "Mia Muster");
    assert!(
        represented.represented_by_line().unwrap().contains(
            "gesetzlich vertreten durch die Sorgeberechtigten Erika Muster und Max Muster"
        )
    );
    assert_eq!(represented.signers("Mia Muster").len(), 2);
    let adult = super::ContractingDoc::default();
    let signers = adult.signers("Anna Beispiel");
    assert_eq!(signers.len(), 1);
    assert_eq!(signers[0].anchor, "client");
}

#[test]
fn framework_contract_with_parents_as_party_prints_both_and_their_frames() {
    let party = legal_test_party("Germany");
    let agency = legal_test_agency();
    let mut context = GeneratedFrameworkContractContext {
        patient_pid: "PT-LEGAL-2".to_string(),
        patient_name: "Mia Muster".to_string(),
        patient_title: None,
        birth_date: NaiveDate::from_ymd_opt(2015, 3, 4),
        patient_address: party.address_line(),
        patient_email: None,
        patient_phone: None,
        patient_salutation: None,
        language: "de".to_string(),
        auto_name: "Rahmenvertrag".to_string(),
        title_override: None,
        introduction: None,
        closing_note: None,
        agency,
        party_sign_place: Some("München".to_string()),
        party_sign_date: NaiveDate::from_ymd_opt(2026, 10, 1),
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: NaiveDate::from_ymd_opt(2026, 10, 1),
        effective_date: NaiveDate::from_ymd_opt(2026, 10, 1),
        cost_threshold: None,
        order_sequence: 1,
        extra_release_recipients: None,
        contract_number: "RV-2026-0099".to_string(),
        contract_status: "draft".to_string(),
        valid_from: NaiveDate::from_ymd_opt(2026, 10, 1),
        signed_at: None,
        order_number: None,
        quote_number: None,
        quote_valid_until: None,
        quote_total_net: None,
        quote_total_vat: None,
        quote_total_gross: None,
        quote_notes: None,
        conditions: Vec::new(),
        line_items: Vec::new(),
        text_blocks: Vec::new(),
        generated_at: Utc.with_ymd_and_hms(2026, 10, 1, 9, 30, 0).unwrap(),
        contracting: parents_as_party(),
    };
    let generated = build_framework_contract_pdf(&context, "DOC-FRAMEWORK-PARENTS").unwrap();
    let roles = generated
        .signature_anchors
        .iter()
        .map(|anchor| anchor.role.as_str())
        .collect::<Vec<_>>();
    assert_eq!(roles, vec!["guardian_1", "agency", "guardian_2"]);
    assert_signature_frames_detected(&generated);
    let text = normalized_pdf_pages(&generated.bytes).join(" ");
    assert!(text.contains("Erika Muster"));
    assert!(text.contains("Max Muster"));
    assert!(text.contains("zugunsten des Patienten Mia Muster"));
    assert!(text.contains("gemeinsam „Auftraggeber“ genannt"));
    assert!(text.contains("geb. am 01.02.1980"), "{text}");
    assert!(text.contains("Nebenweg 2"), "{text}");
    assert!(text.contains("80331 München"), "{text}");
    assert!(!text.contains("Nebenweg 2 | 80331"), "{text}");
    assert!(
        text.contains(
            "Anlage 1 und 2: Einverständniserklärung zur Datenübermittlung und Schweigepflichtsentbindung"
        ),
        "{text}"
    );
    assert!(
        !text.contains("Anlage 2: Schweigepflichtsentbindung"),
        "{text}"
    );
    assert!(text.contains("Anlage 3: Informationsblatt zum Datenschutz"));

    context.contracting = ward_of(super::CourtGuardian::Vormund, "Greta Vormund");
    let generated = build_framework_contract_pdf(&context, "DOC-FRAMEWORK-WARD").unwrap();
    let roles = generated
        .signature_anchors
        .iter()
        .map(|anchor| anchor.role.as_str())
        .collect::<Vec<_>>();
    assert_eq!(roles, vec!["guardian_1", "agency"]);
    assert_signature_frames_detected(&generated);
    let text = normalized_pdf_pages(&generated.bytes).join(" ");
    assert!(text.contains("Mia Muster"), "{text}");
    assert!(
        text.contains("gesetzlich vertreten durch den Vormund Greta Vormund"),
        "{text}"
    );
    assert!(!text.contains("im eigenen Namen"), "{text}");
    assert!(!text.contains("§ 328 BGB"), "{text}");
    assert!(
        text.contains("Unterschrift Vormund (ges. Vertreter)"),
        "{text}"
    );
    assert!(text.contains("Anlage 1 und 2:"), "{text}");
    context.contracting = parents_as_party();
    let generated = build_framework_contract_pdf(&context, "DOC-FRAMEWORK-PARENTS-2").unwrap();
    let text = normalized_pdf_pages(&generated.bytes).join(" ");
    assert!(text.contains("im eigenen Namen zugunsten"), "{text}");
}

#[test]
fn a_contracting_parent_is_printed_with_birth_date_and_address_fields() {
    let contracting = parents_as_party();
    let child = DocPartyBlock {
        name: "Mia Muster".to_string(),
        birth_date: NaiveDate::from_ymd_opt(2015, 3, 4),
        ..DocPartyBlock::default()
    };
    let groups = contracting.party_line_groups(&child);
    assert_eq!(groups.len(), 2);
    assert_eq!(
        groups[0],
        vec![
            "Erika Muster",
            "geb. am 01.02.1980",
            "Nebenweg 2",
            "80331 München",
            "Deutschland",
            "Email: erika@example.test",
        ]
    );
    assert!(
        contracting.beneficiary_lines(&child)[0]
            .starts_with("im eigenen Namen zugunsten des Patienten Mia Muster, geb. am 04.03.2015")
    );

    let mut context = GeneratedSingleOrderContext {
        has_flat_fee: true,
        language: "de".to_string(),
        auto_name: "Einzelauftrag".to_string(),
        title_override: None,
        patient_pid: "PT-PARENTS-1".to_string(),
        party: child,
        agency: legal_test_agency(),
        order_number: "EA-2026-0007".to_string(),
        contract_number: Some("RV-2026-0003".to_string()),
        order_sequence: 1,
        order_date: NaiveDate::from_ymd_opt(2026, 10, 19),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 10, 19),
        specialties: None,
        examination_purpose: None,
        treatment_purpose: None,
        order_components: None,
        period_from: None,
        period_to: None,
        payer: None,
        quote_number: Some("KV-2026-0011".to_string()),
        line_items: Vec::new(),
        total_net: None,
        total_vat: None,
        total_gross: None,
        party_sign_place: None,
        party_sign_date: None,
        agency_sign_place: None,
        agency_sign_date: None,
        generated_at: Utc.with_ymd_and_hms(2026, 10, 19, 10, 0, 0).unwrap(),
        contracting,
    };
    let cells = super::cost_estimate_contracting_cells(&context);
    assert_eq!(
        cells[..5],
        [
            ("Auftraggeber:", "Erika Muster".to_string()),
            ("Geburtsdatum des Auftraggebers:", "01.02.1980".to_string()),
            ("Straße:", "Nebenweg 2".to_string()),
            ("PLZ, Ort:", "80331 München".to_string()),
            ("Land:", "Deutschland".to_string()),
        ]
    );
    assert_eq!(cells.len(), 10);
    context.contracting = super::ContractingDoc::default();
    assert_eq!(
        super::cost_estimate_contracting_cells(&context),
        vec![("Auftraggeber:", "Mia Muster".to_string())]
    );
    context.contracting = ward_of(super::CourtGuardian::Vormund, "Greta Vormund");
    assert_eq!(
        super::cost_estimate_contracting_cells(&context),
        vec![
            ("Auftraggeber:", "Mia Muster".to_string()),
            (
                "Gesetzlich vertreten durch:",
                "Vormund Greta Vormund".to_string()
            ),
        ]
    );
}

#[test]
fn framework_contract_pdf_keeps_main_contract_and_annex_index_only() {
    let party = legal_test_party("Germany");
    let agency = legal_test_agency();
    let context = GeneratedFrameworkContractContext {
        patient_pid: "PT-LEGAL-1".to_string(),
        patient_name: party.name.clone(),
        patient_title: party.title.clone(),
        birth_date: party.birth_date,
        patient_address: party.address_line(),
        patient_email: party.email.clone(),
        patient_phone: party.phone.clone(),
        patient_salutation: party.salutation.clone(),
        language: "de".to_string(),
        auto_name: "Rahmenvertrag".to_string(),
        title_override: None,
        introduction: None,
        closing_note: None,
        agency,
        party_sign_place: Some("Potsdam".to_string()),
        party_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        effective_date: NaiveDate::from_ymd_opt(2026, 7, 1),
        cost_threshold: Some("500".to_string()),
        order_sequence: 1,
        extra_release_recipients: None,
        contract_number: "RV-2026-0042".to_string(),
        contract_status: "draft".to_string(),
        valid_from: NaiveDate::from_ymd_opt(2026, 7, 1),
        signed_at: None,
        order_number: None,
        quote_number: None,
        quote_valid_until: None,
        quote_total_net: None,
        quote_total_vat: None,
        quote_total_gross: None,
        quote_notes: None,
        conditions: Vec::new(),
        line_items: Vec::new(),
        text_blocks: Vec::new(),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 16, 9, 30, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };

    let bytes = build_framework_contract_pdf(&context, "DOC-FRAMEWORK-FALLBACK").unwrap();
    assert_signature_frames_detected(&bytes);
    let pages = normalized_pdf_pages(&bytes);
    assert!(
        pages.len() >= 2,
        "framework contract must have a second page"
    );
    assert!(pages[0].contains("RAHMENDIENSTLEISTUNGSVERTRAG"));
    assert!(!pages[0].contains("Präambel"));
    assert!(pages[1].contains("Präambel"));
    let text = assert_legal_pdf_chrome(&bytes, "RV-2026-0042");
    assert!(!text.contains("DOC-FRAMEWORK-FALLBACK"));
    assert!(text.contains("Deutschland"));
    assert!(text.contains(LEGAL_ADDRESS_STREET));
    assert!(text.contains(LEGAL_ADDRESS_CITY));
    assert!(text.contains("500,00 € der Gesamtsumme"));
    assert!(text.contains("Der Vertrag tritt zum 01.07.2026"));
    assert!(text.contains("Köln, den 16.07.2026"));
    assert!(text.contains("Potsdam, den 16.07.2026"));
    assert!(text.contains("nachfolgend „Auftraggeber“ genannt"));
    assert!(text.contains("nachfolgend „Auftragnehmer“ genannt"));
    assert!(text.contains("gemeinsam „Vertragsparteien“ genannt"));
    for heading in [
        "§ 1 Vertragsgegenstand",
        "§ 2 Vergütung",
        "§ 3 Vertraulichkeit",
        "§ 4 Gewährleistung & Haftung",
        "§ 5 Nutzung von Online-Diensten und Telemedien",
        "§ 6 Vertragslaufzeit & Kündigung",
        "§ 7 Sprache & anwendbares Recht",
        "§ 8 Erfüllungsort",
        "§ 9 Änderungen & Ergänzungen",
        "§ 10 Salvatorische Klausel",
        "§ 11 Bestandteile des Vertrages und Rangfolge",
    ] {
        assert!(
            text.contains(heading),
            "missing framework heading: {heading}"
        );
    }
    for annex in [
        "Anlage 1: Einverständnis zur Datenübermittlung",
        "Anlage 2: Schweigepflichtsentbindung",
        "Anlage 3: Informationsblatt zum Datenschutz",
    ] {
        assert!(text.contains(annex), "missing annex index entry: {annex}");
    }
    assert!(text.contains(
        "Die entsprechende Vorlage des Einzelauftrags wird separat als eigenes Dokument generiert"
    ));
    assert!(!text.contains("Anlage 4"));
    assert!(!text.contains("beigefügt"));
    for annex_body_marker in [
        "bitte ankreuzen",
        "Daher entbinde ich alle meine behandelnden Ärzte",
        "Kategorien der verarbeiteten personenbezogenen Daten",
        "EINZELAUFTRAG ZUM RAHMENDIENSTLEISTUNGSVERTRAG",
    ] {
        assert!(
            !text.contains(annex_body_marker),
            "embedded annex body marker: {annex_body_marker}"
        );
    }
}

#[test]
fn admin_signature_grid_places_client_left_and_agency_right() {
    let (document, regular, bold) = new_admin_pdf().unwrap();
    let mut layout = TreatmentPlanPdfLayout::new("Signatures".to_string(), regular, bold);

    admin_signature_grid(
        &mut layout,
        AdminSignatureParty {
            place: Some("Berlin"),
            date: NaiveDate::from_ymd_opt(2026, 7, 17),
            name: "Anna Beispiel",
            role: "Auftraggeber",
            anchor: None,
        },
        AdminSignatureParty {
            place: Some("Köln"),
            date: NaiveDate::from_ymd_opt(2026, 7, 16),
            name: "GMED - Agentur für Patientenbetreuung",
            role: "Auftragnehmer",
            anchor: None,
        },
    );

    let cursor_x_positions = layout
        .page_ops
        .iter()
        .filter_map(|op| match op {
            Op::SetTextCursor { pos } => Some(pos.x.0),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(cursor_x_positions.len(), 6);
    let anchors = layout.signature_anchors.clone();
    assert_eq!(anchors.len(), 2);
    assert_eq!(anchors[0].role, "client");
    assert_eq!(anchors[1].role, "agency");
    assert!(
        anchors
            .iter()
            .all(|anchor| anchor.page == 0 && anchor.height_mm > 9.0)
    );
    assert!(anchors[0].x_mm < anchors[1].x_mm);
    let page_midpoint_pt = pdf_mm_to_pt(PDF_PAGE_WIDTH_MM / 2.0).0;
    assert!(
        cursor_x_positions[..3]
            .iter()
            .all(|x| *x < page_midpoint_pt)
    );
    assert!(
        cursor_x_positions[3..]
            .iter()
            .all(|x| *x > page_midpoint_pt)
    );

    let text = normalized_pdf_text(&finalize_admin_pdf(document, layout));
    for expected in [
        "Anna Beispiel",
        "Berlin, den 17.07.2026",
        "Auftraggeber",
        "GMED - Agentur für Patientenbetreuung",
        "Köln, den 16.07.2026",
        "Unterschrift, Stempel",
    ] {
        assert!(
            text.contains(expected),
            "missing signature text: {expected}"
        );
    }
}

#[test]
fn admin_signature_grid_starts_near_top_on_dedicated_page() {
    let (_document, regular, bold) = new_admin_pdf().unwrap();
    let mut layout = TreatmentPlanPdfLayout::new_legal(Vec::new(), regular, bold);
    layout.text_block(
        "Previous page content",
        9.5,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.0,
    );
    layout.y_mm = PDF_LEGAL_CONTENT_BOTTOM_MM + 30.0;

    admin_signature_grid(
        &mut layout,
        AdminSignatureParty {
            place: Some("Berlin"),
            date: NaiveDate::from_ymd_opt(2026, 7, 17),
            name: "Anna Beispiel",
            role: "Auftraggeber",
            anchor: None,
        },
        AdminSignatureParty {
            place: Some("München"),
            date: NaiveDate::from_ymd_opt(2026, 7, 17),
            name: "GMED - Agentur für Patientenbetreuung",
            role: "Auftragnehmer",
            anchor: None,
        },
    );

    assert_eq!(layout.pages.len(), 1);
    let signature_text_y_positions = layout
        .page_ops
        .iter()
        .filter_map(|op| match op {
            Op::SetTextCursor { pos } => Some(pos.y.0),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(signature_text_y_positions.len(), 6);
    assert!(
        signature_text_y_positions
            .iter()
            .all(|y| *y > pdf_mm_to_pt(225.0).0)
    );
}

#[test]
fn single_order_scope_points_preserve_catalog_description_items() {
    let item = GeneratedContractLineItem {
        description_items: None,
        localized_sections: Vec::new(),
        description: "Concierge Service Essential (1 Tag)".to_string(),
        quantity: "1".to_string(),
        unit_price: "150,00 €".to_string(),
        line_gross: "150,00 €".to_string(),
        vat_rate: Some("19".to_string()),
        is_cost_passthrough: false,
        notes: Some(
            "1) Dining: Up to 2 restaurant reservations per day\n2) Transport Coordination: up to 2 transfers/day\n\nNOT INCLUDED\n- Private chauffeur services\n- Security services"
                .to_string(),
        ),
        tax_profile_id: None,
        vat_category: None,
        exemption_reason: None,
    };

    assert_eq!(
        single_order_scope_points(&item),
        vec![
            "Dining: Up to 2 restaurant reservations per day",
            "Transport Coordination: up to 2 transfers/day",
            "NOT INCLUDED",
            "Private chauffeur services",
            "Security services",
        ]
    );
}

#[test]
fn single_order_scope_points_use_explicit_items_without_splitting_their_text() {
    let lines: Vec<super::ServiceLineInput> = serde_json::from_value(serde_json::json!([{
        "description": "Support",
        "note": "Old fallback text",
        "description_items": [
            {"id": "second", "text": "One point\n\nwith paragraphs\n- and a nested line"},
            {"id": "first", "text": "Another point"}
        ]
    }]))
    .unwrap();
    let items = super::service_lines_to_items(&lines);
    assert_eq!(
        single_order_scope_points(&items[0]),
        vec![
            "One point\n\nwith paragraphs\n- and a nested line",
            "Another point"
        ]
    );
    let persisted = serde_json::to_value(&lines).unwrap();
    let restored: Vec<super::ServiceLineInput> = serde_json::from_value(persisted).unwrap();
    assert_eq!(restored[0].description_items, lines[0].description_items);
}

#[test]
fn single_order_and_order_cost_estimate_are_separate_legal_documents() {
    let mut context = GeneratedSingleOrderContext {
        has_flat_fee: true,
        language: "de".to_string(),
        auto_name: "Einzelauftrag".to_string(),
        title_override: None,
        patient_pid: "PT-LEGAL-2".to_string(),
        party: legal_test_party("Germany"),
        agency: AgencyContractSettings {
            bank_holder: Some("GMED Testkonto".to_string()),
            bank_name: Some("Testbank".to_string()),
            bank_swift: Some("TESTDEFF".to_string()),
            bank_iban: Some("DE00 0000 0000 0000 0000 00".to_string()),
            ..legal_test_agency()
        },
        order_number: "EA-2026-0017".to_string(),
        contract_number: Some("RV-2026-0042".to_string()),
        order_sequence: 2,
        order_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 7, 1),
        specialties: Some("Kardiologie".to_string()),
        examination_purpose: Some("kardiologischen Untersuchung".to_string()),
        treatment_purpose: Some("kardiologische Behandlung".to_string()),
        order_components: Some(
            "Anlage 1 zum 2. Einzelauftrag: Kostenvoranschlag Nr.: KV-2026-0042 (separates Dokument)"
                .to_string(),
        ),
        period_from: NaiveDate::from_ymd_opt(2026, 8, 3),
        period_to: NaiveDate::from_ymd_opt(2026, 8, 7),
        payer: None,
        quote_number: Some("KV-2026-0042".to_string()),
        line_items: vec![
            GeneratedContractLineItem {
                description_items: Some(vec![
                    crate::service_description::ServiceDescriptionItem {
                        id: "contacts".to_string(),
                        text: "Herstellung von Kontakten\n\nund Terminvereinbarungen.".to_string(),
                    },
                    crate::service_description::ServiceDescriptionItem {
                        id: "coordination".to_string(),
                        text: "Koordination der interdisziplinären Zusammenarbeit.".to_string(),
                    },
                ]),
                localized_sections: Vec::new(),
                description: "Organisation der Behandlung (pro 1 Ärzte) (im Zeitraum 17.12.2025 bis 19.12.2025)".to_string(),
                quantity: "5".to_string(),
                unit_price: "100,00 €".to_string(),
                line_gross: "500,00 €".to_string(),
                vat_rate: Some("19".to_string()),
                is_cost_passthrough: false,
                notes: Some(
                    "Herstellung von Kontakten und Terminvereinbarungen.\n\nKoordination der interdisziplinären Zusammenarbeit."
                        .to_string(),
                ),
                tax_profile_id: None,
                vat_category: None,
                exemption_reason: None,
            },
            GeneratedContractLineItem {
                description_items: None,
                localized_sections: Vec::new(),
                description: "Beratungsleistungen (auch telefonisch) und Datenmanagement"
                    .to_string(),
                quantity: "1".to_string(),
                unit_price: "999,00 €".to_string(),
                line_gross: "999,00 €".to_string(),
                vat_rate: Some("19".to_string()),
                is_cost_passthrough: false,
                notes: None,
                tax_profile_id: None,
                vat_category: None,
                exemption_reason: None,
            },
            GeneratedContractLineItem {
                description_items: None,
                localized_sections: Vec::new(),
                description: "Dolmetscher-/Betreuungsleistung".to_string(),
                quantity: "8".to_string(),
                unit_price: "100,00 EUR/1 Stunde".to_string(),
                line_gross: "800,00 €".to_string(),
                vat_rate: Some("19".to_string()),
                is_cost_passthrough: false,
                notes: None,
                tax_profile_id: None,
                vat_category: None,
                exemption_reason: None,
            },
        ],
        total_net: Some("2.299,00 €".to_string()),
        total_vat: Some("436,81 €".to_string()),
        total_gross: Some("2.735,81 €".to_string()),
        party_sign_place: Some("Berlin".to_string()),
        party_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 16, 10, 0, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };

    let bytes = build_single_order_pdf(&context, "DOC-ORDER-FALLBACK").unwrap();
    assert_signature_frames_detected(&bytes);
    let pages = normalized_pdf_pages(&bytes);
    assert!(pages.len() >= 2, "single order must have a second page");
    assert!(pages[0].contains("Auftragsnummer: EA-2026-0017"));
    assert!(!pages[0].contains("Präambel"));
    assert!(pages[1].contains("Präambel"));
    let text = assert_legal_pdf_chrome(&bytes, "EA-2026-0017");
    assert!(!text.contains("DOC-ORDER-FALLBACK"));
    assert!(!text.contains("Anlage 4"));
    assert!(text.contains("Auftragsnummer: EA-2026-0017"));
    assert!(text.contains("Rahmendienstleistungsvertrag Nr.: RV-2026-0042"));
    assert!(!text.contains("geb. am 12.04.1988"));
    assert!(text.contains("Deutschland"));
    assert!(text.contains("Köln, den 16.07.2026"));
    assert!(text.contains("Berlin, den 16.07.2026"));
    assert!(text.contains("I. Leistungsumfang"));
    assert!(!text.contains("1. Individuelle Beratung"));
    assert!(text.contains("II. Vergütungsvereinbarung"));
    assert!(text.contains("IX. Bestandteile des Einzelauftrages und Rangfolge"));
    assert!(text.contains("Kostenvoranschlag Nr.: KV-2026-0042"));
    assert!(!text.contains("Kontoinhaber: GMED Testkonto"));
    assert!(!text.contains("Bank: Testbank"));
    assert!(!text.contains("SWIFT-Code: TESTDEFF"));
    assert!(!text.contains("IBAN: DE00 0000 0000 0000 0000 00"));
    assert!(!text.contains("Zahlungen aus diesem Einzelauftrag sind auf das folgende Konto"));
    assert!(!text.contains(
        "Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn zu überweisen an"
    ));
    assert!(!text.contains("Ggf. fordern wir während der Durchführung des Auftrages"));
    assert!(text.contains("Organisation der Behandlung"));
    assert!(text.contains("Beratungsleistungen (auch telefonisch) und Datenmanagement"));
    assert!(text.contains("Dolmetscher-/Betreuungsleistung"));
    assert!(text.contains("HONORAR*"));
    assert!(text.contains("ANMERKUNG"));
    assert!(text.contains("1. Herstellung von Kontakten und Terminvereinbarungen."));
    assert!(text.contains("2. Koordination der interdisziplinären Zusammenarbeit."));
    assert!(text.contains("Einschließlich folgender Absätze aus dem (I) Leistungsumfang: 1, 2."));
    assert!(!text.contains("Leistung — Einzelpreis — Menge — Summe"));
    assert!(!text.contains("Gesamtsumme: 476,00 €"));
    assert!(text.contains(
        "*Alle angegebenen Preise zzgl. MwSt. 19 %. Der konkrete Aufwand wird im Kostenvoranschlag"
    ));
    assert!(!text.contains("§ 4 Nr. 14 UStG"));

    context.line_items.push(GeneratedContractLineItem {
        description_items: None,
        localized_sections: Vec::new(),
        description: super::ESTIMATED_OUTLAYS_DESCRIPTION.to_string(),
        quantity: "1".to_string(),
        unit_price: "50,00 €".to_string(),
        line_gross: "50,00 €".to_string(),
        vat_rate: Some("0".to_string()),
        is_cost_passthrough: false,
        notes: None,
        tax_profile_id: None,
        vat_category: None,
        exemption_reason: None,
    });
    context.total_net = Some("2.349,00 €".to_string());
    context.total_gross = Some("2.785,81 €".to_string());

    let estimate_bytes = build_order_cost_estimate_pdf(&context, "DOC-QUOTE-FALLBACK").unwrap();
    assert_signature_frames_detected(&estimate_bytes);
    let estimate_text = assert_legal_pdf_chrome(&estimate_bytes, "KV-2026-0042");
    assert!(!estimate_text.contains("DOC-QUOTE-FALLBACK"));
    assert!(estimate_text.contains("Anlage 1 zum Einzelauftrag"));
    assert!(estimate_text.contains("KOSTENVORANSCHLAG"));
    assert!(estimate_text.contains("ZUM 2. EINZELAUFTRAG"));
    assert!(estimate_text.contains("Kostenvoranschlag Nr. :"));
    assert!(estimate_text.contains("KV-2026-0042"));
    assert!(estimate_text.contains("Geburtsdatum des Auftraggebers:"));
    assert!(estimate_text.contains("12.04.1988"));
    assert!(estimate_text.contains("Rahmendienstleistungsvertrag Nr.:"));
    assert!(estimate_text.contains("RV-2026-0042"));
    assert!(estimate_text.contains("Einzelauftrag Nr.:"));
    assert!(estimate_text.contains("EA-2026-0017"));
    assert!(!estimate_text.contains("Rahmendienstleistungsvertrag vom:"));
    assert!(!estimate_text.contains("Einzelauftrag vom:"));
    assert!(!estimate_text.contains("Auftragsnummer: EA-2026-0017"));
    assert!(estimate_text.contains("HONORAR PRO EINHEIT"));
    assert!(estimate_text.contains("VORAUSSICHTLICHER AUFWAND (IN EINHEITEN)"));
    assert!(estimate_text.contains("Nettowert:"));
    assert!(estimate_text.contains("MwSt. 19%:"));
    assert!(!estimate_text.contains("nach dem für die jeweilige Leistung geltenden Steuersatz"));
    assert!(estimate_text.contains("Voraussichtliche Auslagen:"));
    assert!(estimate_text.contains("Gesamtsumme:"));
    assert!(estimate_text.contains("Organisation der Behandlung"));
    assert!(estimate_text.contains("Beratungsleistungen (auch telefonisch) und Datenmanagement"));
    assert!(estimate_text.contains("Dolmetscher-/Betreuungsleistung"));
    assert!(estimate_text.contains("100,00 EUR/1 Stunde"));
    assert!(estimate_text.contains("2.299,00 €"));
    assert!(estimate_text.contains("436,81 €"));
    assert!(estimate_text.contains("50,00 €"));
    assert!(estimate_text.contains("2.785,81 €"));
    assert_eq!(
        estimate_text
            .matches(super::ESTIMATED_OUTLAYS_DESCRIPTION)
            .count(),
        1,
        "estimated outlays must be rendered once in the totals block"
    );
    let net_position = estimate_text.find("Nettowert:").unwrap();
    let vat_position = estimate_text.find("MwSt. 19%:").unwrap();
    let outlays_position = estimate_text.find("Voraussichtliche Auslagen:").unwrap();
    let gross_position = estimate_text.find("Gesamtsumme:").unwrap();
    assert!(net_position < vat_position);
    assert!(vat_position < outlays_position);
    assert!(outlays_position < gross_position);
    let intro_block = [
        "Sehr geehrte Damen und Herren",
        "hiermit erhalten Sie eine Übersicht über die zu erwartenden Kosten",
        "Bitte beachten Sie, dass es sich lediglich um eine vorläufige Berechnung handelt",
        "Höhere Kosten können sich z.B. bei Komplikationen",
    ];
    let table_position = estimate_text
        .find("HONORAR PRO EINHEIT")
        .expect("missing estimate table header");
    let mut previous_intro_position = 0;
    for line in intro_block {
        let position = estimate_text
            .find(line)
            .unwrap_or_else(|| panic!("missing estimate intro line: {line}"));
        assert!(
            position >= previous_intro_position && position < table_position,
            "estimate intro line is not before the table: {line}"
        );
        previous_intro_position = position;
    }
    assert!(estimate_text.contains("Kontoinhaber: GMED Testkonto"));
    assert!(estimate_text.contains("Bank: Testbank"));
    assert!(estimate_text.contains("SWIFT-Code: TESTDEFF"));
    assert!(estimate_text.contains("IBAN: DE00 0000 0000 0000 0000 00"));
    assert!(estimate_text.contains(
        "Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn zu überweisen an"
    ));
    assert!(estimate_text.contains("Ggf. fordern wir während der Durchführung des Auftrages"));
    assert!(estimate_text.contains(
        "Die in der Endabrechnung angegebenen, angefallenen Kosten für von uns erbrachte Leistungen und Auslagen sind nach Zugang der Rechnung binnen 14 Tagen"
    ));
    let payment_block = [
        "Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn zu überweisen an",
        "Kontoinhaber: GMED Testkonto",
        "Bank: Testbank",
        "SWIFT-Code: TESTDEFF",
        "IBAN: DE00 0000 0000 0000 0000 00",
        "Ggf. fordern wir während der Durchführung des Auftrages zu weiteren Vorauszahlungen auf",
        "Die in der Endabrechnung angegebenen, angefallenen Kosten",
    ];
    let mut previous_position = estimate_text
        .find("Gesamtsumme:")
        .expect("missing total row before payment block");
    for line in payment_block {
        let position = estimate_text
            .find(line)
            .unwrap_or_else(|| panic!("missing payment block line: {line}"));
        assert!(
            position >= previous_position,
            "payment block line is out of order: {line}"
        );
        previous_position = position;
    }
    assert!(estimate_text.contains("Berlin, den 16.07.2026"));
}

#[test]
fn order_cost_estimate_prints_the_quote_validity_and_client_note() {
    let context = GeneratedSingleOrderContext {
        has_flat_fee: false,
        language: "de".to_string(),
        auto_name: "Kostenvoranschlag".to_string(),
        title_override: None,
        patient_pid: "PT-KV-NOTE".to_string(),
        party: legal_test_party("Germany"),
        agency: AgencyContractSettings {
            bank_holder: Some("GMED Testkonto".to_string()),
            bank_name: Some("Testbank".to_string()),
            bank_swift: Some("TESTDEFF".to_string()),
            bank_iban: Some("DE00 0000 0000 0000 0000 00".to_string()),
            ..legal_test_agency()
        },
        order_number: "EA-2026-0031".to_string(),
        contract_number: Some("RV-2026-0031".to_string()),
        order_sequence: 1,
        order_date: NaiveDate::from_ymd_opt(2026, 12, 8),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 12, 1),
        specialties: None,
        examination_purpose: None,
        treatment_purpose: None,
        order_components: None,
        period_from: None,
        period_to: None,
        payer: None,
        quote_number: Some("KV-2026-0031".to_string()),
        line_items: vec![priced_line(
            "Beratungsleistungen",
            "1",
            "100,00 €",
            "119,00 €",
            "19",
        )],
        total_net: Some("100,00 €".to_string()),
        total_vat: Some("19,00 €".to_string()),
        total_gross: Some("119,00 €".to_string()),
        party_sign_place: None,
        party_sign_date: None,
        agency_sign_place: None,
        agency_sign_date: None,
        generated_at: Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };

    let plain =
        normalized_pdf_text(&build_order_cost_estimate_pdf(&context, "DOC-KV-NOTE").unwrap());
    assert!(!plain.contains("Gültig bis:"));
    assert!(!plain.contains("Vorbefunde"));

    let terms = super::CostEstimateQuoteTerms {
        valid_until: NaiveDate::from_ymd_opt(2027, 1, 15),
        client_note: Some(
            "Bitte bringen Sie Ihre Vorbefunde mit.\n\nDie Termine sind vorläufig.".to_string(),
        ),
    };
    let text = normalized_pdf_text(
        &super::build_order_cost_estimate_pdf_with_terms(&context, "DOC-KV-NOTE", None, &terms)
            .unwrap(),
    );
    assert!(text.contains("Gültig bis:"), "{text}");
    assert!(text.contains("15.01.2027"), "{text}");
    let total = text.find("Gesamtsumme:").unwrap();
    let note = text
        .find("Hinweise Bitte bringen Sie Ihre Vorbefunde mit.")
        .expect("note heading and first paragraph");
    let second = text
        .find("Die Termine sind vorläufig.")
        .expect("second note paragraph");
    let payment = text
        .find("Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn")
        .unwrap();
    assert!(total < note && note < second && second < payment, "{text}");
}

fn priced_line(
    description: &str,
    quantity: &str,
    unit_price: &str,
    line_total: &str,
    vat_rate: &str,
) -> GeneratedContractLineItem {
    GeneratedContractLineItem {
        description_items: None,
        localized_sections: Vec::new(),
        description: description.to_string(),
        quantity: quantity.to_string(),
        unit_price: unit_price.to_string(),
        line_gross: line_total.to_string(),
        vat_rate: Some(vat_rate.to_string()),
        is_cost_passthrough: false,
        notes: None,
        tax_profile_id: None,
        vat_category: None,
        exemption_reason: None,
    }
}

fn mixed_vat_order_lines() -> Vec<GeneratedContractLineItem> {
    vec![
        priced_line(
            "Organisation der Behandlung",
            "1",
            "550,00 €",
            "550,00 €",
            "0",
        ),
        priced_line("Airport transfer", "2", "180,00 €", "360,00 €", "19"),
        priced_line("Interpreter", "8", "95,00 €", "760,00 €", "19"),
        priced_line(
            super::ESTIMATED_OUTLAYS_DESCRIPTION,
            "1",
            "1.200,00 €",
            "1.200,00 €",
            "0",
        ),
    ]
}

const MIXED_VAT_NOTE: &str = "Alle angegebenen Preise zzgl. MwSt. nach dem für die jeweilige Leistung geltenden Steuersatz: 19 % – Airport transfer, Interpreter; 0 % – Organisation der Behandlung (Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG)";

#[test]
fn the_numbered_frames_record_their_person() {
    let frame = |role: &str| super::SignatureAnchor {
        role: role.to_string(),
        page: 0,
        x_mm: 0.0,
        y_mm: 0.0,
        width_mm: 1.0,
        height_mm: 1.0,
        email: None,
    };
    let generated = super::GeneratedPdf {
        bytes: Vec::new(),
        signature_anchors: vec![
            frame("guardian_1"),
            frame("agency"),
            frame("guardian_2"),
            frame("guardian_3"),
        ],
    };
    let mut bindings = None;
    super::record_person_signature_anchors(
        &mut bindings,
        generated,
        &[Some(" Anna@Example.org ".to_string()), None],
    );
    let bindings = bindings.unwrap();
    let anchors = bindings[super::SIGNATURE_ANCHORS_BINDING_KEY]
        .as_array()
        .unwrap();
    assert_eq!(anchors[0]["email"], "anna@example.org");
    assert!(
        anchors[1..]
            .iter()
            .all(|anchor| anchor.get("email").is_none())
    );

    let person = |role: &'static str, email: &str| super::LeadDisclosurePerson {
        role,
        email: Some(email.to_string()),
        ..Default::default()
    };
    let parents = super::LeadSelfDisclosure {
        acting_persons: vec![
            person("Elternteil", "anna@example.org"),
            person("Elternteil", "ben@example.org"),
        ],
        ..Default::default()
    };
    assert_eq!(
        parents.frame_emails(),
        [
            Some("anna@example.org".to_string()),
            Some("ben@example.org".to_string())
        ]
    );
    let betreut = super::LeadSelfDisclosure {
        acting_persons: vec![
            person("Bevollmächtigte/r Vertreter/in", "vera@example.org"),
            person("Rechtliche/r Betreuer/in", "ute@example.org"),
        ],
        ..Default::default()
    };
    assert_eq!(
        betreut.frame_emails(),
        [Some("ute@example.org".to_string())]
    );
}

#[test]
fn contract_vat_note_follows_the_rates_of_the_lines() {
    let taxed = [
        priced_line("Airport transfer", "2", "180,00 €", "360,00 €", "19"),
        priced_line("Interpreter", "8", "95,00 €", "760,00 €", "19.00"),
        GeneratedContractLineItem {
            vat_rate: None,
            ..priced_line("Beratung", "1", "100,00 €", "100,00 €", "19")
        },
    ];
    let taxed = taxed.iter().collect::<Vec<_>>();
    assert_eq!(
        super::contract_vat_note(&taxed),
        "Alle angegebenen Preise zzgl. MwSt. 19 %."
    );
    assert_eq!(super::mixed_contract_vat_note(&taxed), None);
    assert_eq!(super::contract_vat_total_label(&taxed), "MwSt. 19%");

    let lines = mixed_vat_order_lines();
    let all = lines.iter().collect::<Vec<_>>();
    assert_eq!(
        super::contract_vat_note(&all),
        format!(
            "{MIXED_VAT_NOTE}; 0 % – Voraussichtliche Auslagen (Durchlaufender Posten gemäß § 10 Abs. 1 Satz 5 UStG)."
        )
    );
    assert_eq!(super::contract_vat_total_label(&all), "MwSt. 19%");
    assert_eq!(
        super::contract_vat_note(&all[..3]),
        format!("{MIXED_VAT_NOTE}.")
    );

    let clinic_invoice = GeneratedContractLineItem {
        is_cost_passthrough: true,
        ..priced_line("Klinikrechnung", "1", "800,00 €", "800,00 €", "0")
    };
    let note = super::contract_vat_note(&[&lines[1], &clinic_invoice]);
    assert_eq!(
        note,
        "Alle angegebenen Preise zzgl. MwSt. nach dem für die jeweilige Leistung geltenden Steuersatz: 19 % – Airport transfer; 0 % – Klinikrechnung (Durchlaufender Posten gemäß § 10 Abs. 1 Satz 5 UStG)."
    );

    let reduced = priced_line("Fachliteratur", "1", "20,00 €", "20,00 €", "7");
    let two_rates = [&reduced, &lines[1]];
    assert_eq!(
        super::contract_vat_note(&two_rates),
        "Alle angegebenen Preise zzgl. MwSt. nach dem für die jeweilige Leistung geltenden Steuersatz: 19 % – Airport transfer; 7 % – Fachliteratur."
    );
    assert_eq!(super::contract_vat_total_label(&two_rates), "MwSt.");
}

#[test]
fn estimate_totals_print_a_vat_row_per_taxed_rate() {
    let lines = [
        priced_line("Airport transfer", "2", "180,00 €", "360,00 €", "19"),
        priced_line("Interpreter", "8", "95,00 €", "760,00 €", "19.00"),
        priced_line("Fachliteratur", "1", "20,00 €", "20,00 €", "7"),
        priced_line("Fachbuch", "1", "33,33 €", "33.33", "7"),
        priced_line(
            "Organisation der Behandlung",
            "1",
            "550,00 €",
            "550,00 €",
            "0",
        ),
    ];
    let all = lines.iter().collect::<Vec<_>>();
    assert_eq!(
        super::contract_vat_total_rows(&all, Some("216,53 €")),
        vec![
            ("MwSt. 19%".to_string(), "212,80 €".to_string()),
            ("MwSt. 7%".to_string(), "3,73 €".to_string()),
        ]
    );
    assert_eq!(
        super::contract_vat_total_rows(&all, Some("216,54 €")),
        vec![("MwSt.".to_string(), "216,54 €".to_string())]
    );
    assert_eq!(
        super::contract_vat_total_rows(&all[..2], Some("212,80 €")),
        vec![("MwSt. 19%".to_string(), "212,80 €".to_string())]
    );
    assert!(super::contract_vat_total_rows(&all, None).is_empty());
}

#[test]
fn mixed_documents_print_the_zero_rate_and_each_profile_reason() {
    let taxed = priced_line("Airport transfer", "2", "180,00 €", "360,00 €", "19");
    let outlays = GeneratedContractLineItem {
        is_cost_passthrough: true,
        ..priced_line("Klinikrechnung", "1", "800,00 €", "800,00 €", "0")
    };
    assert_eq!(
        super::contract_zero_vat_total(&[&taxed, &outlays]),
        Some(("MwSt. 0%".to_string(), "0,00 €"))
    );
    assert_eq!(super::contract_zero_vat_total(&[&taxed]), None);
    let placeholder = GeneratedContractLineItem {
        is_cost_passthrough: true,
        ..priced_line(
            "Voraussichtliche Auslagen",
            "1",
            "1.000,00 €",
            "1.000,00 €",
            "0",
        )
    };
    assert_eq!(
        super::contract_zero_vat_total(&[&taxed, &placeholder]),
        None
    );

    let exempt = GeneratedContractLineItem {
        exemption_reason: Some("Steuerfreie Leistung".to_string()),
        ..priced_line("Sonderleistung", "1", "50,00 €", "50,00 €", "0")
    };
    let medical = priced_line(
        "Organisation der Behandlung",
        "1",
        "550,00 €",
        "550,00 €",
        "0",
    );
    assert_eq!(
        super::contract_vat_note(&[&taxed, &exempt, &medical, &outlays]),
        "Alle angegebenen Preise zzgl. MwSt. nach dem für die jeweilige Leistung geltenden Steuersatz: 19 % – Airport transfer; 0 % – Sonderleistung (Steuerfreie Leistung); 0 % – Organisation der Behandlung (Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG); 0 % – Klinikrechnung (Durchlaufender Posten gemäß § 10 Abs. 1 Satz 5 UStG)."
    );
}

#[test]
fn quote_lines_print_their_net_amount_like_manual_lines() {
    let quote = super::parse_quote_line_items(&json!([
        {"description": "Interpreter", "quantity": "4", "unit_price": "95",
         "vat_rate": "19", "line_net": "380", "line_vat": "72.2", "line_gross": "452.2"},
        {"description": "Alter Stand", "quantity": "1", "unit_price": "100",
         "vat_rate": "0", "line_gross": "100.00"}
    ]));
    assert_eq!(quote[0].line_gross, "380");
    assert_eq!(quote[0].quantity, "4");
    let half = super::parse_quote_line_items(&json!([
        {"description": "Koordination", "quantity": "1.5000", "unit_price": "100",
         "vat_rate": "19", "line_net": "150"}
    ]));
    assert_eq!(half[0].quantity, "1,5");
    assert_eq!(super::quantity_text_de("2,5"), "2,5");
    assert_eq!(super::quantity_text_de("ca. 3"), "ca. 3");
    assert_eq!(super::quantity_text_de(""), "");
    assert_eq!(quote[1].line_gross, "100.00");
    let catalog = vec![("interpreter".to_string(), "interpreter_hours".to_string())];
    let rows = super::payer_estimate_rows(&quote[..1], &catalog);
    assert_eq!(
        rows,
        vec![(
            "Dolmetscher- und Übersetzungsleistungen",
            rust_decimal::Decimal::new(380, 0)
        )]
    );
}

#[test]
fn a_payers_invoice_line_names_the_type_of_service_only() {
    let catalog = vec![(
        "dolmetscherbetreuung".to_string(),
        "interpreter_hours".to_string(),
    )];
    let label = |description, passthrough, rate: i64| {
        gmed_doc_pdfs::documents::payer_pdfs::payer_invoice_line_label(
            description,
            passthrough,
            rust_decimal::Decimal::new(rate, 0),
            &catalog,
        )
    };
    assert_eq!(
        label(" Dolmetscherbetreuung ", false, 19),
        "Dolmetscher- und Übersetzungsleistungen"
    );
    assert_eq!(
        label("MRT Kniegelenk, Tumorverdacht", false, 0),
        "Medizinische Leistungen"
    );
    assert_eq!(
        label("MRT Kniegelenk, Tumorverdacht", false, 19),
        "Leistungen der Agentur"
    );
    assert_eq!(label("Klinik Nordstern Onkologie", true, 0), "Auslagen");
    assert_eq!(
        label("Anzahlung gemäß Angebot KV-1 – Anteil 19 % USt.", false, 19),
        "Anzahlung gemäß Angebot KV-1 – Anteil 19 % USt."
    );
}

#[test]
fn quote_and_binding_lines_keep_the_pass_through_flag() {
    let quote = super::parse_quote_line_items(&json!([
        {"description": "Organisation der Behandlung", "quantity": "1", "unit_price": "550.00",
         "vat_rate": "0.00", "is_cost_passthrough": false, "line_gross": "550.00"},
        {"description": "Klinikrechnung", "quantity": "1", "unit_price": "800.00",
         "vat_rate": "0.00", "is_cost_passthrough": true, "line_gross": "800.00"},
        {"description": "Interpreter", "quantity": "8", "unit_price": "95.00",
         "vat_rate": "19.00", "is_cost_passthrough": false, "line_gross": "904.40"}
    ]));
    assert_eq!(
        quote
            .iter()
            .map(super::ContractLineVat::of)
            .collect::<Vec<_>>(),
        vec![
            super::ContractLineVat::Exempt,
            super::ContractLineVat::Passthrough,
            super::ContractLineVat::Taxed(rust_decimal::Decimal::new(19, 0)),
        ]
    );

    let lines: Vec<ServiceLineInput> = serde_json::from_value(json!([
        {"description": "Klinikrechnung", "vat_rate": "0", "is_cost_passthrough": true},
        {"description": "Organisation der Behandlung", "vat_rate": "0"}
    ]))
    .unwrap();
    let items = super::service_lines_to_items(&lines);
    assert!(items[0].is_cost_passthrough);
    assert!(!items[1].is_cost_passthrough);
}

#[test]
fn order_documents_state_the_vat_of_mixed_rate_services() {
    let lines = mixed_vat_order_lines();
    let mut context = GeneratedSingleOrderContext {
        has_flat_fee: true,
        language: "de".to_string(),
        auto_name: "Einzelauftrag".to_string(),
        title_override: None,
        patient_pid: "PT-VAT-1".to_string(),
        party: legal_test_party("Germany"),
        agency: legal_test_agency(),
        order_number: "EA-2026-0005".to_string(),
        contract_number: Some("RV-2026-0002".to_string()),
        order_sequence: 1,
        order_date: NaiveDate::from_ymd_opt(2026, 9, 28),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 9, 28),
        specialties: None,
        examination_purpose: None,
        treatment_purpose: None,
        order_components: None,
        period_from: None,
        period_to: None,
        payer: None,
        quote_number: Some("KV-2026-0010".to_string()),
        line_items: lines[..3].to_vec(),
        total_net: Some("1.670,00 €".to_string()),
        total_vat: Some("212,80 €".to_string()),
        total_gross: Some("1.882,80 €".to_string()),
        party_sign_place: None,
        party_sign_date: None,
        agency_sign_place: None,
        agency_sign_date: None,
        generated_at: Utc.with_ymd_and_hms(2026, 9, 28, 10, 0, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };

    let order_text = assert_legal_pdf_chrome(
        &build_single_order_pdf(&context, "DOC-VAT-ORDER").unwrap(),
        "EA-2026-0005",
    );
    assert!(order_text.contains(&format!(
        "*{MIXED_VAT_NOTE}. Der konkrete Aufwand wird im Kostenvoranschlag"
    )));
    assert!(!order_text.contains("zzgl. MwSt. 19 %"));
    assert!(order_text.contains("Die Pauschale"));

    context.has_flat_fee = false;
    let order_text =
        normalized_pdf_text(&build_single_order_pdf(&context, "DOC-VAT-ORDER").unwrap());
    assert!(!order_text.contains("Pauschale"));
    assert!(order_text.contains("2. Die Parteien"));
    assert!(order_text.contains("3. Im Übrigen"));
    context.has_flat_fee = true;

    context.line_items = lines.clone();
    context.total_net = Some("2.870,00 €".to_string());
    context.total_gross = Some("3.082,80 €".to_string());
    let estimate_text = assert_legal_pdf_chrome(
        &build_order_cost_estimate_pdf(&context, "DOC-VAT-QUOTE").unwrap(),
        "KV-2026-0010",
    );
    assert!(estimate_text.contains("Nettowert: 1.670,00 €"));
    assert!(estimate_text.contains("MwSt. 19%: 212,80 €"));
    assert!(estimate_text.contains("Voraussichtliche Auslagen: 1.200,00 €"));
    assert!(estimate_text.contains("Gesamtsumme: 3.082,80 €"));
    assert!(estimate_text.contains(&format!("{MIXED_VAT_NOTE}.")));
    assert_eq!(
        estimate_text
            .matches(super::ESTIMATED_OUTLAYS_DESCRIPTION)
            .count(),
        1
    );
    let gross_position = estimate_text.find("Gesamtsumme:").unwrap();
    let note_position = estimate_text.find(MIXED_VAT_NOTE).unwrap();
    assert!(gross_position < note_position);

    let coverage = super::GeneratedCostCoverageContext {
        language: "de".to_string(),
        auto_name: "Kostenübernahmeerklärung".to_string(),
        title_override: None,
        patient: legal_test_party("Germany"),
        payer: DocPartyBlock {
            name: "Justus Geldgeber".to_string(),
            ..Default::default()
        },
        agency: legal_test_agency(),
        order_number: "EA-2026-0005".to_string(),
        order_sequence: 1,
        order_date: NaiveDate::from_ymd_opt(2026, 9, 28),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 9, 28),
        quote_number: Some("KV-2026-0010".to_string()),
        line_items: lines,
        service_catalog: vec![("interpreter".to_string(), "interpreter_hours".to_string())],
        total_net: Some("2.870,00 €".to_string()),
        total_vat: Some("212,80 €".to_string()),
        total_gross: Some("3.082,80 €".to_string()),
        payer_sign_place: None,
        payer_sign_date: None,
        agency_sign_place: None,
        agency_sign_date: None,
        generated_at: Utc.with_ymd_and_hms(2026, 9, 28, 10, 0, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };
    let coverage_text = normalized_pdf_text(
        &super::build_cost_coverage_pdf(&coverage, "DOC-VAT-COVERAGE").unwrap(),
    );
    assert!(
        coverage_text.contains(&format!("*{}", super::PAYER_MIXED_VAT_SENTENCE)),
        "{coverage_text}"
    );
    assert!(!coverage_text.contains("zzgl. MwSt. 19 %"));
    assert!(coverage_text.contains("MwSt. 19%: 212,80 €"));
    for expected in [
        "LEISTUNGSART",
        "Leistungen der Agentur",
        "360,00 €",
        "Medizinische Leistungen",
        "550,00 €",
        "Dolmetscher- und Übersetzungsleistungen",
        "760,00 €",
        "Voraussichtliche Auslagen (Durchlaufender Posten)",
        "1.200,00 €",
        "Gesamtsumme",
        "3.082,80 €",
    ] {
        assert!(
            coverage_text.contains(expected),
            "{expected}: {coverage_text}"
        );
    }
    let vat_rows = coverage_text.matches("212,80 €").count();
    assert!(vat_rows >= 2, "{vat_rows}: {coverage_text}");
    let table_vat = coverage_text.find("212,80 €").unwrap();
    let table_gross = coverage_text.find("3.082,80 €").unwrap();
    assert!(table_vat < table_gross, "{coverage_text}");
    for word in [
        "Organisation der Behandlung",
        "Airport transfer",
        "Heilbehandlung",
        "Aufwand",
        "Honorar",
    ] {
        assert!(!coverage_text.contains(word), "{word}: {coverage_text}");
    }
    assert!(
        coverage_text.contains(
            "Anlage 1: Kostenvoranschlag zum 1. Einzelauftrag Nr. KV-2026-0010 (Ausfertigung für die zahlende Person, nach Leistungsarten zusammengefasst);"
        ),
        "{coverage_text}"
    );
    assert!(!coverage_text.contains("Anlage 3"), "{coverage_text}");
    assert!(
        !coverage_text.contains("Kostenschätzung für medizinische Untersuchungen"),
        "{coverage_text}"
    );
    assert!(
        coverage_text.contains("Kostenübernehmer: Justus Geldgeber"),
        "{coverage_text}"
    );
    assert!(!coverage_text.contains("Kostenträger/"), "{coverage_text}");
    let coverage_pdf = super::build_cost_coverage_pdf(&coverage, "DOC-VAT-COVERAGE").unwrap();
    let roles = coverage_pdf
        .signature_anchors
        .iter()
        .map(|anchor| anchor.role.as_str())
        .collect::<Vec<_>>();
    assert_eq!(roles, ["payer", "agency"]);
    assert_signature_frames_detected(&coverage_pdf);

    let blank = super::GeneratedCostCoverageContext {
        payer: DocPartyBlock::default(),
        ..coverage
    };
    let blank_pdf = super::build_cost_coverage_pdf(&blank, "DOC-VAT-COVERAGE").unwrap();
    let blank_text = normalized_pdf_text(&blank_pdf.bytes);
    assert!(
        blank_text.contains("zwischen Name / Firma: ____"),
        "{blank_text}"
    );
    assert!(blank_text.contains("Anschrift: ____"), "{blank_text}");
    assert_signature_frames_detected(&blank_pdf);

    let single_rate = super::GeneratedCostCoverageContext {
        line_items: vec![{
            let mut line = priced_line(
                "Begleitung zur Herzkatheteruntersuchung",
                "1",
                "300,00 €",
                "300,00 €",
                "19",
            );
            line.notes = Some("Termin bei Dr. Beispiel".to_string());
            line
        }],
        ..blank
    };
    let single_text = normalized_pdf_text(
        &super::build_cost_coverage_pdf(&single_rate, "DOC-VAT-COVERAGE").unwrap(),
    );
    assert!(
        single_text.contains("*Alle angegebenen Preise zzgl. MwSt. 19 %."),
        "{single_text}"
    );
    assert!(single_text.contains("300,00 €"), "{single_text}");
    for word in ["Herzkatheter", "Dr. Beispiel"] {
        assert!(!single_text.contains(word), "{word}: {single_text}");
    }
}

#[test]
fn cost_estimate_pdf_uses_its_own_document_number_and_shared_legal_chrome() {
    let context = GeneratedCostEstimateContext {
        language: "de".to_string(),
        auto_name: "Kostenschätzung".to_string(),
        title_override: None,
        patient: legal_test_party("Germany"),
        patient_pid: "PT-LEGAL-3".to_string(),
        order_number: Some("A-2026-0099".to_string()),
        estimate_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        line_items: vec![GeneratedContractLineItem {
            description_items: None,
            localized_sections: vec![(
                "Kardiologische Untersuchung".to_string(),
                "Klinische Untersuchung".to_string(),
            )],
            description: String::new(),
            quantity: "1".to_string(),
            unit_price: "100,00 - 1000,00 €".to_string(),
            line_gross: "100,00 - 1000,00 €".to_string(),
            vat_rate: None,
            is_cost_passthrough: false,
            notes: None,
            tax_profile_id: None,
            vat_category: None,
            exemption_reason: None,
        }],
        total_range: Some("100,00 - 1000,00 €".to_string()),
        agency: legal_test_agency(),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 16, 10, 30, 0).unwrap(),
        contracting: Default::default(),
    };

    let bytes = build_cost_estimate_pdf(&context, "VKS-20260716-ABCDEF123456").unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "VKS-20260716-ABCDEF123456");
    assert!(text.contains("Unverbindliche voraussichtliche Kostenschätzung"));
    assert!(text.contains("Dokument-Nr.: VKS-20260716-ABCDEF123456"));
    assert!(text.contains("Datum: 16.07.2026"));
    assert!(text.contains("Patient: Frau Anna Beispiel"));
    assert!(text.contains("Geburtsdatum: 12.04.1988"));
    assert!(text.contains("Einzelauftrag Nr.: A-2026-0099"));
    assert!(text.contains("Patienten und der jeweiligen Einrichtung."));
    assert!(!text.contains("GOÄ/DRG"));
    assert!(text.contains("Kardiologische Untersuchung"));
    assert!(text.contains("100,00 - 1000,00 €"));

    let child = super::GeneratedCostEstimateContext {
        contracting: parents_as_party(),
        ..context
    };
    let bytes = build_cost_estimate_pdf(&child, "VKS-20261030-PARENTS0001").unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "VKS-20261030-PARENTS0001");
    assert!(
        text.contains(
            "zwischen der jeweiligen Einrichtung und den Auftraggebern (Erika Muster und Max Muster, gesetzliche Vertreter von Anna Beispiel)."
        ),
        "{text}"
    );
    assert!(!text.contains("zwischen dem Patienten"), "{text}");
    let ward = super::GeneratedCostEstimateContext {
        contracting: ward_of(super::CourtGuardian::Betreuer, "Ute Betreuerin"),
        ..child
    };
    let bytes = build_cost_estimate_pdf(&ward, "VKS-20261030-WARD0001").unwrap();
    let text = assert_legal_pdf_chrome(&bytes, "VKS-20261030-WARD0001");
    assert!(
        text.contains(
            "zwischen der jeweiligen Einrichtung und Frau Anna Beispiel, gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in Ute Betreuerin."
        ),
        "{text}"
    );
}

#[test]
fn cost_estimate_pdf_preserves_cyrillic_text() {
    let context = GeneratedCostEstimateContext {
        language: "de-ru".to_string(),
        auto_name: "Kostenschätzung".to_string(),
        title_override: None,
        patient: legal_test_party("Germany"),
        patient_pid: "PT-LEGAL-CYRILLIC".to_string(),
        order_number: Some("A-2026-0100".to_string()),
        estimate_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        line_items: vec![GeneratedContractLineItem {
            description_items: None,
            localized_sections: vec![
                (
                    "Kardiologische Untersuchung".to_string(),
                    "Klinische Untersuchung".to_string(),
                ),
                (
                    "Кардиологическое обследование".to_string(),
                    "Клиническое обследование".to_string(),
                ),
            ],
            description: String::new(),
            quantity: "1".to_string(),
            unit_price: "100,00 - 1000,00 €".to_string(),
            line_gross: "100,00 - 1000,00 €".to_string(),
            vat_rate: None,
            is_cost_passthrough: false,
            notes: None,
            tax_profile_id: None,
            vat_category: None,
            exemption_reason: None,
        }],
        total_range: Some("100,00 - 1000,00 €".to_string()),
        agency: legal_test_agency(),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 16, 10, 30, 0).unwrap(),
        contracting: Default::default(),
    };

    let bytes = build_cost_estimate_pdf(&context, "DOC-COST-CYRILLIC").unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();

    assert!(text.contains("Кардиологическое обследование"));
    let german_heading = text.find("Kardiologische Untersuchung").unwrap();
    let german_body = text.find("Klinische Untersuchung").unwrap();
    let russian_heading = text.find("Кардиологическое обследование").unwrap();
    let russian_body = text.find("Клиническое обследование").unwrap();
    assert!(german_heading < german_body);
    assert!(german_body < russian_heading);
    assert!(russian_heading < russian_body);
    assert!(!text.contains("????????"));
}

#[test]
fn business_dates_follow_the_german_calendar_day() {
    let created = Utc.with_ymd_and_hms(2026, 10, 24, 22, 6, 0).unwrap();
    assert_eq!(
        super::berlin_business_date(None, Some(created)),
        NaiveDate::from_ymd_opt(2026, 10, 25)
    );
    let signed = Utc.with_ymd_and_hms(2026, 10, 20, 10, 0, 0).unwrap();
    assert_eq!(
        super::berlin_business_date(Some(signed), Some(created)),
        NaiveDate::from_ymd_opt(2026, 10, 20)
    );
    assert_eq!(super::berlin_business_date(None, None), None);
    assert_eq!(
        crate::app_time::date_of(created),
        NaiveDate::from_ymd_opt(2026, 10, 25).unwrap()
    );
}

#[test]
fn framework_contract_additional_costs_clause_needs_no_threshold() {
    let with = super::framework_contract_additional_costs_clause(Some("500"));
    assert!(
        with.contains("und 500,00 € der Gesamtsumme übersteigen,"),
        "{with}"
    );
    let grouped = super::framework_contract_additional_costs_clause(Some("1.500,00 €"));
    assert!(
        grouped.contains("und 1.500,00 € der Gesamtsumme"),
        "{grouped}"
    );
    for empty in [None, Some(""), Some("   "), Some("abc"), Some("-500")] {
        let without = super::framework_contract_additional_costs_clause(empty);
        assert!(!without.contains("der Gesamtsumme"), "{without}");
        assert!(!without.contains("____"), "{without}");
        assert!(
            without.starts_with(
                "Zusätzliche Kosten, die im Kostenvoranschlag nicht aufgeführt waren, bedürfen der schriftlichen Zustimmung"
            ),
            "{without}"
        );
    }
}

#[test]
fn the_payers_estimate_copy_has_its_own_number_in_the_quotes_series() {
    assert_eq!(
        super::payer_cost_estimate_number(Some("KV-20261024-0002-V01")).as_deref(),
        Some("KV-20261024-0002-Z")
    );
    assert_eq!(
        super::payer_cost_estimate_number(Some(" KV-2026-0042 ")).as_deref(),
        Some("KV-2026-0042-Z")
    );
    assert_eq!(super::payer_cost_estimate_number(Some("  ")), None);
    assert_eq!(super::payer_cost_estimate_number(None), None);
}

#[test]
fn the_gwg_sheet_prints_the_assessment_outcome_when_nothing_is_pending() {
    use crate::services::pep_review::{PepReview, PersonAnswers};
    let complete = super::GwgIdentificationSheet {
        risk_level: Some(1),
        review_date: NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
        ..Default::default()
    };
    assert_eq!(
        complete.gmed_review_line(),
        "Risikostufe 1 – keine erhöhten Risiken (Risikobewertung, Stand 25.10.2026)"
    );
    let open = super::GwgIdentificationSheet {
        risk_level: None,
        ..complete.clone()
    };
    assert_eq!(open.gmed_review_line(), "noch nicht geprüft");
    let pending = super::GwgIdentificationSheet {
        review_open: true,
        ..complete.clone()
    };
    assert_eq!(pending.gmed_review_line(), "noch nicht geprüft");
    let claimed = super::GwgIdentificationSheet {
        person_answers: PersonAnswers {
            pep_related: Some(true),
            ..Default::default()
        },
        ..complete.clone()
    };
    assert_eq!(claimed.gmed_review_line(), "noch nicht geprüft");
    let high_risk_country = super::GwgIdentificationSheet {
        high_risk_third_country: true,
        ..complete.clone()
    };
    assert_eq!(high_risk_country.gmed_review_line(), "noch nicht geprüft");
    let reviewed = super::GwgIdentificationSheet {
        pep_review: PepReview {
            checked: true,
            is_pep: false,
            checked_on: NaiveDate::from_ymd_opt(2026, 10, 23),
            checked_by: Some("Anna Prüferin".to_string()),
        },
        ..complete
    };
    assert_eq!(
        reviewed.gmed_review_line(),
        "PEP-Status geprüft am 23.10.2026 von Anna Prüferin – Ergebnis: keine PeP"
    );
}

#[test]
fn legal_document_reference_hides_technical_version_suffix() {
    assert_eq!(
        legal_document_reference(Some(" FC-20260714-0010-V18 "), "DOC-FALLBACK"),
        "FC-20260714-0010"
    );
    assert_eq!(
        legal_document_reference(Some("KV-20260721-0019-V01"), "DOC-FALLBACK"),
        "KV-20260721-0019"
    );
    assert_eq!(
        legal_document_reference(Some("KV-20260721-0019-VX"), "DOC-FALLBACK"),
        "KV-20260721-0019-VX"
    );
    assert_eq!(
        legal_document_reference(Some("  "), "DOC-FALLBACK"),
        "DOC-FALLBACK"
    );
}

#[test]
fn cost_estimate_pdf_continues_long_rows_and_sets_the_notice_apart() {
    let long_item = |marker: &str| GeneratedContractLineItem {
        description_items: None,
        localized_sections: vec![(
            format!("{marker}ANFANG Untersuchung und Beratung"),
            format!("{}{marker}ENDE", "Untersuchung ".repeat(110)),
        )],
        description: String::new(),
        quantity: "1".to_string(),
        unit_price: "100,00 - 1000,00 €".to_string(),
        line_gross: "100,00 - 1000,00 €".to_string(),
        vat_rate: None,
        is_cost_passthrough: false,
        notes: None,
        tax_profile_id: None,
        vat_category: None,
        exemption_reason: None,
    };
    let context = GeneratedCostEstimateContext {
        language: "de".to_string(),
        auto_name: "Kostenschätzung".to_string(),
        title_override: None,
        patient: legal_test_party("Germany"),
        patient_pid: "PT-LEGAL-5".to_string(),
        order_number: Some("A-2026-0101".to_string()),
        estimate_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        line_items: vec![long_item("EINS"), long_item("ZWEI")],
        total_range: Some("200,00 - 2000,00 €".to_string()),
        agency: legal_test_agency(),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 16, 10, 30, 0).unwrap(),
        contracting: Default::default(),
    };

    let bytes = build_cost_estimate_pdf(&context, "VKS-20260716-LONGROWS0001").unwrap();
    write_pdf_review_sample("long-rows.pdf", &bytes);
    let text = assert_legal_pdf_chrome(&bytes, "VKS-20260716-LONGROWS0001");
    let pages = normalized_pdf_pages(&bytes);

    assert!(pages[0].contains("EINSENDE"));
    assert!(pages[0].contains("ZWEIANFANG"));
    assert!(!pages[0].contains("ZWEIENDE"));
    assert!(pages[1].contains("ZWEIENDE"));
    assert_eq!(text.matches("100,00 - 1000,00 €").count(), 2);

    assert_eq!(text.matches("Rechtliche Hinweise").count(), 1);
    assert!(!text.contains("Rechtliche Hinweise:"));
    assert!(text.contains("ohne dass das Dokument geändert wurde."));
}

#[test]
fn cost_estimate_price_preserves_operator_ranges() {
    assert_eq!(
        cost_estimate_price_text("100,00 - 1000,00 €"),
        "100,00 - 1000,00 €"
    );
    assert_eq!(cost_estimate_price_text("1428.00"), "1.428,00 €");
}

fn agency_interpreter_bindings() -> DocumentBindingOverrides {
    DocumentBindingOverrides {
        estimate_total: Some("339,15 €".to_string()),
        service_lines: vec![ServiceLineInput {
            unit_price: None,
            unit: None,
            discount_percent: None,
            description: "Interpreter support".to_string(),
            description_items: None,
            fee: Some("285,00 EUR / Std.".to_string()),
            quantity: Some("1".to_string()),
            line_total: Some("285,00 €".to_string()),
            vat_rate: Some("19".to_string()),
            is_cost_passthrough: None,
            tax_profile_id: None,
            note: None,
        }],
        ..Default::default()
    }
}

#[test]
fn cost_estimate_without_work_types_never_lists_agency_services() {
    for selection in [
        None,
        Some(GeneratedCostEstimateCatalogSelection {
            work_type_ids: Vec::new(),
            line_items: Vec::new(),
            total_range: "0,00 - 0,00 €".to_string(),
        }),
    ] {
        let Err(message) =
            resolve_cost_estimate_lines(selection, true, &agency_interpreter_bindings())
        else {
            panic!("a lead or order preparation VKS must require medical work types");
        };
        assert_eq!(message, COST_ESTIMATE_WORK_TYPES_REQUIRED);
    }
    let Err(message) =
        resolve_cost_estimate_lines(None, false, &DocumentBindingOverrides::default())
    else {
        panic!("a VKS without medical lines must not be generated");
    };
    assert_eq!(message, COST_ESTIMATE_MEDICAL_LINES_REQUIRED);
}

#[test]
fn cost_estimate_with_work_types_lists_only_the_medical_ranges() {
    let work_type_id = Uuid::new_v4();
    let selection = GeneratedCostEstimateCatalogSelection {
        work_type_ids: vec![work_type_id],
        line_items: vec![GeneratedContractLineItem {
            description_items: None,
            localized_sections: vec![("Gastroskopie".to_string(), String::new())],
            description: String::new(),
            quantity: "2".to_string(),
            unit_price: "800,00 - 1.200,00 €".to_string(),
            line_gross: "800,00 - 1.200,00 €".to_string(),
            vat_rate: None,
            is_cost_passthrough: false,
            notes: None,
            tax_profile_id: None,
            vat_category: None,
            exemption_reason: None,
        }],
        total_range: "800,00 - 1.200,00 €".to_string(),
    };
    let CostEstimateLines {
        line_items: items,
        total_range: total,
        work_type_ids: ids,
    } = resolve_cost_estimate_lines(Some(selection), true, &agency_interpreter_bindings()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].localized_sections[0].0, "Gastroskopie");
    assert!(
        items
            .iter()
            .all(|item| item.description != "Interpreter support")
    );
    assert_eq!(items[0].line_gross, "800,00 - 1.200,00 €");
    assert_eq!(total.as_deref(), Some("800,00 - 1.200,00 €"));
    assert_eq!(ids, vec![work_type_id]);
}

#[test]
fn cost_estimate_keeps_medical_lines_entered_in_the_document_generator() {
    let bindings = DocumentBindingOverrides {
        estimate_total: Some("1.000,00 - 1.500,00 €".to_string()),
        service_lines: vec![ServiceLineInput {
            unit_price: None,
            unit: None,
            discount_percent: None,
            description: "Kardiologische Untersuchung".to_string(),
            description_items: None,
            fee: None,
            quantity: None,
            line_total: Some("1.000,00 - 1.500,00 €".to_string()),
            vat_rate: None,
            is_cost_passthrough: None,
            tax_profile_id: None,
            note: None,
        }],
        ..Default::default()
    };
    let CostEstimateLines {
        line_items: items,
        total_range: total,
        work_type_ids: ids,
    } = resolve_cost_estimate_lines(None, false, &bindings).unwrap();
    assert_eq!(items[0].description, "Kardiologische Untersuchung");
    assert_eq!(items[0].line_gross, "1.000,00 - 1.500,00 €");
    assert_eq!(total.as_deref(), Some("1.000,00 - 1.500,00 €"));
    assert!(ids.is_empty());
}

#[test]
fn cost_estimate_catalog_description_is_always_german_first() {
    let descriptions = vec![
        ("de".to_string(), "Klinische Untersuchung".to_string()),
        ("ru".to_string(), "Клиническое обследование".to_string()),
    ];

    assert_eq!(
        localized_estimate_work_type_sections(
            Some("ru"),
            "Kardiologische Untersuchung",
            "Кардиологическое обследование",
            "Cardiology examination",
            "Examen cardiológico",
            &descriptions,
        ),
        vec![
            (
                "Kardiologische Untersuchung".to_string(),
                "Klinische Untersuchung".to_string(),
            ),
            (
                "Кардиологическое обследование".to_string(),
                "Клиническое обследование".to_string(),
            ),
        ]
    );
    assert_eq!(
        localized_estimate_work_type_sections(
            None,
            "Kardiologische Untersuchung",
            "Кардиологическое обследование",
            "Cardiology examination",
            "Examen cardiológico",
            &descriptions,
        ),
        vec![(
            "Kardiologische Untersuchung".to_string(),
            "Klinische Untersuchung".to_string(),
        )]
    );
}

#[test]
fn cost_estimate_catalog_description_includes_all_selected_language_paragraphs() {
    let descriptions = vec![
        ("de-DE".to_string(), "Erster Abschnitt".to_string()),
        ("de".to_string(), "Zweiter Abschnitt".to_string()),
        ("es".to_string(), "Primera sección".to_string()),
        ("es-ES".to_string(), "Segunda sección".to_string()),
        ("en".to_string(), "English section".to_string()),
    ];

    assert_eq!(
        localized_estimate_work_type_sections(
            Some("es"),
            "Untersuchung",
            "Обследование",
            "Examination",
            "Examen",
            &descriptions,
        ),
        vec![
            (
                "Untersuchung".to_string(),
                "Erster Abschnitt Zweiter Abschnitt".to_string(),
            ),
            (
                "Examen".to_string(),
                "Primera sección Segunda sección".to_string(),
            ),
        ]
    );
}

#[test]
fn cost_coverage_price_preserves_rate_units() {
    assert_eq!(
        cost_coverage_money_cell("100,00 EUR/1 Stunde").as_deref(),
        Some("100,00 EUR/1 Stunde")
    );
    assert_eq!(
        cost_coverage_money_cell("999.00").as_deref(),
        Some("999,00 €")
    );
    assert_eq!(
        cost_coverage_money_cell("2735.81").as_deref(),
        Some("2.735,81 €")
    );
    assert_eq!(
        cost_coverage_money_cell("2.735,81 EUR").as_deref(),
        Some("2.735,81 €")
    );
    assert_eq!(super::fmt_money_de("1428.00"), "1.428,00 €");
}

#[test]
fn manual_line_totals_multiply_unit_price_by_quantity() {
    let totals = compute_line_item_totals(&[GeneratedContractLineItem {
        description_items: None,
        localized_sections: Vec::new(),
        description: "Dolmetscher".to_string(),
        quantity: "4".to_string(),
        unit_price: "100,00 EUR/1 Stunde".to_string(),
        line_gross: String::new(),
        vat_rate: None,
        is_cost_passthrough: false,
        notes: None,
        tax_profile_id: None,
        vat_category: None,
        exemption_reason: None,
    }])
    .unwrap();

    assert_eq!(totals.0, "400,00 €");
    assert_eq!(totals.1, "76,00 €");
    assert_eq!(totals.2, "476,00 €");
}

#[test]
fn manual_line_totals_round_vat_midpoints_like_the_quote() {
    let totals = compute_line_item_totals(&[GeneratedContractLineItem {
        description_items: None,
        localized_sections: Vec::new(),
        description: "Dolmetscher".to_string(),
        quantity: "2,5".to_string(),
        unit_price: "95,00 EUR/1 Stunde".to_string(),
        line_gross: String::new(),
        vat_rate: Some("19".to_string()),
        is_cost_passthrough: false,
        notes: None,
        tax_profile_id: None,
        vat_category: None,
        exemption_reason: None,
    }])
    .unwrap();

    assert_eq!(totals.0, "237,50 €");
    assert_eq!(totals.1, "45,13 €");
    assert_eq!(totals.2, "282,63 €");
}

#[test]
fn generated_binding_snapshot_omits_unsubmitted_null_and_empty_fields() {
    let snapshot = generated_binding_snapshot(&DocumentBindingOverrides {
        party_sign_place: Some("Paris".to_string()),
        service_lines: vec![ServiceLineInput {
            unit_price: None,
            unit: None,
            discount_percent: None,
            description_items: None,
            description: "Dolmetscher".to_string(),
            fee: Some("100,00 EUR/1 Stunde".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    });

    assert_eq!(
        snapshot,
        Some(json!({
            "party_sign_place": "Paris",
            "service_lines": [{
                "description": "Dolmetscher",
                "fee": "100,00 EUR/1 Stunde"
            }]
        }))
    );
}

#[test]
fn writes_branded_sample_pdfs_when_requested() {
    let Ok(dir) = std::env::var("GMED_SAMPLE_PDF_DIR") else {
        return;
    };
    let context = GeneratedSingleOrderContext {
        has_flat_fee: true,
        language: "de".to_string(),
        auto_name: "Einzelauftrag".to_string(),
        title_override: None,
        patient_pid: "PT-SAMPLE-1".to_string(),
        party: legal_test_party("Germany"),
        agency: AgencyContractSettings {
            bank_holder: Some("GMED Testkonto".to_string()),
            bank_name: Some("Testbank".to_string()),
            bank_swift: Some("TESTDEFF".to_string()),
            bank_iban: Some("DE00 0000 0000 0000 0000 00".to_string()),
            ..legal_test_agency()
        },
        order_number: "EA-2026-0017".to_string(),
        contract_number: Some("RV-2026-0042".to_string()),
        order_sequence: 2,
        order_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 7, 1),
        specialties: Some("Kardiologie".to_string()),
        examination_purpose: Some("kardiologischen Untersuchung".to_string()),
        treatment_purpose: Some("kardiologische Behandlung".to_string()),
        order_components: Some(
            "Anlage 1 zum 2. Einzelauftrag: Kostenvoranschlag Nr.: KV-2026-0042 (separates Dokument)"
                .to_string(),
        ),
        period_from: NaiveDate::from_ymd_opt(2026, 8, 3),
        period_to: NaiveDate::from_ymd_opt(2026, 8, 7),
        payer: None,
        quote_number: Some("KV-2026-0042".to_string()),
        line_items: vec![
            GeneratedContractLineItem {
                description_items: None,
                localized_sections: Vec::new(),
                description: "Organisation der Behandlung (pro 1 Ärzte)".to_string(),
                quantity: "5".to_string(),
                unit_price: "100,00 €".to_string(),
                line_gross: "500,00 €".to_string(),
                vat_rate: Some("19".to_string()),
                is_cost_passthrough: false,
                notes: Some("Leistungsumfang 10, 11".to_string()),
                tax_profile_id: None,
                vat_category: None,
                exemption_reason: None,
            },
            GeneratedContractLineItem {
                description_items: None,
                localized_sections: Vec::new(),
                description: "Beratungsleistungen (auch telefonisch) und Datenmanagement"
                    .to_string(),
                quantity: "1".to_string(),
                unit_price: "999,00 €".to_string(),
                line_gross: "999,00 €".to_string(),
                vat_rate: Some("19".to_string()),
                is_cost_passthrough: false,
                notes: None,
                tax_profile_id: None,
                vat_category: None,
                exemption_reason: None,
            },
            GeneratedContractLineItem {
                description_items: None,
                localized_sections: Vec::new(),
                description: "Dolmetscher-/Betreuungsleistung".to_string(),
                quantity: "8".to_string(),
                unit_price: "100,00 EUR/1 Stunde".to_string(),
                line_gross: "800,00 €".to_string(),
                vat_rate: Some("19".to_string()),
                is_cost_passthrough: false,
                notes: None,
                tax_profile_id: None,
                vat_category: None,
                exemption_reason: None,
            },
        ],
        total_net: Some("2.299,00 €".to_string()),
        total_vat: Some("436,81 €".to_string()),
        total_gross: Some("2.735,81 €".to_string()),
        party_sign_place: Some("Berlin".to_string()),
        party_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: NaiveDate::from_ymd_opt(2026, 7, 16),
        generated_at: Utc.with_ymd_and_hms(2026, 7, 16, 10, 0, 0).unwrap(),
        contracting: super::ContractingDoc::default(),
    };

    let bytes = build_single_order_pdf(&context, "DOC-ORDER-SAMPLE").unwrap();
    let target = std::path::Path::new(&dir).join("gmed-sample-einzelauftrag.pdf");
    std::fs::write(&target, bytes).unwrap();

    let estimate_bytes = build_order_cost_estimate_pdf(&context, "DOC-QUOTE-SAMPLE").unwrap();
    let estimate_target = std::path::Path::new(&dir).join("gmed-sample-kostenvoranschlag.pdf");
    std::fs::write(&estimate_target, estimate_bytes).unwrap();
}

#[test]
fn representative_contracts_and_disclosure_print_each_signers_own_city() {
    let child = DocPartyBlock {
        salutation: Some("Herr".to_string()),
        name: "Tim Muster".to_string(),
        first_name: Some("Tim".to_string()),
        last_name: Some("Muster".to_string()),
        birth_date: NaiveDate::from_ymd_opt(2014, 5, 10),
        street: Some("Rosenbergstrasse 60".to_string()),
        zip: Some("9000".to_string()),
        city: Some("St. Gallen".to_string()),
        country: Some("CH".to_string()),
        ..DocPartyBlock::default()
    };
    let father = DocPartyBlock {
        salutation: Some("Herr".to_string()),
        name: "Rustam Muster".to_string(),
        first_name: Some("Rustam".to_string()),
        last_name: Some("Muster".to_string()),
        street: Some("Amir Temur 10".to_string()),
        zip: Some("100000".to_string()),
        city: Some("Tashkent".to_string()),
        country: Some("UZ".to_string()),
        ..DocPartyBlock::default()
    };
    let contracting = super::ContractingDoc {
        kind: super::PartyKind::LegalRepresentatives,
        representatives: vec![father.clone()],
        guardian: None,
    };

    let resolved = super::resolve_contract_party_sign_place(
        &contracting,
        Some("St. Gallen"),
        child.city.as_deref(),
    );
    assert_eq!(resolved, None);

    let override_resolved = super::resolve_contract_party_sign_place(
        &contracting,
        Some("Zürich"),
        child.city.as_deref(),
    );
    assert_eq!(override_resolved.as_deref(), Some("Zürich"));

    let mut order_ctx = GeneratedSingleOrderContext {
        has_flat_fee: false,
        language: "de".to_string(),
        auto_name: "Einzelauftrag".to_string(),
        title_override: None,
        patient_pid: "PT-SIGNER-1".to_string(),
        party: child.clone(),
        agency: legal_test_agency(),
        order_number: "EA-2026-0099".to_string(),
        contract_number: Some("RV-2026-0099".to_string()),
        order_sequence: 1,
        order_date: NaiveDate::from_ymd_opt(2026, 12, 7),
        document_date: None,
        contract_date: NaiveDate::from_ymd_opt(2026, 12, 1),
        specialties: Some("Kardiologie".to_string()),
        examination_purpose: None,
        treatment_purpose: None,
        order_components: None,
        period_from: None,
        period_to: None,
        payer: None,
        quote_number: Some("KV-2026-0099".to_string()),
        line_items: Vec::new(),
        total_net: None,
        total_vat: None,
        total_gross: None,
        party_sign_place: resolved.clone(),
        party_sign_date: None,
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: None,
        generated_at: Utc.with_ymd_and_hms(2026, 12, 7, 10, 0, 0).unwrap(),
        contracting: contracting.clone(),
    };
    let order_pdf = build_single_order_pdf(&order_ctx, "DOC-SIGNER-EA").unwrap();
    let order_text = normalized_pdf_text(&order_pdf);
    assert!(order_text.contains("Tashkent, den"), "{order_text}");
    assert!(!order_text.contains("St. Gallen, den"), "{order_text}");

    order_ctx.party_sign_place = override_resolved.clone();
    let override_pdf = build_single_order_pdf(&order_ctx, "DOC-SIGNER-EA-OVR").unwrap();
    let override_text = normalized_pdf_text(&override_pdf);
    assert!(override_text.contains("Zürich, den"), "{override_text}");
    assert!(!override_text.contains("Tashkent, den"), "{override_text}");

    let framework_ctx = GeneratedFrameworkContractContext {
        patient_pid: "PT-SIGNER-1".to_string(),
        patient_name: child.name.clone(),
        patient_title: None,
        birth_date: child.birth_date,
        patient_address: child.address_line(),
        patient_email: None,
        patient_phone: None,
        patient_salutation: child.salutation.clone(),
        language: "de".to_string(),
        auto_name: "Rahmenvertrag".to_string(),
        title_override: None,
        introduction: None,
        closing_note: None,
        agency: legal_test_agency(),
        party_sign_place: resolved,
        party_sign_date: None,
        agency_sign_place: Some("Köln".to_string()),
        agency_sign_date: None,
        effective_date: NaiveDate::from_ymd_opt(2026, 12, 7),
        cost_threshold: None,
        order_sequence: 1,
        extra_release_recipients: None,
        contract_number: "RV-2026-0099".to_string(),
        contract_status: "active".to_string(),
        valid_from: NaiveDate::from_ymd_opt(2026, 12, 7),
        signed_at: None,
        order_number: Some("EA-2026-0099".to_string()),
        quote_number: None,
        quote_valid_until: None,
        quote_total_net: None,
        quote_total_vat: None,
        quote_total_gross: None,
        quote_notes: None,
        conditions: Vec::new(),
        line_items: Vec::new(),
        text_blocks: Vec::new(),
        generated_at: Utc.with_ymd_and_hms(2026, 12, 7, 10, 0, 0).unwrap(),
        contracting: contracting.clone(),
    };
    let framework_pdf = build_framework_contract_pdf(&framework_ctx, "DOC-SIGNER-RV").unwrap();
    let framework_text = normalized_pdf_text(&framework_pdf);
    assert!(framework_text.contains("Tashkent, den"), "{framework_text}");
    assert!(
        !framework_text.contains("St. Gallen, den"),
        "{framework_text}"
    );

    let two_parents = super::ContractingDoc {
        kind: super::PartyKind::LegalRepresentatives,
        representatives: vec![
            DocPartyBlock {
                name: "Erika Muster".to_string(),
                city: Some("Berlin".to_string()),
                ..DocPartyBlock::default()
            },
            DocPartyBlock {
                name: "Max Muster".to_string(),
                city: Some("München".to_string()),
                ..DocPartyBlock::default()
            },
        ],
        guardian: None,
    };
    let two_parents_ctx = GeneratedSingleOrderContext {
        party_sign_place: None,
        contracting: two_parents,
        ..order_ctx
    };
    let two_parents_pdf =
        build_single_order_pdf(&two_parents_ctx, "DOC-SIGNER-TWO-PARENTS").unwrap();
    let two_parents_text = normalized_pdf_text(&two_parents_pdf);
    assert!(
        two_parents_text.contains("Berlin, den"),
        "{two_parents_text}"
    );
    assert!(
        two_parents_text.contains("München, den"),
        "{two_parents_text}"
    );

    let disclosure = super::LeadSelfDisclosure {
        first_name: "Tim".to_string(),
        middle_name: None,
        last_name: "Muster".to_string(),
        date_of_birth: NaiveDate::from_ymd_opt(2014, 5, 10),
        city: Some("St. Gallen".to_string()),
        sign_place: Some("St. Gallen".to_string()),
        minor: true,
        custody: Some("sole_parent".to_string()),
        acting_persons: vec![super::LeadDisclosurePerson {
            role: "Elternteil",
            name: "Rustam Muster".to_string(),
            city: Some("Tashkent".to_string()),
            ..Default::default()
        }],
        ..anna_lead_disclosure()
    };
    let disclosure_pdf = super::build_lead_self_disclosure_pdf(
        &disclosure,
        &legal_test_agency(),
        None,
        "DOC-SIGNER-SD",
    )
    .unwrap();
    let disclosure_text = normalized_pdf_text(&disclosure_pdf.bytes);
    assert!(
        disclosure_text.contains("Tashkent, den"),
        "{disclosure_text}"
    );
    assert!(
        !disclosure_text.contains("St. Gallen, den"),
        "{disclosure_text}"
    );

    let disclosure_override = super::LeadSelfDisclosure {
        sign_place: Some("Zürich".to_string()),
        ..disclosure
    };
    let disclosure_override_pdf = super::build_lead_self_disclosure_pdf(
        &disclosure_override,
        &legal_test_agency(),
        None,
        "DOC-SIGNER-SD-OVR",
    )
    .unwrap();
    let disclosure_override_text = normalized_pdf_text(&disclosure_override_pdf.bytes);
    assert!(
        disclosure_override_text.contains("Zürich, den"),
        "{disclosure_override_text}"
    );
}

#[test]
fn address_supplement_renders_before_street_and_omits_when_empty() {
    let block = DocPartyBlock {
        name: "Tim Muster".to_string(),
        address_supplement: Some("Institut auf dem Rosenberg".to_string()),
        street: Some("Höhenweg 60".to_string()),
        zip: Some("9000".to_string()),
        city: Some("St. Gallen".to_string()),
        country: Some("CH".to_string()),
        ..DocPartyBlock::default()
    };
    assert_eq!(
        block.address_lines(),
        vec![
            "Institut auf dem Rosenberg".to_string(),
            "Höhenweg 60".to_string(),
            "9000 St. Gallen".to_string(),
            "Schweiz".to_string(),
        ]
    );
    assert_eq!(
        block.address_line().as_deref(),
        Some("Institut auf dem Rosenberg | Höhenweg 60 | 9000 St. Gallen | Schweiz")
    );
    assert_eq!(
        super::gwg_address_line(
            Some("Institut auf dem Rosenberg"),
            Some("Höhenweg 60"),
            Some("9000"),
            Some("St. Gallen"),
            Some("CH"),
        ),
        "Institut auf dem Rosenberg, Höhenweg 60, 9000 St. Gallen, Schweiz"
    );
    assert_eq!(
        super::gwg_address_line(
            None,
            Some("Höhenweg 60"),
            Some("9000"),
            Some("St. Gallen"),
            Some("CH"),
        ),
        "Höhenweg 60, 9000 St. Gallen, Schweiz"
    );
}

#[test]
fn concierge_receipt_access_scopes_finance_concierge_task_and_posted_patient_manager() {
    use crate::auth::middleware::AuthUser;
    use gmed_domain::role::Role;
    use std::collections::HashSet;

    let patient_id = Uuid::new_v4();
    let assigned_concierge = Uuid::new_v4();
    let other_concierge = Uuid::new_v4();
    let task_assigner = Uuid::new_v4();
    let manager = Uuid::new_v4();
    let unassigned_manager = Uuid::new_v4();
    let assigned = super::DocumentPatientScope::from(HashSet::from([patient_id]));
    let empty = super::DocumentPatientScope::default();

    let pending = super::ConciergeReceiptAccessContext {
        patient_id,
        service_assigned_concierge_id: Some(assigned_concierge),
        task_assigned_to: Some(assigned_concierge),
        task_assigned_by: Some(task_assigner),
        linked_active_external_invoice: false,
    };
    let posted = super::ConciergeReceiptAccessContext {
        linked_active_external_invoice: true,
        ..pending
    };

    let make_auth = |user_id: Uuid, role: Role| AuthUser {
        selected_patient_id: None,
        user_id,
        role,
        family_id: Uuid::new_v4(),
        access_token_jti: Uuid::new_v4(),
        access_token_expires_at: chrono::Utc::now(),
    };

    for role in [Role::Ceo, Role::Billing, Role::CeoAssistant] {
        let user = make_auth(Uuid::new_v4(), role);
        assert!(super::concierge_receipt_access_allowed(
            &user, pending, &empty
        ));
        assert!(super::concierge_receipt_access_allowed(
            &user, posted, &empty
        ));
    }

    assert!(super::concierge_receipt_access_allowed(
        &make_auth(assigned_concierge, Role::Concierge),
        pending,
        &empty,
    ));
    assert!(!super::concierge_receipt_access_allowed(
        &make_auth(other_concierge, Role::Concierge),
        pending,
        &assigned,
    ));
    assert!(!super::concierge_receipt_access_allowed(
        &make_auth(other_concierge, Role::Concierge),
        posted,
        &assigned,
    ));

    let task_only = super::ConciergeReceiptAccessContext {
        patient_id,
        service_assigned_concierge_id: None,
        task_assigned_to: Some(assigned_concierge),
        task_assigned_by: Some(task_assigner),
        linked_active_external_invoice: false,
    };
    assert!(super::concierge_receipt_access_allowed(
        &make_auth(assigned_concierge, Role::Concierge),
        task_only,
        &empty,
    ));
    assert!(super::concierge_receipt_access_allowed(
        &make_auth(task_assigner, Role::PatientManager),
        task_only,
        &empty,
    ));

    assert!(!super::concierge_receipt_access_allowed(
        &make_auth(manager, Role::PatientManager),
        pending,
        &assigned,
    ));
    assert!(super::concierge_receipt_access_allowed(
        &make_auth(manager, Role::PatientManager),
        posted,
        &assigned,
    ));
    assert!(!super::concierge_receipt_access_allowed(
        &make_auth(unassigned_manager, Role::PatientManager),
        posted,
        &empty,
    ));

    assert!(!super::concierge_receipt_access_allowed(
        &make_auth(Uuid::new_v4(), Role::Interpreter),
        posted,
        &assigned,
    ));
}

#[test]
fn resolve_source_institution_falls_back_to_provider_name() {
    assert_eq!(
        super::resolve_source_institution(Some("  Charité Berlin  "), Some("Other Clinic")),
        Some("Charité Berlin".to_string())
    );
    assert_eq!(
        super::resolve_source_institution(Some("   "), Some("  Klinikum rechts der Isar  ")),
        Some("Klinikum rechts der Isar".to_string())
    );
    assert_eq!(
        super::resolve_source_institution(None, Some("LMU Klinikum")),
        Some("LMU Klinikum".to_string())
    );
    assert_eq!(super::resolve_source_institution(None, Some("   ")), None);
    assert_eq!(super::resolve_source_institution(None, None), None);
}

#[test]
fn nullable_uuid_field_handles_missing_null_blank_valid_and_invalid() {
    let valid_id = Uuid::new_v4();
    assert_eq!(
        super::nullable_uuid_field(&super::NullableJsonField::Missing, "bad").unwrap(),
        None
    );
    assert_eq!(
        super::nullable_uuid_field(&super::NullableJsonField::Null, "bad").unwrap(),
        Some(None)
    );
    assert_eq!(
        super::nullable_uuid_field(
            &super::NullableJsonField::Value(serde_json::json!("  ")),
            "bad",
        )
        .unwrap(),
        Some(None)
    );
    assert_eq!(
        super::nullable_uuid_field(
            &super::NullableJsonField::Value(serde_json::json!(valid_id.to_string())),
            "bad",
        )
        .unwrap(),
        Some(Some(valid_id))
    );
    let err = super::nullable_uuid_field(
        &super::NullableJsonField::Value(serde_json::json!("not-a-uuid")),
        "Invalid source provider",
    )
    .unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
}
