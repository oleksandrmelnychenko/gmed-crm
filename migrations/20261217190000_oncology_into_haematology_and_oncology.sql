-- The directory has «Hämatologie und Onkologie»; a separate «Onkologie» added
-- beside it is not needed (owner 2026-12-17). Whatever uses it moves over and
-- the entry is deleted the way the directory page deletes one. Where no such
-- entry exists nothing changes.
DO $$
DECLARE
    target UUID;
    target_code CONSTANT TEXT := 'haematologie_und_onkologie';
    source RECORD;
    link RECORD;
BEGIN
    SELECT id INTO target
      FROM medical_specializations
     WHERE code = target_code AND deleted_at IS NULL;
    IF target IS NULL THEN
        RETURN;
    END IF;

    FOR source IN
        SELECT id, code
          FROM medical_specializations
         WHERE deleted_at IS NULL
           AND id <> target
           AND (lower(btrim(name_de)) = 'onkologie' OR lower(btrim(name_ru)) = 'онкология')
    LOOP
        -- Clinics and doctors: a primary specialty stays primary.
        FOR link IN
            SELECT * FROM (VALUES
                ('provider_specializations', 'provider_id'),
                ('provider_doctor_specializations', 'doctor_id')
            ) AS t(table_name, owner_column)
        LOOP
            EXECUTE format(
                'CREATE TEMP TABLE moved_primary ON COMMIT DROP AS
                 SELECT %2$I AS owner FROM %1$I WHERE specialization_id = $1 AND is_primary',
                link.table_name, link.owner_column) USING source.id;
            EXECUTE format(
                'DELETE FROM %1$I old USING %1$I kept
                  WHERE old.specialization_id = $1 AND kept.specialization_id = $2
                    AND kept.%2$I = old.%2$I',
                link.table_name, link.owner_column) USING source.id, target;
            EXECUTE format(
                'UPDATE %I SET specialization_id = $2 WHERE specialization_id = $1',
                link.table_name) USING source.id, target;
            EXECUTE format(
                'UPDATE %1$I SET is_primary = true
                  WHERE specialization_id = $1 AND NOT is_primary
                    AND %2$I IN (SELECT owner FROM moved_primary)',
                link.table_name, link.owner_column) USING target;
            DROP TABLE moved_primary;
        END LOOP;

        -- Medical record entries and shared work types.
        FOR link IN
            SELECT * FROM (VALUES
                ('patient_diagnosis_specializations', 'diagnosis_id'),
                ('patient_narrative_specializations', 'narrative_id'),
                ('patient_examination_specializations', 'examination_id'),
                ('medical_specialization_work_type_assignments', 'work_type_id')
            ) AS t(table_name, owner_column)
        LOOP
            EXECUTE format(
                'DELETE FROM %1$I old USING %1$I kept
                  WHERE old.specialization_id = $1 AND kept.specialization_id = $2
                    AND kept.%2$I = old.%2$I',
                link.table_name, link.owner_column) USING source.id, target;
            EXECUTE format(
                'UPDATE %I SET specialization_id = $2 WHERE specialization_id = $1',
                link.table_name) USING source.id, target;
        END LOOP;
        UPDATE medical_specialization_work_types work_type
           SET specialization_id = target
         WHERE work_type.specialization_id = source.id
           AND NOT EXISTS (
                SELECT 1 FROM medical_specialization_work_types kept
                 WHERE kept.specialization_id = target AND kept.code = work_type.code
                   AND kept.deleted_at IS NULL
           );

        -- The places that keep the code or the id itself.
        UPDATE providers SET fachbereich = target_code WHERE fachbereich = source.code;
        UPDATE provider_doctors SET fachbereich = target_code WHERE fachbereich = source.code;
        UPDATE leads
           SET requested_specialties = (
                SELECT jsonb_agg(value ORDER BY position)
                  FROM (
                    SELECT value, min(position) AS position
                      FROM (
                        SELECT CASE WHEN item = to_jsonb(source.code) THEN to_jsonb(target_code) ELSE item END AS value,
                               position
                          FROM jsonb_array_elements(requested_specialties) WITH ORDINALITY AS t(item, position)
                      ) renamed
                     GROUP BY value
                  ) kept
               )
         WHERE jsonb_typeof(requested_specialties) = 'array'
           AND requested_specialties @> jsonb_build_array(source.code);
        UPDATE order_intakes intake
           SET data = jsonb_set(data, '{specialization_ids}', (
                SELECT jsonb_agg(DISTINCT CASE WHEN item = to_jsonb(source.id::text) THEN to_jsonb(target::text) ELSE item END)
                  FROM jsonb_array_elements(data->'specialization_ids') item
               ))
         WHERE jsonb_typeof(data->'specialization_ids') = 'array'
           AND data->'specialization_ids' @> jsonb_build_array(source.id::text)
           AND EXISTS (
                SELECT 1 FROM orders
                 WHERE orders.id = intake.order_id AND orders.intake_state = 'draft'
           );

        UPDATE medical_specializations
           SET is_active = false, deleted_at = now(), updated_at = now()
         WHERE id = source.id;
        UPDATE ref_document_categories
           SET specialization_id = NULL, selectable = false
         WHERE specialization_id = source.id;
    END LOOP;

    -- Documents: `medical_onko` is the key of the one entry, as it is where a
    -- separate «Onkologie» never existed.
    IF EXISTS (
        SELECT 1 FROM ref_document_categories
         WHERE id = 'medical_onko' AND specialization_id IS NULL
    ) THEN
        UPDATE ref_document_categories
           SET specialization_id = NULL, selectable = false
         WHERE specialization_id = target;
        UPDATE ref_document_categories
           SET specialization_id = target, replaced_by = NULL
         WHERE id = 'medical_onko';
        UPDATE ref_document_categories
           SET name_de = 'Hämatologie', name_ru = 'Гематология', replaced_by = 'medical_onko'
         WHERE id = 'medical_hamat';
        -- Its trigger gives the key the names of the entry.
        UPDATE medical_specializations SET name_en = name_en WHERE id = target;

        ALTER TABLE documents DISABLE TRIGGER set_updated_at_doc;
        UPDATE documents document
           SET medical_specialty = 'medical_onko'
         WHERE medical_specialty = 'medical_hamat'
           AND NOT EXISTS (
                SELECT 1 FROM concierge_expense_submissions submission
                 WHERE submission.receipt_document_id = document.id
           );
        ALTER TABLE documents ENABLE TRIGGER set_updated_at_doc;
    END IF;
END;
$$;
