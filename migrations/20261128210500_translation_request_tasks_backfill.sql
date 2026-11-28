-- The translation requests patients sent from the portal before
-- 20261128210000 and that are still open get their task: assigned to the
-- patient's manager (the earliest active assignment), else to a CEO assigned
-- to the patient, else to the first CEO. The assignee is also the author: a
-- patient never authors an internal task.

INSERT INTO tasks (
    title, description, assigned_to, assigned_by, patient_id,
    source_translation_request_id
)
SELECT left(
           'Übersetzung angefragt: '
               || COALESCE(NULLIF(btrim(document.auto_name), ''), document.original_filename, ''),
           200
       ) || ' (' || upper(request.requested_language) || ')',
       'Anfrage aus dem Patientenportal: Übersetzung des Dokuments ins '
           || upper(request.requested_language)
           || E'.\n\nAnfrage öffnen: /documents/translation-requests',
       assignee.id,
       assignee.id,
       request.patient_id,
       request.id
FROM document_translation_requests request
JOIN documents document ON document.id = request.document_id
JOIN LATERAL (
    SELECT candidate.id
    FROM (
        SELECT manager.id, 0 AS priority, assignment.assigned_at AS since
        FROM patient_assignments assignment
        JOIN users manager ON manager.id = assignment.user_id
        WHERE assignment.patient_id = request.patient_id
          AND assignment.revoked_at IS NULL
          AND manager.is_active = true
          AND manager.role = 'patient_manager'
        UNION ALL
        SELECT assigned_ceo.id, 1 AS priority, assignment.assigned_at AS since
        FROM patient_assignments assignment
        JOIN users assigned_ceo ON assigned_ceo.id = assignment.user_id
        WHERE assignment.patient_id = request.patient_id
          AND assignment.revoked_at IS NULL
          AND assigned_ceo.is_active = true
          AND assigned_ceo.role = 'ceo'
        UNION ALL
        SELECT ceo.id, 2 AS priority, ceo.created_at AS since
        FROM users ceo
        WHERE ceo.is_active = true AND ceo.role = 'ceo'
    ) candidate
    ORDER BY candidate.priority, candidate.since, candidate.id
    LIMIT 1
) assignee ON true
WHERE request.request_source = 'patient_portal'
  AND request.status IN ('pending', 'in_progress')
  AND request.patient_id IS NOT NULL
  AND NOT EXISTS (
      SELECT 1 FROM tasks existing
      WHERE existing.source_translation_request_id = request.id
  );
