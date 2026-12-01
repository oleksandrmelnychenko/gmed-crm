-- Client requirement 2026-12-01: the «basket» (Leistungskorb) of an order.
--
-- During an order staff collect what was actually delivered, each with a day
-- or a period, and GMED's paid outlays («Kostenübernahme») with the original
-- invoice attached. At the end Billing reviews the basket, may give
-- discounts and bills it on the final (or an interim) invoice. Plan is not
-- done: the basket is the truth.
--
-- A basket item is an ordinary order service (`order_leistungen`) added as
-- delivered:
--
-- * `service_date` is its day, `service_date_to` the end of a period
--   («30.11.2026–08.12.2026»);
-- * `invoice_note` is the remark printed under the position on the patient
--   invoice (≤ 300 characters like every invoice line comment);
-- * `basket_added_by` / `basket_added_at` mark items added through the
--   basket: billing actuals that never change the terms the client signed;
-- * a Kostenübernahme is a pass-through line (0 % VAT, the amount 1:1) whose
--   original invoice is the line's existing `external_document_id`; its
--   `outlay_kind` says which paid invoice it is (client addition 17:15):
--   an invoice addressed to the patient GMED paid on the patient's behalf,
--   or an invoice of GMED's own subcontractor;
-- * `patient_billable = false` (client addition 17:20) records work the
--   patient is not invoiced for because another item covers it (an hour an
--   interpreter spent fetching medicine, covered by «Organisation der
--   Behandlung»). It stays for the interpreter's pay and for statistics,
--   is never billed, and does not count as open for billing.

ALTER TABLE order_leistungen
    ADD COLUMN IF NOT EXISTS service_date_to DATE,
    ADD COLUMN IF NOT EXISTS invoice_note TEXT,
    ADD COLUMN IF NOT EXISTS basket_added_by UUID REFERENCES users(id),
    ADD COLUMN IF NOT EXISTS basket_added_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS outlay_kind TEXT,
    ADD COLUMN IF NOT EXISTS patient_billable BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS not_billable_reason TEXT;

ALTER TABLE order_leistungen
    ADD CONSTRAINT order_leistungen_service_period_check CHECK (
        service_date_to IS NULL
        OR (service_date IS NOT NULL AND service_date_to >= service_date)
    ),
    ADD CONSTRAINT order_leistungen_invoice_note_check CHECK (
        invoice_note IS NULL
        OR (char_length(invoice_note) BETWEEN 1 AND 300 AND btrim(invoice_note) <> '')
    ),
    ADD CONSTRAINT order_leistungen_basket_marker_check CHECK (
        basket_added_by IS NULL OR basket_added_at IS NOT NULL
    ),
    ADD CONSTRAINT order_leistungen_outlay_kind_check CHECK (
        outlay_kind IS NULL
        OR (outlay_kind IN ('patient_invoice', 'subcontractor') AND is_cost_passthrough)
    ),
    ADD CONSTRAINT order_leistungen_not_billable_reason_check CHECK (
        not_billable_reason IS NULL
        OR (NOT patient_billable AND char_length(not_billable_reason) <= 300)
    ),
    -- A line the patient is not billed for never reaches an invoice.
    ADD CONSTRAINT order_leistungen_not_billable_not_invoiced_check CHECK (
        patient_billable OR status <> 'invoiced'
    );

COMMENT ON COLUMN order_leistungen.service_date_to IS
    'Last day of a service rendered over a period (basket item); the invoice «Datum» prints service_date–service_date_to.';
COMMENT ON COLUMN order_leistungen.invoice_note IS
    'Remark printed under the position on the patient invoice (basket item, ≤ 300 characters).';
COMMENT ON COLUMN order_leistungen.basket_added_at IS
    'Set when the line was added through the order basket as a delivered fact (billing actual, keeps the client signature).';
COMMENT ON COLUMN order_leistungen.outlay_kind IS
    'Kostenübernahme only: patient_invoice (invoice to the patient GMED paid on their behalf) or subcontractor (invoice of GMED''s subcontractor).';
COMMENT ON COLUMN order_leistungen.patient_billable IS
    'False: recorded work the patient is not invoiced for (covered by another item); never billed, not open for billing.';

CREATE INDEX IF NOT EXISTS idx_order_leistungen_basket
    ON order_leistungen(order_id, basket_added_at)
    WHERE basket_added_at IS NOT NULL;

-- Who performed the work (client refinement 17:23): «Ivan booked the
-- restaurant». For work reports and statistics, whether the patient is
-- billed or not. A basket item names its staff member (default: who adds
-- it); a line an interpreter report bills is the report's interpreter's.
ALTER TABLE order_leistungen
    ADD COLUMN IF NOT EXISTS performed_by UUID REFERENCES users(id);

