-- An outgoing invoice to a clinic, doctor or other counterparty may name the
-- order it was earned on (owner 2026-12-07). The link is internal: it is not
-- printed, not shown in the portal and does not make the invoice one of the
-- patient's invoices of that order (`invoices.order_id` stays empty for
-- counterparty invoices). The order's economics count such an invoice as
-- income from counterparties.

ALTER TABLE invoices
    ADD COLUMN IF NOT EXISTS related_order_id UUID REFERENCES orders(id) ON DELETE SET NULL;

ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_related_order_counterparty_chk,
    ADD CONSTRAINT invoices_related_order_counterparty_chk
        CHECK (related_order_id IS NULL OR invoice_scope = 'counterparty');

CREATE INDEX IF NOT EXISTS idx_invoices_related_order
    ON invoices(related_order_id)
    WHERE related_order_id IS NOT NULL;

COMMENT ON COLUMN invoices.related_order_id IS
    'Internal link of a counterparty invoice to the order it was earned on; never printed and never set on patient invoices.';
