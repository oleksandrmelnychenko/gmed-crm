-- PROD repair 2026-12-10 (owner): order A-20261207-0020 was signed by the
-- client (952,00 €). An approved interpreter report had billed a wrong line
-- «Dolmetscherbetreuung 3,5 × 95 €» (2b80c68f…); staff cancelled that line in
-- the order workspace and, asked by the 409 dialog, confirmed the reset: the
-- order lost the client's and GMED's signatures and its Einzelauftrag and
-- Kostenvoranschlag showed «Veraltet». The storno of a billing actual is a
-- billing correction, not a change of the signed terms (fixed in
-- `routes/orders/client_terms.rs` the same day), so the signatures and the
-- documents are restored.
--
-- Idempotent and scoped to that one order. It acts only when all of this
-- holds, otherwise it changes nothing:
--   * the order's latest `reset_order_client_signature` came from
--     `order_service_cancellation` on 2026-12-10 (Europe/Berlin) and nothing
--     restored it yet;
--   * that reset changed nothing but the line 2b80c68f… (the interpreter report
--     line, cancelled now): the terms before it without that line equal the
--     terms after it — period, prepayment, purpose and contract included;
--   * the order is still unsigned, still has the version the client signed
--     (`client_signed_terms`), and its terms did not change after the reset
--     (`client_terms_changed_at` is the reset's own time).
-- Restored: signed_patient / signed_agency; signed_patient_at from the signed
-- version (`client_signed_terms.signed_at`, the client's signature time),
-- signed_agency_at from the last document signature audit that confirmed
-- GMED's signature before the reset (else the client's time), signed_at the
-- later of both; `client_terms_changed_at` goes back to the generation time
-- of the oldest current order document (Einzelauftrag, Kostenvoranschlag), so
-- these documents are current again and older versions stay outdated (NULL
-- without such a document). Audited as `restore_order_client_signature`.

DO $$
DECLARE
    target CONSTANT UUID := '2a38455a-e0ce-42e2-9c69-4ca9ec64a0f1';
    line_prefix CONSTANT TEXT := '2b80c68f';
    reset_row audit_log%ROWTYPE;
    order_row orders%ROWTYPE;
    cancelled_line UUID;
    before_terms JSONB;
    after_terms JSONB;
    patient_time TIMESTAMPTZ;
    agency_time TIMESTAMPTZ;
    documents_time TIMESTAMPTZ;
BEGIN
    SELECT * INTO reset_row
    FROM audit_log
    WHERE action = 'reset_order_client_signature'
      AND entity_type = 'order'
      AND entity_id = target
    ORDER BY created_at DESC, id DESC
    LIMIT 1;
    IF NOT FOUND
        OR reset_row.context ->> 'source' IS DISTINCT FROM 'order_service_cancellation'
        OR (reset_row.created_at AT TIME ZONE 'Europe/Berlin')::date <> DATE '2026-12-10'
    THEN
        RAISE NOTICE 'signature repair: no reset of order % by a cancellation on 2026-12-10, skipped', target;
        RETURN;
    END IF;
    IF EXISTS (
        SELECT 1 FROM audit_log
        WHERE action = 'restore_order_client_signature'
          AND entity_type = 'order'
          AND entity_id = target
          AND created_at >= reset_row.created_at
    ) THEN
        RAISE NOTICE 'signature repair: order % already restored', target;
        RETURN;
    END IF;

    SELECT * INTO order_row FROM orders WHERE id = target FOR UPDATE;
    IF NOT FOUND
        OR order_row.signed_patient
        OR order_row.signed_agency
        OR order_row.client_signed_terms IS NULL
        OR order_row.client_terms_changed_at IS NULL
        OR order_row.client_terms_changed_at NOT BETWEEN reset_row.created_at - interval '5 minutes'
                                                    AND reset_row.created_at + interval '5 minutes'
    THEN
        RAISE NOTICE 'signature repair: order % signed again or changed after the reset, skipped', target;
        RETURN;
    END IF;

    -- The cancelled line of this order (its report link may have been
    -- detached since, e.g. by a report reversal).
    SELECT line.id INTO cancelled_line
    FROM order_leistungen line
    WHERE line.order_id = target
      AND line.id::text LIKE line_prefix || '%'
      AND line.status = 'cancelled';
    IF NOT FOUND THEN
        RAISE NOTICE 'signature repair: line % not cancelled on order %, skipped', line_prefix, target;
        RETURN;
    END IF;

    -- The reset changed nothing but that line.
    before_terms := reset_row.context -> 'previous_terms';
    after_terms := reset_row.context -> 'new_terms';
    IF before_terms IS NULL OR after_terms IS NULL
        OR NOT EXISTS (
            SELECT 1 FROM jsonb_array_elements(COALESCE(before_terms -> 'lines', '[]'::jsonb)) item
            WHERE item ->> 'id' = cancelled_line::text
        )
        OR COALESCE((
               SELECT jsonb_agg(item.value ORDER BY item.position)
               FROM jsonb_array_elements(COALESCE(before_terms -> 'lines', '[]'::jsonb))
                    WITH ORDINALITY AS item(value, position)
               WHERE item.value ->> 'id' IS DISTINCT FROM cancelled_line::text
           ), '[]'::jsonb) IS DISTINCT FROM COALESCE(after_terms -> 'lines', '[]'::jsonb)
        OR EXISTS (
            SELECT 1
            FROM unnest(ARRAY[
                     'date_from', 'date_to', 'currency', 'prepayment_required',
                     'prepayment_amount', 'prepayment_due_at', 'needs_description',
                     'contract_id'
                 ]) AS term(key)
            WHERE before_terms -> term.key IS DISTINCT FROM after_terms -> term.key
        )
    THEN
        RAISE NOTICE 'signature repair: the reset of order % changed more than line %, skipped', target, cancelled_line;
        RETURN;
    END IF;

    patient_time := COALESCE(
        (order_row.client_signed_terms ->> 'signed_at')::timestamptz,
        (reset_row.context -> 'signed_terms' ->> 'signed_at')::timestamptz);
    IF patient_time IS NULL OR patient_time > reset_row.created_at THEN
        RAISE NOTICE 'signature repair: no client signature time on order %, skipped', target;
        RETURN;
    END IF;
    SELECT MAX(signature.created_at) INTO agency_time
    FROM audit_log signature
    WHERE signature.entity_type = 'document'
      AND signature.action IN ('document_paper_signature_recorded',
                               'document_signature_effects_applied')
      AND signature.context ->> 'order_id' = target::text
      AND (signature.context ->> 'order_signed_agency') = 'true'
      AND signature.created_at < reset_row.created_at;
    agency_time := COALESCE(agency_time, patient_time);

    -- The oldest of the latest Einzelauftrag and Kostenvoranschlag made before
    -- the reset (a signed scan or QES result counts by its source's age, as in
    -- `document_terms_current`).
    SELECT MIN(latest.generated_at) INTO documents_time
    FROM (
        SELECT MAX(COALESCE(original.created_at, d.created_at)) AS generated_at
        FROM documents d
        LEFT JOIN documents original
          ON original.id = d.replaces_document_id
         AND d.ursprung IN ('paper_signature', 'electronic_signature')
        WHERE d.order_id = target
          AND d.generated_template_id IN ('single_order', 'order_cost_estimate')
          AND d.status <> 'archived'
          AND COALESCE(original.created_at, d.created_at) < reset_row.created_at
        GROUP BY d.generated_template_id
    ) latest;

    UPDATE orders
    SET signed_patient = true,
        signed_agency = true,
        signed_patient_at = patient_time,
        signed_agency_at = agency_time,
        signed_at = GREATEST(patient_time, agency_time),
        client_terms_changed_at = documents_time,
        updated_at = now()
    WHERE id = target;

    INSERT INTO audit_log (user_id, action, entity_type, entity_id, context)
    VALUES (
        NULL,
        'restore_order_client_signature',
        'order',
        target,
        jsonb_build_object(
            'reason', 'The storno of an interpreter report line (a billing actual) reset the signature; it is a billing correction, not a change of the signed terms',
            'reset_audit_id', reset_row.id,
            'cancelled_leistung_id', cancelled_line,
            'signed_patient_at', patient_time,
            'signed_agency_at', agency_time,
            'previous_client_terms_changed_at', order_row.client_terms_changed_at,
            'client_terms_changed_at', documents_time,
            'repair', '20261210210000_restore_signature_after_report_line_storno'
        )
    );
END
$$;
