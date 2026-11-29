-- Hardening invariants for the 5-contour audit:
--   A1: Allow a replacement/corrected interpreter report after billing reversal.
--   A9: Guard appointments.order_id changes against linked external_invoice_appointments.
--   C4: Propagate cases.patient_id onto case-owned clinical tables during lead conversion.
--   M3: Extend user_notification_patient(), stamp patient_id on INSERT, and backfill existing rows.
--   M5: Clear stale encryption_key_id on already-tombstoned direct_messages.
--   P5: Prevent deleting default company_financial_accounts and prevent manual
--       reassignment of accounting_entries dated before target opening_balance_on.

-- 1. A1: Exclude billing-reversed interpreter reports from the active-per-appointment
--    uniqueness constraint so a replacement/corrected report can be submitted.
DROP INDEX IF EXISTS uniq_interpreter_report_active_per_appointment;
CREATE UNIQUE INDEX uniq_interpreter_report_active_per_appointment
    ON interpreter_reports (appointment_id)
    WHERE approval_status IN ('pending', 'approved')
      AND billing_reversed_at IS NULL;

-- 2. A9: Prevent moving an appointment to another order (or detaching it) while
--    external_invoice_appointments still links it to a clinic invoice of the old order.
CREATE OR REPLACE FUNCTION appointments_order_change_guards_external_invoices()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF OLD.order_id IS DISTINCT FROM NEW.order_id THEN
        IF EXISTS (
            SELECT 1
            FROM external_invoice_appointments eia
            JOIN external_invoices ei ON ei.id = eia.external_invoice_id
            WHERE eia.appointment_id = NEW.id
              AND ei.order_id IS DISTINCT FROM NEW.order_id
        ) THEN
            RAISE EXCEPTION 'appointment cannot change order while linked to external invoices of another order'
                USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS appointments_order_change_guards_external_invoices_trigger ON appointments;
CREATE TRIGGER appointments_order_change_guards_external_invoices_trigger
    BEFORE UPDATE OF order_id ON appointments
    FOR EACH ROW
    EXECUTE FUNCTION appointments_order_change_guards_external_invoices();

-- 3. C4: Propagate cases.patient_id to legacy case-owned tables when a lead case
--    gains a patient_id on conversion, and backfill any existing converted rows.
--    case_versions is append-only (case_versions_immutable) and keeps its rows
--    as written; they are reached through case_id.
CREATE OR REPLACE FUNCTION propagate_case_patient_id_to_children()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    tbl TEXT;
BEGIN
    IF NEW.patient_id IS NULL OR NEW.patient_id IS NOT DISTINCT FROM OLD.patient_id THEN
        RETURN NEW;
    END IF;

    FOREACH tbl IN ARRAY ARRAY[
        'pain_records', 'symptome',
        'case_cardiology_assessments', 'case_gastroenterology_assessments',
        'case_orthopedics_assessments', 'case_neurology_assessments',
        'case_pulmonology_assessments', 'case_urology_assessments'
    ]
    LOOP
        EXECUTE format(
            'UPDATE %I SET patient_id = $1 WHERE case_id = $2 AND patient_id IS NULL',
            tbl
        ) USING NEW.patient_id, NEW.id;
    END LOOP;

    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS cases_propagate_patient_id_trigger ON cases;
CREATE TRIGGER cases_propagate_patient_id_trigger
    AFTER UPDATE OF patient_id ON cases
    FOR EACH ROW
    EXECUTE FUNCTION propagate_case_patient_id_to_children();

DO $$
DECLARE
    tbl TEXT;
BEGIN
    FOREACH tbl IN ARRAY ARRAY[
        'pain_records', 'symptome',
        'case_cardiology_assessments', 'case_gastroenterology_assessments',
        'case_orthopedics_assessments', 'case_neurology_assessments',
        'case_pulmonology_assessments', 'case_urology_assessments'
    ]
    LOOP
        EXECUTE format(
            'UPDATE %I child SET patient_id = c.patient_id '
            'FROM cases c '
            'WHERE child.case_id = c.id AND child.patient_id IS NULL AND c.patient_id IS NOT NULL',
            tbl
        );
    END LOOP;
END $$;

