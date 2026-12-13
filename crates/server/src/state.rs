use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use gmed_db::DbPool;
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use tokio::sync::broadcast;

use crate::audit::AuditSender;
use crate::config::{MachineTranslationConfig, MailConfig, MedicationAiConfig, VideoConfig};
use crate::crypto::KeyRegistry;
use crate::mail::Mailer;
use crate::realtime::RealtimeEvent;
use crate::services::machine_translation::MachineTranslator;
use crate::services::medication_ai_provider::MedicationAiProvider;
use crate::settings::SettingsCache;

#[derive(Clone)]
pub struct AppState {
    pub db: DbPool,
    jwt_secret: SecretString,
    pub settings: SettingsCache,
    pub message_events: broadcast::Sender<Value>,
    pub realtime_events: broadcast::Sender<RealtimeEvent>,
    pub websocket_connections: Arc<WebSocketConnectionRegistry>,
    pub message_keys: Arc<KeyRegistry>,
    pub audit_sender: AuditSender,
    pub medication_ai: Arc<MedicationAiProvider>,
    pub machine_translation: Arc<MachineTranslator>,
    /// Mailer from the `GMED_MAIL_*` environment. Senders use
    /// [`crate::mail::connection::current_mailer`], which prefers the
    /// connection saved on the API connections page.
    pub mailer: Arc<Mailer>,
    /// The environment mail settings (API URL and console URL also apply to a
    /// connection saved in the database).
    pub mail_config: Arc<MailConfig>,
    pub mail_connection_cache: Arc<crate::mail::connection::Cache>,
    pub document_signatures: Option<Arc<crate::document_signatures::provider::Provider>>,
    pub document_signature_cache: Arc<crate::document_signatures::connection::Cache>,
    /// Mollie API base ([`crate::payments::mollie_client::MOLLIE_DEFAULT_API_URL`]
    /// unless `GMED_MOLLIE_API_URL` overrides it, tests only).
    pub mollie_api_url: Arc<String>,
    pub mollie_connection_cache: Arc<crate::payments::mollie_connection::Cache>,
    pub cors_origin: Arc<String>,
    pub dev_demo_onboarding: bool,
    pub keyed_locks: Arc<KeyedAsyncLocks>,
    /// Video calls; `None` while the `GMED_LIVEKIT_*` values are not set.
    pub video: Option<Arc<crate::video::VideoService>>,
}

impl AppState {
    /// Test/legacy constructor — installs a single deterministic key and a
    /// no-op audit sender. Tests that do not exercise the audit pipeline
    /// continue to work without any changes.
    pub fn new(db: DbPool, jwt_secret: impl Into<String>, settings: SettingsCache) -> Self {
        let registry =
            KeyRegistry::from_pairs(vec![("test".to_string(), [0u8; 32])], "test".to_string())
                .expect("test key registry");
        Self::new_with_keys(db, jwt_secret, settings, registry)
    }

    pub fn new_with_keys(
        db: DbPool,
        jwt_secret: impl Into<String>,
        settings: SettingsCache,
        message_keys: KeyRegistry,
    ) -> Self {
        let (message_events, _) = broadcast::channel(512);
        let (realtime_events, _) = broadcast::channel(1024);
        let message_keys = Arc::new(message_keys);
        crate::crypto::install_shared_registry(message_keys.clone());
        Self {
            db,
            jwt_secret: SecretString::from(jwt_secret.into()),
            settings,
            message_events,
            realtime_events,
            websocket_connections: Arc::new(WebSocketConnectionRegistry::default()),
            message_keys,
            audit_sender: AuditSender::noop(),
            medication_ai: Arc::new(MedicationAiProvider::new(MedicationAiConfig::default())),
            machine_translation: Arc::new(MachineTranslator::new(
                MachineTranslationConfig::default(),
            )),
            mailer: Arc::new(Mailer::new(MailConfig::default())),
            mail_config: Arc::new(MailConfig::default()),
            mail_connection_cache: Arc::new(Mutex::new(None)),
            document_signatures: None,
            document_signature_cache: Arc::new(Mutex::new(None)),
            mollie_api_url: Arc::new(
                crate::payments::mollie_client::MOLLIE_DEFAULT_API_URL.to_string(),
            ),
            mollie_connection_cache: Arc::new(Mutex::new(None)),
            cors_origin: Arc::new(
                std::env::var("CORS_ORIGIN")
                    .unwrap_or_else(|_| "http://localhost:5173,http://localhost:8080".to_string()),
            ),
            dev_demo_onboarding: false,
            keyed_locks: Arc::new(KeyedAsyncLocks::default()),
            video: None,
        }
    }

