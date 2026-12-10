-- Client list 2026-12-10: «All Day Termine eintragen (z.B. Stationärer
-- Aufenthalt vom 10.12.26 bis 12.12.26. Mit Provider. Ohne Arzt)».
--
-- `all_day` marks a visit that takes its days as a whole on purpose: a
-- hospital stay, a stay at a rehabilitation clinic. A visit without times and
-- without the mark keeps what it meant before (its time is not set yet). An
-- all-day visit has no times.
ALTER TABLE appointments
    ADD COLUMN IF NOT EXISTS all_day BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE appointments
    DROP CONSTRAINT IF EXISTS appointments_all_day_without_times_check;
ALTER TABLE appointments
    ADD CONSTRAINT appointments_all_day_without_times_check
        CHECK (NOT all_day OR (time_start IS NULL AND time_end IS NULL));

-- An all-day visit is the frame the patient's other visits of those days take
-- place in (the examinations during a stay), so it does not hold the
-- patient's time. The doctor and interpreter constraints stay as they were.
-- Same names, ranges and deferrability as 20261128220000_appointments_end_date;
-- all three are recreated in their old order, so an overlap that breaks
-- several of them still names the patient's constraint first.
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
        WHERE (status <> 'cancelled' AND NOT all_day)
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
