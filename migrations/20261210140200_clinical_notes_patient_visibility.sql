-- Client list 2026-12-10: «Hinweise bei Diagnosen und Medikamenten. Mit
-- Auswahl, ob der Patient es im Portal sieht».
--
-- A diagnosis keeps its note; the note is shown to the patient only when staff
-- mark it so. A medication gets a note of its own beside the BMP «Hinweis»,
-- with the same mark. Without the mark a note stays with staff.
ALTER TABLE patient_diagnoses
    ADD COLUMN note_visible_to_patient BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE patient_medications
    ADD COLUMN note TEXT,
    ADD COLUMN note_visible_to_patient BOOLEAN NOT NULL DEFAULT false;
