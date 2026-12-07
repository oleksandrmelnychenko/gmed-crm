-- Basket items are delivered billing actuals (client 2026-12-01, owner 2026-12-03),
-- not part of the planned estimate. Exclude them from the order's estimated gross
-- whenever the order has at least one non-cancelled billable planned service,
-- matching the quote-generation rule (`contracts.rs`). Orders holding nothing but
-- basket items keep summing them so their total matches the basket-backed quote.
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
    'Gross total of the order estimate services that are not cancelled and billed to the patient, after line discounts (excludes basket actuals when planned billable services exist; NULL without any service line).';

-- Recalculate stored total_estimated on orders that already had basket items added
-- beside planned estimate services so their order total no longer double-counts actuals.
UPDATE orders
SET total_estimated = COALESCE(order_service_total_gross(id), total_estimated)
WHERE id IN (
    SELECT DISTINCT order_id FROM order_leistungen WHERE basket_added_at IS NOT NULL
)
  AND total_estimated IS DISTINCT FROM COALESCE(order_service_total_gross(id), total_estimated);
