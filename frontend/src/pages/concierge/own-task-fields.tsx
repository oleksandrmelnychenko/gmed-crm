import type { ReactNode } from "react";
import { CalendarClock, ClipboardPenLine } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import type { Lang } from "@/lib/i18n";

import { ConciergeDialogSection, ConciergeField } from "./dialog-layout";
import { TaskWorkLogFields, taskWorkLogCopy } from "./task-work-log-fields";
import type { TaskWorkLogDraft } from "./task-work-log-model";

export const ownTaskCopy = {
  de: {
    title: "Meine Aufgabe",
    main: "Aufgabe",
    planning: "Zeit und Ort",
    spent: "Zeit und Kilometer",
    todo: "Zu erledigen",
    done: "Bereits erledigt",
    what: "Was ist zu tun",
    whatDone: "Was wurde erledigt",
    whatPlaceholder: "z. B. Patient am Flughafen abholen",
    patient: "Patient",
    noPatient: "Ohne Patient",
    searchPatient: "Patient suchen",
    when: "Wann",
    until: "Bis (optional)",
    place: "Ort",
    save: "Speichern",
    statusFailed: "Die Aufgabe wurde gespeichert, aber noch nicht als erledigt markiert. Bitte erneut speichern.",
  },
  ru: {
    title: "Моя задача",
    main: "Задача",
    planning: "Время и место",
    spent: "Время и километраж",
    todo: "Нужно сделать",
    done: "Уже сделано",
    what: "Что нужно сделать",
    whatDone: "Что сделано",
    whatPlaceholder: "Например, встретить пациента в аэропорту",
    patient: "Пациент",
    noPatient: "Без пациента",
    searchPatient: "Найти пациента",
    when: "Когда",
    until: "До (необязательно)",
    place: "Место",
    save: "Сохранить",
    statusFailed: "Задача сохранена, но ещё не отмечена выполненной. Сохраните ещё раз.",
  },
} as const;

const selectClass =
  "flex h-9 w-full rounded-md border border-input bg-field px-3 py-1 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30";

export type OwnTaskFieldsValue = {
  title: string;
  patientId: string;
  startsAt: string;
  until: string;
  location: string;
  note: string;
};

/**
 * The concierge's own task: somebody called him and he writes down what to do,
 * or he reports what he has already done. Everything else about a task stays
 * in the full form that opens it for editing.
 */
export function OwnTaskFields({
  done,
  value,
  workLog,
  patients,
  lang,
  onDoneChange,
  onChange,
  onWorkLogChange,
  files,
}: {
  done: boolean;
  value: OwnTaskFieldsValue;
  workLog: TaskWorkLogDraft;
  patients: readonly { id: string; name: string }[];
  lang: Lang;
  onDoneChange: (done: boolean) => void;
  onChange: (patch: Partial<OwnTaskFieldsValue>) => void;
  onWorkLogChange: (draft: TaskWorkLogDraft) => void;
  /** The receipt of finished work, or the files of a task ahead. */
  files: ReactNode;
}) {
  const labels = ownTaskCopy[lang];
  // A purchase is named by what was bought: one field instead of two that say the same.
  const purchase = done && workLog.serviceType === "purchase";
  const titleField = purchase ? null : (
    <ConciergeField label={done ? labels.whatDone : labels.what}>
      <Input className="bg-field" value={value.title} maxLength={255} required placeholder={labels.whatPlaceholder} onChange={(event) => onChange({ title: event.target.value })} />
    </ConciergeField>
  );
  const timeSection = (
    <ConciergeDialogSection icon={CalendarClock} title={done ? labels.spent : labels.planning}>
      <div className="space-y-3">
        <div className="grid gap-3 sm:grid-cols-2">
          <ConciergeField label={labels.when} className={done ? "sm:col-span-2" : undefined}>
            <Input aria-label={labels.when} className="bg-field" type="datetime-local" value={value.startsAt} onChange={(event) => onChange({ startsAt: event.target.value })} />
          </ConciergeField>
          {done ? null : (
            <ConciergeField label={labels.until}>
              <Input aria-label={labels.until} className="bg-field" type="datetime-local" value={value.until} min={value.startsAt || undefined} onChange={(event) => onChange({ until: event.target.value })} />
            </ConciergeField>
          )}
        </div>
        {done ? <TaskWorkLogFields draft={workLog} lang={lang} part="time" onChange={onWorkLogChange} /> : null}
        {done || workLog.serviceType === "transfer" ? null : (
          <ConciergeField label={labels.place}>
            <Input className="bg-field" value={value.location} maxLength={500} onChange={(event) => onChange({ location: event.target.value })} />
          </ConciergeField>
        )}
      </div>
    </ConciergeDialogSection>
  );
  return (
    <div className="grid items-start gap-3 lg:grid-cols-2" data-testid="own-task-fields">
      <div className="space-y-3">
      <ConciergeDialogSection icon={ClipboardPenLine} title={labels.main}>
        <div className="space-y-3">
          <div className="grid grid-cols-2 gap-1 rounded-md bg-muted/30 p-0.5">
            {([false, true] as const).map((option) => (
              <Button key={String(option)} type="button" size="sm" className="h-8 rounded-md text-xs pointer-coarse:h-10" variant="ghost" data-workspace-tab aria-pressed={done === option} onClick={() => onDoneChange(option)}>
                {option ? labels.done : labels.todo}
              </Button>
            ))}
          </div>
          {done ? <TaskWorkLogFields draft={workLog} lang={lang} part="details" onChange={onWorkLogChange} /> : null}
          {titleField}
          <ConciergeField label={labels.patient}>
            <NativeComboboxSelect className={selectClass} value={value.patientId} searchPlaceholder={labels.searchPatient} onChange={(event) => onChange({ patientId: event.target.value })}>
              <option value="">{labels.noPatient}</option>
              {patients.map((patient) => <option key={patient.id} value={patient.id}>{patient.name}</option>)}
            </NativeComboboxSelect>
          </ConciergeField>
          {done ? null : <TaskWorkLogFields draft={workLog} lang={lang} part="plan" onChange={onWorkLogChange} />}
          <ConciergeField label={taskWorkLogCopy[lang].internalComment}>
            <textarea
              className="min-h-20 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30"
              value={value.note}
              maxLength={4000}
              onChange={(event) => onChange({ note: event.target.value })}
            />
          </ConciergeField>
        </div>
      </ConciergeDialogSection>
      {done ? timeSection : null}
      </div>
      <div className="space-y-3">
        {done ? null : timeSection}
        {files}
      </div>
    </div>
  );
}
