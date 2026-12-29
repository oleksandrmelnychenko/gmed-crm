import type { PatientLabResult } from "../../../model/detail-resource-types";
import {
  Activity,
  ClipboardList,
  FlaskConical,
  HeartPulse,
  Lightbulb,
  Pill,
  Stethoscope,
  type LucideIcon,
} from "lucide-react";

import { formatAppDateTime } from "@/lib/app-time-zone";
import type {
  ClinicalDocumentImport,
  ClinicalDocumentImportCandidate,
  ClinicalDocumentImportStatus,
  ClinicalDocumentImportSummary,
  ClinicalDocumentImportTarget,
} from "@/pages/patients/data/clinical-document-import";
import {
  deriveClinicalImportSourceCountry,
  type VitalImportValidationIssue,
} from "@/pages/patients/data/clinical-document-import-payloads";
import {
  medicationCandidateReviewDecision,
  setMedicationCandidateReviewDecision,
} from "@/pages/patients/data/medication-document-import";
import type { ConstructorFields } from "../../../data/clinical-import-constructor";

export type ApplyResult = Record<string, number>;
export type BuilderTab = "all" | "source" | ClinicalDocumentImportTarget;
export type Bilingual = (ru: string, de: string) => string;
export type MedicationReviewDisposition = "blocked" | "ready";

export type ConstructorDraftState = {
  key: string;
  target: ClinicalDocumentImportTarget;
  anchor: "source" | ClinicalDocumentImportTarget;
  fields: ConstructorFields;
  sourcePage: number | null;
  sourceText: string;
};

export type PreviewState = {
  url: string;
  contentType: string;
  pdfData?: ArrayBuffer;
};

export const CREATE_NEW_MEDICATION_SERIES = "__create_new_medication_series__";

export const MAX_IMPORT_FILE_BYTES = 25 * 1024 * 1024;
export const IMPORT_MIME_TYPES = new Set(["application/pdf", "image/png", "image/jpeg"]);
export const IMPORT_POLL_BASE_DELAY_MS = 1_800;
export const IMPORT_POLL_MAX_DELAY_MS = 15_000;
export const IMPORT_HISTORY_POLL_DELAY_MS = 4_000;
export const IMPORT_QUEUED_HINT_AFTER_MS = 2 * 60_000;

export function clinicalImportWaitsTooLong(
  documentImport: Pick<ClinicalDocumentImport, "status" | "created_at"> | null,
  now = Date.now(),
): boolean {
  if (documentImport?.status !== "queued") return false;
  const created = Date.parse(documentImport.created_at);
  return Number.isFinite(created) && now - created >= IMPORT_QUEUED_HINT_AFTER_MS;
}

export const builderTabClassName = "h-9 min-w-0 shrink-0 rounded-md px-3 text-xs sm:h-8";

export type ExistingClinicalImportItem = {
  id: string;
  primary: string;
  secondary?: string | null;
  medicationSeriesId?: string | null;
  medicationIdentity?: string | null;
  labResult?: PatientLabResult;
};

export type ExistingClinicalImportItems = Record<
  ClinicalDocumentImportTarget,
  ExistingClinicalImportItem[]
>;

export const targetOrder: ClinicalDocumentImportTarget[] = [
  "diagnosis",
  "anamnesis",
  "medication",
  "examination",
  "lab_result",
  "vital",
  "recommendation",
];

export const targetLabels: Record<ClinicalDocumentImportTarget, { ru: string; de: string }> = {
  diagnosis: { ru: "Диагнозы", de: "Diagnosen" },
  anamnesis: { ru: "Анамнез", de: "Anamnese" },
  medication: { ru: "Медикаменты", de: "Medikation" },
  examination: { ru: "Обследования", de: "Befunde" },
  lab_result: { ru: "Анализы", de: "Laborwerte" },
  vital: { ru: "Показатели", de: "Vitalwerte" },
  recommendation: { ru: "Рекомендации", de: "Empfehlungen" },
};

export const targetIcons: Record<ClinicalDocumentImportTarget, LucideIcon> = {
  diagnosis: Stethoscope,
  anamnesis: ClipboardList,
  medication: Pill,
  examination: Activity,
  lab_result: FlaskConical,
  vital: HeartPulse,
  recommendation: Lightbulb,
};

