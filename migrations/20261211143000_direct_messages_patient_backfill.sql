-- Security review 2026-12-11, F-017 / F-020: chat history, previews, files and
-- the Art. 15 export of a patient-scoped conversation are bound to the
-- message's patient (`direct_messages.patient_id`). Messages written before
-- the column existed (20261129140000) carry no patient; the server no longer
-- shows such a message in a patient-scoped conversation, so a parent with
-- access to one child never sees what was written about another child.
--
-- Here the patient is filled in where it follows unambiguously: the portal
-- participant of the message (role `patient`, the other side staff) has ever
-- been linked to exactly one patient record — every `patient_assignments`
-- row counts, an ended one too, so the history of a revoked sibling is never
-- attributed to the remaining child. Every other untagged message stays
-- untagged and hidden from the patient-scoped views; staff among themselves
-- are not concerned (their messages never carry a patient).
--
-- Only `direct_messages.patient_id` (NULL before) and the derived
-- `user_notifications.patient_id` of the message notifications change; no
-- audit table is touched. Idempotent: a second run finds nothing to fill.

WITH single_patient_logins AS (
    SELECT pa.user_id, (array_agg(DISTINCT pa.patient_id))[1] AS patient_id
    FROM patient_assignments pa
    JOIN users u ON u.id = pa.user_id AND u.role = 'patient'
    GROUP BY pa.user_id
    HAVING count(DISTINCT pa.patient_id) = 1
),
attributable AS (
    SELECT dm.id, logins.patient_id
    FROM direct_messages dm
    JOIN users sender ON sender.id = dm.from_user
    JOIN users recipient ON recipient.id = dm.to_user
    JOIN single_patient_logins logins
      ON logins.user_id = CASE
             WHEN sender.role = 'patient' THEN dm.from_user
             ELSE dm.to_user
         END
    JOIN patients p ON p.id = logins.patient_id
    WHERE dm.patient_id IS NULL
      AND ((sender.role = 'patient') <> (recipient.role = 'patient'))
)
UPDATE direct_messages dm
SET patient_id = attributable.patient_id
FROM attributable
WHERE dm.id = attributable.id
  AND dm.patient_id IS NULL;

-- The notifications of those messages take the same patient (the insert
-- trigger `user_notifications_fill_patient_id` copied NULL at the time).
UPDATE user_notifications n
SET patient_id = dm.patient_id
FROM direct_messages dm
WHERE dm.id = n.source_message_id
  AND n.patient_id IS NULL
  AND dm.patient_id IS NOT NULL;
