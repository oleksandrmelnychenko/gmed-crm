-- When the concierge did the work: the day, and from when to when if he knows
-- it. Berlin wall clock; an end before the start is on the next day. Records
-- from before keep only their duration.
ALTER TABLE tasks
    ADD COLUMN IF NOT EXISTS work_date DATE,
    ADD COLUMN IF NOT EXISTS work_from TIME,
    ADD COLUMN IF NOT EXISTS work_to TIME;

ALTER TABLE tasks DROP CONSTRAINT IF EXISTS tasks_work_time_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_work_time_check CHECK (
    (work_from IS NULL) = (work_to IS NULL)
    AND (work_from IS NULL OR (work_date IS NOT NULL AND work_from <> work_to))
);
