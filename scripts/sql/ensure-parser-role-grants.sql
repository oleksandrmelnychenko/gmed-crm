-- Least-privilege PostgreSQL grants for the clinical-document-parser worker role.
--
-- Expects psql variable `:parser_user` (role must already exist with LOGIN).
-- Reconciles privileges idempotently: revokes all broad schema/table rights
-- first, then grants only the exact tables and columns needed by
-- `services/clinical-document-parser/app/worker.py` and the `BEFORE UPDATE`
-- integrity triggers on `documents`.

ALTER ROLE :"parser_user"
  NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION;

REVOKE ALL ON SCHEMA public FROM :"parser_user";
REVOKE ALL ON ALL TABLES IN SCHEMA public FROM :"parser_user";
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM :"parser_user";

GRANT USAGE ON SCHEMA public TO :"parser_user";

-- Worker job queues (claim via FOR UPDATE SKIP LOCKED and update status/draft).
GRANT SELECT, UPDATE ON clinical_document_imports TO :"parser_user";
GRANT SELECT, UPDATE ON document_auto_naming_jobs TO :"parser_user";

-- Documents: read metadata/storage_key and write only extraction/auto-naming fields.
GRANT SELECT ON documents TO :"parser_user";
GRANT UPDATE (
  extracted_text,
  text_extraction_status,
  text_extraction_method,
  text_extracted_at,
  text_extracted_by,
  auto_name,
  art,
  category,
  is_medical,
  access_category,
  document_date,
  source_person,
  source_institution,
  updated_at
) ON documents TO :"parser_user";

-- Patient display label for auto-naming only (no DOB, contact, address, passport).
GRANT SELECT (id, first_name, last_name, patient_id) ON patients TO :"parser_user";

-- Minimal FK columns read by BEFORE UPDATE integrity triggers on `documents`:
--   * protect_concierge_expense_receipt_document()
--   * protect_signed_signature_documents()
--   * protect_external_invoice_document_context()
GRANT SELECT (receipt_document_id) ON concierge_expense_submissions TO :"parser_user";
GRANT SELECT (id, result_document_id, test_mode) ON document_signature_requests TO :"parser_user";
GRANT SELECT (request_id, result_document_id) ON document_signature_members TO :"parser_user";
GRANT SELECT (source_document_id, source_concierge_expense_id, patient_id, order_id, invoice_scope, status) ON external_invoices TO :"parser_user";

-- Read by the triggers that keep the type and the category of a document to one
-- spelling: documents_canonical_type(), documents_normalize_medical_specialty().
GRANT SELECT ON ref_document_categories TO :"parser_user";
GRANT SELECT (code) ON document_types TO :"parser_user";
GRANT SELECT (spelling, code) ON document_type_spellings TO :"parser_user";

-- The column grants above let the parser write `access_category` and
-- `is_medical`, which also decide who may read a document. The worker only
-- ever tightens them (`access_category = 'medical'`, `is_medical = is_medical
-- OR …`); this trigger holds the parser role to that, so a compromised parser
-- cannot open a document to more readers (security review F-077/F-123).
-- The role name is a psql variable, so the function is created through
-- format() with it as a literal.
SELECT set_config('gmed.parser_role_name', :'parser_user', false);
DO $do$
BEGIN
  EXECUTE format($fn$
    CREATE OR REPLACE FUNCTION parser_documents_only_tighten() RETURNS trigger
    LANGUAGE plpgsql AS $body$
    BEGIN
      IF current_user = %L THEN
        IF NEW.access_category IS DISTINCT FROM OLD.access_category
           AND NEW.access_category IS DISTINCT FROM 'medical' THEN
          RAISE EXCEPTION 'the parser may only tighten access_category'
            USING ERRCODE = '42501';
        END IF;
        IF COALESCE(OLD.is_medical, false) AND NOT COALESCE(NEW.is_medical, false) THEN
          RAISE EXCEPTION 'the parser may not clear is_medical'
            USING ERRCODE = '42501';
        END IF;
      END IF;
      RETURN NEW;
    END
    $body$
  $fn$, current_setting('gmed.parser_role_name'));
END
$do$;
REVOKE ALL ON FUNCTION parser_documents_only_tighten() FROM PUBLIC;
DROP TRIGGER IF EXISTS parser_documents_only_tighten ON documents;
CREATE TRIGGER parser_documents_only_tighten
  BEFORE UPDATE OF access_category, is_medical ON documents
  FOR EACH ROW EXECUTE FUNCTION parser_documents_only_tighten();
