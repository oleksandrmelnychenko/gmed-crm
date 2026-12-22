import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import type { Lang } from "@/lib/i18n";

import { ConciergeField } from "./dialog-layout";
import {
  CONCIERGE_TASK_SERVICE_TYPES,
  conciergeTaskServiceTypeLabel,
  type ConciergeTaskServiceType,
} from "./model";
import {
  TASK_WORK_LOG_DETAIL_KEYS,
  wholeNumberInput,
  type TaskWorkLogDraft,
} from "./task-work-log-model";

export const taskWorkLogCopy = {
  de: {
    serviceType: "Art der Leistung",
    noServiceType: "Nicht angegeben",
    pickup_place: "Von",
    dropoff_place: "Nach",
    flight_number: "Flugnummer",
    purchased_items: "Was gekauft wurde",
    workSummary: "Was erledigt / gekauft wurde",
    workDone: "Was erledigt wurde",
    spentTime: "Aufgewendete Zeit",
    hours: "Std.",
    minutes: "Min.",
    mileage: "Kilometer",
    km: "km",
    internalComment: "Interner Kommentar",
    externalContractor: "Externer Dienstleister beteiligt",
    addRecord: "Arbeit erfassen",
    changeRecord: "Eintrag ändern",
    total: "Gesamt",
    timeInvalid: "Die Zeitangabe ist ungültig: insgesamt höchstens 1666 Stunden.",
    mileageInvalid: "Die Kilometerangabe ist ungültig: höchstens 100 000 km.",
    stale: "Die Aufgabe wurde inzwischen von jemand anderem geändert. Die Angaben wurden aktualisiert: bitte prüfen und erneut speichern.",
    saveFailed: "Die Aufgabe wurde gespeichert, aber die Leistungsangaben konnten nicht gespeichert werden. Bitte erneut versuchen.",
  },
  ru: {
    serviceType: "Тип услуги",
    noServiceType: "Не указан",
    pickup_place: "Откуда",
    dropoff_place: "Куда",
    flight_number: "Номер рейса",
    purchased_items: "Что куплено",
    workSummary: "Что сделано / куплено",
    workDone: "Что сделано",
    spentTime: "Затрачено времени",
    hours: "ч",
    minutes: "мин",
    mileage: "Километраж",
    km: "км",
    internalComment: "Внутренний комментарий",
    externalContractor: "Привлечён внешний подрядчик",
    addRecord: "Записать работу",
    changeRecord: "Изменить запись",
    total: "Итого",
    timeInvalid: "Время указано неверно: всего не больше 1666 часов.",
    mileageInvalid: "Километраж указан неверно: не больше 100 000 км.",
    stale: "Задача изменена другим пользователем. Данные обновлены: проверьте и сохраните ещё раз.",
    saveFailed: "Задача сохранена, но данные об услуге сохранить не удалось. Повторите попытку.",
  },
} as const;

const selectClass =
  "flex h-9 w-full rounded-md border border-input bg-field px-3 py-1 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30";

/** A native checkbox drawn as a switch, so the dialog's change tracking sees it. */
export function ConciergeSwitch({
  label,
  checked,
  disabled,
  onChange,
  testId,
}: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
  testId?: string;
}) {
  return (
    <label className="flex min-h-9 cursor-pointer items-center gap-2.5 text-sm font-medium text-foreground has-disabled:cursor-not-allowed has-disabled:opacity-60">
      <input
        type="checkbox"
        role="switch"
        className="peer sr-only"
        checked={checked}
        disabled={disabled}
        data-testid={testId}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span
        aria-hidden="true"
        className="relative h-5 w-9 shrink-0 rounded-full bg-muted-foreground/30 transition-colors after:absolute after:left-0.5 after:top-0.5 after:size-4 after:rounded-full after:bg-white after:shadow-sm after:transition-transform peer-checked:bg-[var(--brand)] peer-checked:after:translate-x-4 peer-focus-visible:ring-[3px] peer-focus-visible:ring-ring/30"
      />
      <span className="min-w-0">{label}</span>
    </label>
  );
}

