import { Fragment, useEffect, useState } from "react";
import { Activity, ClipboardCheck, FlaskConical, Gauge, RefreshCw, TestTubes, Flower2, Pill, Stethoscope, Syringe, UsersRound, type LucideIcon } from "lucide-react";

import { ScreenTranslateButton, useScreenTranslation } from "@/components/screen-translation";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { Banner, EmptyCell, PageHeader, TabLoader, TabShell, tokens } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKeyOf, appWallClock, parseDateKey } from "@/lib/app-time-zone";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import type { PortalRecommendationItem } from "./model/portal-shared";
import type { PortalVitalPoint } from "./ui/portal-vitals-trends";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { allergySeverityLabel } from "./model/allergy-severity";

/**
 * The patient's own medical record (owner 2026-11-28): the sections of the
 * staff patient card, read-only. The server sends a fixed list of fields
 * (`GET /me/clinical`); nothing here is hidden by the page.
 */
type Text = string | null;
type Diagnosis = {
  id: string; parent_id: Text; kind: Text; label: Text; icd_code: Text; grade: Text; laterality: Text;
  status: Text; certainty: Text; diagnosed_on: Text; provider_name: Text; doctor_name: Text; doctor_title: Text;
};
type Allergy = { id: string; label: Text; reaction: Text; severity: Text };
type Medication = {
  id: string; handelsname: Text; wirkstoff: Text; staerke: Text; form: Text;
  dose_morgens: Text; dose_mittags: Text; dose_abends: Text; dose_nachts: Text;
  einheit: Text; einnahmeform: Text; hinweis: Text; grund: Text; einnahme_von: Text; einnahme_bis: Text;
};
type Procedure = { id: string; label: Text; performed_on: Text; provider_name: Text; doctor_name: Text; doctor_title: Text };
type Examination = Procedure & { kind: Text; title: Text; status: Text; result: Text };
type MedicationState = Medication & { category: Text; status: Text; on_hold: boolean; hold_from: Text; hold_until: Text };
type LabResult = {
  id: string; measured_at: string; panel: Text; laboratory_name: Text; analyte_name: string;
  result_text: string; unit: Text; reference_text: Text; abnormal_flag: string;
};
type Doctor = { id: string; name: Text; title: Text; fachbereich: Text; fachbereich_ru?: Text; fachbereich_de?: Text; treating: boolean };
type MedicalRecord = {
  diagnoses: Diagnosis[]; allergies: Allergy[]; medications: Medication[]; procedures: Procedure[];
  examinations: Examination[]; vaccination: Text;
  patient?: { birth_date: Text; gender: Text; phone: Text; email: Text } | null;
  doctors?: Doctor[];
  medication_list?: MedicationState[];
  lab_results?: LabResult[];
  vitals_history?: PortalVitalPoint[];
};

const AGE_YEARS: PluralWords = { ru: ["год", "года", "лет"], de: ["Jahr", "Jahre"] };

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

/** A sub-diagnosis follows the diagnosis it belongs to, as in the staff card's tree. */
function diagnosisTree(items: Diagnosis[]): Diagnosis[] {
  const ids = new Set(items.map((item) => item.id));
  const out: Diagnosis[] = [];
  const add = (parent: string | null) => {
    for (const item of items) {
      const own = item.parent_id && ids.has(item.parent_id) ? item.parent_id : null;
      if (own === parent && !out.includes(item)) {
        out.push(item);
        add(item.id);
      }
    }
  };
  add(null);
  return out;
}

function doctorLine(item: { provider_name: Text; doctor_name: Text; doctor_title: Text }): string {
  return [[item.doctor_title, item.doctor_name].filter(Boolean).join(" "), item.provider_name].filter(Boolean).join(" · ");
}

