-- A removal edits an existing message. Its own cursor lets an open chat
-- learn about removals even for files far above the newest page.
ALTER TABLE video_call_chat_messages
    ADD COLUMN attachment_deleted_rev bigint,
    ADD CONSTRAINT video_chat_attachment_deleted CHECK (
        attachment_deleted_rev IS NULL OR (attachment_deleted_rev > 0 AND attachment_size IS NULL)
    );

CREATE UNIQUE INDEX video_chat_attachment_removals
    ON video_call_chat_messages (call_id, attachment_deleted_rev)
    WHERE attachment_deleted_rev IS NOT NULL;
