-- «Passwort vergessen?» on the sign-in page (owner 2026-12-09): a lead, a
-- patient or a parent asks for new access; the CEO and the patient managers
-- are notified and issue a new one-time password from the lead or patient
-- card. A request stays open until the login gets a new password.
-- Metadata only: no address typed by the requester, no IP in clear.
CREATE TABLE portal_access_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    resolved_at TIMESTAMPTZ
);

CREATE INDEX portal_access_requests_open_idx
    ON portal_access_requests (user_id, created_at DESC)
    WHERE resolved_at IS NULL;

-- Any new password answers the request: staff resets, reactivations, the
-- client's own change. A trigger, so no write path can leave it open.
CREATE FUNCTION close_portal_access_requests() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE portal_access_requests
       SET resolved_at = now()
     WHERE user_id = NEW.id AND resolved_at IS NULL;
    RETURN NULL;
END;
$$;

CREATE TRIGGER users_close_portal_access_requests
    AFTER UPDATE OF password_hash ON users
    FOR EACH ROW
    WHEN (OLD.password_hash IS DISTINCT FROM NEW.password_hash)
    EXECUTE FUNCTION close_portal_access_requests();
