# Mollie online payment Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Patients pay an issued GMED invoice online through Mollie from «Мои счета» or via a QR code on the invoice PDF; the payment is booked on the invoice automatically.

**Architecture:** Mollie Payments API with hosted checkout. The server computes the amount, creates the Mollie payment, and books it from a webhook (or a status poll on return) by re-fetching the payment with our key and calling the existing `record_invoice_payment_tx`. The key is entered on `/admin/api-connections` (new tab), stored encrypted like the mail connection.

**Tech Stack:** Rust/axum/sqlx (server), `reqwest` (Mollie HTTP), `qrcode` crate (matrix only) + `printpdf` (drawing), React/TS (frontend).

**Spec:** `docs/superpowers/specs/2026-11-28-mollie-payments-design.md`

## Global Constraints

- Amount is always the server's `advance_application::invoice_amount_to_pay`, never the client's; full amount only, rounded to cents, sent as Mollie string `"123.45"` with the invoice currency.
- `payment_method = 'mollie'`, `payment_reference = <tr_…>`, `received_on` = `paidAt` converted to Europe/Berlin date (`app_time`).
- Key never returned by any API; stored via `state.message_keys` like `crates/server/src/mail/connection.rs`; admin endpoints use `Capability::AdminSignatures`.
- Mollie API base: env `GMED_MOLLIE_API_URL`, default `https://api.mollie.com/v2`. Webhook URL: `<console_url>/api/public/mollie/webhook`; redirect URL: `<console_url>/invoices?invoice=<id>&mollie=<our payment id>` (portal) or `<console_url>/pay/<token>?done=1` (QR link). If `console_url` is absent, Mollie is reported as not usable.
- A webhook with an unknown id answers 200 and changes nothing (Mollie requirement; also no oracle).
- Public `/pay/{token}` shows only invoice number, amount to pay, currency and state. No names, lines, or medical data.
- Every save/disconnect/test of the key and every booked Mollie payment writes an audit row (existing `audit` module).
- UI copy in the portal languages already used by `portal-invoices-page.tsx`; staff UI ru/de. No explanatory helper texts (owner 2026-11-15).
- Dates shown DD.MM.YYYY.

## Review Focus

1. Webhook arrives twice or concurrently with the return-page poll → payment booked exactly once (unique `mollie_payments.payment_transaction_id`, row `FOR UPDATE`). Test in Task 3.
2. Amount to pay changed between checkout start and `paid` (staff booked a transfer meanwhile) → book the Mollie amount anyway; overpayment handled as existing overpayment (`accept_overpayment: true`). Test in Task 3.
3. Patient starts a payment for another patient's invoice or a third-party/other-parent invoice → 404 / 409, no Mollie call. Test in Task 3.
4. Pay link token of a paid, cancelled or credited invoice → page says so, POST refuses with 409. Test in Task 4.
5. Mollie disconnected after a PDF with QR was issued → `/pay/{token}` shows «Online-Zahlung derzeit nicht verfügbar», no 500. Test in Task 4.

---

### Task 1: Migration and Mollie connection (key form backend)

**Files:**
- Create: `migrations/20261128120000_mollie_payments.sql`
- Create: `crates/server/src/payments/mod.rs`, `crates/server/src/payments/mollie_client.rs`, `crates/server/src/payments/mollie_connection.rs`
- Modify: `crates/server/src/lib.rs` (module), `crates/server/src/state.rs` (cache field like `mail_connection_cache`), `crates/server/src/config.rs` (`mollie_api_url`), router registration where `mail::connection::router()` is merged
- Test: `crates/server/tests/mollie_payments_api.rs`

