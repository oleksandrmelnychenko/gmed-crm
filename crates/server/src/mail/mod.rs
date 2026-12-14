pub mod connection;
pub mod delivery;
pub use gmed_server_core::mail::{
    MailCapability, MailError, Mailer, MailerSummary, OutgoingEmail, PROVIDER_ID, ProviderStatus,
    SentEmail, agency_identity, coded, error_response, key_hint, templates,
};
