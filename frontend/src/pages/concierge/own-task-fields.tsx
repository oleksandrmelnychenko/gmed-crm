import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import type { Lang } from "@/lib/i18n";

import { ConciergeField } from "./dialog-layout";
import { TaskWorkLogFields, taskWorkLogCopy } from "./task-work-log-fields";
import type { TaskWorkLogDraft } from "./task-work-log-model";

export const ownTaskCopy = {
  de: {
    title: "Meine Aufgabe",
    todo: "Zu erledigen",
    done: "Bereits erledigt",
    what: "Was ist zu tun",
    whatDone: "Was wurde erledigt",
    whatPlaceholder: "z. B. Patient am Flughafen abholen",
    patient: "Patient",
    noPatient: "Ohne Patient",
    searchPatient: "Patient suchen",
    when: "Wann",
    until: "Bis",
    place: "Ort",
    save: "Speichern",
    saveWithReceipt: "Speichern und Beleg hinzufügen",
    statusFailed: "Die Aufgabe wurde gespeichert, aber noch nicht als erledigt markiert. Bitte erneut speichern.",
  },
  ru: {
    title: "Моя задача",
    todo: "Нужно сделать",
    done: "Уже сделано",
    what: "Что нужно сделать",
    whatDone: "Что сделано",
    whatPlaceholder: "Например, встретить пациента в аэропорту",
    patient: "Пациент",
    noPatient: "Без пациента",
    searchPatient: "Найти пациента",
    when: "Когда",
    until: "До",
    place: "Место",
    save: "Сохранить",
    saveWithReceipt: "Сохранить и добавить чек",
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
}: {
  done: boolean;
  value: OwnTaskFieldsValue;
  workLog: TaskWorkLogDraft;
  patients: readonly { id: string; name: string }[];
  lang: Lang;
  onDoneChange: (done: boolean) => void;
  onChange: (patch: Partial<OwnTaskFieldsValue>) => void;
  onWorkLogChange: (draft: TaskWorkLogDraft) => void;
}) {
  const labels = ownTaskCopy[lang];
  return (
    <div className="space-y-3" data-testid="own-task-fields">
      <div className="grid grid-cols-2 gap-1 rounded-md bg-muted/30 p-0.5">
        {([false, true] as const).map((value) => (
          <Button key={String(value)} type="button" size="sm" className="h-9 rounded-md text-sm" variant="ghost" data-workspace-tab aria-pressed={done === value} onClick={() => onDoneChange(value)}>
            {value ? labels.done : labels.todo}
          </Button>
        ))}
      </div>
      <ConciergeField label={done ? labels.whatDone : labels.what}>
        <Input className="bg-field" value={value.title} maxLength={255} required placeholder={labels.whatPlaceholder} onChange={(event) => onChange({ title: event.target.value })} />
      </ConciergeField>
      <ConciergeField label={labels.patient}>
        <NativeComboboxSelect className={selectClass} value={value.patientId} searchPlaceholder={labels.searchPatient} onChange={(event) => onChange({ patientId: event.target.value })}>
          <option value="">{labels.noPatient}</option>
          {patients.map((patient) => <option key={patient.id} value={patient.id}>{patient.name}</option>)}
        </NativeComboboxSelect>
      </ConciergeField>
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
      <TaskWorkLogFields draft={workLog} lang={lang} part={done ? "own-report" : "plan"} onChange={onWorkLogChange} />
      {done || workLog.serviceType === "transfer" ? null : (
        <ConciergeField label={labels.place}>
          <Input className="bg-field" value={value.location} maxLength={500} onChange={(event) => onChange({ location: event.target.value })} />
        </ConciergeField>
      )}
      <ConciergeField label={taskWorkLogCopy[lang].internalComment}>
        <textarea
          className="min-h-16 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30"
          value={value.note}
          maxLength={4000}
          onChange={(event) => onChange({ note: event.target.value })}
        />
      </ConciergeField>
    </div>
  );
}
