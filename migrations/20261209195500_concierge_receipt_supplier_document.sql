-- QA T7-17: link posted Concierge expense receipts onto external_invoices.source_document_id
-- while keeping receipt provenance immutable and allowing canonical patient-invoice
-- reimbursement sync (open <-> reimbursed) when a re-billed patient invoice is paid
-- or reversed.

-- 1. Allow a posted Concierge expense external invoice to reference its own
--    submitted receipt even when the receipt was uploaded without an order_id
--    and Finance attached an order_id at posting time.
CREATE OR REPLACE FUNCTION validate_external_invoice_source_document()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.source_document_id IS NOT NULL THEN
        PERFORM 1 FROM documents
        WHERE id = NEW.source_document_id
          AND patient_id IS NOT DISTINCT FROM NEW.patient_id
          AND (
              order_id IS NOT DISTINCT FROM NEW.order_id
              OR (
                  NEW.source_concierge_expense_id IS NOT NULL
                  AND ursprung = 'concierge_expense_receipt'
                  AND order_id IS NULL
                  AND EXISTS (
                      SELECT 1
                      FROM concierge_expense_submissions submission
                      WHERE submission.id = NEW.source_concierge_expense_id
                        AND submission.receipt_document_id = documents.id
                  )
              )
          )
          AND (
              NEW.invoice_scope <> 'company'
              OR (lead_id IS NULL AND appointment_id IS NULL)
          )
          AND is_medical = false
          AND file_deleted_at IS NULL
        FOR SHARE;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'Invoice source document must belong to the same invoice context'
                USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION protect_external_invoice_document_context()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM external_invoices external
        WHERE external.source_document_id = NEW.id
          AND (
              external.patient_id IS DISTINCT FROM NEW.patient_id
              OR (
                  external.order_id IS DISTINCT FROM NEW.order_id
                  AND NOT (
                      external.source_concierge_expense_id IS NOT NULL
                      AND NEW.ursprung = 'concierge_expense_receipt'
                      AND NEW.order_id IS NULL
                  )
              )
              OR NEW.is_medical = true
              OR (
                  external.invoice_scope = 'company'
                  AND (NEW.lead_id IS NOT NULL OR NEW.appointment_id IS NOT NULL)
              )
          )
    ) THEN
        RAISE EXCEPTION 'An invoice source document cannot be assigned to another context'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

-- 2. Keep Concierge receipt documents immutable provenance (no DELETE, no file,
--    context, or metadata edits), while permitting only canonical patient-invoice
--    reimbursement status transitions (open <-> reimbursed, payment_date,
--    payment_method, updated_at, and NULL -> 'financial' access_category) so
--    settling or reversing a patient invoice that re-bills the receipt succeeds.
CREATE OR REPLACE FUNCTION protect_concierge_expense_receipt_document()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    is_receipt BOOLEAN;
    reimbursement_sync_only BOOLEAN;
BEGIN
    SELECT EXISTS (
        SELECT 1
        FROM concierge_expense_submissions submission
        WHERE submission.receipt_document_id = OLD.id
    ) INTO is_receipt;

    IF NOT is_receipt THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        RETURN NEW;
    END IF;

    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'concierge expense receipt documents are immutable';
    END IF;

    reimbursement_sync_only := (
        (to_jsonb(NEW) - ARRAY[
            'financial_status',
            'payment_date',
            'payment_method',
            'access_category',
            'updated_at'
        ]) IS NOT DISTINCT FROM (to_jsonb(OLD) - ARRAY[
            'financial_status',
            'payment_date',
            'payment_method',
            'access_category',
            'updated_at'
        ])
    )
    AND (
        NEW.access_category IS NOT DISTINCT FROM OLD.access_category
        OR (OLD.access_category IS NULL AND NEW.access_category = 'financial')
    )
    AND (
        (
            COALESCE(OLD.financial_status, 'open') <> 'reimbursed'
            AND NEW.financial_status = 'reimbursed'
        )
        OR (
            OLD.financial_status = 'reimbursed'
            AND COALESCE(NEW.financial_status, 'open') = 'open'
        )
    );

    IF NOT reimbursement_sync_only THEN
        RAISE EXCEPTION 'concierge expense receipt documents are immutable';
    END IF;

    RETURN NEW;
END;
$$;

