-- Finance, invoicing, accounting, Mollie, and DATEV audit fixes (2026-11-29):
-- 1. Reject payment and refund reversals on draft or cancelled invoices so cash
--    cannot be trapped on a stornoed invoice.
-- 2. Track which credit note reversed an external-invoice allocation so
--    reversing that credit note verifies and restores supplier-receipt links.
-- 3. Allow invoice_storno_documents to reverse mixed-VAT final invoices whose
--    signed net or VAT total is negative (e.g. undelivered-credit line) while
--    keeping exact -total_net/-total_vat/-total_gross enforcement in the trigger.
-- 4. Freeze currency and invoice_type on released invoices in invoices_release_guard.
-- 5. Track Mollie auto-capture request timestamp (capture_requested_at) so
--    authorized payments are captured at most once.
-- 6. Free concierge services when their sale invoice was credited in full, and
--    expose released-only receivable columns on external_invoice_receivable_balances
--    so draft allocations reserve receipts without erasing patient debt.
-- 7. Forbid negative opening_balance on cash accounts and valid_to < valid_from
--    on tax_profiles.
-- 8. Include incoming cross-quote advance allocations in quote_recorded_cash_received_at.
-- 9. Bind datev_oauth_pending rows to the initiating token_families session.

-- 1. Reject refund and payment reversals on draft/cancelled invoices.
CREATE OR REPLACE FUNCTION validate_invoice_refund_transaction()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    invoice_row invoices%ROWTYPE;
    original invoice_refund_transactions%ROWTYPE;
    cash_received NUMERIC(12, 2);
    already_refunded NUMERIC(12, 2);
    required_cash NUMERIC(12, 2);
    available_refund NUMERIC(12, 2);
    latest_balance_date DATE;
BEGIN
    SELECT *
    INTO invoice_row
    FROM invoices
    WHERE id = NEW.invoice_id
    FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Invoice for refund transaction does not exist';
    END IF;

    IF invoice_row.status IN ('draft', 'cancelled') THEN
        IF NEW.transaction_type = 'reversal' THEN
            RAISE EXCEPTION 'Refund reversals require an active released invoice';
        END IF;
        RAISE EXCEPTION 'Refunds require an active released invoice';
    END IF;

    IF NEW.transaction_type = 'reversal' THEN
        SELECT *
        INTO original
        FROM invoice_refund_transactions
        WHERE id = NEW.reverses_transaction_id
        FOR UPDATE;

        IF NOT FOUND
            OR original.invoice_id <> NEW.invoice_id
            OR original.transaction_type <> 'refund'
        THEN
            RAISE EXCEPTION 'Refund reversal must reference a refund on the same invoice';
        END IF;
        IF NEW.amount_gross <> original.amount_gross
            OR NEW.payment_method <> original.payment_method
            OR NEW.payment_reference IS DISTINCT FROM original.payment_reference
        THEN
            RAISE EXCEPTION 'Refund reversal must match the original refund';
        END IF;
        IF NEW.refunded_on < original.refunded_on THEN
            RAISE EXCEPTION 'Refund reversal date cannot precede the original refund';
        END IF;
        IF EXISTS (
            SELECT 1
            FROM invoice_refund_transactions reversal
            WHERE reversal.reverses_transaction_id = original.id
              AND reversal.transaction_type = 'reversal'
        ) THEN
            RAISE EXCEPTION 'Refund was already reversed';
        END IF;
        RETURN NEW;
    END IF;

    SELECT COALESCE(SUM(
        CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
    ), 0)
    INTO cash_received
    FROM invoice_payment_transactions
    WHERE invoice_id = NEW.invoice_id;

    SELECT COALESCE(SUM(
        CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END
    ), 0)
    INTO already_refunded
    FROM invoice_refund_transactions
    WHERE invoice_id = NEW.invoice_id;

    required_cash := GREATEST(
        invoice_row.total_gross
            - invoice_row.credited_amount
            - invoice_row.prepayment_applied_amount,
        0
    );
    available_refund := GREATEST(cash_received - already_refunded - required_cash, 0);
    IF NEW.amount_gross > available_refund THEN
        RAISE EXCEPTION 'Refund exceeds the refundable cash credit';
    END IF;

    SELECT GREATEST(
        invoice_row.issued_at::date,
        COALESCE((
            SELECT MAX(payment.received_on)
            FROM invoice_payment_transactions payment
            WHERE payment.invoice_id = NEW.invoice_id
        ), invoice_row.issued_at::date),
        COALESCE((
            SELECT MAX(credit.issued_on)
            FROM invoice_credit_note_transactions credit
            WHERE credit.invoice_id = NEW.invoice_id
        ), invoice_row.issued_at::date),
        COALESCE((
            SELECT MAX(allocation.created_at::date)
            FROM invoice_prepayment_allocations allocation
            WHERE allocation.target_invoice_id = NEW.invoice_id
        ), invoice_row.issued_at::date),
        COALESCE((
            SELECT MAX(refund.refunded_on)
            FROM invoice_refund_transactions refund
            WHERE refund.invoice_id = NEW.invoice_id
        ), invoice_row.issued_at::date)
    )
    INTO latest_balance_date;

    IF NEW.refunded_on < latest_balance_date THEN
        RAISE EXCEPTION 'Refund date cannot precede the latest balance movement';
    END IF;

    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION validate_invoice_payment_transaction()
