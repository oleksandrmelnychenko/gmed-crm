-- A recording request that a colleague ended or replaced after the requester
-- had left the call. The requester's file may still be on its way, so the
-- consents are kept as they were at that moment: [{user_id, role, consent,
-- consented_at}]. A later withdrawal by one of these people deletes the row.
CREATE TABLE video_call_ended_recording_requests (
    call_id UUID NOT NULL REFERENCES video_calls(id) ON DELETE CASCADE,
    requested_by UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    requested_at TIMESTAMPTZ NOT NULL,
    consents JSONB NOT NULL,
    ended_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (call_id, requested_by, requested_at)
);
