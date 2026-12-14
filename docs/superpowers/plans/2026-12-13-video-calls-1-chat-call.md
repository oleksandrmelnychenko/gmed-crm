# Video calls, part 1: call from the chat — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A staff member starts a 1:1 video call from the chat with a colleague or with a patient; the call lives in a panel in the header while they keep working in GMED, with screen sharing; the video server runs on DEV.

**Architecture:** The GMED backend owns the calls (tables, who-may-talk rule, 2-minute LiveKit tokens, webhook receiver, one-minute reconciler). A self-hosted LiveKit container carries media only and knows nothing but a random room name and user ids. In the browser one root-level store drives the `livekit-client` room; header panel, mini window and expanded view are three views of that store.

**Tech Stack:** Rust/axum/sqlx with the existing `jsonwebtoken` (HS256), `sha2`, `base64`, `subtle`, `reqwest` (no new crate); LiveKit server v1.14.0; React 19/TypeScript with `livekit-client` 2.26.x (the only new package); Caddy; Terraform (Hetzner firewall).

**Spec:** `docs/superpowers/specs/2026-12-13-video-calls-design.md` (decisions 1–15; this plan covers «Плани реалізації», item 1).

**Order of execution:** Tasks 1, 3–11, then 2, then 12. Task 2 changes every DEV deploy once it is on `main` (another session may deploy DEV meanwhile), and no code task needs it.

**Out of this plan:** online appointments and «Добавить участника» (plan 2), leads (plan 3), compliance documents, the call-states page in `docs/architecture/statuses/`, the 12-month purge, monitoring and PROD (plan 4).

## Global Constraints

- **Inert until configured.** `main` ships to PROD at any time. With `GMED_LIVEKIT_URL`, `GMED_LIVEKIT_API_KEY`, `GMED_LIVEKIT_API_SECRET` all unset or blank (the shared compose file passes `""`), `state.video` is `None`: every `/video-calls` route answers 503 `video_not_configured`, `/me` says `video_calls_enabled: false`, no button renders. A partial set panics at startup. No `${VAR:?}` for LiveKit in `docker-compose.yml`, `.release.yml`, `.hetzner.yml`, `.prod-hetzner.yml`; the `livekit` service exists only in `docker-compose.dev-hetzner.yml`. The migration only adds tables.
- **Who starts.** Only staff create calls. `Role::Patient` has no `video_calls.use` and never creates or ends a call.
- **Token.** HS256 JWT: `iss` = API key, `sub` = GMED user id, `nbf` = now, `exp` = now + 120 s, `video: { roomJoin: true, room, canPublish: true, canSubscribe: true, canPublishData: false, canPublishSources: ["camera","microphone","screen_share","screen_share_audio"] }`. No `name`, no `metadata`, no `roomAdmin`, no `roomRecord`. It appears only in the body of the join response: never in logs, realtime events, notifications, audit rows or URLs.
- **Room name.** `gmed-` + 32 random hex characters. Never sent to the browser outside the token, never in events.
- **Limits.** 6 people per call, ring 45 s on screen, call at most 4 h, 60 s grace after the last staff member left, reconcile every 60 s, unentered call closed after 5 min. LiveKit: `room.max_participants: 8`, `room.empty_timeout: 300`.
- **No third-party hosts.** The browser connects with `rtcConfig: { iceServers: [] }`; LiveKit runs with `rtc.use_external_ip: false` and an explicit node IP.
- **Realtime.** Event types `video_call.ringing`, `video_call.updated`, `video_call.ended`; `entity_type` `video_call`, `entity_id` = call id, `target_users` = the participants, payload exactly `{ "kind", "initiator_user_id" }`. The client always re-reads the call over HTTP; it never trusts an event for state.
- **Audit.** `audit::write_in_transaction(&mut tx, &audit::domain_event(..))` in the transaction that changes the state; actions `video_call_created`, `video_call_joined`, `video_call_declined`, `video_call_ended`, `video_call_participant_removed`; context holds ids and the reason only. No `INSERT INTO audit_log`. New server code lives in `crates/server/src/video/` (outside `routes/`, like `payments/`).
- **SQL.** Runtime `sqlx::query` only (no `query!`, so `.sqlx/` stays untouched).
- **Server tests.** `autotests = false`: the new file `crates/server/tests/video_calls_api.rs` must be added as `mod video_calls_api;` to `crates/server/tests/platform_ops_suite.rs` or it never runs. Run in WSL: `wsl.exe -d Ubuntu-24.04 -- bash scripts/ci-local.sh test -- video_calls_api` (unit tests: `… test -- video::`). Scripts that need Python (`scripts/generate_api_contracts.py`) also run in WSL.
- **Frontend checks** from `frontend/`: `npm run typecheck`, `npm test -- <file>`. Tests run in Node without a DOM (`renderToStaticMarkup`, pure stores). No full e2e run.
- **UI copy.** Console ru/de, portal de/ru/en/es, no Ukrainian. No helper texts. States in words; a button is icon-only only where there is no room, and then carries a tooltip. No coloured left stripes. Sentence case.
- **Data.** Synthetic data only in tests and fixtures. LiveKit webhook fixtures come from the Task 1 capture, not from the documentation.
- **No deploy, no `terraform apply`** before Task 12, and there only with the owner's go-ahead. Commit per task; push to `main` (`git push origin HEAD:main`, never force) once the task's checks pass.

## Review Focus

1. A parent login with two children is called about child B while child A is selected in the portal → the join works for child B and the notification is listed under child B. Test in Task 5 and Task 6.
2. A `video_call.ringing` event replayed up to 48 h later for a call that already ended → nothing rings. Test in Task 9.
3. A webhook is lost or the backend restarts mid-call → within one reconcile tick the presence is filled in and a call whose room is gone is closed; the patient is not left on «Ожидаем сотрудника GMED». Test in Task 7.
4. The caller moves between sections, a page crashes into the error boundary, or the person lands on `/legal` → the call goes on and «Выйти» stays reachable. Tests in Task 9 and Task 10.
5. The same person joins from a second device or reconnects fully: LiveKit reports the leave of the old connection, possibly after the join of the new one → the call stays open and the person stays «present»; a ringing call is not closed as missed under the caller. Test in Task 7.

---

### Task 1: Local probe (spike) — LiveKit behind `/livekit`, no foreign ICE hosts

Proves the three assumptions everything else stands on and captures real webhook payloads. Needs the owner's OK to download the LiveKit server binary (official GitHub release `livekit/livekit` v1.14.0, linux amd64) into WSL `~/gmed-video/`; verify it against the release's checksum file.

