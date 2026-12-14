-- GMED Light for everybody (owner 2026-12-14): a stored personal choice moves to it too.
-- Own themes stay in the list, so anybody can pick theirs again.
UPDATE users
SET appearance_preferences = jsonb_set(appearance_preferences, '{selectedId}', '"gmed-light"')
WHERE jsonb_typeof(appearance_preferences) = 'object'
  AND appearance_preferences->>'selectedId' IS DISTINCT FROM 'gmed-light';

UPDATE system_settings
SET value = '{"selectedId":"gmed-light","themes":[]}', updated_at = now()
WHERE key IN ('patient_portal_default_theme', 'lead_portal_default_theme', 'guardian_portal_default_theme')
  AND value::jsonb->>'selectedId' IS DISTINCT FROM 'gmed-light';
