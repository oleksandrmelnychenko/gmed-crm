import { StaffLink } from "@/components/staff-link";
import { cn } from "@/lib/utils";
import { appointmentCoversDay } from "@/pages/appointments/model/appointment-span";
import { plannedDayLabel } from "../../model/order-planned-appointments";
import {
  draftDoctorsLabel,
  draftSpan,
  type BusySlot,
  type DraftVisit,
} from "../../model/order-visit-planner";
import {
  ALL_DAY_CHIP_CLASS,
  type ConflictDisplay,
  type PlannerPopoverState,
} from "./types";

type PlannerDayHeadersProps = {
  days: readonly string[];
  lang: string;
  allDayBusy: readonly BusySlot[];
  allDayDrafts: readonly DraftVisit[];
  popover: PlannerPopoverState;
  popoverInHeader: boolean;
  popoverDate: string | null;
  saving: boolean;
  openingVisitId: string | null;
  appointmentsHref?: string;
  editableVisitIds?: ReadonlySet<string>;
  bindPopoverAnchor: (element: HTMLElement | null) => void;
  conflictText: (draft: DraftVisit) => ConflictDisplay | null;
  onSelectDraft: (key: string, day: string) => void;
  onOpenVisit: (id: string, day: string) => void;
};

export function PlannerDayHeaders({
  days,
  lang,
  allDayBusy,
  allDayDrafts,
  popover,
  popoverInHeader,
  popoverDate,
  saving,
  openingVisitId,
  appointmentsHref,
  editableVisitIds,
  bindPopoverAnchor,
  conflictText,
  onSelectDraft,
  onOpenVisit,
}: PlannerDayHeadersProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <>
      <div className="sticky left-0 top-0 z-30 border-b border-border/70 bg-card" />
      {days.map((day) => {
        const stays = allDayBusy.filter((slot) => appointmentCoversDay(slot, day));
        const dayAllDayDrafts = allDayDrafts.filter((draft) => appointmentCoversDay(draftSpan(draft), day));
        return (
          <div
            key={day}
            className="sticky top-0 z-20 border-b border-l border-border/70 bg-card px-1 py-1.5 text-center text-xs font-semibold"
          >
            {popoverInHeader && popoverDate === day ? (
              <span ref={bindPopoverAnchor} aria-hidden="true" className="pointer-events-none absolute inset-0" />
            ) : null}
            {plannedDayLabel(day, lang)}
            {dayAllDayDrafts.map((draft) => {
              const text = `${tx("Весь день", "Ganztägig")}: ${draft.title || draftDoctorsLabel(draft)}`;
              return (
                <button
                  key={draft.key}
                  type="button"
                  data-testid="order-visit-planner-all-day-draft"
                  title={[text, draftDoctorsLabel(draft)].join(" · ")}
                  disabled={saving}
                  onClick={() => onSelectDraft(draft.key, day)}
                  className={cn(
                    ALL_DAY_CHIP_CLASS,
                    "w-full cursor-pointer border-dashed hover:underline",
                    conflictText(draft) && "ring-2 ring-rose-500",
                    popover?.kind === "draft" && popover.key === draft.key && "ring-2 ring-orange-500",
                  )}
                >
                  {text}
                </button>
              );
            })}
            {stays.map((slot, index) => {
              const text = `${tx("Весь день", "Ganztägig")}: ${slot.title ?? tx("Приём пациента", "Termin des Patienten")}`;
              const who = [slot.provider_name, slot.doctor_name].filter(Boolean).join(" · ");
              const href =
                appointmentsHref && slot.same_order && slot.id
                  ? `${appointmentsHref}&appointment=${encodeURIComponent(slot.id)}`
                  : null;
              const editId = slot.same_order && slot.id && editableVisitIds?.has(slot.id) ? slot.id : null;
              if (editId) {
                return (
                  <button
                    key={editId}
                    type="button"
                    data-testid="order-visit-planner-all-day"
                    title={[text, who].filter(Boolean).join(" · ")}
                    disabled={openingVisitId === editId}
                    onClick={() => onOpenVisit(editId, day)}
                    className={cn(
                      ALL_DAY_CHIP_CLASS,
                      "w-full cursor-pointer hover:underline",
                      popover?.kind === "visit" && popover.id === editId && "ring-2 ring-orange-500",
                    )}
                  >
                    {text}
                  </button>
                );
              }
              return href ? (
                <StaffLink
                  key={slot.id ?? index}
                  to={href}
                  data-testid="order-visit-planner-all-day"
                  title={[text, who].filter(Boolean).join(" · ")}
                  className={cn(ALL_DAY_CHIP_CLASS, "hover:underline")}
                >
                  {text}
                </StaffLink>
              ) : (
                <span
                  key={slot.id ?? index}
                  data-testid="order-visit-planner-all-day"
                  title={[text, who].filter(Boolean).join(" · ")}
                  className={ALL_DAY_CHIP_CLASS}
                >
                  {text}
                </span>
              );
            })}
          </div>
        );
      })}
    </>
  );
}