RETURNS trigger AS $$
DECLARE
    invoice_row invoices%ROWTYPE;
    original invoice_payment_transactions%ROWTYPE;
    current_cash_paid NUMERIC(12, 2);
    current_cash_refunded NUMERIC(12, 2);
BEGIN
    SELECT * INTO invoice_row
    FROM invoices
    WHERE id = NEW.invoice_id
    FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Invoice for payment transaction does not exist';
    END IF;

    IF invoice_row.status IN ('draft', 'cancelled') THEN
        IF NEW.transaction_type = 'reversal' THEN
            RAISE EXCEPTION 'Payment reversals require an active released invoice';
        END IF;
        RAISE EXCEPTION 'Payments require an active released invoice';
    END IF;

    SELECT COALESCE(SUM(
        CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
    ), 0)
    INTO current_cash_paid
    FROM invoice_payment_transactions
    WHERE invoice_id = NEW.invoice_id;

    SELECT COALESCE(SUM(
        CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END
    ), 0)
    INTO current_cash_refunded
    FROM invoice_refund_transactions
    WHERE invoice_id = NEW.invoice_id;

    IF NEW.transaction_type = 'payment' THEN
        -- Cash above the adjusted balance is an overpayment and becomes the
        -- patient's credit balance on this invoice.
        RETURN NEW;
    END IF;

    SELECT * INTO original
    FROM invoice_payment_transactions
    WHERE id = NEW.reverses_transaction_id
    FOR UPDATE;

    IF NOT FOUND
        OR original.invoice_id <> NEW.invoice_id
        OR original.transaction_type <> 'payment'
    THEN
        RAISE EXCEPTION 'Reversal must reference a payment on the same invoice';
    END IF;
    IF NEW.amount_gross <> original.amount_gross THEN
        RAISE EXCEPTION 'Reversal amount must match the original payment';
    END IF;
    IF EXISTS (
        SELECT 1 FROM invoice_payment_transactions reversal
        WHERE reversal.reverses_transaction_id = original.id
          AND reversal.transaction_type = 'reversal'
    ) THEN
        RAISE EXCEPTION 'Payment was already reversed';
    END IF;
    IF current_cash_paid - original.amount_gross < current_cash_refunded THEN
        RAISE EXCEPTION 'Payment cannot be reversed after its cash was refunded';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

-- 2. Link external-invoice allocation reversals caused by a credit note.
ALTER TABLE external_invoice_patient_invoice_allocations
    ADD COLUMN IF NOT EXISTS reversed_by_credit_note_id UUID
        REFERENCES invoice_credit_note_transactions(id) ON DELETE RESTRICT,
    ADD COLUMN IF NOT EXISTS reversed_released_gross NUMERIC(12, 2);

