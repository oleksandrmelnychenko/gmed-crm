import type { ReactNode } from "react";

import { appDateKey, appDateKeyOf, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import type { PluralWords } from "@/lib/i18n/plural";
import {
  type AllDoctorOption,
  type ClinicalAttribution,
  type ClinicalDiagnosis,
  type ClinicalExamination,
  type ClinicalMedication,
  type ClinicalNarrative,
  type ClinicalProcedure,
  type ClinicalVerlaufEntry,
  type ClinicalWarning,
  type ClinicalWarningKind,
  type PatientRecommendation,
  type RecommendationLifecycleStatus,
} from "@/pages/patients/data/patient-clinical";
import type { MedicationImportHistoryEvent } from "@/pages/patients/data/clinical-document-import";
import { darreichungsformLabel, einnahmeformLabel } from "../../../data/medication-options";
import type {
  PatientLabResult,
  PatientVitalMeasurement,
} from "../../../model/detail-resource-types";
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary } from "@/pages/providers/model/types";
import type { ExistingClinicalImportItems } from "../clinical-document-import-sheet";

export type Bilingual = (ru: string, de: string) => string;

export const PATIENT_RISK_SCORE_TYPE_LABELS: Record<string, { ru: string; de: string }> = {
  cha2ds2_vasc: { ru: "CHA₂DS₂-VASc", de: "CHA₂DS₂-VASc" },
  has_bled: { ru: "HAS-BLED", de: "HAS-BLED" },
  framingham: { ru: "Framingham", de: "Framingham" },
  fall_risk: { ru: "Риск падения", de: "Sturzrisiko" },
  frailty: { ru: "Старческая астения", de: "Gebrechlichkeit" },
  nutrition_risk: { ru: "Риск нарушения питания", de: "Ernährungsrisiko" },
  other: { ru: "Другое", de: "Sonstiges" },
};

const VITAL_INTEGER_FORMATTER = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });
const VITAL_DECIMAL_FORMATTER = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 });
const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

export function importedDate(value: unknown): string | null {
  return typeof value === "string" && ISO_DATE_RE.test(value.trim()) ? value.trim() : null;
}

export function formatVitalNumber(
  value: number | null | undefined,
  options: Intl.NumberFormatOptions = { maximumFractionDigits: 1 },
) {
  if (value == null || Number.isNaN(value)) return null;
  try {
    const formatter =
      options.maximumFractionDigits === 0 ? VITAL_INTEGER_FORMATTER : VITAL_DECIMAL_FORMATTER;
    return formatter.format(value);
  } catch {
    return `${value}`;
  }
}

export function patientRiskScoreTypeLabel(scoreType: string, tx: Bilingual): string {
  const entry = PATIENT_RISK_SCORE_TYPE_LABELS[scoreType];
  if (entry) return tx(entry.ru, entry.de);
  return scoreType;
}

export function patientVitalDateTime(
  value: string | null | undefined,
  fallback: string,
  precision?: PatientVitalMeasurement["measured_at_precision"],
): string {
  if (!value) return fallback;
  if (precision === "date") {
    const datePart = value.slice(0, 10);
    return ISO_DATE_RE.test(datePart) ? formatAppDate(datePart) || fallback : fallback;
  }
  return formatAppDateTime(value) || value;
}

export function patientVitalIsImported(
  item: Pick<PatientVitalMeasurement, "source_candidate_id">,
): boolean {
  return Boolean(item.source_candidate_id);
}

export function groupPatientLabResults(rows: PatientLabResult[]) {
  const groups = new Map<string, { name: string; entries: { row: PatientLabResult; measuredAtMs: number }[] }>();
  for (const row of rows) {
    const trimmedName = row.analyte_name.trim();
    const key = trimmedName.toLocaleLowerCase();
    let group = groups.get(key);
    if (!group) {
      group = { name: trimmedName, entries: [] };
      groups.set(key, group);
    }
    group.entries.push({ row, measuredAtMs: Date.parse(row.measured_at) });
  }
  return Array.from(groups.values(), (group) => ({
    name: group.name,
    rows: group.entries
      .sort((left, right) => right.measuredAtMs - left.measuredAtMs)
      .map((entry) => entry.row),
  })).sort((left, right) => left.name.localeCompare(right.name));
}

function patientLabMeasuredDate(row: Pick<PatientLabResult, "measured_at">): string | null {
  const value = appDateKeyOf(row.measured_at);
  return ISO_DATE_RE.test(value) ? value : null;
}