export function TaskWorkLogFields({
  draft,
  lang,
  part = "all",
  onChange,
}: {
  draft: TaskWorkLogDraft;
  lang: Lang;
  /**
   * `plan`: a task that lies ahead, nothing about the result. `details` and `time`:
   * the two halves of the concierge's own report, whose title says what was done.
   */
  part?: "all" | "plan" | "details" | "time";
  onChange: (draft: TaskWorkLogDraft) => void;
}) {
  const labels = taskWorkLogCopy[lang];
  const detailKeys = (draft.serviceType ? TASK_WORK_LOG_DETAIL_KEYS[draft.serviceType] : [])
    .filter((key) => part !== "plan" || key !== "purchased_items");
  return (
    <div className="space-y-3" data-testid="task-work-log-fields">
      {part === "time" ? null : (
      <ConciergeField label={labels.serviceType}>
        <NativeComboboxSelect
          className={selectClass}
          value={draft.serviceType}
          data-testid="task-work-log-service-type"
          onChange={(event) => onChange({ ...draft, serviceType: event.target.value as ConciergeTaskServiceType | "" })}
        >
          <option value="">{labels.noServiceType}</option>
          {CONCIERGE_TASK_SERVICE_TYPES.map((type) => (
            <option key={type} value={type}>{conciergeTaskServiceTypeLabel(type, lang)}</option>
          ))}
        </NativeComboboxSelect>
      </ConciergeField>
      )}
      {detailKeys.length > 0 && part !== "time" ? (
        <div className="grid gap-3 sm:grid-cols-2">
          {detailKeys.map((key) => (
            <ConciergeField key={key} label={labels[key]} className={key === "purchased_items" ? "sm:col-span-2" : undefined}>
              <Input
                className="bg-field"
                value={draft.details[key]}
                maxLength={500}
                onChange={(event) => onChange({ ...draft, details: { ...draft.details, [key]: event.target.value } })}
              />
            </ConciergeField>
          ))}
        </div>
      ) : null}
      {part === "plan" || part === "details" ? null : (
        <>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="grid min-w-0 gap-1 text-xs font-normal text-muted-foreground">
              <span className="font-mono font-medium">{labels.spentTime}</span>
              <div className="grid grid-cols-2 gap-2">
                <label className="flex min-w-0 items-center gap-1.5">
                  <Input
                    className="bg-field"
                    inputMode="numeric"
                    value={draft.hours}
                    aria-label={`${labels.spentTime}: ${labels.hours}`}
                    onChange={(event) => onChange({ ...draft, hours: wholeNumberInput(event.target.value, 4) })}
                  />
                  <span className="shrink-0">{labels.hours}</span>
                </label>
                <label className="flex min-w-0 items-center gap-1.5">
                  <Input
                    className="bg-field"
                    inputMode="numeric"
                    value={draft.minutes}
                    aria-label={`${labels.spentTime}: ${labels.minutes}`}
                    onChange={(event) => onChange({ ...draft, minutes: wholeNumberInput(event.target.value, 2) })}
                  />
                  <span className="shrink-0">{labels.minutes}</span>
                </label>
              </div>
            </div>
            <ConciergeField label={labels.mileage}>
              <span className="flex min-w-0 items-center gap-1.5">
                <Input
                  className="bg-field"
                  inputMode="numeric"
                  value={draft.mileageKm}
                  onChange={(event) => onChange({ ...draft, mileageKm: wholeNumberInput(event.target.value, 6) })}
                />
                <span className="shrink-0">{labels.km}</span>
              </span>
            </ConciergeField>
          </div>
          {part === "time" ? null : (
            <ConciergeField label={labels.workSummary}>
              <Input
                className="bg-field"
                value={draft.workSummary}
                maxLength={300}
                onChange={(event) => onChange({ ...draft, workSummary: event.target.value })}
              />
            </ConciergeField>
          )}
        </>
      )}
    </div>
  );
}
