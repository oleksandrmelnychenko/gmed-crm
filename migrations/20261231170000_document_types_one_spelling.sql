-- One document type, one spelling (owner 2026-12-29: «Arztbrief» and
-- «Radiologischer Befund» stood twice in the type list).
--
-- documents.art is free text. The patient card wrote the German word
-- ("Arztbrief"), the documents page the program code ("arztbrief"), and a
-- category chosen for an untyped upload became its type as well
-- ("medical_arztbrief"). All three show the same name.
--
-- The types with more than one spelling get a directory of spellings. Every
-- write is brought to the one code, and the stored documents move over. Types
-- whose code decides on signatures or generated versions (contracts, single
-- order, cost estimates, consents to data release, appointment confirmation)
-- are left out on purpose: a hand-typed name must not turn into one of them.

CREATE TABLE document_types (
    code       TEXT PRIMARY KEY,
    is_medical BOOLEAN NOT NULL DEFAULT false
);

CREATE TABLE document_type_spellings (
    spelling TEXT PRIMARY KEY,
    code     TEXT NOT NULL REFERENCES document_types(code) ON UPDATE CASCADE
);

COMMENT ON TABLE document_types IS
    'Document types (documents.art) that were stored under more than one spelling.';
COMMENT ON COLUMN document_types.is_medical IS
    'A document of this type is medical data whatever its category says.';
COMMENT ON TABLE document_type_spellings IS
    'Other spellings of a type: lower case, blanks and hyphens as underscores.';

INSERT INTO document_types (code, is_medical) VALUES
    ('arztbrief', true),
    ('befund', true),
    ('imaging_report', true),
    ('pathology_report', true),
    ('medical_report', true),
    ('medical_entlassungsbrief', true),
    ('medical_lab_results', true),
    ('medical_operationsbericht', true),
    ('medical_prescription', true),
    ('medical_ueberweisung', true),
    ('treatment_plan', true),
    ('medication_summary', true),
    ('invoice_document', false),
    ('payment_proof', false),
    ('insurance_document', false),
    ('contract_document', false),
    ('translated_document', false),
    ('consent_form', false),
    ('passport', false),
    ('residence_permit', false),
    ('other', false);

INSERT INTO document_type_spellings (spelling, code) VALUES
    ('medical_arztbrief', 'arztbrief'),
    ('врачебное_письмо', 'arztbrief'),
    ('medical_befund', 'befund'),
    ('заключение', 'befund'),
    ('medical_radiology_report', 'imaging_report'),
    ('radiologischer_befund', 'imaging_report'),
    ('bildgebungsbefund', 'imaging_report'),
    ('заключение_радиолога', 'imaging_report'),
    ('pathologischer_befund', 'pathology_report'),
    ('pathologiebefund', 'pathology_report'),
    ('medical_bericht', 'medical_report'),
    ('arztbericht', 'medical_report'),
    ('медицинский_отчёт', 'medical_report'),
    ('медицинский_отчет', 'medical_report'),
    ('discharge_summary', 'medical_entlassungsbrief'),
    ('entlassungsbrief', 'medical_entlassungsbrief'),
    ('выписной_эпикриз', 'medical_entlassungsbrief'),
    ('lab_results', 'medical_lab_results'),
    ('laborbefund', 'medical_lab_results'),
    ('laborergebnisse', 'medical_lab_results'),
    ('результаты_анализов', 'medical_lab_results'),
    ('op_bericht', 'medical_operationsbericht'),
    ('operationsbericht', 'medical_operationsbericht'),
    ('протокол_операции', 'medical_operationsbericht'),
    ('prescription', 'medical_prescription'),
    ('rezept', 'medical_prescription'),
    ('рецепт', 'medical_prescription'),
    ('referral', 'medical_ueberweisung'),
    ('überweisung', 'medical_ueberweisung'),
    ('ueberweisung', 'medical_ueberweisung'),
    ('направление', 'medical_ueberweisung'),
    ('untersuchungsplan', 'treatment_plan'),
    ('medikationsplan', 'medication_summary'),
    ('invoice', 'invoice_document'),
    ('rechnung', 'invoice_document'),
    ('счёт', 'invoice_document'),
    ('счет', 'invoice_document'),
    ('finance_payment_proof', 'payment_proof'),
    ('zahlungsnachweis', 'payment_proof'),
    ('zahlungsbeleg', 'payment_proof'),
    ('подтверждение_оплаты', 'payment_proof'),
    ('versicherungsunterlage', 'insurance_document'),
    ('contract', 'contract_document'),
    ('vertrag', 'contract_document'),
    ('договор', 'contract_document'),
    ('translation', 'translated_document'),
    ('übersetzung', 'translated_document'),
    ('uebersetzung', 'translated_document'),
    ('einverständniserklärung', 'consent_form'),
    ('einverstaendniserklaerung', 'consent_form'),
    ('personal_passport', 'passport'),
    ('reisepass', 'passport'),
    ('паспорт', 'passport'),
    ('personal_residence_permit', 'residence_permit'),
    ('aufenthaltstitel', 'residence_permit'),
    ('sonstiges', 'other'),
    ('sonstige', 'other'),
    ('прочее', 'other');

