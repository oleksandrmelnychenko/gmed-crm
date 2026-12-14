use axum::{Router, response::Response};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_shared::money::LineAmounts;

#[allow(unused_imports)]
pub use gmed_mod_invoices::invoices::{
    AutoDunningRunSummary, INTERNAL_NOTE_MAX_CHARS, INTERNAL_NOTE_TOO_LONG,
    INVOICE_DISPLAY_CREDITED, INVOICE_LINE_PROFILE_MISMATCH, JsonBody, advance_application,
    credit_notes, final_delivery, internal_note_too_long, invoice_bills_quote,
    invoice_display_status, invoice_line_profile_conflict, ledger_text, line_comments, line_dates,
    normalize_internal_note, payment_term_days_from, read_json_body, rebilling_waivers,
    redact_row_for_patient_export, sync_external_invoice_accounting_entries_from_current_state,
    sync_external_invoice_accounting_entries_tx,
};

pub(crate) struct ServerPatientViewRuleScope(super::patients::PatientViewRuleScope);

impl gmed_mod_invoices::PatientViewRuleScope for ServerPatientViewRuleScope {
    fn decision(&self, patient_id: Uuid) -> Option<bool> {
        self.0.decision(patient_id)
    }

    fn not_denied_sql(&self, patient_col: &str) -> String {
        self.0.not_denied_sql(patient_col)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ServerInvoicesDeps;

impl gmed_mod_invoices::invoices::payer::PayerLeadDeps for ServerInvoicesDeps {
    async fn load_declared_payer_snapshot(
        &self,
        conn: &mut PgConnection,
        patient_id: Uuid,
        include_synced_parent: bool,
    ) -> Result<Option<gmed_mod_invoices::invoices::payer::DeclaredPayerSnapshot>, sqlx::Error>
    {
        let Some(declared) = super::lead_payer::patient_declaration(conn, patient_id).await? else {
            return Ok(None);
        };
        let synced_parent_record = if include_synced_parent
            && matches!(
                declared.declaration.invoice_to.as_deref(),
                Some(super::lead_payer::INVOICE_TO_OTHER | super::lead_payer::INVOICE_TO_SELF)
            )
            && (declared.declaration.is_representative() || declared.declaration.is_third_party())
        {
            let on = crate::app_time::date_of(declared.converted_at);
            super::lead_representatives::load_on(conn, declared.lead_id, on)
                .await?
                .and_then(|loaded| {
                    declared
                        .declaration
                        .representative_payer_record(&loaded.representation, None)
                })
        } else {
            None
        };
        let legal_form = super::lead_payer::payer_legal_form(conn, declared.lead_id).await?;
        let declaration = declared.declaration;
        let invoice_address_record = declaration
            .invoice_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| gmed_mod_invoices::invoices::payer::PayerRecord {
                contact_name: Some(name.to_string()),
                contact_email: declaration.invoice_email.clone(),
                address_supplement: declaration.invoice_address_supplement.clone(),
                address_street: declaration.invoice_street.clone(),
                address_zip: declaration.invoice_zip.clone(),
                address_city: declaration.invoice_city.clone(),
                address_country: declaration.invoice_country.clone(),
                payer_role: Some(
                    gmed_mod_invoices::invoices::payer::PAYER_ROLE_INVOICE_ADDRESS.to_string(),
                ),
                ..gmed_mod_invoices::invoices::payer::PayerRecord::default()
            });
        let order_payer_record_with_legal_form =
            declaration.order_payer_record(None, legal_form.as_deref());
        let order_payer_record_without_legal_form = declaration.order_payer_record(None, None);
        let payer_name = declaration.payer_name();
        Ok(Some(
            gmed_mod_invoices::invoices::payer::DeclaredPayerSnapshot {
                invoice_to: declaration.invoice_to.clone(),
                is_third_party: declaration.is_third_party(),
                is_representative: declaration.is_representative(),
                invoice_email: declaration.invoice_email,
                invoice_vat_id: declaration.invoice_vat_id,
                invoice_tax_number: declaration.invoice_tax_number,
                invoice_address_record,
                order_payer_record_with_legal_form,
                order_payer_record_without_legal_form,
                synced_parent_record,
                payer_name,
            },
        ))
    }

    async fn is_minor_representative_name(
        &self,
        conn: &mut PgConnection,
        patient_id: Uuid,
        name: &str,
    ) -> Result<bool, sqlx::Error> {
        let Some(declared) = super::lead_payer::patient_declaration(conn, patient_id).await? else {
            return Ok(false);
        };
        let on = crate::app_time::date_of(declared.converted_at);
        let normal = |value: &str| {
            value
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let target = normal(name);
        if target.is_empty() {
            return Ok(false);
        }
        Ok(
            super::lead_representatives::load_on(conn, declared.lead_id, on)
                .await?
                .is_some_and(|loaded| {
                    loaded.representation.minor
                        && loaded
                            .representation
                            .representatives
                            .iter()
                            .any(|person| normal(&person.name()) == target)
                }),
        )
    }
}

impl gmed_mod_invoices::invoices::InvoicesDeps for ServerInvoicesDeps {
    type PatientViewRules = ServerPatientViewRuleScope;

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn has_billing_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_billing_patient_access(state, auth, patient_id)
    }

    async fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<Self::PatientViewRules, Response> {
        super::patients::load_patient_view_rule_scope(state, auth)
            .await
            .map(ServerPatientViewRuleScope)
    }

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send {
        super::patients::patient_not_denied_sql(state, auth, patient_col)
    }

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send {
        super::documents::read_document_storage_bytes(
            document_id,
            storage_key,
            mime_type,
            original_filename,
            auto_name,
        )
    }

    fn store_document_blob(
        &self,
        data: &[u8],
        original_filename: &str,
    ) -> impl std::future::Future<Output = Result<(i64, String, String), Response>> + Send {
        super::documents::store_document_blob(data, original_filename)
    }

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::documents::remove_document_blob(storage_key)
    }

