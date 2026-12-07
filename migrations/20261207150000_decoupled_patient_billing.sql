-- Task C: Decouple patient invoices from single orders (patient-level
-- accumulated billing & late outlays).
--
-- 1. `invoice_service_billings`: an orderless patient invoice (`invoice.order_id
--    IS NULL`) may bill delivered/approved `order_leistungen` across multiple
--    (including completed) orders of the patient. Project
--    `COALESCE(invoice.order_id, service.order_id) AS order_id` so order
--    economics, basket billing quantities, quote invoiced quantities, and
--    patient financials recognize services billed on orderless patient invoices.
-- 2. `order_service_delivery_facts`: match patient-level invoices (`patient_id`)
--    in addition to order-scoped invoices (`order_id`) when computing
--    `billing_invoice_ids` and `credited_invoice_ids`.

CREATE OR REPLACE VIEW invoice_service_billings AS
    SELECT allocation.invoice_id,
           COALESCE(invoice.order_id, service.order_id) AS order_id,
           allocation.order_leistung_id,
           allocation.quote_id,
           allocation.quote_line_index,
           NULL::INTEGER AS invoice_line_index,
           allocation.quantity,
           allocation.amount_net_snapshot AS amount_net,
           allocation.amount_vat_snapshot AS amount_vat,
           allocation.amount_gross_snapshot AS amount_gross
    FROM invoice_order_line_allocations allocation
    JOIN invoices invoice ON invoice.id = allocation.invoice_id
    LEFT JOIN order_leistungen service ON service.id = allocation.order_leistung_id
    WHERE allocation.order_leistung_id IS NOT NULL
    UNION ALL
    SELECT invoice.id,
           COALESCE(invoice.order_id, service.order_id) AS order_id,
           -- Cast only a well-formed id: the planner may evaluate this
           -- before the WHERE below.
           CASE WHEN COALESCE(CASE WHEN line.value ->> 'source' = 'final_not_delivered_credit'
                                   THEN line.value ->> 'credited_order_leistung_id'
                                   ELSE line.value ->> 'source_order_leistung_id' END, '')
                     ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                THEN (CASE WHEN line.value ->> 'source' = 'final_not_delivered_credit'
                           THEN line.value ->> 'credited_order_leistung_id'
                           ELSE line.value ->> 'source_order_leistung_id' END)::UUID
           END,
           invoice.quote_id,
           NULL::INTEGER,
           (line.position - 1)::INTEGER,
           COALESCE(NULLIF(line.value ->> 'quantity', '')::NUMERIC, 0),
           COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0),
           COALESCE(NULLIF(line.value ->> 'line_vat', '')::NUMERIC, 0),
           COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0)
    FROM invoices invoice
    CROSS JOIN LATERAL jsonb_array_elements(
        CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
             THEN invoice.line_items ELSE '[]'::jsonb END
    ) WITH ORDINALITY AS line(value, position)
    LEFT JOIN order_leistungen service
           ON service.id = CASE WHEN COALESCE(CASE WHEN line.value ->> 'source' = 'final_not_delivered_credit'
                                                   THEN line.value ->> 'credited_order_leistung_id'
                                                   ELSE line.value ->> 'source_order_leistung_id' END, '')
                                     ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                                THEN (CASE WHEN line.value ->> 'source' = 'final_not_delivered_credit'
                                           THEN line.value ->> 'credited_order_leistung_id'
                                           ELSE line.value ->> 'source_order_leistung_id' END)::UUID
                           END
    WHERE (
            line.value ->> 'source' IN ('final_order_service', 'termination_order_service')
            AND COALESCE(line.value ->> 'source_order_leistung_id', '')
                ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
          )
       OR (
            line.value ->> 'source' = 'final_not_delivered_credit'
            AND COALESCE(line.value ->> 'credited_order_leistung_id', '')
                ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
          );

COMMENT ON VIEW invoice_service_billings IS
    'What invoices bill per order service: quote line allocations and invoice lines outside the estimate (including orderless patient invoices), credits of never delivered quantities negative.';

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
                   WHERE (invoice.order_id = service.order_id
                          OR invoice.patient_id = service.patient_id
                          OR invoice.patient_id = ord.patient_id)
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
                   WHERE (invoice.order_id = service.order_id
                          OR invoice.patient_id = service.patient_id
                          OR invoice.patient_id = ord.patient_id)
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
    JOIN orders ord ON ord.id = service.order_id
    LEFT JOIN tax_profiles profile ON profile.id = service.tax_profile_id
    LEFT JOIN order_prepaid_interpreter_hours(target_order_id) prepaid
           ON prepaid.service_id = service.id
    WHERE service.order_id = target_order_id
      AND service.status <> 'cancelled'
$$;
