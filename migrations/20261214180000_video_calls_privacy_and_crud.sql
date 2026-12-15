-- Video calls privacy hardening (E2EE media keys, session-family binding),
-- explicit per-participant recording consent (§ 201 StGB / DSGVO Art. 9),
-- encrypted call titles/notes, and encrypted recording metadata.

ALTER TABLE video_calls
    ADD COLUMN IF NOT EXISTS e2ee_key_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS e2ee_key_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS e2ee_key_id TEXT,
    ADD COLUMN IF NOT EXISTS title_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS title_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS title_key_id TEXT,
    ADD COLUMN IF NOT EXISTS notes_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS notes_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS notes_key_id TEXT,
    ADD COLUMN IF NOT EXISTS notes_updated_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS notes_updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS recording_requested_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS recording_requested_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_video_calls_open_creator
    ON video_calls (created_by)
    WHERE ended_at IS NULL;

ALTER TABLE video_call_participants
    ADD COLUMN IF NOT EXISTS session_family_id UUID,
    ADD COLUMN IF NOT EXISTS recording_consent TEXT CHECK (
        recording_consent IS NULL OR recording_consent IN ('granted', 'declined')
    ),
    ADD COLUMN IF NOT EXISTS recording_consent_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_video_call_participants_family
    ON video_call_participants (session_family_id)
    WHERE session_family_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS video_call_recordings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    call_id UUID NOT NULL REFERENCES video_calls(id) ON DELETE CASCADE,
    recorded_by UUID REFERENCES users(id) ON DELETE SET NULL,
    storage_key TEXT NOT NULL UNIQUE,
    mime_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL CHECK (size_bytes > 0),
    duration_seconds INTEGER CHECK (duration_seconds IS NULL OR duration_seconds >= 0),
    sha256_hex TEXT NOT NULL,
    encryption_key_id TEXT NOT NULL,
    consent_snapshot JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_video_call_recordings_call
    ON video_call_recordings (call_id, created_at DESC);