**Migration contents:**
- `mollie_provider_connection` singleton: same columns as `mail_provider_connection` (`singleton`, `revision`, `enabled`, `ciphertext`, `nonce`, `key_id`, `updated_by`, `updated_at`) plus `mode TEXT CHECK (mode IN ('test','live'))`.
- `mollie_payments`: `id UUID PK`, `invoice_id UUID NOT NULL REFERENCES invoices`, `mollie_id TEXT UNIQUE NOT NULL`, `amount_gross NUMERIC(14,2) NOT NULL`, `currency TEXT NOT NULL`, `status TEXT NOT NULL`, `checkout_url TEXT`, `source TEXT CHECK (source IN ('portal','pay_link'))`, `created_by UUID NULL REFERENCES users`, `created_at`, `paid_at`, `payment_transaction_id UUID UNIQUE NULL REFERENCES invoice_payment_transactions`.
- `invoice_pay_links`: `invoice_id UUID PK REFERENCES invoices`, `token_hash BYTEA UNIQUE NOT NULL` (SHA-256), `created_at`.
- Extend `invoice_payment_transactions_payment_method_check` with `'mollie'` (copy list from `20260927143102`). Grep SQL functions/triggers and Rust `match` on `payment_method` (accounting entries, DATEV export, labels) and map `'mollie'` like `'card'`.

**Interfaces — Produces:**
- `payments::mollie_client::MollieClient { new(api_url: String, key: SecretString) }` with
  `async fn create_payment(&self, req: &CreatePayment) -> Result<MolliePayment, MollieError>`,
  `async fn get_payment(&self, id: &str) -> Result<MolliePayment, MollieError>`,
  `async fn list_methods(&self) -> Result<Vec<String>, MollieError>`.
  `CreatePayment { amount: Decimal, currency: String, description: String, redirect_url: String, webhook_url: String, metadata: serde_json::Value }`;
  `MolliePayment { id: String, status: String, amount: Decimal, currency: String, checkout_url: Option<String>, paid_at: Option<DateTime<Utc>>, metadata: Value }`.
- `payments::mollie_connection::current_client(state: &AppState) -> Result<Option<Arc<MollieClient>>, &'static str>` (None = not connected).
- Routes: `GET/POST /payments/mollie/connection`, `POST /payments/mollie/connection/test`, `POST /payments/mollie/connection/disconnect`. Status JSON: `{ connected: bool, mode: "test"|"live"|null, updated_at, methods?: [..] }`. POST body `{ api_key }`; key must match `^(test|live)_[A-Za-z0-9]{20,}$`; on save the key is verified with `list_methods` first (invalid → 422 `mollie_key_invalid`).

- [ ] Step 1: Write failing tests in `mollie_payments_api.rs` with a fake Mollie API on `127.0.0.1:0` (pattern: `start_fake_mail_api` in `tests/lead_portal_login_email_api.rs`): `ceo_saves_a_test_key_and_status_never_returns_it` (status has `connected: true, mode: "test"`, body has no `api_key`), `patient_manager_cannot_read_or_save_the_mollie_connection` (403), `an_invalid_key_is_refused` (fake returns 401 → 422).
- [ ] Step 2: Run `cargo test --locked -p gmed-server --test mollie_payments_api` (in WSL via `scripts/ci-local.sh` env, see memory) → FAIL.
- [ ] Step 3: Implement migration, client, connection routes.
- [ ] Step 4: Re-run → PASS. `cargo fmt --all -- --check`.
- [ ] Step 5: Commit `feat(mollie): key connection and payments tables`.

### Task 2: Starting a payment from the portal

**Files:**
- Create: `crates/server/src/payments/mollie_payments.rs`
- Modify: `crates/server/src/routes/invoices.rs` (make `record_invoice_payment_tx`, `PaymentReceipt`, `InvoicePaymentContext` loader `pub(crate)`; extract the third-party / other-parent SQL used by `list_my_invoices` into `pub(crate) async fn my_invoice_is_payable_by(state, auth, invoice_id) -> Result<PayableInvoice, Response>`)

