-- Additive composite read-path indexes for Wave 14 hot-path queries
-- (document listing, order follow-up/timeline tasks, document share subqueries,
-- order status/release audit lookups, interpreter KPIs, and patient orders).
-- All indexes are idempotent via IF NOT EXISTS.

CREATE INDEX IF NOT EXISTS idx_documents_created_id_desc
    ON documents(created_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_tasks_order_active
    ON tasks(order_id)
    WHERE order_id IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_document_shares_doc_active_channel
    ON document_shares(document_id, channel)
    WHERE revoked_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_document_shares_doc_user_active
    ON document_shares(document_id, shared_with_user_id)
    WHERE revoked_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_audit_log_entity_action_created
    ON audit_log(entity_type, entity_id, action, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_interpreter_reports_interp_status_created
    ON interpreter_reports(interpreter_id, approval_status, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_orders_patient_created_desc
    ON orders(patient_id, created_at DESC);
