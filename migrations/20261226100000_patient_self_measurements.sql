-- What a patient measures at home and enters in the cabinet. It stays apart
-- from `patient_vital_measurements`: those are values of the medical record,
-- which the patient reads but never changes.
CREATE TABLE IF NOT EXISTS patient_self_measurements (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    patient_id UUID NOT NULL REFERENCES patients(id) ON DELETE CASCADE,
    metric TEXT NOT NULL CHECK (metric IN (
        'weight', 'blood_pressure', 'heart_rate', 'glucose', 'temperature',
        'oxygen_saturation', 'steps', 'sleep', 'waist'
    )),
    value DOUBLE PRECISION NOT NULL CHECK (value >= 0),
    -- The lower value of a blood pressure.
    value_secondary DOUBLE PRECISION CHECK (value_secondary IS NULL OR value_secondary > 0),
    measured_at TIMESTAMPTZ NOT NULL,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT patient_self_measurements_pair CHECK (
        (metric = 'blood_pressure') = (value_secondary IS NOT NULL)
    )
);

CREATE INDEX IF NOT EXISTS idx_patient_self_measurements_patient
    ON patient_self_measurements(patient_id, metric, measured_at DESC);

-- Which measurements the overview of the cabinet shows, in this order. No row:
-- the default set.
CREATE TABLE IF NOT EXISTS patient_measurement_widgets (
    patient_id UUID PRIMARY KEY REFERENCES patients(id) ON DELETE CASCADE,
    metrics TEXT[] NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
