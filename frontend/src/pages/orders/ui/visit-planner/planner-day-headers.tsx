import { memo } from "react";

import { StaffLink } from "@/components/staff-link";
import { cn } from "@/lib/utils";
import { plannedDayLabel } from "../../model/order-planned-appointments";
import { draftDoctorsLabel } from "../../model/order-visit-planner";
import {
  ALL_DAY_CHIP_CLASS,
  type AllDayHeaderBucket,
  type ConflictDisplay,
} from "./types";

type PlannerDayHeadersProps = {
  days: readonly string[];
  lang: string;
  allDayByDay: ReadonlyMap<string, AllDayHeaderBucket>;
  activeDraftKey: string | null;
  activeVisitId: string | null;
  popoverHeaderDay: string | null;
  saving: boolean;
  openingVisitId: string | null;
  appointmentsHref?: string;
  editableVisitIds?: ReadonlySet<string>;
  bindPopoverAnchor: (element: HTMLElement | null) => void;
  conflictByDraftKey: ReadonlyMap<string, ConflictDisplay>;
  onSelectDraft: (key: string, day: string) => void;
  onOpenVisit: (id: string, day: string) => void;
  selectedFrom: string | null;
  selectedTo: string | null;
  onAllDayClick: (day: string) => void;
};

export const PlannerDayHeaders = memo(function PlannerDayHeaders({
  days,
  lang,
  allDayByDay,
  activeDraftKey,
  activeVisitId,
  popoverHeaderDay,
  saving,
  openingVisitId,
  appointmentsHref,
  editableVisitIds,
  bindPopoverAnchor,
  conflictByDraftKey,
  onSelectDraft,
  onOpenVisit,
  selectedFrom,
  selectedTo,
  onAllDayClick,
}: PlannerDayHeadersProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <>
      <div
        data-planner-head=""
        className="sticky left-0 top-0 z-30 flex items-end justify-end border-b border-border/70 bg-card px-1 pb-1.5 text-right text-[10px] leading-3 text-muted-foreground"
      >
        {tx("весь день", "ganztags")}
      </div>
      {days.map((day) => {
        const bucket = allDayByDay.get(day);
        const stays = bucket?.stays ?? [];
        const dayAllDayDrafts = bucket?.drafts ?? [];
        const selected = selectedFrom !== null && selectedTo !== null && day >= selectedFrom && day <= selectedTo;
        return (
          <div
            key={day}
            data-planner-day-head=""
            className="sticky top-0 z-20 flex flex-col border-b border-l border-border/70 bg-card px-1 py-1.5 text-center text-xs font-semibold"
          >
            {popoverHeaderDay === day ? (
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
                    conflictByDraftKey.has(draft.key) && "ring-2 ring-rose-500",
                    activeDraftKey === draft.key && "ring-2 ring-primary",
                  )}
                >
                  {text}
                </button>
              );
            })}
            {stays.map(({ key, slot }) => {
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
                      activeVisitId === editId && "ring-2 ring-primary",
                    )}
                  >
                    {text}
                  </button>
                );
              }
              return href ? (
                <StaffLink
                  key={key}
                  to={href}
                  data-testid="order-visit-planner-all-day"
                  title={[text, who].filter(Boolean).join(" · ")}
                  className={cn(ALL_DAY_CHIP_CLASS, "hover:underline")}
                >
                  {text}
                </StaffLink>
              ) : (
                <span
                  key={key}
                  data-testid="order-visit-planner-all-day"
                  title={[text, who].filter(Boolean).join(" · ")}
                  className={ALL_DAY_CHIP_CLASS}
                >
                  {text}
                </span>
              );
            })}
            <button
              type="button"
              data-all-day-slot={day}
              aria-label={`${plannedDayLabel(day, lang)} — ${tx("добавить приём на весь день", "ganztägigen Termin hinzufügen")}`}
              disabled={saving}
              onClick={() => onAllDayClick(day)}
              className={cn(
                "group mt-auto h-5 w-full rounded-md border border-dashed border-transparent text-[11px] font-semibold leading-4 text-primary hover:border-primary/60 hover:bg-primary/10 focus-visible:border-primary/60 focus-visible:bg-primary/10 focus-visible:outline-none pointer-coarse:h-8",
                selected && "border-solid border-primary/60 bg-primary/15",
              )}
            >
              <span className="opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100">
                {tx("+ весь день", "+ ganztags")}
              </span>
            </button>
          </div>
        );
      })}
    </>
  );
});