export function patientLabLatestDate(rows: PatientLabResult[]): string {
  return rows.reduce((latest, row) => {
    const measuredDate = patientLabMeasuredDate(row);
    return measuredDate && measuredDate > latest ? measuredDate : latest;
  }, "");
}

/** From the first to the last examination: the period that shows everything. */
export function patientLabWholePeriod(rows: PatientLabResult[]): { dateFrom: string; dateTo: string } {
  const dates = rows.map(patientLabMeasuredDate).filter((date) => date !== null).sort();
  return { dateFrom: dates[0] ?? "", dateTo: dates.at(-1) ?? "" };
}

export function filterPatientLabResultsByPeriod(
  rows: PatientLabResult[],
  dateFrom: string,
  dateTo: string,
): PatientLabResult[] {
  if (!dateFrom && !dateTo) return rows;
  return rows.filter((row) => {
    const measuredDate = patientLabMeasuredDate(row);
    if (!measuredDate) return false;
    return (!dateFrom || measuredDate >= dateFrom) && (!dateTo || measuredDate <= dateTo);
  });
}

export type PatientVitalMetricLabels = {
  bloodPressure: string;
  heartRate: string;
  temperature?: string;
  oxygenSaturation?: string;
  respiratoryRate?: string;
  weight: string;
  height: string;
  bmi: string;
  glucose?: string;
  steps?: string;
  sleep?: string;
  waist?: string;
  notSet: string;
};

export function patientVitalMetrics(
  item: PatientVitalMeasurement,
  labels: PatientVitalMetricLabels,
): { label: string; value: string }[] {
  return [
    item.bp_systolic != null && item.bp_diastolic != null
      ? {
          label: labels.bloodPressure,
          value: `${formatVitalNumber(item.bp_systolic, { maximumFractionDigits: 0 }) ?? labels.notSet}/${
            formatVitalNumber(item.bp_diastolic, { maximumFractionDigits: 0 }) ?? labels.notSet
          }`,
        }
      : null,
    item.heart_rate != null
      ? {
          label: labels.heartRate,
          value: formatVitalNumber(item.heart_rate, { maximumFractionDigits: 0 }) ?? labels.notSet,
        }
      : null,
    item.temperature_c != null
      ? {
          label: labels.temperature ?? "Temp.",
          value: `${formatVitalNumber(item.temperature_c) ?? labels.notSet} °C`,
        }
      : null,
    item.oxygen_saturation != null
      ? {
          label: labels.oxygenSaturation ?? "SpO₂",
          value: `${formatVitalNumber(item.oxygen_saturation) ?? labels.notSet} %`,
        }
      : null,
    item.respiratory_rate != null
      ? {
          label: labels.respiratoryRate ?? "AF",
          value: `${formatVitalNumber(item.respiratory_rate, { maximumFractionDigits: 0 }) ?? labels.notSet} /min`,
        }
      : null,
    item.weight_kg != null
      ? {
          label: labels.weight,
          value: `${formatVitalNumber(item.weight_kg) ?? labels.notSet} kg`,
        }
      : null,
    item.height_cm != null
      ? {
          label: labels.height,
          value: `${formatVitalNumber(item.height_cm) ?? labels.notSet} cm`,
        }
      : null,
    item.bmi != null
      ? {
          label: labels.bmi,
          value: formatVitalNumber(item.bmi) ?? labels.notSet,
        }
      : null,
    item.glucose_mmol != null
      ? {
          label: labels.glucose ?? "BZ",
          value: `${formatVitalNumber(item.glucose_mmol) ?? labels.notSet} mmol/l`,
        }
      : null,
    item.steps != null
      ? {
          label: labels.steps ?? "Schritte",
          value: formatVitalNumber(item.steps, { maximumFractionDigits: 0 }) ?? labels.notSet,
        }
      : null,
    item.sleep_hours != null
      ? {
          label: labels.sleep ?? "Schlaf",
          value: `${formatVitalNumber(item.sleep_hours) ?? labels.notSet} h`,
        }
      : null,
    item.waist_cm != null
      ? {
          label: labels.waist ?? "Taille",
          value: `${formatVitalNumber(item.waist_cm) ?? labels.notSet} cm`,
        }
      : null,
  ].filter((metric): metric is { label: string; value: string } => Boolean(metric));
}