COMMENT ON COLUMN order_leistungen.performed_by IS
    'Staff member who performed the service (basket: chosen, default the author; interpreter report lines: the report''s interpreter).';

CREATE INDEX IF NOT EXISTS idx_order_leistungen_performed_by
    ON order_leistungen(performed_by, service_date)
    WHERE performed_by IS NOT NULL;

CREATE OR REPLACE FUNCTION order_line_performer_from_report()
RETURNS TRIGGER AS $$
BEGIN
    IF NEW.performed_by IS NULL AND NEW.source_interpreter_report_id IS NOT NULL THEN
        SELECT report.interpreter_id INTO NEW.performed_by
        FROM interpreter_reports report
        WHERE report.id = NEW.source_interpreter_report_id;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS set_order_line_performer_from_report ON order_leistungen;
CREATE TRIGGER set_order_line_performer_from_report
    BEFORE INSERT OR UPDATE OF source_interpreter_report_id ON order_leistungen
    FOR EACH ROW
    EXECUTE FUNCTION order_line_performer_from_report();

UPDATE order_leistungen line
SET performed_by = report.interpreter_id
FROM interpreter_reports report
WHERE report.id = line.source_interpreter_report_id
  AND line.performed_by IS NULL;

-- The order's gross: the services the patient is billed for. A line the
-- patient is not billed for is no part of «noch nicht abgerechnet».
CREATE OR REPLACE FUNCTION order_service_total_gross(target_order_id UUID)
RETURNS NUMERIC
LANGUAGE sql
STABLE
AS $$
    SELECT CASE
               WHEN COUNT(*) = 0 THEN NULL
               ELSE COALESCE(SUM(line.net + line.vat)
                                 FILTER (WHERE line.status <> 'cancelled' AND line.patient_billable), 0)
           END
    FROM (
        SELECT service.status,
               service.patient_billable,
               order_line_net(service.quantity, service.unit_price_snapshot, service.discount_percent) AS net,
               CASE
                   WHEN service.is_cost_passthrough THEN 0
                   ELSE ROUND(
                       order_line_net(service.quantity, service.unit_price_snapshot, service.discount_percent)
                           * service.vat_rate_snapshot / 100,
                       2
                   )
               END AS vat
        FROM order_leistungen service
        WHERE service.order_id = target_order_id
    ) line
$$;

COMMENT ON FUNCTION order_service_total_gross(UUID) IS
    'Gross total of the order services that are not cancelled and billed to the patient, after line discounts (NULL without any service line).';

-- The facts a final invoice reads (20261129100000) with the basket fields:
-- the invoice note (default remark of the position), the period and whether
-- the patient is billed at all.
CREATE OR REPLACE FUNCTION order_service_delivery_facts(target_order_id UUID)
RETURNS JSONB
LANGUAGE sql
STABLE
AS $$
    SELECT COALESCE(jsonb_agg(jsonb_build_object(
               'id', service.id,
               'status', service.status,
               'delivery_recorded', (service.delivered_at IS NOT NULL
                                     OR service.approved_at IS NOT NULL),
               'quantity', service.quantity,
               'reported_quantity', prepaid.reported_quantity,
               'reported_days', prepaid.reported_days,
               'agency_service_id', service.agency_service_id,
               'description', service.description,
               'name', COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description),
               'unit', service.agency_service_unit_label_snapshot,
               'unit_price', COALESCE(service.unit_price_snapshot, service.unit_price),
               'vat_rate', COALESCE(service.vat_rate_snapshot, service.vat_rate),
               'discount_percent', service.discount_percent,
               'is_cost_passthrough', service.is_cost_passthrough,
               'tax_profile_id', service.tax_profile_id,
               'vat_category', profile.vat_category,
               'tax_profile_vat_rate', profile.vat_rate,
               'waived', service.billing_waived_at IS NOT NULL,
               'patient_billable', service.patient_billable,
               'invoice_note', service.invoice_note,
               'service_date', service.service_date,
               'service_date_to', service.service_date_to,
               'billing_invoice_ids', COALESCE((
                   SELECT jsonb_agg(DISTINCT invoice.id)
                   FROM invoices invoice
                   WHERE invoice.order_id = service.order_id
                     AND invoice.status <> 'cancelled'
                     AND invoice.invoice_type <> 'advance'
                     AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
                     AND (
                         EXISTS (
                             SELECT 1 FROM invoice_order_line_allocations allocation
                             WHERE allocation.invoice_id = invoice.id
                               AND allocation.order_leistung_id = service.id
                         )
                         OR invoice.line_items @> jsonb_build_array(
                             jsonb_build_object('source_order_leistung_id', service.id::text)
                         )
                     )
               ), '[]'::jsonb),
               'credited_invoice_ids', COALESCE((
                   SELECT jsonb_agg(DISTINCT invoice.id)
                   FROM invoices invoice
                   WHERE invoice.order_id = service.order_id
                     AND invoice.status <> 'cancelled'
                     AND invoice.total_gross > 0
                     AND invoice.credited_amount >= invoice.total_gross
                     AND (
                         EXISTS (
                             SELECT 1 FROM invoice_order_line_allocations allocation
                             WHERE allocation.invoice_id = invoice.id
                               AND allocation.order_leistung_id = service.id
                         )
                         OR invoice.line_items @> jsonb_build_array(
                             jsonb_build_object('source_order_leistung_id', service.id::text)
                         )
                     )
               ), '[]'::jsonb)
           ) ORDER BY service.created_at, service.id), '[]'::jsonb)
    FROM order_leistungen service
    LEFT JOIN tax_profiles profile ON profile.id = service.tax_profile_id
    LEFT JOIN order_prepaid_interpreter_hours(target_order_id) prepaid
           ON prepaid.service_id = service.id
    WHERE service.order_id = target_order_id
      AND service.status <> 'cancelled'
