-- Names of one laboratory analyte, joined once for all patients (owner 2026-12-26).
--
-- Joining "GOT" with "GOT (ASAT)" used to rename the results of one patient; the next
-- document and the next patient knew nothing of it. The rule is kept here and applied
-- when results are read, so the result keeps the name its document gave it and a rule
-- can be taken back.
CREATE FUNCTION lab_analyte_key(name TEXT) RETURNS TEXT
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT lower(regexp_replace(btrim(name), '\s+', ' ', 'g'))
$$;

CREATE TABLE ref_lab_analyte_aliases (
    alias_key TEXT PRIMARY KEY CHECK (alias_key <> '' AND length(alias_key) <= 200),
    alias_name TEXT NOT NULL,
    target_name TEXT NOT NULL CHECK (btrim(target_name) <> '' AND length(target_name) <= 200),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (lab_analyte_key(target_name) <> alias_key)
);

CREATE FUNCTION lab_analyte_name(name TEXT) RETURNS TEXT
LANGUAGE sql STABLE STRICT AS $$
    SELECT COALESCE(
        (SELECT target_name FROM ref_lab_analyte_aliases WHERE alias_key = lab_analyte_key(name)),
        name)
$$;

-- What was joined in single cards so far becomes a rule, where the cards agree.
WITH joined AS (
    SELECT lab_analyte_key(old_value->>'analyte_name') AS alias_key,
           min(btrim(old_value->>'analyte_name')) AS alias_name,
           min(btrim(new_value->>'analyte_name')) AS target_name,
           count(DISTINCT lab_analyte_key(new_value->>'analyte_name')) AS targets
      FROM audit_log
     WHERE action = 'merge_patient_lab_result'
       AND btrim(old_value->>'analyte_name') <> ''
       AND btrim(new_value->>'analyte_name') <> ''
       AND lab_analyte_key(old_value->>'analyte_name') <> lab_analyte_key(new_value->>'analyte_name')
     GROUP BY 1
)
INSERT INTO ref_lab_analyte_aliases (alias_key, alias_name, target_name)
SELECT alias_key, alias_name, target_name
  FROM joined
 WHERE targets = 1
   AND length(alias_key) <= 200
   AND NOT EXISTS (SELECT 1 FROM joined other WHERE other.alias_key = lab_analyte_key(joined.target_name));
