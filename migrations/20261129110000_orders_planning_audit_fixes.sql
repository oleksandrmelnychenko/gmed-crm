-- Orders, planning, interpreters and billing audit fixes (2026-11-29):
-- 1. P0-2: Track partial and multi-report consumption of already-invoiced
--    interpreter-hours lines so reports never under-bill (re-subtracting the
--    same invoiced hours) or double-bill (locking a multi-hour invoiced pool
--    1:1 to a single smaller report).
-- 2. P0-3: Include tax_profile_id in order_client_terms,
--    repeat_order_document_context and invalidate_repeat_service_signatures so
--    switching between two 0 % tax profiles (e.g. termin_fee_0 -> vat_exempt_0)
--    marks terms/documents changed and allows quote & document regeneration
--    instead of deadlocking invoicing (409 estimate_terms_outdated / no_changes).
-- 3. P1-28: Clear source_medical_appointment_id when cancelling an undelivered
--    ahead-invoiced visit line (status = 'invoiced', delivered_at IS NULL) so
--    the appointment can be re-added/billed later.

CREATE TABLE IF NOT EXISTS interpreter_report_invoiced_line_consumptions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    report_id UUID NOT NULL REFERENCES interpreter_reports(id) ON DELETE CASCADE,
    order_leistung_id UUID NOT NULL REFERENCES order_leistungen(id) ON DELETE CASCADE,
    consumed_hours NUMERIC(10, 2) NOT NULL CHECK (consumed_hours > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (report_id, order_leistung_id)
);

CREATE INDEX IF NOT EXISTS idx_ir_invoiced_consumptions_leistung
    ON interpreter_report_invoiced_line_consumptions (order_leistung_id);

CREATE INDEX IF NOT EXISTS idx_ir_invoiced_consumptions_report
    ON interpreter_report_invoiced_line_consumptions (report_id);

COMMENT ON TABLE interpreter_report_invoiced_line_consumptions IS
    'Hours of an already-invoiced interpreter order_leistungen line absorbed by approved interpreter reports; prevents repeated subtraction and 1:1 over-locking.';

-- Include tax_profile_id in signed client terms when present on a line, so
-- changing between two 0 % profiles (different VAT exemption reasons) triggers
-- re-signing and document/quote regeneration.
CREATE OR REPLACE FUNCTION order_client_terms(target UUID)
RETURNS JSONB
LANGUAGE sql
STABLE
AS $$
    SELECT jsonb_build_object(
        'date_from', o.date_from,
        'date_to', o.date_to,
        'currency', UPPER(o.currency),
        'total_gross', COALESCE(order_service_total_gross(o.id), o.total_estimated),
        'prepayment_required', o.prepayment_required,
        'prepayment_amount', o.prepayment_amount,
        'prepayment_due_at', o.prepayment_due_at,
        'lines', COALESCE((
            SELECT jsonb_agg(
                jsonb_build_object(
                    'id', line.id,
                    'description', line.description,
                    'quantity', line.quantity,
                    'unit_price', line.unit_price_snapshot,
                    'vat_rate', line.vat_rate_snapshot,
                    'is_cost_passthrough', line.is_cost_passthrough
                ) || CASE
                    WHEN line.discount_percent > 0
                        THEN jsonb_build_object('discount_percent', line.discount_percent)
                    ELSE '{}'::jsonb
                END || CASE
                    WHEN line.tax_profile_id IS NOT NULL
                        THEN jsonb_build_object('tax_profile_id', line.tax_profile_id)
                    ELSE '{}'::jsonb
                END
                ORDER BY line.created_at, line.id
            )
            FROM order_leistungen line
            WHERE line.order_id = o.id
              AND line.status <> 'cancelled'
        ), '[]'::jsonb)
    ) || CASE
        WHEN o.intake_state = 'draft' AND EXISTS (
            SELECT 1 FROM leads l
            WHERE l.id = o.source_lead_id AND l.repeat_patient_id IS NOT NULL
        ) THEN jsonb_build_object(
            'needs_description', o.needs_description,
            'contract_id', o.contract_id
        )
        ELSE '{}'::jsonb
    END
    FROM orders o
    WHERE o.id = target
$$;

COMMENT ON FUNCTION order_client_terms(UUID) IS
    'What the client signs in an order: not cancelled services (with their discount and tax profile), programme period, prepayment and gross total; on a repeat draft also the purpose and the contract its documents print.';

