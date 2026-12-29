import { doctorNameWithTitle } from "@/lib/doctor-name";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import { Activity, ArrowUpRight, ClipboardCheck, FlaskConical, Gauge, RefreshCw, ShieldAlert, Droplet, Flower2, Pill, Stethoscope, Syringe, UsersRound, type LucideIcon } from "lucide-react";

import { CollapsibleList } from "@/components/collapsible-list";
import { ScreenTranslateButton, ScreenTranslationDisclaimer, useScreenTranslation } from "@/components/screen-translation";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { Banner, EmptyCell, PageHeader, TabLoader, TabShell, tokens } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKeyOf, appWallClock, parseDateKey } from "@/lib/app-time-zone";
import { inChosenUnit, labUnits } from "./model/lab-units";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { portalText, usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { portalRecommendationDoctor, type PortalRecommendationItem } from "./model/portal-shared";
import {
  buildPortalDiagnosisTree,
  withPortalVitalRowKeys,
} from "./model/portal-medical-record-model";
import {
  buildLabCategoryGroups,
  formatLabDate,
  isAbnormalLabFlag,
  type PortalLabResult,
} from "./model/portal-lab-results-model";
import { labCategoryDecisions, type LabCategoryDecision } from "./model/lab-categories";
import { PortalExaminations } from "./ui/portal-medical-examinations";
import { glucoseIn } from "./ui/portal-vitals-model";
import type { PortalVitalPoint } from "./ui/portal-vitals-trends";
import { cn } from "@/lib/utils";
import { NO_KNOWN_ALLERGIES_TEXT, allergyCategoryLabel, splitAllergiesByPriority, withoutNoKnownAllergies } from "./model/allergy-categories";
import { allergySeverityLabel } from "./model/allergy-severity";
import { vaccinationDiseaseName, vaccinationDoseProgress, vaccinationStatusName } from "./model/vaccinations";

/**
 * The patient's own medical record (owner 2026-11-28): the sections of the
 * staff patient card, read-only. The server sends a fixed list of fields
 * (`GET /me/clinical`); nothing here is hidden by the page.
 */
type Text = string | null;
type Diagnosis = {
  id: string; parent_id: Text; kind: Text; label: Text; icd_code: Text; grade: Text; laterality: Text;
  status: Text; certainty: Text; diagnosed_on: Text; provider_name: Text; doctor_name: Text; doctor_title: Text;
  note?: Text;
};
type Allergy = {
  id: string;
  label: Text;
  allergy_category?: Text;
  reaction: Text;
  severity: Text;
};
type Medication = {
  id: string; handelsname: Text; wirkstoff: Text; staerke: Text; form: Text;
  dose_morgens: Text; dose_mittags: Text; dose_abends: Text; dose_nachts: Text;
  einheit: Text; einnahmeform: Text; hinweis: Text; grund: Text; einnahme_von: Text; einnahme_bis: Text;
  note?: Text;
};
type Procedure = { id: string; label: Text; performed_on: Text; provider_name: Text; doctor_name: Text; doctor_title: Text };
type Examination = Procedure & { kind: Text; kind_name_de?: Text; kind_name_ru?: Text; title: Text; status: Text; result: Text };
type MedicationState = Medication & { category: Text; status: Text; on_hold: boolean; hold_from: Text; hold_until: Text };
type VaccinationOverviewItem = {
  disease: string; disease_other: Text; status: string; primary_done: number; required_doses: number;
  seasonal: boolean; last_vaccinated_on: Text; next_booster_due: Text;
};
const VACCINATION_TONES: Record<string, StatusChipTone> = {
  vaccinated: "success", incomplete: "warning", not_vaccinated: "error", unknown: "neutral",
};
type Doctor = { id: string; name: Text; title: Text; fachbereich: Text; fachbereich_ru?: Text; fachbereich_de?: Text; treating: boolean };
type MedicalRecord = {
  diagnoses: Diagnosis[]; allergies: Allergy[]; medications: Medication[]; procedures: Procedure[];
  examinations: Examination[]; vaccination: Text;
  patient?: { birth_date: Text; gender: Text; phone: Text; email: Text } | null;
  doctors?: Doctor[];
  medication_list?: MedicationState[];
  lab_results?: PortalLabResult[];
  lab_categories?: LabCategoryDecision[];
  lab_units?: { analyte_key: string; unit: string }[];
  vitals_history?: PortalVitalPoint[];
  vaccination_overview?: VaccinationOverviewItem[];
  vaccination_updated_at?: Text;
};

const AGE_YEARS: PluralWords = { ru: ["год", "года", "лет"], de: ["Jahr", "Jahre"] };

export function formatPortalAgeYears(lang: PortalLang, age: number): string {
  if (lang === "ru" || lang === "de") {
    return formatCount(lang, age, AGE_YEARS);
  }
  if (lang === "en") {
    return `${age} ${age === 1 ? "year" : "years"}`;
  }
  return `${age} ${age === 1 ? "año" : "años"}`;
}

export function portalMedicalRecordText(lang: PortalLang) {
  return {
    title: portalText(lang, {
      ru: "Медицинская карта",
      de: "Medizinische Akte",
      en: "Medical record",
      es: "Historia clínica",
    }),
    refresh: portalText(lang, {
      ru: "Обновить",
      de: "Aktualisieren",
      en: "Refresh",
      es: "Actualizar",
    }),
    loadError: portalText(lang, {
      ru: "Не удалось загрузить медицинскую карту",
      de: "Die medizinische Akte konnte nicht geladen werden",
      en: "Failed to load medical record",
      es: "No se pudo cargar la historia clínica",
    }),
    empty: portalText(lang, {
      ru: "Записей нет",
      de: "Keine Einträge",
      en: "No entries",
      es: "Sin registros",
    }),
    allergies: portalText(lang, {
      ru: "Аллергии",
      de: "Allergien",
      en: "Allergies",
      es: "Alergias",
    }),
    criticalAllergies: portalText(lang, {
      ru: "Медицински значимые",
      de: "Medizinisch relevant",
      en: "Medically relevant",
      es: "Médicamente relevantes",
    }),
    otherAllergies: portalText(lang, {
      ru: "Другие аллергии",
      de: "Sonstige Allergien",
      en: "Other allergies",
      es: "Otras alergias",
    }),
    diagnoses: portalText(lang, {
      ru: "Диагнозы",
      de: "Diagnosen",
      en: "Diagnoses",
      es: "Diagnósticos",
    }),
    recommendations: portalText(lang, {
      ru: "Рекомендации",
      de: "Empfehlungen",
      en: "Recommendations",
      es: "Recomendaciones",
    }),
    medications: portalText(lang, {
      ru: "Назначенные препараты",
      de: "Verordnete Medikamente",
      en: "Prescribed medications",
      es: "Medicación prescrita",
    }),
    doctors: portalText(lang, {
      ru: "Врачи",
      de: "Ärzte",
      en: "Doctors",
      es: "Médicos",
    }),
    procedures: portalText(lang, {
      ru: "Терапия / Процедуры",
      de: "Therapie / Eingriffe",
      en: "Therapy / Procedures",
      es: "Terapia / Procedimientos",
    }),
    examinations: portalText(lang, {
      ru: "Обследования",
      de: "Befunde",
      en: "Examinations & Findings",
      es: "Exploraciones e informes",
    }),
    labs: portalText(lang, {
      ru: "Анализы",
      de: "Laborwerte",
      en: "Lab results",
      es: "Análisis de laboratorio",
    }),
    openLabs: portalText(lang, {
      ru: "Перейти к анализам",
      de: "Zu den Laborwerten",
      en: "Open lab results",
      es: "Abrir análisis",
    }),
    vitals: portalText(lang, {
      ru: "Показатели",
      de: "Vitalwerte",
      en: "Vital signs",
      es: "Constantes vitales",
    }),
    vaccination: portalText(lang, {
      ru: "Статус вакцинации",
      de: "Impfstatus",
      en: "Vaccination status",
      es: "Estado de vacunación",
    }),
  };
}

function ageOf(birthDate: Text): number | null {
  const born = parseDateKey(appDateKeyOf(birthDate));
  if (!born) return null;
  const now = appWallClock();
  let age = now.year - born.year;
  if (now.month < born.month || (now.month === born.month && now.day < born.day)) age -= 1;
  return age >= 0 && age < 200 ? age : null;
}

/** A clinical date may be a year or a month only: shown as far as it is known. */
function clinicalDate(value: Text): string {
  const text = value?.trim() ?? "";
  const full = /^(\d{4})-(\d{2})-(\d{2})/.exec(text);
  if (full) return `${full[3]}.${full[2]}.${full[1]}`;
  const month = /^(\d{4})-(\d{2})$/.exec(text);
  if (month) return `${month[2]}.${month[1]}`;
  return text;
}

function doctorLine(item: { provider_name: Text; doctor_name: Text; doctor_title: Text }): string {
  return [doctorNameWithTitle(item.doctor_title, item.doctor_name), item.provider_name].filter(Boolean).join(" · ");
}

// The layout of the staff patient card (owner 2026-11-28): a framed section
// with a header line and a counter, compact rows, the medication as a table.
function renderMedicalRecordSection(
  icon: LucideIcon,
  heading: string,
  testId: string,
  count: number | null,
  body: ReactNode,
  actions: ReactNode = null,
) {
  return (
    <section data-testid={testId} className="min-w-0 rounded-xl border border-border/70 bg-card">
      <header className="flex flex-wrap items-center gap-2 border-b border-border/60 px-3 py-3 sm:px-4">
        <h2 className="min-w-0 text-sm font-semibold text-foreground"><SectionHeading icon={icon}>{heading}</SectionHeading></h2>
        {count === null ? null : <Badge variant="outline" className="rounded-full text-xs sm:text-[11px]">{count}</Badge>}
        {actions}
      </header>
      {body}
    </section>
  );
}

function renderMedicalRecordRows<T extends { id: string }>(
  items: T[],
  render: (item: T) => ReactNode,
  rowClass = "",
) {
  return (
    <div className="divide-y divide-border/50 px-3 sm:px-4">
      {items.map((item) => (
        <div
          key={item.id}
          className={cn(
            "min-w-0 py-2.5 [overflow-wrap:anywhere] [content-visibility:auto] [contain-intrinsic-size:auto_56px]",
            rowClass,
          )}
        >
          {render(item)}
        </div>
      ))}
    </div>
  );
}

export function PatientMedicalRecordPage() {
  const { portalLang, ptx } = usePortalLang();
  const copy = portalMedicalRecordText(portalLang);
  const [record, setRecord] = useState<MedicalRecord | null>(null);
  const [error, setError] = useState("");
  const [recommendations, setRecommendations] = useState<PortalRecommendationItem[]>([]);
  const [refreshing, setRefreshing] = useState(false);
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let cancelled = false;
    const clinicalRequest = apiFetch<MedicalRecord>("/me/clinical", { cache: "no-store" })
      .then((value) => {
        if (!cancelled) {
          setRecord(value);
          setError("");
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : copy.loadError);
      });
    const recommendationsRequest = apiFetch<PortalRecommendationItem[]>("/me/recommendations", { cache: "no-store" })
      .then((value) => { if (!cancelled) setRecommendations(value); })
      .catch(() => undefined);
    void Promise.allSettled([clinicalRequest, recommendationsRequest]).finally(() => {
      if (!cancelled) setRefreshing(false);
    });
    return () => { cancelled = true; };
  }, [copy.loadError, version]);

  const diagnoses = record ? buildPortalDiagnosisTree(record.diagnoses) : [];
  const medicationList: MedicationState[] = record?.medication_list
    ?? (record?.medications ?? []).map((item) => ({ ...item, category: null, status: "aktiv", on_hold: false, hold_from: null, hold_until: null }));
  const activeRecommendations = recommendations.filter((item) => !["completed", "declined", "cancelled", "superseded"].includes(item.status));

  const translation = useScreenTranslation(
    [
      ...diagnoses.flatMap((item) => [item.label, item.note ?? null]),
      ...(record?.allergies ?? []).flatMap((item) => [item.label, item.reaction]),
      ...activeRecommendations.flatMap((item) => [item.title, item.description]),
      ...medicationList.flatMap((item) => [item.hinweis, item.grund, item.note ?? null]),
      ...(record?.procedures ?? []).map((item) => item.label),
      ...(record?.examinations ?? []).flatMap((item) => [item.title, item.kind, item.result]),
      ...(portalLang === "en" || portalLang === "es"
        ? (record?.doctors ?? []).map((doctor) => doctor.fachbereich_de ?? doctor.fachbereich)
        : []),
    ],
    portalLang,
  );
  const { tr } = translation;

  if (!record && !error) {
    return <div className="min-h-[320px]"><TabLoader /></div>;
  }

  const diagnosisStatus: Record<string, string> = {
    chronic: ptx({ ru: "Хронический", de: "Chronisch", en: "Chronic", es: "Crónico" }),
    resolved: ptx({ ru: "Завершён", de: "Abgeschlossen", en: "Resolved", es: "Resuelto" }),
  };

  const lateralityLabel: Record<string, string> = {
    left: ptx({ de: "links", ru: "слева", en: "left", es: "izquierda" }),
    right: ptx({ de: "rechts", ru: "справа", en: "right", es: "derecha" }),
    bilateral: ptx({ de: "beidseits", ru: "с обеих сторон", en: "both sides", es: "bilateral" }),
  };
  const examinationKindLabel: Record<string, string> = {
    sonography: ptx({ de: "Sonografie", ru: "УЗИ", en: "Ultrasound", es: "Ecografía" }),
    lab: ptx({ de: "Labor", ru: "Лаборатория", en: "Laboratory", es: "Laboratorio" }),
    histology: ptx({ de: "Histologie", ru: "Гистология", en: "Histology", es: "Histología" }),
    ecg: ptx({ de: "EKG", ru: "ЭКГ", en: "ECG", es: "ECG" }),
    microbiology: ptx({ de: "Mikrobiologie", ru: "Микробиология", en: "Microbiology", es: "Microbiología" }),
    radiology: ptx({ de: "Radiologie", ru: "Лучевая диагностика", en: "Radiology", es: "Radiología" }),
    exam: ptx({ de: "Untersuchung", ru: "Осмотр", en: "Examination", es: "Exploración" }),
    other: ptx({ de: "Sonstiges", ru: "Другое", en: "Other", es: "Otro" }),
  };
  const rowTitle = "text-sm font-medium text-foreground";
  const rowMeta = "text-xs text-muted-foreground";
  const headCell = "px-2.5 py-2 text-xs font-medium text-muted-foreground";
  const headDoseCell = "px-1.5 py-2 text-center text-xs font-medium text-muted-foreground";
  const bodyCell = "break-words px-2.5 py-2.5 align-middle leading-snug text-foreground";
  const bodyDoseCell = "px-1.5 py-2.5 text-center align-middle font-mono tabular-nums text-foreground";
  const dose = (value: Text) => value?.trim() || <span aria-hidden="true" className="text-muted-foreground/35">—</span>;
  const doctors = record?.doctors ?? [];
  // The whole list with its state: what is taken now by group, then what is
  // paused and what has ended (as in the staff card).
  const today = appDateKeyOf(new Date().toISOString());
  const heldMedication = (item: MedicationState) =>
    item.on_hold || item.status === "pausiert";
  const plannedMedication = (item: MedicationState) =>
    !heldMedication(item) && item.status === "geplant";
  const endedMedication = (item: MedicationState) =>
    !heldMedication(item) &&
    !plannedMedication(item) &&
    (item.status !== "aktiv" ||
      Boolean(
        item.einnahme_bis &&
          /^\d{4}-\d{2}-\d{2}/.test(item.einnahme_bis) &&
          item.einnahme_bis.slice(0, 10) < today,
      ));
  const shownMedicationCount = medicationList.filter((item) => !endedMedication(item)).length;
  const medicationGroupLabels: Record<string, string> = {
    dauer: ptx({ ru: "Постоянная", de: "Dauermedikation", en: "Long-term medication", es: "Medicación continua" }),
    besondere: ptx({ ru: "В особое время", de: "Zu besonderen Zeiten", en: "Special schedule", es: "En horarios especiales" }),
    selbst: ptx({ ru: "Самолечение", de: "Selbstmedikation", en: "Self-medication", es: "Automedicación" }),
  };
  const medicationGroups: { key: string; label: string; rows: MedicationState[] }[] = [
    ...Object.entries(medicationGroupLabels).map(([key, label]) => ({
      key,
      label,
      rows: medicationList.filter(
        (item) =>
          !endedMedication(item) &&
          !heldMedication(item) &&
          !plannedMedication(item) &&
          item.category === key,
      ),
    })),
    {
      key: "other",
      label: ptx({ ru: "Другое", de: "Weitere", en: "Other", es: "Otros" }),
      rows: medicationList.filter(
        (item) =>
          !endedMedication(item) &&
          !heldMedication(item) &&
          !plannedMedication(item) &&
          !(item.category && item.category in medicationGroupLabels),
      ),
    },
    {
      key: "planned",
      label: ptx({ ru: "Запланирована", de: "Geplant", en: "Planned", es: "Planificada" }),
      rows: medicationList.filter(plannedMedication),
    },
    {
      key: "hold",
      label: ptx({ ru: "На паузе", de: "Pausiert", en: "On hold", es: "En pausa" }),
      rows: medicationList.filter(heldMedication),
    },
    // Finished medications are not shown to the patient (owner 2026-12-13).
  ].filter((group) => group.rows.length > 0);
  const splitAllergies = splitAllergiesByPriority(record?.allergies ?? []);
  const labs = record?.lab_results ?? [];
  const chosenUnits = labUnits(record?.lab_units);
  const labGroups = buildLabCategoryGroups(labs.map((item) => inChosenUnit(item, chosenUnits)), portalLang, labCategoryDecisions(record?.lab_categories));
  const abnormalLabCount = labs.filter((item) => isAbnormalLabFlag(item.abnormal_flag)).length;
  const latestLabDate = labs.reduce<string | null>((latest, item) => {
    const key = appDateKeyOf(item.measured_at);
    if (!key) return latest;
    return !latest || key > latest ? key : latest;
  }, null);
  const vaccinations = record?.vaccination_overview ?? [];
  const vitalsWithKeys = withPortalVitalRowKeys(record?.vitals_history ?? []);
  // Seldom measured in a practice: a column stands only where there is a value.
  const extraVitals = [
    {
      label: ptx({ ru: "Сахар, ммоль/л (мг/дл)", de: "Blutzucker, mmol/l (mg/dl)", en: "Blood sugar, mmol/l (mg/dl)", es: "Glucosa, mmol/l (mg/dl)" }),
      value: (item: PortalVitalPoint) => item.glucose_mmol != null ? `${glucoseIn("mmol", item.glucose_mmol)} (${glucoseIn("mgdl", item.glucose_mmol)})` : null,
    },
    { label: ptx({ ru: "Шаги", de: "Schritte", en: "Steps", es: "Pasos" }), value: (item: PortalVitalPoint) => item.steps != null ? String(item.steps) : null },
    { label: ptx({ ru: "Сон, ч", de: "Schlaf, Std.", en: "Sleep, h", es: "Sueño, h" }), value: (item: PortalVitalPoint) => item.sleep_hours != null ? String(item.sleep_hours) : null },
    { label: ptx({ ru: "Объём талии, см", de: "Taillenumfang, cm", en: "Waist, cm", es: "Cintura, cm" }), value: (item: PortalVitalPoint) => item.waist_cm != null ? String(item.waist_cm) : null },
  ].filter((extra) => vitalsWithKeys.some(({ item }) => extra.value(item) !== null));
  const hasClinicalEntries = Boolean(
    record && (
      record.allergies.length > 0 ||
      diagnoses.length > 0 ||
      activeRecommendations.length > 0 ||
      shownMedicationCount > 0 ||
      doctors.length > 0 ||
      record.procedures.length > 0 ||
      record.examinations.length > 0 ||
      labs.length > 0 ||
      vitalsWithKeys.length > 0 ||
      vaccinations.length > 0
    ),
  );
  const cell = (value: unknown) => (value === null || value === undefined || value === "" ? <span aria-hidden="true" className="text-muted-foreground/35">—</span> : String(value));
  const age = ageOf(record?.patient?.birth_date ?? null);
  const gender: Record<string, string> = {
    male: ptx({ ru: "Мужской", de: "Männlich", en: "Male", es: "Masculino" }),
    female: ptx({ ru: "Женский", de: "Weiblich", en: "Female", es: "Femenino" }),
    diverse: ptx({ ru: "Другое", de: "Divers", en: "Other", es: "Otro" }),
  };
  const facts: [string, Text][] = [
    [ptx({ ru: "Дата рождения", de: "Geburtsdatum", en: "Date of birth", es: "Fecha de nacimiento" }), clinicalDate(record?.patient?.birth_date ?? null)],
    [ptx({ ru: "Возраст", de: "Alter", en: "Age", es: "Edad" }), age === null ? null : formatPortalAgeYears(portalLang, age)],
    [ptx({ ru: "Пол", de: "Geschlecht", en: "Gender", es: "Sexo" }), gender[record?.patient?.gender ?? ""] ?? null],
    [ptx({ ru: "Телефон", de: "Telefon", en: "Phone", es: "Teléfono" }), record?.patient?.phone ?? null],
    [ptx({ ru: "Электронная почта", de: "E-Mail", en: "Email", es: "Correo electrónico" }), record?.patient?.email ?? null],
  ];
  const dash = <span className="text-xs text-muted-foreground">—</span>;
  const listLabels = {
    more: (hidden: number) =>
      ptx({ ru: `Показать ещё ${hidden}`, de: `${hidden} weitere anzeigen`, en: `Show ${hidden} more`, es: `Mostrar ${hidden} más` }),
    less: ptx({ ru: "Свернуть", de: "Weniger anzeigen", en: "Show less", es: "Mostrar menos" }),
  };
  const columnTitle = (icon: LucideIcon, heading: string, count: number) => (
    <div className="mb-1.5 flex items-baseline gap-1.5">
      <h2 className="text-xs font-semibold text-muted-foreground sm:text-[11px]"><SectionHeading icon={icon}>{heading}</SectionHeading></h2>
      {count > 0 ? <span className="text-xs font-medium text-muted-foreground/70 sm:text-[10px]">{count}</span> : null}
    </div>
  );

  return (
    <TabShell className="portal-medical-record mt-0 w-full min-h-0 max-w-none space-y-3">
      <PageHeader
        title={copy.title}
        actions={
          <>
            <ScreenTranslateButton translation={translation} lang={portalLang} />
            <Button
              type="button"
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9 pointer-coarse:min-h-11")}
              disabled={refreshing}
              onClick={() => {
                clearApiCache("/me/medical-record");
                clearApiCache("/me/clinical");
                clearApiCache("/me/recommendations");
                setRefreshing(true);
                setError("");
                setVersion((current) => current + 1);
              }}
            >
              <RefreshCw className={cn("size-4", refreshing && "animate-spin")} />
              {copy.refresh}
            </Button>
          </>
        }
      />
      <ScreenTranslationDisclaimer translation={translation} lang={portalLang} />
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      {record ? (
        <>
          {/* The head of the staff patient card (owner 2026-11-28): who the patient is,
              allergies, diagnoses, the doctors' recommendations, the treating doctors
              and the medication in one block; the other sections follow. */}
          <section data-testid="portal-medical-summary" className="space-y-3 rounded-2xl border border-border/70 bg-card p-3 shadow-sm">
            <div className="grid grid-cols-2 gap-x-4 gap-y-2 border-b border-border/60 pb-3 text-xs sm:grid-cols-3 lg:grid-cols-5">
              {facts.map(([label, value], index) => (
                <div key={label} className={cn("min-w-0", index === facts.length - 1 && "col-span-2 sm:col-span-1")}>
                  <p className="text-xs text-muted-foreground sm:text-[11px]">{label}</p>
                  <p className="min-w-0 max-w-full break-words text-sm font-semibold text-foreground sm:text-[13px]">{value?.trim() ? value : <span className="text-muted-foreground">—</span>}</p>
                </div>
              ))}
            </div>
            <div className="grid gap-x-5 gap-y-3 lg:grid-cols-[minmax(0,1fr)_14rem]">
              <div className="min-w-0 space-y-4">
                <div className="grid gap-x-5 gap-y-3 sm:grid-cols-2 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,1.3fr)_minmax(0,1.3fr)]">
                  <div className="min-w-0 [overflow-wrap:anywhere]" data-testid="portal-medical-allergies">
                    {columnTitle(
                      splitAllergies.critical.length > 0 ? ShieldAlert : Flower2,
                      copy.allergies,
                      withoutNoKnownAllergies(record.allergies).length,
                    )}
                    {record.allergies.length === 0 ? dash : withoutNoKnownAllergies(record.allergies).length === 0 ? (
                      <p data-testid="portal-no-known-allergies" className="text-sm text-muted-foreground sm:text-[13px]">
                        {NO_KNOWN_ALLERGIES_TEXT[portalLang]}
                      </p>
                    ) : (
                      <div className="space-y-2">
                        {splitAllergies.critical.length > 0 ? (
                          <div
                            data-testid="portal-allergies-critical"
                            className="space-y-1 rounded-lg border-2 border-destructive/40 bg-destructive/[0.06] p-2 dark:border-destructive/50 dark:bg-destructive/15"
                          >
                            <p className="flex items-center gap-1 text-[11px] font-semibold text-destructive">
                              <ShieldAlert aria-hidden="true" className="size-3 shrink-0" />
                              {copy.criticalAllergies}
                            </p>
                            <ul className="space-y-1 text-sm leading-snug sm:text-[13px]">
                              {splitAllergies.critical.map((item) => {
                                const categoryText = allergyCategoryLabel(item.allergy_category, portalLang);
                                return (
                                  <li key={item.id} className="leading-snug">
                                    <span className="flex flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
                                      {categoryText ? (
                                        <span className="rounded-full border border-destructive/35 bg-destructive/10 px-1.5 py-0.5 text-[10px] font-semibold text-destructive">
                                          {categoryText}
                                        </span>
                                      ) : null}
                                      <span className="font-semibold text-destructive dark:text-red-300">
                                        {tr(item.label)}
                                      </span>
                                      {item.reaction ? (
                                        <span className="font-normal text-foreground/80"> · {tr(item.reaction)}</span>
                                      ) : null}
                                      {item.severity ? (
                                        <span className="font-normal text-destructive/90">
                                          {" "}· {allergySeverityLabel(item.severity, portalLang)}
                                        </span>
                                      ) : null}
                                    </span>
                                  </li>
                                );
                              })}
                            </ul>
                          </div>
                        ) : null}

                        {splitAllergies.other.length > 0 ? (
                          <div
                            data-testid="portal-allergies-other"
                            className="space-y-1 rounded-lg border border-border/60 bg-muted/25 p-2"
                          >
                            {splitAllergies.critical.length > 0 ? (
                              <p className="text-[11px] font-medium text-muted-foreground">
                                {copy.otherAllergies}
                              </p>
                            ) : null}
                            <ul className="space-y-1 text-sm leading-snug text-foreground sm:space-y-0.5 sm:text-[13px]">
                              {splitAllergies.other.map((item) => {
                                const categoryText = allergyCategoryLabel(item.allergy_category, portalLang);
                                return (
                                  <li key={item.id} className="leading-snug">
                                    <span className="flex flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
                                      {categoryText ? (
                                        <span className="rounded-full border border-border bg-background px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                                          {categoryText}
                                        </span>
                                      ) : null}
                                      <span className="font-medium text-foreground">{tr(item.label)}</span>
                                      {item.reaction ? (
                                        <span className="font-normal text-muted-foreground"> · {tr(item.reaction)}</span>
                                      ) : null}
                                      {item.severity ? (
                                        <span className="font-normal text-muted-foreground">
                                          {" "}· {allergySeverityLabel(item.severity, portalLang)}
                                        </span>
                                      ) : null}
                                    </span>
                                  </li>
                                );
                              })}
                            </ul>
                          </div>
                        ) : null}
                      </div>
                    )}
                  </div>
                  <div className="min-w-0 [overflow-wrap:anywhere]" data-testid="portal-medical-diagnoses">
                    <CollapsibleList
                      title={columnTitle(Stethoscope, copy.diagnoses, diagnoses.length)}
                      items={diagnoses}
                      renderItem={(item) => (
                        <li key={item.id} className={cn("leading-snug", item.parent_id && "ml-3")}>
                          <span className="flex flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
                            {item.certainty === "verdacht" ? <span className="text-sm font-medium text-amber-700 dark:text-amber-400 sm:text-[13px]">{ptx({ de: "V.a.", ru: "Подозрение:", en: "Suspected:", es: "Sospecha:" })}</span> : null}
                            {item.certainty === "zustand_nach" ? <span className="text-sm font-medium text-foreground sm:text-[13px]">{ptx({ de: "Z.n.", ru: "Состояние после:", en: "Status post:", es: "Estado tras:" })}</span> : null}
                            <span className="text-sm font-medium text-foreground sm:text-[13px]">{tr(item.label)}</span>
                            {item.icd_code ? <span className="font-mono text-xs text-muted-foreground sm:text-[11px]">{item.icd_code}</span> : null}
                            {item.status && diagnosisStatus[item.status] ? <span className="text-xs text-muted-foreground sm:text-[11px]">{diagnosisStatus[item.status]}</span> : null}
                            {[item.grade, item.laterality ? (lateralityLabel[item.laterality] ?? item.laterality) : null].filter((part) => part?.trim()).map((part) => (
                              <span key={part} className="text-xs text-muted-foreground sm:text-[11px]">{part}</span>
                            ))}
                          </span>
                          {item.diagnosed_on ? (
                            <span className="mt-0.5 block text-xs text-muted-foreground sm:text-[11px]">
                              {ptx({ ru: "Впервые выявлен", de: "Erstdiagnose", en: "First diagnosed", es: "Diagnóstico inicial" })} {clinicalDate(item.diagnosed_on)}
                            </span>
                          ) : null}
                          {item.note?.trim() ? (
                            <span data-testid="portal-medical-diagnosis-note" className="mt-0.5 block whitespace-pre-line text-xs text-foreground sm:text-[11px]">
                              {tr(item.note)}
                            </span>
                          ) : null}
                        </li>
                      )}
                      className="relative space-y-1.5 border-l border-border/70 pl-3 sm:space-y-1"
                      labels={listLabels}
                    />
                  </div>
                  <div className="min-w-0 [overflow-wrap:anywhere] sm:col-span-2 lg:col-span-1" data-testid="portal-medical-recommendations">
                    <CollapsibleList
                      title={columnTitle(ClipboardCheck, copy.recommendations, activeRecommendations.length)}
                      items={activeRecommendations}
                      renderItem={(item) => {
                        const hasMeta = Boolean(item.source_doctor_name || item.description?.trim());
                        return (
                          <li key={item.recommendation_id || item.id} className="relative pl-3 leading-snug before:absolute before:top-2 before:left-0 before:size-1.5 before:rounded-full before:bg-muted-foreground/45">
                            <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5">
                              <StaffLink to="/recommendations" className="inline-flex items-center text-sm font-medium text-foreground hover:underline sm:text-[13px] pointer-coarse:min-h-10 pointer-coarse:py-1">{tr(item.title)}</StaffLink>
                              {item.due_at ? <StatusChip>{clinicalDate(item.due_at)}</StatusChip> : null}
                            </div>
                            {hasMeta ? (
                              <ul className="mt-0.5 ml-3 list-disc text-xs leading-snug text-muted-foreground marker:text-muted-foreground/40 sm:text-[11px]">
                                {item.source_doctor_name ? <li>{ptx({ ru: "Назначил", de: "Verordnet von", en: "Recommended by", es: "Indicado por" })}: {portalRecommendationDoctor(item)}</li> : null}
                                {item.description?.trim() ? <li className="whitespace-pre-line">{tr(item.description)}</li> : null}
                              </ul>
                            ) : null}
                          </li>
                        );
                      }}
                      className="space-y-2 sm:space-y-1.5"
                      labels={listLabels}
                    />
                  </div>
                </div>
                {/* Table or cards by the column's own width: beside the menu and the side column a
                    1024 px window left the 760 px table scrolling sideways (QA 2026-12-08, T6-17). */}
                <div className="@container min-w-0" data-testid="portal-medical-medications">
                  {columnTitle(Pill, copy.medications, shownMedicationCount)}
                  {shownMedicationCount === 0 ? dash : (
                    <>
                    <div className="space-y-3 @3xl:hidden" data-testid="portal-medical-medications-mobile">
                      {medicationGroups.map((group) => (
                        <div key={group.key} className="space-y-2">
                          {medicationGroups.length > 1 || group.key === "planned" || group.key === "hold" || group.key === "ended" ? (
                            <p className="rounded-md bg-muted/60 px-2.5 py-1 text-xs font-semibold text-muted-foreground">{group.label}</p>
                          ) : null}
                          <div className="space-y-2">
                            {group.rows.map((item) => {
                              const strengthForm = [item.staerke, item.form].filter((part) => part?.trim()).join(" · ");
                              const hasAnyDose = Boolean(item.dose_morgens?.trim() || item.dose_mittags?.trim() || item.dose_abends?.trim() || item.dose_nachts?.trim());
                              const dosageSlots = [
                                [ptx({ ru: "Утро", de: "Morgens", en: "Morning", es: "Mañana" }), item.dose_morgens],
                                [ptx({ ru: "День", de: "Mittags", en: "Noon", es: "Mediodía" }), item.dose_mittags],
                                [ptx({ ru: "Вечер", de: "Abends", en: "Evening", es: "Tarde" }), item.dose_abends],
                                [ptx({ ru: "Ночь", de: "Nacht", en: "Night", es: "Noche" }), item.dose_nachts],
                              ] as const;
                              return (
                                <article
                                  key={item.id}
                                  className={cn(
                                    "min-w-0 space-y-2 rounded-xl border border-border/60 p-3 [overflow-wrap:anywhere]",
                                    group.key === "ended" ? "bg-rose-50/70 dark:bg-rose-950/20" : group.key === "hold" ? "bg-amber-50/70 dark:bg-amber-950/20" : "bg-background",
                                  )}
                                >
                                  <div className="flex flex-wrap items-start justify-between gap-2">
                                    <div className="min-w-0 flex-1">
                                      <p className="text-sm font-semibold leading-snug text-foreground">{item.wirkstoff || item.handelsname || "—"}</p>
                                      {item.handelsname && item.wirkstoff && item.handelsname !== item.wirkstoff ? (
                                        <p className="mt-0.5 text-xs text-muted-foreground">{item.handelsname}</p>
                                      ) : null}
                                    </div>
                                    {strengthForm ? (
                                      <span className="shrink-0 rounded-md border border-border/60 bg-muted/40 px-2 py-0.5 font-mono text-xs font-medium text-foreground">{strengthForm}</span>
                                    ) : null}
                                  </div>
                                  {item.einnahme_bis ? (
                                    <p className={cn("text-xs font-semibold", group.key === "ended" ? "text-rose-700 dark:text-rose-400" : "text-emerald-700 dark:text-emerald-400")}>
                                      {group.key === "ended"
                                        ? ptx({ ru: "Приём завершён", de: "Einnahme beendet", en: "Ended on", es: "Finalizada el" })
                                        : ptx({ ru: "Приём до", de: "Einnahme bis", en: "Take until", es: "Tomar hasta" })}{" "}
                                      {clinicalDate(item.einnahme_bis)}
                                    </p>
                                  ) : null}
                                  {group.key === "hold" && (item.hold_from || item.hold_until) ? (
                                    <p className="text-xs font-semibold text-amber-800 dark:text-amber-300">
                                      {item.hold_from ? `${ptx({ ru: "с", de: "seit", en: "since", es: "desde" })} ${clinicalDate(item.hold_from)} ` : ""}
                                      {item.hold_until ? `${ptx({ ru: "до", de: "bis", en: "until", es: "hasta" })} ${clinicalDate(item.hold_until)}` : ""}
                                    </p>
                                  ) : null}
                                  {hasAnyDose ? (
                                    <div className="space-y-1">
                                      <div className="grid grid-cols-4 gap-1 rounded-lg border border-border/50 bg-muted/30 p-1.5 text-center">
                                        {dosageSlots.map(([slotLabel, slotValue]) => (
                                          <div key={slotLabel} className="min-w-0">
                                            <span className="block truncate text-[11px] text-muted-foreground">{slotLabel}</span>
                                            <span className="mt-0.5 block font-mono text-sm font-semibold tabular-nums text-foreground">{dose(slotValue)}</span>
                                          </div>
                                        ))}
                                      </div>
                                      {item.einheit?.trim() ? (
                                        <p className="text-right text-xs text-muted-foreground">{ptx({ ru: "Ед.", de: "Einheit", en: "Unit", es: "Ud." })}: {item.einheit}</p>
                                      ) : null}
                                    </div>
                                  ) : item.einheit?.trim() ? (
                                    <p className="text-xs text-muted-foreground">{ptx({ ru: "Ед.", de: "Einheit", en: "Unit", es: "Ud." })}: {item.einheit}</p>
                                  ) : null}
                                  {item.hinweis?.trim() ? (
                                    <p className="whitespace-pre-line text-xs leading-5 text-foreground">
                                      <span className="font-medium text-muted-foreground">{ptx({ ru: "Указания", de: "Hinweise", en: "Instructions", es: "Indicaciones" })}: </span>
                                      {tr(item.hinweis)}
                                    </p>
                                  ) : null}
                                  {item.grund?.trim() ? (
                                    <p className="text-xs leading-5 text-muted-foreground">
                                      <span className="font-medium">{ptx({ ru: "Показание", de: "Grund", en: "Reason", es: "Motivo" })}: </span>
                                      <span className="text-foreground">{tr(item.grund)}</span>
                                    </p>
                                  ) : null}
                                  {item.note?.trim() ? (
                                    <p data-testid="portal-medical-medication-note" className="whitespace-pre-line text-xs leading-5 text-foreground">
                                      <span className="font-medium text-muted-foreground">{ptx({ ru: "Примечание", de: "Notiz", en: "Note", es: "Nota" })}: </span>
                                      {tr(item.note)}
                                    </p>
                                  ) : null}
                                </article>
                              );
                            })}
                          </div>
                        </div>
                      ))}
                    </div>
                    <div className="hidden overflow-hidden rounded-lg border border-border/60 @3xl:block">
          <div className="overflow-x-auto">
            <table className="w-full min-w-[760px] border-collapse text-left text-xs">
              <thead className="border-b border-border/40">
                <tr>
                  <th scope="col" className={headCell}>{ptx({ ru: "Действующее вещество", de: "Wirkstoff", en: "Active substance", es: "Principio activo" })}</th>
                  <th scope="col" className={headCell}>{ptx({ ru: "Торговое название", de: "Handelsname", en: "Brand name", es: "Nombre comercial" })}</th>
                  <th scope="col" className={headCell}>{ptx({ ru: "Дозировка", de: "Stärke", en: "Strength", es: "Dosis" })}</th>
                  <th scope="col" className={headCell}>{ptx({ ru: "Форма", de: "Form", en: "Form", es: "Forma" })}</th>
                  <th scope="col" className={headDoseCell}>{ptx({ ru: "Утро", de: "Morgens", en: "Morning", es: "Mañana" })}</th>
                  <th scope="col" className={headDoseCell}>{ptx({ ru: "День", de: "Mittags", en: "Noon", es: "Mediodía" })}</th>
                  <th scope="col" className={headDoseCell}>{ptx({ ru: "Вечер", de: "Abends", en: "Evening", es: "Tarde" })}</th>
                  <th scope="col" className={headDoseCell}>{ptx({ ru: "Ночь", de: "Zur Nacht", en: "Night", es: "Noche" })}</th>
                  <th scope="col" className={headCell}>{ptx({ ru: "Ед.", de: "Einheit", en: "Unit", es: "Ud." })}</th>
                  <th scope="col" className={headCell}>{ptx({ ru: "Указания", de: "Hinweise", en: "Instructions", es: "Indicaciones" })}</th>
                  <th scope="col" className={headCell}>{ptx({ ru: "Показание", de: "Grund", en: "Reason", es: "Motivo" })}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/30">
                {medicationGroups.map((group) => (
                  <Fragment key={group.key}>
                    {medicationGroups.length > 1 || group.key === "planned" || group.key === "hold" || group.key === "ended" ? (
                      <tr><td colSpan={11} className="bg-muted/55 px-2.5 py-1.5 text-[11px] font-semibold text-muted-foreground">{group.label}</td></tr>
                    ) : null}
                    {group.rows.map((item) => (
                  <tr key={item.id} className={cn(group.key === "ended" ? "bg-rose-50/70 dark:bg-rose-950/20" : group.key === "hold" ? "bg-amber-50/70 dark:bg-amber-950/20" : "even:bg-muted/20")}>
                    <td className={cn(bodyCell, "font-medium")}>{item.wirkstoff || "—"}</td>
                    <td className={bodyCell}>
                      {item.handelsname}
                      {item.einnahme_bis ? (
                        <span className={cn("mt-0.5 block text-[10px] font-semibold", group.key === "ended" ? "text-rose-700 dark:text-rose-400" : "text-emerald-700 dark:text-emerald-400")}>
                          {group.key === "ended"
                            ? ptx({ ru: "Приём завершён", de: "Einnahme beendet", en: "Ended on", es: "Finalizada el" })
                            : ptx({ ru: "Приём до", de: "Einnahme bis", en: "Take until", es: "Tomar hasta" })}{" "}
                          {clinicalDate(item.einnahme_bis)}
                        </span>
                      ) : null}
                      {group.key === "hold" && (item.hold_from || item.hold_until) ? (
                        <span className="mt-0.5 block text-[10px] font-semibold text-amber-800 dark:text-amber-300">
                          {item.hold_from ? `${ptx({ ru: "с", de: "seit", en: "since", es: "desde" })} ${clinicalDate(item.hold_from)} ` : ""}
                          {item.hold_until ? `${ptx({ ru: "до", de: "bis", en: "until", es: "hasta" })} ${clinicalDate(item.hold_until)}` : ""}
                        </span>
                      ) : null}
                    </td>
                    <td className={cn(bodyCell, "font-mono")}>{item.staerke}</td>
                    <td className={bodyCell}>{item.form}</td>
                    <td className={bodyDoseCell}>{dose(item.dose_morgens)}</td>
                    <td className={bodyDoseCell}>{dose(item.dose_mittags)}</td>
                    <td className={bodyDoseCell}>{dose(item.dose_abends)}</td>
                    <td className={bodyDoseCell}>{dose(item.dose_nachts)}</td>
                    <td className={cn(bodyCell, "whitespace-nowrap")}>{item.einheit}</td>
                    <td className={cn(bodyCell, "whitespace-pre-line")}>
                      {tr(item.hinweis)}
                      {item.note?.trim() ? <span className="block text-muted-foreground">{tr(item.note)}</span> : null}
                    </td>
                    <td className={bodyCell}>{tr(item.grund)}</td>
                  </tr>
                    ))}
                  </Fragment>
                ))}
              </tbody>
            </table>
          </div>
                    </div>
                    </>
                  )}
                </div>
              </div>
              <aside data-testid="portal-medical-doctors" className="min-w-0 border-t border-border/60 pt-3 [overflow-wrap:anywhere] lg:-my-3 lg:-mr-3 lg:self-stretch lg:rounded-r-2xl lg:border-l lg:border-t-0 lg:bg-muted/30 lg:p-3">
                <CollapsibleList
                  title={columnTitle(UsersRound, copy.doctors, doctors.length)}
                  items={doctors}
                  renderItem={(doctor) => {
                    const specialty =
                      portalLang === "de"
                        ? (doctor.fachbereich_de ?? doctor.fachbereich)
                        : portalLang === "ru"
                          ? (doctor.fachbereich_ru ?? doctor.fachbereich)
                          : tr(doctor.fachbereich_de ?? doctor.fachbereich);
                    return (
                      <li key={doctor.id} className="leading-snug">
                        {doctor.fachbereich ? <p className="text-xs font-semibold text-sky-700 dark:text-sky-400 sm:text-[11px]">{specialty}</p> : null}
                        <p className="text-sm text-foreground sm:text-[13px]">{doctorNameWithTitle(doctor.title, doctor.name)}</p>
                        {doctor.treating ? (
                          <span className="mt-1 inline-flex rounded-full border border-emerald-200 bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-200 sm:px-1.5 sm:text-[10px]">
                            {ptx({ ru: "Лечащий", de: "Behandelnd", en: "Treating", es: "Médico tratante" })}
                          </span>
                        ) : null}
                      </li>
                    );
                  }}
                  className="space-y-2 sm:space-y-1.5"
                  labels={listLabels}
                />
              </aside>
            </div>
          </section>

          {!hasClinicalEntries ? <div className="rounded-xl border border-border/70 bg-card p-3"><EmptyCell>{copy.empty}</EmptyCell></div> : null}

          {record.procedures.length > 0 ? renderMedicalRecordSection(Activity, copy.procedures, "portal-medical-procedures", record.procedures.length, renderMedicalRecordRows(record.procedures, (item) => (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span className={rowTitle}>{tr(item.label)}</span>
              {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
              {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
            </div>
          ))) : null}

          {record.examinations.length > 0 ? (
            <PortalExaminations
              rows={record.examinations.map((item) => ({
                id: item.id,
                title: <span className={rowTitle}>{tr(item.title)}</span>,
                meta: (
                  <>
                    {item.kind?.trim() ? <StatusChip>{examinationKindLabel[item.kind] ?? tr((portalLang === "ru" ? item.kind_name_ru : item.kind_name_de) ?? item.kind)}</StatusChip> : null}
                    {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
                    {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
                  </>
                ),
                result: item.result ? tr(item.result) : null,
              }))}
              labels={{
                expandAll: ptx({ ru: "Развернуть все", de: "Alle aufklappen", en: "Expand all", es: "Desplegar todo" }),
                collapseAll: ptx({ ru: "Свернуть все", de: "Alle zuklappen", en: "Collapse all", es: "Plegar todo" }),
              }}
            >
              {(body, actions) => renderMedicalRecordSection(FlaskConical, copy.examinations, "portal-medical-examinations", record.examinations.length, body, actions)}
            </PortalExaminations>
          ) : null}

          {labs.length > 0 ? renderMedicalRecordSection(Droplet, copy.labs, "portal-medical-labs", labs.length, (
            <div className="flex flex-col gap-3 p-3 sm:flex-row sm:items-center sm:justify-between sm:px-4 sm:py-3.5">
              <div className="min-w-0 flex-1 space-y-2">
                <div className="flex flex-wrap items-center gap-1.5">
                  {abnormalLabCount > 0 ? (
                    <Badge
                      variant="outline"
                      className="rounded-full border-rose-300/70 bg-rose-50/70 text-[11px] font-semibold text-rose-700 dark:border-rose-900/60 dark:bg-rose-950/40 dark:text-rose-300"
                    >
                      {ptx({
                        ru: `Отклонения: ${abnormalLabCount}`,
                        de: `Auffällig: ${abnormalLabCount}`,
                        en: `Out of range: ${abnormalLabCount}`,
                        es: `Fuera de rango: ${abnormalLabCount}`,
                      })}
                    </Badge>
                  ) : null}
                  {latestLabDate ? (
                    <Badge variant="outline" className="rounded-full text-[11px] text-muted-foreground">
                      {ptx({ ru: "Последний анализ", de: "Letzter Wert", en: "Latest", es: "Último" })}: {formatLabDate(latestLabDate)}
                    </Badge>
                  ) : null}
                  {labGroups.slice(0, 6).map((group) => (
                    <span
                      key={group.key}
                      className="inline-flex items-center gap-1 rounded-full border border-border/60 bg-muted/35 px-2 py-0.5 text-[11px] text-foreground"
                    >
                      <span className="truncate max-w-[14rem]">{group.label}</span>
                      <span className="font-mono text-[10px] text-muted-foreground">{group.rows.length}</span>
                    </span>
                  ))}
                  {labGroups.length > 6 ? (
                    <span className="text-[11px] text-muted-foreground">
                      +{labGroups.length - 6}
                    </span>
                  ) : null}
                </div>
              </div>
              <div className="flex w-full shrink-0 sm:w-auto sm:justify-end">
                <StaffLink
                  to="/lab-results"
                  data-testid="portal-medical-labs-link"
                  className="inline-flex min-h-11 w-full items-center justify-center gap-2 rounded-lg bg-primary px-3.5 py-2 text-xs font-medium text-primary-foreground transition-colors hover:bg-primary/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
                >
                  {copy.openLabs}
                  <ArrowUpRight aria-hidden="true" className="size-3.5 shrink-0" />
                </StaffLink>
              </div>
            </div>
          )) : null}

          {vitalsWithKeys.length > 0 ? renderMedicalRecordSection(Gauge, copy.vitals, "portal-medical-vitals", vitalsWithKeys.length, (
            <div className="@container min-w-0">
              <div className="space-y-2 p-3 @2xl:hidden" data-testid="portal-medical-vitals-mobile">
                {vitalsWithKeys.map(({ item, rowKey }) => {
                  const bpValue = item.bp_systolic != null || item.bp_diastolic != null
                    ? `${item.bp_systolic ?? "—"}/${item.bp_diastolic ?? "—"}`
                    : null;
                  const entries = [
                    { label: ptx({ ru: "Давление", de: "Blutdruck", en: "Blood pressure", es: "Tensión arterial" }), value: bpValue },
                    { label: ptx({ ru: "Пульс", de: "Puls", en: "Heart rate", es: "Pulso" }), value: item.heart_rate != null ? String(item.heart_rate) : null },
                    { label: ptx({ ru: "Темп., °C", de: "Temp., °C", en: "Temp., °C", es: "Temp., °C" }), value: item.temperature_c != null && item.temperature_c !== "" ? String(item.temperature_c) : null },
                    { label: "SpO₂, %", value: item.oxygen_saturation != null ? String(item.oxygen_saturation) : null },
                    { label: ptx({ ru: "Вес, кг", de: "Gewicht, kg", en: "Weight, kg", es: "Peso, kg" }), value: item.weight_kg != null && item.weight_kg !== "" ? String(item.weight_kg) : null },
                    { label: ptx({ ru: "ИМТ", de: "BMI", en: "BMI", es: "IMC" }), value: item.bmi != null && item.bmi !== "" ? String(item.bmi) : null },
                    ...extraVitals.map((extra) => ({ label: extra.label, value: extra.value(item) })),
                  ].filter((entry) => entry.value !== null);
                  return (
                    <article key={rowKey} className="min-w-0 space-y-2 rounded-xl border border-border/50 bg-background p-3">
                      <p className="text-xs font-semibold text-muted-foreground">{clinicalDate(appDateKeyOf(item.measured_at))}</p>
                      <dl className="grid grid-cols-2 gap-x-4 gap-y-2">
                        {(entries.length > 0 ? entries : [{ label: copy.vitals, value: "—" }]).map((entry) => (
                          <div key={entry.label} className="min-w-0">
                            <dt className="text-xs text-muted-foreground">{entry.label}</dt>
                            <dd className="font-mono text-sm font-semibold tabular-nums text-foreground">{entry.value}</dd>
                          </div>
                        ))}
                      </dl>
                    </article>
                  );
                })}
              </div>
              <div className="hidden overflow-x-auto @2xl:block">
                <table className="w-full min-w-[640px] border-collapse text-left text-xs">
                  <thead className="border-b border-border/40">
                    <tr>
                      <th scope="col" className={headCell}>{ptx({ ru: "Дата", de: "Datum", en: "Date", es: "Fecha" })}</th>
                      <th scope="col" className={headCell}>{ptx({ ru: "Давление", de: "Blutdruck", en: "Blood pressure", es: "Tensión arterial" })}</th>
                      <th scope="col" className={headCell}>{ptx({ ru: "Пульс", de: "Puls", en: "Heart rate", es: "Pulso" })}</th>
                      <th scope="col" className={headCell}>{ptx({ ru: "Температура, °C", de: "Temperatur, °C", en: "Temperature, °C", es: "Temperatura, °C" })}</th>
                      <th scope="col" className={headCell}>SpO₂, %</th>
                      <th scope="col" className={headCell}>{ptx({ ru: "Вес, кг", de: "Gewicht, kg", en: "Weight, kg", es: "Peso, kg" })}</th>
                      <th scope="col" className={headCell}>{ptx({ ru: "ИМТ", de: "BMI", en: "BMI", es: "IMC" })}</th>
                      {extraVitals.map((extra) => <th key={extra.label} scope="col" className={headCell}>{extra.label}</th>)}
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border/30">
                    {vitalsWithKeys.map(({ item, rowKey }) => (
                      <tr key={rowKey} className="even:bg-muted/20">
                        <td className={cn(bodyCell, "whitespace-nowrap")}>{clinicalDate(appDateKeyOf(item.measured_at))}</td>
                        <td className={cn(bodyCell, "font-mono")}>
                          {item.bp_systolic != null || item.bp_diastolic != null
                            ? `${item.bp_systolic ?? "—"}/${item.bp_diastolic ?? "—"}`
                            : cell(null)}
                        </td>
                        <td className={cn(bodyCell, "font-mono")}>{cell(item.heart_rate)}</td>
                        <td className={cn(bodyCell, "font-mono")}>{cell(item.temperature_c)}</td>
                        <td className={cn(bodyCell, "font-mono")}>{cell(item.oxygen_saturation)}</td>
                        <td className={cn(bodyCell, "font-mono")}>{cell(item.weight_kg)}</td>
                        <td className={cn(bodyCell, "font-mono")}>{cell(item.bmi)}</td>
                        {extraVitals.map((extra) => <td key={extra.label} className={cn(bodyCell, "font-mono")}>{cell(extra.value(item))}</td>)}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )) : null}

          {vaccinations.length > 0 ? renderMedicalRecordSection(Syringe, copy.vaccination, "portal-medical-vaccination", vaccinations.length, (
            <>
              {record.vaccination_updated_at ? (
                <p className="px-4 pt-3 text-xs text-muted-foreground" data-testid="portal-vaccination-updated">
                  {ptx({ ru: "Обновлено", de: "Aktualisiert", en: "Updated", es: "Actualizado" })}: {clinicalDate(appDateKeyOf(record.vaccination_updated_at))}
                </p>
              ) : null}
              {vaccinations.length > 0 ? renderMedicalRecordRows(vaccinations.map((item) => ({ ...item, id: `${item.disease}:${item.disease_other ?? ""}` })), (item) => {
                const facts = [
                  [ptx({ ru: "Дозы", de: "Dosen", en: "Doses", es: "Dosis" }), vaccinationDoseProgress(item, portalLang)],
                  [ptx({ ru: "Последняя прививка", de: "Letzte Impfung", en: "Last dose", es: "Última dosis" }), item.last_vaccinated_on ? clinicalDate(item.last_vaccinated_on) : null],
                  [ptx({ ru: "Следующая прививка", de: "Nächste Impfung fällig", en: "Next dose due", es: "Próxima dosis" }), item.next_booster_due ? clinicalDate(item.next_booster_due) : null],
                ].filter((fact): fact is [string, string] => Boolean(fact[1]));
                return (
                  <div data-testid="portal-vaccination-row" className="flex flex-col gap-1 sm:flex-row sm:items-center sm:gap-3">
                    <span className={cn(rowTitle, "sm:min-w-[12rem]")}>{vaccinationDiseaseName(item.disease, item.disease_other, portalLang)}</span>
                    <StatusChip tone={VACCINATION_TONES[item.status] ?? "neutral"}>{vaccinationStatusName(item.status, portalLang)}</StatusChip>
                    {facts.length > 0 ? (
                      <span className={cn(rowMeta, "tabular-nums sm:ml-auto")}>{facts.map(([label, value]) => `${label}: ${value}`).join(" · ")}</span>
                    ) : null}
                  </div>
                );
              }) : null}
            </>
          )) : null}
        </>
      ) : null}
    </TabShell>
  );
}
