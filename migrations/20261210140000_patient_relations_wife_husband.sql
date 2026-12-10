-- Client list 2026-12-10: «Beziehungstyp: Ehefrau / Ehemann hinzufügen».
-- `spouse` stays for the rows that have it and for staff who do not name the
-- side; `wife` / `husband` name it.
ALTER TABLE patient_relations DROP CONSTRAINT patient_relations_relation_type_check;
ALTER TABLE patient_relations ADD CONSTRAINT patient_relations_relation_type_check
    CHECK (relation_type IN ('spouse', 'wife', 'husband', 'parent', 'mother', 'father', 'child',
                            'sibling', 'relative', 'guardian', 'ward', 'caregiver', 'friend',
                            'other'));
