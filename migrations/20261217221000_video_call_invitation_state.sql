-- Keep the outcome of the latest invitation independent of past attendance.
ALTER TABLE video_call_participants
    ADD COLUMN return_invited boolean NOT NULL DEFAULT false,
    ADD COLUMN busy boolean NOT NULL DEFAULT false,
    ADD COLUMN joining_until timestamptz;

CREATE INDEX video_call_joining ON video_call_participants(user_id, joining_until)
    WHERE joining_until IS NOT NULL;
