-- The types of an examination become a directory the office maintains itself
-- (owner 2026-12-29), next to the specializations. The eight types so far were
-- fixed in the program.
CREATE TABLE ref_examination_types (
    id         TEXT PRIMARY KEY CHECK (id ~ '^[a-z0-9_]{1,60}$'),
    name_de    TEXT NOT NULL CHECK (btrim(name_de) <> '' AND length(name_de) <= 120),
    name_ru    TEXT NOT NULL CHECK (btrim(name_ru) <> '' AND length(name_ru) <= 120),
    -- Parts of a title that tell the type where nobody chose one.
    words      TEXT[] NOT NULL DEFAULT '{}',
    selectable BOOLEAN NOT NULL DEFAULT true,
    origin     TEXT NOT NULL DEFAULT 'custom' CHECK (origin IN ('system', 'custom')),
    sort_order INTEGER NOT NULL DEFAULT 100,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

COMMENT ON COLUMN ref_examination_types.origin IS
    'system: shipped, may be renamed or switched off but not deleted; custom: added by the office.';

INSERT INTO ref_examination_types (id, name_de, name_ru, origin, sort_order) VALUES
    ('sonography', 'Sonographie', 'УЗИ', 'system', 10),
    ('mri', 'MRT', 'МРТ', 'system', 20),
    ('ct', 'CT', 'КТ', 'system', 30),
    ('radiology', 'Röntgen', 'Рентген', 'system', 40),
    ('ecg', 'EKG', 'ЭКГ', 'system', 50),
    ('echo', 'Echokardiographie', 'ЭхоКГ', 'system', 60),
    ('endoscopy', 'Endoskopie', 'Эндоскопия', 'system', 70),
    ('lab', 'Labor', 'Лаборатория', 'system', 80),
    ('histology', 'Histologie', 'Гистология', 'system', 90),
    ('microbiology', 'Mikrobiologie', 'Микробиология', 'system', 100),
    ('exam', 'Untersuchung', 'Осмотр', 'system', 110),
    ('other', 'Sonstige', 'Другое', 'system', 1000);

ALTER TABLE patient_examinations DROP CONSTRAINT IF EXISTS patient_examinations_kind_check;
ALTER TABLE patient_examinations
    ADD CONSTRAINT patient_examinations_kind_fkey
        FOREIGN KEY (kind) REFERENCES ref_examination_types(id);
CREATE INDEX IF NOT EXISTS idx_patient_examinations_kind ON patient_examinations (kind) WHERE kind IS NOT NULL;
