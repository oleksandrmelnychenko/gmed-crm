-- The office records the same measurements the patient enters in the cabinet
-- (`patient_self_measurements`): blood sugar, steps, sleep and waist.
ALTER TABLE patient_vital_measurements
    ADD COLUMN IF NOT EXISTS glucose_mmol DOUBLE PRECISION,
    ADD COLUMN IF NOT EXISTS steps INTEGER,
    ADD COLUMN IF NOT EXISTS sleep_hours DOUBLE PRECISION,
    ADD COLUMN IF NOT EXISTS waist_cm DOUBLE PRECISION;

ALTER TABLE patient_vital_measurements
    DROP CONSTRAINT IF EXISTS patient_vital_measurements_has_payload,
    ADD CONSTRAINT patient_vital_measurements_has_payload CHECK (
        bp_systolic IS NOT NULL
        OR bp_diastolic IS NOT NULL
        OR heart_rate IS NOT NULL
        OR temperature_c IS NOT NULL
        OR oxygen_saturation IS NOT NULL
        OR respiratory_rate IS NOT NULL
        OR weight_kg IS NOT NULL
        OR height_cm IS NOT NULL
        OR bmi IS NOT NULL
        OR glucose_mmol IS NOT NULL
        OR steps IS NOT NULL
        OR sleep_hours IS NOT NULL
        OR waist_cm IS NOT NULL
    ),
    ADD CONSTRAINT patient_vital_measurements_glucose_positive CHECK (
        glucose_mmol IS NULL OR glucose_mmol > 0
    ),
    ADD CONSTRAINT patient_vital_measurements_steps_not_negative CHECK (
        steps IS NULL OR steps >= 0
    ),
    ADD CONSTRAINT patient_vital_measurements_sleep_range CHECK (
        sleep_hours IS NULL OR (sleep_hours >= 0 AND sleep_hours <= 24)
    ),
    ADD CONSTRAINT patient_vital_measurements_waist_positive CHECK (
        waist_cm IS NULL OR waist_cm > 0
    );