    pub fn with_cors_origin(mut self, cors_origin: impl Into<String>) -> Self {
        self.cors_origin = Arc::new(cors_origin.into());
        self
    }

    /// Install a live audit sender on an otherwise-constructed state.
    /// `main` calls this once after [`crate::audit::spawn_writer`].
    pub fn with_audit_sender(mut self, sender: AuditSender) -> Self {
        self.audit_sender = sender;
        self
    }

    pub fn with_medication_ai(mut self, config: MedicationAiConfig) -> Self {
        self.medication_ai = Arc::new(MedicationAiProvider::new(config));
        self
    }

    pub fn with_machine_translation(mut self, config: MachineTranslationConfig) -> Self {
        self.machine_translation = Arc::new(MachineTranslator::new(config));
        self
    }

    pub fn with_mailer(mut self, config: MailConfig) -> Self {
        self.mailer = Arc::new(Mailer::new(config.clone()));
        self.mail_config = Arc::new(config);
        self
    }

    /// Points the Mollie client elsewhere (a fake API in tests).
    pub fn with_mollie_api_url(mut self, api_url: Option<String>) -> Self {
        if let Some(api_url) = api_url.filter(|value| !value.trim().is_empty()) {
            self.mollie_api_url = Arc::new(api_url);
        }
        self
    }

    pub fn jwt_secret(&self) -> &str {
        self.jwt_secret.expose_secret()
    }

    /// The flag alone cannot enable test onboarding on a production origin.
    pub fn with_dev_demo_onboarding(mut self, enabled: bool) -> Self {
        self.dev_demo_onboarding = enabled
            && self.mail_config.console_url.as_deref()
                == Some("https://console-dev.gmed-health.com");
        self
    }

    pub fn with_document_signatures(
        mut self,
        provider: Option<crate::document_signatures::provider::Provider>,
    ) -> Self {
        self.document_signatures = provider.map(Arc::new);
        self
    }

    /// Turns video calls on with a LiveKit server; `None` keeps them off.
    pub fn with_video(mut self, config: Option<VideoConfig>) -> Self {
        self.video = config.map(|config| Arc::new(crate::video::VideoService::new(config)));
        self
    }
}

/// Bounds the number of long-lived WebSocket transports owned by one account.
///
/// Both chat and general realtime sockets share this registry so opening one
/// transport reduces the remaining allowance for the other. The permit is
/// RAII-backed and releases its slot even when a handler exits through an
/// authentication, expiry, lag, or network-error path.
#[derive(Debug, Default)]
pub struct WebSocketConnectionRegistry {
    state: Mutex<WebSocketConnectionCounts>,
}

// Every open workspace tab owns one general realtime socket, while an active
// chat tab owns a second chat-specific socket. Four connections made normal
// multi-tab use exhaust the quota and caused both transports to enter a
// reconnect loop. Keep the global bound below, but allow up to eight fully
// active chat tabs for one authenticated account.
pub const MAX_WEBSOCKET_CONNECTIONS_PER_USER: usize = 16;
pub const MAX_WEBSOCKET_CONNECTIONS_GLOBAL: usize = 512;
pub const MAX_WEBSOCKET_HANDSHAKES_PER_IP: usize = 8;
pub const MAX_WEBSOCKET_HANDSHAKES_GLOBAL: usize = 128;

#[derive(Debug, Default)]
struct WebSocketConnectionCounts {
    by_user: HashMap<uuid::Uuid, usize>,
    handshakes_by_ip: HashMap<std::net::IpAddr, usize>,
    handshakes_total: usize,
    total: usize,
}

impl WebSocketConnectionRegistry {
    /// Reserve one process-wide slot as soon as a WebSocket transport has
    /// upgraded, before it starts waiting for the first authentication frame.
    /// The returned permit can be bound to a user after authentication without
    /// incrementing the global count a second time.
    pub fn try_acquire_handshake(self: &Arc<Self>) -> Option<WebSocketConnectionPermit> {
        self.try_acquire_handshake_inner(None, false)
    }