**Files:**
- Modify: `frontend/package.json`, `frontend/package-lock.json` (`livekit-client`), `frontend/vite.config.ts` (proxy `/livekit` → `http://127.0.0.1:7880`, `ws: true`, prefix stripped), `frontend/public/service-worker.js` (the fetch bypass next to `url.pathname.startsWith("/api/")` gets `/livekit/`)
- Create: `crates/server/tests/fixtures/livekit/participant_joined.json`, `participant_left.json`, `room_finished.json`, each next to `<name>.authorization.txt` (captured header value) and one `probe-key.txt` holding the probe-only key and secret
- Throwaway, not committed: `frontend/video-probe.html` + `frontend/src/video-probe.ts`, a token script and a webhook capture listener in the scratch directory

- [ ] Step 1: Run `livekit-server --config ~/gmed-video/livekit.yaml` with: `port: 7880`; `rtc: { tcp_port: 7881, udp_port: 7882, use_external_ip: false, node_ip: 127.0.0.1 }`; one key `probe` with the readable, obviously fake secret `probe-secret-not-a-real-key-0000000000`; `webhook: { api_key: <that key>, urls: [http://127.0.0.1:9777/hook] }`; `room: { max_participants: 8, empty_timeout: 300 }`. If `rtc.node_ip` is not a config key in this version, pass `--node-ip` and note it for Task 2.
- [ ] Step 2: Probe page connects `new Room()` to `ws://localhost:<vite port>/livekit` with `rtcConfig: { iceServers: [] }` and a token minted by the scratch script; two Chromium contexts with `--use-fake-ui-for-media-stream --use-fake-device-for-media-stream`.
- [ ] Step 3: Record pass/fail for each:
  (a) the signalling request path starts with `/livekit/rtc` and the connect succeeds through the proxy;
  (b) `getConfiguration().iceServers` of every `RTCPeerConnection` is `[]`, and `getStats()` shows no candidate with a host other than `127.0.0.1`;
  (c) each side receives the other's camera track, and a screen-share track published by one arrives at the other;
  (d) a second connect with the same identity disconnects the first; write down the order in which `participant_joined` of the new connection and `participant_left` of the old one arrive, and that each carries its own `participant.sid`;
  (e) the capture has `participant_joined`, `participant_left`, `room_finished` with an `Authorization` header → save as the fixtures (identities are synthetic UUIDs), plus the pair from (d) as `reconnect_joined.json` / `reconnect_left.json`;
  (f) `POST /twirp/livekit.RoomService/ListRooms`, `ListParticipants`, `RemoveParticipant`, `DeleteRoom` accept a JSON body with `Authorization: Bearer <token with roomAdmin/roomList/roomCreate>`; note the error body for an unknown room.
- [ ] Step 4: Write the six results into the spec under «Відеосервер та інфраструктура» as «Проба 1 (локально)». If (a) fails, stop: the fallback is the `rtc.<host>` subdomain and needs the owner. If (b) fails, stop and report.
- [ ] Step 5: Delete the throwaway files; `npm run typecheck`; commit `chore(video): livekit-client, /livekit dev proxy, captured webhook fixtures`.

### Task 2: Infrastructure files for DEV (nothing applied; run after Task 11)

**Files:**
- Modify: `docker-compose.dev-hetzner.yml`, `docker-compose.release.yml`, `Caddyfile`, `scripts/deploy-dev-current.sh`, `scripts/publish-dev-current.ps1`, `infra/terraform/environments/dev-hetzner/main.tf`, `.github/workflows/ci.yml`, `.env.example`

- [ ] Step 1: `docker-compose.dev-hetzner.yml`: service `livekit` — image `livekit/livekit-server:v1.14.0@sha256:<digest resolved now>`, `restart: unless-stopped`, ports `7881:7881/tcp` and `7882:7882/udp`, `cap_drop: [ALL]`, `security_opt: [no-new-privileges:true]`, default network, configuration passed whole in `LIVEKIT_CONFIG` (same keys as Task 1; `node_ip: ${GMED_LIVEKIT_NODE_IP:?}`, key `${GMED_LIVEKIT_API_KEY:?}: ${GMED_LIVEKIT_API_SECRET:?}`, webhook URL `http://backend:3000/api/v1/public/livekit/webhook`). No TURN, no Redis. Under `backend.environment`: `GMED_LIVEKIT_URL: "http://livekit:7880"`.
- [ ] Step 2: `docker-compose.release.yml`, backend environment: `GMED_LIVEKIT_URL: "${GMED_LIVEKIT_URL:-}"`, `GMED_LIVEKIT_API_KEY: "${GMED_LIVEKIT_API_KEY:-}"`, `GMED_LIVEKIT_API_SECRET: "${GMED_LIVEKIT_API_SECRET:-}"`. Document the three in `.env.example`.
- [ ] Step 3: `Caddyfile`: `Permissions-Policy` becomes `camera=(self), microphone=(self), display-capture=(self), geolocation=()`. Add `handle_path /livekit/* { reverse_proxy livekit:7880 }` and wrap the existing `reverse_proxy frontend:8080 { … }` in `handle { … }` so exactly one of the two answers. CSP stays as is (`connect-src 'self' wss://{host}` already covers it).
- [ ] Step 4: `scripts/deploy-dev-current.sh`, next to the generated service keys: when missing, `upsert_env GMED_LIVEKIT_API_KEY gmed-dev`, `upsert_env GMED_LIVEKIT_API_SECRET "$(openssl rand -hex 32)"`, and `GMED_LIVEKIT_NODE_IP` from `ip -4 -o route get 1.1.1.1` (the `src` address; no outside request). If that is empty or private (`10.`, `172.16–31.`, `192.168.`), print a warning and write `127.0.0.1`: the deploy of everything else must not fail because of video. After `up`, wait up to 60 s for `docker compose exec -T caddy wget -q --spider http://livekit:7880/`; on timeout print a warning and go on. Print `livekit` in the status list. `scripts/publish-dev-current.ps1`: the three variables get build-only placeholders next to `GMED_MT_API_KEY=build-only-placeholder`.
- [ ] Step 5: `infra/terraform/environments/dev-hetzner/main.tf`, module `firewall`: `extra_inbound_rules` with `{ description = "LiveKit ICE/TCP", protocol = "tcp", port = "7881", source_ips = ["0.0.0.0/0", "::/0"] }` and the same for `udp` `7882`. Not applied here.
- [ ] Step 6: `.github/workflows/ci.yml`, compose leg: dummy values for the three `:?` variables in every env block that renders `docker-compose.dev-hetzner.yml`; add a step `docker run --rm -v "$PWD/Caddyfile:/etc/caddy/Caddyfile:ro" -e CADDY_HOSTNAME=example.test -e ACME_EMAIL=ops@example.test caddy:2-alpine caddy validate --config /etc/caddy/Caddyfile`.
- [ ] Step 7: Verify: YAML of both compose files parses (`python3 -c "import yaml,sys; [yaml.safe_load(open(f)) for f in sys.argv[1:]]" …` in WSL); `bash -n scripts/deploy-dev-current.sh`; `terraform fmt -check` on the changed file where terraform is installed. The CI compose leg and the new `caddy validate` step are the gate after the push.
- [ ] Step 8: Commit `chore(video): LiveKit container for DEV, /livekit route, camera and microphone allowed for the own origin`.

