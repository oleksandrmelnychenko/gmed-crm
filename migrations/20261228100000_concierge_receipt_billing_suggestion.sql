-- Who should bear a receipt in the view of whoever filed it (owner 2026-12-22:
-- a proposal only). Billing decides as before; nothing is computed from it.
ALTER TABLE concierge_expense_submissions
    ADD COLUMN IF NOT EXISTS billing_suggestion TEXT
        CHECK (billing_suggestion IN ('patient', 'agency'));

COMMENT ON COLUMN concierge_expense_submissions.billing_suggestion IS
    'Proposal of the author for Billing: re-bill the patient or bear it as an agency cost. Never a decision.';
