-- =============================================================================
-- GMED final pass E: read-only data-consistency checks (2026-11-13)
-- =============================================================================
-- Schema: main acd38594 (migrations up to 20261113130002).
--
-- READ ONLY. Every statement is a SELECT; no DDL, no writes, no custom
-- functions (only built-in, side-effect-free ones). The session is switched to
-- read-only first, so even a mistake cannot write.
--
-- Run:   psql "<connection>" -X -P pager=off -f final-E-checks.sql
-- Each check prints ONE row:
--   check_id | n (rows found; expected 0) | sample_ids (at most 20 ids)
-- Sample ids are record ids only (uuid) - never names, addresses or numbers
-- that identify a person. The id type is named in the comment of the check.
--
-- Severity in the comments:
--   [BUG]  must be 0; a row is wrong data (a code path wrote it or failed to).
--   [WARN] should be 0; may be legacy data from before a later rule/fix, or a
--          case staff still have to finish by hand.
--   [INFO] count for the owner; not an error by itself.
-- "Today" is the Europe/Berlin calendar day, as in the server (app_time).
-- =============================================================================

\set ON_ERROR_STOP off
SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY;
SET default_transaction_read_only = on;
SET statement_timeout = '120s';
SET lock_timeout = '5s';
\pset footer off

-- -----------------------------------------------------------------------------
-- A. Patient relations (parents, payers, contracting parties)
-- -----------------------------------------------------------------------------

-- A01 [BUG] The same person twice in a patient's relations (repeat-request
-- bug fixed in fix-51: converting a minor's repeat request inserted both
-- parents again). Same patient, same normalized name, parent/mother/father
-- collapsed to one kind. n = duplicate groups. Ids: patient id (patients.id).
SELECT 'A01_duplicate_relation_same_person' AS check_id, count(*) AS n,
       (array_agg(DISTINCT patient_id))[1:20] AS sample_ids
FROM (
    SELECT r.patient_id
    FROM patient_relations r
    GROUP BY r.patient_id,
             lower(regexp_replace(btrim(r.related_name), '\s+', ' ', 'g')),
             CASE WHEN r.relation_type IN ('parent', 'mother', 'father') THEN 'parent'
                  ELSE r.relation_type END
    HAVING count(*) > 1
) x;

-- A02 [BUG] Exact signature of the fix-51 bug: a relation whose
-- source_contact_id is the id of ANOTHER relation of the same patient (the
-- repeat prefill used the relation id as entry id and conversion inserted a
-- new row). Ids: patient_relations.id of the duplicate row.
SELECT 'A02_relation_copied_from_other_relation' AS check_id, count(*) AS n,
       (array_agg(r.id ORDER BY r.id))[1:20] AS sample_ids
FROM patient_relations r
WHERE r.source_contact_id IS NOT NULL
  AND EXISTS (SELECT 1 FROM patient_relations o
              WHERE o.patient_id = r.patient_id
                AND o.id = r.source_contact_id
                AND o.id <> r.id);

-- A03 [BUG] The same linked patient record twice among one patient's
-- relations. Ids: patient id.
SELECT 'A03_duplicate_relation_same_linked_record' AS check_id, count(*) AS n,
       (array_agg(patient_id ORDER BY patient_id))[1:20] AS sample_ids
FROM (
    SELECT patient_id FROM patient_relations
    WHERE related_patient_id IS NOT NULL
    GROUP BY patient_id, related_patient_id
    HAVING count(*) > 1
) x;

-- A04 [BUG] An invoice or order names as payer a relation of ANOTHER
-- patient. Ids: invoices.id / orders.id.
SELECT 'A04_payer_relation_of_other_patient' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM (
    SELECT i.id FROM invoices i JOIN patient_relations r ON r.id = i.payer_patient_relation_id
    WHERE r.patient_id <> i.patient_id
    UNION ALL
    SELECT o.id FROM orders o JOIN patient_relations r ON r.id = o.payer_patient_relation_id
    WHERE r.patient_id <> o.patient_id
) x;

-- A05 [BUG] contracting_relation_ids (uuid[] without a foreign key) names a
-- relation that does not exist or belongs to another patient - on the
-- patient card, an order or a framework contract. Ids: patients.id /
-- orders.id / framework_contracts.id.
SELECT 'A05_contracting_relation_dangling' AS check_id, count(*) AS n,
       (array_agg(DISTINCT id))[1:20] AS sample_ids
FROM (
    SELECT p.id FROM patients p CROSS JOIN LATERAL unnest(p.contracting_relation_ids) rid
    LEFT JOIN patient_relations r ON r.id = rid
    WHERE r.id IS NULL OR r.patient_id <> p.id
    UNION ALL
    SELECT o.id FROM orders o CROSS JOIN LATERAL unnest(o.contracting_relation_ids) rid
    LEFT JOIN patient_relations r ON r.id = rid
    WHERE r.id IS NULL OR r.patient_id <> o.patient_id
    UNION ALL
    SELECT f.id FROM framework_contracts f CROSS JOIN LATERAL unnest(f.contracting_relation_ids) rid
    LEFT JOIN patient_relations r ON r.id = rid
    WHERE r.id IS NULL OR r.patient_id <> f.patient_id
) x;

-- A06 [WARN] A minor converted with parents but without any emergency
-- contact (owner decision 2026-11-13 no. 5, fix-53: the first contracting
-- parent becomes the emergency contact at conversion). Conversions before
-- fix-53 are expected here; staff should mark one. Ids: patient id.
SELECT 'A06_minor_without_emergency_contact' AS check_id, count(*) AS n,
       (array_agg(p.id ORDER BY p.id))[1:20] AS sample_ids