export const inputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-sm text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";
export const datePillClass =
  "inline-flex items-center whitespace-nowrap rounded-full border border-sky-300 bg-sky-50 px-2 py-0.5 text-[10px] font-semibold text-sky-700";
export const periodPillClass =
  "inline-flex items-center rounded-full border border-emerald-300 bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700";
export const reminderPillClass =
  "inline-flex items-center rounded-full border border-amber-300 bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-700";

export const CLINICAL_PROVIDER_QUERY = "/providers?active_only=true&provider_type=medical";

export function dateOnly(value: string | null | undefined): string | null {
  return value ? value.slice(0, 10) : null;
}

export function medicationHasEnded(
  medication: Pick<ClinicalMedication, "einnahme_bis">,
  today = appDateKey(),
): boolean {
  const endDate = dateOnly(medication.einnahme_bis);
  return Boolean(endDate && ISO_DATE_RE.test(endDate) && endDate < today);
}

export function medicationDateRangeValid(medication: ClinicalMedication): boolean {
  const intakeStart = dateOnly(medication.einnahme_von);
  const intakeEnd = dateOnly(medication.einnahme_bis);
  const holdStart = dateOnly(medication.hold_from);
  const holdEnd = dateOnly(medication.hold_until);
  return !(
    (intakeStart && intakeEnd && intakeEnd < intakeStart)
    || (holdStart && holdEnd && holdEnd < holdStart)
  );
}

export function clinicalMedicalProviderRows(providers: ProviderSummary[]): ProviderSummary[] {
  return providers.filter((provider) => provider.provider_type === "medical");
}

export type ClinicalSectionGroup = { key: string; label: string };
export type ClinicalSectionTone = "neutral" | "danger" | "warning";
export type IndexedClinicalItem<T> = { item: T; index: number };
export type MedicationHoldDraft = Pick<
  ClinicalMedication,
  "on_hold" | "hold_from" | "hold_until" | "hold_note"
>;
export type MedicationHoldEditor = {
  index: number;
  medication: ClinicalMedication;
  draft: MedicationHoldDraft;
};

export type ClinicalSectionListViewArgs<T extends { id?: string | null }> = {
  indexed: IndexedClinicalItem<T>[];
  groups?: ClinicalSectionGroup[];
  groupOf?: (item: T) => string;
  renderActions: (item: T, index: number) => ReactNode;
};

export function blankAttribution(): ClinicalAttribution {
  return {
    provider_id: null,
    provider_name: null,
    doctor_id: null,
    doctor_name: null,
    doctor_title: null,
    doctor_fachbereich: null,
  };
}

export function blankMedication(): ClinicalMedication {
  return {
    ...blankAttribution(),
    category: "dauer",
    wirkstoff: null,
    handelsname: "",
    staerke: null,
    form: null,
    einnahmeform: null,
    dose_morgens: null,
    dose_mittags: null,
    dose_abends: null,
    dose_nachts: null,
    einheit: null,
    hinweis: null,
    grund: null,
    verordnet_am: null,
    einnahme_von: null,
    einnahme_bis: null,
    status: "aktiv",
    apothekenpflichtig: false,
    rezeptpflichtig: false,
    btm: false,
    aut_idem_sperre: false,
    abgabebeschraenkung: false,
    sonstige_vermerke: null,
    on_hold: false,
    hold_from: null,
    hold_until: null,
    hold_note: null,
  };
}

export function blankProcedure(): ClinicalProcedure {
  return {
    ...blankAttribution(),
    label: "",
    ops_code: null,
    performed_on: null,
    note: null,
  };
}

export function blankExamination(): ClinicalExamination {
  return {
    ...blankAttribution(),
    kind: null,
    title: "",
    performed_on: null,
    status: "final",
    result: null,
    note: null,
    red_flags: null,
    specialization_ids: [],
    specializations: [],
  };
}

export function blankWarning(kind: ClinicalWarningKind): ClinicalWarning {
  return { kind, label: "", reaction: null, severity: null, note: null };
}

export function blankVerlaufEntry(): ClinicalVerlaufEntry {
  return {
    ...blankAttribution(),
    occurred_on: null,
    note: "",
  };
}

function hasDoctorAttribution(item: ClinicalAttribution): boolean {
  return Boolean(item.doctor_id || item.doctor_name || item.doctor_title || item.doctor_fachbereich);
}