    /// Like [`try_acquire_handshake`], while also bounding unauthenticated
    /// handshakes globally ([`MAX_WEBSOCKET_HANDSHAKES_GLOBAL`]) and per source
    /// IP ([`MAX_WEBSOCKET_HANDSHAKES_PER_IP`]) so pre-auth flooders cannot
    /// exhaust the authenticated socket pool. The handshake slot is released as
    /// soon as [`WebSocketConnectionPermit::try_bind_user`] succeeds.
    pub fn try_acquire_handshake_for_ip(
        self: &Arc<Self>,
        client_ip: Option<std::net::IpAddr>,
    ) -> Option<WebSocketConnectionPermit> {
        self.try_acquire_handshake_inner(client_ip, true)
    }

    fn try_acquire_handshake_inner(
        self: &Arc<Self>,
        client_ip: Option<std::net::IpAddr>,
        enforce_handshake_budget: bool,
    ) -> Option<WebSocketConnectionPermit> {
        let mut state = self.state.lock().ok()?;
        if state.total >= MAX_WEBSOCKET_CONNECTIONS_GLOBAL {
            metrics::counter!(
                crate::business_metrics::CHAT_WEBSOCKET_REJECTIONS_TOTAL,
                "reason" => "global"
            )
            .increment(1);
            return None;
        }
        if enforce_handshake_budget {
            if state.handshakes_total >= MAX_WEBSOCKET_HANDSHAKES_GLOBAL {
                metrics::counter!(
                    crate::business_metrics::CHAT_WEBSOCKET_REJECTIONS_TOTAL,
                    "reason" => "handshake_global"
                )
                .increment(1);
                return None;
            }
            if let Some(ip) = client_ip {
                let current_ip = state.handshakes_by_ip.get(&ip).copied().unwrap_or_default();
                if current_ip >= MAX_WEBSOCKET_HANDSHAKES_PER_IP {
                    metrics::counter!(
                        crate::business_metrics::CHAT_WEBSOCKET_REJECTIONS_TOTAL,
                        "reason" => "handshake_per_ip"
                    )
                    .increment(1);
                    return None;
                }
                state.handshakes_by_ip.insert(ip, current_ip + 1);
            }
            state.handshakes_total += 1;
        }
        state.total += 1;
        metrics::gauge!(crate::business_metrics::CHAT_WEBSOCKET_CONNECTIONS)
            .set(state.total as f64);
        Some(WebSocketConnectionPermit {
            registry: Arc::clone(self),
            user_id: None,
            handshake_ip: if enforce_handshake_budget {
                client_ip
            } else {
                None
            },
            holds_handshake_slot: enforce_handshake_budget,
        })
    }

    pub fn try_acquire(self: &Arc<Self>, user_id: uuid::Uuid) -> Option<WebSocketConnectionPermit> {
        let mut permit = self.try_acquire_handshake()?;
        permit.try_bind_user(user_id).then_some(permit)
    }

    #[cfg(test)]
    fn active_for(&self, user_id: uuid::Uuid) -> usize {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.by_user.get(&user_id).copied())
            .unwrap_or_default()
    }

    #[cfg(test)]
    fn active_total(&self) -> usize {
        self.state
            .lock()
            .map(|state| state.total)
            .unwrap_or_default()
    }
}

pub struct WebSocketConnectionPermit {
    registry: Arc<WebSocketConnectionRegistry>,
    user_id: Option<uuid::Uuid>,
    handshake_ip: Option<std::net::IpAddr>,
    holds_handshake_slot: bool,
}

