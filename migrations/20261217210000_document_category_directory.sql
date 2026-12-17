-- Document categories become a directory the office maintains itself, next to
-- the specializations (owner 2026-12-17).
--
-- The names the screens showed so far came from the program text; they move
-- into the table, so that a renamed category is renamed everywhere.

ALTER TABLE ref_document_categories
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'system'
        CHECK (origin IN ('system', 'legacy', 'custom'));

COMMENT ON COLUMN ref_document_categories.origin IS
    'system: shipped, the program refers to its key, never deleted; legacy: duplicate kept for old documents; custom: added by the office.';

UPDATE ref_document_categories
   SET origin = 'legacy'
 WHERE id IN ('lab_analysis', 'medical_report', 'conclusion')
   AND NOT selectable;

UPDATE ref_document_categories category
   SET name_de = shown.name_de, name_ru = shown.name_ru
  FROM (VALUES
    ('lab_analysis', 'Labor / Analyse', 'Лаборатория / анализ'),
    ('medical_report', 'Arztbericht', 'Медицинский отчёт'),
    ('administrative', 'Administrativ', 'Административное'),
    ('official', 'Amtlich / behördlich', 'Официальные / ведомственные'),
    ('finance', 'Finanzen', 'Финансы'),
    ('medical', 'Medizinisch', 'Медицинское'),
    ('personal', 'Persönliche Dokumente', 'Личные документы'),
    ('translation', 'Übersetzung', 'Перевод'),
    ('other', 'Sonstige', 'Прочее'),
    ('clinic_correspondence', 'Klinikkorrespondenz', 'Переписка с клиникой'),
    ('clinic_form', 'Klinikformular', 'Форма клиники'),
    ('contract', 'Vertrag', 'Договор'),
    ('administrative_single_order', 'Einzelauftrag', 'Документ заказа'),
    ('administrative_appointment_confirmation', 'Terminbestätigung', 'Подтверждение записи'),
    ('consent', 'Einwilligung', 'Согласие'),
    ('generated', 'Generiert', 'Сгенерировано'),
    ('conclusion', 'Ärztlicher Abschluss / Befund', 'Заключение / результат'),
    ('official_authority', 'Behörde / Amt', 'Орган власти / ведомство'),
    ('official_departmental', 'Behördliche Abteilung', 'Ведомственный документ'),
    ('visa_invitation_letter', 'Einladungsschreiben (Visum)', 'Приглашение для визы'),
    ('finance_general', 'Finanzdokument', 'Финансовый документ'),
    ('finance_cost_coverage', 'Kostenübernahme', 'Заявление о принятии расходов'),
    ('finance_cost_estimate', 'Kostenschätzung', 'Предварительный расчёт расходов'),
    ('invoice', 'Rechnung', 'Счёт'),
    ('finance_payment_proof', 'Zahlungsnachweis', 'Подтверждение оплаты'),
    ('insurance', 'Versicherung', 'Страхование'),
    ('medical_arztbrief', 'Arztbrief', 'Врачебное письмо'),
    ('medical_schreiben', 'Schreiben', 'Письмо'),
    ('medical_ueberweisung', 'Überweisung', 'Направление'),
    ('medical_radiology_report', 'Radiologischer Befund', 'Заключение радиолога'),
    ('medical_sonography', 'Sonographie', 'УЗИ'),
    ('medical_ct', 'CT', 'КТ'),
    ('medical_mrt', 'MRT', 'МРТ'),
    ('medical_roentgen', 'Röntgen', 'Рентген'),
    ('medical_pet_ct', 'PET-CT', 'ПЭТ-КТ'),
    ('medical_entlassungsbrief', 'Entlassungsbrief', 'Выписной эпикриз'),
    ('medical_operationsbericht', 'Operationsbericht', 'Протокол операции'),
    ('treatment_plan', 'Untersuchungsplan', 'Программа медицинских обследований'),
    ('medical_therapy_protocol', 'Therapieprotokoll', 'Протокол терапии'),
    ('medical_prescription', 'Rezept', 'Рецепт'),
    ('medical_vaccination_record', 'Impfpass', 'Прививочный сертификат'),
    ('medical_lab_results', 'Laborbefund', 'Результаты анализов'),
    ('medication_summary', 'Medikationsplan', 'Медикаментозный план'),
    ('identity', 'Identität', 'Удостоверение личности'),
    ('personal_passport', 'Reisepass', 'Паспорт'),
    ('personal_residence_permit', 'Aufenthaltstitel', 'Вид на жительство'),
    ('personal_birth_certificate', 'Geburtsurkunde', 'Свидетельство о рождении'),
    ('portal_upload', 'Portaldatei', 'Загрузка из портала'),
    ('medical_befund', 'Befund', 'Заключение'),
    ('medical_bericht', 'Bericht', 'Медицинский отчёт')
  ) AS shown(id, name_de, name_ru)
 WHERE category.id = shown.id
   AND category.specialization_id IS NULL
   AND category.replaced_by IS NULL;
