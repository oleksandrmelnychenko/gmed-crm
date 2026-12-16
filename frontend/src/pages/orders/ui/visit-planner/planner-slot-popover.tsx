import { useMemo } from "react";
import { ConciergeBell, Plus, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { plannedDayLabel, type PlanningDoctor } from "../../model/order-planned-appointments";
import {
  DEFAULT_VISIT_MINUTES,
  doctorKeyOf,
  draftSpan,
  existingVisitAt,
  existingVisitLabel,
  minutesToTime,
  sortDoctorsForEstimateItem,
  visitDurationLabel,
  type BusySlot,
  type PlannerEstimateItem,
  type SlotPlacement,
} from "../../model/order-visit-planner";
import { PlanningDoctorPicker } from "../order-appointment-entry";
import { useVisitDoctorOptions, VisitDoctorSearch } from "../visit-doctor-search";
import {
  PlannerPopoverFrame,
  POPOVER_SHELL_BASE,
  type PlannerPopoverFrameProps,
} from "./planner-popover-frame";
import { doctorName } from "./types";

const NO_DOCTORS: readonly PlanningDoctor[] = [];
const NO_IDS: readonly string[] = [];

type PlannerSlotPopoverProps = Omit<PlannerPopoverFrameProps, "testId" | "className" | "children" | "header" | "footer"> & {
  slot: SlotPlacement;
  draftMode: boolean;
  doctors: readonly PlanningDoctor[];
  preferredSpecialtyCodes: readonly string[];
  selectedEstimateItem: PlannerEstimateItem | null;
  timedBusy: readonly BusySlot[];
  swatchOf: (doctor: PlanningDoctor) => string;
  onClearEstimate: () => void;
  onPlaceDraft: (doctor: PlanningDoctor, slot: SlotPlacement) => void;
  onAddNonMedical?: (seed: { mode: "non_medical" | "concierge"; date: string; timeStart: string }) => void;
};

export function PlannerSlotPopover({
  slot,
  lang,
  draftMode,
  doctors,
  preferredSpecialtyCodes,
  selectedEstimateItem,
  timedBusy,
  swatchOf,
  onClearEstimate,
  onPlaceDraft,
  onAddNonMedical,
  onClose,
  ...frameProps
}: PlannerSlotPopoverProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const slotDoctors = sortDoctorsForEstimateItem(doctors, selectedEstimateItem);
  const slotPreferredSpecialties = selectedEstimateItem?.specializationCode
    ? [
        selectedEstimateItem.specializationCode,
        ...preferredSpecialtyCodes.filter((code) => code !== selectedEstimateItem.specializationCode),
      ]
    : preferredSpecialtyCodes;
  const slotDuration = slot.duration ?? selectedEstimateItem?.durationMinutes ?? DEFAULT_VISIT_MINUTES;
  const existing = slot.allDay ? null : existingVisitAt(slot.date, slot.start, slotDuration, timedBusy);
  const { options, failed } = useVisitDoctorOptions(lang);
  const otherOptions = useMemo(() => {
    const listed = new Set(doctors.map(doctorKeyOf));
    return options?.filter((option) => !listed.has(option.key)) ?? null;
  }, [doctors, options]);
  const ranged = slot.allDay || slot.duration !== undefined;
  const span = draftSpan({ ...slot, duration: slotDuration });
  const firstDay = plannedDayLabel(slot.date, lang);
  const lastDay = span.end_date ? plannedDayLabel(span.end_date, lang) : null;
  let when = `${firstDay}, ${minutesToTime(slot.start)}`;
  if (slot.allDay) {
    when = `${lastDay ? `${firstDay} – ${lastDay}` : firstDay}, ${tx("весь день", "ganztägig")}`;
  } else if (ranged) {
    when = lastDay
      ? `${firstDay}, ${span.time_start} – ${lastDay}, ${span.time_end}`
      : `${firstDay}, ${span.time_start}–${span.time_end}`;
  }

  return (
    <PlannerPopoverFrame
      {...frameProps}
      onClose={onClose}
      testId="order-visit-planner-choose"
      className={cn(POPOVER_SHELL_BASE, "lg:w-80")}
      lang={lang}
      header={
        <>
          <div className="font-semibold">{tx("Какой врач?", "Welcher Arzt?")}</div>
          <div className="text-xs text-muted-foreground tabular-nums">{when}</div>
        </>
      }
    >
      {selectedEstimateItem ? (
        <div
          data-testid="order-visit-planner-choose-estimate"
          className="flex items-start justify-between gap-2 rounded-lg border border-border bg-muted/40 px-2 py-1.5 text-xs"
        >
          <span className="min-w-0">
            <span className="block text-[10px] font-semibold uppercase tracking-wide text-muted-foreground">
              {tx("Из сметы", "Aus dem KV")}
              {selectedEstimateItem.durationMinutes
                ? ` · ${visitDurationLabel(selectedEstimateItem.durationMinutes, de)}`
                : ""}
            </span>
            <span className="block truncate font-medium text-foreground">
              {selectedEstimateItem.label}
            </span>
          </span>
          <button
            type="button"
            aria-label={tx("Поставить приём вне сметы", "Termin außerhalb des KV setzen")}
            title={tx("Поставить приём вне сметы", "Termin außerhalb des KV setzen")}
            onClick={onClearEstimate}
            className="inline-flex size-8 shrink-0 items-center justify-center rounded p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-6"
          >
            <X aria-hidden="true" className="size-3.5" />
          </button>
        </div>
      ) : null}
      {existing ? (
        <p
          data-testid="order-visit-planner-choose-warning"
          className="rounded-md border border-amber-200 bg-amber-50 px-2 py-1.5 text-xs text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
        >
          {tx(
            `Пересечётся с приёмом пациента ${existingVisitLabel(existing)}. После выбора сократите длительность или возьмите другое время.`,
            `Überschneidet sich mit dem Termin des Patienten ${existingVisitLabel(existing)}. Danach Dauer kürzen oder andere Zeit wählen.`,
          )}
        </p>
      ) : null}
      {slotDoctors.length > 0 ? (
        <div className="space-y-1">
          {slotDoctors.map(({ doctor, fromEstimate }) => (
            <button
              key={doctorKeyOf(doctor)}
              type="button"
              data-testid="order-visit-planner-doctor"
              onClick={() => onPlaceDraft(doctor, slot)}
              className={cn(
                "flex min-h-10 w-full items-center gap-2 rounded-lg border px-2 py-1.5 text-left hover:border-primary/50 hover:bg-primary/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
                fromEstimate ? "border-foreground/30 bg-muted/25" : "border-border/70",
              )}
            >
              <span aria-hidden="true" className={cn("h-6 w-1.5 shrink-0 rounded", swatchOf(doctor))} />
              <span className="min-w-0 flex-1">
                <span className="block truncate font-semibold">{doctorName(doctor)}</span>
                {doctor.doctorName ? (
                  <span className="block truncate text-xs text-muted-foreground">{doctor.providerName}</span>
                ) : null}
              </span>
              {fromEstimate ? (
                <span className="shrink-0 rounded-full border border-border bg-background px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                  {tx("по смете", "aus KV")}
                </span>
              ) : null}
            </button>
          ))}
        </div>
      ) : null}
      <div className="space-y-1.5">
        {failed ? null : (
          <VisitDoctorSearch
            lang={lang}
            orderDoctors={NO_DOCTORS}
            options={otherOptions}
            excludeDoctorIds={NO_IDS}
            label={tx("Найти врача…", "Arzt suchen…")}
            onPick={(doctor) => onPlaceDraft(doctor, slot)}
            testId="order-visit-planner-find-doctor"
          />
        )}
        <PlanningDoctorPicker
          lang={lang}
          stacked
          preferredSpecialtyCodes={slotPreferredSpecialties}
          triggerLabel={tx("Подобрать по клинике", "Nach Klinik wählen")}
          onAdd={(doctor) => onPlaceDraft(doctor, slot)}
        />
      </div>
      {!draftMode && onAddNonMedical && !ranged ? (
        <div className="grid grid-cols-2 gap-1.5 border-t border-border/60 pt-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            data-testid="order-visit-planner-non-medical"
            className="min-h-9 w-full justify-center gap-1.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
            onClick={() => {
              onClose();
              onAddNonMedical({ mode: "non_medical", date: slot.date, timeStart: minutesToTime(slot.start) });
            }}
          >
            <Plus aria-hidden="true" className="size-3.5" />
            {tx("Немед. приём", "Nicht-med. Termin")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            data-testid="order-visit-planner-concierge"
            className="min-h-9 w-full justify-center gap-1.5 border-teal-300/80 text-xs text-teal-900 hover:bg-teal-50 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 dark:border-teal-800 dark:text-teal-200 dark:hover:bg-teal-950/40"
            onClick={() => {
              onClose();
              onAddNonMedical({ mode: "concierge", date: slot.date, timeStart: minutesToTime(slot.start) });
            }}
          >
            <ConciergeBell aria-hidden="true" className="size-3.5" />
            {tx("Консьерж-услуга", "Concierge-Service")}
          </Button>
        </div>
      ) : null}
    </PlannerPopoverFrame>
  );
}
