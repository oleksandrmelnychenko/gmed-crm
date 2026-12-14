use super::{
    ImportedMedicationRequest, SubjectIdentityDecision, evaluate_document_subject_identity,
    import_list_select, import_select, is_manual_candidate_id, normalize_imported_medication,
    validate_clinical_import_file, validate_medication_review_decisions,
};
use serde_json::json;

#[test]
fn accepts_only_namespaced_uuid_manual_candidate_ids() {
    assert!(is_manual_candidate_id(
        "manual:63f71b6c-b947-4ef3-87ef-c0e6eed6ceeb"
    ));
    assert!(!is_manual_candidate_id(
        "63f71b6c-b947-4ef3-87ef-c0e6eed6ceeb"
    ));
    assert!(!is_manual_candidate_id("manual:not-a-uuid"));
}

#[test]
fn medication_omission_requires_an_explicit_review_decision() {
    let unresolved = json!({
        "candidates": [{
            "id": "med-1",
            "target": "medication",
            "value": "Metformin",
            "selected": false,
            "normalized": { "wirkstoff": "Metformin" }
        }]
    });
    assert!(validate_medication_review_decisions(&unresolved).is_err());

    let excluded = json!({
        "candidates": [{
            "id": "med-1",
            "target": "medication",
            "value": "Metformin",
            "selected": false,
            "normalized": {
                "wirkstoff": "Metformin",
                "medication_review_decision": "exclude"
            }
        }]
    });
    assert!(validate_medication_review_decisions(&excluded).is_ok());
}

#[test]
fn medication_selection_rejects_an_inconsistent_exclude_decision() {
    let selected = json!({
        "candidates": [{
            "id": "med-1",
            "target": "medication",
            "value": "Metformin",
            "selected": true,
            "normalized": { "wirkstoff": "Metformin" }
        }]
    });
    assert!(validate_medication_review_decisions(&selected).is_ok());

    let inconsistent = json!({
        "candidates": [{
            "id": "med-1",
            "target": "medication",
            "value": "Metformin",
            "selected": true,
            "normalized": {
                "wirkstoff": "Metformin",
                "medication_review_decision": "exclude"
            }
        }]
    });
    assert!(validate_medication_review_decisions(&inconsistent).is_err());
}

#[test]
fn document_subject_identity_blocks_hard_mismatches_and_requires_name_confirmation() {
    let patient_birth_date = chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
    let base_subject = json!({
        "subject": {
            "status": "extracted",
            "conflict": false,
            "first_name": "Anna",
            "last_name": "Muster",
            "birth_date": "1990-01-01",
            "patient_identifier": "pt 123",
            "patient_identifier_namespace": "gmed_patient_id",
            "field_confidence": {},
            "source": { "page": 1, "text": "Anna Muster" },
            "review_reasons": [],
        }
    });
    assert_eq!(
        evaluate_document_subject_identity(
            &base_subject,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            false,
        ),
        SubjectIdentityDecision::Matched
    );

    let mut wrong_name = base_subject.clone();
    wrong_name["subject"]["last_name"] = json!("Andere");
    assert_eq!(
        evaluate_document_subject_identity(
            &wrong_name,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            false,
        ),
        SubjectIdentityDecision::NameConfirmationRequired
    );
    assert_eq!(
        evaluate_document_subject_identity(
            &wrong_name,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            true,
        ),
        SubjectIdentityDecision::ConfirmedNameMismatch
    );

    for hard_mismatch in [
        {
            let mut value = base_subject.clone();
            value["subject"]["status"] = json!("conflict");
            value["subject"]["conflict"] = json!(true);
            value
        },
        {
            let mut value = base_subject.clone();
            value["subject"]["birth_date"] = json!("1991-01-01");
            value
        },
        {
            let mut value = base_subject.clone();
            value["subject"]["patient_identifier"] = json!("PT-999");
            value
        },
    ] {
        assert_eq!(
            evaluate_document_subject_identity(
                &hard_mismatch,
                "Anna",
                "Muster",
                patient_birth_date,
                "PT-123",
                true,
            ),
            SubjectIdentityDecision::HardMismatch
        );
    }

    let external_identifier = json!({
        "subject": {
            "status": "extracted",
            "conflict": false,
            "first_name": "Anna",
            "last_name": "Muster",
            "birth_date": "1990-01-01",
            "patient_identifier": "KLINIK-4711",
            "patient_identifier_namespace": "source_document"
        }
    });
    assert_eq!(
        evaluate_document_subject_identity(
            &external_identifier,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            false,
        ),
        SubjectIdentityDecision::Matched
    );
    assert_eq!(
        evaluate_document_subject_identity(
            &external_identifier,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            true,
        ),
        SubjectIdentityDecision::Matched
    );

    let legacy_external_identifier = json!({
        "subject": {
            "status": "extracted",
            "conflict": false,
            "first_name": null,
            "last_name": null,
            "birth_date": null,
            "patient_identifier": "KLINIK-4711"
        }
    });
    assert_eq!(
        evaluate_document_subject_identity(
            &legacy_external_identifier,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            false,
        ),
        SubjectIdentityDecision::Missing
    );
}

