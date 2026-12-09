-- Medical classification for patient allergies so clinically critical allergies
-- (medication, plaster, contrast_media, iodine, latex) always surface ahead of
-- general/environmental allergies (other) and legacy uncategorized entries.
ALTER TABLE patient_clinical_warnings
    ADD COLUMN IF NOT EXISTS allergy_category TEXT;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'patient_clinical_warnings_allergy_category_check'
          AND conrelid = 'patient_clinical_warnings'::regclass
    ) THEN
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
                        'other'
                    )
                )
            );
    END IF;
END
$$;

COMMENT ON COLUMN patient_clinical_warnings.allergy_category IS
    'Optional medical allergy category (allergie rows only): critical categories (medication, plaster, contrast_media, iodine, latex) or general (other). NULL for CAVE warnings and legacy uncategorized allergies.';
