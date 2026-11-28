-- Owner request 2026-11-28: a translation the patient asks for in the portal
-- («Запросить перевод») becomes a task of the patient's manager, so it is
-- seen in the work center and not only in the translation queue.
--
-- 1. A task knows the translation request it was created for. The request
--    disappears with its document (ON DELETE CASCADE there): the task then
--    stays as history without the link.
-- 2. One live task per request; closed tasks stay as history.

ALTER TABLE tasks
    ADD COLUMN IF NOT EXISTS source_translation_request_id UUID
        REFERENCES document_translation_requests(id) ON DELETE SET NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_tasks_live_source_translation_request
    ON tasks (source_translation_request_id)
    WHERE source_translation_request_id IS NOT NULL
      AND deleted_at IS NULL
      AND status NOT IN ('completed', 'cancelled');

CREATE INDEX IF NOT EXISTS idx_tasks_source_translation_request
    ON tasks (source_translation_request_id, created_at DESC)
    WHERE source_translation_request_id IS NOT NULL;
