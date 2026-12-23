-- One file may hold a whole film (ultrasound, angiography): how many pictures it
-- has. NULL: stored before this was read; filled when the study is opened.
ALTER TABLE imaging_instances
    ADD COLUMN IF NOT EXISTS frame_count INTEGER CHECK (frame_count > 0);
