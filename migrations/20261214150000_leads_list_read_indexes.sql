-- Additive read-path partial indexes for GET /api/v1/leads working list,
-- active portal uploads, and DEV demo onboarding signature precheck.

CREATE INDEX IF NOT EXISTS idx_leads_working_list_created_desc
    ON leads(created_at DESC)
    WHERE converted_patient_id IS NULL
      AND qualification_status NOT IN ('archived', 'deleted');

CREATE INDEX IF NOT EXISTS idx_lead_portal_uploads_active_lead_kind
    ON lead_portal_uploads(lead_id, kind)
    WHERE withdrawn_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_document_signature_requests_completed_test
    ON document_signature_requests(source_document_id)
    WHERE test_mode AND status = 'completed';