#[test]
fn document_subject_identity_recognizes_german_name_variants_without_fuzzy_matching() {
    let patient_birth_date = chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
    for (subject_first, subject_last, patient_first, patient_last) in [
        ("Joerg", "Mueller", "Jörg", "Müller"),
        ("Prof. Dr. Karl-Heinz", "Gross", "Karl Heinz", "Groß"),
        ("Anna", "Goethe", "Anna", "Göthe"),
        ("Müller", "Anna", "Anna", "Mueller"),
    ] {
        let subject = json!({
            "subject": {
                "status": "extracted",
                "conflict": false,
                "first_name": subject_first,
                "last_name": subject_last,
                "birth_date": "1990-01-01",
                "patient_identifier": null,
                "patient_identifier_namespace": "source_document"
            }
        });
        assert_eq!(
            evaluate_document_subject_identity(
                &subject,
                patient_first,
                patient_last,
                patient_birth_date,
                "PT-123",
                false,
            ),
            SubjectIdentityDecision::MatchedGermanVariant
        );
    }

    for (subject_first, subject_last, patient_first, patient_last) in [
        ("Jorg", "Muller", "Jörg", "Müller"),
        ("Oleksandr", "Schmidt", "Alexander", "Schmidt"),
    ] {
        let subject = json!({
            "subject": {
                "status": "extracted",
                "conflict": false,
                "first_name": subject_first,
                "last_name": subject_last,
                "birth_date": "1990-01-01",
                "patient_identifier": null,
                "patient_identifier_namespace": "source_document"
            }
        });
        assert_eq!(
            evaluate_document_subject_identity(
                &subject,
                patient_first,
                patient_last,
                patient_birth_date,
                "PT-123",
                false,
            ),
            SubjectIdentityDecision::NameConfirmationRequired
        );
    }
}

#[test]
fn placeholder_patient_profile_requires_explicit_confirmation() {
    let patient_birth_date = chrono::NaiveDate::from_ymd_opt(2005, 7, 4).unwrap();
    let subject = json!({
        "subject": {
            "status": "extracted",
            "conflict": false,
            "first_name": "Anna",
            "last_name": "Müller",
            "birth_date": "2005-07-04",
            "patient_identifier": null,
            "patient_identifier_namespace": "source_document"
        }
    });
    assert_eq!(
        evaluate_document_subject_identity(
            &subject,
            "789578",
            "789578",
            patient_birth_date,
            "P-20260704-0020",
            false,
        ),
        SubjectIdentityDecision::ProfileIncomplete
    );
    assert_eq!(
        evaluate_document_subject_identity(
            &subject,
            "789578",
            "789578",
            patient_birth_date,
            "P-20260704-0020",
            true,
        ),
        SubjectIdentityDecision::ConfirmedProfileIncomplete
    );
    assert_eq!(
        evaluate_document_subject_identity(
            &json!({ "subject": null }),
            "789578",
            "789578",
            patient_birth_date,
            "P-20260704-0020",
            false,
        ),
        SubjectIdentityDecision::ProfileIncomplete
    );
}