**Interfaces — Produces:**
- `async fn start_invoice_payment(state: &AppState, invoice_id: Uuid, source: &str, created_by: Option<Uuid>, redirect_url: String) -> Result<StartedPayment, Response>`; `StartedPayment { payment_id: Uuid, checkout_url: String }`. Refuses: not connected → 503 `mollie_not_connected`; amount to pay `None`/zero → 409 `invoice_not_payable`. Reuses an `open` row with the same invoice + amount created < 30 min ago (returns its `checkout_url`).
- `POST /me/invoices/{invoice_id}/mollie-payment` (Role::Patient; same ownership and `visible_to_patient` checks as `get_my_invoice`; third party or other parent → 409 `invoice_not_payable_by_you`) → `{ payment_id, checkout_url }`.
- Portal invoice list/detail payload gets `online_payment_available: bool` (connected && payable by viewer && to_pay > 0).

- [ ] Step 1: Failing tests: `patient_starts_a_mollie_payment_for_the_open_amount` (fake receives amount `"<to_pay>"`, currency, webhookUrl ending `/api/public/mollie/webhook`), `second_click_reuses_the_open_payment` (fake called once), `another_patients_invoice_is_not_found` (404), `a_third_party_invoice_is_not_payable_by_the_patient` (409), `disconnected_mollie_answers_503`.
- [ ] Step 2: Run → FAIL. Step 3: implement. Step 4: Run → PASS.
- [ ] Step 5: Commit `feat(mollie): start a payment from the patient portal`.

### Task 3: Webhook and status sync (booking)

**Files:** Modify `crates/server/src/payments/mollie_payments.rs`; route mounted on the public (unauthenticated) router next to `/public/payer-link`, with the existing rate limiter.

**Interfaces — Produces:**
- `async fn sync_mollie_payment(state: &AppState, mollie_id: &str) -> Result<SyncOutcome, Response>`: unknown id → `SyncOutcome::Unknown`; fetch from Mollie; in one transaction lock the `mollie_payments` row `FOR UPDATE`, update `status`; when `paid` and `payment_transaction_id IS NULL`, lock the invoice payment context and call `record_invoice_payment_tx` with `PaymentReceipt { amount_gross: mollie amount, payment_method: "mollie", payment_reference: Some(tr_id), received_on: Berlin date of paidAt, accept_overpayment: true, note: None, payer_name: None, category_split: None, request_id: our payment id }`, actor = `created_by` or the system actor the release path uses; store `payment_transaction_id`, `paid_at`; commit; run the same follow-ups as the manual path.
- `POST /public/mollie/webhook` form body `id=tr_…` → always 200 unless the DB fails (500, so Mollie retries).
- `GET /me/invoices/{invoice_id}/mollie-payment/{payment_id}` → calls `sync_mollie_payment` then returns `{ status: "paid"|"open"|"pending"|"canceled"|"expired"|"failed" }`.

- [ ] Step 1: Failing tests: `paid_webhook_books_one_mollie_payment` (one `invoice_payment_transactions` row, method `mollie`, reference `tr_…`, invoice paid), `webhook_twice_and_status_poll_book_once` (Review Focus 1), `amount_changed_meanwhile_books_mollie_amount_as_overpayment` (Review Focus 2), `unknown_webhook_id_is_ignored_with_200`, `canceled_payment_books_nothing`.
- [ ] Step 2–4: FAIL → implement → PASS.
- [ ] Step 5: Commit `feat(mollie): book paid payments from the webhook`.

### Task 4: Public pay link and QR code on the invoice PDF

**Files:**
- Create: `crates/server/src/payments/pay_link.rs`
- Modify: `crates/server/Cargo.toml` (`qrcode = { version = "0.14", default-features = false }`; check `deny.toml` licence passes), `crates/server/src/routes/invoices.rs` (`InvoicePdfContext.pay_link_url: Option<String>`; draw in `build_invoice_pdf` next to the bank details block, 25×25 mm, caption «Online bezahlen» + short URL under it; the payment details block keeps its page-break rule)
- Release path that stores the PDF (`stored_documents.rs`, release transaction and first-download path)

