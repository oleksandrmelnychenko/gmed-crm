#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod company_financial_account_transfers;
pub mod company_financial_accounts;
pub mod concierge_billing_queue;
pub mod datev;
pub mod datev_routes;
pub mod document_template_imports;
pub mod interpreter_patient_history;
pub mod invoice_imports;
pub mod lead_portal_plan_requests;
pub mod me_clinical;
pub mod medication_names;
pub mod patient_portal_closure;
pub mod portal_requests;
pub mod portal_subscription;
pub mod provider_people;
pub mod text_translations;
pub mod translation_glossary;

#[cfg(test)]
mod router_wiring_tests {
    use axum::response::Response;
    use gmed_domain::access::resource_access::AccessCapability;
    use gmed_domain::role::Role;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use serde_json::Value;
    use uuid::Uuid;

    use crate::{
        document_template_imports::DocumentTemplateImportDeps,
        interpreter_patient_history::InterpreterHistoryAccess,
        lead_portal_plan_requests::LeadPortalPlanRequestDeps,
        me_clinical::MeClinicalDeps,
        patient_portal_closure::PatientPortalClosureDeps,
        portal_subscription::PortalSubscriptionDeps,
        provider_people::{LinkedPatientScopeData, ProviderPeopleAccess},
    };

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubScope;

    async fn stub_preview(
        _state: &AppState,
        _title: &str,
        _text: &str,
        _docx: Option<&[u8]>,
    ) -> Result<Vec<u8>, Response> {
        Ok(Vec::new())
    }

    async fn stub_lock_lead(
        _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        _lead_id: Uuid,
        _user_id: Uuid,
    ) -> Result<Option<(&'static str, ())>, sqlx::Error> {
        Ok(None)
    }

    impl DocumentTemplateImportDeps for StubDeps {
        fn docx_xml_to_text(&self, _xml: &str) -> Result<String, &'static str> {
            Ok(String::new())
        }

        fn preview_pdf(
            &self,
            state: &AppState,
            title: &str,
            text: &str,
            docx: Option<&[u8]>,
        ) -> impl std::future::Future<Output = Result<Vec<u8>, Response>> + Send {
            stub_preview(state, title, text, docx)
        }
    }

    impl ProviderPeopleAccess for StubDeps {
        type ProviderScope = StubScope;

        async fn can_access_linked_patient(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn load_provider_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _capability: AccessCapability,
        ) -> Result<Self::ProviderScope, Response> {
            Ok(StubScope)
        }

        async fn can_access_provider_with_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _provider_id: Uuid,
            _provider_type: &str,
            _capability: AccessCapability,
            _scope: &Self::ProviderScope,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn load_linked_patient_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<LinkedPatientScopeData, Response> {
            Ok(LinkedPatientScopeData {
                none: true,
                finance_only: false,
                requires_assignment: false,
                baseline_patient_ids: Vec::new(),
                allowed_record_ids: Vec::new(),
                record_rule_ids: Vec::new(),
                all_decision: None,
            })
        }
    }

    impl MeClinicalDeps for StubDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn load_vaccination_overview(
            &self,
            _db: &sqlx::PgPool,
            _patient_id: Uuid,
        ) -> Result<(Vec<Value>, Option<chrono::DateTime<chrono::Utc>>), sqlx::Error> {
            Ok((Vec::new(), None))
        }

        async fn load_clinical_report_data(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
            _today: &str,
        ) -> Result<Option<Value>, sqlx::Error> {
            Ok(None)
        }
    }

    impl PatientPortalClosureDeps for StubDeps {
        fn portal_current_document_sql(&self) -> &'static str {
            "true"
        }

        fn may_issue_portal_password(&self, _role: Role) -> bool {
            false
        }

        async fn resolve_linked_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Option<Uuid>, Response> {
            Ok(None)
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn portal_clinical_view(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
        ) -> Result<Value, Response> {
            Ok(Value::Null)
        }
    }

    impl PortalSubscriptionDeps for StubDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }
    }

    impl InterpreterHistoryAccess for StubDeps {
        type ViewRuleScope = StubScope;

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::ViewRuleScope, Response> {
            Ok(StubScope)
        }

        fn view_rule_decision(
            &self,
            _scope: &Self::ViewRuleScope,
            _patient_id: Uuid,
        ) -> Option<bool> {
            None
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }
    }

    impl LeadPortalPlanRequestDeps for StubDeps {
        fn subscription_kind(&self, _package_key: &str) -> &'static str {
            "other"
        }

        fn require_patient(&self, _auth: &AuthUser) -> Result<(), Response> {
            Ok(())
        }

        async fn lock_my_lead(
            &self,
            tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            lead_id: Uuid,
            user_id: Uuid,
        ) -> Result<Option<&'static str>, sqlx::Error> {
            Ok(stub_lock_lead(tx, lead_id, user_id)
                .await?
                .map(|(access, _)| access))
        }
    }

    #[test]
    fn all_extracted_routers_construct_without_route_conflicts() {
        let _public = crate::datev::public_router();
        let _protected = axum::Router::<AppState>::new()
            .merge(crate::datev_routes::router())
            .merge(crate::company_financial_accounts::router())
            .merge(crate::company_financial_account_transfers::router())
            .merge(crate::document_template_imports::router_with_deps(StubDeps))
            .merge(crate::provider_people::router_with_access(StubDeps))
            .merge(crate::patient_portal_closure::router_with_deps(StubDeps))
            .merge(crate::translation_glossary::router())
            .merge(crate::text_translations::router())
            .merge(crate::me_clinical::router_with_deps(StubDeps))
            .merge(crate::medication_names::router())
            .merge(crate::interpreter_patient_history::router_with_access(
                StubDeps,
            ))
            .merge(crate::invoice_imports::router())
            .merge(crate::lead_portal_plan_requests::router_with_deps(StubDeps))
            .merge(crate::concierge_billing_queue::router())
            .merge(crate::portal_requests::router());
    }
}
