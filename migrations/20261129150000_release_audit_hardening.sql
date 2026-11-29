-- Pre-release Principal Engineer audit hardening (2026-11-29).
-- Built on top of 20261129140000_principal_security_hardening.sql without
-- modifying any previously applied migration.
--
-- Covers:
-- 1. Allow recovery inflows, credit_transfer (0 EUR cash), and transfer target
--    accounts on legacy negative cash accounts under GoBD Kassensturz triggers.
-- 2. Add retry attempt tracking to document_auto_naming_jobs to prevent
--    infinite OOM crash loops on poison PDFs.
-- 3. Add direct patient_id column to user_notifications so per-child and
--    coming-of-age isolation survives message_peer, service_package, and
--    deleted entities.

-- 1. Cash account Kassensturz triggers: only block operations that reduce a
--    cash account's balance below zero (matching Rust CashAccountGuard).
CREATE OR REPLACE FUNCTION enforce_cash_account_non_negative_on_entry()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    signed_delta NUMERIC(14, 2);
BEGIN
    IF COALESCE(NEW.metadata ->> 'payment_method', '') = 'credit_transfer' THEN
        RETURN NEW;
    END IF;

    signed_delta := CASE
        WHEN NEW.direction = 'income' THEN NEW.amount_gross
        ELSE -NEW.amount_gross
    END;

    IF TG_OP = 'UPDATE' AND OLD.financial_account_id IS DISTINCT FROM NEW.financial_account_id THEN
        -- Reassignment reduces OLD when moving an inflow away (signed_delta > 0),
        -- and reduces NEW when moving an outflow onto it (signed_delta < 0).
        IF signed_delta > 0 THEN
            PERFORM assert_cash_account_non_negative(OLD.financial_account_id);
        ELSIF signed_delta < 0 THEN
            PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
        END IF;
    ELSIF signed_delta < 0 THEN
        PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
    END IF;

    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION enforce_cash_account_non_negative_on_adjustment()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.direction = 'outflow' THEN
        PERFORM assert_cash_account_non_negative(NEW.financial_account_id);
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION enforce_cash_account_non_negative_on_transfer()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    -- Transfers only reduce source_account_id; target_account_id always increases.
    PERFORM assert_cash_account_non_negative(NEW.source_account_id);
    RETURN NEW;
END;
$$;

-- 2. Cap automatic document naming retries so poison/OOM PDFs dead-letter
--    instead of starving clinical imports forever.
ALTER TABLE document_auto_naming_jobs
    ADD COLUMN IF NOT EXISTS attempts INTEGER NOT NULL DEFAULT 0;

-- 3. Optional explicit patient scope on user_notifications so message_peer,
--    service_package, and deleted entities keep deterministic patient scoping.
ALTER TABLE user_notifications
    ADD COLUMN IF NOT EXISTS patient_id UUID REFERENCES patients(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_user_notifications_user_patient
    ON user_notifications(user_id, patient_id)
    WHERE patient_id IS NOT NULL;