function verlaufFallbackKey(item: ClinicalVerlaufEntry): string {
  return [
    item.occurred_on ?? "",
    item.provider_id ?? "",
    item.note.trim(),
  ].join("|");
}

export function mergeVerlaufDoctorAttribution(
  serverRows: ClinicalVerlaufEntry[],
  fallbackRows: ClinicalVerlaufEntry[],
): ClinicalVerlaufEntry[] {
  if (fallbackRows.length === 0) return serverRows;
  const fallbackById = new Map(
    fallbackRows
      .filter((row) => row.id && hasDoctorAttribution(row))
      .map((row) => [row.id, row] as const),
  );
  const fallbackByKey = new Map(
    fallbackRows
      .filter((row) => hasDoctorAttribution(row))
      .map((row) => [verlaufFallbackKey(row), row] as const),
  );

  return serverRows.map((row) => {
    if (hasDoctorAttribution(row)) return row;
    const fallback = (row.id ? fallbackById.get(row.id) : null) ?? fallbackByKey.get(verlaufFallbackKey(row));
    if (!fallback) return row;
    return {
      ...row,
      doctor_id: fallback.doctor_id,
      doctor_name: fallback.doctor_name,
      doctor_title: fallback.doctor_title,
      doctor_fachbereich: fallback.doctor_fachbereich,
    };
  });
}

export function blankToNull(value: string): string | null {
  return value === "" ? null : value;
}

export function examinationKey(item: ClinicalExamination): string {
  return item.id ?? `${item.title}|${item.performed_on ?? ""}|${item.result?.length ?? 0}`;
}

export function trimDraftStrings<T>(draft: T): T {
  if (!draft || typeof draft !== "object") return draft;
  const out = { ...(draft as Record<string, unknown>) };
  for (const key of Object.keys(out)) {
    const value = out[key];
    if (typeof value === "string") {
      const trimmed = value.trim();
      out[key] = trimmed === "" ? null : trimmed;
    }
  }
  return out as T;
}

export function attributionLabel(item: ClinicalAttribution, lang?: "de" | "ru"): string | null {
  const doctor = doctorNameWithTitle(item.doctor_title, item.doctor_name).trim();
  const fachbereich = clinicalSpecializationLabel(item, lang);
  const doctorWithFachbereich = [
    doctor || null,
    fachbereich ? `(${fachbereich})` : null,
  ]
    .filter(Boolean)
    .join(" ");
  return [doctorWithFachbereich || null, item.provider_name].filter(Boolean).join(" · ") || null;
}

export function clinicalSpecializationLabel(
  item: ClinicalAttribution,
  lang?: "de" | "ru",
): string | null {
  const fachbereich = item.doctor_fachbereich?.trim();
  if (!fachbereich) return null;
  return lang ? specializationLabelForValue(fachbereich, [], lang) : fachbereich;
}

export function allDoctorOptionLabel(doctor: AllDoctorOption): string {
  const doctorName = doctorNameWithTitle(doctor.title, doctor.name).trim();
  return [doctorName || doctor.name, doctor.provider_name].filter(Boolean).join(" · ");
}

export function recommendationDoctorLabel(
  rec: PatientRecommendation,
  doctorOptions: AllDoctorOption[],
  lang: "de" | "ru",
  doctorById?: ReadonlyMap<string, AllDoctorOption>,
): string | null {
  const option = rec.source_doctor_id
    ? doctorById
      ? doctorById.get(rec.source_doctor_id)
      : doctorOptions.find((doctor) => doctor.id === rec.source_doctor_id)
    : undefined;
  const doctor = doctorNameWithTitle(
    rec.source_doctor_title ?? option?.title ?? null,
    rec.source_doctor_name ?? option?.name ?? null,
  ).trim();
  const fachbereich = rec.source_doctor_fachbereich ?? option?.fachbereich ?? null;
  const doctorWithFachbereich = [
    doctor || null,
    fachbereich ? `(${specializationLabelForValue(fachbereich, [], lang)})` : null,
  ]
    .filter(Boolean)
    .join(" ");

  return [doctorWithFachbereich || null, option?.provider_name ?? null]
    .filter(Boolean)
    .join(" · ") || null;
}

