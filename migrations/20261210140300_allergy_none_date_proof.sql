-- Client list 2026-12-10, allergies:
--   * «keine» as a documented entry with a note: allergy_category 'none';
--   * the day of entry or of the last change: updated_at;
--   * an optional proof document: proof_document_id.
ALTER TABLE patient_clinical_warnings
    DROP CONSTRAINT IF EXISTS patient_clinical_warnings_allergy_category_check;

ALTER TABLE patient_clinical_warnings
    ADD CONSTRAINT patient_clinical_warnings_allergy_category_check
    CHECK (
        allergy_category IS NULL
        OR (
            kind = 'allergie'
            AND allergy_category IN (
                'medication',
                'plaster',
                'contrast_media',
                'iodine',
                'latex',
                'other',
                'none'
            )
        )
    );

ALTER TABLE patient_clinical_warnings
    ADD COLUMN updated_at TIMESTAMPTZ,
    ADD COLUMN proof_document_id UUID REFERENCES documents(id) ON DELETE SET NULL;

UPDATE patient_clinical_warnings SET updated_at = created_at WHERE updated_at IS NULL;

ALTER TABLE patient_clinical_warnings
    ALTER COLUMN updated_at SET DEFAULT now(),
    ALTER COLUMN updated_at SET NOT NULL;

COMMENT ON COLUMN patient_clinical_warnings.allergy_category IS
    'Optional medical allergy category (allergie rows only): critical categories (medication, plaster, contrast_media, iodine, latex), general (other), or none (documented: no known allergies; never beside another allergy). NULL for CAVE warnings and legacy uncategorized allergies.';
COMMENT ON COLUMN patient_clinical_warnings.updated_at IS
    'When the entry was made or its content last changed; a save that leaves the entry as it was keeps it.';
COMMENT ON COLUMN patient_clinical_warnings.proof_document_id IS
    'Optional document of the same patient proving the entry (staff only, never shown in the portal).';
