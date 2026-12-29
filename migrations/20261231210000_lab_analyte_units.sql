-- The unit one laboratory analyte is shown in, chosen by the office for all
-- patients (owner 2026-12-29). A result keeps the value and the unit its
-- document printed; only the tables convert.
CREATE TABLE ref_lab_analyte_units (
    analyte_key TEXT PRIMARY KEY CHECK (analyte_key <> '' AND length(analyte_key) <= 200),
    unit        TEXT NOT NULL CHECK (btrim(unit) <> '' AND length(unit) <= 40),
    updated_by  UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
