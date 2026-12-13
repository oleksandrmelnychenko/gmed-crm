-- The SHA-256 of a stored document's file (owner 2026-12-13): staff are warned
-- when they upload a file whose content is already in the archive, whatever
-- its name. Filled on every new file; older files are hashed by a background
-- pass, which marks a file it cannot read so it is not retried forever.
ALTER TABLE documents
    ADD COLUMN IF NOT EXISTS content_sha256 TEXT
        CHECK (content_sha256 IS NULL OR content_sha256 ~ '^[0-9a-f]{64}$'),
    ADD COLUMN IF NOT EXISTS content_sha256_unreadable BOOLEAN NOT NULL DEFAULT false;

CREATE INDEX IF NOT EXISTS idx_documents_content_sha256
    ON documents(content_sha256)
    WHERE content_sha256 IS NOT NULL;

-- A concierge receipt stays immutable; the only change allowed besides the
-- reimbursement sync is filling its missing content hash once (backfill).
CREATE OR REPLACE FUNCTION protect_concierge_expense_receipt_document()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    is_receipt BOOLEAN;
    reimbursement_sync_only BOOLEAN;
    content_hash_fill_only BOOLEAN;
BEGIN
    SELECT EXISTS (
        SELECT 1
        FROM concierge_expense_submissions submission
        WHERE submission.receipt_document_id = OLD.id
    ) INTO is_receipt;

    IF NOT is_receipt THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        RETURN NEW;
    END IF;

    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'concierge expense receipt documents are immutable';
    END IF;

    content_hash_fill_only := (
        (to_jsonb(NEW) - ARRAY['content_sha256', 'content_sha256_unreadable'])
            IS NOT DISTINCT FROM
        (to_jsonb(OLD) - ARRAY['content_sha256', 'content_sha256_unreadable'])
    )
    AND OLD.content_sha256 IS NULL;

    IF content_hash_fill_only THEN
        RETURN NEW;
    END IF;

    reimbursement_sync_only := (
        (to_jsonb(NEW) - ARRAY[
            'financial_status',
            'payment_date',
            'payment_method',
            'access_category',
            'updated_at'
        ]) IS NOT DISTINCT FROM (to_jsonb(OLD) - ARRAY[
            'financial_status',
            'payment_date',
            'payment_method',
            'access_category',
            'updated_at'
        ])
    )
    AND (
        NEW.access_category IS NOT DISTINCT FROM OLD.access_category
        OR (OLD.access_category IS NULL AND NEW.access_category = 'financial')
    )
    AND (
        (
            COALESCE(OLD.financial_status, 'open') <> 'reimbursed'
            AND NEW.financial_status = 'reimbursed'
        )
        OR (
            OLD.financial_status = 'reimbursed'
            AND COALESCE(NEW.financial_status, 'open') = 'open'
        )
    );

    IF NOT reimbursement_sync_only THEN
        RAISE EXCEPTION 'concierge expense receipt documents are immutable';
    END IF;

    RETURN NEW;
END;
$$;

-- Filling the hash is not a change of the document: `updated_at` stays.
DROP TRIGGER IF EXISTS set_updated_at_doc ON documents;
CREATE TRIGGER set_updated_at_doc
    BEFORE UPDATE ON documents
    FOR EACH ROW
    WHEN (
        (to_jsonb(OLD) - ARRAY['content_sha256', 'content_sha256_unreadable', 'updated_at'])
            IS DISTINCT FROM
        (to_jsonb(NEW) - ARRAY['content_sha256', 'content_sha256_unreadable', 'updated_at'])
    )
    EXECUTE FUNCTION trigger_set_updated_at();