export function groupedClinicalItems<T>(
  indexed: IndexedClinicalItem<T>[],
  groups: ClinicalSectionGroup[] | undefined,
  groupOf: ((item: T) => string) | undefined,
  fallbackLabel: string,
) {
  if (!groups || !groupOf) return [{ key: "all", label: null as string | null, rows: indexed }];

  const buckets = new Map<string, IndexedClinicalItem<T>[]>();
  for (const group of groups) {
    buckets.set(group.key, []);
  }
  const remaining: IndexedClinicalItem<T>[] = [];
  for (const entry of indexed) {
    const bucket = buckets.get(groupOf(entry.item));
    if (bucket) {
      bucket.push(entry);
    } else {
      remaining.push(entry);
    }
  }
  const sections: { key: string; label: string | null; rows: IndexedClinicalItem<T>[] }[] = [];
  for (const group of groups) {
    const rows = buckets.get(group.key);
    if (rows && rows.length > 0) {
      sections.push({ key: group.key, label: group.label, rows });
    }
  }
  if (remaining.length > 0) {
    sections.push({ key: "other", label: fallbackLabel, rows: remaining });
  }
  return sections;
}

export function clinicalSectionToneClasses(tone: ClinicalSectionTone) {
  const addButton = "border-primary bg-primary text-primary-foreground hover:border-primary/90 hover:bg-primary/90 hover:text-primary-foreground";
  if (tone === "danger") {
    return {
      section: "border-border/70 bg-card",
      header: "border-border/60",
      row: "border-rose-300 bg-rose-50/40",
      addButton,
    };
  }
  if (tone === "warning") {
    return {
      section: "border-border/70 bg-card",
      header: "border-border/60",
      row: "border-orange-300 bg-orange-50/40",
      addButton,
    };
  }
  return {
    section: "border-border/70 bg-card",
    header: "border-border/60",
    row: "border-border/50 bg-background",
    addButton: "",
  };
}

export const RECOMMENDATION_TYPE_OPTIONS: { value: string; ru: string; de: string }[] = [
  { value: "follow_up", ru: "Контрольный визит", de: "Kontrolltermin" },
  { value: "consultation", ru: "Консультация", de: "Konsultation" },
  { value: "lab_test", ru: "Лабораторный анализ", de: "Laboruntersuchung" },
  { value: "imaging", ru: "Визуализация", de: "Bildgebung" },
  { value: "document", ru: "Документ", de: "Dokument" },
  { value: "medication_review", ru: "Проверка медикаментов", de: "Medikationsprüfung" },
  { value: "other", ru: "Другое", de: "Sonstiges" },
];

export const RECOMMENDATION_PRIORITY_OPTIONS: { value: string; ru: string; de: string }[] = [
  { value: "low", ru: "Низкий", de: "Niedrig" },
  { value: "normal", ru: "Обычный", de: "Normal" },
  { value: "high", ru: "Высокий", de: "Hoch" },
  { value: "urgent", ru: "Срочный", de: "Dringend" },
];

export const LIFECYCLE_OPTIONS: { value: RecommendationLifecycleStatus; ru: string; de: string }[] = [
  { value: "aktiv", ru: "Активна", de: "Aktiv" },
  { value: "erfolg", ru: "Выполнена", de: "Erfolg" },
  { value: "nicht_erfolgt", ru: "Не выполнена", de: "Nicht erfolgt" },
  { value: "unbekannt", ru: "Неизвестно", de: "Unbekannt" },
];

export function recommendationPeriodInverted(draft: { valid_from: string | null; valid_to: string | null }) {
  return Boolean(draft.valid_from && draft.valid_to && draft.valid_to < draft.valid_from);
}

export type RecommendationDraft = {
  id?: string;
  title: string;
  description: string | null;
  recommendation_type: string | null;
  source_doctor_id: string | null;
  recommended_on: string | null;
  priority: string | null;
  valid_from: string | null;
  valid_to: string | null;
  due_at: string | null;
  reminder_lead_days: number | null;
  reminder_at: string | null;
  lifecycle_status: RecommendationLifecycleStatus;
  outcome_note: string | null;
  outcome_at: string | null;
  note_intern: string | null;
};

export function blankRecommendationDraft(): RecommendationDraft {
  return {
    title: "",
    description: null,
    recommendation_type: null,
    source_doctor_id: null,
    recommended_on: null,
    priority: "normal",
    valid_from: null,
    valid_to: null,
    due_at: null,
    reminder_lead_days: null,
    reminder_at: null,
    lifecycle_status: "aktiv",
    outcome_note: null,
    outcome_at: null,
    note_intern: null,
  };
}

