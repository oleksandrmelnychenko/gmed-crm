import { useEffect, useState } from "react";
import { Activity, FlaskConical, GitFork, History, PillBottle, ShieldAlert, Syringe, type LucideIcon } from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, PageHeader, TabLoader, TabShell } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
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
type MedicalRecord = {
  diagnoses: Diagnosis[]; allergies: Allergy[]; medications: Medication[]; procedures: Procedure[];
  examinations: Examination[]; anamnesis: Anamnesis | null; vaccination: Text;
};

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

  useEffect(() => {
    let cancelled = false;
    apiFetch<MedicalRecord>("/me/clinical", { cache: "no-store" })
      .then((value) => { if (!cancelled) setRecord(value); })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : tx("Не удалось загрузить медицинскую карту", "Die medizinische Akte konnte nicht geladen werden"));
      });
    return () => { cancelled = true; };
  }, []);

  const title = tx("Медицинская карта", "Medizinische Akte");
  if (!record && !error) {
    return <div className="min-h-[320px]"><TabLoader /></div>;
  }

  const certainty: Record<string, string> = {
    verdacht: tx("Подозрение", "Verdacht"),
    bestaetigt: tx("Подтверждён", "Bestätigt"),
    zustand_nach: tx("Состояние после", "Zustand nach"),
  };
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

  return (
    <TabShell className="portal-medical-record mt-0 w-full min-h-0 max-w-none space-y-3">
      <PageHeader title={title} />
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      {record ? (
        <>
          {section(ShieldAlert, tx("Аллергии", "Allergien"), "portal-medical-allergies", record.allergies.length, rows(record.allergies, (item) => (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span className={rowTitle}>{item.label}</span>
              {item.severity ? <StatusChip tone="warning">{allergySeverityLabel(item.severity, lang === "de" ? "de" : "ru")}</StatusChip> : null}
              {item.reaction ? <span className={rowMeta}>{item.reaction}</span> : null}
            </div>
          ), "border-rose-300 bg-rose-50/40 dark:border-rose-900 dark:bg-rose-950/20"))}

          {section(GitFork, tx("Диагнозы", "Diagnosen"), "portal-medical-diagnoses", diagnoses.length, rows(diagnoses, (item) => (
            <div className={cn("flex flex-wrap items-center gap-x-3 gap-y-1", item.parent_id && "pl-4")}>
              <span className={rowTitle}>{item.label}</span>
              {item.icd_code ? <span className="font-mono text-xs text-muted-foreground">{item.icd_code}</span> : null}
              {item.certainty && certainty[item.certainty] ? <StatusChip>{certainty[item.certainty]}</StatusChip> : null}
              {item.status && diagnosisStatus[item.status] ? <StatusChip>{diagnosisStatus[item.status]}</StatusChip> : null}
              {item.diagnosed_on ? <span className={rowMeta}>{clinicalDate(item.diagnosed_on)}</span> : null}
              {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
            </div>
          )))}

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

          {section(PillBottle, tx("Медикаменты", "Medikation"), "portal-medical-medications", record.medications.length, record.medications.length === 0 ? none : (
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
                  {record.medications.map((item) => (
                    <tr key={item.id} className="even:bg-muted/20">
                      <td className={cn(bodyCell, "font-medium")}>{item.wirkstoff || "—"}</td>
                      <td className={bodyCell}>
                        {item.handelsname}
                        {item.einnahme_bis ? (
                          <span className="mt-0.5 block text-[10px] font-semibold text-emerald-700 dark:text-emerald-400">
                            {tx("Приём до", "Einnahme bis")} {clinicalDate(item.einnahme_bis)}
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
                </tbody>
              </table>
            </div>
          ))}

          {section(FlaskConical, tx("Обследования", "Befunde"), "portal-medical-examinations", record.examinations.length, rows(record.examinations, (item) => (
            <>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className={rowTitle}>{item.title}</span>
                {item.performed_on ? <span className={rowMeta}>{clinicalDate(item.performed_on)}</span> : null}
                {doctorLine(item) ? <span className={cn(rowMeta, "sm:ml-auto")}>{doctorLine(item)}</span> : null}
              </div>
              {item.result ? <p className="mt-1 whitespace-pre-wrap text-sm leading-snug text-foreground">{item.result}</p> : null}
            </>
          )))}

          {record.vaccination?.trim() ? section(Syringe, tx("Статус вакцинации", "Impfstatus"), "portal-medical-vaccination", null, (
            <p className="whitespace-pre-wrap px-4 py-3 text-sm text-foreground">{record.vaccination}</p>
          )) : null}
        </>
      ) : null}
    </TabShell>
  );
}
