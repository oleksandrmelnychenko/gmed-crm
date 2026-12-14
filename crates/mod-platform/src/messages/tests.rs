use super::*;

#[test]
fn fixed_base64_fields_require_the_exact_decoded_size() {
    let exact_nonce = BASE64.encode([0_u8; E2E_NONCE_SIZE]);
    let short_nonce = BASE64.encode([0_u8; E2E_NONCE_SIZE - 1]);
    let oversized_nonce = BASE64.encode([0_u8; E2E_NONCE_SIZE + 1]);

    assert!(
        decode_fixed_base64_message_field(&exact_nonce, "Invalid e2e_nonce", E2E_NONCE_SIZE,)
            .is_ok()
    );
    assert!(
        decode_fixed_base64_message_field(&short_nonce, "Invalid e2e_nonce", E2E_NONCE_SIZE,)
            .is_err()
    );
    assert!(
        decode_fixed_base64_message_field(&oversized_nonce, "Invalid e2e_nonce", E2E_NONCE_SIZE,)
            .is_err()
    );
}

#[test]
fn message_key_fingerprints_are_canonical_sha256_hex() {
    assert!(is_valid_message_key_fingerprint(&"a".repeat(64)));
    assert!(is_valid_message_key_fingerprint(
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    ));
    assert!(!is_valid_message_key_fingerprint(&"A".repeat(64)));
    assert!(!is_valid_message_key_fingerprint(&"a".repeat(63)));
    assert!(!is_valid_message_key_fingerprint(&"g".repeat(64)));
}

#[test]
fn it_admin_chats_with_patient_manager_billing_and_ceo_only() {
    for peer in [Role::Ceo, Role::PatientManager, Role::Billing] {
        assert!(staff_roles_may_chat(Role::ItAdmin, peer), "{peer:?}");
        assert!(staff_roles_may_chat(peer, Role::ItAdmin), "{peer:?}");
    }
    for peer in [
        Role::CeoAssistant,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
        Role::Sales,
        Role::ItAdmin,
        Role::Patient,
    ] {
        assert!(!staff_roles_may_chat(Role::ItAdmin, peer), "{peer:?}");
        assert!(!staff_roles_may_chat(peer, Role::ItAdmin), "{peer:?}");
    }
    assert!(staff_roles_may_chat(Role::Sales, Role::Interpreter));
    assert!(!can_have_patient_chat(Role::ItAdmin));
}

#[test]
fn encrypted_attachment_mime_is_derived_from_allowlisted_extension() {
    assert_eq!(
        e2e_attachment_mime_type("patient-note.PDF"),
        Some("application/pdf")
    );
    assert_eq!(e2e_attachment_mime_type("scan.jpeg"), Some("image/jpeg"));
    assert_eq!(e2e_attachment_mime_type("payload.html"), None);
    assert_eq!(e2e_attachment_mime_type("no-extension"), None);
}
