-- A receipt with a slip in it is corrected by its author while it waits for the
-- review (owner 2026-12-22). Receipts stay append-only: the correction is a new
-- receipt that names the one it replaces, and the replaced one is closed as
-- rejected in the same transaction, so no sum counts both.
ALTER TABLE concierge_expense_submissions
    ADD COLUMN IF NOT EXISTS replaces_submission_id UUID
        REFERENCES concierge_expense_submissions(id) ON DELETE RESTRICT;

-- One successor per receipt.
CREATE UNIQUE INDEX IF NOT EXISTS uq_concierge_expense_replaces
    ON concierge_expense_submissions(replaces_submission_id)
    WHERE replaces_submission_id IS NOT NULL;

-- Mostly the amount or the date was wrong, not the photo: a correction keeps
-- the file of the receipt it replaces. Between receipts that replace nothing
-- the same file stays refused, as before.
ALTER TABLE concierge_expense_submissions
    DROP CONSTRAINT IF EXISTS concierge_expense_submissions_receipt_document_id_key;
CREATE UNIQUE INDEX IF NOT EXISTS uq_concierge_expense_receipt_document
    ON concierge_expense_submissions(receipt_document_id)
    WHERE receipt_document_id IS NOT NULL AND replaces_submission_id IS NULL;
CREATE INDEX IF NOT EXISTS idx_concierge_expense_receipt_document
    ON concierge_expense_submissions(receipt_document_id);

DROP INDEX IF EXISTS uq_concierge_expense_task_receipt;
CREATE UNIQUE INDEX IF NOT EXISTS uq_concierge_expense_task_receipt
    ON concierge_expense_submissions(task_id, receipt_sha256)
    WHERE receipt_sha256 IS NOT NULL AND replaces_submission_id IS NULL;

ALTER TABLE concierge_expense_submissions
    DROP CONSTRAINT IF EXISTS concierge_expense_service_receipt_unique;
CREATE UNIQUE INDEX IF NOT EXISTS uq_concierge_expense_service_receipt
    ON concierge_expense_submissions(concierge_service_id, receipt_sha256)
    WHERE receipt_sha256 IS NOT NULL AND replaces_submission_id IS NULL;

COMMENT ON COLUMN concierge_expense_submissions.replaces_submission_id IS
    'The receipt this one corrects; the replaced receipt is closed as rejected and left out of the lists.';
