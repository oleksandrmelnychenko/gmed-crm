use super::{
    OTHER_PERSON_EXPORT_TYPES, PORTAL_EXPORT_CLOSED_TYPES, export_documents_selection_sql,
    identity_terms_pattern, narrow_export_for_patient, portal_export_documents_sql,
    scrub_statement,
};
use serde_json::json;

#[test]
fn the_patients_download_keeps_only_what_is_listed() {
    let narrowed = narrow_export_for_patient(&json!({
        "export_type": "DSGVO Art. 15 - Right of Access",
        "patient": {"first_name": "Anna", "notes": "staff", "functional_labels": ["vip"]},
        "appointments": [{"title": "Termin", "notes": "staff"}],
        "cases": [{"case_id": "C-1", "notes": "staff", "intake_snapshot": {"a": 1}}],
        "orders": [{"order_number": "O-1", "notes": "staff"}],
        "consents": [{"consent_type": "dsgvo", "context": {"note": "staff"}}],
        "documents": [{"auto_name": "Plan", "notes": "staff"}],
        "invoice_dunning_events": [{"level": "first", "note": "staff"}],
        "quotes": [{"quote_number": "Q-1", "notes": "staff", "internal_note": "staff"}],
        "invoices": [{"invoice_number": "R-1", "internal_note": "staff"}],
        "tasks": [{"title": "staff"}],
        "reminders": [{"title": "staff"}],
        "clinical_record": {"diagnoses": [{"title": "staff"}]},
        "recommendations": [{
            "title": "Kontrolle", "note_intern": "staff", "outcome_note": "staff",
            "lifecycle_status": "staff", "created_by": "staff",
        }],
        "feedback": [{"comments": "Gut", "internal_note": "staff", "review_note": "staff"}],
        "messages_manual_review": [{"user_name": "staff"}],
        "medication_evidence_reviews": [{"status": "staff"}],
        "medication_ai_analyses": [{"status": "staff"}],
        "medication_ai_analysis_events": [{"to_status": "staff"}],
        "a_section_added_later": [{"title": "staff"}],
    }));
    assert_eq!(narrowed["patient"], json!({"first_name": "Anna"}));
    assert_eq!(narrowed["orders"], json!([{"order_number": "O-1"}]));
    assert_eq!(narrowed["invoices"], json!([{"invoice_number": "R-1"}]));
    assert!(!narrowed.to_string().contains("staff"), "{narrowed}");
    assert_eq!(narrowed["recommendations"], json!([{"title": "Kontrolle"}]));
    assert_eq!(narrowed["feedback"], json!([{"comments": "Gut"}]));
    for section in [
        "tasks",
        "reminders",
        "clinical_record",
        "a_section_added_later",
    ] {
        assert!(narrowed.get(section).is_none(), "{section}");
    }
}

#[test]
fn no_third_partys_file_is_open_to_the_patients_download() {
    for art in crate::routes::documents::OTHER_PERSON_DOCUMENT_ARTS {
        assert!(PORTAL_EXPORT_CLOSED_TYPES.contains(&art), "{art}");
        assert!(OTHER_PERSON_EXPORT_TYPES.contains(&art), "{art}");
    }
    for kind in OTHER_PERSON_EXPORT_TYPES {
        assert!(PORTAL_EXPORT_CLOSED_TYPES.contains(&kind), "{kind}");
    }
}

#[test]
fn both_exports_share_the_other_person_selection() {
    let selection = export_documents_selection_sql();
    assert!(selection.starts_with("($2::uuid IS NULL OR (NOT (EXISTS"));
    for kind in OTHER_PERSON_EXPORT_TYPES {
        assert!(selection.contains(&format!("'{kind}'")), "{kind}");
    }
    assert!(selection.contains("->> 'subject', '') = 'payer'"));
    assert!(selection.contains("->> 'form', '') = 'legal_entity'"));
    assert!(selection.contains(&portal_export_documents_sql()));
}

#[test]
fn the_identity_pattern_escapes_the_terms_and_matches_whole_words() {
    assert_eq!(identity_terms_pattern(&[]), None);
    let pattern =
        identity_terms_pattern(&["Anna Muster".to_string(), "+49 (30) 1234.567".to_string()])
            .unwrap();
    assert_eq!(
        pattern,
        r"(^|[^[:alnum:]_])(Anna Muster|\+49 \(30\) 1234\.567)(?=[^[:alnum:]_]|$)"
    );
}

#[test]
fn a_scrubbed_column_with_a_length_limit_is_cut_to_it() {
    assert_eq!(
        scrub_statement(
            "internal_notes",
            &[("title", Some(255)), ("body", None)],
            "id = ANY($1)",
        ),
        "UPDATE internal_notes SET title = left(regexp_replace(title, $2, $3, 'gi'), 255), \
         body = regexp_replace(body, $2, $3, 'gi') \
         WHERE (id = ANY($1)) AND (title ~* $2 OR body ~* $2)"
    );
}
