import { ClipboardCheck } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import type {
  AllDoctorOption,
  RecommendationLifecycleStatus,
} from "@/pages/patients/data/patient-clinical";

import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";
import { Field } from "./clinical-primitives";
import {
  LIFECYCLE_OPTIONS,
  RECOMMENDATION_PRIORITY_OPTIONS,
  RECOMMENDATION_TYPE_OPTIONS,
  allDoctorOptionLabel,
  blankToNull,
  inputClass,
  recommendationPeriodInverted,
  type Bilingual,
  type RecommendationDraft,
} from "./helpers";

export function RecommendationEditorDialog({
  editing,
  busy,
  canSubmit,
  doctorOptions,
  tx,
  onChange,
  onClose,
  onSubmit,
}: {
  editing: RecommendationDraft;
  busy: boolean;
  canSubmit: boolean;
  doctorOptions: AllDoctorOption[];
  tx: Bilingual;
  onChange: (patch: Partial<RecommendationDraft>) => void;
  onClose: () => void;
  onSubmit: () => void;
}) {
  return (
    <PatientSheetScaffold
      icon={ClipboardCheck}
      presentation="dialog"
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      width="form-heavy"
      title={
        editing.id
          ? `${tx("Редактировать", "Bearbeiten")}: ${tx("Рекомендация", "Empfehlung")}`
          : `${tx("Добавить", "Hinzufügen")}: ${tx("Рекомендация", "Empfehlung")}`
      }
      footer={
        <>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-8 rounded-lg"
            onClick={onClose}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="button"
            size="sm"
            className="h-8 rounded-lg"
            disabled={busy || !canSubmit}
            onClick={onSubmit}
          >
            {tx("Сохранить", "Speichern")}
          </Button>
        </>
      }
    >
      <div className="space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
        <Field label={tx("Заголовок", "Titel")}>
          <Input
            value={editing.title}
            onChange={(e) => onChange({ title: e.target.value })}
            className={inputClass}
            placeholder={tx("Контроль через 3 месяца", "Kontrolle in 3 Monaten")}
          />
        </Field>
        <Field label={tx("Описание", "Beschreibung")}>
          <textarea
            value={editing.description ?? ""}
            onChange={(e) => onChange({ description: blankToNull(e.target.value) })}
            className={cn(inputClass, "h-20 py-2")}
          />
        </Field>
        <div className="grid gap-2 md:grid-cols-2">
          <Field label={tx("Тип", "Typ")}>
            <NativeComboboxSelect
              value={editing.recommendation_type ?? ""}
              aria-label={tx("Тип", "Typ")}
              className={inputClass}
              onChange={(e) => onChange({ recommendation_type: e.target.value || null })}
            >
              <option value="">—</option>
              {RECOMMENDATION_TYPE_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {tx(option.ru, option.de)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field label={tx("Рекомендующий врач", "Empfehlender Arzt")}>
            <NativeComboboxSelect
              value={editing.source_doctor_id ?? ""}
              aria-label={tx("Рекомендующий врач", "Empfehlender Arzt")}
              className={inputClass}
              onChange={(e) => onChange({ source_doctor_id: e.target.value || null })}
            >
              <option value="">—</option>
              {doctorOptions.map((doctor) => (
                <option key={doctor.id} value={doctor.id}>
                  {allDoctorOptionLabel(doctor)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
        </div>
        <div className="grid gap-2 md:grid-cols-2">
          <Field label={tx("Дата рекомендации", "Empfohlen am")}>
            <Input
              type="date"
              value={editing.recommended_on ?? ""}
              onChange={(e) => onChange({ recommended_on: blankToNull(e.target.value) })}
              className={inputClass}
            />
          </Field>
          <Field label={tx("Приоритет", "Priorität")}>
            <NativeComboboxSelect
              value={editing.priority ?? ""}
              aria-label={tx("Приоритет", "Priorität")}
              className={inputClass}
              onChange={(e) => onChange({ priority: e.target.value || null })}
            >
              <option value="">—</option>
              {RECOMMENDATION_PRIORITY_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {tx(option.ru, option.de)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
        </div>
        <div className="grid gap-2 md:grid-cols-2">
          <Field label={tx("Действует с", "Gültig ab")}>
            <Input
              type="date"
              value={editing.valid_from ?? ""}
              onChange={(e) => onChange({ valid_from: blankToNull(e.target.value) })}
              className={inputClass}
            />
          </Field>
          <Field label={tx("Действует до", "Gültig bis")}>
            <Input
              type="date"
              value={editing.valid_to ?? ""}
              onChange={(e) => onChange({ valid_to: blankToNull(e.target.value) })}
              className={cn(inputClass, recommendationPeriodInverted(editing) && "border-destructive")}
              aria-invalid={recommendationPeriodInverted(editing) || undefined}
              aria-describedby={recommendationPeriodInverted(editing) ? "recommendation-period-error" : undefined}
            />
            {recommendationPeriodInverted(editing) ? (
              <p id="recommendation-period-error" role="alert" className="mt-1 text-xs text-destructive">
                {tx("Окончание срока действия раньше его начала.", "Das Ende der Gültigkeit liegt vor ihrem Beginn.")}
              </p>
            ) : null}
          </Field>
        </div>
        <div className="grid gap-2 md:grid-cols-3">
          <Field label={tx("Срок", "Fälligkeitsdatum")}>
            <Input
              type="date"
              aria-label={tx("Срок", "Fälligkeitsdatum")}
              value={editing.due_at ?? ""}
              onChange={(e) => onChange({ due_at: blankToNull(e.target.value) })}
              className={inputClass}
            />
          </Field>
          <Field label={tx("Напомнить за (дней)", "Erinnerung (Tage vorher)")}>
            <Input
              type="number"
              min={0}
              value={editing.reminder_lead_days ?? ""}
              onChange={(e) => {
                const raw = e.target.value.trim();
                onChange({ reminder_lead_days: raw === "" ? null : Number(raw) });
              }}
              className={inputClass}
            />
          </Field>
          <Field label={tx("Дата напоминания", "Erinnerungsdatum")}>
            <Input
              type="date"
              value={editing.reminder_at ?? ""}
              onChange={(e) => onChange({ reminder_at: blankToNull(e.target.value) })}
              className={inputClass}
            />
          </Field>
        </div>
        <Field label={tx("Статус выполнения", "Status")}>
          <NativeComboboxSelect
            value={editing.lifecycle_status}
            aria-label={tx("Статус выполнения", "Status")}
            className={inputClass}
            onChange={(e) => onChange({ lifecycle_status: e.target.value as RecommendationLifecycleStatus })}
          >
            {LIFECYCLE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {tx(option.ru, option.de)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        {editing.lifecycle_status !== "aktiv" ? (
          <div className="grid gap-2 md:grid-cols-2">
            <Field label={tx("Примечание к результату", "Ergebnisnotiz")}>
              <Input
                value={editing.outcome_note ?? ""}
                onChange={(e) => onChange({ outcome_note: blankToNull(e.target.value) })}
                className={inputClass}
              />
            </Field>
            {editing.lifecycle_status === "erfolg" ? (
              <Field label={tx("Дата выполнения", "Erledigt am")}>
                <Input
                  type="date"
                  value={editing.outcome_at ?? ""}
                  onChange={(e) => onChange({ outcome_at: blankToNull(e.target.value) })}
                  className={inputClass}
                />
              </Field>
            ) : null}
          </div>
        ) : null}
        <Field label={tx("Внутренняя заметка", "Interne Notiz")}>
          <textarea
            value={editing.note_intern ?? ""}
            onChange={(e) => onChange({ note_intern: blankToNull(e.target.value) })}
            className={cn(inputClass, "h-20 py-2")}
          />
        </Field>
      </div>
    </PatientSheetScaffold>
  );
}
