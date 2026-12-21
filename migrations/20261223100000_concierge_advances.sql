-- Money a concierge gets in advance (cash or a transfer), and what he hands
-- back. It moves between a real account and the concierge clearing account,
-- the same one his approved receipts are booked on, so the company balance
-- drops on the day the money leaves and an approved receipt only uses up what
-- he already has. Nothing is refused for lack of balance: a concierge who
-- spent more than he was given is owed the difference, and the next advance
-- settles it.

CREATE TABLE IF NOT EXISTS concierge_advances (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    request_id UUID NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('issue', 'return')),
    concierge_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    account_id UUID NOT NULL REFERENCES company_financial_accounts(id) ON DELETE RESTRICT,
    clearing_account_id UUID NOT NULL
        REFERENCES company_financial_accounts(id) ON DELETE RESTRICT,
    transfer_id UUID NOT NULL UNIQUE
        REFERENCES company_financial_account_transfers(id) ON DELETE RESTRICT,
    amount NUMERIC(14, 2) NOT NULL CHECK (amount > 0),
    currency TEXT NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    effective_on DATE NOT NULL,
    note TEXT CHECK (note IS NULL OR length(trim(note)) BETWEEN 1 AND 120),
    created_by UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_concierge_advances_concierge
    ON concierge_advances(concierge_user_id, effective_on DESC, created_at DESC);

CREATE TABLE IF NOT EXISTS concierge_advance_reversals (
    advance_id UUID PRIMARY KEY REFERENCES concierge_advances(id) ON DELETE RESTRICT,
    request_id UUID NOT NULL UNIQUE,
    transfer_id UUID NOT NULL UNIQUE
        REFERENCES company_financial_account_transfers(id) ON DELETE RESTRICT,
    effective_on DATE NOT NULL,
    reason TEXT NOT NULL CHECK (length(trim(reason)) BETWEEN 1 AND 120),
    created_by UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

COMMENT ON TABLE concierge_advances IS
    'Money handed to a concierge in advance or handed back by him; append-only, undone by a row in concierge_advance_reversals.';

CREATE OR REPLACE FUNCTION prevent_concierge_advance_mutation()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'Concierge advances are append-only';
END;
$$;

DROP TRIGGER IF EXISTS concierge_advances_append_only ON concierge_advances;
CREATE TRIGGER concierge_advances_append_only
    BEFORE UPDATE OR DELETE ON concierge_advances
    FOR EACH ROW EXECUTE FUNCTION prevent_concierge_advance_mutation();
DROP TRIGGER IF EXISTS concierge_advance_reversals_append_only ON concierge_advance_reversals;
CREATE TRIGGER concierge_advance_reversals_append_only
    BEFORE UPDATE OR DELETE ON concierge_advance_reversals
    FOR EACH ROW EXECUTE FUNCTION prevent_concierge_advance_mutation();

-- A receipt paid from the advance is booked like one the concierge paid
-- himself (on the clearing account), but it is not reimbursed by a payout.
ALTER TABLE concierge_expense_submissions
    ADD COLUMN IF NOT EXISTS from_advance BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE concierge_expense_submissions
    DROP CONSTRAINT IF EXISTS concierge_expense_submissions_from_advance_check;
ALTER TABLE concierge_expense_submissions
    ADD CONSTRAINT concierge_expense_submissions_from_advance_check
    CHECK (NOT from_advance OR paid_by_submitter);

CREATE OR REPLACE FUNCTION guard_concierge_payout_item_not_from_advance()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM concierge_expense_submissions
        WHERE id = NEW.expense_id AND from_advance
    ) THEN
        RAISE EXCEPTION 'A receipt paid from an advance is not paid out';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS guard_concierge_payout_item_not_from_advance_trigger
    ON concierge_expense_payout_items;
CREATE TRIGGER guard_concierge_payout_item_not_from_advance_trigger
    BEFORE INSERT ON concierge_expense_payout_items
    FOR EACH ROW
    EXECUTE FUNCTION guard_concierge_payout_item_not_from_advance();

-- What each concierge holds: given - handed back - approved receipts paid
-- from it. Receipts waiting for the review stand apart.
CREATE OR REPLACE VIEW concierge_advance_balances AS
WITH moves AS (
    SELECT advance.concierge_user_id, advance.currency,
           CASE WHEN advance.kind = 'issue' THEN advance.amount ELSE 0 END AS issued,
           CASE WHEN advance.kind = 'return' THEN advance.amount ELSE 0 END AS returned,
           0::numeric AS spent, 0::numeric AS pending
    FROM concierge_advances advance
    WHERE NOT EXISTS (
        SELECT 1 FROM concierge_advance_reversals reversal
        WHERE reversal.advance_id = advance.id
    )
    UNION ALL
    SELECT submission.submitted_by, upper(submission.currency), 0, 0,
           CASE WHEN payment.transaction_type = 'payment'
                THEN payment.amount_gross ELSE -payment.amount_gross END, 0
    FROM concierge_expense_submissions submission
    JOIN external_invoices invoice ON invoice.source_concierge_expense_id = submission.id
    JOIN external_invoice_provider_payment_transactions payment
      ON payment.external_invoice_id = invoice.id
    WHERE submission.from_advance
      AND is_concierge_clearing_account(payment.financial_account_id)
    UNION ALL
    SELECT submission.submitted_by, upper(submission.currency), 0, 0, 0,
           submission.amount_gross
    FROM concierge_expense_submissions submission
    WHERE submission.from_advance
      AND NOT EXISTS (
          SELECT 1 FROM concierge_expense_review_events event
          WHERE event.expense_id = submission.id
      )
)
SELECT concierge_user_id, currency,
       SUM(issued) AS issued, SUM(returned) AS returned,
       SUM(spent) AS spent, SUM(pending) AS pending,
       SUM(issued) - SUM(returned) - SUM(spent) AS balance
FROM moves
GROUP BY concierge_user_id, currency;

-- What a purchase may cost. A mark to compare the receipts with, never a
-- barrier: a dearer receipt is still taken.
ALTER TABLE tasks ADD COLUMN IF NOT EXISTS purchase_limit NUMERIC(12, 2);
ALTER TABLE tasks DROP CONSTRAINT IF EXISTS tasks_purchase_limit_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_purchase_limit_check
    CHECK (purchase_limit IS NULL OR purchase_limit > 0);

-- Receipts on a task, without the rejected and the reversed ones.
CREATE OR REPLACE FUNCTION concierge_task_receipts_total(p_task UUID)
RETURNS NUMERIC
LANGUAGE sql
STABLE
AS $$
    SELECT COALESCE(SUM(submission.amount_gross), 0)
    FROM concierge_expense_submissions submission
    WHERE submission.task_id = p_task
      AND NOT EXISTS (
          SELECT 1 FROM concierge_expense_review_events event
          WHERE event.expense_id = submission.id
            AND event.action IN ('rejected', 'reversed')
      );
$$;
