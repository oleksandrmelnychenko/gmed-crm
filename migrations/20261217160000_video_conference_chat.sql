-- One thread per conference. Invitations and join tokens do not grant membership.
-- Use database time for the visibility boundary, not a delayed LiveKit event's time.
ALTER TABLE video_call_participants
    ADD COLUMN chat_joined_at timestamptz,
    ADD COLUMN chat_read_seq bigint NOT NULL DEFAULT 0;

-- Include actual attendees of conferences in progress at deployment.
UPDATE video_call_participants p
SET chat_joined_at = now()
FROM video_calls c
WHERE c.id = p.call_id AND c.ended_at IS NULL
  AND EXISTS (SELECT 1 FROM video_call_presence v WHERE v.call_id = p.call_id AND v.user_id = p.user_id);

CREATE TABLE video_call_chat_messages (
    seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    call_id uuid NOT NULL,
    sender_id uuid NOT NULL,
    client_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    ciphertext bytea NOT NULL,
    nonce bytea NOT NULL,
    key_id text NOT NULL,
    FOREIGN KEY (call_id, sender_id) REFERENCES video_call_participants(call_id, user_id) ON DELETE CASCADE,
    UNIQUE (call_id, sender_id, client_id)
);
CREATE INDEX video_call_chat_history ON video_call_chat_messages (call_id, seq DESC);
