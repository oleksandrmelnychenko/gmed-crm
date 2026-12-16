-- Owner 2026-12-16: a diagnosis sent to the record from a video call is not
-- shown in the patient's cabinet until staff release it. Every other diagnosis
-- stays visible as before.
ALTER TABLE patient_diagnoses
    ADD COLUMN hidden_from_patient BOOLEAN NOT NULL DEFAULT false;
