-- Vaccinating site from GMED's own directory (owner 2026-12-10: «з нашої
-- системи або не з нашої системи»): a provider and optionally its doctor,
-- like the other clinical entries. Otherwise the free-text practice
-- (`administered_by`) plus an optional free-text doctor.

ALTER TABLE patient_vaccinations
    ADD COLUMN IF NOT EXISTS provider_id UUID REFERENCES providers(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS doctor_id UUID REFERENCES provider_doctors(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS administered_doctor TEXT
        CHECK (administered_doctor IS NULL OR char_length(administered_doctor) BETWEEN 1 AND 200);

CREATE INDEX IF NOT EXISTS idx_patient_vaccinations_provider_id
    ON patient_vaccinations(provider_id)
    WHERE provider_id IS NOT NULL;