    fn payer_estimate_catalog_rows(
        &self,
        conn: &mut PgConnection,
    ) -> impl std::future::Future<Output = Result<Vec<(String, String)>, sqlx::Error>> + Send {
        super::documents::payer_estimate_catalog_rows(conn)
    }

    fn sync_order_total_estimated(
        &self,
        conn: &mut PgConnection,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), sqlx::Error>> + Send {
        super::orders::sync_order_total_estimated(conn, order_id)
    }

    fn line_billed_sql(&self) -> &'static str {
        super::orders::basket::LINE_BILLED_SQL
    }

    fn line_billed_quantity_sql(&self) -> &'static str {
        super::orders::basket::LINE_BILLED_QUANTITY_SQL
    }

    fn open_quantity(&self, quantity: Decimal, on_invoice: bool, billed: Decimal) -> Decimal {
        super::orders::basket::open_quantity(quantity, on_invoice, billed)
    }

    fn order_line_amounts(
        &self,
        quantity: Decimal,
        unit_price: Decimal,
        vat_rate: Decimal,
        discount: Decimal,
        pass_through: bool,
    ) -> LineAmounts {
        super::orders::basket::line_amounts(quantity, unit_price, vat_rate, discount, pass_through)
    }

    fn pass_through_profile_key(&self) -> &'static str {
        super::orders::line_tax::PASS_THROUGH_PROFILE_KEY
    }

    fn order_appointments_to_cancel_preview(
        &self,
        conn: &mut PgConnection,
        order_id: Uuid,
    ) -> impl std::future::Future<
        Output = Result<Vec<(Uuid, NaiveDate, Option<chrono::NaiveTime>)>, sqlx::Error>,
    > + Send {
        super::appointments::order_appointments_to_cancel_preview(conn, order_id)
    }

    fn publish_cancelled_order_appointments(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        order_id: Uuid,
        appointment_ids: &[Uuid],
        reason: &'static str,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::appointments::publish_cancelled_order_appointments(
            state,
            actor_user_id,
            order_id,
            appointment_ids,
            reason,
        )
    }

    fn contact_name_is_organisation(&self, name: &str) -> bool {
        crate::sanctions::screening::contact_name_is_organisation(name)
    }
}

