-- A concierge who paid a receipt out of his own pocket gets the money back
-- later, usually for several receipts in one bank transfer. Until now the
-- approval of such a receipt booked a payment from a GMED bank account right
-- away: a bank line per receipt on a day no money moved, and «reimbursed»
-- meant «approved».
--
-- From here on the approval books the receipt against a clearing account
-- (what GMED owes its concierges), so the supplier invoice is still paid by
-- the agency and can be re-billed to the patient at once. The payout is one
-- internal transfer from a real account to the clearing account, with the
-- list of receipts it covers. Receipts approved the old way stay as they are.

ALTER TABLE company_financial_accounts
    ADD COLUMN IF NOT EXISTS is_concierge_clearing BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE company_financial_accounts
    DROP CONSTRAINT IF EXISTS company_financial_account_concierge_clearing_shape;
ALTER TABLE company_financial_accounts
    ADD CONSTRAINT company_financial_account_concierge_clearing_shape CHECK (
        NOT is_concierge_clearing
        OR (account_type = 'other' AND NOT is_default AND is_active AND opening_balance = 0)
    );

CREATE UNIQUE INDEX IF NOT EXISTS uq_company_financial_account_concierge_clearing
    ON company_financial_accounts(currency)
    WHERE is_concierge_clearing;

-- One clearing account per currency, made on first use: a fresh database has
-- no user yet who could own it.
CREATE OR REPLACE FUNCTION concierge_expense_clearing_account(p_currency TEXT, p_actor UUID)
RETURNS UUID
LANGUAGE plpgsql
AS $$
DECLARE
    account_id UUID;
BEGIN
    SELECT id INTO account_id
    FROM company_financial_accounts
    WHERE is_concierge_clearing AND currency = upper(p_currency);
    IF account_id IS NOT NULL THEN
        RETURN account_id;
    END IF;
    INSERT INTO company_financial_accounts (
        name, account_type, currency, opening_balance, opening_balance_on,
        is_default, is_active, created_by, is_concierge_clearing
    ) VALUES (
        'Verrechnungskonto Concierge-Auslagen ' || upper(p_currency), 'other', upper(p_currency),
        0, DATE '2020-01-01', false, true, p_actor, true
    )
    ON CONFLICT DO NOTHING
    RETURNING id INTO account_id;
    IF account_id IS NULL THEN
        SELECT id INTO account_id
        FROM company_financial_accounts
        WHERE is_concierge_clearing AND currency = upper(p_currency);
    END IF;
    IF account_id IS NULL THEN
        RAISE EXCEPTION 'Concierge clearing account could not be created';
    END IF;
    RETURN account_id;
END;
$$;

-- The clearing account is not an account anybody manages by hand.
CREATE OR REPLACE FUNCTION guard_concierge_clearing_account()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.is_concierge_clearing THEN
            RAISE EXCEPTION 'The concierge clearing account cannot be deleted';
        END IF;
        RETURN OLD;
    END IF;
    IF NEW.is_concierge_clearing IS DISTINCT FROM OLD.is_concierge_clearing THEN
        RAISE EXCEPTION 'An account cannot become or stop being the concierge clearing account';
    END IF;
    IF OLD.is_concierge_clearing AND (
        NEW.name IS DISTINCT FROM OLD.name
        OR NEW.is_active IS DISTINCT FROM OLD.is_active
        OR NEW.opening_balance IS DISTINCT FROM OLD.opening_balance
        OR NEW.opening_balance_on IS DISTINCT FROM OLD.opening_balance_on
        OR NEW.iban IS DISTINCT FROM OLD.iban
    ) THEN
        RAISE EXCEPTION 'The concierge clearing account cannot be changed';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_clearing_account_trigger ON company_financial_accounts;
CREATE TRIGGER guard_concierge_clearing_account_trigger
    BEFORE UPDATE OR DELETE ON company_financial_accounts
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_clearing_account();

CREATE OR REPLACE FUNCTION is_concierge_clearing_account(p_account UUID)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
AS $$
    SELECT COALESCE(
        (SELECT is_concierge_clearing FROM company_financial_accounts WHERE id = p_account),
        false
    );
$$;