impl WebSocketConnectionPermit {
    /// Promote an already-counted handshake slot to an authenticated user.
    /// Failure leaves the permit unbound so dropping it still releases the
    /// process-wide slot.
    pub fn try_bind_user(&mut self, user_id: uuid::Uuid) -> bool {
        if self.user_id.is_some() {
            return false;
        }
        let Ok(mut state) = self.registry.state.lock() else {
            return false;
        };
        let current = state.by_user.get(&user_id).copied().unwrap_or_default();
        if current >= MAX_WEBSOCKET_CONNECTIONS_PER_USER {
            metrics::counter!(
                crate::business_metrics::CHAT_WEBSOCKET_REJECTIONS_TOTAL,
                "reason" => "per_user"
            )
            .increment(1);
            return false;
        }
        state.by_user.insert(user_id, current + 1);
        self.user_id = Some(user_id);
        if self.holds_handshake_slot {
            self.holds_handshake_slot = false;
            state.handshakes_total = state.handshakes_total.saturating_sub(1);
            if let Some(ip) = self.handshake_ip.take() {
                let remove_ip = if let Some(ip_count) = state.handshakes_by_ip.get_mut(&ip) {
                    *ip_count = ip_count.saturating_sub(1);
                    *ip_count == 0
                } else {
                    false
                };
                if remove_ip {
                    state.handshakes_by_ip.remove(&ip);
                }
            }
        }
        true
    }
}

impl Drop for WebSocketConnectionPermit {
    fn drop(&mut self) {
        let Ok(mut state) = self.registry.state.lock() else {
            return;
        };
        state.total = state.total.saturating_sub(1);
        if self.holds_handshake_slot {
            self.holds_handshake_slot = false;
            state.handshakes_total = state.handshakes_total.saturating_sub(1);
            if let Some(ip) = self.handshake_ip.take() {
                let remove_ip = if let Some(ip_count) = state.handshakes_by_ip.get_mut(&ip) {
                    *ip_count = ip_count.saturating_sub(1);
                    *ip_count == 0
                } else {
                    false
                };
                if remove_ip {
                    state.handshakes_by_ip.remove(&ip);
                }
            }
        }
        if let Some(user_id) = self.user_id {
            let remove_user = if let Some(current) = state.by_user.get_mut(&user_id) {
                *current = current.saturating_sub(1);
                *current == 0
            } else {
                false
            };
            if remove_user {
                state.by_user.remove(&user_id);
            }
        }
        metrics::gauge!(crate::business_metrics::CHAT_WEBSOCKET_CONNECTIONS)
            .set(state.total as f64);
    }
}

/// Per-key async serialization locks stored in memory on [`AppState`].
///
/// Used to serialize long-running workflows (PDF/DOCX generation, non-medical
/// artifact bootstrap) per entity without holding a PostgreSQL transaction or
/// pool connection `idle in transaction` across LibreOffice, rendering, disk
/// I/O, or nested `&state.db` pool queries.
#[derive(Debug, Default)]
pub struct KeyedAsyncLocks {
    locks: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
}

/// RAII guard for a [`KeyedAsyncLocks`] entry. Dropping it releases the mutex
/// immediately, even on cancellation or panic.
pub struct KeyedAsyncLockGuard {
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

impl KeyedAsyncLocks {
    pub async fn lock(&self, key: impl Into<String>) -> KeyedAsyncLockGuard {
        let key = key.into();
        let entry = {
            let mut map = self
                .locks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(existing) = map.get(&key).and_then(Weak::upgrade) {
                existing
            } else {
                let arc = Arc::new(tokio::sync::Mutex::new(()));
                map.insert(key, Arc::downgrade(&arc));
                if map.len() > 64 {
                    map.retain(|_, weak| weak.strong_count() > 0);
                }
                arc
            }
        };
        let guard = entry.lock_owned().await;
        KeyedAsyncLockGuard { _guard: guard }
    }

