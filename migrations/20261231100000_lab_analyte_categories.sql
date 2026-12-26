-- One category per laboratory analyte for all patients (owner 2026-12-26).
--
-- Every laboratory prints its own headings, some print none. The program knows the
-- usual analytes; what the office decides otherwise is kept here and applies to every
-- patient card and every patient's cabinet. The heading of the document stays with
-- the result.
CREATE TABLE ref_lab_analyte_categories (
    analyte_key TEXT NOT NULL CHECK (analyte_key <> '' AND length(analyte_key) <= 200),
    -- 'share' (%), 'amount' or 'urine': "Lymphozyten" in % and in Tsd./µl are two.
    kind TEXT NOT NULL CHECK (kind IN ('share', 'amount', 'urine')),
    category TEXT NOT NULL CHECK (category IN (
        'blood', 'diffRelative', 'diffAbsolute', 'clotting', 'electrolytes', 'kidney',
        'diabetes', 'lipids', 'liver', 'protein', 'pancreas', 'thyroid', 'iron', 'tumour',
        'hormones', 'inflammation', 'vitamins', 'heart', 'antibodies', 'allergy',
        'infection', 'urine')),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (analyte_key, kind)
);