**Interfaces — Produces:**
- `async fn ensure_pay_link(tx: &mut PgConnection, invoice_id: Uuid) -> Result<String, sqlx::Error>`: 32 random bytes base64url token, store SHA-256; if a row exists (legacy re-render) return None-equivalent → in that case no QR (token can't be recovered). Signature returns `Result<Option<String>, _>`.
- Called only when rendering a non-draft invoice with to_pay > 0 and `current_client` is Some and `console_url` is set. QR goes on invoices to any recipient (the PDF goes to whoever pays) — refinement of the spec, noted in the design doc.
- `GET /public/pay/{token}` → `{ invoice_number, amount_to_pay, currency, state: "payable"|"paid"|"closed"|"unavailable" }`; `POST /public/pay/{token}` → `start_invoice_payment(.., "pay_link", None, "<console_url>/pay/<token>?done=1")` → `{ checkout_url }`; non-payable → 409.

- [ ] Step 1: Failing tests: `released_invoice_pdf_gets_a_pay_link_when_mollie_is_connected` (row in `invoice_pay_links`; extracted PDF text contains «Online bezahlen» via `pdf_text`), `no_qr_without_mollie`, `pay_link_shows_number_and_amount_only` (JSON keys exactly those four), `paid_invoice_link_refuses_payment` (Review Focus 4), `disconnected_link_reports_unavailable` (Review Focus 5), `unknown_token_is_404`.
- [ ] Step 2–4: FAIL → implement → PASS.
- [ ] Step 5: Commit `feat(mollie): pay link and QR code on the invoice PDF`.

### Task 5: Frontend

**Files:**
- Create: `frontend/src/pages/admin/data/mollie-connection-api.ts`, `frontend/src/pages/admin/ui/mollie-connection-form.tsx` (copy structure of `mail-connection-form.tsx`: key field, mode badge, enabled methods, Test, Disconnect)
- Modify: `frontend/src/pages/admin-api-connections.tsx` (`ApiTab = "signature" | "email" | "payments"`, tab `CreditCard` icon «Онлайн-оплата · Mollie» / «Online-Zahlung · Mollie», `?tab=payments`)
- Modify: `frontend/src/pages/patients/data/portal-api.ts` (`startPortalMolliePayment(invoiceId)`, `fetchPortalMolliePaymentStatus(invoiceId, paymentId)`), `portal-shared.ts` (`PortalInvoiceItem.online_payment_available?: boolean`), `portal-invoices-page.tsx` (button «Оплатить» / «Jetzt bezahlen» in the row and detail when `online_payment_available`; on click `window.location.assign(checkout_url)`; on return with `?mollie=` poll status once and show notice paid / processing / canceled)
- Create: `frontend/src/pages/pay/pay-link-page.tsx`, route `/pay/:token` outside auth in `App.tsx` (minimal GMED-branded card; `?done=1` re-reads state)
- Payment method label `mollie` → «Mollie» wherever `card` is labelled (grep `"credit_transfer"` in `frontend/src` for the label maps).
- Test: `frontend/src/pages/pay/pay-link-page.test.tsx` (renders number+amount, hides button when state ≠ payable), extend an existing portal invoices test for button visibility.

- [ ] Step 1: Failing vitest tests. Step 2: `npm test -- <files>` → FAIL. Step 3: implement. Step 4: `npm run typecheck` and the tests → PASS.
- [ ] Step 5: Commit `feat(mollie): admin tab, portal pay button, pay link page`.

### Task 6: Docs and live check

- [ ] Update `docs/architecture` with a short `mollie-payments_ua.md` (where key lives, webhook URL, test vs live) and link from `docs/README.md`.
- [ ] Live check on local stack with a Mollie `test_…` key from the owner: start payment, pay in Mollie test checkout, return; booking via status poll (webhook can't reach localhost). Then DEV deploy (`-LocalImages`) and repeat with webhook.
- [ ] Commit `docs(mollie): integration notes`.
