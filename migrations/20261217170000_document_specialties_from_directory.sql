-- One source of medical specialties (owner 2026-12-17): the directory the
-- office maintains under «Специализации» (medical_specializations). Documents
-- had a second list of their own, the specialty subcategories under `medical`
-- in ref_document_categories.
--
-- The subcategories stay as the key documents, types (CT, lab results, …) and
-- access rules refer to, but each one now belongs to a directory entry and
-- takes its names and its availability from it. Nobody edits them by hand.

ALTER TABLE ref_document_categories
    ADD COLUMN specialization_id UUID UNIQUE
        REFERENCES medical_specializations(id) ON DELETE RESTRICT,
    ADD COLUMN name_ru TEXT,
    ADD COLUMN replaced_by TEXT REFERENCES ref_document_categories(id);

COMMENT ON COLUMN ref_document_categories.specialization_id IS
    'Directory entry a medical specialty belongs to. Names and selectable follow it.';
COMMENT ON COLUMN ref_document_categories.replaced_by IS
    'The specialty that took this one over: documents sent with the old key get the new one.';

CREATE FUNCTION sync_document_specialty_from_directory()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    UPDATE ref_document_categories
       SET name_de = COALESCE(NULLIF(btrim(NEW.name_de), ''), NEW.name_en),
           name_en = NEW.name_en,
           name_ru = COALESCE(NULLIF(btrim(NEW.name_ru), ''), NULLIF(btrim(NEW.name_de), ''), NEW.name_en),
           selectable = NEW.is_active AND NEW.deleted_at IS NULL
     WHERE specialization_id = NEW.id;
    IF NOT FOUND AND NEW.deleted_at IS NULL THEN
        INSERT INTO ref_document_categories (
            id, parent_id, level, name_de, name_en, name_ru, is_medical,
            portal_group, sort_order, access_category, selectable, specialization_id
        ) VALUES (
            'medical_specialization_' || replace(NEW.id::text, '-', ''),
            'medical', 'subcategory',
            COALESCE(NULLIF(btrim(NEW.name_de), ''), NEW.name_en),
            NEW.name_en,
            COALESCE(NULLIF(btrim(NEW.name_ru), ''), NULLIF(btrim(NEW.name_de), ''), NEW.name_en),
            true, 'medical_report', 500, 'medical', NEW.is_active, NEW.id
        );
    END IF;
    RETURN NULL;
END;
$$;

-- Link the specialties documents used so far. An entry of the same name in the
-- directory wins, then the entry that covers the field; what the directory
-- lacks is added to it. Two document specialties covered by one entry become
-- one: the first keeps its key, the other points to it.
DO $$
DECLARE
    item RECORD;
    target UUID;
    taken_by TEXT;
