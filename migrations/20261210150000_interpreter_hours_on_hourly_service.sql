-- Owner 2026-12-10: interpreter reports bill the catalog row with the key
-- `interpreter_hours`. Migration 20261209195000 added that key as a new row
-- «Dolmetscherbetreuung» (95 €/h) wherever it was missing, so on DEV and PROD
-- an approved report billed 95 € next to the order's planned hourly
-- interpreter service at 60 €. The key moves to the existing hourly service
-- «Dolmetscher-/Betreuungsleistung(en) (pro 1 Stunde)»; the added 95 € row
-- keeps its order lines, gets a key of its own and is deactivated.
-- «Beratungsleistungen (auch telefonisch) und Datenmanagement» is deactivated
-- too (owner 2026-12-10). Deactivated rows are no longer offered for new order
-- lines; lines already on orders keep their terms.
-- Only the known keys of DEV and PROD are touched: a fresh or test database
-- has none of them, so nothing changes there.

DO $$
DECLARE
    hourly_id UUID;
    added_id UUID;
BEGIN
    SELECT id INTO hourly_id
    FROM agency_service_catalog
    WHERE service_key IN (
        'dolmetscher_betreuungsleistungen_pro_1_stunde_b3a33912',
        'interpreter_hourrate1'
    )
    ORDER BY created_at
    LIMIT 1;

    SELECT id INTO added_id
    FROM agency_service_catalog
    WHERE service_key = 'interpreter_hours'
      AND service_name = 'Dolmetscherbetreuung'
      AND unit_price = 95;

    IF hourly_id IS NOT NULL AND added_id IS NOT NULL THEN
        UPDATE agency_service_catalog
        SET service_key = 'interpreter_hours_added_2026_12_09',
            is_active = false,
            updated_at = now()
        WHERE id = added_id;

        UPDATE agency_service_catalog
        SET service_key = 'interpreter_hours',
            updated_at = now()
        WHERE id = hourly_id;
    END IF;
END $$;

UPDATE agency_service_catalog
SET is_active = false,
    updated_at = now()
WHERE service_key IN (
        'beratungsleistungen_auch_telefonisch_und_datenmanagement_0d1cd93d',
        'consulting_datamanagement1'
    )
  AND is_active;

-- Order lines of the hourly service keep the key their row had when they were
-- planned (`agency_service_key_snapshot`); they now count as interpreter hours
-- too, so prepaid-hour and basket checks see them. The snapshot key is no
-- signed term (not part of the signature-relevant row).
UPDATE order_leistungen line
SET agency_service_key_snapshot = 'interpreter_hours'
FROM agency_service_catalog catalog
WHERE catalog.id = line.agency_service_id
  AND catalog.service_key = 'interpreter_hours'
  AND line.agency_service_key_snapshot IS DISTINCT FROM 'interpreter_hours';
