use super::calculation::is_zero_money;
use super::*;
use gmed_domain::role::Role;

#[test]
fn money_tolerance_treats_sub_cent_differences_as_zero() {
    assert!(is_zero_money(Decimal::new(4, 3)));
    assert!(is_zero_money(Decimal::new(-9, 3)));
    assert!(!is_zero_money(Decimal::new(1, 2)));
    assert!(!is_zero_money(Decimal::new(-1, 2)));
}

#[test]
fn settlement_role_matrix_matches_invoice_capabilities() {
    assert!(Role::Billing.can(Capability::InvoicesFinance));
    assert!(!Role::PatientManager.can(Capability::InvoicesFinance));
    assert!(!Role::Interpreter.can_any(&[Capability::OrdersView, Capability::InvoicesView]));
    for role in [Role::PatientManager, Role::Billing, Role::CeoAssistant] {
        assert!(role.can(Capability::InvoicesView), "{role:?}");
    }
    for role in [Role::Concierge, Role::TeamleadInterpreter] {
        assert!(role.can(Capability::OrdersView), "{role:?}");
        assert!(!role.can(Capability::InvoicesView), "{role:?}");
    }
}
