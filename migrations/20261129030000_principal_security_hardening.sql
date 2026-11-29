-- Principal-Engineer security, privacy, and GoBD hardening (2026-11-29).
-- Built on top of 20261129020000_finance_economy_audit_fixes.sql without
-- altering or weakening any previously introduced constraints or triggers.
--
-- Covers:
-- 1.  TOTP login challenge password/role epoch binding (AUTH-04).
-- 2.  Payer-link OTP delivery channel tracking (CAB-09).
-- 3.  Per-patient direct_messages scoping for multi-child guardians (CHAT-05).
-- 4.  Revocable / expiring invoice_pay_links (FIN-12).
-- 5.  Mollie booking_problem 'amount_mismatch' support (FIN-03).
-- 6.  Encrypted internal_notes title/body and notification_channels config (CHAT-10 / CRY-04).
-- 7.  GoBD append-only triggers on accounting_entries + TRUNCATE protection across
--     audit_log, personnel_documents, invoices, invoice_documents, accounting_entries (FIN-01 / PLAT-06).
-- 8.  Freeze opening_balance/opening_balance_on/account_type/currency on
--     company_financial_accounts once movements exist + DB-level Kasse >= 0 enforcement (FIN-02).
-- 9.  Extend invoices_release_guard (freeze order_id/quote_id/patient_id/issued_at) +
--     forbid DELETE on released/non-draft invoices (FIN-04 / FIN-07).
-- 10. Protect invoice_documents against DELETE/TRUNCATE and change FKs to RESTRICT (FIN-04).
-- 11. Lock amount_net/amount_vat on paid/settled external_invoices (FIN-14).
-- 12. tax_profiles VAT rate bounds CHECK (0..=100) (FIN-05).
-- 13. Extend user_notification_patient() for concierge_service, privacy_request,
--     feedback, and lead (CHAT-07).

-- 1. Bind TOTP login challenges to the user's password epoch and role snapshot.
ALTER TABLE totp_login_challenges
    ADD COLUMN IF NOT EXISTS expected_password_changed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS expected_role TEXT;

-- 2. Track how the payer-link verification code was delivered so manual phone
--    delivery never falsely certifies the email address as verified.
ALTER TABLE lead_payer_links
    ADD COLUMN IF NOT EXISTS code_delivery_channel TEXT NOT NULL DEFAULT 'email';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = 'lead_payer_links'::regclass
          AND conname = 'lead_payer_links_code_delivery_channel_check'
    ) THEN
        ALTER TABLE lead_payer_links
            ADD CONSTRAINT lead_payer_links_code_delivery_channel_check
            CHECK (code_delivery_channel IN ('email', 'manual_phone'));
    END IF;
END
$$;

