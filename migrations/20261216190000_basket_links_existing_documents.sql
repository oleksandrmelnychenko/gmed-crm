-- The order basket links an invoice that already lies in the system.
--
-- 1. A document filed on the patient alone (no order) may back a supplier
--    invoice of one of the patient's orders. The document keeps its own
--    filing; a document of another order stays refused.
-- 2. A cancelled supplier invoice keeps its document as evidence but no longer
--    reserves it, so a removed outlay can be recorded again with the document.

DROP INDEX external_invoices_source_document_unique;
CREATE UNIQUE INDEX external_invoices_source_document_unique
    ON external_invoices (source_document_id)
    WHERE source_document_id IS NOT NULL AND status <> 'cancelled';

CREATE INDEX idx_external_invoices_source_document
    ON external_invoices (source_document_id)
    WHERE source_document_id IS NOT NULL;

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
                  NEW.source_concierge_expense_id IS NULL
                  AND NEW.invoice_scope = 'patient_order'
                  AND patient_id IS NOT NULL
                  AND order_id IS NULL
                  AND ursprung IS DISTINCT FROM 'concierge_expense_receipt'
              )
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
                  -- filed on the patient alone: it stays so while linked, and
                  -- is filed freely once its supplier invoice is cancelled
                  AND NOT (
                      external.source_concierge_expense_id IS NULL
                      AND external.invoice_scope = 'patient_order'
                      AND (
                          (OLD.order_id IS NULL AND NEW.order_id IS NULL)
                          OR (
                              external.status = 'cancelled'
                              AND OLD.order_id IS DISTINCT FROM external.order_id
                          )
                      )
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