export function recommendationToDraft(rec: PatientRecommendation): RecommendationDraft {
  return {
    id: rec.id,
    title: rec.title,
    description: rec.description,
    recommendation_type: rec.recommendation_type,
    source_doctor_id: rec.source_doctor_id,
    recommended_on: rec.recommended_on,
    priority: rec.priority,
    valid_from: rec.valid_from,
    valid_to: rec.valid_to,
    due_at: rec.due_at ? appDateKeyOf(rec.due_at) || null : null,
    reminder_lead_days: rec.reminder_lead_days,
    reminder_at: rec.reminder_at,
    lifecycle_status: rec.lifecycle_status,
    outcome_note: rec.outcome_note,
    outcome_at: rec.outcome_at,
    note_intern: rec.note_intern,
  };
}

export function recommendationDraftPayload(draft: RecommendationDraft) {
  return {
    title: draft.title.trim(),
    description: draft.description,
    recommendation_type: draft.recommendation_type,
    source_doctor_id: draft.source_doctor_id,
    recommended_on: draft.recommended_on,
    priority: draft.priority,
    valid_from: draft.valid_from,
    valid_to: draft.valid_to,
    due_at: draft.due_at || null,
    reminder_lead_days: draft.reminder_lead_days,
    reminder_at: draft.reminder_at,
    lifecycle_status: draft.lifecycle_status,
    outcome_note: draft.lifecycle_status === "aktiv" ? null : draft.outcome_note,
    outcome_at: draft.lifecycle_status === "erfolg" ? draft.outcome_at : null,
    note_intern: draft.note_intern,
  };
}

export function lifecycleBadgeClass(status: RecommendationLifecycleStatus): string {
  switch (status) {
    case "erfolg":
      return "border-emerald-300 bg-emerald-50 text-emerald-700";
    case "nicht_erfolgt":
      return "border-rose-300 bg-rose-50 text-rose-700";
    case "unbekannt":
      return "border-slate-300 bg-slate-50 text-slate-600";
    default:
      return "border-sky-300 bg-sky-50 text-sky-700";
  }
}

