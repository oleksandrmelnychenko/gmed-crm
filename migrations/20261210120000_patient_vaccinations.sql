-- Structured vaccinations («Impfungen») in the patient's clinical record.
-- One row per given (or declared) dose; the per-disease status overview is
-- computed from these rows on read. A manual status per disease covers what
-- the rows cannot say, such as «nicht geimpft». The free-text
-- patient_impfstatus stays as it is (clinical PDF, portal, Art. 15 export).
-- Rows are soft-deleted; every change is versioned in
-- patient_clinical_versions (section `vaccinations`) and audit_log.

CREATE TABLE IF NOT EXISTS patient_vaccinations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    patient_id UUID NOT NULL REFERENCES patients(id) ON DELETE CASCADE,
    disease TEXT NOT NULL CHECK (disease ~ '^[a-z0-9_]{1,40}$'),
    disease_other TEXT CHECK (disease_other IS NULL OR char_length(disease_other) BETWEEN 1 AND 120),
    vaccine_name TEXT CHECK (vaccine_name IS NULL OR char_length(vaccine_name) <= 200),
    vaccinated_on DATE NOT NULL,
    dose_type TEXT NOT NULL CHECK (dose_type IN ('primary_1', 'primary_2', 'primary_3', 'booster')),
    lot_number TEXT CHECK (lot_number IS NULL OR char_length(lot_number) <= 60),
    administered_by TEXT CHECK (administered_by IS NULL OR char_length(administered_by) <= 200),
    administered_country TEXT CHECK (administered_country IS NULL OR administered_country ~ '^[A-Z]{2}$'),
    source TEXT CHECK (source IS NULL OR source IN ('vaccination_card', 'medical_certificate', 'patient_statement')),
    proof_document_id UUID REFERENCES documents(id) ON DELETE SET NULL,
    next_booster_due DATE,
    note TEXT CHECK (note IS NULL OR char_length(note) <= 2000),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,
    deleted_by UUID REFERENCES users(id) ON DELETE SET NULL,
    deletion_note TEXT CHECK (deletion_note IS NULL OR char_length(deletion_note) <= 500),
    CHECK ((disease = 'other') = (disease_other IS NOT NULL)),
    CHECK (next_booster_due IS NULL OR next_booster_due >= vaccinated_on)
);

CREATE INDEX IF NOT EXISTS idx_patient_vaccinations_patient
    ON patient_vaccinations(patient_id, vaccinated_on DESC)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_patient_vaccinations_proof_document
    ON patient_vaccinations(proof_document_id)
    WHERE proof_document_id IS NOT NULL;

-- Manual status of one disease; no row = computed from the entries.
CREATE TABLE IF NOT EXISTS patient_vaccination_status_overrides (
    patient_id UUID NOT NULL REFERENCES patients(id) ON DELETE CASCADE,
    disease TEXT NOT NULL CHECK (disease ~ '^[a-z0-9_]{1,40}$'),
    -- '' for a listed disease; the lower-cased name for `other`.
    disease_other TEXT NOT NULL DEFAULT '' CHECK (char_length(disease_other) <= 120),
    status TEXT NOT NULL CHECK (status IN ('vaccinated', 'incomplete', 'not_vaccinated', 'unknown')),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (patient_id, disease, disease_other),
    CHECK ((disease = 'other') = (disease_other <> ''))
);