-- Only the payment of a receipt a concierge paid himself goes through it.
CREATE OR REPLACE FUNCTION guard_concierge_clearing_provider_payment()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NOT is_concierge_clearing_account(NEW.financial_account_id) THEN
        RETURN NEW;
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM external_invoices invoice
        JOIN concierge_expense_submissions submission
          ON submission.id = invoice.source_concierge_expense_id
        WHERE invoice.id = NEW.external_invoice_id
          AND submission.paid_by_submitter
    ) THEN
        RAISE EXCEPTION 'The concierge clearing account takes only receipts a concierge paid himself';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_clearing_provider_payment_trigger
    ON external_invoice_provider_payment_transactions;
CREATE TRIGGER guard_concierge_clearing_provider_payment_trigger
    BEFORE INSERT ON external_invoice_provider_payment_transactions
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_clearing_provider_payment();

CREATE OR REPLACE FUNCTION guard_concierge_clearing_accounting_entry()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.financial_account_id IS NULL
       OR NOT is_concierge_clearing_account(NEW.financial_account_id) THEN
        RETURN NEW;
    END IF;
    IF NEW.source_external_provider_payment_transaction_id IS NULL OR NOT EXISTS (
        SELECT 1
        FROM external_invoice_provider_payment_transactions payment
        WHERE payment.id = NEW.source_external_provider_payment_transaction_id
          AND payment.financial_account_id = NEW.financial_account_id
    ) THEN
        RAISE EXCEPTION 'The concierge clearing account takes only receipts a concierge paid himself';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_clearing_accounting_entry_trigger ON accounting_entries;
CREATE TRIGGER guard_concierge_clearing_accounting_entry_trigger
    BEFORE INSERT OR UPDATE OF financial_account_id ON accounting_entries
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_clearing_accounting_entry();

CREATE OR REPLACE FUNCTION guard_concierge_clearing_adjustment()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF is_concierge_clearing_account(NEW.financial_account_id) THEN
        RAISE EXCEPTION 'The concierge clearing account takes no manual adjustments';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_clearing_adjustment_trigger
    ON company_financial_account_adjustments;
CREATE TRIGGER guard_concierge_clearing_adjustment_trigger
    BEFORE INSERT ON company_financial_account_adjustments
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_clearing_adjustment();

-- Money reaches the clearing account only as a payout (or its reversal),
-- which says so for its own transaction; an ordinary internal transfer
-- could otherwise settle or undo a payout behind its record.
CREATE OR REPLACE FUNCTION guard_concierge_clearing_transfer()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF (is_concierge_clearing_account(NEW.source_account_id)
        OR is_concierge_clearing_account(NEW.target_account_id))
       AND COALESCE(current_setting('gmed.concierge_payout', true), '') <> 'on'
    THEN
        RAISE EXCEPTION 'The concierge clearing account moves only through a concierge payout';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_clearing_transfer_trigger
    ON company_financial_account_transfers;
CREATE TRIGGER guard_concierge_clearing_transfer_trigger
    BEFORE INSERT ON company_financial_account_transfers
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_clearing_transfer();

CREATE TABLE IF NOT EXISTS concierge_expense_payouts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    request_id UUID NOT NULL UNIQUE,
    concierge_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    source_account_id UUID NOT NULL
        REFERENCES company_financial_accounts(id) ON DELETE RESTRICT,
    clearing_account_id UUID NOT NULL
        REFERENCES company_financial_accounts(id) ON DELETE RESTRICT,
    transfer_id UUID NOT NULL UNIQUE
        REFERENCES company_financial_account_transfers(id) ON DELETE RESTRICT,
    amount NUMERIC(14, 2) NOT NULL CHECK (amount > 0),
    currency TEXT NOT NULL CHECK (currency = upper(currency) AND currency ~ '^[A-Z]{3}$'),
    paid_on DATE NOT NULL,
    reference TEXT CHECK (reference IS NULL OR length(trim(reference)) BETWEEN 1 AND 120),
    note TEXT CHECK (note IS NULL OR length(note) <= 2000),
    created_by UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_concierge_expense_payouts_concierge
    ON concierge_expense_payouts(concierge_user_id, paid_on DESC, created_at DESC);

CREATE TABLE IF NOT EXISTS concierge_expense_payout_items (
    payout_id UUID NOT NULL REFERENCES concierge_expense_payouts(id) ON DELETE RESTRICT,
    expense_id UUID NOT NULL REFERENCES concierge_expense_submissions(id) ON DELETE RESTRICT,
    amount_gross NUMERIC(12, 2) NOT NULL CHECK (amount_gross > 0),
    PRIMARY KEY (payout_id, expense_id)
);