$$;

-- Partial billing (client 17:32): the interpreter reported and is paid 5 h,
-- the patient is invoiced 4 h. Billing splits the item: the line keeps the
-- billed quantity, the rest becomes a line of its own that stays open or is
-- recorded as not billed. The rest names the line it was split from (the
-- report link is unique per report and stays on the billed line), so the
-- hours of the report are counted once: on both lines together.
ALTER TABLE order_leistungen
    ADD COLUMN IF NOT EXISTS split_from_leistung_id UUID REFERENCES order_leistungen(id);

COMMENT ON COLUMN order_leistungen.split_from_leistung_id IS
    'The line this one was split from when Billing invoiced only part of a delivered quantity (the rest; root line of the split).';

CREATE INDEX IF NOT EXISTS idx_order_leistungen_split_from
    ON order_leistungen(split_from_leistung_id)
    WHERE split_from_leistung_id IS NOT NULL;

-- 20261129100000 with the rest of a split report line counted as the
-- report's own line.
CREATE OR REPLACE FUNCTION order_prepaid_interpreter_hours(target_order_id UUID)
RETURNS TABLE (service_id UUID, reported_quantity NUMERIC, reported_days JSONB)
LANGUAGE sql
STABLE
AS $$
    WITH reports AS (
        SELECT report.id,
               visit.date,
               report.hours - COALESCE((
                   SELECT SUM(own_line.quantity)
                   FROM order_leistungen own_line
                   LEFT JOIN order_leistungen split_parent
                          ON split_parent.id = own_line.split_from_leistung_id
                   WHERE (own_line.source_interpreter_report_id = report.id
                          OR split_parent.source_interpreter_report_id = report.id)
                     AND own_line.status IN ('delivered', 'approved', 'invoiced')
                     AND (own_line.delivered_at IS NOT NULL OR own_line.approved_at IS NOT NULL)
               ), 0) AS hours
        FROM interpreter_reports report
        JOIN appointments visit ON visit.id = report.appointment_id
        WHERE visit.order_id = target_order_id
          AND report.approval_status = 'approved'
          AND report.billing_reversed_at IS NULL
    ),
    covered AS (
        SELECT id, date, hours FROM reports WHERE hours > 0
    ),
    blocks AS (
        SELECT service.id,
               service.quantity,
               COALESCE(SUM(service.quantity) OVER (
                   ORDER BY service.created_at, service.id
                   ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
               ), 0) AS quantity_before
        FROM order_leistungen service
        LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
        WHERE service.order_id = target_order_id
          AND service.status = 'invoiced'
          AND service.delivered_at IS NULL
          AND service.approved_at IS NULL
          AND service.source_medical_appointment_id IS NULL
          AND COALESCE(service.agency_service_key_snapshot, catalog.service_key) = 'interpreter_hours'
    )
    SELECT blocks.id,
           LEAST(
               blocks.quantity,
               GREATEST(COALESCE((SELECT SUM(hours) FROM covered), 0) - blocks.quantity_before, 0)
           ),
           COALESCE((
               SELECT jsonb_agg(
                          jsonb_build_object('date', covered.date, 'hours', covered.hours)
                          ORDER BY covered.date, covered.id
                      )
               FROM covered
           ), '[]'::jsonb)
    FROM blocks
    WHERE EXISTS (SELECT 1 FROM reports)
$$;

COMMENT ON FUNCTION order_prepaid_interpreter_hours(UUID) IS
    'Interpreter hours invoiced ahead of delivery with the hours and days the approved reports carry.';
