-- Allow Work Center tasks to be linked directly to a lead before conversion to a patient.
ALTER TABLE tasks
    ADD COLUMN IF NOT EXISTS lead_id UUID REFERENCES leads(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_tasks_lead_id
    ON tasks (lead_id)
    WHERE lead_id IS NOT NULL AND deleted_at IS NULL;
