-- Additive read-path indexes for high-frequency listing, calendar, conflict,
-- and dashboard queries (all idempotent via IF NOT EXISTS).

CREATE INDEX IF NOT EXISTS idx_document_translations_translated_doc
    ON document_translations(translated_document_id, created_at DESC)
    WHERE translated_document_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_clinical_document_imports_applied_doc
    ON clinical_document_imports(document_id)
    WHERE status = 'applied' AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_tasks_appointment_active
    ON tasks(appointment_id)
    WHERE appointment_id IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_reminders_appointment_remind_at
    ON reminders(appointment_id, remind_at)
    WHERE appointment_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_appointments_active_date_span
    ON appointments((COALESCE(end_date, date)), date)
    WHERE status <> 'cancelled';

CREATE INDEX IF NOT EXISTS idx_appointments_active_interpreter_date
    ON appointments(interpreter_id, date)
    WHERE status <> 'cancelled' AND interpreter_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_appointments_active_doctor_date
    ON appointments(doctor_id, date)
    WHERE status <> 'cancelled' AND doctor_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_appointments_active_provider_date
    ON appointments(provider_id, date)
    WHERE status <> 'cancelled' AND provider_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_appointments_active_patient_date
    ON appointments(patient_id, date)
    WHERE status <> 'cancelled';

CREATE INDEX IF NOT EXISTS idx_appointments_upcoming_date_time
    ON appointments(date, time_start)
    WHERE status IN ('planned', 'confirmed');

CREATE INDEX IF NOT EXISTS idx_order_leistungen_provider_status
    ON order_leistungen(provider_id, status)
    WHERE provider_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_documents_appointment_created
    ON documents(appointment_id, created_at DESC)
    WHERE appointment_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_orders_created_id_desc
    ON orders(created_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_patient_feedback_forms_doctor
    ON patient_feedback_forms(doctor_id)
    WHERE doctor_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_patient_feedback_forms_patient_manager_scored
    ON patient_feedback_forms(patient_manager_id)
    WHERE patient_manager_id IS NOT NULL AND patient_manager_score IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_patient_feedback_forms_concierge_scored
    ON patient_feedback_forms(concierge_id)
    WHERE concierge_id IS NOT NULL AND concierge_score IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_appointment_communications_doctor
    ON appointment_communications(doctor_id)
    WHERE doctor_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_invoice_payment_tx_received_cash
    ON invoice_payment_transactions(received_on)
    WHERE payment_method <> 'credit_transfer';

CREATE INDEX IF NOT EXISTS idx_invoice_refund_tx_refunded_cash
    ON invoice_refund_transactions(refunded_on)
    WHERE payment_method <> 'credit_transfer';

CREATE INDEX IF NOT EXISTS idx_leads_converted_patient
    ON leads(converted_patient_id)
    WHERE converted_patient_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_leads_qual_status_updated_desc
    ON leads(qualification_status, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_patients_active_created_desc
    ON patients(created_at DESC)
    WHERE is_active = true;

CREATE INDEX IF NOT EXISTS idx_cases_created_desc
    ON cases(created_at DESC);
