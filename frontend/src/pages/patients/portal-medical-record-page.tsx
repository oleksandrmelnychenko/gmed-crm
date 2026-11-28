import { useEffect, useState } from "react";
import { Activity, FlaskConical, GitFork, History, PillBottle, ShieldAlert, Syringe, type LucideIcon } from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";
import { Banner, EmptyCell, PageHeader, TabLoader, TabShell } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { allergySeverityLabel } from "./model/allergy-severity";
import { PortalDateChip, PortalListItem as ListItem, PortalSection as Section } from "./ui/portal-page-layout";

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

  function list<T extends { id: string }>(icon: LucideIcon, heading: string, testId: string, items: T[], render: (item: T) => React.ReactNode) {
    return (
      <Section icon={icon} title={heading} data-testid={testId}>
        <div className="space-y-2">
          {items.length === 0 ? <EmptyCell>{empty}</EmptyCell> : items.map((item) => <ListItem key={item.id}>{render(item)}</ListItem>)}
        </div>
      </Section>
    );
  }

  return (
    <TabShell className="portal-medical-record mt-0 w-full min-h-0 max-w-none space-y-3">
      <PageHeader title={title} />
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      {record ? (
        <>
          <section className="grid items-start gap-3 lg:grid-cols-2">
            {list(GitFork, tx("Диагнозы", "Diagnosen"), "portal-medical-diagnoses", diagnosisTree(record.diagnoses), (item) => (
              <div className={cn(item.parent_id && "pl-4")}>
                <p className="text-sm font-semibold text-foreground">{item.label}</p>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  {item.icd_code ? <StatusChip>{item.icd_code}</StatusChip> : null}
                  {item.certainty && certainty[item.certainty] ? <StatusChip>{certainty[item.certainty]}</StatusChip> : null}
                  {item.status && diagnosisStatus[item.status] ? <StatusChip>{diagnosisStatus[item.status]}</StatusChip> : null}
                  {item.diagnosed_on ? <PortalDateChip>{clinicalDate(item.diagnosed_on)}</PortalDateChip> : null}
                </div>
                {doctorLine(item) ? <p className="mt-1 text-sm text-muted-foreground">{doctorLine(item)}</p> : null}
              </div>
            ))}
            {list(ShieldAlert, tx("Аллергии", "Allergien"), "portal-medical-allergies", record.allergies, (item) => (
              <>
                <p className="text-sm font-semibold text-foreground">{item.label}</p>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  {item.severity ? <StatusChip tone="warning">{allergySeverityLabel(item.severity, lang === "de" ? "de" : "ru")}</StatusChip> : null}
                  {item.reaction ? <span className="text-sm text-muted-foreground">{item.reaction}</span> : null}
                </div>
              </>
            ))}
          </section>

          {list(PillBottle, tx("Медикаменты", "Medikation"), "portal-medical-medications", record.medications, (item) => {
            const dose = [item.dose_morgens, item.dose_mittags, item.dose_abends, item.dose_nachts];
            const period = [item.einnahme_von, item.einnahme_bis].map(clinicalDate);
            return (
              <>
                <p className="text-sm font-semibold text-foreground">
                  {[item.handelsname, item.staerke, item.form].filter(Boolean).join(" · ")}
                </p>
                {item.wirkstoff ? <p className="mt-1 text-sm text-muted-foreground">{item.wirkstoff}</p> : null}
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  {dose.some((part) => part?.trim()) ? (
                    <StatusChip title={tx("Утро – день – вечер – ночь", "Morgens – mittags – abends – nachts")}>
                      {dose.map((part) => part?.trim() || "0").join(" – ")}{item.einheit ? ` ${item.einheit}` : ""}
                    </StatusChip>
                  ) : null}
                  {item.einnahmeform ? <StatusChip>{item.einnahmeform}</StatusChip> : null}
                  {period[0] || period[1] ? <PortalDateChip>{`${period[0] || "…"} – ${period[1] || "…"}`}</PortalDateChip> : null}
                </div>
                {[item.grund, item.hinweis].filter((line) => line?.trim()).map((line) => (
                  <p key={line} className="mt-1 text-sm text-muted-foreground">{line}</p>
                ))}
              </>
            );
          })}

          <Section icon={History} title={tx("Анамнез", "Anamnese")} data-testid="portal-medical-anamnesis">
            {filledAnamnesis.length === 0 ? <EmptyCell>{empty}</EmptyCell> : (
              <dl className="space-y-3">
                {filledAnamnesis.map(([label, text]) => (
                  <div key={label}>
                    <dt className="text-sm font-semibold text-foreground">{label}</dt>
                    <dd className="mt-1 whitespace-pre-wrap text-sm text-foreground [overflow-wrap:anywhere]">{text}</dd>
                  </div>
                ))}
              </dl>
            )}
          </Section>

          <section className="grid items-start gap-3 lg:grid-cols-2">
            {list(Activity, tx("Терапия / Процедуры", "Therapie / Eingriffe"), "portal-medical-procedures", record.procedures, (item) => (
              <>
                <p className="text-sm font-semibold text-foreground">{item.label}</p>
                {item.performed_on ? <div className="mt-2"><PortalDateChip>{clinicalDate(item.performed_on)}</PortalDateChip></div> : null}
                {doctorLine(item) ? <p className="mt-1 text-sm text-muted-foreground">{doctorLine(item)}</p> : null}
              </>
            ))}
            {list(FlaskConical, tx("Обследования", "Befunde"), "portal-medical-examinations", record.examinations, (item) => (
              <>
                <p className="text-sm font-semibold text-foreground">{item.title}</p>
                {item.performed_on ? <div className="mt-2"><PortalDateChip>{clinicalDate(item.performed_on)}</PortalDateChip></div> : null}
                {item.result ? <p className="mt-1 whitespace-pre-wrap text-sm text-foreground [overflow-wrap:anywhere]">{item.result}</p> : null}
                {doctorLine(item) ? <p className="mt-1 text-sm text-muted-foreground">{doctorLine(item)}</p> : null}
              </>
            ))}
          </section>

          {record.vaccination?.trim() ? (
            <Section icon={Syringe} title={tx("Статус вакцинации", "Impfstatus")} data-testid="portal-medical-vaccination">
              <p className="whitespace-pre-wrap text-sm text-foreground">{record.vaccination}</p>
            </Section>
          ) : null}
        </>
      ) : null}
    </TabShell>
  );
}
