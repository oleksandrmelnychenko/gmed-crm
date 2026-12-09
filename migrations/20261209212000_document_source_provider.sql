-- Link uploaded/edited documents to a catalog provider ("Откуда документ" / "Quelle: Institution")
-- while keeping `source_institution` populated for search, PDFs, and manual entries.

ALTER TABLE documents
    ADD COLUMN IF NOT EXISTS source_provider_id UUID REFERENCES providers(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_documents_source_provider_id
    ON documents(source_provider_id)
    WHERE source_provider_id IS NOT NULL;