CREATE OR REPLACE FUNCTION repeat_order_document_context(target UUID) RETURNS JSONB AS $$
    SELECT jsonb_build_object('kind','repeat-order-v2','order_id',o.id,
        'date_from',o.date_from,'date_to',o.date_to,'contract_id',o.contract_id,
        'needs_description',o.needs_description,'currency',o.currency,
        'total_estimated',o.total_estimated,'prepayment_required',o.prepayment_required,
        'prepayment_amount',o.prepayment_amount,'prepayment_due_at',o.prepayment_due_at,
        'specialties',l.requested_specialties,
        'specialty_names',COALESCE((
            SELECT jsonb_agg(COALESCE(s.name_de, selected.value) ORDER BY selected.ordinality)
            FROM jsonb_array_elements_text(COALESCE(l.requested_specialties, '[]'::jsonb))
                WITH ORDINALITY AS selected(value, ordinality)
            LEFT JOIN medical_specializations s
                ON s.code = selected.value AND s.deleted_at IS NULL
        ), '[]'::jsonb),
        'contract_effective_date',l.wizard_state->'contract_effective_date',
        'cost_threshold',l.wizard_state->'cost_threshold',
        'patient',jsonb_build_object('id',p.id,'first_name',p.first_name,'last_name',p.last_name,
            'birth_date',p.birth_date,'address_street',p.address_street,'address_city',p.address_city,
            'address_zip',p.address_zip,'address_country',p.address_country,
            'insurance_provider',p.insurance_provider,'insurance_number',p.insurance_number),
        'lead',jsonb_build_object('first_name',l.first_name,'last_name',l.last_name,'date_of_birth',l.date_of_birth,
            'street_address',l.street_address,'city',l.city,'zip_code',l.zip_code,'country',l.country,
            'insurance_provider',l.insurance_provider,'insurance_number',l.insurance_number),
        'services',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',s.id,'description',s.description,
            'quantity',s.quantity::text,'unit_price',s.unit_price_snapshot::text,'vat_rate',s.vat_rate_snapshot::text,
            'agency_service_id',s.agency_service_id,'unit_label',s.agency_service_unit_label_snapshot,
            'note',s.agency_service_description_snapshot,'description_items',s.agency_service_description_items_snapshot)
            || CASE WHEN s.is_cost_passthrough THEN jsonb_build_object('is_cost_passthrough',true) ELSE '{}'::jsonb END
            || CASE WHEN s.discount_percent > 0 THEN jsonb_build_object('discount_percent',s.discount_percent::text) ELSE '{}'::jsonb END
            || CASE WHEN s.tax_profile_id IS NOT NULL THEN jsonb_build_object('tax_profile_id',s.tax_profile_id) ELSE '{}'::jsonb END
            ORDER BY s.id) FROM order_leistungen s WHERE s.order_id=o.id AND s.status <> 'cancelled'),'[]'::jsonb))
    FROM orders o JOIN leads l ON l.id=o.source_lead_id
    JOIN patients p ON p.id=COALESCE(l.repeat_patient_id,l.prospect_patient_id)
    WHERE o.id=target AND p.lifecycle_status IN ('active','inactive')
$$ LANGUAGE sql STABLE;

CREATE OR REPLACE FUNCTION invalidate_repeat_service_signatures() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND
        ROW(NEW.description,NEW.quantity,NEW.unit_price_snapshot,NEW.vat_rate_snapshot,NEW.currency,
            NEW.agency_service_description_snapshot,NEW.agency_service_description_items_snapshot,NEW.agency_service_unit_label_snapshot,
            NEW.discount_percent,NEW.tax_profile_id)
        IS NOT DISTINCT FROM
        ROW(OLD.description,OLD.quantity,OLD.unit_price_snapshot,OLD.vat_rate_snapshot,OLD.currency,
            OLD.agency_service_description_snapshot,OLD.agency_service_description_items_snapshot,OLD.agency_service_unit_label_snapshot,
            OLD.discount_percent,OLD.tax_profile_id)
    THEN RETURN NEW; END IF;
    UPDATE orders o SET signed_patient=false,signed_agency=false,signed_at=NULL,
        signed_patient_at=NULL,signed_agency_at=NULL
    WHERE o.id=COALESCE(NEW.order_id,OLD.order_id) AND o.intake_state='draft'
      AND EXISTS(SELECT 1 FROM leads l WHERE l.id=o.source_lead_id AND l.repeat_patient_id IS NOT NULL);
    RETURN COALESCE(NEW,OLD);
END;
$$ LANGUAGE plpgsql;

-- P1-28: An undelivered ahead-invoiced visit line (status = 'invoiced',
-- delivered_at IS NULL) that gets cancelled (with credit note) also releases
-- its source_medical_appointment_id so the visit can be added/billed again.
-- Delivered lines (delivered_at IS NOT NULL) keep their link so a completed
-- visit is never billed twice.
CREATE OR REPLACE FUNCTION release_cancelled_order_line_appointment()
RETURNS TRIGGER AS $$
BEGIN
    IF NEW.status = 'cancelled' AND OLD.status IN ('planned', 'invoiced') AND OLD.delivered_at IS NULL THEN
        NEW.source_medical_appointment_id := NULL;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

UPDATE order_leistungen
SET source_medical_appointment_id = NULL
WHERE status = 'cancelled'
  AND delivered_at IS NULL
  AND source_medical_appointment_id IS NOT NULL;
