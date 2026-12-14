import { useMemo } from "react";
import { LoaderCircle, Trash2, TriangleAlert, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import {
  appointmentSelectControlClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import { appointmentEndDateBounds } from "@/pages/appointments/model/appointment-span";
import type { AppointmentDetail, InterpreterOption } from "@/pages/appointments/model/types";
import {
  buildVisitDateWarnings,
  visitDateWarningText,
  type VisitOrderPeriod,
} from "@/pages/appointments/model/visit-date-warnings";
import { AllDayToggle } from "@/pages/appointments/ui/shared/all-day-toggle";
import { plannedDayLabel, type PlanningDoctor } from "../../model/order-planned-appointments";
import {
  clampDraftDuration,
  DEFAULT_VISIT_MINUTES,
  doctorKeyOf,
  draftDoctorIds,
  draftSpan,
  draftWithAllDay,
  matchDraftEstimateKey,
  minutesToTime,
  SAME_DAY_END_MINUTES,
  VISIT_DURATIONS,
  visitDurationLabel,
  type DraftVisit,
  type PlannerEstimateItem,
} from "../../model/order-visit-planner";
import { draftFromVisit } from "../../model/order-visit-update";
import type { useEndDateRefusal } from "../end-date-refusal";
import { PlanningDoctorPicker } from "../order-appointment-entry";
import {
  PlannerPopoverFrame,
  POPOVER_SHELL_BASE,
  type PlannerPopoverFrameProps,
} from "./planner-popover-frame";
import { doctorName } from "./types";

const NEWLINES_RE = /[\r\n]+/g;

type EndDateRefusalController = ReturnType<typeof useEndDateRefusal>;

type PlannerVisitEditorPopoverProps = Omit<PlannerPopoverFrameProps, "testId" | "className" | "children"> & {
  popoverKind: "draft" | "visit";
  lang: string;
  activeDraft: DraftVisit;
  activeSpan: ReturnType<typeof draftSpan>;
  editingVisit: { detail: AppointmentDetail; draft: DraftVisit } | null;
  doctors: readonly PlanningDoctor[];
  visitDoctorOptions: readonly PlanningDoctor[];
  preferredSpecialtyCodes: readonly string[];
  estimateItems: readonly PlannerEstimateItem[];
  interpreterOptions: readonly InterpreterOption[];
  orderPeriod: VisitOrderPeriod | null;
  endDateRefusal: EndDateRefusalController;
  endTimeError: string | null;
  visitSaving: boolean;
  visitError: string | null;
  onUpdateDraft: (key: string, patch: Partial<DraftVisit>) => void;
  onAddDoctor: (doctor: PlanningDoctor) => void;
  onAddAdditionalDoctor: (draft: DraftVisit, extra: PlanningDoctor) => void;
  onRemoveAdditionalDoctor: (draft: DraftVisit, doctorId: string) => void;
  onChangeDraftStart: (draft: DraftVisit, nextDate: string, nextStartTime: string) => void;
  onChangeDraftEnd: (draft: DraftVisit, endDate: string, timeEnd: string) => void;
  onChangeDraftEndTime: (draft: DraftVisit, timeEnd: string) => void;
  onClearEndTimeError: () => void;
  onRemoveDraft: (key: string) => void;
  onSaveVisit: () => void;
};

function VisitAdditionalDoctorsSection({
  lang,
  tx,
  activeDraft,
  activeDoctorIds,
  extraCandidates,
  preferredSpecialtyCodes,
  onAddDoctor,
  onAddAdditionalDoctor,
  onRemoveAdditionalDoctor,
}: {
  lang: string;
  tx: (ru: string, german: string) => string;
  activeDraft: DraftVisit;
  activeDoctorIds: string[];
  extraCandidates: readonly PlanningDoctor[];
  preferredSpecialtyCodes: readonly string[];
  onAddDoctor: (doctor: PlanningDoctor) => void;
  onAddAdditionalDoctor: (draft: DraftVisit, extra: PlanningDoctor) => void;
  onRemoveAdditionalDoctor: (draft: DraftVisit, doctorId: string) => void;
}) {
  const additionalDoctors = activeDraft.additionalDoctors ?? [];
  const candidateByKey = useMemo(
    () => new Map(extraCandidates.map((item) => [doctorKeyOf(item), item])),
    [extraCandidates],
  );

  return (
    <div
      data-testid="order-visit-planner-additional-doctors"
      className="space-y-1.5 rounded-lg border border-border/60 bg-muted/20 p-2"
    >
      <div className="text-[11px] font-medium text-muted-foreground">
        {tx("Дополнительные врачи", "Weitere Ärzte")}
      </div>
      {additionalDoctors.length > 0 ? (
        <div className="flex flex-wrap gap-1">
          {additionalDoctors.map((extra) => (
            <span
              key={extra.doctorId ?? doctorKeyOf(extra)}
              data-testid="order-visit-planner-additional-doctor-chip"
              title={extra.providerName}
              className="inline-flex max-w-full items-center gap-1 rounded-md border border-border bg-card px-1.5 py-0.5 text-xs text-foreground"
            >
              <span className="truncate font-medium">{doctorName(extra)}</span>
              <button
                type="button"
                aria-label={tx(
                  `Убрать врача ${doctorName(extra)}`,
                  `Arzt ${doctorName(extra)} entfernen`,
                )}
                onClick={() => extra.doctorId && onRemoveAdditionalDoctor(activeDraft, extra.doctorId)}
                className="inline-flex size-4 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-muted hover:text-foreground"
              >
                <X aria-hidden="true" className="size-3" />
              </button>
            </span>
          ))}
        </div>
      ) : null}
      {extraCandidates.length > 0 ? (
        <NativeComboboxSelect
          aria-label={tx("Добавить дополнительного врача", "Weiteren Arzt hinzufügen")}
          data-testid="order-visit-planner-add-additional-doctor"
          value=""
          onChange={(event) => {
            const picked = candidateByKey.get(event.target.value);
            if (picked) onAddAdditionalDoctor(activeDraft, picked);
          }}
          className={appointmentSelectControlClassName}
        >
          <option value="">
            {tx("+ Ещё врач (совместный приём / операция)…", "+ Weiterer Arzt (gemeinsamer Termin / OP)…")}
          </option>
          {extraCandidates.map((doctor) => (
            <option key={doctorKeyOf(doctor)} value={doctorKeyOf(doctor)}>
              {doctor.doctorName ? `${doctor.doctorName} · ${doctor.providerName}` : doctor.providerName}
            </option>
          ))}
        </NativeComboboxSelect>
      ) : null}
      <PlanningDoctorPicker
        lang={lang}
        stacked
        requireDoctor
        excludeDoctorIds={activeDoctorIds}
        preferredSpecialtyCodes={preferredSpecialtyCodes}
        triggerLabel={tx("Найти ещё врача…", "Anderen Arzt suchen…")}
        onAdd={(picked) => {
          if (!picked.doctorId) return;
          onAddDoctor(picked);
          onAddAdditionalDoctor(activeDraft, picked);
        }}
      />
    </div>
  );
}

function VisitScheduleFieldsSection({
  lang,
  de,
  tx,
  activeDraft,
  activeSpan,
  activeEndDate,
  allDay,
  allDayEditable,
  popoverKind,
  editingVisit,
  visitSaving,
  endDateRefusal,
  endTimeError,
  editDateWarnings,
  onUpdateDraft,
  onChangeDraftStart,
  onChangeDraftEnd,
  onChangeDraftEndTime,
  onClearEndTimeError,
}: {
  lang: string;
  de: boolean;
  tx: (ru: string, german: string) => string;
  activeDraft: DraftVisit;
  activeSpan: ReturnType<typeof draftSpan>;
  activeEndDate: string | null;
  allDay: boolean;
  allDayEditable: boolean;
  popoverKind: "draft" | "visit";
  editingVisit: { detail: AppointmentDetail; draft: DraftVisit } | null;
  visitSaving: boolean;
  endDateRefusal: EndDateRefusalController;
  endTimeError: string | null;
  editDateWarnings: ReturnType<typeof buildVisitDateWarnings>;
  onUpdateDraft: (key: string, patch: Partial<DraftVisit>) => void;
  onChangeDraftStart: (draft: DraftVisit, nextDate: string, nextStartTime: string) => void;
  onChangeDraftEnd: (draft: DraftVisit, endDate: string, timeEnd: string) => void;
  onChangeDraftEndTime: (draft: DraftVisit, timeEnd: string) => void;
  onClearEndTimeError: () => void;
}) {
  return (
    <>
      {allDayEditable ? (
        <AllDayToggle
          form={{ allDay }}
          disabled={visitSaving}
          onChange={(patch) => {
            const next = draftWithAllDay(
              activeDraft,
              Boolean(patch.allDay),
              popoverKind === "visit" && editingVisit ? draftFromVisit(editingVisit.detail) : null,
            );
            endDateRefusal.reset();
            onClearEndTimeError();
            onUpdateDraft(activeDraft.key, next);
          }}
        />
      ) : null}
      {activeEndDate || allDay ? null : (
        <div className="flex flex-wrap gap-1" role="group" aria-label={tx("Длительность", "Dauer")}>
          {VISIT_DURATIONS.map((minutes) => (
            <Button
              key={minutes}
              type="button"
              size="sm"
              variant={activeDraft.duration === minutes ? "default" : "outline"}
              aria-pressed={activeDraft.duration === minutes}
              disabled={activeDraft.start + minutes > SAME_DAY_END_MINUTES}
              className="min-h-9 px-2 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              onClick={() => {
                onClearEndTimeError();
                onUpdateDraft(activeDraft.key, { duration: minutes });
              }}
            >
              {visitDurationLabel(minutes, de)}
            </Button>
          ))}
        </div>
      )}
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <label className="space-y-1 text-xs text-muted-foreground">
          <span className="block">{tx("Дата начала", "Startdatum")}</span>
          <Input
            key={`start-date-${activeDraft.key}`}
            type="date"
            data-testid="order-visit-planner-start-date"
            value={activeDraft.date}
            onChange={(event) => {
              if (event.target.value) onChangeDraftStart(activeDraft, event.target.value, activeSpan.time_start);
            }}
            className="h-9 text-base text-foreground pointer-coarse:text-base lg:h-8 lg:text-[13px]"
          />
        </label>
        {allDay ? null : (
          <label className="space-y-1 text-xs text-muted-foreground">
            <span className="block">{tx("Время начала", "Startzeit")}</span>
            <Input
              key={`start-time-${activeDraft.key}`}
              type="time"
              data-testid="order-visit-planner-start-time"
              value={activeSpan.time_start}
              onChange={(event) => {
                if (event.target.value) onChangeDraftStart(activeDraft, activeDraft.date, event.target.value);
              }}
              className="h-9 text-base text-foreground pointer-coarse:text-base lg:h-8 lg:text-[13px]"
            />
          </label>
        )}
        <label className="space-y-1 text-xs text-muted-foreground">
          <span className="block">{tx("Дата завершения", "Enddatum")}</span>
          {endDateRefusal.wrap(
            <Input
              key={`end-date-${activeDraft.key}`}
              type="date"
              data-testid="order-visit-planner-end-date"
              {...appointmentEndDateBounds(activeDraft.date)}
              value={activeEndDate ?? activeDraft.date}
              aria-invalid={endDateRefusal.message ? true : undefined}
              onPickerValidation={endDateRefusal.onPickerValidation}
              onChange={(event) => onChangeDraftEnd(activeDraft, event.target.value, activeSpan.time_end)}
              className="h-9 text-base text-foreground pointer-coarse:text-base lg:h-8 lg:text-[13px]"
            />,
          )}
        </label>
        {allDay ? null : (
          <label className="space-y-1 text-xs text-muted-foreground">
            <span className="block">{tx("Время завершения", "Endzeit")}</span>
            <Input
              key={`end-time-${activeDraft.key}`}
              type="time"
              data-testid="order-visit-planner-end-time"
              value={activeSpan.time_end}
              aria-invalid={endTimeError ? true : undefined}
              onChange={(event) => {
                if (event.target.value) onChangeDraftEndTime(activeDraft, event.target.value);
              }}
              className="h-9 text-base text-foreground pointer-coarse:text-base lg:h-8 lg:text-[13px]"
            />
          </label>
        )}
      </div>
      {endDateRefusal.message || endTimeError ? (
        <p role="alert" data-testid="order-visit-planner-end-error" className="text-xs text-rose-700 dark:text-rose-400">
          {endDateRefusal.message ?? endTimeError}
        </p>
      ) : null}
      {editDateWarnings.length > 0 ? (
        <div role="status" data-testid="order-visit-planner-date-warnings" className="space-y-1">
          {editDateWarnings.map((warning) => (
            <p
              key={warning.kind}
              data-testid={`order-visit-planner-date-warning-${warning.kind}`}
              className="flex items-start gap-1.5 rounded-md border border-amber-200 bg-amber-50 px-2 py-1.5 text-xs text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
            >
              <TriangleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
              <span>{visitDateWarningText(warning, lang)}</span>
            </p>
          ))}
        </div>
      ) : null}
    </>
  );
}