pub fn router() -> Router<AppState> {
    gmed_mod_invoices::invoices::router_with_deps(ServerInvoicesDeps)
}

pub fn spawn_auto_dunning_scheduler(state: AppState) {
    gmed_mod_invoices::invoices::spawn_auto_dunning_scheduler_with_deps(state, ServerInvoicesDeps);
}

pub async fn run_auto_dunning_scheduler_once(
    state: &AppState,
) -> Result<AutoDunningRunSummary, sqlx::Error> {
    gmed_mod_invoices::invoices::run_auto_dunning_scheduler_once_with_deps(
        state,
        &ServerInvoicesDeps,
    )
    .await
}

pub mod payer {
    use serde_json::Value;
    use sqlx::PgConnection;
    use uuid::Uuid;

    #[allow(unused_imports)]
    pub use gmed_mod_invoices::invoices::payer::{
        DeclaredPayerSnapshot, INVOICE_TO_OTHER, INVOICE_TO_SELF, InheritedPayer, InvoiceRecipient,
        PAYER_NOT_IDENTIFIED, PAYER_ROLE_CONTRACTING_PARTY, PAYER_ROLE_COST_BEARER,
        PAYER_ROLE_INVOICE_ADDRESS, PayerInput, PayerLeadDeps, PayerRecord,
        RECIPIENT_NOT_CONTRACTING, ReleaseConfirmations, ReleaseRecipientBlock,
        adapt_payer_to_patient, contact_organisation_shown_with, is_plausible_email,
        missing_address_parts, other_representative_payer_sql, party_summary, payer_columns,
        payer_from_input, payer_pid_error, recipient_is_named_party, store_invoice_payer,
        validate_payer_links,
    };

