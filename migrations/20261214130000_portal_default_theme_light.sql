-- GMED Light becomes the default look of all three cabinets (patient, lead, guardian);
-- a default somebody already changed stays.
UPDATE system_settings
SET value = '{"selectedId":"gmed-light","themes":[]}', updated_at = now()
WHERE (key IN ('patient_portal_default_theme', 'lead_portal_default_theme')
       AND value::jsonb->>'selectedId' = 'gmed-graphite')
   OR (key = 'guardian_portal_default_theme'
       AND value::jsonb->>'selectedId' = 'gmed-green');