BEGIN
    FOR item IN
        SELECT * FROM (VALUES
            (1, 'medical_gastro', 'gastroenterologie', 'Gastroenterologie', 'Гастроэнтерология'),
            (2, 'medical_onko', 'haematologie_und_onkologie', 'Onkologie', 'Онкология'),
            (3, 'medical_hamat', 'haematologie_und_onkologie', 'Hämatologie', 'Гематология'),
            (4, 'medical_kardio', 'kardiologie', 'Kardiologie', 'Кардиология'),
            (5, 'medical_kardch', 'herzchirurgie', 'Kardiochirurgie', 'Кардиохирургия'),
            (6, 'medical_derma', 'dermatologie_und_venerologie', 'Dermatologie', 'Дерматология'),
            (7, 'medical_dermch', NULL, 'Dermatologische Chirurgie', 'Дерматологическая хирургия'),
            (8, 'medical_radiology', 'radiologie', 'Radiologie', 'Радиология'),
            (9, 'medical_lab', 'laboratoriumsmedizin', 'Labor', 'Лабораторные исследования'),
            (10, 'medical_patho_histo', 'pathologie', 'Histologie / Pathologie', 'Гистология / патология'),
            (11, 'medical_neuro', 'neurologie', 'Neurologie', 'Неврология'),
            (12, 'medical_neurch', 'neurochirurgie', 'Neurochirurgie', 'Нейрохирургия'),
            (13, 'medical_chir', 'chirurgie', 'Chirurgie', 'Хирургия'),
            (14, 'medical_gyn', 'gynaekologie_und_geburtshilfe', 'Gynäkologie', 'Гинекология'),
            (15, 'medical_gynch', NULL, 'Gynäkologische Chirurgie', 'Гинекологическая хирургия'),
            (16, 'medical_auge', 'augenheilkunde', 'Ophthalmologie', 'Офтальмология'),
            (17, 'medical_augch', NULL, 'Ophthalmologische Chirurgie', 'Офтальмологическая хирургия'),
            (18, 'medical_uro', 'urologie', 'Urologie', 'Урология'),
            (19, 'medical_uroch', NULL, 'Urologische Chirurgie', 'Урологическая хирургия'),
            (20, 'medical_schlaf', NULL, 'Schlafmedizin', 'Медицина сна'),
            (21, 'medical_endo', 'endokrinologie_und_diabetologie', 'Endokrinologie', 'Эндокринология'),
            (22, 'medical_endoch', NULL, 'Endokrine Chirurgie', 'Эндокринная хирургия'),
            (23, 'medical_vask', 'gefaesschirurgie', 'Gefäßchirurgie', 'Сосудистая хирургия'),
            (24, 'medical_orthol', 'orthopaedie_und_unfallchirurgie', 'Orthopädie', 'Ортопедия'),
            (25, 'medical_unfal', 'orthopaedie_und_unfallchirurgie', 'Unfallchirurgie', 'Травматология'),
            (26, 'medical_mkg', 'mund_kiefer_gesichtschirurgie', 'Mund-Kiefer-Gesichtschirurgie', 'Челюстно-лицевая хирургия'),
            (27, 'medical_dent', NULL, 'Zahnmedizin', 'Стоматология'),
            (28, 'medical_kfo', NULL, 'Kieferorthopädie', 'Ортодонтия'),
            (29, 'medical_plastchir', 'plastische_und_aesthetische_chirurgie', 'Plastische Chirurgie', 'Пластическая хирургия'),
            (30, 'medical_pad', 'kinder_und_jugendmedizin', 'Kinderheilkunde', 'Педиатрия'),
            (31, 'medical_physio_reha', 'physikalische_und_rehabilitative_medizin', 'Physiotherapie / Rehabilitation', 'Физиотерапия / реабилитация'),
            (32, 'medical_hno', 'hals_nasen_ohrenheilkunde', 'Hals-Nasen-Ohren-Heilkunde', 'Оториноларингология'),
            (33, 'medical_infekt', NULL, 'Infektiologie', 'Инфектология'),
            (34, 'medical_ana', 'anaesthesiologie', 'Anästhesie', 'Анестезиология'),
            (35, 'medical_nephro', 'nephrologie', 'Nephrologie', 'Нефрология'),
            (36, 'medical_psych', 'psychiatrie_und_psychotherapie', 'Psychiatrie', 'Психиатрия'),
            (37, 'medical_pneumo_resp', 'pneumologie', 'Pneumologie', 'Пульмонология'),
            (38, 'medical_prokto', NULL, 'Proktologie', 'Проктология'),
            (39, 'medical_rheum', 'rheumatologie', 'Rheumatologie', 'Ревматология'),
            (40, 'medical_ger', 'geriatrie', 'Geriatrie', 'Гериатрия'),
            (41, 'medical_allmed', 'allgemeinmedizin', 'Allgemeinmedizin', 'Общая медицина')
        ) AS specialty(position, category_id, directory_code, name_de, name_ru)
        ORDER BY position
    LOOP
        target := NULL;
        SELECT entry.id INTO target
          FROM medical_specializations entry
         WHERE entry.deleted_at IS NULL
           AND (lower(btrim(entry.name_de)) = lower(item.name_de)
                OR lower(btrim(entry.name_ru)) = lower(item.name_ru)
                OR entry.code = item.directory_code)
         ORDER BY (entry.code IS DISTINCT FROM item.directory_code
                   AND lower(btrim(entry.name_de)) IS DISTINCT FROM lower(item.name_de)),
                  (lower(btrim(entry.name_de)) IS DISTINCT FROM lower(item.name_de)),
                  entry.is_active DESC, entry.sort_order, entry.id
         LIMIT 1;
        IF target IS NULL THEN
            INSERT INTO medical_specializations (code, name_en, name_de, name_ru, sort_order)
            VALUES (
                'document_' || substr(item.category_id, 9),
                item.name_de, item.name_de, item.name_ru, 800 + item.position
            )
            RETURNING id INTO target;
        END IF;

        taken_by := NULL;
        SELECT category.id INTO taken_by
          FROM ref_document_categories category
         WHERE category.specialization_id = target;
        IF taken_by IS NULL THEN
            UPDATE ref_document_categories
               SET specialization_id = target
             WHERE id = item.category_id;
        ELSE
            UPDATE ref_document_categories
               SET replaced_by = taken_by, selectable = false, name_ru = item.name_ru
             WHERE id = item.category_id;
        END IF;
    END LOOP;
