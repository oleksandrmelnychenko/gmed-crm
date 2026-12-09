-- QA 2026-12-08 T1-11: remember operational services added to a signed order
-- with «Добавить без сброса подписи» (`keep_signature: true` in execution/closure)
-- so they do not falsely trigger `estimate_outdated` until explicitly included
-- in a newer quote or edited via a non-keep-signature commercial change.

ALTER TABLE order_leistungen
    ADD COLUMN IF NOT EXISTS added_keeping_signature_at TIMESTAMPTZ;

COMMENT ON COLUMN order_leistungen.added_keeping_signature_at IS
    'Timestamp when this operational service was added with keep_signature=true on a signed order in execution/closure (QA T1-11); excluded from estimate_outdated while unquoted.';
