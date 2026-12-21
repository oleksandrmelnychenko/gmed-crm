-- Taking the supplier payment of a receipt back and paying the same receipt
-- out must not pass each other: both take the receipt row first.
CREATE OR REPLACE FUNCTION guard_concierge_paid_out_payment_reversal()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    expense UUID;
BEGIN
    IF NEW.transaction_type <> 'reversal' THEN
        RETURN NEW;
    END IF;
    SELECT invoice.source_concierge_expense_id INTO expense
    FROM external_invoices invoice
    WHERE invoice.id = NEW.external_invoice_id;
    IF expense IS NULL THEN
        RETURN NEW;
    END IF;
    PERFORM 1 FROM concierge_expense_submissions WHERE id = expense FOR UPDATE;
    IF concierge_expense_active_payout(expense) IS NOT NULL THEN
        RAISE EXCEPTION 'The receipt is in a concierge payout; reverse the payout first'
            USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