export const targetTone: Record<ClinicalDocumentImportTarget, string> = {
  diagnosis: "border-rose-200 bg-rose-50 text-rose-700",
  anamnesis: "border-violet-200 bg-violet-50 text-violet-700",
  medication: "border-sky-200 bg-sky-50 text-sky-700",
  examination: "border-amber-200 bg-amber-50 text-amber-800",
  lab_result: "border-cyan-200 bg-cyan-50 text-cyan-800",
  vital: "border-pink-200 bg-pink-50 text-pink-800",
  recommendation: "border-emerald-200 bg-emerald-50 text-emerald-700",
};

export const targetCardTone: Record<ClinicalDocumentImportTarget, string> = {
  diagnosis: "border-border/80 bg-card",
  anamnesis: "border-border/80 bg-card",
  medication: "border-border/80 bg-card",
  examination: "border-border/80 bg-card",
  lab_result: "border-border/80 bg-card",
  vital: "border-border/80 bg-card",
  recommendation: "border-border/80 bg-card",
};

export function localizedLabNumber(value: string): number | null {
  const compact = value.trim().replace(/\s/g, "");
  if (!compact) return null;
  const normalized = compact.includes(",")
    ? compact.replace(/\./g, "").replace(",", ".")
    : compact;
  const parsed = Number(normalized);
  return Number.isFinite(parsed) ? parsed : null;
}

export function autosizeCandidateTextArea(element: HTMLTextAreaElement | null) {
  if (!element) return;
  element.style.height = "auto";
  element.style.height = `${element.scrollHeight}px`;
}

export function labCandidateDisplay(normalized: Record<string, unknown>): string {
  const analyte = typeof normalized.analyte_name === "string" ? normalized.analyte_name.trim() : "";
  const result = typeof normalized.result_text === "string" ? normalized.result_text.trim() : "";
  const unit = typeof normalized.unit === "string" ? normalized.unit.trim() : "";
  const reference = typeof normalized.reference_text === "string" ? normalized.reference_text.trim() : "";
  return `${analyte}: ${result}${unit ? ` ${unit}` : ""}${reference ? ` (Referenz: ${reference})` : ""}`.trim();
}

