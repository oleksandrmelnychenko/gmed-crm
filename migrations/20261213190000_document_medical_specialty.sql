-- Medical specialty as its own document field (owner 2026-12-13): a DERMA
-- prescription keeps «MED · Рецепт» as its category and DERMA as its
-- specialty. The values are the specialty subcategories under `medical` in
-- ref_document_categories (medical_derma, medical_lab, …), so documents filed
-- under a specialty until now move over without loss.

ALTER TABLE documents
    ADD COLUMN IF NOT EXISTS medical_specialty TEXT
        REFERENCES ref_document_categories(id) ON UPDATE CASCADE;

CREATE INDEX IF NOT EXISTS documents_medical_specialty_idx
    ON documents (medical_specialty)
    WHERE medical_specialty IS NOT NULL;

-- Every write path (older clients, classifier suggestions, imports) may still
-- send a specialty as the category: it becomes the specialty and the category
-- becomes `medical`. A type under a specialty (LAB results, CT, MRT, …) keeps
-- its category and names its specialty. A document with a specialty is
-- medical data whatever else it says.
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
        NEW.is_medical := true;
        NEW.access_category := 'medical';
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS documents_normalize_medical_specialty ON documents;
CREATE TRIGGER documents_normalize_medical_specialty
    BEFORE INSERT OR UPDATE ON documents
    FOR EACH ROW
    EXECUTE FUNCTION documents_normalize_medical_specialty();

-- Existing documents: the trigger above moves a specialty category on this
-- update; a type under a specialty gets its specialty named. Their «changed»
-- time stays as it was.
ALTER TABLE documents DISABLE TRIGGER set_updated_at_doc;

UPDATE documents d
   SET category = d.category
  FROM ref_document_categories c
 WHERE c.id = d.category
   AND d.medical_specialty IS NULL
   AND (
        (c.parent_id = 'medical' AND c.level = 'subcategory')
        OR c.parent_id IN (
            SELECT id
              FROM ref_document_categories
             WHERE parent_id = 'medical' AND level = 'subcategory'
        )
   );

ALTER TABLE documents ENABLE TRIGGER set_updated_at_doc;