export function PlannerVisitEditorPopover({
  popoverKind,
  lang,
  activeDraft,
  activeSpan,
  editingVisit,
  doctors,
  visitDoctorOptions,
  preferredSpecialtyCodes,
  estimateItems,
  interpreterOptions,
  orderPeriod,
  endDateRefusal,
  endTimeError,
  visitSaving,
  visitError,
  onUpdateDraft,
  onAddDoctor,
  onAddAdditionalDoctor,
  onRemoveAdditionalDoctor,
  onChangeDraftStart,
  onChangeDraftEnd,
  onChangeDraftEndTime,
  onClearEndTimeError,
  onRemoveDraft,
  onSaveVisit,
  onClose,
  ...frameProps
}: PlannerVisitEditorPopoverProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const activeEndDate = activeSpan.end_date;
  const unchangedExistingVisit =
    popoverKind === "visit" &&
    editingVisit &&
    editingVisit.detail.date === activeDraft.date &&
    (editingVisit.detail.end_date ?? null) === (activeEndDate ?? null);
  const editDateWarnings = unchangedExistingVisit
    ? []
    : buildVisitDateWarnings({
        status: popoverKind === "visit" && editingVisit ? editingVisit.detail.status : "planned",
        date: activeDraft.date,
        endDate: activeEndDate,
        orderPeriod,
      });
  const allDay = Boolean(activeDraft.allDay);
  const allDayEditable =
    popoverKind === "draft" ||
    (popoverKind === "visit" && Boolean(editingVisit) && !editingVisit?.detail.recurrence_series_id);
  const activeDoctorIds = useMemo(() => draftDoctorIds(activeDraft), [activeDraft]);
  const extraCandidates = useMemo(() => {
    const activeSet = new Set(activeDoctorIds);
    return doctors.filter((doctor) => Boolean(doctor.doctorId) && !activeSet.has(doctor.doctorId!));
  }, [activeDoctorIds, doctors]);
  const visitDoctorByKey = useMemo(
    () => new Map(visitDoctorOptions.map((doctor) => [doctorKeyOf(doctor), doctor])),
    [visitDoctorOptions],
  );
  const estimateItemByKey = useMemo(
    () => new Map(estimateItems.map((item) => [item.key, item])),
    [estimateItems],
  );

  return (
    <PlannerPopoverFrame
      {...frameProps}
      onClose={onClose}
      testId="order-visit-planner-editor"
      className={cn(
        POPOVER_SHELL_BASE,
        "max-w-[min(26rem,calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right)))] lg:w-[26rem] lg:max-w-[calc(100vw-2rem)]",
      )}
    >
      <div>
        {popoverKind === "visit" ? (
          <NativeComboboxSelect
            aria-label={tx("Врач", "Arzt")}
            data-testid="order-visit-planner-editor-doctor"
            value={doctorKeyOf(activeDraft.doctor)}
            onChange={(event) => {
              const next = visitDoctorByKey.get(event.target.value);
              if (!next) return;
              const filteredAdditional = (activeDraft.additionalDoctors ?? []).filter(
                (item) => item.doctorId !== next.doctorId,
              );
              onUpdateDraft(activeDraft.key, {
                doctor: next,
                additionalDoctors: filteredAdditional.length > 0 ? filteredAdditional : undefined,
              });
            }}
            className={cn(appointmentSelectControlClassName, "mb-1 font-semibold")}
          >
            {visitDoctorOptions.map((doctor) => (
              <option key={doctorKeyOf(doctor)} value={doctorKeyOf(doctor)}>
                {doctor.doctorName ? `${doctor.doctorName} · ${doctor.providerName}` : doctor.providerName}
              </option>
            ))}
          </NativeComboboxSelect>
        ) : (
          <div className="font-semibold">{doctorName(activeDraft.doctor)}</div>
        )}
        <div className="text-xs text-muted-foreground tabular-nums">
          {allDay ? (
            `${tx("Весь день", "Ganztägig")}: ${plannedDayLabel(activeDraft.date, lang)}${
              activeEndDate ? ` – ${plannedDayLabel(activeEndDate, lang)}` : ""
            }`
          ) : activeEndDate ? (
            `${plannedDayLabel(activeDraft.date, lang)}, ${activeSpan.time_start} – ${plannedDayLabel(activeEndDate, lang)}, ${activeSpan.time_end}`
          ) : (
            <>
              {plannedDayLabel(activeDraft.date, lang)}, {minutesToTime(activeDraft.start)}–
              {minutesToTime(activeDraft.start + activeDraft.duration)}
            </>
          )}
        </div>
      </div>

      <VisitAdditionalDoctorsSection
        lang={lang}
        tx={tx}
        activeDraft={activeDraft}
        activeDoctorIds={activeDoctorIds}
        extraCandidates={extraCandidates}
        preferredSpecialtyCodes={preferredSpecialtyCodes}
        onAddDoctor={onAddDoctor}
        onAddAdditionalDoctor={onAddAdditionalDoctor}
        onRemoveAdditionalDoctor={onRemoveAdditionalDoctor}
      />

      <div className="space-y-1">
        <div className="flex flex-wrap items-center justify-between gap-1.5 text-xs text-muted-foreground">
          <span>{tx("Название приёма", "Bezeichnung des Termins")}</span>
          <FieldAudienceBadge audience="patient" lang={lang} />
        </div>
        <Input
          value={activeDraft.title}
          aria-label={tx("Название приёма", "Bezeichnung des Termins")}
          placeholder={tx("Название приёма", "Bezeichnung des Termins")}
          aria-invalid={!activeDraft.title.trim() ? true : undefined}
          onChange={(event) => onUpdateDraft(activeDraft.key, { title: event.target.value })}
          className={cn(
            "h-9 text-base pointer-coarse:text-base lg:h-8 lg:text-[13px]",
            fieldAudienceInputClass("patient"),
            !activeDraft.title.trim() && "border-destructive",
          )}
        />
      </div>

      {estimateItems.length > 0 ? (
        <NativeComboboxSelect
          aria-label={tx("Из сметы", "Aus dem Kostenvoranschlag")}
          data-testid="order-visit-planner-work-type"
          value={matchDraftEstimateKey(activeDraft, estimateItems)}
          onChange={(event) => {
            const picked = estimateItemByKey.get(event.target.value);
            if (!picked) return;
            const nextPatch: Partial<DraftVisit> = { title: picked.visitTitle };
            if (!activeEndDate && picked.durationMinutes && activeDraft.duration === DEFAULT_VISIT_MINUTES) {
              nextPatch.duration = clampDraftDuration(activeDraft.start, picked.durationMinutes);
            }
            onClearEndTimeError();
            onUpdateDraft(activeDraft.key, nextPatch);
          }}
          className={appointmentSelectControlClassName}
        >
          <option value="">{tx("Из сметы…", "Aus dem Kostenvoranschlag…")}</option>
          {estimateItems.map((item) => {
            const prefix = item.state === "pending" ? "" : "✓ ";
            const base = item.subtitle ? `${item.subtitle}: ${item.label}` : item.label;
            const dur = item.durationMinutes ? ` (${visitDurationLabel(item.durationMinutes, de)})` : "";
            return (
              <option key={item.key} value={item.key}>
                {`${prefix}${base}${dur}`}
              </option>
            );
          })}
        </NativeComboboxSelect>
      ) : null}

      <VisitScheduleFieldsSection
        lang={lang}
        de={de}
        tx={tx}
        activeDraft={activeDraft}
        activeSpan={activeSpan}
        activeEndDate={activeEndDate}
        allDay={allDay}
        allDayEditable={allDayEditable}
        popoverKind={popoverKind}
        editingVisit={editingVisit}
        visitSaving={visitSaving}
        endDateRefusal={endDateRefusal}
        endTimeError={endTimeError}
        editDateWarnings={editDateWarnings}
        onUpdateDraft={onUpdateDraft}
        onChangeDraftStart={onChangeDraftStart}
        onChangeDraftEnd={onChangeDraftEnd}
        onChangeDraftEndTime={onChangeDraftEndTime}
        onClearEndTimeError={onClearEndTimeError}
      />

      <label className="flex min-h-9 items-center gap-2 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0">
        <input
          type="checkbox"
          checked={activeDraft.interpreterNeeded}
          onChange={(event) =>
            onUpdateDraft(activeDraft.key, {
              interpreterNeeded: event.target.checked,
              interpreterId: event.target.checked ? activeDraft.interpreterId : "",
            })
          }
        />
        {tx("Нужен переводчик", "Dolmetscher benötigt")}
      </label>
      {activeDraft.interpreterNeeded ? (
        <NativeComboboxSelect
          aria-label={tx("Переводчик", "Dolmetscher")}
          value={activeDraft.interpreterId}
          onChange={(event) => onUpdateDraft(activeDraft.key, { interpreterId: event.target.value })}
          className={appointmentSelectControlClassName}
        >
          <option value="">{tx("Назначить позже", "Später zuweisen")}</option>
          {interpreterOptions.map((option) => (
            <option key={option.id} value={option.id}>
              {option.name}
            </option>
          ))}
        </NativeComboboxSelect>
      ) : null}

      <div className="space-y-1">
        <div className="flex flex-wrap items-center justify-between gap-1.5 text-xs text-muted-foreground">
          <span>{tx("Текст для пациента", "Text für den Patienten")}</span>
          <FieldAudienceBadge audience="patient" lang={lang} />
        </div>
        <textarea
          rows={2}
          value={activeDraft.patientPlanText}
          aria-label={tx("Текст для пациента", "Text für den Patienten")}
          placeholder={tx("Текст для пациента (строка в плане)", "Text für den Patienten (Zeile im Plan)")}
          onChange={(event) =>
            onUpdateDraft(activeDraft.key, {
              patientPlanText: event.target.value.replace(NEWLINES_RE, " "),
            })
          }
          className={cn(
            appointmentTextareaControlClassName,
            "min-h-[3.25rem] resize-y text-base pointer-coarse:text-base lg:text-[13px]",
            fieldAudienceInputClass("patient"),
          )}
        />
      </div>

      <div className="space-y-1">
        <div className="flex flex-wrap items-center justify-between gap-1.5 text-xs text-muted-foreground">
          <span>{tx("Примечание", "Hinweis")}</span>
          <FieldAudienceBadge audience="patient" lang={lang} />
        </div>
        <textarea
          rows={2}
          value={activeDraft.patientPreparationNote}
          aria-label={tx("Примечание", "Hinweis")}
          placeholder={tx("Примечание, напр. «Пожалуйста, не завтракайте!»", "Hinweis, z. B. «Bitte nicht frühstücken!»")}
          onChange={(event) =>
            onUpdateDraft(activeDraft.key, {
              patientPreparationNote: event.target.value.replace(NEWLINES_RE, " "),
            })
          }
          className={cn(
            appointmentTextareaControlClassName,
            "min-h-[3.25rem] resize-y text-base pointer-coarse:text-base lg:text-[13px]",
            fieldAudienceInputClass("patient"),
          )}
        />
      </div>

      {popoverKind === "visit" ? (
        <>
          {visitError ? (
            <p role="alert" data-testid="order-visit-planner-editor-error" className="text-xs text-rose-700 dark:text-rose-400">
              {visitError}
            </p>
          ) : null}
          <div className="flex flex-wrap items-center justify-end gap-2 pt-1">
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              disabled={visitSaving}
              onClick={onClose}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              size="sm"
              className="min-h-9 gap-1 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              data-testid="order-visit-planner-editor-save"
              disabled={visitSaving}
              onClick={onSaveVisit}
            >
              {visitSaving ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {tx("Сохранить", "Speichern")}
            </Button>
          </div>
        </>
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="min-h-9 gap-1 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
            onClick={() => onRemoveDraft(activeDraft.key)}
          >
            <Trash2 className="size-3.5" />
            {tx("Убрать", "Entfernen")}
          </Button>
          <Button
            type="button"
            size="sm"
            className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
            onClick={() => {
              if (endDateRefusal.refused) endDateRefusal.show();
              else if (!endTimeError) onClose();
            }}
          >
            {tx("Готово", "Fertig")}
          </Button>
        </div>
      )}
    </PlannerPopoverFrame>
  );
}
