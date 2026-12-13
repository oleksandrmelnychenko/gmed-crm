-- Video calls (spec 2026-12-13-video-calls-design.md): the GMED backend owns
-- the calls; the media server only knows a random room name and user ids.
-- The tables only add; nothing that exists changes. User and patient keys
-- cascade or null on purpose: a call row must never block an erasure.

CREATE TABLE IF NOT EXISTS video_calls (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    -- `gmed-` + 32 random hex characters; never sent to the browser outside
    -- the join token.
    room_name TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('direct', 'appointment')),
    patient_id UUID REFERENCES patients(id) ON DELETE CASCADE,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    staff_joined_at TIMESTAMPTZ,
    ended_at TIMESTAMPTZ,
    end_reason TEXT CHECK (
        end_reason IS NULL OR end_reason IN (
            'completed',
            'ended_by_staff',
            'staff_left',
            'missed',
            'declined',
            'timeout',
            'appointment_changed'
        )
    ),
    CONSTRAINT video_calls_end_state_chk CHECK ((ended_at IS NULL) = (end_reason IS NULL))
);

CREATE INDEX IF NOT EXISTS idx_video_calls_open
    ON video_calls (created_at)
    WHERE ended_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_video_calls_patient
    ON video_calls (patient_id);

CREATE TABLE IF NOT EXISTS video_call_participants (
    call_id UUID NOT NULL REFERENCES video_calls(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    invited_by UUID REFERENCES users(id) ON DELETE SET NULL,
    invited_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    declined_at TIMESTAMPTZ,
    invite_email_sent_at TIMESTAMPTZ,
    PRIMARY KEY (call_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_video_call_participants_user
    ON video_call_participants (user_id);

-- One row per connection, not per person: a person is «present» while any of
-- their rows is open. `session_id` is the media server's participant sid.
CREATE TABLE IF NOT EXISTS video_call_presence (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    call_id UUID NOT NULL REFERENCES video_calls(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    session_id TEXT NOT NULL,
    joined_at TIMESTAMPTZ NOT NULL,
    left_at TIMESTAMPTZ,
    CONSTRAINT video_call_presence_session_uq UNIQUE (call_id, session_id)
);

CREATE INDEX IF NOT EXISTS idx_video_call_presence_open
    ON video_call_presence (call_id, user_id)
    WHERE left_at IS NULL;