-- 3. Scope patient-portal direct messages to the specific patient record.
ALTER TABLE direct_messages
    ADD COLUMN IF NOT EXISTS patient_id UUID REFERENCES patients(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_direct_messages_patient_id
    ON direct_messages(patient_id, created_at DESC)
    WHERE patient_id IS NOT NULL;

-- 4. Support explicit revocation and expiry for public invoice payment links.
ALTER TABLE invoice_pay_links
    ADD COLUMN IF NOT EXISTS revoked_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS expires_at TIMESTAMPTZ;

-- 5. Allow 'amount_mismatch' as a Mollie booking problem when Mollie's settled
--    amount differs from the expected checkout amount.
ALTER TABLE mollie_payments
    DROP CONSTRAINT IF EXISTS mollie_payments_booking_problem_check;
ALTER TABLE mollie_payments
    ADD CONSTRAINT mollie_payments_booking_problem_check CHECK (
        booking_problem IS NULL OR booking_problem IN (
            'invoice_closed',
            'currency_mismatch',
            'test_on_production',
            'unverified',
            'authorized_capture_required',
            'amount_mismatch'
        )
    );

-- 6. Envelope-encrypted storage for internal_notes text and notification_channels config.
ALTER TABLE internal_notes
    ADD COLUMN IF NOT EXISTS title_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS title_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS body_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS body_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS encryption_key_id TEXT;

ALTER TABLE internal_notes
    DROP CONSTRAINT IF EXISTS internal_notes_title_check;
ALTER TABLE internal_notes
    ADD CONSTRAINT internal_notes_title_check CHECK (
        (title_ciphertext IS NOT NULL AND title_nonce IS NOT NULL AND char_length(title) <= 255)
        OR (NULLIF(BTRIM(title), '') IS NOT NULL AND char_length(title) <= 255)
    );

ALTER TABLE notification_channels
    ADD COLUMN IF NOT EXISTS config_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS config_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS config_key_id TEXT;

-- 7. Reusable TRUNCATE guard for GoBD / audit-immutable tables, plus
--    append-only enforcement on accounting_entries.
CREATE OR REPLACE FUNCTION prevent_immutable_table_truncate()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'TRUNCATE is forbidden on immutable table % (GoBD / audit protection)', TG_TABLE_NAME
        USING ERRCODE = 'P0001';
END;
$$;

DROP TRIGGER IF EXISTS audit_log_no_truncate ON audit_log;
CREATE TRIGGER audit_log_no_truncate
    BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT
    EXECUTE FUNCTION prevent_immutable_table_truncate();

DROP TRIGGER IF EXISTS personnel_documents_no_truncate ON personnel_documents;
CREATE TRIGGER personnel_documents_no_truncate
    BEFORE TRUNCATE ON personnel_documents
    FOR EACH STATEMENT
    EXECUTE FUNCTION prevent_immutable_table_truncate();

CREATE OR REPLACE FUNCTION protect_accounting_entries_immutable()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'accounting_entries is append-only (GoBD); deletes are forbidden'
            USING ERRCODE = 'P0001';
    END IF;
    -- Only financial_account_id reassignment (recorded via audit trail) is allowed.
    IF TG_OP = 'UPDATE'
       AND ((to_jsonb(NEW) - 'financial_account_id')
            IS DISTINCT FROM (to_jsonb(OLD) - 'financial_account_id'))
    THEN
        RAISE EXCEPTION 'accounting_entries is append-only (GoBD); only financial_account_id reassignment is permitted'
            USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS protect_accounting_entries_immutable_trigger ON accounting_entries;
CREATE TRIGGER protect_accounting_entries_immutable_trigger
    BEFORE UPDATE OR DELETE ON accounting_entries
    FOR EACH ROW
    EXECUTE FUNCTION protect_accounting_entries_immutable();

DROP TRIGGER IF EXISTS accounting_entries_no_truncate ON accounting_entries;
CREATE TRIGGER accounting_entries_no_truncate
    BEFORE TRUNCATE ON accounting_entries
    FOR EACH STATEMENT
    EXECUTE FUNCTION prevent_immutable_table_truncate();

-- 8. Freeze opening_balance, opening_balance_on, account_type, and currency on
--    company_financial_accounts once any movement exists, and enforce Kasse >= 0
--    at the database layer across accounting entries, adjustments, and transfers.
CREATE OR REPLACE FUNCTION company_financial_account_balance(account_uuid UUID)
RETURNS NUMERIC(14, 2)
LANGUAGE sql
STABLE
AS $$
    SELECT (
        account.opening_balance
        + COALESCE((
            SELECT SUM(CASE WHEN entry.direction = 'income'
                            THEN entry.amount_gross ELSE -entry.amount_gross END)
            FROM accounting_entries entry
            WHERE entry.financial_account_id = account.id
              AND entry.entry_date >= account.opening_balance_on
              AND entry.entry_date <= CURRENT_DATE
              AND COALESCE(entry.metadata ->> 'payment_method', '') <> 'credit_transfer'
        ), 0)
        + COALESCE((
            SELECT SUM(CASE WHEN adjustment.direction = 'inflow'
                            THEN adjustment.amount ELSE -adjustment.amount END)
            FROM company_financial_account_adjustments adjustment
            WHERE adjustment.financial_account_id = account.id
              AND adjustment.effective_on >= account.opening_balance_on
              AND adjustment.effective_on <= CURRENT_DATE
        ), 0)
        + COALESCE((
            SELECT SUM(CASE WHEN transfer.source_account_id = account.id
                            THEN -transfer.amount ELSE transfer.amount END)
            FROM company_financial_account_transfers transfer
            WHERE (transfer.source_account_id = account.id
                   OR transfer.target_account_id = account.id)
              AND transfer.effective_on >= account.opening_balance_on
              AND transfer.effective_on <= CURRENT_DATE
        ), 0)
    )::NUMERIC(14, 2)
    FROM company_financial_accounts account
    WHERE account.id = account_uuid;
$$;

CREATE OR REPLACE FUNCTION maintain_company_financial_account_updated_at()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    has_movements BOOLEAN;
BEGIN
    IF NEW.opening_balance_on > CURRENT_DATE THEN
        RAISE EXCEPTION 'Opening balance date cannot be in the future';
    END IF;
    IF NEW.account_type = 'cash' AND NEW.opening_balance < 0 THEN
        IF TG_OP = 'INSERT'
            OR OLD.account_type <> 'cash'
            OR NEW.opening_balance IS DISTINCT FROM OLD.opening_balance
        THEN
            RAISE EXCEPTION 'Cash account opening balance cannot be negative';
        END IF;
    END IF;

    IF TG_OP = 'UPDATE' AND (
        NEW.opening_balance IS DISTINCT FROM OLD.opening_balance
        OR NEW.opening_balance_on IS DISTINCT FROM OLD.opening_balance_on
        OR NEW.account_type IS DISTINCT FROM OLD.account_type
        OR NEW.currency IS DISTINCT FROM OLD.currency
    ) THEN
        SELECT EXISTS (
            SELECT 1 FROM accounting_entries WHERE financial_account_id = OLD.id
        ) OR EXISTS (
            SELECT 1 FROM company_financial_account_adjustments WHERE financial_account_id = OLD.id
        ) OR EXISTS (
            SELECT 1 FROM company_financial_account_transfers
            WHERE source_account_id = OLD.id OR target_account_id = OLD.id
        ) INTO has_movements;

        IF has_movements THEN
            RAISE EXCEPTION 'Opening balance, opening date, account type, and currency cannot be changed after movements exist'
                USING ERRCODE = 'P0001';
        END IF;
    END IF;

    NEW.updated_at := now();
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION assert_cash_account_non_negative(account_uuid UUID)
RETURNS void
LANGUAGE plpgsql
AS $$
DECLARE
    acct_type TEXT;
    bal NUMERIC(14, 2);
BEGIN
    IF account_uuid IS NULL THEN
        RETURN;
    END IF;
    SELECT account_type
    INTO acct_type
    FROM company_financial_accounts
    WHERE id = account_uuid
    FOR UPDATE;

    IF NOT FOUND OR acct_type <> 'cash' THEN
        RETURN;
    END IF;

    bal := company_financial_account_balance(account_uuid);
    IF bal < 0 THEN
        RAISE EXCEPTION 'Cash account balance cannot become negative (GoBD Kassensturz)'
            USING ERRCODE = '23514';
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION enforce_cash_account_non_negative_on_entry()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.financial_account_id IS DISTINCT FROM NEW.financial_account_id THEN
        -- Lock in deterministic UUID order to avoid deadlocks.
        IF OLD.financial_account_id IS NOT NULL
           AND NEW.financial_account_id IS NOT NULL
           AND OLD.financial_account_id < NEW.financial_account_id
        THEN
            PERFORM assert_cash_account_non_negative(OLD.financial_account_id);
            PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
        ELSE
            PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
            PERFORM assert_cash_account_non_negative(OLD.financial_account_id);
        END IF;
    ELSE
        PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS enforce_cash_account_non_negative_entry_trigger ON accounting_entries;
CREATE CONSTRAINT TRIGGER enforce_cash_account_non_negative_entry_trigger
    AFTER INSERT OR UPDATE ON accounting_entries
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW
    EXECUTE FUNCTION enforce_cash_account_non_negative_on_entry();

CREATE OR REPLACE FUNCTION enforce_cash_account_non_negative_on_adjustment()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS enforce_cash_account_non_negative_adjustment_trigger ON company_financial_account_adjustments;
CREATE CONSTRAINT TRIGGER enforce_cash_account_non_negative_adjustment_trigger
    AFTER INSERT ON company_financial_account_adjustments
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW
    EXECUTE FUNCTION enforce_cash_account_non_negative_on_adjustment();

CREATE OR REPLACE FUNCTION enforce_cash_account_non_negative_on_transfer()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.source_account_id < NEW.target_account_id THEN
        PERFORM assert_cash_account_non_negative(NEW.source_account_id);
        PERFORM assert_cash_account_non_negative(NEW.target_account_id);
    ELSE
        PERFORM assert_cash_account_non_negative(NEW.target_account_id);
        PERFORM assert_cash_account_non_negative(NEW.source_account_id);
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS enforce_cash_account_non_negative_transfer_trigger ON company_financial_account_transfers;
CREATE CONSTRAINT TRIGGER enforce_cash_account_non_negative_transfer_trigger
    AFTER INSERT ON company_financial_account_transfers
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW
    EXECUTE FUNCTION enforce_cash_account_non_negative_on_transfer();

-- 9. Extend invoices_release_guard (preserving all 20261129020000 checks) to
--    freeze order_id, quote_id, patient_id, and issued_at, and prevent DELETE
--    or TRUNCATE of released / non-draft invoices.
CREATE OR REPLACE FUNCTION invoices_release_guard()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.released_at IS NOT NULL THEN
        IF NEW.released_at IS DISTINCT FROM OLD.released_at THEN
            RAISE EXCEPTION 'A released invoice keeps its release time'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.status = 'draft' THEN
            RAISE EXCEPTION 'A released invoice cannot return to draft'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.invoice_number IS DISTINCT FROM OLD.invoice_number THEN
            RAISE EXCEPTION 'A released invoice keeps its invoice number'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.release_sequence IS DISTINCT FROM OLD.release_sequence THEN
            RAISE EXCEPTION 'A released invoice keeps its release order'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.currency IS DISTINCT FROM OLD.currency THEN
            RAISE EXCEPTION 'A released invoice keeps its currency'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.invoice_type IS DISTINCT FROM OLD.invoice_type THEN
            RAISE EXCEPTION 'A released invoice keeps its invoice type'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.order_id IS DISTINCT FROM OLD.order_id
            OR NEW.quote_id IS DISTINCT FROM OLD.quote_id
            OR NEW.patient_id IS DISTINCT FROM OLD.patient_id
            OR NEW.issued_at IS DISTINCT FROM OLD.issued_at
        THEN
            RAISE EXCEPTION 'A released invoice keeps its order, quote, patient, and issue timestamp'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.notes IS DISTINCT FROM OLD.notes THEN
            RAISE EXCEPTION 'A released invoice keeps its printed remark'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.line_items IS DISTINCT FROM OLD.line_items THEN
            RAISE EXCEPTION 'A released invoice keeps its positions'
                USING ERRCODE = 'P0001';
        END IF;
        IF NEW.total_net IS DISTINCT FROM OLD.total_net
            OR NEW.total_vat IS DISTINCT FROM OLD.total_vat
            OR NEW.total_gross IS DISTINCT FROM OLD.total_gross
        THEN
            RAISE EXCEPTION 'A released invoice keeps its totals'
                USING ERRCODE = 'P0001';
        END IF;
    END IF;

    IF NEW.released_at IS NULL AND NEW.status NOT IN ('draft', 'cancelled') THEN
        NEW.released_at := now();
    END IF;

    IF NEW.released_at IS NOT NULL
        AND (TG_OP = 'INSERT' OR OLD.released_at IS NULL)
    THEN
        NEW.release_sequence := nextval('invoice_release_sequence');
    ELSIF NEW.released_at IS NULL THEN
        NEW.release_sequence := NULL;
    END IF;

    IF NEW.released_at IS NOT NULL AND NEW.invoice_number IS NULL THEN
        RAISE EXCEPTION 'A released invoice needs an invoice number'
            USING ERRCODE = '23514';
    END IF;

    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION invoices_prevent_released_delete()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF OLD.released_at IS NOT NULL OR OLD.status <> 'draft' THEN
        RAISE EXCEPTION 'Released or non-draft invoices cannot be deleted (GoBD)'
            USING ERRCODE = 'P0001';
    END IF;
    RETURN OLD;
END;
$$;

DROP TRIGGER IF EXISTS invoices_prevent_released_delete_trigger ON invoices;
CREATE TRIGGER invoices_prevent_released_delete_trigger
    BEFORE DELETE ON invoices
    FOR EACH ROW
    EXECUTE FUNCTION invoices_prevent_released_delete();

DROP TRIGGER IF EXISTS invoices_no_truncate ON invoices;
CREATE TRIGGER invoices_no_truncate
    BEFORE TRUNCATE ON invoices
    FOR EACH STATEMENT
    EXECUTE FUNCTION prevent_immutable_table_truncate();

-- 10. Protect invoice_documents against DELETE and TRUNCATE, and switch
--     foreign keys from ON DELETE CASCADE to ON DELETE RESTRICT.
CREATE OR REPLACE FUNCTION invoice_documents_immutable()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'Stored invoice documents cannot be changed or deleted (GoBD)'
        USING ERRCODE = 'P0001';
END;
$$;

DROP TRIGGER IF EXISTS invoice_documents_immutable ON invoice_documents;
CREATE TRIGGER invoice_documents_immutable
    BEFORE UPDATE OR DELETE ON invoice_documents
    FOR EACH ROW
    EXECUTE FUNCTION invoice_documents_immutable();

DROP TRIGGER IF EXISTS invoice_documents_no_truncate ON invoice_documents;
CREATE TRIGGER invoice_documents_no_truncate
    BEFORE TRUNCATE ON invoice_documents
    FOR EACH STATEMENT
    EXECUTE FUNCTION prevent_immutable_table_truncate();

ALTER TABLE invoice_documents
    DROP CONSTRAINT IF EXISTS invoice_documents_invoice_id_fkey;
ALTER TABLE invoice_documents
    ADD CONSTRAINT invoice_documents_invoice_id_fkey
        FOREIGN KEY (invoice_id) REFERENCES invoices(id) ON DELETE RESTRICT;

ALTER TABLE invoice_documents
    DROP CONSTRAINT IF EXISTS invoice_documents_dunning_event_id_fkey;
ALTER TABLE invoice_documents
    ADD CONSTRAINT invoice_documents_dunning_event_id_fkey
        FOREIGN KEY (dunning_event_id) REFERENCES invoice_dunning_events(id) ON DELETE RESTRICT;

-- 11. Lock amount_net and amount_vat alongside amount_gross on settled or paid
--     external_invoices.
CREATE OR REPLACE FUNCTION protect_external_invoice_provider_settlement()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    net_paid NUMERIC(12, 2);
BEGIN
    SELECT COALESCE(SUM(
        CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
    ), 0)
    INTO net_paid
    FROM external_invoice_provider_payment_transactions
    WHERE external_invoice_id = OLD.id;

    IF net_paid <= 0 AND OLD.status <> 'paid' THEN
        RETURN NEW;
    END IF;
    IF NEW.order_id IS DISTINCT FROM OLD.order_id
       OR NEW.patient_id IS DISTINCT FROM OLD.patient_id
       OR NEW.provider_id IS DISTINCT FROM OLD.provider_id
       OR UPPER(NEW.currency) IS DISTINCT FROM UPPER(OLD.currency)
       OR NEW.amount_net IS DISTINCT FROM OLD.amount_net
       OR NEW.amount_vat IS DISTINCT FROM OLD.amount_vat
       OR NEW.amount_gross IS DISTINCT FROM OLD.amount_gross
    THEN
        RAISE EXCEPTION 'external invoice identity and amounts are locked once paid or settled';
    END IF;
    IF net_paid > 0 AND (NEW.status = 'cancelled' OR NEW.paid_by = 'patient') THEN
        RAISE EXCEPTION 'reverse provider payments before cancelling or changing the payer';
    END IF;
    IF net_paid > 0
       AND NEW.status = 'paid'
       AND NEW.paid_by = 'agency'
       AND net_paid < NEW.amount_gross
    THEN
        RAISE EXCEPTION 'record the full provider payment before marking the invoice paid';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS protect_external_invoice_provider_settlement_trigger ON external_invoices;
CREATE TRIGGER protect_external_invoice_provider_settlement_trigger
    BEFORE UPDATE OF order_id, patient_id, provider_id, currency,
                     amount_net, amount_vat, amount_gross, status, paid_by
    ON external_invoices
    FOR EACH ROW
    EXECUTE FUNCTION protect_external_invoice_provider_settlement();

-- 12. Ensure tax_profiles VAT rate stays within [0, 100].
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = 'tax_profiles'::regclass
          AND conname = 'tax_profiles_valid_vat_rate'
    ) THEN
        ALTER TABLE tax_profiles
            ADD CONSTRAINT tax_profiles_valid_vat_rate
            CHECK (vat_rate >= 0 AND vat_rate <= 100) NOT VALID;
    END IF;
