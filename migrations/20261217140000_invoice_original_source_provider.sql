-- The original of an incoming invoice names the invoice's provider as its
-- issuing institution (owner 2026-12-17). Files uploaded from the order basket
-- left it empty although the invoice knew the provider.
--
-- A value set by hand stays. Concierge expense receipts are immutable and keep
-- the vendor they were filed with.
CREATE FUNCTION fill_invoice_original_source_provider()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    previous_provider UUID;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.provider_id IS NOT DISTINCT FROM OLD.provider_id
           AND NEW.source_document_id IS NOT DISTINCT FROM OLD.source_document_id THEN
            RETURN NULL;
        END IF;
        IF NEW.source_document_id IS NOT DISTINCT FROM OLD.source_document_id THEN
            previous_provider := OLD.provider_id;
        END IF;
    END IF;

    -- The invoice lost its provider again: so does the original, unless somebody
    -- has named another one on it since.
    IF NEW.provider_id IS NULL THEN
        UPDATE documents document
           SET source_provider_id = NULL,
               source_institution = CASE
                   WHEN document.source_institution = provider.name THEN NULL
                   ELSE document.source_institution
               END
          FROM providers provider
         WHERE document.id = NEW.source_document_id
           AND provider.id = previous_provider
           AND document.source_provider_id = previous_provider
           AND document.file_deleted_at IS NULL
           AND NOT EXISTS (
                SELECT 1 FROM concierge_expense_submissions submission
                 WHERE submission.receipt_document_id = document.id
           );
        RETURN NULL;
    END IF;

    UPDATE documents document
       SET source_provider_id = provider.id,
           source_institution = provider.name
      FROM providers provider
     WHERE document.id = NEW.source_document_id
       AND provider.id = NEW.provider_id
       AND document.file_deleted_at IS NULL
       AND (
            (document.source_provider_id IS NULL
             AND (NULLIF(btrim(document.source_institution), '') IS NULL
                  OR lower(btrim(document.source_institution)) = lower(btrim(provider.name))))
            OR document.source_provider_id = previous_provider
       )
       AND NOT EXISTS (
            SELECT 1 FROM concierge_expense_submissions submission
             WHERE submission.receipt_document_id = document.id
       );
    RETURN NULL;
END;
$$;

CREATE TRIGGER external_invoice_source_provider
    AFTER INSERT OR UPDATE OF provider_id, source_document_id ON external_invoices
    FOR EACH ROW
    WHEN (NEW.source_document_id IS NOT NULL)
    EXECUTE FUNCTION fill_invoice_original_source_provider();

UPDATE documents document
   SET source_provider_id = provider.id,
       source_institution = provider.name
  FROM external_invoices external
  JOIN providers provider ON provider.id = external.provider_id
 WHERE external.source_document_id = document.id
   AND document.file_deleted_at IS NULL
   AND document.source_provider_id IS NULL
   AND (NULLIF(btrim(document.source_institution), '') IS NULL
        OR lower(btrim(document.source_institution)) = lower(btrim(provider.name)))
   AND NOT EXISTS (
        SELECT 1 FROM concierge_expense_submissions submission
         WHERE submission.receipt_document_id = document.id
   );
