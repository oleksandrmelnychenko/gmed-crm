use super::*;

#[test]
fn interpreter_profile_role_access_allows_ceo_assistant_read_only() {
    let actor_id = Uuid::new_v4();
    let other_id = Uuid::new_v4();

    assert!(interpreter_profile_role_allowed(
        Role::CeoAssistant,
        actor_id,
        other_id,
        false
    ));
    assert!(!interpreter_profile_role_allowed(
        Role::CeoAssistant,
        actor_id,
        other_id,
        true
    ));

    for role in [Role::Ceo, Role::PatientManager, Role::TeamleadInterpreter] {
        assert!(interpreter_profile_role_allowed(
            role, actor_id, other_id, false
        ));
        assert!(interpreter_profile_role_allowed(
            role, actor_id, other_id, true
        ));
    }

    assert!(interpreter_profile_role_allowed(
        Role::Interpreter,
        actor_id,
        actor_id,
        false
    ));
    assert!(!interpreter_profile_role_allowed(
        Role::Interpreter,
        actor_id,
        other_id,
        false
    ));
    assert!(!interpreter_profile_role_allowed(
        Role::Interpreter,
        actor_id,
        actor_id,
        true
    ));

    for role in [
        Role::Concierge,
        Role::Billing,
        Role::Sales,
        Role::ItAdmin,
        Role::Patient,
    ] {
        assert!(!interpreter_profile_role_allowed(
            role, actor_id, other_id, false
        ));
        assert!(!interpreter_profile_role_allowed(
            role, actor_id, other_id, true
        ));
    }
}
