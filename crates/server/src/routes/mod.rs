pub mod access_policies;
pub mod account;
pub mod admin_compliance;
pub mod admin_security;
pub mod admin_settings;
pub mod announcements;
pub mod appointments;
pub mod auth;
pub mod basket_billing_queue;
pub mod bmp_imports;
pub mod cases;
pub mod clinical_document_imports;
mod clinical_edits;
pub mod company_financial_account_transfers;
pub mod company_financial_accounts;
pub mod company_financials;
pub mod company_provider_settlements;
pub mod concierge_billing_queue;
pub mod concierge_expenses;
pub mod concierge_operational_items;
pub mod concierge_services;
pub mod contracts;
pub mod custom_fields;
pub mod datev;
pub(crate) mod debt_management;
pub mod document_template_imports;
pub mod documents;
pub mod drug_products;
pub mod e2e_support;
pub mod email_check;
pub mod feedback;
pub mod health;
pub mod hotel_statistics;
pub mod identity_recognition;
pub mod imaging;
pub mod internal_notes;
pub mod interpreter_patient_history;
pub mod interpreters;
pub mod invoice_imports;
pub mod invoices;
pub mod key_rotation;
pub mod lead_contact_email_check;
pub mod lead_enhanced_check;
pub mod lead_funds;
pub mod lead_identification;
pub mod lead_invoice_recipient;
pub mod lead_parent_billing_role;
pub mod lead_payer;
pub mod lead_payer_link;
pub mod lead_payer_package;
pub mod lead_portal_account;
mod lead_portal_consent_view;
pub mod lead_portal_guardians;
pub mod lead_portal_intake;
pub mod lead_portal_login_email;
pub mod lead_portal_plan_requests;
pub mod lead_representatives;
pub mod lead_risk;
pub mod lead_source_person;
pub mod leads;
pub mod legal;
pub mod me;
pub mod me_clinical;
pub mod me_measurements;
pub mod medication_evidence_reviews;
pub mod medication_identity;
pub mod medication_intelligence;
pub mod medication_names;
pub mod messages;
pub mod notifications;
pub mod order_intakes;
pub mod order_service_groups;
pub mod orders;
pub mod patient_birthdays;
pub mod patient_consent_choices;
pub mod patient_document_requests;
pub mod patient_financials;
pub mod patient_next_actions;
pub mod patient_payer_summary;
pub mod patient_portal_access;
pub mod patient_portal_closure;
pub mod patient_recommendations;
pub mod patient_vaccinations;
pub mod patients;
pub mod personnel;
pub mod portal_access_request;
pub mod portal_requests;
pub mod portal_subscription;
pub mod projects;
pub mod provider_documents;
pub mod provider_people;
pub mod providers;
pub mod realtime;
pub mod retention;
pub mod sanctions;
pub mod security_incidents;
pub mod service_packages;
pub mod sops;
pub mod sops_gwg_training;
pub mod staff_access;
pub mod stats;
pub mod tasks;
pub mod tax_profiles;
pub mod text_translations;
pub mod totp;
pub mod translation_glossary;
pub mod user_notifications;
pub mod users;
pub mod workflow_checklists;
pub(crate) mod workflow_lifecycle;

use crate::state::AppState;
use axum::Router;

pub fn protected_router() -> Router<AppState> {
    Router::new()
        .merge(me::router())
        .merge(account::router())
        .merge(email_check::router())
        .merge(invoice_imports::router())
        .merge(text_translations::router())
        .merge(translation_glossary::router())
        .merge(auth::protected_router())
        .merge(totp::protected_router())
        .merge(users::router())
        .merge(access_policies::router())
        .merge(patients::router())
        .merge(patient_birthdays::router())
        .merge(provider_people::router())
        .merge(provider_documents::router())
        .merge(providers::router())
        .merge(projects::router())
        .merge(sops::router())
        .merge(sops_gwg_training::router())
        .merge(cases::router())
        .merge(clinical_document_imports::router())
        .merge(company_financials::router())
        .merge(company_financial_accounts::router())
        .merge(company_financial_account_transfers::router())
        .merge(company_provider_settlements::router())
        .merge(basket_billing_queue::router())
        .merge(concierge_billing_queue::router())
        .merge(concierge_expenses::router())
        .merge(concierge_services::router())
        .merge(hotel_statistics::router())
        .merge(concierge_operational_items::router())
        .merge(contracts::router())
        .merge(leads::router())
        .merge(lead_portal_account::router())
        .merge(lead_portal_guardians::router())
        .merge(lead_portal_intake::router())
        .merge(lead_portal_login_email::router())
        .merge(lead_contact_email_check::router())
        .merge(lead_portal_plan_requests::router())
        .merge(patient_portal_access::router())
        .merge(patient_portal_closure::router())
        .merge(lead_payer::router())
        .merge(lead_parent_billing_role::router())
        .merge(lead_payer_link::router())
        .merge(lead_payer_package::router())
        .merge(lead_identification::router())
        .merge(lead_enhanced_check::router())
        .merge(lead_risk::router())
        .merge(identity_recognition::router())
        .merge(orders::router())
        .merge(order_intakes::router())
        .merge(patient_financials::router())
        .merge(patient_payer_summary::router())
        .merge(patient_consent_choices::router())
        .merge(me_clinical::router())
        .merge(me_measurements::router())
        .merge(patient_recommendations::router())
        .merge(patient_vaccinations::router())
        .merge(patient_next_actions::router())
        .merge(patient_document_requests::router())
        .merge(portal_requests::router())
        .merge(service_packages::router())
        .merge(tax_profiles::router())
        .merge(interpreters::router())
        .merge(internal_notes::router())
        .merge(interpreter_patient_history::router())
        .merge(order_service_groups::router())
        .merge(drug_products::router())
        .merge(medication_identity::router())
        .merge(medication_names::router())
        .merge(medication_evidence_reviews::router())
        .merge(medication_intelligence::router())
        .merge(appointments::router())
        .merge(bmp_imports::router())
        .merge(tasks::router())
        .merge(stats::router())
        .merge(staff_access::router())
        .merge(invoices::router())
        .merge(admin_settings::router())
        .merge(datev::router())
        .merge(admin_security::router())
        .merge(key_rotation::router())
        .merge(admin_compliance::router())
        .merge(security_incidents::router())
        .merge(notifications::router())
        .merge(custom_fields::router())
        .merge(documents::router())
        .merge(imaging::router())
        .merge(document_template_imports::router())
        .merge(personnel::router())
        .merge(crate::document_signatures::router())
        .merge(crate::mail::connection::router())
        .merge(crate::payments::router())
        .merge(crate::video::router())
        .merge(feedback::router())
        .merge(announcements::router())
        .merge(user_notifications::router())
        .merge(messages::router())
        .merge(workflow_checklists::router())
        .merge(sanctions::router())
}