FROM patients p
WHERE p.birth_date > ((now() AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years')::date
  AND p.lifecycle_status <> 'deleted'
  AND EXISTS (SELECT 1 FROM patient_relations r WHERE r.patient_id = p.id
              AND r.relation_type IN ('parent', 'mother', 'father', 'guardian'))
  AND NOT EXISTS (SELECT 1 FROM patient_relations r WHERE r.patient_id = p.id AND r.is_emergency_contact)
  AND NULLIF(btrim(p.emergency_contact_name), '') IS NULL;

-- -----------------------------------------------------------------------------
-- B. Portal logins of minors and parents' access after the 18th birthday
-- -----------------------------------------------------------------------------

-- B01 [BUG] A minor patient has an active OWN portal login: an active
-- assignment that is not a parent's ('lead_guardian') to an active
-- patient-role user who holds no guardian access anywhere ("a minor gets no
-- own login", patient_portal_access.rs). Ids: patient_assignments.id.
SELECT 'B01_minor_with_own_active_login' AS check_id, count(*) AS n,
       (array_agg(pa.id ORDER BY pa.id))[1:20] AS sample_ids
FROM patient_assignments pa
JOIN patients p ON p.id = pa.patient_id
JOIN users u ON u.id = pa.user_id
WHERE pa.revoked_at IS NULL
  AND pa.source <> 'lead_guardian'
  AND u.role = 'patient' AND u.is_active
  AND p.birth_date > ((now() AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years')::date
  AND NOT EXISTS (SELECT 1 FROM lead_portal_access a WHERE a.user_id = u.id AND a.kind = 'guardian');

-- B02 [BUG] Parents still reach an ADULT patient's record: an active
-- 'lead_guardian' assignment of a patient who turned 18 more than one day ago
-- (the daily coming-of-age job revokes it on the birthday). Ids:
-- patient_assignments.id.
SELECT 'B02_parent_assignment_after_18' AS check_id, count(*) AS n,
       (array_agg(pa.id ORDER BY pa.id))[1:20] AS sample_ids
FROM patient_assignments pa
JOIN patients p ON p.id = pa.patient_id
WHERE pa.source = 'lead_guardian' AND pa.revoked_at IS NULL
  AND p.birth_date < ((now() AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years' - INTERVAL '1 day')::date;

-- B03 [BUG] Parents' guardian access to a request (lead cabinet) still active
-- although the person turned 18 more than one day ago - by the request's own
-- date of birth or by the converted patient's. Ids: lead_portal_access.id.
SELECT 'B03_guardian_lead_access_after_18' AS check_id, count(*) AS n,
       (array_agg(a.id ORDER BY a.id))[1:20] AS sample_ids
FROM lead_portal_access a
JOIN leads l ON l.id = a.lead_id
LEFT JOIN patients p ON p.id = l.converted_patient_id
WHERE a.kind = 'guardian' AND a.revoked_at IS NULL
  AND l.qualification_status NOT IN ('deleted')
  AND COALESCE(p.birth_date, l.date_of_birth)
      < ((now() AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years' - INTERVAL '1 day')::date;

-- B04 [WARN] Active parent ('lead_guardian') assignment to a patient record
-- whose user is not a patient-role login (staff account got a parent link)
-- or is switched off. Ids: patient_assignments.id.
SELECT 'B04_guardian_assignment_bad_login' AS check_id, count(*) AS n,
       (array_agg(pa.id ORDER BY pa.id))[1:20] AS sample_ids
FROM patient_assignments pa JOIN users u ON u.id = pa.user_id
WHERE pa.source = 'lead_guardian' AND pa.revoked_at IS NULL
  AND (u.role <> 'patient' OR NOT u.is_active);

-- B05 [BUG] A patient-role login with an active assignment to more than one
-- patient through a non-parent link ('manual'): a patient's own login must
-- reach exactly its own record. Ids: users.id.
SELECT 'B05_own_login_on_several_patients' AS check_id, count(*) AS n,
       (array_agg(user_id ORDER BY user_id))[1:20] AS sample_ids
FROM (
    SELECT pa.user_id FROM patient_assignments pa JOIN users u ON u.id = pa.user_id
    WHERE u.role = 'patient' AND pa.revoked_at IS NULL AND pa.source = 'manual'
    GROUP BY pa.user_id HAVING count(*) > 1
) x;

-- -----------------------------------------------------------------------------
-- C. Leads and conversion
-- -----------------------------------------------------------------------------

-- C01 [BUG] Conversion state contradicts itself: status 'converted' without a
-- patient, or a patient link on a lead that is not 'converted' (a converted
-- lead is frozen, lead_converted 409). Ids: leads.id.
SELECT 'C01_lead_conversion_state_mismatch' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM leads
WHERE (qualification_status = 'converted' AND converted_patient_id IS NULL)
   OR (qualification_status <> 'converted' AND converted_patient_id IS NOT NULL);

-- C02 [BUG] More than one FIRST request (not a repeat request) converted into
-- the same patient - a lead converted twice / two first requests merged.
-- Ids: patient id.
SELECT 'C02_patient_with_two_first_requests' AS check_id, count(*) AS n,
       (array_agg(converted_patient_id ORDER BY converted_patient_id))[1:20] AS sample_ids
FROM (
    SELECT converted_patient_id FROM leads
    WHERE converted_patient_id IS NOT NULL AND repeat_patient_id IS NULL
    GROUP BY converted_patient_id HAVING count(*) > 1
) x;

-- C03 [BUG] patients.source_lead_id names a lead that converted into (or was
-- opened for) another patient. Ids: patients.id.
SELECT 'C03_patient_source_lead_points_elsewhere' AS check_id, count(*) AS n,
       (array_agg(p.id ORDER BY p.id))[1:20] AS sample_ids
FROM patients p JOIN leads l ON l.id = p.source_lead_id
WHERE l.converted_patient_id IS DISTINCT FROM p.id
  AND l.prospect_patient_id IS DISTINCT FROM p.id
  AND l.repeat_patient_id IS DISTINCT FROM p.id;

-- C04 [WARN] A patient a first request converted into, but whose
-- source_lead_id is empty or names another lead (patient without its lead
-- link). Ids: patients.id.
SELECT 'C04_converted_patient_without_lead_link' AS check_id, count(*) AS n,
       (array_agg(DISTINCT p.id))[1:20] AS sample_ids
FROM leads l JOIN patients p ON p.id = l.converted_patient_id
WHERE l.repeat_patient_id IS NULL
  AND p.source_lead_id IS DISTINCT FROM l.id;

-- C05 [BUG] A converted request whose prospect record (patient opened at lead
-- creation) is not the record it converted into: one person, two patient
-- records. Ids: leads.id.
SELECT 'C05_prospect_differs_from_converted' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM leads
WHERE converted_patient_id IS NOT NULL AND prospect_patient_id IS NOT NULL
  AND prospect_patient_id <> converted_patient_id;

-- C06 [BUG] A repeat request converted into a different patient than the one
-- it was opened for. Ids: leads.id.
SELECT 'C06_repeat_converted_into_other_patient' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM leads
WHERE repeat_patient_id IS NOT NULL AND converted_patient_id IS NOT NULL
  AND repeat_patient_id <> converted_patient_id;

-- C07 [BUG] Audit gap: a converted request without its 'convert_lead' audit
-- row (conversion is audited in its transaction). Ids: leads.id.
SELECT 'C07_converted_lead_without_audit' AS check_id, count(*) AS n,
       (array_agg(l.id ORDER BY l.id))[1:20] AS sample_ids
FROM leads l
WHERE l.converted_patient_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM audit_log a
                  WHERE a.action = 'convert_lead' AND a.entity_type = 'lead' AND a.entity_id = l.id);

-- C08 [WARN] Identity data of a parent/representative on a request with
-- neither a staff author nor a client time (fix-51: staff saves in the
-- client's form were stored without attribution). Ids: lead_representatives
-- contact_id.
SELECT 'C08_representative_id_data_unattributed' AS check_id, count(*) AS n,
       (array_agg(contact_id ORDER BY contact_id))[1:20] AS sample_ids
FROM lead_representatives
WHERE NULLIF(btrim(id_document_number), '') IS NOT NULL
  AND id_data_entered_by IS NULL AND id_data_client_at IS NULL;

-- C09 [BUG] fix-52: 'informed via link' must carry a time and no staff
-- author. Ids: lead_payer_declarations.lead_id.
SELECT 'C09_payer_informed_via_inconsistent' AS check_id, count(*) AS n,
       (array_agg(lead_id ORDER BY lead_id))[1:20] AS sample_ids
FROM lead_payer_declarations
WHERE payer_informed_via IS NOT NULL
  AND (payer_informed_at IS NULL OR payer_informed_by IS NOT NULL);

-- C10 [BUG] Consent of a request recorded on another patient than the one
-- the request converted into (or was opened for). Ids: consent_records.id.
SELECT 'C10_consent_on_other_patient' AS check_id, count(*) AS n,
       (array_agg(c.id ORDER BY c.id))[1:20] AS sample_ids
FROM consent_records c JOIN leads l ON l.id = c.lead_id
WHERE c.patient_id IS NOT NULL
  AND c.patient_id IS DISTINCT FROM l.converted_patient_id
  AND c.patient_id IS DISTINCT FROM l.prospect_patient_id
  AND c.patient_id IS DISTINCT FROM l.repeat_patient_id;

-- C11 [BUG] Document of a request filed under a patient that is not the
-- request's patient (converted / prospect / repeat). Ids: documents.id.
SELECT 'C11_lead_document_on_other_patient' AS check_id, count(*) AS n,
       (array_agg(d.id ORDER BY d.id))[1:20] AS sample_ids
FROM documents d JOIN leads l ON l.id = d.lead_id
WHERE d.patient_id IS NOT NULL
  AND d.patient_id IS DISTINCT FROM l.converted_patient_id
  AND d.patient_id IS DISTINCT FROM l.prospect_patient_id
  AND d.patient_id IS DISTINCT FROM l.repeat_patient_id;

-- C12 [WARN] One person twice in a request's trusted contacts / parents
-- (same normalized name, parent kinds collapsed). Seen on a minor's repeat
-- request before fix d9176108 (prefill + save stored both parents twice);
-- converting such a request is what A01/A02 catch afterwards. Deleted
-- requests are skipped. Ids: leads.id.
SELECT 'C12_request_with_duplicate_contact' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM (SELECT DISTINCT id FROM (
    SELECT l.id
    FROM leads l
    CROSS JOIN LATERAL jsonb_array_elements(l.trusted_contacts) c
    WHERE l.qualification_status <> 'deleted'
      AND NULLIF(btrim(c ->> 'name'), '') IS NOT NULL
    GROUP BY l.id,
             lower(regexp_replace(btrim(c ->> 'name'), '\s+', ' ', 'g')),
             CASE WHEN c ->> 'relation' IN ('parent', 'mother', 'father') THEN 'parent'
                  ELSE COALESCE(c ->> 'relation', '') END
    HAVING count(*) > 1
) y) x;

-- -----------------------------------------------------------------------------
-- D. Concierge services, their tasks and their invoice lines (fix-44)
-- -----------------------------------------------------------------------------

-- D01 [BUG] Service 'billed' through invoice lines that are ALL on cancelled
-- invoices: the Storno should have moved it back to 'ready'. Ids:
-- concierge_services.id.
SELECT 'D01_billed_only_by_cancelled_invoice' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM concierge_services s
WHERE s.billing_status = 'billed'
  AND EXISTS (SELECT 1 FROM invoice_concierge_service_lines l WHERE l.concierge_service_id = s.id)
  AND NOT EXISTS (SELECT 1 FROM invoice_concierge_service_lines l JOIN invoices i ON i.id = l.invoice_id
                  WHERE l.concierge_service_id = s.id AND i.status <> 'cancelled');

-- D02 [INFO] Service 'billed'/'settled' without any invoice line link: marked
-- billed by hand (before F-C8 or "вручную отмечено как выставленное"); not
-- counted in revenue. Ids: concierge_services.id.
SELECT 'D02_billed_without_invoice_line' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM concierge_services s
WHERE s.billing_status IN ('billed', 'settled')
  AND NOT EXISTS (SELECT 1 FROM invoice_concierge_service_lines l WHERE l.concierge_service_id = s.id);

-- D03 [BUG] Service still 'draft'/'ready'/'waived' although a RELEASED,
-- non-cancelled invoice bills it (release should move ready -> billed).
-- Ids: concierge_services.id.
SELECT 'D03_released_invoice_service_not_billed' AS check_id, count(*) AS n,
       (array_agg(DISTINCT s.id))[1:20] AS sample_ids
FROM concierge_services s
JOIN invoice_concierge_service_lines l ON l.concierge_service_id = s.id
JOIN invoices i ON i.id = l.invoice_id
WHERE i.status NOT IN ('draft', 'cancelled')
  AND s.billing_status IN ('draft', 'ready', 'waived');

-- D04 [BUG] One service on more than one non-cancelled invoice (billed
-- twice). Ids: concierge_services.id.
SELECT 'D04_service_on_two_live_invoices' AS check_id, count(*) AS n,
       (array_agg(concierge_service_id ORDER BY concierge_service_id))[1:20] AS sample_ids
FROM (
    SELECT l.concierge_service_id
    FROM invoice_concierge_service_lines l JOIN invoices i ON i.id = l.invoice_id
    WHERE i.status <> 'cancelled'
    GROUP BY l.concierge_service_id HAVING count(*) > 1
) x;

-- D05 [BUG] Invoice line link to a service of another patient, another order
-- (the service's order is its own order_id, else its appointment's order, as
-- in invoices/concierge_lines.rs) or another currency. Ids:
-- invoice_concierge_service_lines.id.
SELECT 'D05_service_line_other_patient_order_currency' AS check_id, count(*) AS n,
       (array_agg(l.id ORDER BY l.id))[1:20] AS sample_ids
FROM invoice_concierge_service_lines l
JOIN invoices i ON i.id = l.invoice_id
JOIN concierge_services s ON s.id = l.concierge_service_id
LEFT JOIN appointments a ON a.id = s.appointment_id
WHERE s.patient_id <> i.patient_id
   OR (COALESCE(s.order_id, a.order_id) IS NOT NULL
       AND COALESCE(s.order_id, a.order_id) IS DISTINCT FROM i.order_id)
   OR upper(COALESCE(s.currency, i.currency)) <> upper(i.currency);

-- D06 [BUG] The link row and the invoice's JSON line disagree: the line index
-- does not exist, the line names another service, or its amounts differ.
-- Ids: invoice_concierge_service_lines.id.
SELECT 'D06_service_link_vs_invoice_line_mismatch' AS check_id, count(*) AS n,
       (array_agg(l.id ORDER BY l.id))[1:20] AS sample_ids
FROM invoice_concierge_service_lines l
JOIN invoices i ON i.id = l.invoice_id
LEFT JOIN LATERAL (SELECT i.line_items -> l.invoice_line_index AS li) j ON true
WHERE j.li IS NULL
   OR (j.li ->> 'source_concierge_service_id') IS DISTINCT FROM l.concierge_service_id::text
   OR abs(COALESCE(NULLIF(j.li ->> 'line_gross', '')::numeric, -1) - l.amount_gross) > 0.01
   OR abs(COALESCE(NULLIF(j.li ->> 'line_net', '')::numeric, -1) - l.amount_net) > 0.01;

-- D07 [BUG] An invoice JSON line names a concierge service but has no link
-- row (the service could be billed again). Ids: invoices.id.
SELECT 'D07_invoice_service_line_without_link' AS check_id, count(*) AS n,
       (array_agg(DISTINCT i.id))[1:20] AS sample_ids
FROM invoices i
CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(i.line_items) = 'array'
                                             THEN i.line_items ELSE '[]'::jsonb END)
     WITH ORDINALITY AS li(item, pos)
WHERE NULLIF(li.item ->> 'source_concierge_service_id', '') IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM invoice_concierge_service_lines l
                  WHERE l.invoice_id = i.id AND l.invoice_line_index = li.pos - 1);

-- D08 [BUG] Service status contradicts its canonical task (the task is the
-- single source of truth, migration 20260928212000): task completed ->
-- service completed, task cancelled -> service cancelled, otherwise the
-- service is neither. Ids: concierge_services.id.
SELECT 'D08_service_status_vs_task' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM concierge_services s
JOIN LATERAL (
    SELECT t.status FROM tasks t
    WHERE t.concierge_service_id = s.id AND t.deleted_at IS NULL
      AND t.task_scope IN ('general', 'concierge_operational')
    ORDER BY (t.task_scope = 'concierge_operational') DESC, t.created_at, t.id
    LIMIT 1
) t ON true
WHERE NOT CASE WHEN t.status = 'completed' THEN s.status = 'completed'
               WHEN t.status = 'cancelled' THEN s.status = 'cancelled'
               ELSE s.status NOT IN ('completed', 'cancelled') END;

-- D09 [BUG] Open task for a cancelled service (any live task of the service,
-- including sub-tasks, still open/in progress/on hold/review). Ids: tasks.id.
SELECT 'D09_open_task_of_cancelled_service' AS check_id, count(*) AS n,
       (array_agg(t.id ORDER BY t.id))[1:20] AS sample_ids
FROM tasks t JOIN concierge_services s ON s.id = t.concierge_service_id
WHERE s.status = 'cancelled' AND t.deleted_at IS NULL
  AND t.status IN ('open', 'in_progress', 'on_hold', 'review');

-- D10 [WARN] Active concierge service (planned..in_service) of a CANCELLED
-- order (its own order_id, else its appointment's order) that nobody was
-- asked to decide on (booking_decision_required_at empty). cancel_order
-- cancels order lines, upcoming visits (whose cancellation closes or flags
-- their services) and checklist items, but never touches a service linked
-- DIRECTLY to the order (orders.rs cancel_order_in_tx). Ids:
-- concierge_services.id.
SELECT 'D10_active_service_of_cancelled_order' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM concierge_services s
LEFT JOIN appointments a ON a.id = s.appointment_id
JOIN orders o ON o.id = COALESCE(s.order_id, a.order_id)
WHERE o.status = 'cancelled'
  AND s.status IN ('planned', 'booked', 'confirmed', 'in_service')
  AND s.booking_decision_required_at IS NULL;

-- D11 [BUG] Concierge service linked to an order or appointment of another
-- patient. Ids: concierge_services.id.
SELECT 'D11_service_order_or_visit_of_other_patient' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM concierge_services s
LEFT JOIN orders o ON o.id = s.order_id
LEFT JOIN appointments a ON a.id = s.appointment_id
WHERE (o.id IS NOT NULL AND o.patient_id <> s.patient_id)
   OR (a.id IS NOT NULL AND a.patient_id <> s.patient_id);

-- D12 [BUG] Concierge receipt (expense) booked on another patient's service,
-- order or task. Ids: concierge_expense_submissions.id.
SELECT 'D12_expense_of_other_patient' AS check_id, count(*) AS n,
       (array_agg(e.id ORDER BY e.id))[1:20] AS sample_ids
FROM concierge_expense_submissions e
LEFT JOIN concierge_services s ON s.id = e.concierge_service_id
LEFT JOIN orders o ON o.id = e.order_id
WHERE (s.id IS NOT NULL AND e.patient_id IS NOT NULL AND s.patient_id <> e.patient_id)
   OR (o.id IS NOT NULL AND e.patient_id IS NOT NULL AND o.patient_id <> e.patient_id);

-- D13 [BUG] Cancelled service still billed on a live released invoice
-- without the billing reversal (cancelling a billed service must go through
-- "reverse billing", which sets billing_status 'reversed' and credits the
-- line). Ids: concierge_services.id.
SELECT 'D13_cancelled_service_on_live_invoice' AS check_id, count(*) AS n,
       (array_agg(DISTINCT s.id))[1:20] AS sample_ids
FROM concierge_services s
JOIN invoice_concierge_service_lines l ON l.concierge_service_id = s.id
JOIN invoices i ON i.id = l.invoice_id
WHERE s.status = 'cancelled'
  AND i.status NOT IN ('draft', 'cancelled')
  AND s.billing_status <> 'reversed';

-- -----------------------------------------------------------------------------
-- E. Invoices, payments, credit notes
-- -----------------------------------------------------------------------------

-- E01 [BUG] Invoice header totals differ from the sum of its lines
-- (line_net / line_vat / line_gross; legacy lines with only "gross" compare
-- the gross). Tolerance 0.01 per line for rounding. Ids: invoices.id.
SELECT 'E01_invoice_totals_vs_lines' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM (
    SELECT i.id, i.total_net, i.total_vat, i.total_gross,
           count(*) AS lines,
           bool_and(li ? 'line_net') AS typed,
           sum(NULLIF(li ->> 'line_net', '')::numeric) AS net,
           sum(NULLIF(li ->> 'line_vat', '')::numeric) AS vat,
           sum(COALESCE(NULLIF(li ->> 'line_gross', ''), NULLIF(li ->> 'gross', ''),
                        NULLIF(li ->> 'total_gross', ''))::numeric) AS gross
    FROM invoices i
    CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(i.line_items) = 'array'
                                                 THEN i.line_items ELSE '[]'::jsonb END) li
    GROUP BY i.id
) x
WHERE abs(COALESCE(gross, 0) - total_gross) > 0.01 * lines
   OR (typed AND (abs(COALESCE(net, 0) - total_net) > 0.01 * lines
                  OR abs(COALESCE(vat, 0) - total_vat) > 0.01 * lines));

-- E02 [BUG] Header itself inconsistent: net + VAT <> gross. Ids: invoices.id.
SELECT 'E02_invoice_net_plus_vat_ne_gross' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM invoices
WHERE abs(total_net + total_vat - total_gross) > 0.01;

-- E03 [BUG] Stored paid_amount differs from the transactions:
-- max(payments - reversals - refunds, 0) as recompute_invoice_settlement_status
-- computes it. Ids: invoices.id.
SELECT 'E03_paid_amount_vs_transactions' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
LEFT JOIN LATERAL (
    SELECT COALESCE(sum(CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END), 0) AS cash
    FROM invoice_payment_transactions WHERE invoice_id = i.id
) p ON true
LEFT JOIN LATERAL (
    SELECT COALESCE(sum(amount_gross), 0) AS refunded
    FROM invoice_refund_transactions WHERE invoice_id = i.id AND transaction_type = 'refund'
) r ON true
WHERE (EXISTS (SELECT 1 FROM invoice_payment_transactions WHERE invoice_id = i.id)
       OR EXISTS (SELECT 1 FROM invoice_refund_transactions WHERE invoice_id = i.id))
  AND abs(i.paid_amount - GREATEST(p.cash - r.refunded, 0)) > 0.005;

-- E04 [BUG] Stored credited_amount differs from credit notes minus their
-- reversals. Ids: invoices.id.
SELECT 'E04_credited_amount_vs_credit_notes' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
LEFT JOIN LATERAL (
    SELECT COALESCE(sum(CASE WHEN transaction_type = 'credit_note' THEN amount_gross ELSE -amount_gross END), 0) AS credited
    FROM invoice_credit_note_transactions WHERE invoice_id = i.id
) c ON true
WHERE abs(i.credited_amount - c.credited) > 0.005;

-- E05 [BUG] Credit notes (net of reversals) exceed the invoice's gross.
-- Ids: invoices.id.
SELECT 'E05_credit_notes_exceed_invoice' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
JOIN LATERAL (
    SELECT sum(CASE WHEN transaction_type = 'credit_note' THEN amount_gross ELSE -amount_gross END) AS credited
    FROM invoice_credit_note_transactions WHERE invoice_id = i.id
) c ON true
WHERE c.credited > i.total_gross + 0.005;

-- E06 [BUG] Stored prepayment_applied_amount differs from the live advance
-- allocations to the invoice. Ids: invoices.id.
SELECT 'E06_prepayment_applied_vs_allocations' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
LEFT JOIN LATERAL (
    SELECT COALESCE(sum(amount_gross), 0) AS applied
    FROM invoice_prepayment_allocations WHERE target_invoice_id = i.id
) a ON true
WHERE abs(i.prepayment_applied_amount - a.applied) > 0.005;

-- E07 [BUG] An advance invoice passed on (allocated) more than it received:
-- allocations out > paid_amount of the advance. Ids: invoices.id (advance).
SELECT 'E07_advance_allocated_more_than_paid' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
JOIN LATERAL (
    SELECT sum(amount_gross) AS allocated
    FROM invoice_prepayment_allocations WHERE advance_invoice_id = i.id
) a ON true
WHERE a.allocated > i.paid_amount + 0.005;

-- E08 [BUG] Status contradicts the money (same rule as the server):
-- settled = paid_amount + prepayment_applied >= total_gross - credited.
-- 'paid' while not settled, or sent/partially_paid/overdue while settled
-- (with a positive amount due). Ids: invoices.id.
SELECT 'E08_invoice_status_vs_settlement' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM invoices
WHERE (status = 'paid'
       AND paid_amount + prepayment_applied_amount < total_gross - credited_amount - 0.005)
   OR (status IN ('sent', 'partially_paid', 'overdue')
       AND total_gross - credited_amount > 0
       AND paid_amount + prepayment_applied_amount >= total_gross - credited_amount)
   OR (status = 'partially_paid' AND paid_amount + prepayment_applied_amount <= 0);

-- E09 [WARN] Overpaid invoice: received more than due and not refunded or
-- transferred (credit balance owed to the client). Ids: invoices.id.
SELECT 'E09_invoice_overpaid' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM invoices
WHERE status <> 'cancelled'
  AND paid_amount + prepayment_applied_amount > total_gross - credited_amount + 0.005;

-- E10 [WARN] Money on a cancelled or draft invoice: net cash > 0 that was
-- neither refunded nor transferred. Ids: invoices.id.
SELECT 'E10_money_on_cancelled_or_draft_invoice' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM invoices
WHERE status IN ('cancelled', 'draft') AND (paid_amount > 0 OR prepayment_applied_amount > 0);

-- E11 [BUG] A released invoice that was cancelled has no Storno document
-- (GoBD), or a Storno document exists for an invoice that is not cancelled.
-- Released = carries an invoice number. Ids: invoices.id.
SELECT 'E11_storno_document_mismatch' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
WHERE (i.status = 'cancelled' AND NULLIF(btrim(i.invoice_number), '') IS NOT NULL
       AND NOT EXISTS (SELECT 1 FROM invoice_storno_documents s WHERE s.invoice_id = i.id))
   OR (i.status <> 'cancelled'
       AND EXISTS (SELECT 1 FROM invoice_storno_documents s WHERE s.invoice_id = i.id));

-- E12 [BUG] Numbering: a released invoice (sent/paid/...) without number or
-- release time, a draft with a number, or one number used twice.
-- Ids: invoices.id.
SELECT 'E12_invoice_numbering' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM invoices i
WHERE (i.status NOT IN ('draft', 'cancelled')
       AND (NULLIF(btrim(i.invoice_number), '') IS NULL OR i.released_at IS NULL))
   OR (i.status = 'draft' AND NULLIF(btrim(i.invoice_number), '') IS NOT NULL)
   OR EXISTS (SELECT 1 FROM invoices o WHERE o.id <> i.id
              AND NULLIF(btrim(o.invoice_number), '') = NULLIF(btrim(i.invoice_number), ''));

-- E13 [BUG] Invoice of patient A on an order/quote of another patient/order.
-- Ids: invoices.id.
SELECT 'E13_invoice_order_or_quote_mismatch' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
LEFT JOIN orders o ON o.id = i.order_id
LEFT JOIN quotes q ON q.id = i.quote_id
WHERE (o.id IS NOT NULL AND o.patient_id <> i.patient_id)
   OR (q.id IS NOT NULL AND q.order_id IS DISTINCT FROM i.order_id);

-- E14 [BUG] Invoice allocation of an order line of another order, or with a
-- currency other than the invoice's. Ids: invoice_order_line_allocations.id.
SELECT 'E14_line_allocation_other_order' AS check_id, count(*) AS n,
       (array_agg(a.id ORDER BY a.id))[1:20] AS sample_ids
FROM invoice_order_line_allocations a
JOIN invoices i ON i.id = a.invoice_id
JOIN order_leistungen ol ON ol.id = a.order_leistung_id
WHERE ol.order_id IS DISTINCT FROM i.order_id
   OR upper(COALESCE(ol.currency, i.currency)) <> upper(i.currency);

-- E15 [WARN] Order line 'invoiced' without any allocation on a live
-- (released, not cancelled) invoice: stale after a Storno, or invoiced by a
-- path that stores no allocation. Ids: order_leistungen.id.
SELECT 'E15_line_invoiced_without_live_invoice' AS check_id, count(*) AS n,
       (array_agg(ol.id ORDER BY ol.id))[1:20] AS sample_ids
FROM order_leistungen ol
WHERE ol.status = 'invoiced'
  AND NOT EXISTS (SELECT 1 FROM invoice_order_line_allocations a JOIN invoices i ON i.id = a.invoice_id
                  WHERE a.order_leistung_id = ol.id AND i.status NOT IN ('draft', 'cancelled'))
  AND NOT EXISTS (SELECT 1 FROM invoices i
                  CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(i.line_items) = 'array'
                                                               THEN i.line_items ELSE '[]'::jsonb END) li
                  WHERE i.status NOT IN ('draft', 'cancelled')
                    AND li ->> 'source_order_leistung_id' = ol.id::text);

-- E16 [BUG] Credit note / credit transfer currency differs from the invoice.
-- Ids: invoice_credit_note_transactions.id / invoice_credit_transfers.id.
SELECT 'E16_money_row_currency_mismatch' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM (
    SELECT c.id FROM invoice_credit_note_transactions c JOIN invoices i ON i.id = c.invoice_id
    WHERE upper(c.currency) <> upper(i.currency)
    UNION ALL
    SELECT t.id FROM invoice_credit_transfers t
    JOIN invoices s ON s.id = t.source_invoice_id JOIN invoices g ON g.id = t.target_invoice_id
    WHERE upper(t.currency) <> upper(s.currency) OR upper(t.currency) <> upper(g.currency)
) x;

-- E17 [BUG] Audit gap: a payment / payment reversal / credit note / credit
-- note reversal / refund without the audit row that names its transaction id
-- (payment_recorded, payment_reversed, update_invoice_status legacy payment,
-- credit_transferred_in/out, credit_note_created/reversed, refund_recorded).
-- Ids: the transaction id.
WITH audited AS (
    SELECT DISTINCT v::uuid AS id
    FROM audit_log a
    CROSS JOIN LATERAL (VALUES
        (a.context ->> 'payment_transaction_id'),
        (a.context ->> 'reversal_transaction_id'),
        (a.context ->> 'legacy_payment_transaction_id'),
        (a.context ->> 'credit_note_transaction_id'),
        (a.context ->> 'refund_transaction_id'),
        (a.context ->> 'corrected_transaction_id'),
        (a.new_value ->> 'payment_transaction_id'),
        (a.new_value ->> 'credit_note_transaction_id'),
        (a.new_value ->> 'refund_transaction_id')) t(v)
    WHERE a.entity_type = 'invoice'
      AND v ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
)
SELECT 'E17_money_transaction_without_audit' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM (
    SELECT id FROM invoice_payment_transactions
    UNION ALL SELECT id FROM invoice_credit_note_transactions
    UNION ALL SELECT id FROM invoice_refund_transactions
) m
WHERE NOT EXISTS (SELECT 1 FROM audited WHERE audited.id = m.id);

-- E18 [BUG] Audit gap: an invoice created through the API (create_invoice /
-- create_patient_billing_invoice / create_termination_final_invoice) that
-- carries a number (was released) but has no release audit row
-- (update_invoice_status with released = true). Ids: invoices.id.
SELECT 'E18_released_invoice_without_release_audit' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
WHERE NULLIF(btrim(i.invoice_number), '') IS NOT NULL
  AND EXISTS (SELECT 1 FROM audit_log a
              WHERE a.entity_type = 'invoice' AND a.entity_id = i.id
                AND a.action IN ('create_invoice', 'create_patient_billing_invoice',
                                 'create_termination_final_invoice'))
  AND NOT EXISTS (SELECT 1 FROM audit_log a
                  WHERE a.entity_type = 'invoice' AND a.entity_id = i.id
                    AND (a.context ->> 'released' = 'true' OR a.new_value ->> 'released' = 'true'));

-- E19 [INFO] Invoices with no creation audit at all: seeded or imported
-- (demo seed migration 20260417143000, test fixtures, legacy import). On PROD
-- every row here should be explainable as an import. Ids: invoices.id.
SELECT 'E19_invoice_without_creation_audit' AS check_id, count(*) AS n,
       (array_agg(i.id ORDER BY i.id))[1:20] AS sample_ids
FROM invoices i
WHERE NOT EXISTS (SELECT 1 FROM audit_log a
                  WHERE a.entity_type = 'invoice' AND a.entity_id = i.id
                    AND a.action IN ('create_invoice', 'create_patient_billing_invoice',
                                     'create_termination_final_invoice'));

-- -----------------------------------------------------------------------------
-- F. Orders, appointments, tasks
-- -----------------------------------------------------------------------------

-- F01 [BUG] Completed order with open order checklist items (completion
-- refuses any open item). Ids: orders.id.
SELECT 'F01_completed_order_open_checklist' AS check_id, count(*) AS n,
       (array_agg(o.id ORDER BY o.id))[1:20] AS sample_ids
FROM orders o
WHERE o.status = 'completed'
  AND EXISTS (SELECT 1 FROM workflow_checklist_items w
              WHERE w.scope_type = 'order' AND w.order_id = o.id AND NOT w.is_completed);

-- F02 [WARN] Completed order with unsettled lines (planned/delivered or
-- approved but not invoiced) or open invoices (draft/sent/partially_paid/
-- overdue) - completion refuses them; a later reversal can reopen money.
-- Ids: orders.id.
SELECT 'F02_completed_order_unsettled' AS check_id, count(*) AS n,
       (array_agg(o.id ORDER BY o.id))[1:20] AS sample_ids
FROM orders o
WHERE o.status = 'completed'
  AND (EXISTS (SELECT 1 FROM order_leistungen ol WHERE ol.order_id = o.id
               AND ol.status IN ('planned', 'delivered', 'approved'))
       OR EXISTS (SELECT 1 FROM invoices i WHERE i.order_id = o.id
                  AND i.status IN ('draft', 'sent', 'partially_paid', 'overdue')));

-- F03 [BUG] Cancelled order with an appointment still planned/confirmed on or
-- after the day of the cancellation (cancel_order cancels upcoming visits,
-- except those with approved interpreter billing). Ids: appointments.id.
SELECT 'F03_upcoming_visit_of_cancelled_order' AS check_id, count(*) AS n,
       (array_agg(a.id ORDER BY a.id))[1:20] AS sample_ids
FROM appointments a JOIN orders o ON o.id = a.order_id
WHERE o.status = 'cancelled'
  AND a.status IN ('planned', 'confirmed')
  AND a.date >= COALESCE((o.cancelled_at AT TIME ZONE 'Europe/Berlin')::date,
                         (now() AT TIME ZONE 'Europe/Berlin')::date)
  AND NOT EXISTS (SELECT 1 FROM interpreter_reports r
                  WHERE r.appointment_id = a.id AND r.approval_status = 'approved'
                    AND r.billing_reversed_at IS NULL);

-- F04 [WARN] Cancelled order with a PAST appointment still planned/confirmed
-- (by design not cancelled automatically; staff must close it). Ids:
-- appointments.id.
SELECT 'F04_past_open_visit_of_cancelled_order' AS check_id, count(*) AS n,
       (array_agg(a.id ORDER BY a.id))[1:20] AS sample_ids
FROM appointments a JOIN orders o ON o.id = a.order_id
WHERE o.status = 'cancelled'
  AND a.status IN ('planned', 'confirmed')
  AND a.date < COALESCE((o.cancelled_at AT TIME ZONE 'Europe/Berlin')::date,
                        (now() AT TIME ZONE 'Europe/Berlin')::date);

-- F05 [BUG] Cancelled order with order lines still 'planned' or open order
-- checklist items (both are closed in the cancel transaction). Ids: orders.id.
SELECT 'F05_cancelled_order_open_lines_or_items' AS check_id, count(*) AS n,
       (array_agg(o.id ORDER BY o.id))[1:20] AS sample_ids
FROM orders o
WHERE o.status = 'cancelled'
  AND (EXISTS (SELECT 1 FROM order_leistungen ol WHERE ol.order_id = o.id AND ol.status = 'planned')
       OR EXISTS (SELECT 1 FROM workflow_checklist_items w
                  WHERE w.scope_type = 'order' AND w.order_id = o.id AND NOT w.is_completed));

-- F06 [WARN] Open task (not deleted) that belongs to a cancelled order or a
-- cancelled appointment. Checklist-linked tasks are cancelled with the order;
-- free tasks are not. Ids: tasks.id.
SELECT 'F06_open_task_of_cancelled_order_or_visit' AS check_id, count(*) AS n,
       (array_agg(t.id ORDER BY t.id))[1:20] AS sample_ids
FROM tasks t
LEFT JOIN orders o ON o.id = t.order_id
LEFT JOIN appointments a ON a.id = t.appointment_id
WHERE t.deleted_at IS NULL
  AND t.status IN ('open', 'in_progress', 'on_hold', 'review')
  AND (o.status = 'cancelled' OR a.status = 'cancelled');

-- F07 [BUG] Checklist item linked to a task that is closed the other way
-- round: item open while its task is completed/cancelled, or item done while
-- its task is still open. Ids: workflow_checklist_items.id.
SELECT 'F07_checklist_item_vs_linked_task' AS check_id, count(*) AS n,
       (array_agg(w.id ORDER BY w.id))[1:20] AS sample_ids
FROM workflow_checklist_items w JOIN tasks t ON t.id = w.linked_task_id
WHERE (NOT w.is_completed AND t.status IN ('completed', 'cancelled'))
   OR (w.is_completed AND t.deleted_at IS NULL AND t.status IN ('open', 'in_progress', 'on_hold', 'review'));

-- F08 [BUG] Checklist owner is a patient/parent portal account (fix-51 D-09:
-- owners are active staff assigned to the patient, or billing). Ids:
-- workflow_checklist_items.id.
SELECT 'F08_checklist_owned_by_portal_account' AS check_id, count(*) AS n,
       (array_agg(w.id ORDER BY w.id))[1:20] AS sample_ids
FROM workflow_checklist_items w JOIN users u ON u.id = w.owner_user_id
WHERE u.role = 'patient';

-- F09 [BUG] Record of patient A pointing at an order/appointment of patient B:
-- appointments, tasks, documents, order lines with a patient. Ids: the
-- record's id.
SELECT 'F09_cross_patient_order_or_visit_link' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM (
    SELECT a.id FROM appointments a JOIN orders o ON o.id = a.order_id WHERE o.patient_id <> a.patient_id
    UNION ALL
    SELECT t.id FROM tasks t JOIN orders o ON o.id = t.order_id
    WHERE t.patient_id IS NOT NULL AND o.patient_id <> t.patient_id
    UNION ALL
    SELECT t.id FROM tasks t JOIN appointments a ON a.id = t.appointment_id
    WHERE t.patient_id IS NOT NULL AND a.patient_id <> t.patient_id
    UNION ALL
    SELECT d.id FROM documents d JOIN orders o ON o.id = d.order_id
    WHERE d.patient_id IS NOT NULL AND o.patient_id <> d.patient_id
    UNION ALL
    SELECT d.id FROM documents d JOIN appointments a ON a.id = d.appointment_id
    WHERE d.patient_id IS NOT NULL AND a.patient_id <> d.patient_id
    UNION ALL
    SELECT ol.id FROM order_leistungen ol JOIN orders o ON o.id = ol.order_id
    WHERE ol.patient_id IS NOT NULL AND o.patient_id <> ol.patient_id
) x;

-- F10 [BUG] Order status/phase contradiction: cancelled without cancelled_at,
-- or cancelled_at on an order that is not cancelled. Ids: orders.id.
SELECT 'F10_order_cancel_fields' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM orders
WHERE (status = 'cancelled' AND cancelled_at IS NULL)
   OR (status <> 'cancelled' AND cancelled_at IS NOT NULL);

-- -----------------------------------------------------------------------------
-- G. Documents, shares, translations
-- -----------------------------------------------------------------------------

-- G01 [BUG] A medical document has an active share to a staff account of a
-- role that must not see medical documents (sales, billing, concierge,
-- IT admin). Ids: document_shares.id.
SELECT 'G01_medical_doc_shared_to_forbidden_role' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM document_shares s
JOIN documents d ON d.id = s.document_id
JOIN users u ON u.id = s.shared_with_user_id
WHERE s.revoked_at IS NULL
  AND (d.is_medical OR d.access_category = 'medical')
  AND u.role IN ('sales', 'billing', 'concierge', 'it_admin');

-- G02 [BUG] Active portal share of a patient's document to a login that never
-- had any assignment to that patient (wrong person's portal). Revoked
-- assignments (coming of age) keep shares as history and are not flagged.
-- Ids: document_shares.id.
SELECT 'G02_portal_share_to_unrelated_login' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM document_shares s
JOIN documents d ON d.id = s.document_id
WHERE s.revoked_at IS NULL
  AND s.channel = 'patient_portal'
  AND d.patient_id IS NOT NULL
  AND s.shared_with_user_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM patient_assignments pa
                  WHERE pa.patient_id = d.patient_id AND pa.user_id = s.shared_with_user_id);

-- G03 [WARN] Active portal share of a document that is internal again
-- (visibility 'internal'): withdrawing from the portal should revoke the
-- share. Ids: document_shares.id.
SELECT 'G03_portal_share_of_internal_document' AS check_id, count(*) AS n,
       (array_agg(s.id ORDER BY s.id))[1:20] AS sample_ids
FROM document_shares s JOIN documents d ON d.id = s.document_id
WHERE s.revoked_at IS NULL AND s.channel = 'patient_portal' AND d.visibility = 'internal';

-- G04 [BUG] Medical flag and access category disagree. Ids: documents.id.
SELECT 'G04_medical_flag_vs_category' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM documents
WHERE (is_medical AND access_category IS NOT NULL AND access_category <> 'medical')
   OR (NOT is_medical AND access_category = 'medical');

-- G05 [BUG] A translation of a medical source is not medical (or belongs to
-- another patient): the medical boundary would not protect it. Ids:
-- documents.id of the translated document.
SELECT 'G05_translation_lost_medical_flag_or_patient' AS check_id, count(*) AS n,
       (array_agg(DISTINCT t.id))[1:20] AS sample_ids
FROM (
    SELECT translated_document_id AS tid, document_id AS sid FROM document_translations
    WHERE translated_document_id IS NOT NULL
    UNION
    SELECT translated_document_id, document_id FROM document_translation_requests
    WHERE translated_document_id IS NOT NULL
) x
JOIN documents t ON t.id = x.tid
JOIN documents s ON s.id = x.sid
WHERE (s.is_medical AND NOT t.is_medical)
   OR t.patient_id IS DISTINCT FROM s.patient_id;

-- G06 [BUG] A translation document (document_variant 'translation') that no
-- translation row or request links to its source. Ids: documents.id.
SELECT 'G06_translation_without_source' AS check_id, count(*) AS n,
       (array_agg(d.id ORDER BY d.id))[1:20] AS sample_ids
FROM documents d
WHERE d.document_variant = 'translation'
  AND NOT EXISTS (SELECT 1 FROM document_translations t WHERE t.translated_document_id = d.id)
  AND NOT EXISTS (SELECT 1 FROM document_translation_requests r WHERE r.translated_document_id = d.id);

-- G07 [WARN] Completed translation request with neither a translated document
-- nor a translated text. Ids: document_translation_requests.id.
SELECT 'G07_completed_translation_without_result' AS check_id, count(*) AS n,
       (array_agg(id ORDER BY id))[1:20] AS sample_ids
FROM document_translation_requests
WHERE status = 'completed'
  AND translated_document_id IS NULL
  AND NULLIF(btrim(translated_text), '') IS NULL;

-- G08 [BUG] Translation request of patient A for a document of patient B.
-- Ids: document_translation_requests.id.
SELECT 'G08_translation_request_other_patient' AS check_id, count(*) AS n,
       (array_agg(r.id ORDER BY r.id))[1:20] AS sample_ids
FROM document_translation_requests r JOIN documents d ON d.id = r.document_id
WHERE d.patient_id IS DISTINCT FROM r.patient_id;

-- G09 [WARN] Medical translation request assigned to a role that may not hold
-- medical work (fix-25 A-03: never a concierge; also sales/billing/IT admin).
-- Ids: document_translation_requests.id.
SELECT 'G09_medical_translation_assigned_to_forbidden_role' AS check_id, count(*) AS n,
       (array_agg(r.id ORDER BY r.id))[1:20] AS sample_ids
FROM document_translation_requests r
JOIN documents d ON d.id = r.document_id
JOIN users u ON u.id = r.assigned_to
WHERE d.is_medical AND r.status IN ('pending', 'in_progress')
  AND u.role IN ('concierge', 'sales', 'billing', 'it_admin', 'patient');

-- G10 [BUG] Several current versions: two documents replace the same
-- document. Ids: documents.id of the replaced document.
SELECT 'G10_document_replaced_twice' AS check_id, count(*) AS n,
       (array_agg(replaces_document_id ORDER BY replaces_document_id))[1:20] AS sample_ids
FROM (
    SELECT replaces_document_id FROM documents
    WHERE replaces_document_id IS NOT NULL
    GROUP BY replaces_document_id HAVING count(*) > 1
) x;

-- G11 [BUG] Direct staff access rule that lets a role without medical
-- access read/use medical documents: an 'all documents' allow other than
-- upload (fix-49 F-x2), or a record allow on a medical document. Active,
-- non-revoked allow rules only (profile rules are not covered here).
-- Ids: staff_user_access_rules.id.
SELECT 'G11_access_rule_crosses_medical_boundary' AS check_id, count(*) AS n,
       (array_agg(r.id ORDER BY r.id))[1:20] AS sample_ids
FROM staff_user_access_rules r
JOIN users u ON u.id = r.user_id
LEFT JOIN documents d ON r.scope_type = 'record' AND d.id = r.resource_id
WHERE r.revoked_at IS NULL AND r.effect = 'allow'
  AND (r.valid_until IS NULL OR r.valid_until > now())
  AND r.resource_type = 'document'
  AND u.role IN ('concierge', 'sales', 'billing', 'it_admin')
  AND ((r.scope_type = 'all' AND r.capability <> 'upload')
       OR (r.scope_type = 'record' AND d.is_medical));

-- =============================================================================
-- [INFO] Mail delivery state (no addresses, no content): is the mail
-- connection on, and how did the last payer-link mails go (2026-11-16: a payer
-- saw «не вдалося надіслати лист із кодом»).
-- =============================================================================
SELECT 'I01_mail_connection' AS check_id, enabled,
       (ciphertext IS NOT NULL) AS has_key, (sender IS NOT NULL AND sender <> '') AS has_sender,
       revision IS NOT NULL AS has_revision
FROM mail_provider_connection WHERE singleton;

SELECT 'I02_payer_link_mails_14d' AS check_id, kind, status, coalesce(error_code, '-') AS error_code,
       count(*) AS n, max(created_at) AS last_at
FROM lead_payer_link_emails
WHERE created_at > now() - interval '14 days'
GROUP BY kind, status, coalesce(error_code, '-')
ORDER BY last_at DESC;

-- [INFO] Open (undecided) sanctions hits: who/what matched which list entry.
-- Subjects are shown by kind and lead/patient number only (2026-11-16: an
-- order of «Wolf Testov» was held by «sanctions_review_pending»).
SELECT 'I03_open_sanctions_hits' AS check_id, h.subject_kind, h.subject_ref,
       left(h.lead_id::text, 8) AS lead, p.patient_id AS patient, round(h.score::numeric, 3) AS score,
       left(coalesce(h.list_entry->>'name', h.list_entry->>'names', h.list_entry::text), 120) AS list_entry,
       left(h.match_details::text, 200) AS match_details, h.created_at
FROM sanctions_hits h

LEFT JOIN patients p ON p.id = h.patient_id
WHERE h.status = 'open'
ORDER BY h.created_at DESC
LIMIT 20;

-- [WARN] Stored invoice or dunning-letter PDFs not in German (owner
-- 2026-11-21: every invoice is German; another language only as a translated
-- copy). Released before 9b89a7f6, they keep the archived PDF: Storno and a
-- new invoice. Shown by invoice number, type and status only.
SELECT 'I04_stored_invoice_pdf_not_german' AS check_id, i.invoice_number, i.invoice_type, i.status,
       d.document_kind, d.document_language, d.generated_at
FROM invoice_documents d
JOIN invoices i ON i.id = d.invoice_id
WHERE d.document_language <> 'de'
ORDER BY d.generated_at;

-- [INFO] Points of trigger T9 (cash) in the stored risk configuration (owner
-- 2026-11-21: 3 points). No row: the code default (3) applies.
SELECT 'I05_risk_config_t9_points' AS check_id,
       coalesce((SELECT value -> 'points' ->> 'T9' FROM system_settings WHERE key = 'risk_assessment_config'),
                'no stored config: code default 3') AS t9_points,
       (SELECT value ->> 'version' FROM system_settings WHERE key = 'risk_assessment_config') AS config_version;

-- [INFO] Lead assessments that still hold T9 with more than 3 points. They drop
-- to 3 at the next reassessment (cap_to_config, e.g. the wizard's documents
-- step: /leads?lead=<id>&view=wizard); shown by lead id only.
SELECT 'I06_lead_risk_t9_above_three' AS check_id, a.lead_id AS lead,
       a.level, a.points, a.status, a.updated_at, l.qualification_status, l.converted_patient_id IS NOT NULL AS converted
FROM lead_risk_assessments a
JOIN leads l ON l.id = a.lead_id
WHERE EXISTS (SELECT 1 FROM jsonb_array_elements(a.triggers) t
              WHERE t ->> 'key' = 'T9' AND (t ->> 'points')::int > 3)
ORDER BY a.updated_at DESC;

-- [INFO] Why an I06 lead was not lowered: start, config version, prints and
-- the stored triggers as key:subject:points:active (no personal data).
SELECT 'I07_lead_risk_t9_detail' AS check_id, a.lead_id AS lead, a.started_at IS NOT NULL AS started,
       a.config_version, a.fingerprint, a.released_fingerprint,
       (SELECT string_agg(concat_ws(':', t ->> 'key', t ->> 'subject', t ->> 'points', t ->> 'active'), ', ')
        FROM jsonb_array_elements(a.triggers) t) AS triggers,
       (SELECT max(e.at) FROM lead_risk_events e WHERE e.lead_id = a.lead_id) AS last_event
FROM lead_risk_assessments a
JOIN leads l ON l.id = a.lead_id
WHERE l.qualification_status <> 'deleted'
  AND EXISTS (SELECT 1 FROM jsonb_array_elements(a.triggers) t
              WHERE t ->> 'key' = 'T9' AND (t ->> 'points')::int > 3);

-- [INFO] Open leads whose request counts as «changed after the send» (the
-- Patientenformular waits for it), with the mark that causes it: field name,
-- who wrote it and when - no answers, no names. `consent_form` without a kind
-- is a mark from before 2026-11-29 (the save did not record who saved).
SELECT 'I08_lead_changed_since_submit_mark' AS check_id, l.id AS lead, l.qualification_status,
       field.name AS mark, field.entry ->> 'kind' AS kind, field.entry ->> 'sent_with_save' AS sent_with_save,
       field.entry ->> 'at' AS marked_at, l.portal_submitted_at,
       (SELECT ra.follow_up_answered_at FROM lead_risk_assessments ra WHERE ra.lead_id = l.id) AS follow_up_answered_at
FROM leads l,
     jsonb_each(CASE WHEN jsonb_typeof(l.portal_field_updates) = 'object'
                     THEN l.portal_field_updates ELSE '{}'::jsonb END) AS field(name, entry)
WHERE l.portal_submitted_at IS NOT NULL
  AND l.qualification_status <> 'deleted'
  AND l.converted_patient_id IS NULL
  AND field.name <> 'trusted_persons'
  AND COALESCE(field.entry ->> 'kind', '') <> 'staff'
  AND NOT COALESCE((field.entry ->> 'sent_with_save')::boolean, false)
  AND (field.entry ->> 'at')::timestamptz > GREATEST(
        l.portal_submitted_at,
        (SELECT ra.follow_up_answered_at FROM lead_risk_assessments ra WHERE ra.lead_id = l.id))
ORDER BY l.updated_at DESC, field.name
LIMIT 60;

-- [INFO] The same for files: a lead's own upload or withdrawal after the send.
SELECT 'I09_lead_changed_since_submit_upload' AS check_id, l.id AS lead, l.qualification_status,
       pu.kind, pu.access_kind, pu.created_at, pu.withdrawn_at, l.portal_submitted_at
FROM leads l
JOIN lead_portal_uploads pu ON pu.lead_id = l.id
WHERE l.portal_submitted_at IS NOT NULL
  AND l.qualification_status <> 'deleted'
  AND l.converted_patient_id IS NULL
  AND pu.kind NOT IN ('payer_identity', 'payer_funds_proof', 'medical', 'identity', 'representative_identity')
  AND pu.access_kind <> 'staff'
  AND GREATEST(pu.created_at, pu.withdrawn_at) > GREATEST(
        l.portal_submitted_at,
        (SELECT ra.follow_up_answered_at FROM lead_risk_assessments ra WHERE ra.lead_id = l.id))
ORDER BY pu.created_at DESC
LIMIT 60;

-- [INFO] The risk assessment of the I08 / I09 leads: whether a follow-up is
-- still open for the lead to send (status, level, requested blocks, stored
-- triggers as key:subject:points:active - no personal data).
SELECT 'I10_lead_changed_since_submit_assessment' AS check_id, l.id AS lead,
       a.status, a.level, a.points, a.started_at IS NOT NULL AS started, a.requested_blocks,
       a.follow_up_answered_at, a.config_version, a.updated_at,
       (SELECT string_agg(concat_ws(':', t ->> 'key', t ->> 'subject', t ->> 'points', t ->> 'active'), ', ')
        FROM jsonb_array_elements(a.triggers) t) AS triggers,
       (SELECT string_agg(concat_ws(':', d.decision, array_to_string(d.blocks, ''), d.decided_at::text), ', ' ORDER BY d.decided_at)
        FROM lead_risk_decisions d WHERE d.lead_id = l.id) AS decisions,
       (SELECT string_agg(concat_ws(':', e.kind, e.status, e.cause, e.at::text), ', ' ORDER BY e.at)
        FROM lead_risk_events e WHERE e.lead_id = l.id) AS events
FROM leads l
LEFT JOIN lead_risk_assessments a ON a.lead_id = l.id
WHERE l.portal_submitted_at IS NOT NULL
  AND l.qualification_status <> 'deleted'
  AND l.converted_patient_id IS NULL
  AND EXISTS (
      SELECT 1
      FROM jsonb_each(CASE WHEN jsonb_typeof(l.portal_field_updates) = 'object'
                           THEN l.portal_field_updates ELSE '{}'::jsonb END) AS field(name, entry)
      WHERE field.name <> 'trusted_persons'
        AND COALESCE(field.entry ->> 'kind', '') <> 'staff'
        AND NOT COALESCE((field.entry ->> 'sent_with_save')::boolean, false)
        AND (field.entry ->> 'at')::timestamptz > GREATEST(l.portal_submitted_at, a.follow_up_answered_at))
LIMIT 20;

-- [INFO] The finance catalog: services and packages with their price versions
-- (owner 2026-12-10: «на продакшені немає цін» on «Финансовый каталог»).
SELECT 'I11_finance_catalog_prices' AS check_id,
       (SELECT count(*) FROM agency_service_catalog) AS services,
       (SELECT count(*) FROM agency_service_catalog WHERE is_active) AS services_active,
       (SELECT count(*) FROM agency_service_catalog WHERE COALESCE(unit_price, 0) = 0) AS services_zero_price,
       (SELECT count(*) FROM agency_service_price_versions) AS service_price_versions,
       (SELECT count(*) FROM agency_service_catalog c
         WHERE NOT EXISTS (SELECT 1 FROM agency_service_price_versions v WHERE v.agency_service_id = c.id)) AS services_without_versions,
       (SELECT count(*) FROM agency_service_catalog c
         WHERE NOT EXISTS (SELECT 1 FROM agency_service_price_versions v
                           WHERE v.agency_service_id = c.id AND v.valid_from <= CURRENT_DATE
                             AND (v.valid_to IS NULL OR v.valid_to >= CURRENT_DATE))) AS services_without_current_version,
       (SELECT count(*) FROM service_packages) AS packages,
       (SELECT count(*) FROM service_package_price_versions) AS package_price_versions;

-- [INFO] Catalog rows of the interpreter service and the order lines interpreter
-- reports billed (owner 2026-12-10: a report billed a new 95 € line instead of the
-- order's planned 60 € interpreter line).
SELECT 'I12_catalog_interpreter_rows' AS check_id, c.id, c.service_key, c.service_name,
       c.unit_label, c.unit_price, c.is_active, c.created_at::date
FROM agency_service_catalog c
WHERE c.service_key = 'interpreter_hours' OR c.service_name ILIKE '%dolmetsch%'
   OR c.service_name ILIKE '%beratungsleistung%'
ORDER BY c.created_at;

SELECT 'I13_report_billed_lines' AS check_id, ol.id, ol.order_id, ol.status, ol.quantity,
       ol.unit_price, ol.agency_service_key_snapshot, c.service_name AS catalog_name,
       ol.created_at::date
FROM order_leistungen ol
LEFT JOIN agency_service_catalog c ON c.id = ol.agency_service_id
WHERE ol.source_interpreter_report_id IS NOT NULL
ORDER BY ol.created_at
LIMIT 20;

-- [INFO] The lines of the order whose interpreter report billed a 95 € line
-- (owner 2026-12-10), to repair it through the reversal path.
SELECT 'I14_interpreter_order_lines' AS check_id, ol.id, ol.status, ol.quantity, ol.unit_price,
       ol.agency_service_id, ol.agency_service_key_snapshot, ol.split_from_leistung_id,
       ol.source_interpreter_report_id, ol.delivered_at::date
FROM order_leistungen ol
WHERE ol.order_id = '2a38455a-e0ce-42e2-9c69-4ca9ec64a0f1'
ORDER BY ol.created_at;

-- [INFO] Interpreter hours per order (basket check, owner 2026-12-10): planned,
-- delivered/invoiced and cancelled hours of the hourly interpreter lines
-- against the approved, not reversed report hours; lines still open on a
-- deactivated catalog service.
WITH interp AS (
  SELECT ol.*
  FROM order_leistungen ol
  JOIN agency_service_catalog c ON c.id = ol.agency_service_id
  WHERE c.service_key IN ('interpreter_hours', 'interpreter_hours_added_2026_12_09')
     OR ol.agency_service_key_snapshot = 'interpreter_hours'
     OR ol.source_interpreter_report_id IS NOT NULL
), reports AS (
  SELECT a.order_id, sum(r.hours) AS report_h, count(*) AS reports
  FROM interpreter_reports r
  JOIN appointments a ON a.id = r.appointment_id
  WHERE r.approval_status = 'approved' AND r.billing_reversed_at IS NULL
  GROUP BY a.order_id
)
SELECT 'I15_interpreter_hours_per_order' AS check_id, o.order_id,
       sum(o.quantity) FILTER (WHERE o.status = 'planned') AS planned_h,
       sum(o.quantity) FILTER (WHERE o.status IN ('delivered', 'invoiced')) AS done_h,
       sum(o.quantity) FILTER (WHERE o.status = 'cancelled') AS cancelled_h,
       sum(o.quantity) FILTER (WHERE o.status <> 'cancelled' AND o.source_interpreter_report_id IS NOT NULL) AS report_lines_h,
       max(r.report_h) AS approved_report_h,
       count(*) FILTER (WHERE o.status <> 'cancelled' AND c.is_active = false) AS open_on_inactive_service,
       string_agg(DISTINCT o.unit_price::text, '/') AS prices
FROM interp o
LEFT JOIN agency_service_catalog c ON c.id = o.agency_service_id
LEFT JOIN reports r ON r.order_id = o.order_id
GROUP BY o.order_id
ORDER BY o.order_id;

-- [INFO] Maintenance mode lets only CEO and IT admin in (DEV had it on since
-- 2026-06-10 unnoticed, owner 2026-12-10); last non-staff logins.
SELECT 'I16_maintenance_mode' AS check_id, s.key, s.value::text, s.updated_at::date,
       (SELECT max(a.created_at) FROM audit_log a WHERE a.action = 'login_success'
          AND a.context->>'role' IN ('patient', 'lead', 'payer')) AS last_client_login
FROM system_settings s WHERE s.key IN ('maintenance_mode', 'maintenance_message');

-- [INFO] Orders with a concierge line (owner storno question 2026-12-10).
SELECT 'I17_concierge_order_lines' AS check_id, ol.order_id, ol.id, ol.status, ol.quantity, ol.unit_price,
       ol.vat_rate, left(ol.description, 45) AS description, ol.created_at::date
FROM order_leistungen ol
WHERE ol.order_id IN (SELECT order_id FROM order_leistungen WHERE description ILIKE 'Concierge%')
ORDER BY ol.order_id, ol.created_at;

-- [INFO] Order signatures reset in the last 3 days (owner 2026-12-10: a
-- storno reset a signed order) with the order's lines.
SELECT 'I18_signature_resets' AS check_id, a.created_at, a.entity_id AS order_id, left(a.context::text, 260) AS context
FROM audit_log a
WHERE a.action = 'reset_order_client_signature' AND a.created_at > now() - interval '3 days'
ORDER BY a.created_at;
SELECT 'I18_reset_order_lines' AS check_id, ol.order_id, ol.id, ol.status, ol.quantity, ol.unit_price,
       ol.vat_rate, ol.cancelled_at, left(ol.cancellation_reason, 40) AS reason, left(ol.description, 40) AS description
FROM order_leistungen ol
WHERE ol.order_id IN (SELECT a.entity_id FROM audit_log a
                      WHERE a.action = 'reset_order_client_signature' AND a.created_at > now() - interval '3 days')
ORDER BY ol.order_id, ol.created_at;
SELECT 'I18_reset_order_state' AS check_id, o.id, o.status, o.client_terms_changed_at, o.order_number
FROM orders o
WHERE o.id IN (SELECT a.entity_id FROM audit_log a
               WHERE a.action = 'reset_order_client_signature' AND a.created_at > now() - interval '3 days');

-- [INFO] Signature repair of A-20261207-0020 (owner «так» 2026-12-10).
SELECT 'I19_order_signature_state' AS check_id, o.order_number, o.signed_patient, o.signed_agency,
       o.signed_patient_at, o.signed_at, o.client_terms_changed_at
FROM orders o WHERE o.id = '2a38455a-e0ce-42e2-9c69-4ca9ec64a0f1';
SELECT 'I19_order_signature_audit' AS check_id, a.action, a.created_at
FROM audit_log a
WHERE a.entity_id = '2a38455a-e0ce-42e2-9c69-4ca9ec64a0f1'
  AND a.action IN ('reset_order_client_signature', 'restore_order_client_signature')
ORDER BY a.created_at;

-- I20 (INFO): orders with a released final invoice (scope of migration order_total_basket_after_final_invoice)
SELECT 'I20_orders_with_final_invoice' AS check_name, o.order_number, o.total_estimated,
       (SELECT COUNT(*) FROM order_leistungen l WHERE l.order_id = o.id AND l.basket_added_at IS NOT NULL AND l.status <> 'cancelled') AS basket_lines
FROM orders o
WHERE EXISTS (SELECT 1 FROM invoices i WHERE i.order_id = o.id AND i.invoice_type = 'final' AND i.status NOT IN ('draft','cancelled'))
ORDER BY o.created_at;

-- I21 (INFO): the rows behind G04, without names or file names.
SELECT 'I21_medical_flag_vs_category_rows' AS check_id, d.id, d.is_medical, d.access_category, d.art, d.category,
       d.visibility, d.status, d.generated_template_id, d.document_direction, d.compliance_kind,
       d.version_number, d.replaces_document_id IS NOT NULL AS is_new_version,
       d.patient_id IS NOT NULL AS has_patient, d.lead_id IS NOT NULL AS has_lead, d.order_id IS NOT NULL AS has_order,
       d.file_deleted_at IS NOT NULL AS file_deleted, d.created_at, d.updated_at
FROM documents d
WHERE (d.is_medical AND d.access_category IS NOT NULL AND d.access_category <> 'medical')
   OR (NOT d.is_medical AND d.access_category = 'medical')
ORDER BY d.created_at
LIMIT 20;

-- I22 (INFO): what was done to the G04 rows: writes only, classification fields only, actor as role.
SELECT 'I22_medical_flag_vs_category_audit' AS check_id, a.entity_id, a.action, a.created_at, u.role AS actor_role,
       a.old_value->>'is_medical' AS old_is_medical, a.new_value->>'is_medical' AS new_is_medical,
       a.old_value->>'access_category' AS old_access, a.new_value->>'access_category' AS new_access,
       COALESCE(a.old_value->>'art', a.old_value->>'category') AS old_type,
       COALESCE(a.new_value->>'art', a.new_value->>'category') AS new_type,
       a.context->>'source' AS source
FROM audit_log a
LEFT JOIN users u ON u.id = a.user_id
WHERE a.entity_type = 'document'
  AND a.action NOT IN ('download_document', 'view_document', 'preview_document')
  AND a.entity_id IN (
      SELECT d.id FROM documents d
      WHERE (d.is_medical AND d.access_category IS NOT NULL AND d.access_category <> 'medical')
         OR (NOT d.is_medical AND d.access_category = 'medical'))
ORDER BY a.created_at
LIMIT 60;

-- I23 (INFO): patient invoices by state, type and portal visibility (owner 2026-12-16:
-- were invoices issued and did they reach the patients). No names.
SELECT 'I23_patient_invoices_by_state' AS check_id, i.invoice_type, i.status,
       (i.released_at IS NOT NULL) AS released, i.portal_visible, i.currency,
       count(*) AS n, sum(i.total_gross) AS gross, sum(i.paid_amount) AS paid,
       max(i.released_at) AS last_released_at
FROM invoices i
WHERE i.invoice_scope = 'patient'
GROUP BY 2, 3, 4, 5, 6
ORDER BY 2, 3, 4, 5, 6;

-- I24 (INFO): the same per invoice (newest 100): the portal notice of the issue,
-- whether a patient account read it or opened the invoice, reminders, payments.
SELECT 'I24_patient_invoice_rows' AS check_id, i.invoice_number, o.order_number, i.invoice_type, i.status,
       i.created_at::date AS created_on, i.released_at, i.due_date, i.total_gross, i.paid_amount, i.currency,
       i.portal_visible, i.pdf_visible_to_patient AS pdf_visible,
       (SELECT count(DISTINCT u.id) FROM patient_assignments pa JOIN users u ON u.id = pa.user_id
        WHERE pa.patient_id = i.patient_id AND pa.revoked_at IS NULL AND u.is_active AND u.role = 'patient') AS active_accounts,
       (SELECT count(*) FROM user_notifications n
        WHERE n.entity_id = i.id AND n.kind = 'invoice_issued') AS notices,
       (SELECT count(*) FROM user_notifications n
        WHERE n.entity_id = i.id AND n.kind = 'invoice_issued' AND n.is_read) AS notices_read,
       (SELECT count(*) FROM audit_log a JOIN users u ON u.id = a.user_id
        WHERE a.entity_id = i.id AND u.role = 'patient') AS patient_audit_rows,
       (SELECT count(*) FROM invoice_dunning_events d WHERE d.invoice_id = i.id) AS reminders,
       (SELECT count(*) FROM invoice_payment_transactions t
        WHERE t.invoice_id = i.id AND t.transaction_type = 'payment') AS payments,
       EXISTS (SELECT 1 FROM invoice_pay_links l WHERE l.invoice_id = i.id) AS has_pay_link
FROM invoices i
LEFT JOIN orders o ON o.id = i.order_id
WHERE i.invoice_scope = 'patient'
ORDER BY i.created_at DESC
LIMIT 100;

-- I25 (INFO): online payments (Mollie) by state.
SELECT 'I25_mollie_payments' AS check_id, m.mode, m.status, m.source, coalesce(m.booking_problem, '-') AS problem,
       count(*) AS n, sum(m.amount_gross) AS gross, max(m.created_at) AS last_at
FROM mollie_payments m
GROUP BY 2, 3, 4, 5
ORDER BY last_at DESC;

-- -----------------------------------------------------------------------------
-- J. Specialization directory (one source for clinics, doctors and documents,
--    migrations 20261217170000 and 20261217190000)
-- -----------------------------------------------------------------------------

-- J01 [BUG] Directory entry without its key for documents, or a key offered for
-- documents that belongs to no entry. Ids: medical_specializations.id, or the
-- ref_document_categories key.
SELECT 'J01_specialty_without_directory_entry' AS check_id, count(*) AS n,
       (array_agg(x.id))[1:20] AS sample_ids
FROM (
    SELECT s.id::text AS id FROM medical_specializations s
    WHERE s.deleted_at IS NULL
      AND NOT EXISTS (SELECT 1 FROM ref_document_categories c WHERE c.specialization_id = s.id)
    UNION ALL
    SELECT c.id FROM ref_document_categories c
    WHERE c.parent_id = 'medical' AND c.level = 'subcategory'
      AND c.selectable AND c.specialization_id IS NULL
) x;

-- J02 [BUG] A separate «Onkologie» beside the combined haematology and oncology
-- entry (owner 2026-12-17: not needed). Ids: medical_specializations.id.
SELECT 'J02_separate_oncology_entry' AS check_id, count(*) AS n,
       (array_agg(s.id))[1:20] AS sample_ids
FROM medical_specializations s
WHERE s.deleted_at IS NULL
  AND s.code <> 'haematologie_und_onkologie'
  AND (lower(btrim(s.name_de)) = 'onkologie' OR lower(btrim(s.name_ru)) = 'онкология')
  AND EXISTS (SELECT 1 FROM medical_specializations t
              WHERE t.code = 'haematologie_und_onkologie' AND t.deleted_at IS NULL);

-- J03 [BUG] Document still filed under a specialty that another one took over
-- (concierge receipts are locked and stay). Ids: documents.id.
SELECT 'J03_document_under_replaced_specialty' AS check_id, count(*) AS n,
       (array_agg(d.id))[1:20] AS sample_ids
FROM documents d
JOIN ref_document_categories c ON c.id = d.medical_specialty
WHERE c.replaced_by IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM concierge_expense_submissions e
                  WHERE e.receipt_document_id = d.id);

-- J04 [WARN] The same German name twice in the directory.
-- Ids: medical_specializations.id.
SELECT 'J04_duplicate_directory_name' AS check_id, count(*) AS n,
       (array_agg(x.id))[1:20] AS sample_ids
FROM (
    SELECT min(s.id::text) AS id FROM medical_specializations s
    WHERE s.deleted_at IS NULL AND NULLIF(btrim(s.name_de), '') IS NOT NULL
    GROUP BY lower(btrim(s.name_de))
    HAVING count(*) > 1
) x;

-- J05 (INFO): the directory itself, with how many clinics, doctors and
-- documents use each entry.
SELECT 'J05_specialization_directory' AS check_id, s.code, s.name_de, s.name_ru, s.is_active,
       (SELECT count(*) FROM provider_specializations p WHERE p.specialization_id = s.id) AS clinics,
       (SELECT count(*) FROM provider_doctor_specializations p WHERE p.specialization_id = s.id) AS doctors,
       (SELECT count(*) FROM documents d JOIN ref_document_categories c ON c.id = d.medical_specialty
        WHERE c.specialization_id = s.id) AS documents
FROM medical_specializations s
WHERE s.deleted_at IS NULL
ORDER BY s.name_de;

-- -----------------------------------------------------------------------------
-- K. Directory of document categories (migration 20261217210000)
-- -----------------------------------------------------------------------------

-- K01 [BUG] Category without a German or Russian name, or an added one whose
-- medical mark or access differs from its group. Ids: ref_document_categories.id.
SELECT 'K01_document_category_incomplete' AS check_id, count(*) AS n,
       (array_agg(c.id))[1:20] AS sample_ids
FROM ref_document_categories c
LEFT JOIN ref_document_categories g ON g.id = c.parent_id
WHERE NULLIF(btrim(c.name_de), '') IS NULL
   OR NULLIF(btrim(c.name_ru), '') IS NULL
   OR (c.origin = 'custom'
       AND (g.id IS NULL
            OR c.is_medical IS DISTINCT FROM g.is_medical
            OR c.access_category IS DISTINCT FROM g.access_category));

-- K02 (INFO): how many categories of each kind there are.
SELECT 'K02_document_categories_by_origin' AS check_id, origin, selectable, count(*) AS n
FROM ref_document_categories
GROUP BY origin, selectable
ORDER BY origin, selectable;

-- -----------------------------------------------------------------------------
-- L. Medical images (migrations 20261220120000, 20261230100000)
-- -----------------------------------------------------------------------------

-- L01 (INFO): technical shape of the newest studies. Sizes and counts only; no
-- patient, description, institution or date of the examination.
SELECT 'L01_imaging_series_shape' AS check_id,
       left(st.id::text, 8) AS study, to_char(st.created_at, 'MM-DD HH24:MI') AS stored,
       st.source, se.series_number AS series, se.modality,
       count(i.id) AS files, count(*) FILTER (WHERE i.frame_count IS NULL) AS uncounted,
       max(i.frame_count) AS max_frames,
       min(i.file_size) AS min_bytes, max(i.file_size) AS max_bytes,
       count(DISTINCT i.file_size) AS sizes
FROM (SELECT * FROM imaging_studies ORDER BY created_at DESC LIMIT 6) st
JOIN imaging_series se ON se.study_id = st.id
LEFT JOIN imaging_instances i ON i.series_id = se.id
GROUP BY st.id, st.created_at, st.source, se.id, se.series_number, se.modality
ORDER BY st.created_at DESC, se.series_number;

-- L02 [BUG] A study whose counters differ from its files. Ids: imaging_studies.id.
SELECT 'L02_imaging_counters_differ' AS check_id, count(*) AS n,
       (array_agg(st.id))[1:20] AS sample_ids
FROM imaging_studies st
LEFT JOIN LATERAL (
    SELECT count(*) AS files, COALESCE(sum(i.file_size), 0) AS bytes
    FROM imaging_instances i WHERE i.study_id = st.id) stored ON true
WHERE st.instance_count <> stored.files OR st.total_bytes <> stored.bytes;

-- L03 (INFO): image actions of the last seven days.
SELECT 'L03_imaging_actions' AS check_id, action, count(*) AS n,
       to_char(max(created_at), 'MM-DD HH24:MI') AS latest
FROM audit_log
WHERE action LIKE 'imaging%' AND created_at > now() - interval '7 days'
GROUP BY action
ORDER BY action;

-- =============================================================================
-- End. Expected: n = 0 for every [BUG] check.
-- =============================================================================
