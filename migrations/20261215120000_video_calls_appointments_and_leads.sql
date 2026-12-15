-- Video calls, parts 3 & 4 (spec 2026-12-13-video-calls-design.md):
-- - Online appointments (`appointments.is_online`, timed medical/non_medical only)
-- - Appointment-linked video calls (`video_calls.appointment_id`, one open call per appointment)
-- - Lead-linked video calls (`video_calls.lead_id`, cascaded on lead deletion)

ALTER TABLE appointments
    ADD COLUMN IF NOT EXISTS is_online BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE appointments
    DROP CONSTRAINT IF EXISTS appointments_online_requires_timed_patient_chk;
ALTER TABLE appointments
    ADD CONSTRAINT appointments_online_requires_timed_patient_chk
        CHECK (
            NOT is_online
            OR (
                appointment_type <> 'internal'
                AND NOT all_day
                AND time_start IS NOT NULL
                AND time_end IS NOT NULL
            )
        );

ALTER TABLE video_calls
    ADD COLUMN IF NOT EXISTS appointment_id UUID REFERENCES appointments(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS lead_id UUID REFERENCES leads(id) ON DELETE CASCADE;

ALTER TABLE video_calls
    DROP CONSTRAINT IF EXISTS video_calls_context_excl_chk,
    DROP CONSTRAINT IF EXISTS video_calls_appointment_kind_chk;

-- An open appointment call must stay linked to its appointment; ended calls
-- keep `kind = 'appointment'` when the appointment is later deleted and
-- `ON DELETE SET NULL` clears `appointment_id`.
ALTER TABLE video_calls
    ADD CONSTRAINT video_calls_context_excl_chk
        CHECK (NOT (appointment_id IS NOT NULL AND lead_id IS NOT NULL)),
    ADD CONSTRAINT video_calls_appointment_kind_chk
        CHECK (
            kind <> 'appointment'
            OR appointment_id IS NOT NULL
            OR ended_at IS NOT NULL
        );

CREATE UNIQUE INDEX IF NOT EXISTS uq_video_calls_open_appointment
    ON video_calls (appointment_id)
    WHERE appointment_id IS NOT NULL AND ended_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_video_calls_appointment
    ON video_calls (appointment_id, created_at DESC)
    WHERE appointment_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_video_calls_lead
    ON video_calls (lead_id, created_at DESC)
    WHERE lead_id IS NOT NULL;
