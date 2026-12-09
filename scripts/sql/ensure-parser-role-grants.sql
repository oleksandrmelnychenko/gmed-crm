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
GRANT SELECT (source_document_id, patient_id, order_id, invoice_scope) ON external_invoices TO :"parser_user";