#[test]
fn missing_or_insufficient_document_subject_requires_manual_confirmation() {
    let patient_birth_date = chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
    assert_eq!(
        evaluate_document_subject_identity(
            &json!({ "subject": null }),
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            false,
        ),
        SubjectIdentityDecision::Missing
    );
    assert_eq!(
        evaluate_document_subject_identity(
            &json!({}),
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            true,
        ),
        SubjectIdentityDecision::ConfirmationWithoutSubject
    );
    let insufficient_subject = json!({
        "subject": {
            "status": "extracted",
            "conflict": false,
            "first_name": "Anna",
            "last_name": null,
            "birth_date": null,
            "patient_identifier": null
        }
    });
    assert_eq!(
        evaluate_document_subject_identity(
            &insufficient_subject,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            false,
        ),
        SubjectIdentityDecision::Missing
    );
    assert_eq!(
        evaluate_document_subject_identity(
            &insufficient_subject,
            "Anna",
            "Muster",
            patient_birth_date,
            "PT-123",
            true,
        ),
        SubjectIdentityDecision::ConfirmationWithoutSubject
    );
}

#[test]
fn accepts_supported_import_magic_bytes() {
    assert!(
        validate_clinical_import_file(Some("report.pdf"), Some("application/pdf"), b"%PDF-1.7\n",)
            .is_ok()
    );
    assert!(
        validate_clinical_import_file(
            Some("scan.png"),
            Some("image/png"),
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        )
        .is_ok()
    );
    assert!(
        validate_clinical_import_file(Some("scan.jpg"), Some("image/jpeg"), &[0xFF, 0xD8, 0xFF],)
            .is_ok()
    );
}

#[test]
fn rejects_unsupported_or_mismatched_imports() {
    assert!(
        validate_clinical_import_file(Some("report.html"), Some("text/html"), b"<html></html>",)
            .is_err()
    );
    assert!(
        validate_clinical_import_file(
            Some("report.pdf"),
            Some("application/pdf"),
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        )
        .is_err()
    );
}

#[test]
fn medication_import_requires_reviewed_active_ingredient() {
    let request: ImportedMedicationRequest = serde_json::from_value(json!({
        "candidate_id": "med-1",
        "handelsname": "Brand only",
    }))
    .unwrap();
    assert!(normalize_imported_medication(request).is_err());
}

#[test]
fn medication_fingerprint_changes_with_regimen_but_not_whitespace() {
    let request = |dose: &str, ingredient: &str| {
        serde_json::from_value::<ImportedMedicationRequest>(json!({
            "candidate_id": "med-1",
            "wirkstoff": ingredient,
            "handelsname": "Example",
            "staerke": "20 mg",
            "dose_morgens": dose,
            "status": "active",
            "source_country": "DE",
            "field_confidence": { "wirkstoff": 0.98 },
        }))
        .unwrap()
    };
    let first = normalize_imported_medication(request("1", "  Active   ingredient ")).unwrap();
    let same = normalize_imported_medication(request("1", "active ingredient")).unwrap();
    let changed = normalize_imported_medication(request("2", "active ingredient")).unwrap();
    assert_eq!(first.identity_key, "active ingredient");
    assert_eq!(first.fingerprint, same.fingerprint);
    assert_ne!(first.fingerprint, changed.fingerprint);
    assert_eq!(first.source_country.as_deref(), Some("DE"));
}

#[test]
fn medication_confidence_must_be_bounded() {
    let request: ImportedMedicationRequest = serde_json::from_value(json!({
        "candidate_id": "med-1",
        "wirkstoff": "Example ingredient",
        "field_confidence": { "wirkstoff": 1.2 },
    }))
    .unwrap();
    assert!(normalize_imported_medication(request).is_err());
}

#[test]
fn import_queries_prefer_document_auto_name_over_original_filename() {
    for sql in [import_select(), import_list_select()] {
        assert!(
            sql.contains(
                "COALESCE(NULLIF(BTRIM(d.auto_name), ''), d.original_filename) AS document_name"
            ),
            "unexpected import select SQL: {sql}"
        );
    }
}