CREATE INDEX IF NOT EXISTS idx_ext_inv_alloc_reversed_by_cn
    ON external_invoice_patient_invoice_allocations(reversed_by_credit_note_id)
    WHERE reversed_by_credit_note_id IS NOT NULL;

COMMENT ON COLUMN external_invoice_patient_invoice_allocations.reversed_by_credit_note_id IS
    'Credit note transaction that released this allocation, so reversing the credit note can verify and restore supplier-receipt linkage.';
COMMENT ON COLUMN external_invoice_patient_invoice_allocations.reversed_released_gross IS
    'Exact gross portion released back to the supplier receipt by the credit note (differs from amount_gross on partial-credit splits).';

-- 3. Drop per-component <= 0 CHECKs on invoice_storno_documents (exact
--    negation of invoice.total_net/total_vat/total_gross is enforced by
--    validate_invoice_storno_document; amount_gross <= 0 remains).
DO $$
DECLARE
    rec RECORD;
BEGIN
    FOR rec IN
        SELECT conname
        FROM pg_constraint
        WHERE conrelid = 'invoice_storno_documents'::regclass
          AND contype = 'c'
          AND (
              pg_get_constraintdef(oid) = 'CHECK ((amount_net <= (0)::numeric))'
              OR pg_get_constraintdef(oid) = 'CHECK ((amount_vat <= (0)::numeric))'
          )
    LOOP
        EXECUTE format(
            'ALTER TABLE invoice_storno_documents DROP CONSTRAINT IF EXISTS %I',
            rec.conname
        );
    END LOOP;
END
$$;

-- 4. Freeze currency and invoice_type on released invoices.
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

-- 5. Track Mollie auto-capture request timestamp so captures are not repeated.
ALTER TABLE mollie_payments
    ADD COLUMN IF NOT EXISTS capture_requested_at TIMESTAMPTZ;

-- 6. External invoice receivable balances: free 100%-credited concierge sale
--    invoices and expose released-only receivable totals alongside draft-reserved
--    totals.
CREATE OR REPLACE VIEW external_invoice_receivable_balances AS
SELECT external.id AS external_invoice_id,
       CASE WHEN external.invoice_scope = 'company' OR covering_service.id IS NOT NULL
                 OR concierge_sale.billed THEN 0
            ELSE GREATEST(external.patient_receivable_gross - COALESCE(waiver.waived_gross, 0), 0)
       END::NUMERIC(12, 2) AS patient_receivable_gross,
       COALESCE(SUM(allocation.amount_gross) FILTER (
           WHERE allocation.reversed_at IS NULL
             AND external.status <> 'cancelled'
             AND patient_invoice.status <> 'cancelled'
       ), 0)::NUMERIC(12, 2) AS allocated_receivable_gross,
       CASE WHEN external.invoice_scope = 'company' OR covering_service.id IS NOT NULL
                 OR concierge_sale.billed THEN 0
            ELSE GREATEST(
                external.patient_receivable_gross
                - COALESCE(waiver.waived_gross, 0)
                - COALESCE(SUM(allocation.amount_gross) FILTER (
                    WHERE allocation.reversed_at IS NULL
                      AND external.status <> 'cancelled'
                      AND patient_invoice.status <> 'cancelled'
                ), 0), 0)
       END::NUMERIC(12, 2) AS remaining_receivable_gross,
       (covering_service.id IS NOT NULL) AS order_service_billed,
       CASE WHEN external.invoice_scope = 'company' OR covering_service.id IS NOT NULL
                 OR concierge_sale.billed THEN 0
            ELSE LEAST(COALESCE(waiver.waived_gross, 0), GREATEST(external.patient_receivable_gross, 0))
       END::NUMERIC(12, 2) AS waived_receivable_gross,
       COALESCE(concierge_sale.billed, false) AS concierge_sale_billed,
       COALESCE(SUM(allocation.amount_gross) FILTER (
           WHERE allocation.reversed_at IS NULL
             AND external.status <> 'cancelled'
             AND patient_invoice.status NOT IN ('draft', 'cancelled')
       ), 0)::NUMERIC(12, 2) AS released_allocated_receivable_gross,
       CASE WHEN external.invoice_scope = 'company' OR covering_service.id IS NOT NULL
                 OR concierge_sale.billed THEN 0
            ELSE GREATEST(
                external.patient_receivable_gross
                - COALESCE(waiver.waived_gross, 0)
                - COALESCE(SUM(allocation.amount_gross) FILTER (
                    WHERE allocation.reversed_at IS NULL
                      AND external.status <> 'cancelled'
                      AND patient_invoice.status NOT IN ('draft', 'cancelled')
                ), 0), 0)
       END::NUMERIC(12, 2) AS released_remaining_receivable_gross
