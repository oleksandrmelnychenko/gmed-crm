-- A visit may end on a later day than it starts (owner 2026-11-28): an
-- operation with an overnight stay, a hospital stay of several days. The
-- visit keeps its first day in `date`; `end_date` is the day it ends and is
-- NULL for a visit that ends on its first day, so a same-day visit has one
-- stored form only (`end_date = date` is refused).
--
-- Existing rows keep `end_date` NULL: their checks and their schedule ranges
-- stay exactly what they were, so nothing here can fail on stored data.
ALTER TABLE appointments
    ADD COLUMN IF NOT EXISTS end_date DATE;

ALTER TABLE appointments
    DROP CONSTRAINT IF EXISTS appointments_end_date_check,
    DROP CONSTRAINT IF EXISTS appointments_time_order_check;

ALTER TABLE appointments
    ADD CONSTRAINT appointments_end_date_check
        CHECK (end_date IS NULL OR end_date > date),
    -- On one day the end comes after the start; a visit that ends on a later
    -- day may end at any time of that day.
    ADD CONSTRAINT appointments_time_order_check
        CHECK (
            time_start IS NULL
            OR time_end IS NULL
            OR time_end > time_start
            OR end_date IS NOT NULL
        );

-- The patient, the interpreter and the doctor are taken for the whole span:
-- from the start on the first day to the end on the last one (a visit without
-- times takes its days in full). Same names, same predicates and the same
-- deferrability as before; only the upper bound of the range reads the end
-- date.
ALTER TABLE appointments
    DROP CONSTRAINT IF EXISTS appointments_patient_schedule_excl,
    DROP CONSTRAINT IF EXISTS appointments_interpreter_schedule_excl,
    DROP CONSTRAINT IF EXISTS appointments_doctor_schedule_excl;

ALTER TABLE appointments
    ADD CONSTRAINT appointments_patient_schedule_excl
        EXCLUDE USING gist (
            patient_id WITH =,
            tsrange(
                date::timestamp + COALESCE(time_start, time '00:00'),
                CASE
                    WHEN time_start IS NULL
                        THEN (COALESCE(end_date, date) + 1)::timestamp
                    ELSE COALESCE(end_date, date)::timestamp + time_end
                END,
                '[)'
            ) WITH &&
        )
        WHERE (status <> 'cancelled')
        DEFERRABLE INITIALLY IMMEDIATE,
    ADD CONSTRAINT appointments_interpreter_schedule_excl
        EXCLUDE USING gist (
            interpreter_id WITH =,
            tsrange(
                date::timestamp + COALESCE(time_start, time '00:00'),
                CASE
                    WHEN time_start IS NULL
                        THEN (COALESCE(end_date, date) + 1)::timestamp
                    ELSE COALESCE(end_date, date)::timestamp + time_end
                END,
                '[)'
            ) WITH &&
        )
        WHERE (
            status <> 'cancelled'
            AND interpreter_id IS NOT NULL
            AND interpreter_response IS DISTINCT FROM 'declined'
        )
        DEFERRABLE INITIALLY IMMEDIATE,
    ADD CONSTRAINT appointments_doctor_schedule_excl
        EXCLUDE USING gist (
            doctor_id WITH =,
            tsrange(
                date::timestamp + COALESCE(time_start, time '00:00'),
                CASE
                    WHEN time_start IS NULL
                        THEN (COALESCE(end_date, date) + 1)::timestamp
                    ELSE COALESCE(end_date, date)::timestamp + time_end
                END,
                '[)'
            ) WITH &&
        )
        WHERE (status <> 'cancelled' AND doctor_id IS NOT NULL)
        DEFERRABLE INITIALLY IMMEDIATE;

-- Lists that ask for a window of days find a visit by its last day too.
CREATE INDEX IF NOT EXISTS idx_appointments_end_date
    ON appointments (end_date)
    WHERE end_date IS NOT NULL;

-- The planning grid's drafts of a lead's order carry the same span. Their
-- time check was an unnamed column check; it is found by what it checks.
ALTER TABLE order_visit_drafts
    ADD COLUMN IF NOT EXISTS end_date DATE;

DO $$
DECLARE
    old_check RECORD;
BEGIN
    FOR old_check IN
        SELECT conname
        FROM pg_constraint
        WHERE conrelid = 'order_visit_drafts'::regclass
          AND contype = 'c'
          AND pg_get_constraintdef(oid) = 'CHECK ((time_end > time_start))'
    LOOP
        EXECUTE format(
            'ALTER TABLE order_visit_drafts DROP CONSTRAINT %I',
            old_check.conname
        );
    END LOOP;
END $$;

ALTER TABLE order_visit_drafts
    DROP CONSTRAINT IF EXISTS order_visit_drafts_end_date_check,
    DROP CONSTRAINT IF EXISTS order_visit_drafts_time_order_check;

ALTER TABLE order_visit_drafts
    ADD CONSTRAINT order_visit_drafts_end_date_check
        CHECK (end_date IS NULL OR end_date > date),
    ADD CONSTRAINT order_visit_drafts_time_order_check
        CHECK (time_end > time_start OR end_date IS NOT NULL);
