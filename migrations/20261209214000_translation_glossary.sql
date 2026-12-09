-- Dynamic admin-managed medical translation glossary overrides merged on top
-- of the bundled static MT glossary rules (`rules/mt_glossary.json`).
CREATE TABLE IF NOT EXISTS translation_glossary_terms (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    entry_kind TEXT NOT NULL CHECK (entry_kind IN ('term', 'abbreviation', 'heading', 'rewrite')),
    source_language TEXT NOT NULL DEFAULT 'de' CHECK (source_language IN ('de', 'ru', 'uk', 'en', 'es')),
    target_language TEXT CHECK (target_language IS NULL OR target_language IN ('de', 'ru', 'uk', 'en', 'es')),
    source_text TEXT NOT NULL CHECK (length(btrim(source_text)) BETWEEN 1 AND 256),
    target_text TEXT NOT NULL CHECK (length(btrim(target_text)) BETWEEN 1 AND 512),
    case_sensitive BOOLEAN NOT NULL DEFAULT false,
    is_active BOOLEAN NOT NULL DEFAULT true,
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 500),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT translation_glossary_terms_target_language_required
        CHECK (entry_kind IN ('abbreviation', 'rewrite') OR target_language IS NOT NULL)
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_translation_glossary_terms_unique
    ON translation_glossary_terms (
        entry_kind,
        source_language,
        COALESCE(target_language, ''),
        lower(btrim(source_text))
    );

CREATE INDEX IF NOT EXISTS idx_translation_glossary_terms_active
    ON translation_glossary_terms (is_active, entry_kind, source_language, target_language);

DROP TRIGGER IF EXISTS set_updated_at_translation_glossary_terms ON translation_glossary_terms;
CREATE TRIGGER set_updated_at_translation_glossary_terms
    BEFORE UPDATE ON translation_glossary_terms
    FOR EACH ROW
    EXECUTE FUNCTION trigger_set_updated_at();

COMMENT ON TABLE translation_glossary_terms IS
    'Staff-managed medical translation glossary overrides (terms, abbreviations, headings, rewrites) merged on top of static MT rules.';