### Task 3: `video` module — configuration, token, webhook signature, room client

**Files:**
- Create: `crates/server/src/video/mod.rs`, `crates/server/src/video/token.rs`, `crates/server/src/video/livekit.rs`
- Modify: `crates/server/src/lib.rs` (`pub mod video;`), `crates/server/src/config.rs`, `crates/server/src/state.rs`, `crates/server/src/main.rs`, `crates/server/src/routes/me.rs`
- Test: unit tests inside `config.rs`, `video/token.rs`, `video/livekit.rs`; `crates/server/tests/video_calls_api.rs` (+ `mod video_calls_api;` in `platform_ops_suite.rs`)

**Interfaces — Produces:**
- `config::VideoConfig { pub livekit_url: String, pub api_key: String, pub api_secret: SecretString }`; `Config.video: Option<VideoConfig>`; pure `fn video_config_from(url: Option<String>, key: Option<String>, secret: Option<String>) -> Result<Option<VideoConfig>, &'static str>` (all three or none; URL `http(s)://`; secret ≥ 32 characters). `Config::from_env` reads them with `env_text` (blank → `None`, which is what PROD gets from the shared compose file) and panics on `Err`.
- `video::VideoService::new(config: VideoConfig) -> Self` (own `reqwest::Client`, 5 s timeout) with:
  `fn join_token(&self, room: &str, user_id: Uuid, now: DateTime<Utc>) -> String`;
  `fn verify_webhook(&self, authorization: &str, body: &[u8], now: DateTime<Utc>) -> Result<(), WebhookAuthError>`;
  `async fn list_rooms(&self) -> Result<Vec<String>, LiveKitError>` (room names);
  `async fn list_participants(&self, room: &str) -> Result<Vec<RoomParticipant>, LiveKitError>` with `RoomParticipant { user_id: Uuid, session_id: String }` (LiveKit's participant `sid`; unknown room → empty; an identity that is not a UUID is skipped);
  `async fn remove_participant(&self, room: &str, user_id: Uuid) -> Result<(), LiveKitError>` and `async fn delete_room(&self, room: &str) -> Result<(), LiveKitError>` (unknown room or participant → `Ok`).
- `AppState.video: Option<Arc<VideoService>>`, builder `with_video(self, config: Option<VideoConfig>) -> Self`; `main.rs` passes `cfg.video`.
- `GET /me` adds `"video_calls_enabled": state.video.is_some()`.

Approach: the webhook check verifies the JWT in the `Authorization` value (optional `Bearer ` prefix; HS256, issuer = API key, `exp`/`nbf` against `now`) and compares its `sha256` claim with the base64 SHA-256 of the raw body in constant time. Room calls are Twirp JSON (`POST {livekit_url}/twirp/livekit.RoomService/<Method>`, `Content-Type: application/json`, bearer token with `roomAdmin` + `room`, `roomList` or `roomCreate`, 60 s lifetime); `reqwest` has no `json` feature here, so serialise with `serde_json::to_vec`.

- [ ] Step 1: Failing unit tests.
  `config.rs`: `video_config_needs_all_three_values_or_none`, `blank_livekit_values_mean_video_off`, `a_short_livekit_secret_is_refused`.
  `token.rs`: `join_token_carries_exactly_the_agreed_grants` (decode with the secret: `iss`, `sub`, `exp - nbf == 120`, the `video` object equals the Global Constraints value key for key, and there is no `name`/`metadata`); `the_captured_webhook_passes_with_the_probe_key` (fixtures of Task 1, `now` = the capture time); `a_changed_body_fails`; `a_wrong_secret_fails`; `an_expired_signature_fails`.
  `livekit.rs` against a fake Twirp server on `127.0.0.1:0` (pattern: `start_fake_mollie` in `tests/mollie_payments_api.rs`): `list_participants_returns_user_ids_and_session_ids`, `an_unknown_room_is_empty_not_an_error`, `delete_room_sends_the_room_create_grant`.
  `video_calls_api.rs`: `me_reports_video_calls_off_without_livekit`, `me_reports_video_calls_on_with_livekit`.
- [ ] Step 2: Run both commands of Global Constraints → FAIL.
- [ ] Step 3: Implement.
- [ ] Step 4: Re-run → PASS; `cargo fmt --all -- --check`; `cargo clippy -p gmed-server --locked -- -D warnings` (via `scripts/ci-local.sh clippy`).
- [ ] Step 5: Commit `feat(video): LiveKit tokens, webhook signature and room client behind optional configuration`.

### Task 4: Capability, tables, gates

**Files:**
- Create: `migrations/20261213200000_video_calls.sql`
- Modify: `crates/domain/src/access/capabilities.rs`, `docs/backlog/02_rbac-capability-snapshot.md` (regenerated), `docs/backlog/02_rbac-matrix_ua.md`, `frontend/src/lib/permissions.ts`, `frontend/src/lib/permissions.test.ts`, `frontend/src/lib/api/generated-contracts.ts` (regenerated), every other frontend file that pins a role's capability list (`grep -rl "chat\.use" frontend/src`: today also `role-cabinets.ts`, `staff-route-access.ts` and their tests and fixtures), `crates/server/src/auth/middleware.rs`, `crates/server/src/routes/realtime.rs`, `crates/server/src/routes/patient_portal_closure.rs`, `crates/server/src/routes/portal_subscription.rs`, `crates/server/src/audit.rs`

**Migration:**
- `video_calls`: `id UUID PK DEFAULT gen_random_uuid()`, `room_name TEXT NOT NULL UNIQUE`, `kind TEXT NOT NULL CHECK (kind IN ('direct','appointment'))`, `patient_id UUID REFERENCES patients(id) ON DELETE CASCADE`, `created_by UUID REFERENCES users(id) ON DELETE SET NULL`, `created_at TIMESTAMPTZ NOT NULL DEFAULT now()`, `staff_joined_at TIMESTAMPTZ`, `ended_at TIMESTAMPTZ`, `end_reason TEXT CHECK (end_reason IS NULL OR end_reason IN ('completed','ended_by_staff','staff_left','missed','declined','timeout','appointment_changed'))`, `CHECK ((ended_at IS NULL) = (end_reason IS NULL))`; partial index on `created_at WHERE ended_at IS NULL`; index on `patient_id`.
- `video_call_participants`: `call_id … ON DELETE CASCADE`, `user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE`, `invited_by UUID REFERENCES users(id) ON DELETE SET NULL`, `invited_at TIMESTAMPTZ NOT NULL DEFAULT now()`, `declined_at`, `invite_email_sent_at`, `PRIMARY KEY (call_id, user_id)`; index on `user_id`.
- `video_call_presence`: `id UUID PK`, `call_id … ON DELETE CASCADE`, `user_id … ON DELETE CASCADE`, `session_id TEXT NOT NULL` (LiveKit's participant `sid`), `joined_at TIMESTAMPTZ NOT NULL`, `left_at TIMESTAMPTZ`; unique `(call_id, session_id)`; index `(call_id, user_id) WHERE left_at IS NULL`. One row per connection, not per person: a person is «present» while any of their rows is open.
- User and patient foreign keys cascade or null on purpose: a call row must never block an erasure.

**Changes:**
- `Capability::VideoCallsUse => "video_calls.use"` right after `ChatUse`; add it to every role list that has `C::ChatUse`.
- `realtime_event_capabilities`: `"video_call" => &[C::VideoCallsUse]`.
- `can_receive_portal_event`: `"video_call"` joins `"privacy_request" | "feedback"` in the closed-cabinet exception (the server addresses a closed cabinet only after `cabinet_allows_direct_call`, Task 5).
- `patient_portal_closure::classify` `OPEN_ROOTS` and `portal_subscription::basic_path` roots: `"/video-calls"` (decision 15: no tariff; the handler checks the rest). `lead_portal_allows_path` stays unchanged.
- `audit::ROUTINE_READ_ROUTE_SUFFIXES`: `"/video-calls/active"`.

- [ ] Step 1: Failing tests. Domain: the snapshot test fails by itself after the enum change. `auth/middleware.rs` tests: `video_call_events_reach_only_roles_with_video_calls_use` (IT admin has `chat.use`, so it passes; patient passes by role). `patient_portal_closure.rs` tests: `video_call_paths_pass_a_closed_cabinet`. `portal_subscription.rs` tests: `video_call_paths_need_no_tariff`. `audit.rs` tests: `the_active_calls_read_is_routine`. Frontend `permissions.test.ts`: the role lists include `video_calls.use` wherever `chat.use` is.
- [ ] Step 2: Run → FAIL.
- [ ] Step 3: Implement; regenerate the snapshot (`cargo test -p gmed-domain regenerate_rbac_capability_snapshot -- --ignored`) and the contracts (`python3 scripts/generate_api_contracts.py`, both in WSL); add the `video_calls.use` row to the RBAC matrix (column «Комунікація»).
- [ ] Step 4: Run → PASS: `… ci-local.sh test -- rbac_capability_snapshot_is_current`, the four unit tests, `npm test -- src/lib/permissions.test.ts src/lib/role-cabinets.test.ts src/lib/staff-route-access.test.ts` (and any other test the grep shows), `python3 scripts/check_repo_hygiene.py`.
- [ ] Step 5: Commit `feat(video): video_calls.use, call tables and portal gates`.

### Task 5: Calls API and the who-may-talk rule

**Files:**
- Create: `crates/server/src/video/calls.rs` (router and handlers), `crates/server/src/video/access.rs`, `crates/server/src/video/lifecycle.rs`
- Modify: `crates/server/src/video/mod.rs` (`pub fn router() -> Router<AppState>`), `crates/server/src/routes/mod.rs` (merge next to `payments::router()`), `crates/server/src/routes/messages.rs` (`ensure_message_peer_write_access` and `load_active_peer` become `pub(crate)`; no behaviour change)
- Test: `crates/server/tests/video_calls_api.rs`

**Interfaces — Consumes:** `VideoService` (Task 3); `messages::ensure_message_peer_write_access(state, auth, peer_id, explicit_patient_id) -> Result<Option<Uuid>, Response>`; `patient_portal_closure::gate_for`.

**Interfaces — Produces:**
- Routes under `/api/v1/video-calls` (all behind the normal login):
  `POST /` body `{ "peer_user_id", "patient_id"? }` → 201 `CallView`, or 200 with the open direct call of the same two people and patient;
  `GET /active` → `{ "calls": [CallView] }` (open calls I take part in; a non-staff login sees a call only once `staff_joined_at` is set);
  `GET /{id}` → `CallView` (404 for a non-participant);
  `POST /{id}/join` → `{ "token", "call": CallView }`;
  `POST /{id}/leave` → 204; `POST /{id}/decline` → 204; `POST /{id}/end` → 204.
- `CallView`: `{ id, kind, state: "ringing"|"active"|"ended", end_reason, created_at, staff_joined_at, ended_at, patient_id, initiator_user_id, participants: [{ user_id, name, role, is_staff, state: "invited"|"present"|"declined"|"left" }], can_end }`. `active` = at least two people have a presence row; names and roles come from `users`, never from LiveKit.
- Error codes: 503 `video_not_configured`; 403 for a missing capability or a failed rule (the chat's own 403/422 responses pass through, including `patient_context_required`); 409 `video_call_ended`, `video_call_waiting_for_staff`, `video_call_full`.
- `access::counts_as_staff(role: Role) -> bool` (`role != Role::Patient`; decision 12).
- `access::cabinet_allows_direct_call(state: &AppState, patient_id: Uuid, staff_user_id: Uuid) -> Result<bool, Response>` (`gate_for(..).allows_id("chat", staff_user_id)`; decision 11).
- `access::participant_may_stay(state: &AppState, call: &CallRow, user_id: Uuid, role: Role) -> Result<bool, Response>`: the user is active and has a non-revoked session family; then the chat rule towards the other party, run through a synthetic `AuthUser { user_id, role, selected_patient_id: call.patient_id, family_id: Uuid::nil(), access_token_jti: Uuid::nil(), access_token_expires_at: now }` (precedent: `document_signatures/progress.rs:62`), must resolve the call's own `patient_id`; then `cabinet_allows_direct_call` for the staff side. Used by `join` and by the reconciler (Task 7).
- `lifecycle::close_call_in_tx(tx, call_id, reason: EndReason, actor: Option<Uuid>) -> Result<bool, sqlx::Error>` (false when already closed; closes open presence rows; writes `video_call_ended`), `lifecycle::record_join(state, call_id, user_id, session_id: &str, at)` (idempotent per `session_id`), `lifecycle::record_leave(state, call_id, user_id, session_id: Option<&str>, at) -> Result<LeaveOutcome, sqlx::Error>` (closes that one connection; `None`, from `POST /leave`, closes all of the user's connections; only when the user has no open connection left, a direct call that nobody else ever entered is closed as `missed` at once), `lifecycle::after_close(state, call: &CallRow)` (deletes the LiveKit room; Task 6 adds the notices).

Rules the handlers apply: `POST /` requires `VideoCallsUse`, then `ensure_message_peer_write_access` (peer exists, chat rule, patient resolved, Art. 18), then `cabinet_allows_direct_call` when a patient is resolved. `join` re-runs `participant_may_stay`, refuses a non-staff login while `staff_joined_at IS NULL`, refuses when 6 others are present, sets `staff_joined_at` on the first staff join, clears the caller's own `declined_at`. `decline` is for an invitee who is not present; in a direct call it closes the call as `declined`. `end` is for staff participants only → `ended_by_staff`.

- [ ] Step 1: Failing tests (fake LiveKit as in Task 3; helpers `seed_user`, `seed_patient`, `seed_patient_assignment`, `bearer` copied from `messages_portal_api.rs`):
  `routes_answer_503_when_video_is_not_configured`;
  `a_manager_calls_an_assigned_patient_and_both_get_tokens` (patient join before the manager → 409 `video_call_waiting_for_staff`; after → 200; both tokens decode to their own user id and the same room);
  `a_patient_cannot_create_or_end_a_call`;
  `staff_without_a_shared_patient_cannot_call_the_patient`;
  `it_admin_may_call_the_ceo_but_not_an_interpreter`;
  `a_closed_cabinet_refuses_the_call_unless_the_chat_with_the_caller_is_kept`;
  `a_restricted_patient_record_refuses_the_call`;
  `a_second_call_to_the_same_person_returns_the_open_one`;
  `a_stranger_gets_404_and_no_token`;
  `a_parent_of_two_children_joins_the_call_about_the_child_not_selected` (Review Focus 1: `x-patient-id` of child A, call about child B → 200; a call about a child whose assignment is revoked → 403);
  `join_is_refused_after_the_assignment_is_revoked`;
  `decline_closes_a_ringing_call_as_declined`;
  `leaving_a_call_nobody_answered_closes_it_as_missed`;
  `staff_end_closes_the_call_and_deletes_the_room`;
  `each_state_change_writes_one_audit_row_and_none_holds_the_token_or_room`.
  Unit test in `access.rs`: `the_seventh_person_finds_the_room_full` on `fn room_has_space(present_others: usize) -> bool`.
- [ ] Step 2: Run → FAIL. Step 3: Implement. Step 4: Run → PASS, fmt, clippy.
- [ ] Step 5: Commit `feat(video): direct calls between chat partners with per-join access checks`.

### Task 6: Ring — events, notifications, invitation e-mail

**Files:**
- Create: `crates/server/src/video/notify.rs`
- Modify: `crates/server/src/video/calls.rs`, `crates/server/src/video/lifecycle.rs`, `crates/server/src/mail/templates.rs`
- Test: `crates/server/tests/video_calls_api.rs`, unit tests in `mail/templates.rs`

**Interfaces — Produces:**
- `notify::ring(state: &AppState, call_id: Uuid, joiner: Uuid)` — called after the commit of the first staff join: `video_call.ringing` to invitees who are not present; one `user_notifications` row per invitee, kind `video_call_invite`, `params` `{ "caller_name" }`, `entity_type` `video_call`, `entity_id` = call id, and for a `Role::Patient` recipient `patient_id` = the call's patient set explicitly; `publish_notification_event`; for `Role::Patient` invitees one e-mail per call (`invite_email_sent_at`), sent in a spawned task.
- `notify::changed(state, call_id)` → `video_call.updated` to all participants (after join, leave, decline, webhook presence).
- `notify::closed(state, call: &CallRow)` → `video_call.ended`; deletes the call's `video_call_invite` rows; for `missed`, a `video_call_missed` row (same fields) for each invitee who never entered.
- `templates::video_call_invite(email: &VideoCallInviteEmail<'_>) -> RenderedEmail` with `VideoCallInviteEmail { language: MailLanguage, recipient_name: &str, inviter_name: &str, call_url: &str, agency: &AgencyIdentity, logo_url: Option<&str> }`. Subjects: «Einladung zum Videoanruf» / «Video call invitation» / «Приглашение на видеозвонок». Body: the greeting of `portal_login`, one line («{inviter_name} (GMED) приглашает вас на видеозвонок.» and its de/en forms), one button («Открыть звонок» / «Anruf öffnen» / «Open call») to `{console_url}/call/{id}`, the agency footer. No patient name, no subject of the call. Idempotency key `video-call-invite:{call_id}:{user_id}`; language from `users.preferred_language` (what the portal's language switch saves through `PUT /me/profile`) via `MailLanguage::from_code`, German when it has none; without `console_url` or a mailer the e-mail is skipped and logged.

- [ ] Step 1: Failing tests:
  `the_ring_goes_out_when_staff_joins_not_when_the_call_is_created` (read `realtime_events`: one `video_call.ringing` targeted at the invitee only);
  `no_event_or_notification_holds_a_token_or_room_name`;
  `the_parents_notification_is_listed_under_the_calls_child_only` (Review Focus 1: `GET /notifications` with each child's `x-patient-id`);
  `a_closed_cabinet_with_the_kept_chat_still_gets_the_ring_event`;
  `the_invitation_email_is_sent_once_per_call` (fake mail API: `start_fake_mail_api` in `tests/lead_portal_login_email_api.rs`);
  `a_failing_mail_api_does_not_fail_the_join`;
  `a_colleague_gets_the_ring_and_no_email`;
  `an_unanswered_call_leaves_one_missed_notification_and_no_invitation`.
  `templates.rs`: `video_call_invite_names_the_inviter_and_links_the_call` for de, en, ru.
- [ ] Step 2: Run → FAIL. Step 3: Implement. Step 4: Run → PASS, fmt, clippy.
- [ ] Step 5: Commit `feat(video): ring event, bell notification and invitation e-mail`.

### Task 7: LiveKit webhook and the reconciler

**Files:**
- Create: `crates/server/src/video/webhook.rs`, `crates/server/src/video/reconcile.rs`
- Modify: `crates/server/src/video/mod.rs` (`pub fn public_webhook_router() -> Router<AppState>`), `crates/server/src/lib.rs` (merge it wrapped in `rate_limit::apply_general`, beside `payment_webhook_public`), `crates/server/src/main.rs` (`video::reconcile::spawn(app_state.clone())`)
- Test: `crates/server/tests/video_calls_api.rs`

**Interfaces — Produces:**
- `POST /api/v1/public/livekit/webhook`: `DefaultBodyLimit::max(64 * 1024)`; extracts `HeaderMap` and raw `Bytes`; `verify_webhook` on the raw bytes before any parsing; 401 on failure; 503 when video is off; a body it cannot read or a room it does not know → 200 unchanged. Handles `participant_joined` → `record_join` + `notify::changed`; `participant_left` and `participant_connection_aborted` → `record_leave` + `notify::changed` (or the close path); `room_finished` → close as `completed` when two people were present, else `missed`. Never logs the body or the header. It sits outside `require_auth`, so the IP allow-list and maintenance mode do not apply; the general per-IP limiter (600) is wide enough for one LiveKit container.
- `reconcile::spawn(state: AppState)` (first run after 30 s, then every 60 s; no-op while `state.video` is `None`) and `pub async fn reconcile_open_calls(state: &AppState, now: DateTime<Utc>) -> ReconcileOutcome`. Per open call, in this order: (1) `created_at` older than 4 h → `timeout`; (2) `staff_joined_at IS NULL` and older than 5 min → `missed`, no notices; (3) started, older than 2 min and its room is not in `list_rooms` → `completed` or `missed` as above; (4) presence rows made equal to `list_participants`, by `session_id`; (5) each present participant failing `participant_may_stay` → `remove_participant`, presence closed, audit `video_call_participant_removed`, `notify::changed`; (6) started, no staff present and the last staff `left_at` older than 60 s → `staff_left`. Last: every LiveKit room named `gmed-…` that belongs to no open call is deleted. A LiveKit error skips the tick and is logged without a room name.

- [ ] Step 1: Failing tests (webhook bodies signed in the test with the fake secret; a fake LiveKit whose rooms the test sets):
  `a_signed_webhook_records_presence_and_makes_the_call_active`;
  `a_tampered_webhook_gets_401_and_changes_nothing`;
  `an_unknown_room_answers_200`;
  `the_webhook_needs_no_login`;
  `a_lost_join_webhook_is_filled_in_by_the_reconciler` and `a_call_whose_room_is_gone_is_closed` (Review Focus 3);
  `a_late_leave_of_a_replaced_connection_keeps_the_person_present_and_the_call_open` (Review Focus 5; the `reconnect_*` fixtures in the captured order, on a ringing call);
  `a_participant_whose_assignment_was_revoked_is_removed`, `…whose_cabinet_was_closed…`, `…whose_account_was_disabled…`;
  `a_room_without_an_open_call_is_deleted`;
  `the_call_ends_60_seconds_after_the_last_staff_member_left` (not at 59 s);
  `a_call_older_than_4_hours_is_closed_as_timeout`;
  `a_call_nobody_entered_is_closed_without_a_missed_notice`;
  `a_livekit_outage_leaves_the_call_open_for_the_next_tick`.
- [ ] Step 2: Run → FAIL. Step 3: Implement. Step 4: Run → PASS, fmt, clippy, `python3 scripts/check_repo_hygiene.py`.
- [ ] Step 5: Commit `feat(video): presence from LiveKit webhooks and a one-minute reconciler`.

### Task 8: Erasure and Art. 15 export

**Files:**
- Create: `crates/server/src/video/privacy.rs`
- Modify: `crates/server/src/routes/admin_compliance.rs` (`anonymize_patient_record_in_tx`, beside its call of `erase_patient_relations_in_tx`; `build_patient_export_payload`; `narrow_export_for_patient`)
- Test: the existing compliance test file that covers `anonymize_patient_record_in_tx` (`crates/server/tests/admin_compliance_api.rs`)

**Interfaces — Produces:** `privacy::delete_patient_calls_in_tx(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, patient_id: Uuid) -> Result<u64, sqlx::Error>`; `privacy::export_patient_calls(db: &PgPool, patient_id: Uuid) -> Result<Value, sqlx::Error>` → `[{ created_at, staff_joined_at, ended_at, end_reason, participants: [{ role, joined_at, left_at }] }]` (roles, no staff names, no room name). Export key `"video_calls"`, present in the staff and the portal copy.

- [ ] Step 1: Failing tests: `anonymising_a_patient_deletes_the_patients_video_calls` (participants and presence go with them; a colleague call of the same staff member stays); `the_patient_export_lists_video_calls_without_room_names_or_staff_names` (both audiences).
- [ ] Step 2: Run → FAIL. Step 3: Implement. Step 4: Run → PASS.
- [ ] Step 5: Commit `feat(video): call records leave with the patient and appear in the data export`.

### Task 9: Browser core — API, call store, activity, tab claim

**Files:**
- Create: `frontend/src/lib/video-call/api.ts`, `call-store.ts`, `call-store.test.ts`, `livekit-room.ts`, `livekit-room.test.ts`, `tab-claim.ts`
- Modify: `frontend/src/lib/idle-logout.ts` (+ its test), the user type in `frontend/src/lib/auth.tsx` (`video_calls_enabled?: boolean`)

**Interfaces — Produces:**
- `api.ts`: types `VideoCall`, `VideoCallParticipant` mirroring `CallView`; `fetchActiveVideoCalls()`, `fetchVideoCall(id)`, `createVideoCall({ peerUserId, patientId })`, `joinVideoCall(id): Promise<{ token: string; call: VideoCall }>`, `leaveVideoCall(id)`, `declineVideoCall(id)`, `endVideoCall(id)` (all through `apiFetch`); `livekitUrl(loc: Pick<Location, "protocol" | "host">): string` → `wss://<host>/livekit` (`ws://` on http).
- `livekit-room.ts`: `interface CallRoom { connect(url: string, token: string): Promise<void>; disconnect(): Promise<void>; setMicrophone(on: boolean, deviceId?: string): Promise<void>; setCamera(on: boolean, deviceId?: string): Promise<void>; setScreenShare(on: boolean): Promise<void>; onEvent(listener: (event: CallRoomEvent) => void): () => void; attach(trackKey: string, element: HTMLMediaElement): () => void }`; `CallRoomEvent` = `tracks` (full tile list) | `connection` (`connected` | `reconnecting` | `disconnected` with a reason) | `local` (`micOn`, `camOn`, `sharing`); `connectOptions(): { rtcConfig: { iceServers: [] } }`; `createLivekitRoom(): Promise<CallRoom>` loads `livekit-client` with a dynamic `import()`. `CallRoom` also has `switchDevice(kind: "camera" | "microphone", deviceId: string): Promise<void>` and `startAudio(): Promise<void>`, and `CallRoomEvent` has `audio` (`blocked: boolean`, from the browser's autoplay block). Outside a room: `type CallDevice = { id: string; label: string }`; `listCallDevices(): Promise<{ cameras: CallDevice[]; microphones: CallDevice[] }>`; `openCameraPreview(deviceId?: string): Promise<{ attach(element: HTMLVideoElement): () => void; stop(): void }>` (the pre-join picture, before any room exists); `canShareScreen(): boolean` (false where `navigator.mediaDevices.getDisplayMedia` is missing, as on phones).
- `tab-claim.ts`: `createTabClaim(channelName?: string): { claim(callId: string): void; release(callId: string): void; onClaimed(listener: (callId: string) => void): () => void }` over `BroadcastChannel` (no-op where it is missing).
- `call-store.ts`: `createVideoCallStore(deps: { api; createRoom: () => Promise<CallRoom>; now: () => number; setTimer; clearTimer; claim; markActivity: () => void; me: () => { id: string; isStaff: boolean } | null })` returning `{ getSnapshot, subscribe, refresh(), onRealtimeEvent(callId), startCall(input), openPrejoin(callId), enter({ mic, cam, micDeviceId?, camDeviceId? }), decline(callId), toggleMic(), toggleCam(), toggleScreenShare(), loadDevices(), switchDevice(kind, deviceId), enableAudio(), setView(view), leave(), endForAll(), reset() }` (the dependencies also carry `listCallDevices` and `canShareScreen`).
  Snapshot: `{ phase: "idle"|"prejoin"|"connecting"|"connected"|"reconnecting"; view: "panel"|"expanded"; call: VideoCall | null; waitingForStaff: boolean; incoming: VideoCall[]; resumable: VideoCall | null; micOn; camOn; sharing; canShareScreen: boolean; audioBlocked: boolean; devices: { cameras: CallDevice[]; microphones: CallDevice[] }; tiles: CallTile[]; connectedAt: number | null; error: "device_denied"|"connect_failed"|"call_full"|null; notice: { kind: "declined"|"ended"|"staff_left"; name?: string } | null }`; `CallTile = { key, userId, name, role, isLocal, kind: "camera"|"screen", micOn, camOn }`, a remote screen tile sorted first.
- `idle-logout.ts`: `export function markUserActivity(now: number = Date.now()): void` (same effect as a pointer event for every tracker of this browser).

Store rules: every event leads to `refresh()`; `incoming` = calls in state `ringing` where I am invited, not declined, not claimed by another tab, and first seen less than 45 s ago (the call stays joinable through the notification); a call I am `present` in or was connected to before a reload, while `phase` is `idle`, is `resumable`; `enter` on 409 `video_call_waiting_for_staff` sets `waitingForStaff` and retries when a refresh shows `staff_joined_at`; `setView` and anything outside `leave`/`endForAll`/`reset`/a server-side end never call `disconnect`; while `connected`, `markActivity` runs every 60 s; `reset()` (logout) disconnects and clears everything.

- [ ] Step 1: Failing tests.
  `call-store.test.ts`: `a_replayed_ring_for_an_ended_call_shows_nothing` (Review Focus 2); `the_ring_leaves_the_screen_after_45_seconds`; `answering_in_one_tab_hides_the_ring_in_the_others`; `a_patient_waits_and_enters_once_staff_joined`; `changing_the_view_never_disconnects` (Review Focus 4); `an_open_call_is_offered_again_after_a_reload`; `leave_disconnects_and_tells_the_server`; `reset_on_logout_disconnects`; `a_connected_call_marks_activity_every_minute`; `a_remote_screen_share_is_the_first_tile`; `a_refused_camera_still_allows_microphone_only`; `a_decline_from_the_other_side_ends_with_a_named_notice`; `a_full_room_is_reported_as_call_full`; `devices_are_listed_for_the_prejoin_and_switchable_in_the_call`; `blocked_audio_is_flagged_and_cleared_by_enable_audio`; `screen_sharing_is_off_where_the_browser_has_none`.
  `livekit-room.test.ts`: `the_room_connects_with_an_empty_ice_server_list`.
  idle-logout test: `mark_user_activity_resets_the_idle_clock`.
- [ ] Step 2: `npm test -- src/lib/video-call src/lib/idle-logout.test.ts` → FAIL. Step 3: Implement. Step 4: → PASS; `npm run typecheck`.
- [ ] Step 5: Commit `feat(video): browser call store over livekit-client`.

### Task 10: The call on screen

**Files:**
- Create in `frontend/src/components/video-call/`: `video-call-provider.tsx`, `video-call-layer.tsx`, `video-call-header-panel.tsx`, `video-call-mini-window.tsx`, `video-call-overlay.tsx`, `video-call-prejoin.tsx`, `incoming-video-call.tsx`, `track-view.tsx`, `call-link-page.tsx`, and `*.test.tsx` for panel, mini window, overlay, pre-join, incoming card
- Create: `frontend/src/lib/video-call/texts.ts` (`videoCallTexts(lang: "de" | "ru" | "en" | "es")`, one typed object per language with the keys of the copy table below; the console reads `useLang()`, the portal `usePortalLang()`), `texts.test.ts`
- Modify: `frontend/src/App.tsx`, `frontend/src/components/topbar.tsx`, `frontend/src/components/topbar-data.ts` (+ test), `frontend/src/lib/staff-route-access.ts` (route `/call/:id` open to every signed-in role)

**Interfaces — Consumes:** Task 9. **Produces:** `VideoCallProvider`, `useVideoCall(): { snapshot: VideoCallSnapshot; actions: VideoCallStore; enabled: boolean }`.

Placement:
- `App.tsx`, `AppRootLayout`: `<VideoCallProvider>` directly inside `<RealtimeProvider>`; `<VideoCallLayer />` is its child next to, not inside, `<RouteErrorBoundary>`. The layer renders the hidden audio elements of all remote microphone tracks, the mini window, the overlay, the pre-join dialog and the incoming card.
- `enabled` = `user.video_calls_enabled` and not `isNativeRuntime()` and not `isLeadPortalUser(user)`. When disabled the provider makes no request. On user change to `null` it calls `reset()`. It calls `refresh()` once after sign-in and forwards `useRealtimeSubscription(["video_call.ringing", "video_call.updated", "video_call.ended"], …)` to `onRealtimeEvent`.
- `topbar.tsx`: `<VideoCallHeaderPanel />` is the first item of the right-hand group (before the release widget), for console, portal and lead cabinet alike.
- Route `/call/:id` under `<AppLayout>`: calls `openPrejoin(id)` and replaces the location with `/`; an ended or unknown call shows the toast «Звонок завершён».
- `notificationHrefForRole`: `entity_type === "video_call"` → `/call/<entity_id>` for the patient and for staff; `localizedNotificationCopy` words `video_call_invite` and `video_call_missed` from `params.caller_name` (follow `mollie_payment_attention` and its test; the portal languages go where the portal words its own notices).

Behaviour:
- Header panel, connected: `● <other person's name> <mm:ss> [Микрофон][Камера][Экран][Развернуть][Выйти]`; ringing out: name + «Вызов…» + [Выйти]; while sharing: «Вы показываете экран» + [Остановить показ] replace [Экран]; `resumable`: the single button «Вернуться в звонок». From `lg` up the buttons carry text; below, icons with a tooltip; below `sm` only name, timer, [Развернуть], [Выйти]. A muted microphone or camera is named in the button's label, not only by the icon.
- Mini window: fixed bottom right (above the patient tab bar), 240 × 135, the first tile (remote screen, else remote camera, else initials), buttons «Развернуть» and «Выйти»; hidden while expanded. It renders whenever `phase` is `connected` or `reconnecting`, also where there is no top bar.
- Overlay (`view: "expanded"`): tiles with name and role; a tile says «Микрофон выключен» / «Камера выключена» in words; controls «Микрофон», «Камера», «Экран», «Устройства», «Завершить для всех» (only when `call.can_end`), «Выйти», «Свернуть»; own tile labelled «Вы». On a phone a call opens expanded.
- Pre-join dialog: camera preview, selects «Камера» and «Микрофон», primary button «Войти в звонок»; for a non-staff login the line «Ожидаем сотрудника GMED» and a disabled button while `waitingForStaff`; `device_denied` → the error line and «Повторить», entering with the microphone only stays possible.
- Incoming card (top right, above the page): title «Видеозвонок», caller name and role, «Ответить» (primary) and «Отклонить». «Ответить» claims the call for this tab and opens the pre-join dialog.
- «Экран» is absent everywhere when `canShareScreen` is false. While `audioBlocked`, the panel, the mini window and the overlay show the button «Включить звук» (likely on iPhone Safari). «Устройства» lists `devices` and calls `switchDevice`.

Copy (ru | de; en and es for the portal carry the same meaning, sentence case, formal address):

| key | ru | de |
|---|---|---|
| call | Видеозвонок | Videoanruf |
| call_with_gmed | Видеозвонок с GMED | Videoanruf mit GMED |
| answer / decline | Ответить / Отклонить | Annehmen / Ablehnen |
| mic / camera / screen | Микрофон / Камера / Экран | Mikrofon / Kamera / Bildschirm |
| mic_off / camera_off | Микрофон выключен / Камера выключена | Mikrofon aus / Kamera aus |
| devices | Устройства | Geräte |
| enable_audio | Включить звук | Ton einschalten |
| expand / collapse | Развернуть / Свернуть | Vergrößern / Verkleinern |
| leave / end_for_all | Выйти / Завершить для всех | Verlassen / Für alle beenden |
| sharing / stop_sharing | Вы показываете экран / Остановить показ | Sie teilen Ihren Bildschirm / Teilen beenden |
| calling | Вызов… | Wird angerufen … |
| waiting_staff | Ожидаем сотрудника GMED | Wir warten auf GMED |
| enter / retry | Войти в звонок / Повторить | Anruf beitreten / Erneut versuchen |
| you | Вы | Sie |
| return | Вернуться в звонок | Zum Anruf zurück |
| declined | {name}: звонок отклонён | {name} hat den Anruf abgelehnt |
| ended / staff_left | Звонок завершён / Сотрудник GMED вышел из звонка | Anruf beendet / GMED hat den Anruf verlassen |
| reconnecting | Соединение восстанавливается | Verbindung wird wiederhergestellt |
| device_denied | Браузер не дал доступ к камере или микрофону | Der Browser hat keinen Zugriff auf Kamera oder Mikrofon erlaubt |
| connect_failed | Не удалось подключиться к звонку | Verbindung zum Anruf fehlgeschlagen |
| call_full | В звонке уже 6 участников | Im Anruf sind bereits 6 Teilnehmer |
| notif_invite | Приглашение на видеозвонок: {caller} | Einladung zum Videoanruf: {caller} |
| notif_missed | Пропущенный видеозвонок от {caller} | Verpasster Videoanruf von {caller} |

- [ ] Step 1: Failing tests (`renderToStaticMarkup` with a fixed snapshot): `texts.test.ts`: `every_language_has_every_key_and_none_is_empty`; `the_header_panel_names_a_muted_microphone_in_words`; `the_header_panel_offers_return_for_a_resumable_call`; `the_mini_window_always_has_leave` (Review Focus 4); `the_overlay_shows_end_for_all_only_with_can_end`; `the_prejoin_of_a_patient_waits_for_staff`; `a_refused_device_shows_the_error_and_retry`; `the_incoming_card_offers_answer_and_decline`; `blocked_audio_shows_enable_audio_in_panel_and_mini_window`; `there_is_no_screen_button_without_screen_capture`; `topbar-data.test.ts`: `a_video_call_notice_opens_the_call_link_for_staff_and_patient`, `video_call_notices_are_worded_from_the_caller_name`.
- [ ] Step 2: `npm test -- src/components/video-call src/components/topbar-data.test.ts` → FAIL. Step 3: Implement with the kit in `frontend/src/components/ui/` and `lucide-react` icons, per `docs/design-system/gmed-interface.md`. Step 4: → PASS; `npm run typecheck`; `npm run lint`.
- [ ] Step 5: Commit `feat(video): call panel in the header, mini window, expanded view and incoming call`.

### Task 11: «Видеозвонок» in the chat and one two-browser run

**Files:**
- Modify: `frontend/src/pages/chat/page.tsx` (conversation header, right-hand side)
- Create: `frontend/tests/e2e-live/video-call.spec.ts` (the folder of `playwright.live.config.ts`; the ordinary e2e run never picks it up)

- [ ] Step 1: Button «Видеозвонок» (filled, small, `Video` icon) in the chat header when `enabled`, the viewer has `video_calls.use` and a conversation is open; it calls `startCall({ peerUserId: activePeer.id, patientId: effectivePatientId ?? null })` and is disabled while `phase !== "idle"`. The portal chat gets no button. A 422 `patient_context_required` shows the chat's existing «select the patient» message.
- [ ] Step 2: Local stack: the WSL backend with the three LiveKit variables, the Task 1 LiveKit with its webhook URL pointed at that backend, Vite. The run writes data: before it, confirm that `PLAYWRIGHT_LIVE_BASE_URL` (default `http://127.0.0.1:4174`) is a Vite whose `VITE_PROXY_TARGET` is that local backend, never DEV. Spec, Chromium with `--use-fake-ui-for-media-stream --use-fake-device-for-media-stream --auto-select-desktop-capture-source="Entire screen"`, two contexts (a seeded manager and that manager's assigned synthetic patient): the manager starts the call from the chat; the patient answers the incoming card; each side has a remote `<video>` with `videoWidth > 0`; the manager opens `/patients` and the header panel and the patient's video stay; the manager presses «Экран» and the patient gets a screen tile; the manager presses «Выйти»; both return to idle and `GET /video-calls/active` is empty.
- [ ] Step 3: `npm run typecheck`; `npx playwright test -c playwright.live.config.ts video-call` → PASS. Screenshot of the header panel during the call for the owner.
- [ ] Step 4: Commit `feat(video): start a video call from the chat`.

### Task 12: DEV (each step needs the owner's go-ahead) and documentation

**Files:**
- Modify: `docs/00_source-of-truth_ua.md` (row in «Зафіксовані зміни scope», 13.12.2026), `docs/README.md`
- Create: `docs/architecture/video-calls_ua.md` (how it is built: parts, call states, limits, the «Проба» results)

- [ ] Step 1: Documentation; check the links; commit `docs(video): scope change and architecture note`; push; wait for CI on `main`.
- [ ] Step 2: With the owner's go-ahead: `terraform plan` for `infra/terraform/environments/dev-hetzner` must show exactly the two new inbound rules; apply.
- [ ] Step 3: With the owner's go-ahead: `scripts/publish-dev-current.ps1 -CommittedOnly -LocalImages`.
- [ ] Step 4: DEV probe, recorded in the architecture note as «Проба 2 (DEV)»: the WebSocket at `https://console-dev.gmed-health.com/livekit/rtc/v1` connects (other `/livekit/*` paths answer 404); a call manager ↔ synthetic patient in Chrome and Firefox; the peer connection's ICE server list is empty and every remote candidate is the DEV address on 7882/udp or 7881/tcp; `Permissions-Policy` on the app shell as in Task 2, also on a second load with the service worker active; a phone on mobile data (iPhone Safari, Android Chrome) joins as the patient — the owner's hands are needed here; navigation and screen sharing as in Task 11.
- [ ] Step 5: Report to the owner what was verified and what was not; plan 2 starts after their review.
