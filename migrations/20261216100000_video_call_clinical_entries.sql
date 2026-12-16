-- What was put into the patient's medical record during or after a video call.
-- The record keeps its own text; this row says which call it came from. The
-- copy is encrypted like the call notes and goes with the call.
CREATE TABLE video_call_clinical_entries (
    id UUID PRIMARY KEY,
    call_id UUID NOT NULL REFERENCES video_calls(id) ON DELETE CASCADE,
    target TEXT NOT NULL CHECK (target IN (
        'complaints', 'anamnese_aktuelle', 'anamnese_vorgeschichte', 'anamnese_vegetative',
        'anamnese_sozial', 'anamnese_familie', 'diagnosis'
    )),
    text_ciphertext BYTEA NOT NULL,
    text_nonce BYTEA NOT NULL,
    text_key_id TEXT NOT NULL,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_video_call_clinical_entries_call
    ON video_call_clinical_entries (call_id, created_at);