export const reviewReasonLabels: Record<string, { ru: string; de: string }> = {
  english_source_requires_review: { ru: "Английский оригинал: проверьте смысл и перевод", de: "Englisches Original: Bedeutung und Übersetzung prüfen" },
  finding_is_not_an_active_diagnosis: { ru: "Нормальный или улучшенный показатель: сохранён как результат обследования", de: "Normaler oder verbesserter Wert: als Befund erfasst" },
  medication_brand_without_active_ingredient: {
    ru: "В документе есть торговое название, но ACT-значение нужно указать вручную",
    de: "Handelsname erkannt, ACT-Bedeutung muss manuell ergänzt werden",
  },
  active_ingredient_requires_confirmation: {
    ru: "Укажите и проверьте ACT-значение",
    de: "ACT-Bedeutung ergänzen und prüfen",
  },
  medication_name_requires_confirmation: {
    ru: "Не удалось надёжно определить название препарата",
    de: "Arzneimittelname konnte nicht sicher bestimmt werden",
  },
  medication_lifecycle_change_requires_confirmation: {
    ru: "Изменение статуса препарата нужно подтвердить вручную",
    de: "Änderung des Medikationsstatus manuell bestätigen",
  },
  hold_end_requires_confirmation: {
    ru: "Проверьте дату завершения паузы",
    de: "Ende der Einnahmepause prüfen",
  },
  conflicting_medication_status: {
    ru: "В документе найдены противоречивые статусы препарата",
    de: "Im Dokument wurden widersprüchliche Medikationsstatus erkannt",
  },
  pzn_requires_confirmation: {
    ru: "Проверьте распознанный PZN",
    de: "Erkannte PZN prüfen",
  },
  dose_schedule_requires_confirmation: {
    ru: "Проверьте распознанную схему дозирования",
    de: "Erkanntes Dosierschema prüfen",
  },
  dose_time_requires_confirmation: {
    ru: "Проверьте время и кратность приёма",
    de: "Einnahmezeiten und Häufigkeit prüfen",
  },
  atc_requires_confirmation: {
    ru: "Проверьте распознанный код ATC",
    de: "Erkannten ATC-Code prüfen",
  },
  medication_active_ingredient_requires_confirmation: {
    ru: "Проверьте ACT-значение по оригиналу документа",
    de: "ACT-Bedeutung mit dem Originaldokument abgleichen",
  },
  medication_regimen_requires_confirmation: {
    ru: "Проверьте дозировку и схему приёма",
    de: "Dosierung und Einnahmeschema prüfen",
  },
  medication_status_requires_confirmation: {
    ru: "Проверьте статус и даты приёма",
    de: "Status und Einnahmedaten prüfen",
  },
  medication_row_without_dose_or_schedule: {
    ru: "Нет дозы и схемы приёма — возможно, это примечание, а не препарат",
    de: "Weder Dosis noch Schema — eventuell ein Hinweis statt eines Medikaments",
  },
  medication_active_status_requires_confirmation: {
    ru: "Подтвердите, что медикамент активен",
    de: "Bestätigen Sie, dass die Medikation aktiv ist",
  },
  planned_medication_requires_confirmation: {
    ru: "Подтвердите запланированный статус медикамента",
    de: "Geplanten Medikationsstatus bestätigen",
  },
  medication_country_requires_confirmation: {
    ru: "Проверьте страну происхождения препарата",
    de: "Ursprungsland des Arzneimittels prüfen",
  },
  source_date_requires_confirmation: {
    ru: "Проверьте дату документа или дату вступления схемы в силу",
    de: "Dokument- bzw. Wirksamkeitsdatum des Schemas prüfen",
  },
  laboratory_date_requires_confirmation: {
    ru: "Проверьте и укажите дату лабораторного исследования",
    de: "Datum der Laboruntersuchung prüfen und ergänzen",
  },
  suspected_diagnosis_requires_confirmation: {
    ru: "Подозрение — требуется подтверждение",
    de: "Verdacht – Bestätigung erforderlich",
  },
  rule_out_is_not_an_active_diagnosis: {
    ru: "Цель исключения — не активный диагноз",
    de: "Ausschlussziel – keine aktive Diagnose",
  },
  negative_statement_is_not_an_active_diagnosis: {
    ru: "Отрицательный результат — не диагноз",
    de: "Negativer Befund – keine Diagnose",
  },
  low_ocr_confidence: {
    ru: "OCR распознал фрагмент неуверенно",
    de: "OCR-Fragment mit niedriger Konfidenz",
  },
  low_extraction_quality: {
    ru: "Качество исходного текста требует проверки",
    de: "Qualität des Quelltexts erfordert Prüfung",
  },
  extraction_quality_unavailable: {
    ru: "Качество фрагмента не удалось оценить",
    de: "Fragmentqualität konnte nicht bewertet werden",
  },
  incomplete_document_extraction: {
    ru: "OCR обработал не все страницы документа",
    de: "OCR hat nicht alle Dokumentseiten verarbeitet",
  },
};

export const semanticLabels: Record<string, { ru: string; de: string }> = {
  suspected: { ru: "Подозрение", de: "Verdacht" },
  negated: { ru: "Отрицательный результат", de: "Negativer Befund" },
  rule_out: { ru: "Исключение", de: "Ausschluss" },
  diagnostic_intent: { ru: "Цель обследования", de: "Untersuchungsziel" },
  negative_finding: { ru: "Отрицательный результат", de: "Negativer Befund" },
  personal_history: { ru: "Перенесённое состояние", de: "Eigenanamnese" },
  family_history: { ru: "Семейный анамнез", de: "Familienanamnese" },
};

