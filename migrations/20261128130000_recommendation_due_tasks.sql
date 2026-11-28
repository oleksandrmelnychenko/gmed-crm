-- Owner request 2026-11-28: a doctor's dated instruction ("remove the cast on
-- 12.02.") is tracked as a task and reminded by its date.
--
-- 1. A task knows the recommendation it was created for. The recommendation
--    may be deleted (the staff page deletes the row, a patient deletion
--    cascades): the task then stays as history without the link.
-- 2. One live task per recommendation; closed tasks stay as history, so a
--    recommendation that becomes active again gets a new task.
-- 3. Two more "sent" marks next to `reminder_sent_at`: the reminder ahead of
--    the due day and the one on the due day. NULL = not sent yet.

ALTER TABLE tasks
    ADD COLUMN IF NOT EXISTS source_recommendation_id UUID
        REFERENCES patient_recommendations(id) ON DELETE SET NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_tasks_live_source_recommendation
    ON tasks (source_recommendation_id)
    WHERE source_recommendation_id IS NOT NULL
      AND deleted_at IS NULL
      AND status NOT IN ('completed', 'cancelled');

CREATE INDEX IF NOT EXISTS idx_tasks_source_recommendation
    ON tasks (source_recommendation_id, created_at DESC)
    WHERE source_recommendation_id IS NOT NULL;

ALTER TABLE patient_recommendations
    ADD COLUMN IF NOT EXISTS due_lead_reminder_sent_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS due_day_reminder_sent_at TIMESTAMPTZ;

-- The open dated recommendations that exist already get their task: due
-- today or later (Europe/Berlin), assigned to the patient's manager (the
-- earliest active assignment), else to the staff member who wrote the
-- recommendation. Without either nobody can be named and no task is made.
-- Past due dates get no task and, by the scheduler's window, no reminder.
INSERT INTO tasks (
    title, assigned_to, assigned_by, patient_id, due_date, priority,
    source_recommendation_id
)
SELECT left(recommendation.title, 255),
       COALESCE(manager.user_id, author.id),
       COALESCE(author.id, manager.user_id),
       recommendation.patient_id,
       recommendation.due_at,
       recommendation.priority,
       recommendation.id
FROM patient_recommendations recommendation
LEFT JOIN LATERAL (
    SELECT assignment.user_id
    FROM patient_assignments assignment
    JOIN users manager_user ON manager_user.id = assignment.user_id
    WHERE assignment.patient_id = recommendation.patient_id
      AND assignment.revoked_at IS NULL
      AND manager_user.is_active = true
      AND manager_user.role = 'patient_manager'
    ORDER BY assignment.assigned_at, assignment.user_id
    LIMIT 1
) manager ON true
LEFT JOIN users author
       ON author.id = recommendation.created_by
      AND author.is_active = true
      AND author.role <> 'patient'
WHERE recommendation.status = 'active'
  AND recommendation.due_at IS NOT NULL
  AND (recommendation.due_at AT TIME ZONE 'Europe/Berlin')::date
      >= (now() AT TIME ZONE 'Europe/Berlin')::date
  AND COALESCE(manager.user_id, author.id) IS NOT NULL
  AND NOT EXISTS (
      SELECT 1 FROM tasks existing
      WHERE existing.source_recommendation_id = recommendation.id
  );