-- 4. M3: Extend user_notification_patient() to cover translation requests and
--    service packages, stamp patient_id automatically on insert so deleting the
--    underlying entity never strips patient isolation, and backfill existing rows.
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
        WHEN 'translation_request' THEN (SELECT patient_id FROM document_translation_requests WHERE id = target)
        WHEN 'patient_service_package' THEN (SELECT patient_id FROM patient_service_packages WHERE id = target)
        WHEN 'service_package' THEN (SELECT patient_id FROM patient_service_packages WHERE id = target)
        WHEN 'lead' THEN (SELECT converted_patient_id FROM leads WHERE id = target)
    END
$$;

CREATE OR REPLACE FUNCTION user_notifications_fill_patient_id()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.patient_id IS NULL THEN
        IF NEW.source_message_id IS NOT NULL THEN
            SELECT dm.patient_id
            INTO NEW.patient_id
            FROM direct_messages dm
            WHERE dm.id = NEW.source_message_id;
        END IF;
        IF NEW.patient_id IS NULL AND NEW.entity_type IS NOT NULL AND NEW.entity_id IS NOT NULL THEN
            NEW.patient_id := user_notification_patient(NEW.entity_type, NEW.entity_id);
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS user_notifications_fill_patient_id_trigger ON user_notifications;
CREATE TRIGGER user_notifications_fill_patient_id_trigger
    BEFORE INSERT ON user_notifications
    FOR EACH ROW
    EXECUTE FUNCTION user_notifications_fill_patient_id();

UPDATE user_notifications n
SET patient_id = COALESCE(
    (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id),
    user_notification_patient(n.entity_type, n.entity_id)
)
WHERE n.patient_id IS NULL
  AND (
      n.source_message_id IS NOT NULL
      OR (n.entity_type IS NOT NULL AND n.entity_id IS NOT NULL)
  )
  AND COALESCE(
      (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id),
      user_notification_patient(n.entity_type, n.entity_id)
  ) IS NOT NULL;

-- 5. M5: Clear encryption_key_id on tombstoned direct_messages that carry no ciphertext
--    or encrypted attachment nonce so retired encryption keys are not permanently locked.
UPDATE direct_messages
SET encryption_key_id = NULL
WHERE deleted_at IS NOT NULL
  AND message_ciphertext IS NULL
  AND attachment_nonce IS NULL
  AND encryption_key_id IS NOT NULL;

-- 6. P5: Prevent deleting a default company financial account and prevent manual
--    reassignment of an accounting entry onto an account whose opening_balance_on is
--    later than the entry's entry_date (which would hide the movement from balances).
--    Implemented as a dedicated BEFORE UPDATE trigger so assign_and_validate_accounting_entry_account()
--    from 20260907203000_invoice_cash_integrity.sql remains intact.
CREATE OR REPLACE FUNCTION prevent_default_company_financial_account_delete()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF OLD.is_default THEN
        RAISE EXCEPTION 'Cannot delete the default financial account for a currency';
    END IF;
    RETURN OLD;
END;
$$;

DROP TRIGGER IF EXISTS prevent_default_company_financial_account_delete_trigger ON company_financial_accounts;
CREATE TRIGGER prevent_default_company_financial_account_delete_trigger
    BEFORE DELETE ON company_financial_accounts
    FOR EACH ROW
    EXECUTE FUNCTION prevent_default_company_financial_account_delete();

CREATE OR REPLACE FUNCTION guard_accounting_entry_account_reassignment_date()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    account_opening_on DATE;
BEGIN
    IF OLD.financial_account_id IS DISTINCT FROM NEW.financial_account_id
       AND NEW.financial_account_id IS NOT NULL THEN
        SELECT opening_balance_on
        INTO account_opening_on
        FROM company_financial_accounts
        WHERE id = NEW.financial_account_id
        FOR SHARE;

        IF FOUND AND NEW.entry_date < account_opening_on THEN
            RAISE EXCEPTION 'Accounting entry date precedes target financial account opening balance date';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_accounting_entry_account_reassignment_date_trigger ON accounting_entries;
CREATE TRIGGER guard_accounting_entry_account_reassignment_date_trigger
    BEFORE UPDATE OF financial_account_id ON accounting_entries
    FOR EACH ROW
    EXECUTE FUNCTION guard_accounting_entry_account_reassignment_date();
