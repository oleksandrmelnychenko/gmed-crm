-- Owner decision 2026-11-29 («Так, за фактом»): interpreter hours paid ahead
-- are settled by the hours actually worked. The final invoice already bills
-- what was delivered and credits what an earlier invoice billed and the
-- order never delivered (20261117120006); a service invoiced ahead counted
-- as delivered in full, so eight paid hours stood when five were worked.
--
-- The hours of the order's approved interpreter reports that no line of
-- their own carries are the delivery of the hours invoiced ahead, the oldest
-- such line first. `order_service_delivery_facts` hands them to the final
-- invoice as `reported_quantity` with the days as `reported_days`.
--
-- An order without any approved report says nothing about the hours worked
-- (the reports may simply be missing): its paid hours stand as before, and a
-- final after an interim still closes the order at 0,00 €.

CREATE OR REPLACE FUNCTION order_prepaid_interpreter_hours(target_order_id UUID)
RETURNS TABLE (service_id UUID, reported_quantity NUMERIC, reported_days JSONB)
LANGUAGE sql
STABLE
AS $$
    WITH reports AS (
        -- What of each approved report is not on a line of its own.
        SELECT report.id,
               visit.date,
               report.hours - COALESCE((
                   SELECT SUM(own_line.quantity)
                   FROM order_leistungen own_line
                   WHERE own_line.source_interpreter_report_id = report.id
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
        -- Interpreter hours invoiced before any delivery was recorded.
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
               -- Interpreter hours invoiced ahead of their delivery: the hours and
               -- days the approved reports carry (NULL for every other service).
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
