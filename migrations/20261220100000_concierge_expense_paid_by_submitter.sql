-- The concierge paid a receipt out of his own pocket: GMED owes him the
-- money back. For the books it is a GMED-paid expense (the reimbursement is
-- the payment); the marker only says who has to receive it.
ALTER TABLE concierge_expense_submissions
    ADD COLUMN IF NOT EXISTS paid_by_submitter BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE concierge_expense_submissions
    DROP CONSTRAINT IF EXISTS concierge_expense_submissions_paid_by_submitter_check;
ALTER TABLE concierge_expense_submissions
    ADD CONSTRAINT concierge_expense_submissions_paid_by_submitter_check
    CHECK (NOT paid_by_submitter OR paid_by = 'agency');
