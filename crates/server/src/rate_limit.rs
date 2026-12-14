use axum::Router;

pub use gmed_ops_core::rate_limit::client_ip;
#[allow(unused_imports)]
pub(crate) use gmed_ops_core::rate_limit::is_proxy_internal_ip;
pub(crate) use gmed_ops_core::rate_limit::{effective_client_ip, extract_forwarded_client_ip};

pub fn apply_auth_tight<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    gmed_ops_core::rate_limit::apply_auth_tight(
        router,
        crate::config::is_production_env_from_process(),
    )
}

pub fn apply_general<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    gmed_ops_core::rate_limit::apply_general(
        router,
        crate::config::is_production_env_from_process(),
    )
}

pub fn apply_pay_link<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    gmed_ops_core::rate_limit::apply_pay_link(
        router,
        crate::config::is_production_env_from_process(),
    )
}

pub fn apply_webhook<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    gmed_ops_core::rate_limit::apply_webhook(
        router,
        crate::config::is_production_env_from_process(),
    )
}
