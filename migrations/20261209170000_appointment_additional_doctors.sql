-- Multi-doctor appointments (e.g., two professors operating simultaneously):
-- `appointments.doctor_id` stays the primary doctor; additional participating
-- doctors live in `appointment_doctor_participants` (and in
-- `order_visit_draft_doctors` for lead-order planning drafts).

ALTER TABLE appointment_doctor_participants
    ADD COLUMN IF NOT EXISTS sort_order INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_appointment_doctor_participants_doctor
    ON appointment_doctor_participants(doctor_id, appointment_id);

CREATE TABLE IF NOT EXISTS order_visit_draft_doctors (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    draft_id UUID NOT NULL REFERENCES order_visit_drafts(id) ON DELETE CASCADE,
    provider_id UUID NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    doctor_id UUID NOT NULL REFERENCES provider_doctors(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_order_visit_draft_doctors_unique
    ON order_visit_draft_doctors(draft_id, doctor_id);

CREATE INDEX IF NOT EXISTS idx_order_visit_draft_doctors_doctor
    ON order_visit_draft_doctors(doctor_id, draft_id);
