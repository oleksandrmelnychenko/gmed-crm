-- A receipt that was corrected no longer holds its file: whoever had mixed up
-- two photos can file the freed one again. A partial index cannot see that a
-- row was replaced, so the refusal of the same file on one task is checked on
-- insert instead; the task row is locked by every submission.
DROP INDEX IF EXISTS uq_concierge_expense_task_receipt;
DROP INDEX IF EXISTS uq_concierge_expense_service_receipt;
CREATE INDEX IF NOT EXISTS idx_concierge_expense_task_receipt
    ON concierge_expense_submissions(task_id, receipt_sha256)
    WHERE receipt_sha256 IS NOT NULL;

CREATE OR REPLACE FUNCTION refuse_duplicate_concierge_receipt_file()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.receipt_sha256 IS NULL THEN
        RETURN NEW;
    END IF;
    PERFORM 1 FROM tasks WHERE id = NEW.task_id FOR UPDATE;
    IF EXISTS (
        SELECT 1
        FROM concierge_expense_submissions other
        WHERE other.receipt_sha256 = NEW.receipt_sha256
          AND (other.task_id = NEW.task_id
               OR other.concierge_service_id = NEW.concierge_service_id)
          AND other.id IS DISTINCT FROM NEW.replaces_submission_id
          AND NOT EXISTS (
              SELECT 1 FROM concierge_expense_submissions correction
              WHERE correction.replaces_submission_id = other.id
          )
    ) THEN
        RAISE EXCEPTION 'this receipt file was already submitted'
            USING ERRCODE = 'unique_violation';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS refuse_duplicate_concierge_receipt_file_trigger
    ON concierge_expense_submissions;
CREATE TRIGGER refuse_duplicate_concierge_receipt_file_trigger
    BEFORE INSERT ON concierge_expense_submissions
    FOR EACH ROW EXECUTE FUNCTION refuse_duplicate_concierge_receipt_file();
