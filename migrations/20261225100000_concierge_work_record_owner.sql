-- Whose time and kilometres a task carries, and since when. The report took
-- both from the task as it stands today: a task given to somebody else moved
-- its recorded time along, and a later edit moved it into another month.
ALTER TABLE tasks
    ADD COLUMN IF NOT EXISTS work_logged_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS work_logged_at TIMESTAMPTZ;

COMMENT ON COLUMN tasks.work_logged_by IS
    'Who last changed the recorded time or distance; the time report credits him.';
COMMENT ON COLUMN tasks.work_logged_at IS
    'When time or distance was first recorded; later edits do not move it.';

-- The history already names the writer of every record.
WITH records AS (
    SELECT event.task_id, event.actor_id, event.created_at, event.id,
           event.payload->>'spent_minutes' AS minutes,
           event.payload->>'mileage_km' AS km,
           LAG(event.payload->>'spent_minutes') OVER history AS previous_minutes,
           LAG(event.payload->>'mileage_km') OVER history AS previous_km
    FROM concierge_operational_task_events event
    WHERE event.event_type = 'work_log_updated'
    WINDOW history AS (PARTITION BY event.task_id ORDER BY event.created_at, event.id)
), written AS (
    SELECT DISTINCT ON (task_id) task_id, actor_id
    FROM records
    WHERE minutes IS DISTINCT FROM previous_minutes OR km IS DISTINCT FROM previous_km
    ORDER BY task_id, created_at DESC, id DESC
), started AS (
    SELECT task_id, MIN(created_at) AS first_at
    FROM records
    WHERE minutes IS NOT NULL OR km IS NOT NULL
    GROUP BY task_id
)
UPDATE tasks task
SET work_logged_by = written.actor_id,
    work_logged_at = started.first_at
FROM written
JOIN started ON started.task_id = written.task_id
WHERE task.id = written.task_id
  AND (task.spent_minutes IS NOT NULL OR task.mileage_km IS NOT NULL);

-- "My expenses", the advance balances and the payouts all read by the one
-- who handed the receipt in.
CREATE INDEX IF NOT EXISTS idx_concierge_expense_submissions_submitter
    ON concierge_expense_submissions(submitted_by, created_at DESC);