-- 3. Idempotently backfill existing posted non-cancelled Concierge external
--    invoices whose receipt document exists and matches context.
UPDATE external_invoices external
SET source_document_id = submission.receipt_document_id
FROM concierge_expense_submissions submission
JOIN documents doc ON doc.id = submission.receipt_document_id
WHERE external.source_concierge_expense_id = submission.id
  AND external.source_document_id IS NULL
  AND external.status <> 'cancelled'
  AND submission.receipt_document_id IS NOT NULL
  AND doc.patient_id IS NOT DISTINCT FROM external.patient_id
  AND (
      doc.order_id IS NULL
      OR doc.order_id IS NOT DISTINCT FROM external.order_id
  )
  AND doc.ursprung = 'concierge_expense_receipt'
  AND doc.is_medical = false
  AND doc.file_deleted_at IS NULL
  AND NOT EXISTS (
      SELECT 1
      FROM external_invoices existing
      WHERE existing.source_document_id = submission.receipt_document_id
  );

-- 4. Lock source_document_id on posted Concierge external invoices alongside
--    their other immutable receipt facts once populated.
CREATE OR REPLACE FUNCTION protect_posted_concierge_expense_external_invoice()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    has_active_review BOOLEAN;
    net_provider_paid NUMERIC(12, 2);
BEGIN
    SELECT EXISTS (
        SELECT 1
        FROM concierge_expense_review_events posted
        WHERE posted.external_invoice_id = OLD.id
          AND posted.action = 'posted'
          AND NOT EXISTS (
              SELECT 1 FROM concierge_expense_review_events reversal
              WHERE reversal.reverses_event_id = posted.id
                AND reversal.action = 'reversed'
          )
    ) INTO has_active_review;
    IF NOT has_active_review THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        RETURN NEW;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'reverse the concierge expense review before deleting its posted invoice';
    END IF;
    IF NEW.order_id IS DISTINCT FROM OLD.order_id
       OR NEW.patient_id IS DISTINCT FROM OLD.patient_id
       OR NEW.provider_id IS DISTINCT FROM OLD.provider_id
       OR NEW.order_leistung_id IS DISTINCT FROM OLD.order_leistung_id
       OR NEW.source_document_id IS DISTINCT FROM OLD.source_document_id
       OR NEW.external_invoice_number IS DISTINCT FROM OLD.external_invoice_number
       OR NEW.invoice_date IS DISTINCT FROM OLD.invoice_date
       OR NEW.due_date IS DISTINCT FROM OLD.due_date
       OR NEW.amount_net IS DISTINCT FROM OLD.amount_net
       OR NEW.amount_vat IS DISTINCT FROM OLD.amount_vat
       OR NEW.amount_gross IS DISTINCT FROM OLD.amount_gross
       OR upper(NEW.currency) IS DISTINCT FROM upper(OLD.currency)
       OR NEW.notes IS DISTINCT FROM OLD.notes
    THEN
        RAISE EXCEPTION 'posted concierge expense invoice facts are immutable';
    END IF;
    IF NEW.status = 'cancelled' THEN
        RAISE EXCEPTION 'reverse the concierge expense review before cancelling its posted invoice';
    END IF;
    IF OLD.service_delivered AND NOT NEW.service_delivered THEN
        RAISE EXCEPTION 'posted concierge expense delivery can only advance to delivered';
    END IF;

    SELECT COALESCE(SUM(
        CASE WHEN payment.transaction_type = 'payment'
             THEN payment.amount_gross ELSE -payment.amount_gross END
    ), 0)
    INTO net_provider_paid
    FROM external_invoice_provider_payment_transactions payment
    WHERE payment.external_invoice_id = OLD.id;

    IF OLD.status = 'paid' AND OLD.paid_by = 'patient' THEN
        IF NEW.status IS DISTINCT FROM OLD.status
           OR NEW.paid_by IS DISTINCT FROM OLD.paid_by
           OR NEW.paid_at IS DISTINCT FROM OLD.paid_at
        THEN
            RAISE EXCEPTION 'patient-paid concierge expense settlement is immutable';
        END IF;
        RETURN NEW;
    END IF;

    IF NEW.status = 'paid' AND NEW.paid_by = 'agency' THEN
        IF net_provider_paid <> NEW.amount_gross OR NEW.paid_at IS NULL THEN
            RAISE EXCEPTION 'agency-paid status requires the full provider payment journal';
        END IF;
    ELSIF NEW.status IN ('received', 'approved', 'overdue') AND NEW.paid_by = 'unpaid' THEN
        IF net_provider_paid >= NEW.amount_gross OR NEW.paid_at IS NOT NULL THEN
            RAISE EXCEPTION 'unpaid status must match the provider payment journal';
        END IF;
    ELSE
        RAISE EXCEPTION 'posted concierge expense only permits canonical provider settlement transitions';
    END IF;
    RETURN NEW;
END;
$$;