FROM external_invoices external
LEFT JOIN order_leistungen covering_service
       ON covering_service.id = external.order_leistung_id
      AND covering_service.status <> 'cancelled'
LEFT JOIN LATERAL (
    SELECT SUM(active_waiver.amount_gross) AS waived_gross
    FROM external_invoice_rebilling_waivers active_waiver
    WHERE active_waiver.external_invoice_id = external.id
      AND active_waiver.reversed_at IS NULL
) waiver ON true
LEFT JOIN LATERAL (
    SELECT true AS billed
    FROM concierge_receipt_services receipt_service
    JOIN invoice_concierge_service_lines sale_link
      ON sale_link.concierge_service_id = receipt_service.concierge_service_id
    JOIN invoices sale_invoice
      ON sale_invoice.id = sale_link.invoice_id
     AND sale_invoice.status <> 'cancelled'
     AND (
         sale_invoice.status = 'draft'
         OR sale_invoice.total_gross <= 0
         OR sale_invoice.credited_amount < sale_invoice.total_gross
     )
    WHERE receipt_service.external_invoice_id = external.id
    LIMIT 1
) concierge_sale ON true
LEFT JOIN external_invoice_patient_invoice_allocations allocation
       ON allocation.external_invoice_id = external.id
LEFT JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
GROUP BY external.id, external.invoice_scope, external.patient_receivable_gross,
         covering_service.id, waiver.waived_gross, concierge_sale.billed;

CREATE OR REPLACE FUNCTION concierge_service_refuse_second_billing()
RETURNS TRIGGER
LANGUAGE plpgsql
AS $$
DECLARE
    v_service_id UUID;
BEGIN
    IF TG_TABLE_NAME = 'invoice_concierge_service_lines' THEN
        v_service_id := NEW.concierge_service_id;
    ELSE
        IF NEW.reversed_at IS NOT NULL THEN
            RETURN NEW;
        END IF;
        SELECT receipt_service.concierge_service_id INTO v_service_id
        FROM concierge_receipt_services receipt_service
        WHERE receipt_service.external_invoice_id = NEW.external_invoice_id;
        IF v_service_id IS NULL THEN
            RETURN NEW;
        END IF;
    END IF;

    PERFORM 1 FROM concierge_services WHERE id = v_service_id FOR UPDATE;

    IF TG_TABLE_NAME = 'invoice_concierge_service_lines' THEN
        IF EXISTS (
            SELECT 1
            FROM concierge_receipt_services receipt_service
            JOIN external_invoices external
              ON external.id = receipt_service.external_invoice_id
             AND external.status <> 'cancelled'
            JOIN external_invoice_patient_invoice_allocations allocation
              ON allocation.external_invoice_id = receipt_service.external_invoice_id
             AND allocation.reversed_at IS NULL
            JOIN invoices rebilling ON rebilling.id = allocation.patient_invoice_id
             AND rebilling.status <> 'cancelled'
             AND (
                 rebilling.status = 'draft'
                 OR rebilling.total_gross <= 0
                 OR rebilling.credited_amount < rebilling.total_gross
             )
            WHERE receipt_service.concierge_service_id = v_service_id
        ) THEN
            RAISE EXCEPTION 'concierge service % is already billed through its receipt', v_service_id
                USING ERRCODE = '23514', CONSTRAINT = 'concierge_service_billed_once';
        END IF;
    ELSIF EXISTS (
        SELECT 1
        FROM invoice_concierge_service_lines sale_link
        JOIN invoices sale_invoice ON sale_invoice.id = sale_link.invoice_id
         AND sale_invoice.status <> 'cancelled'
         AND (
             sale_invoice.status = 'draft'
             OR sale_invoice.total_gross <= 0
             OR sale_invoice.credited_amount < sale_invoice.total_gross
         )
        WHERE sale_link.concierge_service_id = v_service_id
    ) THEN
        RAISE EXCEPTION 'concierge service % is already billed at its sale price', v_service_id
            USING ERRCODE = '23514', CONSTRAINT = 'concierge_service_billed_once';
    END IF;
    RETURN NEW;
