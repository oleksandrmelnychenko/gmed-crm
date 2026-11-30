-- Under the custody "one parent alone" staff name the parent who keeps it
-- (QA 2026-11-30, B-3): before, the parent listed first (the oldest login,
-- else the first contact) became the sole custodian without a choice.
-- NULL keeps that rule (custody stated in the cabinet, older statements).
ALTER TABLE lead_gwg_declarations
    ADD COLUMN IF NOT EXISTS sole_custodian_contact_id UUID;

COMMENT ON COLUMN lead_gwg_declarations.sole_custodian_contact_id IS
    'Trusted contact id of the parent who alone has custody (custody = sole_parent), as staff chose it; NULL: the first parent.';
