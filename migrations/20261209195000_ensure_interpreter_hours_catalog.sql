-- Ensure the canonical `interpreter_hours` agency service exists so interpreter
-- report hours auto-bill to orders without failing when demo rows are absent.
-- Safe and idempotent on both seeded and empty databases (`users` empty -> 0 rows).

WITH actor AS (
    SELECT id
    FROM users
    ORDER BY
        CASE
            WHEN role = 'ceo' AND is_active THEN 0
            WHEN role = 'billing' AND is_active THEN 1
            WHEN is_active THEN 2
            ELSE 3
        END,
        created_at ASC
    LIMIT 1
),
inserted AS (
    INSERT INTO agency_service_catalog (
        service_key,
        service_name,
        name_ru,
        description,
        description_ru,
        description_items,
        unit_label,
        unit_price,
        currency,
        vat_rate,
        tax_profile_id,
        vat_source,
        is_active,
        valid_from,
        valid_to,
        created_by,
        updated_by
    )
    SELECT
        'interpreter_hours',
        'Dolmetscherbetreuung',
        'Услуги переводчика',
        'Medizinische Dolmetscherbetreuung pro Stunde.',
        'Медицинский перевод с почасовой оплатой.',
        legacy_service_description_items('Medizinische Dolmetscherbetreuung pro Stunde.'),
        'hour',
        95,
        'EUR',
        COALESCE(profile.vat_rate, 19),
        profile.id,
        CASE WHEN profile.id IS NOT NULL THEN 'tax_profile' ELSE 'catalog' END,
        true,
        DATE '2026-01-01',
        NULL,
        actor.id,
        actor.id
    FROM actor
    LEFT JOIN tax_profiles profile ON profile.profile_key = 'standard_vat'
    WHERE NOT EXISTS (
        SELECT 1 FROM agency_service_catalog WHERE service_key = 'interpreter_hours'
    )
    ON CONFLICT (service_key) DO NOTHING
    RETURNING id, service_name, unit_price, currency, vat_rate, valid_from, valid_to, created_by
)
INSERT INTO agency_service_price_versions (
    agency_service_id,
    name,
    unit_price,
    currency,
    vat_rate,
    valid_from,
    valid_to,
    created_by
)
SELECT
    id,
    service_name,
    unit_price,
    currency,
    vat_rate,
    valid_from,
    valid_to,
    created_by
FROM inserted
ON CONFLICT (agency_service_id, valid_from) DO NOTHING;

-- If an `interpreter_hours` catalog row already existed without a price version,
-- backfill its initial price version idempotently.
INSERT INTO agency_service_price_versions (
    agency_service_id,
    name,
    unit_price,
    currency,
    vat_rate,
    valid_from,
    valid_to,
    created_by
)
SELECT
    catalog.id,
    catalog.service_name,
    catalog.unit_price,
    catalog.currency,
    catalog.vat_rate,
    catalog.valid_from,
    catalog.valid_to,
    COALESCE(catalog.updated_by, catalog.created_by)
FROM agency_service_catalog catalog
WHERE catalog.service_key = 'interpreter_hours'
  AND NOT EXISTS (
      SELECT 1
      FROM agency_service_price_versions version
      WHERE version.agency_service_id = catalog.id
  )
ON CONFLICT (agency_service_id, valid_from) DO NOTHING;
