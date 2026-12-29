-- The date on a document is read from every uploaded file (owner 2026-12-29).
--
-- Until now a file was read only when its name was to be generated, and an
-- upload without a date silently took the day of the upload. A job may now
-- also read a file whose name stays as the office gave it.
ALTER TABLE document_auto_naming_jobs
    ADD COLUMN rename BOOLEAN NOT NULL DEFAULT true;

COMMENT ON COLUMN document_auto_naming_jobs.rename IS
    'false: the file is read for its date and empty fields only, its name stays.';
