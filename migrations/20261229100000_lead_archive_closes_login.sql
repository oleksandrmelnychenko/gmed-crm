-- Archiving a lead closes the logins that were opened for it (owner 2026-12-22);
-- taking it back into work opens them again. The row says that the archive, and
-- nobody else, switched the login off. Leads archived earlier are not touched.
CREATE TABLE IF NOT EXISTS lead_archive_closed_logins (
    user_id UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    lead_id UUID NOT NULL REFERENCES leads(id) ON DELETE CASCADE,
    closed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Whoever switches the login on again settles the matter: a later deactivation
-- by the administration must not be undone by restoring the lead.
CREATE OR REPLACE FUNCTION forget_lead_archive_closed_login() RETURNS trigger AS $$
BEGIN
    DELETE FROM lead_archive_closed_logins WHERE user_id = NEW.id;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS users_forget_lead_archive_closed_login ON users;
CREATE TRIGGER users_forget_lead_archive_closed_login
    AFTER UPDATE OF is_active ON users
    FOR EACH ROW WHEN (NEW.is_active AND NOT OLD.is_active)
    EXECUTE FUNCTION forget_lead_archive_closed_login();