END;
$$;

-- 7. Cash account opening balance cannot be negative; tax profile date range valid.
CREATE OR REPLACE FUNCTION maintain_company_financial_account_updated_at()
RETURNS trigger
LANGUAGE plpgsql
AS $$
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
    NEW.updated_at := now();
    RETURN NEW;
END;
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = 'tax_profiles'::regclass
          AND conname = 'tax_profiles_valid_date_range'
    ) THEN
        ALTER TABLE tax_profiles
            ADD CONSTRAINT tax_profiles_valid_date_range
            CHECK (valid_to IS NULL OR valid_to >= valid_from) NOT VALID;
    END IF;
END
$$;

-- 8. Include incoming cross-quote advance allocations in quote_recorded_cash_received_at.
CREATE OR REPLACE FUNCTION quote_recorded_cash_received_at(quote_uuid UUID) RETURNS TIMESTAMPTZ
LANGUAGE sql STABLE AS $$
    SELECT CASE WHEN quote_recorded_cash_paid(quote_uuid) > 0 THEN
        GREATEST(
            (
                SELECT MAX(payment.received_on)::TIMESTAMPTZ
                FROM invoice_payment_transactions payment
                JOIN invoices invoice ON invoice.id = payment.invoice_id
                WHERE invoice.quote_id = quote_uuid
                  AND invoice.status NOT IN ('draft', 'cancelled')
                  AND payment.transaction_type = 'payment'
                  AND NOT EXISTS (
                      SELECT 1 FROM invoice_payment_transactions reversal
                      WHERE reversal.reverses_transaction_id = payment.id
                  )
            ),
            (
                SELECT MAX(
                    COALESCE(
                        (
                            SELECT MAX(adv_payment.received_on)::TIMESTAMPTZ
                            FROM invoice_payment_transactions adv_payment
                            WHERE adv_payment.invoice_id = allocation.advance_invoice_id
                              AND adv_payment.transaction_type = 'payment'
                              AND NOT EXISTS (
                                  SELECT 1 FROM invoice_payment_transactions reversal
                                  WHERE reversal.reverses_transaction_id = adv_payment.id
                              )
                        ),
                        allocation.created_at
                    )
                )
                FROM invoice_prepayment_allocations allocation
                JOIN invoices target ON target.id = allocation.target_invoice_id
                JOIN invoices advance ON advance.id = allocation.advance_invoice_id
                WHERE target.quote_id = quote_uuid
                  AND target.status NOT IN ('draft', 'cancelled')
                  AND advance.quote_id IS DISTINCT FROM quote_uuid
            )
        )
    END;
$$;

-- 9. Bind pending DATEV OAuth states to the initiating GMed token family.
ALTER TABLE datev_oauth_pending
    ADD COLUMN IF NOT EXISTS family_id UUID REFERENCES token_families(id) ON DELETE CASCADE;
