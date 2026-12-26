-- Imaging studies get a trash and a space saver.
-- Trash: a study put there disappears from every list and from the patient's cabinet,
-- keeps its files and can be put back; deleting it for good is a separate step.
-- Archive: the files of a study are packed without loss on request. stored_bytes /
-- stored_size say what the files take on disk afterwards (NULL: stored as uploaded).
-- compression_state: 'running' while packing, 'done' in the archive (not opened until
-- unpacked), 'unpacking' on the way back, NULL as uploaded.

ALTER TABLE imaging_studies
    ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS deleted_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS stored_bytes BIGINT CHECK (stored_bytes >= 0),
    ADD COLUMN IF NOT EXISTS compression_state TEXT
        CHECK (compression_state IN ('running', 'done', 'unpacking')),
    ADD COLUMN IF NOT EXISTS compressed_at TIMESTAMPTZ;

ALTER TABLE imaging_instances
    ADD COLUMN IF NOT EXISTS stored_size BIGINT CHECK (stored_size >= 0);
