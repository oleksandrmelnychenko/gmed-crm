import { Fragment, useEffect, useState } from "react";
import { Activity, ClipboardCheck, FlaskConical, Gauge, HeartPulse, TestTubes, Flower2, History, Pill, Stethoscope, Syringe, UsersRound, type LucideIcon } from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, PageHeader, TabLoader, TabShell } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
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
type Anamnesis = {
  anamnese_aktuelle: Text; anamnese_vorgeschichte: Text; anamnese_vegetative: Text; anamnese_sozial: Text; anamnese_familie: Text;
  specializations: { code: Text; name_ru: Text; name_de: Text; narrative_text: Text }[];
};
type MedicationState = Medication & { category: Text; status: Text; on_hold: boolean; hold_from: Text; hold_until: Text };
type LabResult = {
  id: string; measured_at: string; panel: Text; laboratory_name: Text; analyte_name: string;
  result_text: string; unit: Text; reference_text: Text; abnormal_flag: string;
};
type Symptom = { id: string; beschreibung: Text; fachrichtung: Text };
type Pain = { id: string; lokalisierung: Text; seit_wann: Text; qualitaet: Text; ausstrahlung: Text; auftreten: Text; nrs_aktuell: number | null };
type Doctor = { id: string; name: Text; title: Text; fachbereich: Text; fachbereich_ru?: Text; fachbereich_de?: Text; treating: boolean };
type MedicalRecord = {
  diagnoses: Diagnosis[]; allergies: Allergy[]; medications: Medication[]; procedures: Procedure[];
  examinations: Examination[]; anamnesis: Anamnesis | null; vaccination: Text;
  patient?: { birth_date: Text; gender: Text; phone: Text; email: Text } | null;
  doctors?: Doctor[];
  medication_list?: MedicationState[];
  lab_results?: LabResult[];
  symptoms?: Symptom[];
  pain?: Pain[];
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
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [record, setRecord] = useState<MedicalRecord | null>(null);
  const [error, setError] = useState("");
  const [recommendations, setRecommendations] = useState<PortalRecommendationItem[]>([]);

  useEffect(() => {
    let cancelled = false;
    apiFetch<MedicalRecord>("/me/clinical", { cache: "no-store" })
      .then((value) => { if (!cancelled) setRecord(value); })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : tx("Не удалось загрузить медицинскую карту", "Die medizinische Akte konnte nicht geladen werden"));
      });
    apiFetch<PortalRecommendationItem[]>("/me/recommendations", { cache: "no-store" })
      .then((value) => { if (!cancelled) setRecommendations(value); })
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, []);

  const title = tx("Медицинская карта", "Medizinische Akte");
  if (!record && !error) {
    return <div className="min-h-[320px]"><TabLoader /></div>;
  }

  const diagnosisStatus: Record<string, string> = {
    chronic: tx("Хронический", "Chronisch"),
    resolved: tx("Завершён", "Abgeschlossen"),
  };
  const anamnesisParts: [string, Text][] = record?.anamnesis ? [
    [tx("Текущие жалобы", "Aktuelle Anamnese"), record.anamnesis.anamnese_aktuelle],
    [tx("Перенесённые заболевания", "Vorgeschichte"), record.anamnesis.anamnese_vorgeschichte],
    [tx("Вегетативный анамнез", "Vegetative Anamnese"), record.anamnesis.anamnese_vegetative],
    [tx("Социальный анамнез", "Sozialanamnese"), record.anamnesis.anamnese_sozial],
    [tx("Семейный анамнез", "Familienanamnese"), record.anamnesis.anamnese_familie],
    ...record.anamnesis.specializations.map((item): [string, Text] => [
      (lang === "de" ? item.name_de : item.name_ru) ?? item.code ?? "",
      item.narrative_text,
    ]),
  ] : [];
  const filledAnamnesis = anamnesisParts.filter(([, text]) => text?.trim());
  const empty = tx("Записей нет", "Keine Einträge");

  // The layout of the staff patient card (owner 2026-11-28): a framed section
  // with a header line and a counter, compact rows, the medication as a table.
  function section(icon: LucideIcon, heading: string, testId: string, count: number | null, body: React.ReactNode) {
    return (
      <section data-testid={testId} className="min-w-0 rounded-xl border border-border/70 bg-card">
        <header className="flex items-center gap-2 border-b border-border/60 px-4 py-3">
          <h2 className="text-sm font-semibold text-foreground"><SectionHeading icon={icon}>{heading}</SectionHeading></h2>
          {count === null ? null : <Badge variant="outline" className="rounded-full text-[11px]">{count}</Badge>}
        </header>
        {body}
      </section>
    );
  }
  const none = <p className="px-4 py-4 text-center text-xs text-muted-foreground">{empty}</p>;
  function rows<T extends { id: string }>(items: T[], render: (item: T) => React.ReactNode, rowClass = "border-border/50 bg-background") {
    if (items.length === 0) return none;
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
  const diagnoses = record ? diagnosisTree(record.diagnoses) : [];
  const doctors = record?.doctors ?? [];
  // The whole list with its state: what is taken now by group, then what is
  // paused and what has ended (as in the staff card).
  const today = appDateKeyOf(new Date().toISOString());
  const medicationList: MedicationState[] = record?.medication_list
    ?? (record?.medications ?? []).map((item) => ({ ...item, category: null, status: "aktiv", on_hold: false, hold_from: null, hold_until: null }));
  const endedMedication = (item: MedicationState) => item.status !== "aktiv" || Boolean(item.einnahme_bis && /^\d{4}-\d{2}-\d{2}/.test(item.einnahme_bis) && item.einnahme_bis.slice(0, 10) < today);
  const medicationGroupLabels: Record<string, string> = {
    dauer: tx("Постоянная", "Dauermedikation"),
    besondere: tx("В особое время", "Zu besonderen Zeiten"),
    selbst: tx("Самолечение", "Selbstmedikation"),
  };
  const medicationGroups: { key: string; label: string; rows: MedicationState[] }[] = [
    ...Object.entries(medicationGroupLabels).map(([key, label]) => ({
      key, label, rows: medicationList.filter((item) => !endedMedication(item) && !item.on_hold && item.category === key),
    })),
    { key: "other", label: tx("Другое", "Weitere"), rows: medicationList.filter((item) => !endedMedication(item) && !item.on_hold && !(item.category && item.category in medicationGroupLabels)) },
    { key: "hold", label: tx("На холд", "Auf Hold"), rows: medicationList.filter((item) => !endedMedication(item) && item.on_hold) },
    { key: "ended", label: tx("Приём завершён", "Einnahme beendet"), rows: medicationList.filter(endedMedication) },
  ].filter((group) => group.rows.length > 0);
  const labFlagClass = (flag: string) => flag === "normal" ? "text-emerald-700 dark:text-emerald-400" : ["low", "high", "abnormal"].includes(flag) ? "text-rose-700 dark:text-rose-400" : "text-foreground";
  const labs = record?.lab_results ?? [];
  const vitals = [...(record?.vitals_history ?? [])].reverse();
  const symptoms = record?.symptoms ?? [];
  const pain = record?.pain ?? [];
  const cell = (value: unknown) => (value === null || value === undefined || value === "" ? <span aria-hidden="true" className="text-muted-foreground/35">—</span> : String(value));
  const activeRecommendations = recommendations.filter((item) => !["completed", "declined", "cancelled", "superseded"].includes(item.status));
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
      <h2 className="text-[11px] font-semibold text-muted-foreground"><SectionHeading icon={icon}>{heading}</SectionHeading></h2>
      {count > 0 ? <span className="text-[10px] font-medium text-muted-foreground/60">{count}</span> : null}
    </div>
  );

  return (
    <TabShell className="portal-medical-record mt-0 w-full min-h-0 max-w-none space-y-3">
      <PageHeader title={title} />
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      {record ? (
        <>
          {/* The head of the staff patient card (owner 2026-11-28): who the patient is,
              allergies, diagnoses, the doctors' recommendations, the treating doctors
              and the medication in one block; the other sections follow. */}
          <section data-testid="portal-medical-summary" className="space-y-2.5 rounded-2xl border border-border/70 bg-card p-3 shadow-sm">
            <div className="grid gap-x-5 gap-y-1.5 border-b border-border/60 pb-3 text-xs sm:grid-cols-3 lg:grid-cols-5">
              {facts.map(([label, value]) => (
                <div key={label} className="min-w-0">
                  <p className="text-[10px] text-muted-foreground">{label}</p>
                  <p className="min-w-0 max-w-full break-words text-[13px] font-semibold text-foreground">{value?.trim() ? value : <span className="text-muted-foreground">—</span>}</p>
                </div>
              ))}
            </div>
            <div className="grid gap-x-5 gap-y-3 lg:grid-cols-[minmax(0,1fr)_14rem]">
              <div className="min-w-0 space-y-4">
                <div className="grid gap-x-5 gap-y-3 sm:grid-cols-2 lg:grid-cols-[0.8fr_1.3fr_1.3fr]">
                  <div className="min-w-0" data-testid="portal-medical-allergies">
                    {columnTitle(Flower2, tx("Аллергии", "Allergien"), record.allergies.length)}
                    {record.allergies.length === 0 ? dash : (
                      <ul className="space-y-0.5 text-[13px] font-medium leading-snug text-orange-700 dark:text-orange-400">
                        {record.allergies.map((item) => (
                          <li key={item.id}>
                            {item.label}
                            {item.reaction ? <span className="font-normal text-muted-foreground"> · {item.reaction}</span> : null}
                            {item.severity ? <span className="font-normal text-muted-foreground"> · {allergySeverityLabel(item.severity, lang === "de" ? "de" : "ru")}</span> : null}
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  <div className="min-w-0" data-testid="portal-medical-diagnoses">
                    {columnTitle(Stethoscope, tx("Диагнозы", "Diagnosen"), diagnoses.length)}
                    {diagnoses.length === 0 ? dash : (
                      <ul className="relative space-y-1 border-l border-border/70 pl-3">
                        {diagnoses.map((item) => (
                          <li key={item.id} className={cn("leading-snug", item.parent_id && "ml-3")}>
                            <span className="flex flex-wrap items-baseline gap-x-1.5">
                              {item.certainty === "verdacht" ? <span className="text-[13px] font-medium text-amber-700">V.a.</span> : null}
                              {item.certainty === "zustand_nach" ? <span className="text-[13px] font-medium text-foreground">Z.n.</span> : null}
                              <span className="text-[13px] font-medium text-sky-700 dark:text-sky-400">{item.label}</span>
                              {item.icd_code ? <span className="font-mono text-[10px] text-muted-foreground">{item.icd_code}</span> : null}
                              {item.status && diagnosisStatus[item.status] ? <span className="text-[10px] text-muted-foreground">{diagnosisStatus[item.status]}</span> : null}
                              {[item.grade, item.laterality].filter((part) => part?.trim()).map((part) => (
                                <span key={part} className="text-[11px] text-muted-foreground">{part}</span>
                              ))}
                            </span>
                            {item.diagnosed_on ? (
                              <span className="block text-[11px] text-muted-foreground">{tx("Впервые выявлен", "Erstdiagnose")} {clinicalDate(item.diagnosed_on)}</span>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  <div className="min-w-0" data-testid="portal-medical-recommendations">
                    {columnTitle(ClipboardCheck, tx("Рекомендации", "Empfehlungen"), activeRecommendations.length)}
                    {activeRecommendations.length === 0 ? dash : (
                      <ul className="list-disc space-y-1 pl-3.5 marker:text-muted-foreground/50">
                        {activeRecommendations.map((item) => (
                          <li key={item.recommendation_id || item.id} className="leading-snug">
                            <a href="/recommendations" className="text-[13px] font-medium text-foreground hover:underline">{item.title}</a>
                            {item.due_at ? <StatusChip className="ml-1.5 align-middle">{clinicalDate(item.due_at)}</StatusChip> : null}
                            <ul className="mt-0.5 ml-3.5 list-disc text-[11px] leading-snug text-muted-foreground marker:text-muted-foreground/40">
                              {item.source_doctor_name ? <li>{tx("Назначил", "Verordnet von")}: {item.source_doctor_name}</li> : null}
                              {item.description?.trim() ? <li className="whitespace-pre-line">{item.description}</li> : null}
                            </ul>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                </div>
                <div className="min-w-0" data-testid="portal-medical-medications">
                  {columnTitle(Pill, tx("Назначенные препараты", "Verordnete Medikamente"), medicationList.length)}
                  {medicationList.length === 0 ? dash : (
                    <div className="overflow-hidden rounded-lg border border-border/60">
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
                    {medicationGroups.length > 1 || group.key === "hold" || group.key === "ended" ? (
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
                    <td className={cn(bodyCell, "whitespace-pre-line")}>{item.hinweis}</td>
                    <td className={bodyCell}>{item.grund}</td>
                  </tr>
                    ))}
                  </Fragment>
                ))}
              </tbody>
            </table>
          </div>
                    </div>
                  )}
                </div>
              </div>
              <aside data-testid="portal-medical-doctors" className="min-w-0 border-t border-border/60 pt-3 lg:-my-3 lg:-mr-3 lg:self-stretch lg:rounded-r-2xl lg:border-l lg:border-t-0 lg:bg-muted/30 lg:p-3">
                {columnTitle(UsersRound, tx("Врачи", "Ärzte"), doctors.length)}
                {doctors.length === 0 ? dash : (
                  <ul className="space-y-1.5">
                    {doctors.map((doctor) => (
                      <li key={doctor.id} className="leading-tight">
                        {doctor.fachbereich ? <p className="text-[11px] font-semibold text-sky-700 dark:text-sky-400">{(lang === "de" ? doctor.fachbereich_de : doctor.fachbereich_ru) ?? doctor.fachbereich}</p> : null}
                        <p className="text-[13px] text-foreground">{[doctor.title, doctor.name].filter(Boolean).join(" ")}</p>
                        {doctor.treating ? (
                          <span className="mt-1 inline-flex rounded-full border border-emerald-200 bg-emerald-50 px-1.5 py-0.5 text-[9px] font-semibold text-emerald-700">{tx("Лечащий", "Behandelnd")}</span>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                )}
              </aside>
            </div>
          </section>

          {section(History, tx("Анамнез", "Anamnese"), "portal-medical-anamnesis", null, filledAnamnesis.length === 0 ? none : (
            <dl className="divide-y divide-border/40">
              {filledAnamnesis.map(([label, text]) => (
                <div key={label} className="grid gap-1 px-4 py-2.5 sm:grid-cols-[220px_minmax(0,1fr)] sm:gap-4">
                  <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
                  <dd className="whitespace-pre-wrap text-sm leading-snug text-foreground [overflow-wrap:anywhere]">{text}</dd>
                </div>
              ))}
            </dl>
          ))}

          {section(Activity, tx("Терапия / Процедуры", "Therapie / Eingriffe"), "portal-medical-procedures", record.procedures.length, rows(record.procedures, (item) => (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span className={rowTitle}>{item.label}</span>
              {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
              {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
            </div>
          )))}

          {section(FlaskConical, tx("Обследования", "Befunde"), "portal-medical-examinations", record.examinations.length, rows(record.examinations, (item) => (
            <>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className={rowTitle}>{item.title}</span>
                {item.kind?.trim() ? <StatusChip>{item.kind}</StatusChip> : null}
                {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
                {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
              </div>
              {item.result ? <p className="mt-1 whitespace-pre-wrap text-sm leading-snug text-foreground">{item.result}</p> : null}
            </>
          )))}

          {labs.length > 0 ? section(TestTubes, tx("Анализы", "Laborwerte"), "portal-medical-labs", labs.length, (
            <div className="overflow-x-auto">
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
          )) : null}

          {vitals.length > 0 ? section(Gauge, tx("Показатели", "Vitalwerte"), "portal-medical-vitals", vitals.length, (
            <div className="overflow-x-auto">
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
                  {vitals.map((item) => (
                    <tr key={item.measured_at} className="even:bg-muted/20">
                      <td className={cn(bodyCell, "whitespace-nowrap")}>{clinicalDate(appDateKeyOf(item.measured_at))}</td>
                      <td className={cn(bodyCell, "font-mono")}>{item.bp_systolic && item.bp_diastolic ? `${item.bp_systolic}/${item.bp_diastolic}` : cell(null)}</td>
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
          )) : null}

          {symptoms.length + pain.length > 0 ? section(HeartPulse, tx("Симптомы и боль", "Symptome und Schmerzen"), "portal-medical-symptoms", symptoms.length + pain.length, (
            <div className="space-y-1.5 p-3">
              {symptoms.map((item) => (
                <div key={item.id} className="rounded-lg border border-border/50 bg-background px-3 py-2">
                  <span className={rowTitle}>{item.beschreibung}</span>
                  {item.fachrichtung ? <span className={cn(rowMeta, "ml-3")}>{item.fachrichtung}</span> : null}
                </div>
              ))}
              {pain.map((item) => (
                <div key={item.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-border/50 bg-background px-3 py-2">
                  <span className={rowTitle}>{tx("Боль", "Schmerz")}: {item.lokalisierung}</span>
                  {item.nrs_aktuell !== null && item.nrs_aktuell !== undefined ? <StatusChip>{item.nrs_aktuell}/10</StatusChip> : null}
                  {[item.qualitaet, item.seit_wann, item.ausstrahlung, item.auftreten].filter((part) => part?.trim()).map((part) => (
                    <span key={part} className={rowMeta}>{part}</span>
                  ))}
                </div>
              ))}
            </div>
          )) : null}

          {record.vaccination?.trim() ? section(Syringe, tx("Статус вакцинации", "Impfstatus"), "portal-medical-vaccination", null, (
            <p className="whitespace-pre-wrap px-4 py-3 text-sm text-foreground">{record.vaccination}</p>
          )) : null}
        </>
      ) : null}
    </TabShell>
  );
}
