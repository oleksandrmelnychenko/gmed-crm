-- A company card belongs to the concierge who carries it: he names it on a
-- receipt, and the review books the receipt on that account.
ALTER TABLE company_financial_accounts
    ADD COLUMN IF NOT EXISTS holder_user_id UUID REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE company_financial_accounts
    DROP CONSTRAINT IF EXISTS company_financial_account_holder_card;
ALTER TABLE company_financial_accounts
    ADD CONSTRAINT company_financial_account_holder_card
    CHECK (holder_user_id IS NULL OR account_type = 'card');

ALTER TABLE concierge_expense_submissions
    ADD COLUMN IF NOT EXISTS paid_account_id UUID
        REFERENCES company_financial_accounts(id) ON DELETE RESTRICT;
