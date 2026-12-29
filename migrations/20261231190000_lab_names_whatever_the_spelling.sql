-- One laboratory analyte whatever way its name is printed (owner 2026-12-29:
-- «HbA1c», «Hb A1c» and «V HbA1c (NGSP)» stood in three rows).
--
-- Names were compared letter by letter. Blanks, hyphens, commas, brackets and a
-- pen mark beside the row no longer make another analyte. What the office joined
-- or took apart goes first; an unclear name stays as it is printed.

CREATE FUNCTION lab_analyte_loose_key(name TEXT) RETURNS TEXT
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT regexp_replace(lower(name), '[\s.,;:()\[\]{}"''`´_/\\*|=<>+√✓✔→–—-]+', '', 'g')
$$;

ALTER TABLE ref_lab_analyte_aliases
    ADD COLUMN loose_key TEXT GENERATED ALWAYS AS (lab_analyte_loose_key(alias_name)) STORED,
    ADD COLUMN target_loose_key TEXT GENERATED ALWAYS AS (lab_analyte_loose_key(target_name)) STORED;
CREATE INDEX ref_lab_analyte_aliases_loose_key ON ref_lab_analyte_aliases (loose_key);
CREATE INDEX ref_lab_analyte_aliases_target_loose_key ON ref_lab_analyte_aliases (target_loose_key);

-- A name the office took out of a joined analyte: it stands for itself.
CREATE TABLE ref_lab_analyte_own_names (
    name_key   TEXT PRIMARY KEY CHECK (name_key <> '' AND length(name_key) <= 200),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE OR REPLACE FUNCTION lab_analyte_name(name TEXT) RETURNS TEXT
LANGUAGE sql STABLE STRICT AS $$
    SELECT COALESCE(
        (SELECT target_name FROM ref_lab_analyte_aliases WHERE alias_key = lab_analyte_key(name)),
        (SELECT min(known.target_name)
           FROM (SELECT target_name FROM ref_lab_analyte_aliases WHERE loose_key = ANY (keys.loose)
                 UNION
                 SELECT target_name FROM ref_lab_analyte_aliases WHERE target_loose_key = ANY (keys.loose)
                ) known
          WHERE NOT EXISTS (SELECT 1 FROM ref_lab_analyte_own_names own
                             WHERE own.name_key = lab_analyte_key(name))
         HAVING count(DISTINCT lab_analyte_key(known.target_name)) = 1),
        name)
      -- A tick beside the row is read as «V», the number of a remark as a digit.
      FROM (SELECT ARRAY[
                lab_analyte_loose_key(name),
                lab_analyte_loose_key(regexp_replace(btrim(name), '^(?:[0-9]|[Vv])\s+', ''))
            ] AS loose) keys
$$;

-- More printed names of known analytes. The second name leads to the one in use.
INSERT INTO ref_lab_analyte_aliases (alias_key, alias_name, target_name, built_in)
SELECT lab_analyte_key(added.name), added.name, lab_analyte_name(added.known), true
  FROM (VALUES
    ('hb a1c (absolut)', 'hba1c'),
    ('got (ast)', 'got (asat)'),
    ('ast (got)', 'got (asat)'),
    ('gpt (alt)', 'gpt (alat)'),
    ('alt (gpt)', 'gpt (alat)'),
    ('hbe (mch)', 'mch (hbe)'),
    ('rdw (ery)', 'rdw'),
    ('kreatinin (s)', 'kreatinin'),
    ('gfr (ckd-epi, levey 2009)', 'egfr'),
    ('tsh basal', 'tsh'),
    ('blutzucker', 'glucose'),
    ('glucose venös (plasma)', 'glucose'),
    ('glucose (plasma)', 'glucose'),
    ('blutzucker (basal)', 'Glukose (nüchtern)'),
    ('blutzucker (nüchtern)', 'Glukose (nüchtern)'),
    ('nüchternblutzucker', 'Glukose (nüchtern)'),
    ('nüchternglukose', 'Glukose (nüchtern)'),
    ('nüchternglucose', 'Glukose (nüchtern)'),
    ('glucose (nüchtern)', 'Glukose (nüchtern)')
  ) AS added(name, known)
 WHERE lab_analyte_key(added.name) <> lab_analyte_key(lab_analyte_name(added.known))
   AND NOT EXISTS (SELECT 1 FROM ref_lab_analyte_aliases other
                    WHERE lab_analyte_key(other.target_name) = lab_analyte_key(added.name))
ON CONFLICT (alias_key) DO NOTHING;