export function PatientMedicalRecordPage() {
  const { lang, t } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [record, setRecord] = useState<MedicalRecord | null>(null);
  const [error, setError] = useState("");
  const [recommendations, setRecommendations] = useState<PortalRecommendationItem[]>([]);
  const [refreshing, setRefreshing] = useState(false);
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setRefreshing(version > 0);
    setError("");
    const clinicalRequest = apiFetch<MedicalRecord>("/me/clinical", { cache: "no-store" })
      .then((value) => { if (!cancelled) setRecord(value); })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : tx("Не удалось загрузить медицинскую карту", "Die medizinische Akte konnte nicht geladen werden"));
      });
    const recommendationsRequest = apiFetch<PortalRecommendationItem[]>("/me/recommendations", { cache: "no-store" })
      .then((value) => { if (!cancelled) setRecommendations(value); })
      .catch(() => undefined);
    void Promise.allSettled([clinicalRequest, recommendationsRequest]).finally(() => {
      if (!cancelled) setRefreshing(false);
    });
    return () => { cancelled = true; };
  }, [version]);

  const diagnoses = record ? diagnosisTree(record.diagnoses) : [];
  const medicationList: MedicationState[] = record?.medication_list
    ?? (record?.medications ?? []).map((item) => ({ ...item, category: null, status: "aktiv", on_hold: false, hold_from: null, hold_until: null }));
  const activeRecommendations = recommendations.filter((item) => !["completed", "declined", "cancelled", "superseded"].includes(item.status));

  const translation = useScreenTranslation(
    [
      ...diagnoses.map((item) => item.label),
      ...(record?.allergies ?? []).flatMap((item) => [item.label, item.reaction]),
      ...activeRecommendations.flatMap((item) => [item.title, item.description]),
      ...medicationList.flatMap((item) => [item.hinweis, item.grund]),
      ...(record?.procedures ?? []).map((item) => item.label),
      ...(record?.examinations ?? []).flatMap((item) => [item.title, item.kind, item.result]),
      record?.vaccination,
    ],
    lang,
  );
  const { tr } = translation;

  const title = tx("Медицинская карта", "Medizinische Akte");
  if (!record && !error) {
    return <div className="min-h-[320px]"><TabLoader /></div>;
  }

  const diagnosisStatus: Record<string, string> = {
    chronic: tx("Хронический", "Chronisch"),
    resolved: tx("Завершён", "Abgeschlossen"),
  };
  const empty = tx("Записей нет", "Keine Einträge");

  // The layout of the staff patient card (owner 2026-11-28): a framed section
  // with a header line and a counter, compact rows, the medication as a table.
  function section(icon: LucideIcon, heading: string, testId: string, count: number | null, body: React.ReactNode) {
    return (
      <section data-testid={testId} className="min-w-0 rounded-xl border border-border/70 bg-card">
        <header className="flex flex-wrap items-center gap-2 border-b border-border/60 px-3 py-3 sm:px-4">
          <h2 className="min-w-0 text-sm font-semibold text-foreground"><SectionHeading icon={icon}>{heading}</SectionHeading></h2>
          {count === null ? null : <Badge variant="outline" className="rounded-full text-xs sm:text-[11px]">{count}</Badge>}
        </header>
        {body}
      </section>
    );
  }
  function rows<T extends { id: string }>(items: T[], render: (item: T) => React.ReactNode, rowClass = "border-border/50 bg-background") {
    return (
      <div className="space-y-1.5 p-3">
        {items.map((item) => (
          <div key={item.id} className={cn("min-w-0 rounded-lg border px-3 py-2 [overflow-wrap:anywhere]", rowClass)}>{render(item)}</div>
        ))}
      </div>
    );
  }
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
  const medicationGroupLabels: Record<string, string> = {
    dauer: tx("Постоянная", "Dauermedikation"),
    besondere: tx("В особое время", "Zu besonderen Zeiten"),
    selbst: tx("Самолечение", "Selbstmedikation"),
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
      label: tx("Другое", "Weitere"),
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
      label: tx("Запланирована", "Geplant"),
      rows: medicationList.filter(plannedMedication),
    },
    {
      key: "hold",
      label: tx("На паузе", "Pausiert"),
      rows: medicationList.filter(heldMedication),
    },
    {
      key: "ended",
      label: tx("Приём завершён", "Einnahme beendet"),
      rows: medicationList.filter(endedMedication),
    },
  ].filter((group) => group.rows.length > 0);
  const labFlagClass = (flag: string) => flag === "normal" ? "text-emerald-700 dark:text-emerald-400" : ["low", "high", "abnormal"].includes(flag) ? "text-rose-700 dark:text-rose-400" : "text-foreground";
  const labs = record?.lab_results ?? [];
  const vitals = [...(record?.vitals_history ?? [])].reverse();
  const hasClinicalEntries = Boolean(
    record && (
      record.allergies.length > 0 ||
      diagnoses.length > 0 ||
      activeRecommendations.length > 0 ||
      medicationList.length > 0 ||
      doctors.length > 0 ||
      record.procedures.length > 0 ||
      record.examinations.length > 0 ||
      labs.length > 0 ||
      vitals.length > 0 ||
      Boolean(record.vaccination?.trim())
    ),
  );
  const cell = (value: unknown) => (value === null || value === undefined || value === "" ? <span aria-hidden="true" className="text-muted-foreground/35">—</span> : String(value));
  const age = ageOf(record?.patient?.birth_date ?? null);
  const gender: Record<string, string> = { male: tx("Мужской", "Männlich"), female: tx("Женский", "Weiblich"), diverse: tx("Другое", "Divers") };
  const facts: [string, Text][] = [
    [tx("Дата рождения", "Geburtsdatum"), clinicalDate(record?.patient?.birth_date ?? null)],
    [tx("Возраст", "Alter"), age === null ? null : formatCount(lang, age, AGE_YEARS)],
    [tx("Пол", "Geschlecht"), gender[record?.patient?.gender ?? ""] ?? null],
    [tx("Телефон", "Telefon"), record?.patient?.phone ?? null],
    [tx("Электронная почта", "E-Mail"), record?.patient?.email ?? null],
  ];
  const dash = <span className="text-xs text-muted-foreground">—</span>;
  const columnTitle = (icon: LucideIcon, heading: string, count: number) => (
    <div className="mb-1.5 flex items-baseline gap-1.5">
      <h2 className="text-xs font-semibold text-muted-foreground sm:text-[11px]"><SectionHeading icon={icon}>{heading}</SectionHeading></h2>
      {count > 0 ? <span className="text-xs font-medium text-muted-foreground/70 sm:text-[10px]">{count}</span> : null}
    </div>
  );

  return (
    <TabShell className="portal-medical-record mt-0 w-full min-h-0 max-w-none space-y-3">
      <PageHeader
        title={title}
        actions={
          <>
            <ScreenTranslateButton translation={translation} lang={lang} />
            <Button
              type="button"
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9 pointer-coarse:min-h-11")}
              disabled={refreshing}
              onClick={() => {
                clearApiCache("/me/medical-record");
                clearApiCache("/me/clinical");
                clearApiCache("/me/recommendations");
                setVersion((current) => current + 1);
              }}
            >
              <RefreshCw className={cn("size-4", refreshing && "animate-spin")} />
              {t.common_refresh}
            </Button>
          </>
        }
      />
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
                <div className="grid gap-x-5 gap-y-3 sm:grid-cols-2 lg:grid-cols-[0.8fr_1.3fr_1.3fr]">
                  <div className="min-w-0" data-testid="portal-medical-allergies">
                    {columnTitle(Flower2, tx("Аллергии", "Allergien"), record.allergies.length)}
                    {record.allergies.length === 0 ? dash : (
                      <ul className="space-y-1 text-sm font-medium leading-snug text-orange-700 dark:text-orange-400 sm:space-y-0.5 sm:text-[13px]">
                        {record.allergies.map((item) => (
                          <li key={item.id}>
                            {tr(item.label)}
                            {item.reaction ? <span className="font-normal text-muted-foreground"> · {tr(item.reaction)}</span> : null}
                            {item.severity ? <span className="font-normal text-muted-foreground"> · {allergySeverityLabel(item.severity, lang === "de" ? "de" : "ru")}</span> : null}
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  <div className="min-w-0" data-testid="portal-medical-diagnoses">
                    {columnTitle(Stethoscope, tx("Диагнозы", "Diagnosen"), diagnoses.length)}
                    {diagnoses.length === 0 ? dash : (
                      <ul className="relative space-y-1.5 border-l border-border/70 pl-3 sm:space-y-1">
                        {diagnoses.map((item) => (
                          <li key={item.id} className={cn("leading-snug", item.parent_id && "ml-3")}>
                            <span className="flex flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
                              {item.certainty === "verdacht" ? <span className="text-sm font-medium text-amber-700 dark:text-amber-400 sm:text-[13px]">V.a.</span> : null}
                              {item.certainty === "zustand_nach" ? <span className="text-sm font-medium text-foreground sm:text-[13px]">Z.n.</span> : null}
                              <span className="text-sm font-medium text-sky-700 dark:text-sky-400 sm:text-[13px]">{tr(item.label)}</span>
                              {item.icd_code ? <span className="font-mono text-xs text-muted-foreground sm:text-[11px]">{item.icd_code}</span> : null}
                              {item.status && diagnosisStatus[item.status] ? <span className="text-xs text-muted-foreground sm:text-[11px]">{diagnosisStatus[item.status]}</span> : null}
                              {[item.grade, item.laterality].filter((part) => part?.trim()).map((part) => (
                                <span key={part} className="text-xs text-muted-foreground sm:text-[11px]">{part}</span>
                              ))}
                            </span>
                            {item.diagnosed_on ? (
                              <span className="mt-0.5 block text-xs text-muted-foreground sm:text-[11px]">{tx("Впервые выявлен", "Erstdiagnose")} {clinicalDate(item.diagnosed_on)}</span>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  <div className="min-w-0" data-testid="portal-medical-recommendations">
                    {columnTitle(ClipboardCheck, tx("Рекомендации", "Empfehlungen"), activeRecommendations.length)}
                    {activeRecommendations.length === 0 ? dash : (
                      <ul className="list-disc space-y-1.5 pl-4 marker:text-muted-foreground/50 sm:space-y-1 sm:pl-3.5">
                        {activeRecommendations.map((item) => (
                          <li key={item.recommendation_id || item.id} className="leading-snug">
                            <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
                              <StaffLink to="/recommendations" className="inline-flex min-h-11 items-center py-1 text-sm font-medium text-foreground hover:underline sm:min-h-0 sm:py-0 sm:text-[13px] pointer-coarse:min-h-11 pointer-coarse:py-1">{tr(item.title)}</StaffLink>
                              {item.due_at ? <StatusChip>{clinicalDate(item.due_at)}</StatusChip> : null}
                            </div>
                            <ul className="mt-0.5 ml-3.5 list-disc text-xs leading-snug text-muted-foreground marker:text-muted-foreground/40 sm:text-[11px]">
                              {item.source_doctor_name ? <li>{tx("Назначил", "Verordnet von")}: {item.source_doctor_name}</li> : null}
                              {item.description?.trim() ? <li className="whitespace-pre-line">{tr(item.description)}</li> : null}
                            </ul>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                </div>
                {/* Table or cards by the column's own width: beside the menu and the side column a
                    1024 px window left the 760 px table scrolling sideways (QA 2026-12-08, T6-17). */}
                <div className="@container min-w-0" data-testid="portal-medical-medications">
                  {columnTitle(Pill, tx("Назначенные препараты", "Verordnete Medikamente"), medicationList.length)}
                  {medicationList.length === 0 ? dash : (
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
                                [tx("Утро", "Morgens"), item.dose_morgens],
                                [tx("День", "Mittags"), item.dose_mittags],
                                [tx("Вечер", "Abends"), item.dose_abends],
                                [tx("Ночь", "Nacht"), item.dose_nachts],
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
                                      {group.key === "ended" ? tx("Приём завершён", "Einnahme beendet") : tx("Приём до", "Einnahme bis")} {clinicalDate(item.einnahme_bis)}
                                    </p>
                                  ) : null}
                                  {group.key === "hold" && (item.hold_from || item.hold_until) ? (
                                    <p className="text-xs font-semibold text-amber-800 dark:text-amber-300">
                                      {item.hold_from ? `${tx("с", "seit")} ${clinicalDate(item.hold_from)} ` : ""}{item.hold_until ? `${tx("до", "bis")} ${clinicalDate(item.hold_until)}` : ""}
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
                                        <p className="text-right text-xs text-muted-foreground">{tx("Ед.", "Einheit")}: {item.einheit}</p>
                                      ) : null}
                                    </div>
                                  ) : item.einheit?.trim() ? (
                                    <p className="text-xs text-muted-foreground">{tx("Ед.", "Einheit")}: {item.einheit}</p>
                                  ) : null}
                                  {item.hinweis?.trim() ? (
                                    <p className="whitespace-pre-line text-xs leading-5 text-foreground">
                                      <span className="font-medium text-muted-foreground">{tx("Указания", "Hinweise")}: </span>
                                      {tr(item.hinweis)}
                                    </p>
                                  ) : null}
                                  {item.grund?.trim() ? (
                                    <p className="text-xs leading-5 text-muted-foreground">
                                      <span className="font-medium">{tx("Показание", "Grund")}: </span>
                                      <span className="text-foreground">{tr(item.grund)}</span>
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
                  <th scope="col" className={headCell}>{tx("Действующее вещество", "Wirkstoff")}</th>
                  <th scope="col" className={headCell}>{tx("Торговое название", "Handelsname")}</th>
                  <th scope="col" className={headCell}>{tx("Дозировка", "Stärke")}</th>
                  <th scope="col" className={headCell}>{tx("Форма", "Form")}</th>
                  <th scope="col" className={headDoseCell}>{tx("Утро", "Morgens")}</th>
                  <th scope="col" className={headDoseCell}>{tx("День", "Mittags")}</th>
                  <th scope="col" className={headDoseCell}>{tx("Вечер", "Abends")}</th>
                  <th scope="col" className={headDoseCell}>{tx("Ночь", "Zur Nacht")}</th>
                  <th scope="col" className={headCell}>{tx("Ед.", "Einheit")}</th>
                  <th scope="col" className={headCell}>{tx("Указания", "Hinweise")}</th>
                  <th scope="col" className={headCell}>{tx("Показание", "Grund")}</th>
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
                          {group.key === "ended" ? tx("Приём завершён", "Einnahme beendet") : tx("Приём до", "Einnahme bis")} {clinicalDate(item.einnahme_bis)}
                        </span>
                      ) : null}
                      {group.key === "hold" && (item.hold_from || item.hold_until) ? (
                        <span className="mt-0.5 block text-[10px] font-semibold text-amber-800 dark:text-amber-300">
                          {item.hold_from ? `${tx("с", "seit")} ${clinicalDate(item.hold_from)} ` : ""}{item.hold_until ? `${tx("до", "bis")} ${clinicalDate(item.hold_until)}` : ""}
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
                    <td className={cn(bodyCell, "whitespace-pre-line")}>{tr(item.hinweis)}</td>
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
              <aside data-testid="portal-medical-doctors" className="min-w-0 border-t border-border/60 pt-3 lg:-my-3 lg:-mr-3 lg:self-stretch lg:rounded-r-2xl lg:border-l lg:border-t-0 lg:bg-muted/30 lg:p-3">
                {columnTitle(UsersRound, tx("Врачи", "Ärzte"), doctors.length)}
                {doctors.length === 0 ? dash : (
                  <ul className="space-y-2 sm:space-y-1.5">
                    {doctors.map((doctor) => (
                      <li key={doctor.id} className="leading-snug">
                        {doctor.fachbereich ? <p className="text-xs font-semibold text-sky-700 dark:text-sky-400 sm:text-[11px]">{(lang === "de" ? doctor.fachbereich_de : doctor.fachbereich_ru) ?? doctor.fachbereich}</p> : null}
                        <p className="text-sm text-foreground sm:text-[13px]">{[doctor.title, doctor.name].filter(Boolean).join(" ")}</p>
                        {doctor.treating ? (
                          <span className="mt-1 inline-flex rounded-full border border-emerald-200 bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-200 sm:px-1.5 sm:text-[10px]">{tx("Лечащий", "Behandelnd")}</span>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                )}
              </aside>
            </div>
          </section>

          {!hasClinicalEntries ? <EmptyCell>{empty}</EmptyCell> : null}

          {record.procedures.length > 0 ? section(Activity, tx("Терапия / Процедуры", "Therapie / Eingriffe"), "portal-medical-procedures", record.procedures.length, rows(record.procedures, (item) => (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span className={rowTitle}>{tr(item.label)}</span>
              {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
              {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
            </div>
          ))) : null}

          {record.examinations.length > 0 ? section(FlaskConical, tx("Обследования", "Befunde"), "portal-medical-examinations", record.examinations.length, rows(record.examinations, (item) => (
            <>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className={rowTitle}>{tr(item.title)}</span>
                {item.kind?.trim() ? <StatusChip>{tr(item.kind)}</StatusChip> : null}
                {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
                {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
              </div>
              {item.result ? <p className="mt-1 whitespace-pre-wrap text-sm leading-snug text-foreground">{tr(item.result)}</p> : null}
            </>
          ))) : null}

          {labs.length > 0 ? section(TestTubes, tx("Анализы", "Laborwerte"), "portal-medical-labs", labs.length, (
            <>
              <div className="space-y-2 p-3 lg:hidden" data-testid="portal-medical-labs-mobile">
                {labs.map((item) => (
                  <article key={item.id} className="min-w-0 space-y-1.5 rounded-xl border border-border/50 bg-background p-3 [overflow-wrap:anywhere]">
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0 flex-1">
                        <p className="text-sm font-semibold leading-snug text-foreground">{item.analyte_name}</p>
                        {item.panel ? <p className="mt-0.5 text-xs text-muted-foreground">{item.panel}</p> : null}
                      </div>
                      <span className={cn("shrink-0 font-mono text-sm font-bold tabular-nums", labFlagClass(item.abnormal_flag))}>
                        {item.result_text}{item.unit ? ` ${item.unit}` : ""}
                      </span>
                    </div>
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                      <span>{clinicalDate(appDateKeyOf(item.measured_at))}</span>
                      {item.reference_text ? <span>{tx("Референс", "Referenz")}: {item.reference_text}</span> : null}
                      {item.laboratory_name ? <span>{item.laboratory_name}</span> : null}
                    </div>
                  </article>
                ))}
              </div>
              <div className="hidden overflow-x-auto lg:block">
                <table className="w-full min-w-[640px] border-collapse text-left text-xs">
                  <thead className="border-b border-border/40">
                    <tr>
                      <th scope="col" className={headCell}>{tx("Дата", "Datum")}</th>
                      <th scope="col" className={headCell}>{tx("Показатель", "Parameter")}</th>
                      <th scope="col" className={headCell}>{tx("Результат", "Ergebnis")}</th>
                      <th scope="col" className={headCell}>{tx("Референс", "Referenz")}</th>
                      <th scope="col" className={headCell}>{tx("Лаборатория", "Labor")}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border/30">
                    {labs.map((item) => (
                      <tr key={item.id} className="even:bg-muted/20">
                        <td className={cn(bodyCell, "whitespace-nowrap")}>{clinicalDate(appDateKeyOf(item.measured_at))}</td>
                        <td className={cn(bodyCell, "font-medium")}>{item.analyte_name}{item.panel ? <span className="block text-[10px] font-normal text-muted-foreground">{item.panel}</span> : null}</td>
                        <td className={cn(bodyCell, "font-mono font-semibold", labFlagClass(item.abnormal_flag))}>{item.result_text}{item.unit ? ` ${item.unit}` : ""}</td>
                        <td className={cn(bodyCell, "text-muted-foreground")}>{cell(item.reference_text)}</td>
                        <td className={cn(bodyCell, "text-muted-foreground")}>{cell(item.laboratory_name)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )) : null}

          {vitals.length > 0 ? section(Gauge, tx("Показатели", "Vitalwerte"), "portal-medical-vitals", vitals.length, (
            <>
              <div className="space-y-2 p-3 lg:hidden" data-testid="portal-medical-vitals-mobile">
                {vitals.map((item, index) => {
                  const bpValue = item.bp_systolic != null || item.bp_diastolic != null
                    ? `${item.bp_systolic ?? "—"}/${item.bp_diastolic ?? "—"}`
                    : null;
                  const entries = [
                    { label: tx("Давление", "Blutdruck"), value: bpValue },
                    { label: tx("Пульс", "Puls"), value: item.heart_rate != null ? String(item.heart_rate) : null },
                    { label: tx("Темп., °C", "Temp., °C"), value: item.temperature_c != null && item.temperature_c !== "" ? String(item.temperature_c) : null },
                    { label: "SpO₂, %", value: item.oxygen_saturation != null ? String(item.oxygen_saturation) : null },
                    { label: tx("Вес, кг", "Gewicht, kg"), value: item.weight_kg != null && item.weight_kg !== "" ? String(item.weight_kg) : null },
                    { label: tx("ИМТ", "BMI"), value: item.bmi != null && item.bmi !== "" ? String(item.bmi) : null },
                  ].filter((entry) => entry.value !== null);
                  return (
                    <article key={`${item.measured_at}-${index}`} className="min-w-0 space-y-2 rounded-xl border border-border/50 bg-background p-3">
                      <p className="text-xs font-semibold text-muted-foreground">{clinicalDate(appDateKeyOf(item.measured_at))}</p>
                      <dl className="grid grid-cols-2 gap-x-4 gap-y-2">
                        {(entries.length > 0 ? entries : [{ label: tx("Показатели", "Vitalwerte"), value: "—" }]).map((entry) => (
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
              <div className="hidden overflow-x-auto lg:block">
                <table className="w-full min-w-[640px] border-collapse text-left text-xs">
                  <thead className="border-b border-border/40">
                    <tr>
                      <th scope="col" className={headCell}>{tx("Дата", "Datum")}</th>
                      <th scope="col" className={headCell}>{tx("Давление", "Blutdruck")}</th>
                      <th scope="col" className={headCell}>{tx("Пульс", "Puls")}</th>
                      <th scope="col" className={headCell}>{tx("Температура, °C", "Temperatur, °C")}</th>
                      <th scope="col" className={headCell}>SpO₂, %</th>
                      <th scope="col" className={headCell}>{tx("Вес, кг", "Gewicht, kg")}</th>
                      <th scope="col" className={headCell}>{tx("ИМТ", "BMI")}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border/30">
                    {vitals.map((item, index) => (
                      <tr key={`${item.measured_at}-${index}`} className="even:bg-muted/20">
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
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )) : null}

          {record.vaccination?.trim() ? section(Syringe, tx("Статус вакцинации", "Impfstatus"), "portal-medical-vaccination", null, (
            <p className="whitespace-pre-wrap px-4 py-3 text-sm text-foreground">{tr(record.vaccination)}</p>
          )) : null}
        </>
      ) : null}
    </TabShell>
  );
}