    pub async fn inherited_invoice_payer(
        conn: &mut PgConnection,
        order_id: Option<Uuid>,
        patient_id: Uuid,
    ) -> Result<InheritedPayer, sqlx::Error> {
        gmed_mod_invoices::invoices::payer::inherited_invoice_payer(
            conn,
            order_id,
            patient_id,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    pub async fn inherited_cost_bearer(
        conn: &mut PgConnection,
        order_id: Option<Uuid>,
        patient_id: Uuid,
    ) -> Result<InheritedPayer, sqlx::Error> {
        gmed_mod_invoices::invoices::payer::inherited_cost_bearer(
            conn,
            order_id,
            patient_id,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    #[allow(dead_code)]
    pub(crate) async fn add_declared_recipient_details(
        conn: &mut PgConnection,
        recipient: &mut Value,
        patient_id: Uuid,
        order_id: Option<Uuid>,
    ) -> Result<(), sqlx::Error> {
        gmed_mod_invoices::invoices::payer::add_declared_recipient_details(
            conn,
            recipient,
            patient_id,
            order_id,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    #[allow(dead_code)]
    pub(crate) async fn draft_release_checks(
        conn: &mut PgConnection,
        invoice_id: Uuid,
        viewer: Uuid,
    ) -> Result<Value, sqlx::Error> {
        gmed_mod_invoices::invoices::payer::draft_release_checks(
            conn,
            invoice_id,
            viewer,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    #[allow(dead_code)]
    pub(crate) async fn release_recipient_snapshot(
        conn: &mut PgConnection,
        invoice_id: Uuid,
        confirmations: ReleaseConfirmations,
        actor_id: Uuid,
    ) -> Result<Value, ReleaseRecipientBlock> {
        gmed_mod_invoices::invoices::payer::release_recipient_snapshot(
            conn,
            invoice_id,
            confirmations,
            actor_id,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    pub(crate) fn contact_organisation_shown(
        contact_name: Option<String>,
        answer: Option<bool>,
    ) -> Option<bool> {
        contact_organisation_shown_with(
            contact_name,
            answer,
            crate::sanctions::screening::contact_name_is_organisation,
        )
    }
}

pub(crate) mod service_reversal {
    use sqlx::{PgConnection, Postgres, Transaction};
    use uuid::Uuid;

    #[allow(unused_imports)]
    pub use gmed_mod_invoices::invoices::service_reversal::{
        ALREADY_CANCELLED_CODE, INVOICE_LINE_UNKNOWN_CODE, InvoiceCredit, ON_DRAFT_INVOICE_CODE,
        REQUIRES_CREDIT_NOTE_CODE, REQUIRES_FINANCE_CODE, ReverseServiceRequest,
        SPLIT_REST_BILLED_CODE, ServiceReversalPreview, can_issue_credit_notes, is_valid_reason,
    };

    pub(crate) type ServiceReversal =
        gmed_mod_invoices::invoices::service_reversal::ServiceReversal<super::ServerInvoicesDeps>;

    pub(crate) async fn preview_order_service_reversal(
        conn: &mut PgConnection,
        leistung_id: Uuid,
    ) -> Result<Option<ServiceReversalPreview>, sqlx::Error> {
        gmed_mod_invoices::invoices::service_reversal::preview_order_service_reversal_with_deps(
            conn,
            leistung_id,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    pub(crate) async fn reverse_order_service_in_tx(
        tx: &mut Transaction<'_, Postgres>,
        request: &ReverseServiceRequest<'_>,
    ) -> Result<ServiceReversal, axum::response::Response> {
        gmed_mod_invoices::invoices::service_reversal::reverse_order_service_in_tx_with_deps(
            tx,
            request,
            super::ServerInvoicesDeps,
        )
        .await
    }
}

pub(crate) mod termination_settlements {
    use serde_json::Value;
    use uuid::Uuid;

    use crate::state::AppState;

    #[allow(unused_imports)]
    pub use gmed_mod_invoices::invoices::termination_settlements::{
        CONTRACT_TERMINATED_REASON, DetachedDraftOrder, OrderSettlement, SettlementLine,
        TerminatedOrder, audit_termination_tx, compute_order_settlement, detach_draft_orders_tx,
        open_cancelled_order_settlement_tx, publish_detached_draft_orders,
        terminate_open_orders_tx,
    };

    pub(crate) async fn preview_open_orders(
        state: &AppState,
        contract_id: Uuid,
    ) -> Result<Vec<Value>, sqlx::Error> {
        gmed_mod_invoices::invoices::termination_settlements::preview_open_orders_with_deps(
            state,
            contract_id,
            &super::ServerInvoicesDeps,
        )
        .await
    }

    pub(crate) async fn publish_terminated_orders(
        state: &AppState,
        actor_user_id: Uuid,
        contract_id: Uuid,
        orders: &[TerminatedOrder],
    ) {
        gmed_mod_invoices::invoices::termination_settlements::publish_terminated_orders_with_deps(
            state,
            actor_user_id,
            contract_id,
            orders,
            &super::ServerInvoicesDeps,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn invoice_pdf_preserves_cyrillic_text() {
        gmed_mod_invoices::assert_and_export_invoice_pdf_cyrillic_sample();
    }
}

#[cfg(test)]
mod einvoice_ci_compat {
    pub mod zugferd {
        pub mod tests {
            #[test]
            fn samples_can_be_exported_for_external_validation() {
                gmed_mod_invoices::export_zugferd_samples_for_external_validation();
            }
        }
    }

    pub mod correction_einvoice {
        pub mod tests {
            #[test]
            fn correction_samples_can_be_exported_for_external_validation() {
                gmed_mod_invoices::export_correction_samples_for_external_validation();
            }
        }
    }
}
