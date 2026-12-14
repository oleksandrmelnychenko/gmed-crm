mod linked_patient_scope_tests {
    use super::super::{can_see_linked_patients, linked_patients_finance_only};
    use gmed_domain::role::Role;

    #[test]
    fn sales_sees_no_linked_patients() {
        assert!(!can_see_linked_patients(Role::Sales));
        assert!(!can_see_linked_patients(Role::ItAdmin));
        assert!(!linked_patients_finance_only(Role::Sales));
    }

    #[test]
    fn billing_sees_linked_patients_through_order_lines_only() {
        assert!(can_see_linked_patients(Role::Billing));
        assert!(linked_patients_finance_only(Role::Billing));
    }

    #[test]
    fn roles_with_appointments_keep_the_full_linked_patient_view() {
        for role in [Role::Ceo, Role::PatientManager, Role::Concierge] {
            assert!(can_see_linked_patients(role), "{role:?}");
            assert!(!linked_patients_finance_only(role), "{role:?}");
        }
    }
}