END
$$;

-- 13. Extend user_notification_patient() to cover concierge_service,
--     privacy_request, feedback, and lead so multi-child guardians cannot see
--     unselected children's notifications.
CREATE OR REPLACE FUNCTION user_notification_patient(kind_of_entity TEXT, target UUID)
RETURNS UUID
LANGUAGE sql
STABLE
AS $$
    SELECT CASE kind_of_entity
        WHEN 'patient' THEN target
        WHEN 'recommendation' THEN (SELECT patient_id FROM patient_recommendations WHERE id = target)
        WHEN 'appointment' THEN (SELECT patient_id FROM appointments WHERE id = target)
        WHEN 'appointment_request' THEN (SELECT patient_id FROM patient_appointment_requests WHERE id = target)
        WHEN 'document' THEN (SELECT patient_id FROM documents WHERE id = target)
        WHEN 'invoice' THEN (SELECT patient_id FROM invoices WHERE id = target)
        WHEN 'order' THEN (SELECT patient_id FROM orders WHERE id = target)
        WHEN 'case' THEN (SELECT patient_id FROM cases WHERE id = target)
        WHEN 'concierge_service' THEN (SELECT patient_id FROM concierge_services WHERE id = target)
        WHEN 'privacy_request' THEN (SELECT patient_id FROM patient_privacy_requests WHERE id = target)
        WHEN 'feedback' THEN (SELECT patient_id FROM patient_feedback_forms WHERE id = target)
        WHEN 'lead' THEN (SELECT converted_patient_id FROM leads WHERE id = target)
    END
$$;