CREATE INDEX IF NOT EXISTS idx_concierge_expense_payout_items_expense
    ON concierge_expense_payout_items(expense_id);

CREATE TABLE IF NOT EXISTS concierge_expense_payout_reversals (
    payout_id UUID PRIMARY KEY REFERENCES concierge_expense_payouts(id) ON DELETE RESTRICT,
    request_id UUID NOT NULL UNIQUE,
    transfer_id UUID NOT NULL UNIQUE
        REFERENCES company_financial_account_transfers(id) ON DELETE RESTRICT,
    effective_on DATE NOT NULL,
    reason TEXT NOT NULL CHECK (length(trim(reason)) BETWEEN 1 AND 120),
    created_by UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

COMMENT ON TABLE concierge_expense_payouts IS
    'One reimbursement transfer to a concierge for receipts he paid himself; append-only, undone by a row in concierge_expense_payout_reversals.';

-- A payout in force is one without a reversal.
CREATE OR REPLACE FUNCTION concierge_expense_active_payout(p_expense UUID)
RETURNS UUID
LANGUAGE sql
STABLE
AS $$
    SELECT item.payout_id
    FROM concierge_expense_payout_items item
    WHERE item.expense_id = p_expense
      AND NOT EXISTS (
          SELECT 1 FROM concierge_expense_payout_reversals reversal
          WHERE reversal.payout_id = item.payout_id
      )
    LIMIT 1;
$$;

-- A receipt is paid out once: the row lock makes two payouts wait for each other.
CREATE OR REPLACE FUNCTION guard_concierge_expense_payout_item()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    PERFORM 1 FROM concierge_expense_submissions WHERE id = NEW.expense_id FOR UPDATE;
    IF EXISTS (
        SELECT 1
        FROM concierge_expense_payout_items item
        WHERE item.expense_id = NEW.expense_id
          AND item.payout_id <> NEW.payout_id
          AND NOT EXISTS (
              SELECT 1 FROM concierge_expense_payout_reversals reversal
              WHERE reversal.payout_id = item.payout_id
          )
    ) THEN
        RAISE EXCEPTION 'The receipt is already in a payout';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_expense_payout_item_trigger ON concierge_expense_payout_items;
CREATE TRIGGER guard_concierge_expense_payout_item_trigger
    BEFORE INSERT ON concierge_expense_payout_items
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_expense_payout_item();

CREATE OR REPLACE FUNCTION prevent_concierge_expense_payout_mutation()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'Concierge payouts are append-only';
END;
$$;

DROP TRIGGER IF EXISTS concierge_expense_payouts_append_only ON concierge_expense_payouts;
CREATE TRIGGER concierge_expense_payouts_append_only
    BEFORE UPDATE OR DELETE ON concierge_expense_payouts
    FOR EACH ROW EXECUTE FUNCTION prevent_concierge_expense_payout_mutation();
DROP TRIGGER IF EXISTS concierge_expense_payout_items_append_only ON concierge_expense_payout_items;
CREATE TRIGGER concierge_expense_payout_items_append_only
    BEFORE UPDATE OR DELETE ON concierge_expense_payout_items
    FOR EACH ROW EXECUTE FUNCTION prevent_concierge_expense_payout_mutation();
DROP TRIGGER IF EXISTS concierge_expense_payout_reversals_append_only ON concierge_expense_payout_reversals;
CREATE TRIGGER concierge_expense_payout_reversals_append_only
    BEFORE UPDATE OR DELETE ON concierge_expense_payout_reversals
    FOR EACH ROW EXECUTE FUNCTION prevent_concierge_expense_payout_mutation();

-- A receipt the concierge already has the money for is not taken back from
-- under its payout: the payout is reversed first.
CREATE OR REPLACE FUNCTION guard_concierge_paid_out_payment_reversal()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.transaction_type = 'reversal' AND EXISTS (
        SELECT 1
        FROM external_invoices invoice
        WHERE invoice.id = NEW.external_invoice_id
          AND invoice.source_concierge_expense_id IS NOT NULL
          AND concierge_expense_active_payout(invoice.source_concierge_expense_id) IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'The receipt is in a concierge payout; reverse the payout first'
            USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_paid_out_payment_reversal_trigger
    ON external_invoice_provider_payment_transactions;
CREATE TRIGGER guard_concierge_paid_out_payment_reversal_trigger
    BEFORE INSERT ON external_invoice_provider_payment_transactions
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_paid_out_payment_reversal();
