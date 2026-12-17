-- Staff notes are private to one account and one call, including in CEO history.
CREATE TABLE video_call_personal_notes (
    call_id UUID NOT NULL REFERENCES video_calls(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    notes_ciphertext BYTEA NOT NULL,
    notes_nonce BYTEA NOT NULL,
    notes_key_id TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    legacy_aad BOOLEAN NOT NULL DEFAULT false,
    PRIMARY KEY (call_id, user_id)
);

-- Title edits also set video_calls.notes_updated_by. Only move old ciphertext
-- with a single, auditable note author. Mixed or unattributable shared notes
-- stay sealed on the original call and are not served as anyone's private text.
WITH authors AS (
    SELECT a.entity_id AS call_id, (array_agg(a.user_id))[1] AS user_id,
           max(a.created_at) AS updated_at
    FROM audit_log a
    JOIN video_calls c ON c.id = a.entity_id AND c.notes_ciphertext IS NOT NULL
    WHERE a.entity_type = 'video_call' AND a.action = 'video_call_updated'
      AND a.context->'changed_fields' ? 'notes'
    GROUP BY a.entity_id
    HAVING count(DISTINCT a.user_id) = 1 AND count(*) = count(a.user_id)
), moved AS (
    INSERT INTO video_call_personal_notes
        (call_id, user_id, notes_ciphertext, notes_nonce, notes_key_id, updated_at, legacy_aad)
    SELECT c.id, a.user_id, c.notes_ciphertext, c.notes_nonce, c.notes_key_id, a.updated_at, true
    FROM authors a
    JOIN users u ON u.id = a.user_id
    JOIN video_calls c ON c.id = a.call_id
    WHERE c.notes_nonce IS NOT NULL AND c.notes_key_id IS NOT NULL
    RETURNING call_id
)
UPDATE video_calls SET notes_ciphertext = NULL, notes_nonce = NULL, notes_key_id = NULL,
                       notes_updated_at = NULL, notes_updated_by = NULL
WHERE id IN (SELECT call_id FROM moved);
