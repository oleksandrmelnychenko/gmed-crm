-- What the concierge records about his own work on a task: the kind of
-- service with its few own fields, a clean line of what was done (the name
-- of the basket row later), and the real time and distance. Workload only:
-- nothing here carries money.
ALTER TABLE tasks
    ADD COLUMN IF NOT EXISTS concierge_service_type TEXT,
    ADD COLUMN IF NOT EXISTS concierge_details JSONB,
    ADD COLUMN IF NOT EXISTS work_summary TEXT,
    ADD COLUMN IF NOT EXISTS spent_minutes INTEGER,
    ADD COLUMN IF NOT EXISTS mileage_km INTEGER;

ALTER TABLE tasks DROP CONSTRAINT IF EXISTS tasks_concierge_work_log_check;
ALTER TABLE tasks
    ADD CONSTRAINT tasks_concierge_work_log_check CHECK (
        (concierge_service_type IS NULL
            OR concierge_service_type IN ('transfer', 'purchase', 'escort', 'booking', 'other'))
        AND (concierge_details IS NULL OR jsonb_typeof(concierge_details) = 'object')
        AND (work_summary IS NULL OR char_length(work_summary) BETWEEN 1 AND 300)
        AND (spent_minutes IS NULL OR spent_minutes BETWEEN 0 AND 100000)
        AND (mileage_km IS NULL OR mileage_km BETWEEN 0 AND 100000)
    );
