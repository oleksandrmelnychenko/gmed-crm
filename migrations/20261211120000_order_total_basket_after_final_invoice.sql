-- QA 2026-12-11: after a released final invoice the order sum («Сумма заказа»)
-- showed only the planned lines that survived the final settlement (the
-- release cancels every planned line no invoice bills), leaving out the
-- basket items the interim and final invoices billed. Once the order has a
-- released, not cancelled final invoice, the plan is settled and basket
-- items count towards the order sum like every other billed service; the
-- Storno of that final invoice brings the estimate rule back.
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
          AND (
              service.basket_added_at IS NULL
              OR EXISTS (
                  SELECT 1 FROM invoices final_invoice
                  WHERE final_invoice.order_id = target_order_id
                    AND final_invoice.invoice_type = 'final'
                    AND final_invoice.status NOT IN ('draft', 'cancelled')
              )
              OR NOT EXISTS (
                  SELECT 1 FROM order_leistungen planned
                  WHERE planned.order_id = target_order_id
                    AND planned.basket_added_at IS NULL
                    AND planned.status <> 'cancelled'
                    AND planned.patient_billable
              )
          )
    ) line
$$;
COMMENT ON FUNCTION order_service_total_gross(UUID) IS
    'Gross total of the order services that are not cancelled and billed to the patient, after line discounts (excludes basket actuals when planned billable services exist, unless a released final invoice settled the order; NULL without any service line).';

-- Orders whose stored total missed the final settlement.
UPDATE orders
SET total_estimated = COALESCE(order_service_total_gross(id), total_estimated)
WHERE total_estimated IS DISTINCT FROM COALESCE(order_service_total_gross(id), total_estimated)
  AND EXISTS (
      SELECT 1 FROM invoices final_invoice
      WHERE final_invoice.order_id = orders.id
        AND final_invoice.invoice_type = 'final'
        AND final_invoice.status NOT IN ('draft', 'cancelled')
  );
