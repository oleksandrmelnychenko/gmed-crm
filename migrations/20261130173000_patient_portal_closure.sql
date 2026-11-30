-- Closed patient cabinet (owner decision 2026-11-30): CEO and patient
-- managers close the patient portal of one patient from the patient card.
-- While a row exists in `patient_portal_closures`, every portal login of the
-- patient (own login, parents) sees nothing of the patient after the lead —
-- documents, invoices, orders, visits, recommendations, the medical record,
-- the chat, notifications — except the items staff kept visible in the
-- closing dialog (`patient_portal_closure_exceptions`). Opening deletes the
-- row; its exceptions go with it. The history of every change lives in
-- `audit_log` (`patient_portal_closed` / `patient_portal_opened`, written in
-- the same transaction), so these two tables hold the current state only.
CREATE TABLE patient_portal_closures (
    patient_id UUID PRIMARY KEY REFERENCES patients(id) ON DELETE CASCADE,
    closed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    closed_by UUID REFERENCES users(id) ON DELETE SET NULL
);

-- An item the patient keeps seeing while the cabinet is closed. `item_ref`
-- is the id of the document, invoice, order, visit or recommendation, the
-- section key of the medical record (`clinical`), or the staff member of a
-- chat conversation (`chat`).
CREATE TABLE patient_portal_closure_exceptions (
    patient_id UUID NOT NULL
        REFERENCES patient_portal_closures(patient_id) ON DELETE CASCADE,
    item_kind TEXT NOT NULL CHECK (item_kind IN (
        'document', 'invoice', 'order', 'appointment', 'recommendation',
        'clinical', 'chat'
    )),
    item_ref TEXT NOT NULL CHECK (length(item_ref) BETWEEN 1 AND 64),
    PRIMARY KEY (patient_id, item_kind, item_ref)
);

-- The portal read paths add this to their own visibility rules (never in
-- place of them): an open cabinet shows everything as before, a closed one
-- only the kept items.
CREATE FUNCTION portal_item_visible(p_patient_id UUID, p_kind TEXT, p_ref TEXT)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
AS $$
    SELECT NOT EXISTS (
               SELECT 1 FROM patient_portal_closures c
               WHERE c.patient_id = p_patient_id
           )
        OR EXISTS (
               SELECT 1 FROM patient_portal_closure_exceptions e
               WHERE e.patient_id = p_patient_id
                 AND e.item_kind = p_kind
                 AND e.item_ref = p_ref
           )
$$;