export function medicationHistoryText(snapshot: Record<string, unknown>, key: string) {
  const value = snapshot[key];
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

export function medicationHistoryRegimen(snapshot: Record<string, unknown>, tx: Bilingual) {
  const dose = ["dose_morgens", "dose_mittags", "dose_abends", "dose_nachts"]
    .map((key) => medicationHistoryText(snapshot, key) ?? "0")
    .join("-");
  const hasDose = ["dose_morgens", "dose_mittags", "dose_abends", "dose_nachts"]
    .some((key) => medicationHistoryText(snapshot, key));
  return [
    medicationHistoryText(snapshot, "staerke"),
    darreichungsformLabel(medicationHistoryText(snapshot, "form"), uiLang(tx)) || null,
    localizedMedicationRoute(medicationHistoryText(snapshot, "einnahmeform"), tx),
    hasDose
      ? `${dose}${medicationHistoryText(snapshot, "einheit") ? ` ${medicationHistoryText(snapshot, "einheit")}` : ""}`
      : null,
  ].filter((value): value is string => Boolean(value)).join(" · ");
}

export function localizedMedicationStatus(status: string | null | undefined, tx: Bilingual) {
  switch (status?.trim().toLowerCase()) {
    case "aktiv":
    case "active":
      return tx("Активен", "Aktiv");
    case "pausiert":
    case "paused":
      return tx("Приостановлен", "Pausiert");
    case "abgesetzt":
    case "stopped":
      return tx("Отменён", "Abgesetzt");
    case "geplant":
    case "planned":
      return tx("Запланирован", "Geplant");
    default:
      return status ?? "";
  }
}

export function localizedMedicationRoute(route: string | null | undefined, tx: Bilingual) {
  const known = einnahmeformLabel(route, uiLang(tx));
  if (known) return known;
  switch (route?.trim().toLowerCase()) {
    case "oral":
      return tx("Перорально", "Oral");
    case "intravenous":
    case "iv":
      return tx("Внутривенно", "Intravenös");
    case "subcutaneous":
      return tx("Подкожно", "Subkutan");
    case "topical":
      return tx("Наружно", "Topisch");
    case "inhalation":
      return tx("Ингаляционно", "Inhalativ");
    default:
      return route ?? "";
  }
}

export function uiLang(tx: Bilingual): "ru" | "de" {
  return tx("ru", "de") === "de" ? "de" : "ru";
}

export const VITALS_ENTRY_WORDS: PluralWords = {
  ru: ["запись", "записи", "записей"],
  de: ["Eintrag", "Einträge"],
};
export const EVENT_WORDS: PluralWords = {
  ru: ["событие", "события", "событий"],
  de: ["Ereignis", "Ereignisse"],
};
export const PARAMETER_WORDS: PluralWords = {
  ru: ["показатель", "показателя", "показателей"],
  de: ["Parameter", "Parameter"],
};
export const MEASUREMENT_WORDS: PluralWords = {
  ru: ["измерение", "измерения", "измерений"],
  de: ["Messung", "Messungen"],
};
export const SCORE_WORDS: PluralWords = {
  ru: ["оценка", "оценки", "оценок"],
  de: ["Score", "Scores"],
};

export const MEDICATION_SERIES_WORDS: PluralWords = {
  ru: ["линия", "линии", "линий"],
  de: ["Serie", "Serien"],
};

export function emptyMedicationImportHistoryPage() {
  return { items: [] as MedicationImportHistoryEvent[], total: 0, limit: 200, offset: 0 };
}

export function buildClinicalDocumentExistingItems({
  diagnoses,
  narrative,
  medications,
  examinations,
  vitalsHistory,
  labResults,
  recommendations,
  lang,
  tx,
}: {
  diagnoses: ClinicalDiagnosis[];
  narrative: ClinicalNarrative | null;
  medications: ClinicalMedication[];
  examinations: ClinicalExamination[];
  vitalsHistory: PatientVitalMeasurement[];
  labResults: PatientLabResult[];
  recommendations: PatientRecommendation[];
  lang: "de" | "ru";
  tx: Bilingual;
}): ExistingClinicalImportItems {
  return {
    diagnosis: diagnoses.map((item, index) => ({
      id: item.id ?? item.cid ?? `diagnosis-${index}`,
      primary: item.label,
      secondary: item.icd_code,
    })),
    anamnesis: narrative
      ? [
          {
            id: narrative.id ?? "active-anamnesis",
            primary:
              narrative.anamnese_aktuelle ??
              narrative.anamnese_vorgeschichte ??
              tx("Активная версия анамнеза", "Aktive Anamneseversion"),
            secondary: narrative.beurteilung,
          },
        ]
      : [],
    medication: medications.map((item, index) => ({
      id: item.id ?? `medication-${index}`,
      primary: [item.handelsname, item.wirkstoff].filter(Boolean).join(" · "),
      secondary:
        [item.staerke, darreichungsformLabel(item.form, lang === "de" ? "de" : "ru")]
          .filter(Boolean)
          .join(" · ") || null,
      medicationSeriesId: item.medication_series_id,
      medicationIdentity: item.wirkstoff,
    })),
    examination: examinations.map((item, index) => ({
      id: item.id ?? `examination-${index}`,
      primary: item.title,
      secondary: item.result,
    })),
    vital: vitalsHistory.map((item) => ({
      id: item.id,
      primary: patientVitalMetrics(item, {
        bloodPressure: tx("АД", "RR"),
        heartRate: tx("ЧСС", "Herzfrequenz"),
        temperature: tx("Темп.", "Temp."),
        oxygenSaturation: "SpO₂",
        respiratoryRate: tx("ЧД", "AF"),
        weight: tx("Вес", "Gewicht"),
        height: tx("Рост", "Größe"),
        bmi: "BMI",
        glucose: tx("Сахар", "Blutzucker"),
        steps: tx("Шаги", "Schritte"),
        sleep: tx("Сон", "Schlaf"),
        waist: tx("Талия", "Taille"),
        notSet: "—",
      }).map((metric) => `${metric.label}: ${metric.value}`).join(" · "),
      secondary: patientVitalDateTime(
        item.measured_at,
        item.measured_at,
        item.measured_at_precision,
      ),
    })),
    lab_result: labResults.map((item) => ({
      id: item.id,
      labResult: item,
      primary: `${item.analyte_name}: ${item.result_text}${item.unit ? ` ${item.unit}` : ""}`,
      secondary: patientVitalDateTime(
        item.measured_at,
        item.measured_at,
        item.measured_at_precision,
      ),
    })),
    recommendation: recommendations.map((item) => ({
      id: item.id,
      primary: item.title,
      secondary: item.description,
    })),
  };
}