-- The code of a type for any of its spellings; an unknown type stays as typed.
CREATE FUNCTION canonical_document_type(p_art TEXT)
RETURNS TEXT
LANGUAGE sql
STABLE
AS $$
    SELECT COALESCE(
        (SELECT known.code
           FROM (
                SELECT spelling, code FROM document_type_spellings
                UNION ALL
                SELECT code, code FROM document_types
           ) known
          WHERE known.spelling =
                -- lower() leaves umlauts and Cyrillic alone under the C locale.
                translate(
                    regexp_replace(lower(btrim(p_art)), '[[:space:]-]+', '_', 'g'),
                    'ÄÖÜАБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ',
                    'äöüабвгдеёжзийклмнопрстуфхцчшщъыьэюя'
                )
          LIMIT 1),
        p_art
    )
$$;

CREATE FUNCTION documents_canonical_type()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    NEW.art := canonical_document_type(NEW.art);
    RETURN NEW;
END;
$$;

-- Named to run before documents_prefill_valid_until, which reads the type.
CREATE TRIGGER documents_canonical_type
    BEFORE INSERT OR UPDATE OF art ON documents
    FOR EACH ROW
    EXECUTE FUNCTION documents_canonical_type();

-- Stored documents. A document that turns out to be of a medical type is
-- stored as medical data, by the rule of 2026-09-28; an invoice source
-- document cannot be medical and keeps its flag, a concierge receipt is
-- immutable and keeps its type. Nothing else changes, not even «changed at»;
-- every document is audited with its previous values.
ALTER TABLE documents DISABLE TRIGGER set_updated_at_doc;

WITH typed AS (
    SELECT document.id,
           document.art AS previous_art,
           document.is_medical AS previous_is_medical,
           document.access_category AS previous_access_category,
           canonical_document_type(document.art) AS art,
           COALESCE(kind.is_medical, false)
               AND NOT EXISTS (
                   SELECT 1 FROM external_invoices invoice
                   WHERE invoice.source_document_id = document.id
               ) AS medical_type
    FROM documents document
    LEFT JOIN document_types kind ON kind.code = canonical_document_type(document.art)
    WHERE NOT EXISTS (
        SELECT 1 FROM concierge_expense_submissions submission
        WHERE submission.receipt_document_id = document.id
    )
    FOR UPDATE OF document
),
changed AS (
    UPDATE documents document
       SET art = typed.art,
           is_medical = document.is_medical OR typed.medical_type,
           access_category = CASE WHEN typed.medical_type THEN 'medical'
                                  ELSE document.access_category END
      FROM typed
     WHERE document.id = typed.id
       AND (
            typed.art IS DISTINCT FROM typed.previous_art
            OR (typed.medical_type
                AND (NOT document.is_medical
                     OR document.access_category IS DISTINCT FROM 'medical'))
       )
    RETURNING document.id, document.patient_id, document.lead_id, document.order_id,
              document.art, document.is_medical, document.access_category,
              typed.previous_art, typed.previous_is_medical, typed.previous_access_category
)
INSERT INTO audit_log (user_id, action, entity_type, entity_id, old_value, new_value, context)
SELECT NULL,
       'merge_document_type_spelling',
       'document',
       changed.id,
       jsonb_build_object(
           'art', changed.previous_art,
           'is_medical', changed.previous_is_medical,
           'access_category', changed.previous_access_category
       ),
       jsonb_build_object(
           'art', changed.art,
           'is_medical', changed.is_medical,
           'access_category', changed.access_category
       ),
       jsonb_build_object(
           'patient_id', changed.patient_id,
           'lead_id', changed.lead_id,
           'order_id', changed.order_id,
           'reason', 'document_type_spellings',
           'repair', '20261231170000_document_types_one_spelling'
       )
FROM changed;

ALTER TABLE documents ENABLE TRIGGER set_updated_at_doc;