    #[cfg(test)]
    fn live_entries(&self) -> usize {
        self.locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .filter(|weak| weak.strong_count() > 0)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn websocket_registry_enforces_and_releases_per_user_quota() {
        let registry = Arc::new(WebSocketConnectionRegistry::default());
        let user_id = uuid::Uuid::new_v4();
        let other_user_id = uuid::Uuid::new_v4();

        let permits = (0..MAX_WEBSOCKET_CONNECTIONS_PER_USER)
            .map(|_| registry.try_acquire(user_id).expect("permit within quota"))
            .collect::<Vec<_>>();
        assert!(registry.try_acquire(user_id).is_none());
        assert!(registry.try_acquire(other_user_id).is_some());

        drop(permits);
        assert_eq!(registry.active_for(user_id), 0);
        assert_eq!(registry.active_total(), 0);
        assert!(registry.try_acquire(user_id).is_some());
    }

    #[test]
    fn websocket_registry_enforces_global_quota() {
        let registry = Arc::new(WebSocketConnectionRegistry::default());
        let permits = (0..MAX_WEBSOCKET_CONNECTIONS_GLOBAL)
            .map(|idx| {
                let user_id = uuid::Uuid::from_u128(idx as u128 + 1);
                registry.try_acquire(user_id).expect("global quota permit")
            })
            .collect::<Vec<_>>();

        assert_eq!(registry.active_total(), MAX_WEBSOCKET_CONNECTIONS_GLOBAL);
        assert!(registry.try_acquire(uuid::Uuid::new_v4()).is_none());
        drop(permits);
        assert_eq!(registry.active_total(), 0);
    }

    #[test]
    fn websocket_registry_counts_and_releases_unauthenticated_handshakes() {
        let registry = Arc::new(WebSocketConnectionRegistry::default());
        let permits = (0..MAX_WEBSOCKET_CONNECTIONS_GLOBAL)
            .map(|_| {
                registry
                    .try_acquire_handshake()
                    .expect("handshake within global quota")
            })
            .collect::<Vec<_>>();

        assert_eq!(registry.active_total(), MAX_WEBSOCKET_CONNECTIONS_GLOBAL);
        assert!(registry.try_acquire_handshake().is_none());
        drop(permits);
        assert_eq!(registry.active_total(), 0);
    }

    #[test]
    fn websocket_handshake_promotion_does_not_double_count() {
        let registry = Arc::new(WebSocketConnectionRegistry::default());
        let user_id = uuid::Uuid::new_v4();
        let mut permit = registry.try_acquire_handshake().expect("handshake permit");

        assert_eq!(registry.active_total(), 1);
        assert!(permit.try_bind_user(user_id));
        assert_eq!(registry.active_total(), 1);
        assert_eq!(registry.active_for(user_id), 1);
        drop(permit);
        assert_eq!(registry.active_total(), 0);
        assert_eq!(registry.active_for(user_id), 0);
    }

    #[test]
    fn websocket_handshake_enforces_per_ip_limit_and_releases_on_bind() {
        let registry = Arc::new(WebSocketConnectionRegistry::default());
        let ip: std::net::IpAddr = "203.0.113.5".parse().unwrap();
        let other_ip: std::net::IpAddr = "203.0.113.6".parse().unwrap();

        let mut permits = (0..MAX_WEBSOCKET_HANDSHAKES_PER_IP)
            .map(|_| {
                registry
                    .try_acquire_handshake_for_ip(Some(ip))
                    .expect("within per-ip handshake quota")
            })
            .collect::<Vec<_>>();
        assert!(registry.try_acquire_handshake_for_ip(Some(ip)).is_none());
        assert!(
            registry
                .try_acquire_handshake_for_ip(Some(other_ip))
                .is_some()
        );

        let user_id = uuid::Uuid::new_v4();
        assert!(permits[0].try_bind_user(user_id));
        let extra = registry
            .try_acquire_handshake_for_ip(Some(ip))
            .expect("slot freed after auth bind");
        drop(extra);
        drop(permits);
        assert_eq!(registry.active_total(), 0);
    }

    #[tokio::test]
    async fn keyed_async_locks_serialize_same_key_and_release_on_drop() {
        let locks = Arc::new(KeyedAsyncLocks::default());
        let first = locks.lock("order-intake-pdf:1").await;
        assert_eq!(locks.live_entries(), 1);

        let locks_clone = Arc::clone(&locks);
        let acquired = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let acquired_clone = Arc::clone(&acquired);
        let waiter = tokio::spawn(async move {
            let _second = locks_clone.lock("order-intake-pdf:1").await;
            acquired_clone.store(true, std::sync::atomic::Ordering::SeqCst);
        });

        // Different keys never contend.
        let other = locks.lock("order-intake-pdf:2").await;
        tokio::task::yield_now().await;
        assert!(!acquired.load(std::sync::atomic::Ordering::SeqCst));

        drop(first);
        waiter.await.expect("waiter completed");
        assert!(acquired.load(std::sync::atomic::Ordering::SeqCst));

        drop(other);
        assert_eq!(locks.live_entries(), 0);
    }
}