export const draftWarningLabels: Record<string, { ru: string; de: string }> = {
  "English source text requires review; the original clinical facts have not been translated.": {
    ru: "Клинические данные извлечены из английского оригинала. Перед добавлением в карту проверьте каждую запись и её перевод.",
    de: "Klinische Angaben wurden aus dem englischen Original extrahiert. Jeden Eintrag und seine Übersetzung vor der Übernahme prüfen.",
  },
  "Administrative cost estimate recognized; no clinical facts were proposed.": {
    ru: "Распознан административный расчёт стоимости. Клинические данные не предлагаются.",
    de: "Administrative Kostenschätzung erkannt. Es werden keine klinischen Daten vorgeschlagen.",
  },
  "No supported clinical sections were recognized; manual review is required.": {
    ru: "Поддерживаемые клинические разделы не найдены. Требуется ручная проверка.",
    de: "Keine unterstützten klinischen Abschnitte erkannt. Manuelle Prüfung erforderlich.",
  },
  "Low-confidence OCR evidence requires manual review.": {
    ru: "Часть OCR-текста распознана неуверенно и требует ручной сверки с документом.",
    de: "Ein Teil des OCR-Texts hat niedrige Konfidenz und muss mit dem Dokument geprüft werden.",
  },
  "OCR did not finish for every page; all proposed clinical facts require manual review.": {
    ru: "OCR обработал не все страницы. Все предложенные клинические данные необходимо сверить с документом вручную.",
    de: "OCR hat nicht alle Seiten verarbeitet. Alle vorgeschlagenen klinischen Angaben müssen manuell mit dem Dokument geprüft werden.",
  },
};

export const importStatusLabels: Record<
  ClinicalDocumentImportStatus,
  { ru: string; de: string }
> = {
  queued: { ru: "В очереди", de: "In Warteschlange" },
  processing: { ru: "Обрабатывается", de: "Wird verarbeitet" },
  review_required: { ru: "Готово к проверке", de: "Bereit zur Prüfung" },
  applying: { ru: "Применение зафиксировано", de: "Übernahme vorbereitet" },
  applied: { ru: "Добавлено в карту", de: "Übernommen" },
  failed: { ru: "Ошибка", de: "Fehlgeschlagen" },
  abandoned: { ru: "Применение прервано", de: "Übernahme abgebrochen" },
};

export const importStatusTone: Record<ClinicalDocumentImportStatus, string> = {
  queued: "border-slate-200 bg-slate-50 text-slate-700",
  processing: "border-sky-200 bg-sky-50 text-sky-700",
  review_required: "border-amber-200 bg-amber-50 text-amber-800",
  applying: "border-violet-200 bg-violet-50 text-violet-800",
  applied: "border-emerald-200 bg-emerald-50 text-emerald-700",
  failed: "border-rose-200 bg-rose-50 text-rose-700",
  abandoned: "border-slate-200 bg-slate-50 text-slate-600",
};

export const vitalEditorFields = [
  { key: "bp_systolic", ru: "Давление, верхнее", de: "Blutdruck systolisch", unit: "mmHg", min: 40, max: 300, step: 1 },
  { key: "bp_diastolic", ru: "Давление, нижнее", de: "Blutdruck diastolisch", unit: "mmHg", min: 20, max: 200, step: 1 },
  { key: "heart_rate", ru: "Пульс", de: "Puls", unit: "bpm", min: 20, max: 300, step: 1 },
  { key: "temperature_c", ru: "Температура", de: "Temperatur", unit: "°C", min: 25, max: 45, step: 0.1 },
  { key: "oxygen_saturation", ru: "Сатурация", de: "Sauerstoffsättigung", unit: "%", min: 20, max: 100, step: 0.1 },
  { key: "respiratory_rate", ru: "Частота дыхания", de: "Atemfrequenz", unit: "/min", min: 3, max: 80, step: 1 },
  { key: "weight_kg", ru: "Вес", de: "Gewicht", unit: "kg", min: 1, max: 500, step: 0.1 },
  { key: "height_cm", ru: "Рост", de: "Größe", unit: "cm", min: 20, max: 250, step: 0.1 },
  { key: "bmi", ru: "BMI", de: "BMI", unit: "kg/m²", min: 5, max: 100, step: 0.1 },
] as const;

export const vitalValidationLabels: Record<VitalImportValidationIssue, { ru: string; de: string }> = {
  missing_date: { ru: "Укажите дату измерения", de: "Messdatum angeben" },
  invalid_date: { ru: "Проверьте формат даты измерения", de: "Format des Messdatums prüfen" },
  missing_measurement: { ru: "Добавьте хотя бы один показатель", de: "Mindestens einen Vitalwert ergänzen" },
  invalid_number: { ru: "Один из показателей вне допустимого диапазона", de: "Ein Vitalwert liegt außerhalb des zulässigen Bereichs" },
  incomplete_blood_pressure: { ru: "Для давления нужны оба значения", de: "Für den Blutdruck sind beide Werte erforderlich" },
  invalid_blood_pressure: { ru: "Верхнее давление должно быть выше нижнего", de: "Der systolische Wert muss über dem diastolischen liegen" },
  bmi_conflict: { ru: "BMI не совпадает с весом и ростом", de: "BMI stimmt nicht mit Gewicht und Größe überein" },
  invalid_source_country: { ru: "Выберите страну документа", de: "Ursprungsland des Dokuments auswählen" },
  invalid_source_page: { ru: "Проверьте страницу источника", de: "Quellseite prüfen" },
};

