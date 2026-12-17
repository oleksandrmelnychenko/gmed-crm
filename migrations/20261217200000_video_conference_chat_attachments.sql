-- The filename is encrypted with the caption. The body is only fetched on
-- explicit download, and inherits the message's lifetime and deletion rules.
ALTER TABLE video_call_chat_messages
    ADD COLUMN attachment_size bigint,
    ADD COLUMN attachment_ciphertext bytea,
    ADD COLUMN attachment_nonce bytea,
    ADD COLUMN attachment_key_id text,
    ADD CONSTRAINT video_call_chat_attachment_complete CHECK (
        (attachment_size IS NULL AND attachment_ciphertext IS NULL
          AND attachment_nonce IS NULL AND attachment_key_id IS NULL)
        OR (attachment_size IS NOT NULL AND attachment_size BETWEEN 1 AND 20971520
          AND attachment_ciphertext IS NOT NULL AND attachment_nonce IS NOT NULL
          AND attachment_key_id IS NOT NULL)
    );

CREATE INDEX video_call_chat_attachment_usage ON video_call_chat_messages (sender_id)
    INCLUDE (attachment_size) WHERE attachment_size IS NOT NULL;

CREATE VIEW chat_attachment_sizes AS
    SELECT from_user AS sender_id, attachment_size
      FROM direct_messages WHERE attachment_key IS NOT NULL
    UNION ALL
    SELECT sender_id, attachment_size FROM video_call_chat_messages WHERE attachment_size IS NOT NULL;
