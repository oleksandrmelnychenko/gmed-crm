-- Patients' birthdays for staff (owner request 2026-12-10): the bell notice,
-- the header count and the «День рождения» chip and filter of the list.

-- The patient has a birthday on `p_day` (a Europe/Berlin calendar day): the
-- same month and day, one year old at least. Born on 29 February: on
-- 28 February in a year without that day.
CREATE OR REPLACE FUNCTION patient_birthday_on(p_birth_date DATE, p_day DATE)
RETURNS BOOLEAN
LANGUAGE sql
IMMUTABLE
PARALLEL SAFE
AS $$
    SELECT p_birth_date IS NOT NULL
       AND p_day IS NOT NULL
       AND EXTRACT(YEAR FROM p_birth_date) < EXTRACT(YEAR FROM p_day)
       AND (
            (EXTRACT(MONTH FROM p_birth_date) = EXTRACT(MONTH FROM p_day)
             AND EXTRACT(DAY FROM p_birth_date) = EXTRACT(DAY FROM p_day))
            OR (EXTRACT(MONTH FROM p_birth_date) = 2
                AND EXTRACT(DAY FROM p_birth_date) = 29
                AND EXTRACT(MONTH FROM p_day) = 2
                AND EXTRACT(DAY FROM p_day) = 28
                AND EXTRACT(MONTH FROM p_day + 1) = 3)
       )
$$;

-- One row per birthday the daily job told staff about: once per patient and
-- day, whatever the restarts.
CREATE TABLE IF NOT EXISTS patient_birthday_notices (
    patient_id UUID NOT NULL REFERENCES patients(id) ON DELETE CASCADE,
    birthday_on DATE NOT NULL,
    recipients UUID[] NOT NULL DEFAULT '{}'::uuid[],
    notified_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (patient_id, birthday_on)
);
