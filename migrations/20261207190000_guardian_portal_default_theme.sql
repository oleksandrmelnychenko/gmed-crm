INSERT INTO system_settings (key, value, description)
VALUES ('guardian_portal_default_theme', '{"selectedId":"gmed-green","themes":[]}', 'Default theme for parents and guardians of children')
ON CONFLICT (key) DO NOTHING;