END;
$$;

CREATE TRIGGER medical_specialization_document_specialty
    AFTER INSERT OR UPDATE ON medical_specializations
    FOR EACH ROW
    EXECUTE FUNCTION sync_document_specialty_from_directory();

-- Runs the trigger once for every entry: names for the linked specialties and
-- a specialty for each entry documents did not know.
UPDATE medical_specializations SET name_en = name_en WHERE deleted_at IS NULL;

-- As in 20261213190000, plus: a specialty that was taken over by another one
-- is stored as that one, whatever the client or the classifier sent.
CREATE OR REPLACE FUNCTION documents_normalize_medical_specialty()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    category_parent TEXT;
    category_level TEXT;
    grandparent TEXT;
    parent_level TEXT;
BEGIN
    IF NEW.category IS NOT NULL THEN
        SELECT parent_id, level
          INTO category_parent, category_level
          FROM ref_document_categories
         WHERE id = NEW.category;
        IF category_parent = 'medical' AND category_level = 'subcategory' THEN
            NEW.medical_specialty := COALESCE(NEW.medical_specialty, NEW.category);
            NEW.category := 'medical';
        ELSIF category_parent IS NOT NULL AND category_parent <> 'medical' THEN
            SELECT parent_id, level
              INTO grandparent, parent_level
              FROM ref_document_categories
             WHERE id = category_parent;
            IF grandparent = 'medical' AND parent_level = 'subcategory' THEN
                NEW.medical_specialty := COALESCE(NEW.medical_specialty, category_parent);
            END IF;
        END IF;
    END IF;
    IF NEW.medical_specialty IS NOT NULL THEN
        SELECT COALESCE(specialty.replaced_by, NEW.medical_specialty)
          INTO NEW.medical_specialty
          FROM (SELECT 1) AS one
          LEFT JOIN ref_document_categories specialty ON specialty.id = NEW.medical_specialty;
        NEW.is_medical := true;
        NEW.access_category := 'medical';
    END IF;
    RETURN NEW;
END;
$$;

-- Documents filed under a specialty that was taken over. Their «changed» time
-- stays as it was.
ALTER TABLE documents DISABLE TRIGGER set_updated_at_doc;

UPDATE documents document
   SET medical_specialty = specialty.replaced_by
  FROM ref_document_categories specialty
 WHERE specialty.id = document.medical_specialty
   AND specialty.replaced_by IS NOT NULL
   AND NOT EXISTS (
        SELECT 1 FROM concierge_expense_submissions submission
         WHERE submission.receipt_document_id = document.id
   );

ALTER TABLE documents ENABLE TRIGGER set_updated_at_doc;
