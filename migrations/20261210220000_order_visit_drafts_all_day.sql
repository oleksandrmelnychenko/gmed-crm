-- Owner 2026-12-10: a visit laid out on the order planning grid may be
-- «Весь день» / «Ganztägig» like a stored appointment
-- (20261210140100_appointments_all_day): no times, its days taken whole.
-- A lead's order keeps such a line in its grid draft the same way, until the
-- batch turns the draft into visits.
ALTER TABLE order_visit_drafts
    ADD COLUMN IF NOT EXISTS all_day BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE order_visit_drafts
    ALTER COLUMN time_start DROP NOT NULL,
    ALTER COLUMN time_end DROP NOT NULL;

ALTER TABLE order_visit_drafts
    DROP CONSTRAINT IF EXISTS order_visit_drafts_all_day_times_check;
ALTER TABLE order_visit_drafts
    ADD CONSTRAINT order_visit_drafts_all_day_times_check
        CHECK (
            CASE
                WHEN all_day THEN time_start IS NULL AND time_end IS NULL
                ELSE time_start IS NOT NULL AND time_end IS NOT NULL
            END
        );