export function normalizedString(candidate: ClinicalDocumentImportCandidate, key: string) {
  const value = candidate.normalized[key];
  return typeof value === "string" ? value : null;
}

export function normalizedStringArray(candidate: ClinicalDocumentImportCandidate, key: string) {
  const value = candidate.normalized[key];
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string")
    : [];
}

export function isRiskyCandidate(candidate: ClinicalDocumentImportCandidate) {
  const assertion = normalizedString(candidate, "assertion");
  const role = normalizedString(candidate, "semantic_role");
  const autoSelect = candidate.normalized.auto_select;
  return (
    autoSelect === false ||
    ["suspected", "negated", "rule_out"].includes(assertion ?? "") ||
    ["diagnostic_intent", "negative_finding"].includes(role ?? "") ||
    normalizedStringArray(candidate, "review_reasons").includes("low_ocr_confidence")
  );
}

export function mergeReviewCandidates(
  incoming: ClinicalDocumentImportCandidate[],
  current: ClinicalDocumentImportCandidate[],
) {
  const currentById = new Map(current.map((item) => [item.id, item]));
  return incoming.map((item) => {
    const existing = currentById.get(item.id);
    const lowConfidenceDiagnosis = item.target === "diagnosis" && item.confidence < 0.75;
    const normalized = existing?.normalized ?? item.normalized;
    const medicationDecision = medicationCandidateReviewDecision({
      target: item.target,
      normalized,
    });
    const merged = {
      ...item,
      value: existing?.value ?? item.value,
      normalized,
      selected:
        item.target === "medication"
          ? medicationDecision === "include"
          : existing?.selected ??
            (
              item.selected !== false &&
              !lowConfidenceDiagnosis &&
              !isRiskyCandidate(item)
            ),
    };
    return item.target === "medication" && medicationDecision === null
      ? setMedicationCandidateReviewDecision(merged, "exclude")
      : merged;
  });
}

export function buildOpenedImportState(detail: ClinicalDocumentImport) {
  const snapshotCandidates = detail.reviewed_draft?.candidates ?? detail.draft.candidates;
  const candidates = detail.reviewed_draft
    ? snapshotCandidates
    : mergeReviewCandidates(snapshotCandidates, []);
  const activeCandidateId = snapshotCandidates[0]?.id ?? null;
  if (detail.status === "applying" || detail.status === "applied") {
    return {
      candidates,
      activeCandidateId,
      sourceCountry: detail.prepared_source_country ?? "",
      patientIdentityConfirmed: detail.prepared_patient_identity_confirmed ?? false,
    };
  }
  if (detail.status === "review_required") {
    return {
      candidates,
      activeCandidateId,
      sourceCountry: deriveClinicalImportSourceCountry(candidates),
      patientIdentityConfirmed: false,
    };
  }
  return {
    candidates,
    activeCandidateId,
    sourceCountry: "",
    patientIdentityConfirmed: false,
  };
}

export function formatImportDate(value: string) {
  return formatAppDateTime(value) || value;
}

export function appliedObjectCount(item: ClinicalDocumentImportSummary | ClinicalDocumentImport) {
  return Object.values(item.applied_counts).reduce((sum, count) => sum + count, 0);
}

const LOST_LAB_ROWS = /^Laboratory rows on page (\d+) were not taken over \((\d+)\): (.+)$/;

/** Printed lab rows the reading did not turn into proposals; the reviewer adds them by hand. */
export function lostLabRowsText(warning: string, tx: Bilingual): string | null {
  const match = LOST_LAB_ROWS.exec(warning);
  if (!match) return null;
  const [, page, count, rows] = match;
  return `${tx(`Страница ${page}: не распознано строк анализов — ${count}`, `Seite ${page}: ${count} Laborzeilen nicht übernommen`)}: ${rows.split(" | ").join("; ")}`;
}
