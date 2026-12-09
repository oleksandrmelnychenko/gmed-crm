-- Yearly gapless sequential numbers (`CON-YYYY-NNNN`, e.g. `CON-2026-0001`)
-- for posted Concierge receipt expenses (`external_invoices.external_invoice_number`).
--
-- Like `invoice_number_counter` and `invoice_document_number_counters`, the
-- per-year counter row is locked by the posting transaction so a rolled-back
-- post does not burn a number and each calendar year starts at `0001`.
-- Existing legacy `CON-<32-hex>` rows in `external_invoices` remain untouched
-- (historical posted numbers are immutable).

CREATE TABLE IF NOT EXISTS concierge_expense_invoice_number_counters (
    year INTEGER PRIMARY KEY CHECK (year BETWEEN 2000 AND 9999),
    last_value BIGINT NOT NULL CHECK (last_value >= 0)
);

COMMENT ON TABLE concierge_expense_invoice_number_counters IS
    'Last issued yearly sequential number for posted Concierge receipt external invoices (CON-YYYY-NNNN); locked inside the posting transaction so the range has no gaps.';

-- Seed from any already-present `CON-YYYY-NNNN` rows without touching legacy
-- `CON-<hex>` rows; safe to re-run.
INSERT INTO concierge_expense_invoice_number_counters (year, last_value)
SELECT parsed.year, MAX(parsed.seq)
FROM (
    SELECT
        substring(external_invoice_number FROM '^CON-([0-9]{4})-[0-9]{1,18}$')::integer AS year,
        substring(external_invoice_number FROM '^CON-[0-9]{4}-([0-9]{1,18})$')::bigint AS seq
    FROM external_invoices
    WHERE external_invoice_number ~ '^CON-[0-9]{4}-[0-9]{1,18}$'
) AS parsed
WHERE parsed.year BETWEEN 2000 AND 9999
GROUP BY parsed.year
ON CONFLICT (year) DO UPDATE
    SET last_value = GREATEST(
        concierge_expense_invoice_number_counters.last_value,
        EXCLUDED.last_value
    );
