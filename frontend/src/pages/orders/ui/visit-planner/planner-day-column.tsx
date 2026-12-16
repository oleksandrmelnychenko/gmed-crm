import { memo, type CSSProperties, type DragEvent, type ReactNode } from "react";
import { Check, EyeOff, LoaderCircle, Plus, X } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { cn } from "@/lib/utils";
import { appointmentStatusBadgeClassName } from "@/pages/appointments/appearance/status-appearance";
import { isMultiDayAppointment } from "@/pages/appointments/model/appointment-span";
import type { AppointmentStatus } from "@/pages/appointments/model/types";
import type { OrderPipelineAppointment } from "../../model/order-pipeline";
import { plannedDayLabel } from "../../model/order-planned-appointments";
import {
  busySpanLabel,
  doctorKeyOf,
  draftDoctorsLabel,
  draftSpanLabel,
  edgeMarkerLabel,
  GRID_END_MINUTES,
  GRID_STEP_MINUTES,
  minutesToTime,
  scopesLabel,
  type BusySlot,
  type GridSegment,
  type PlannerEstimateAppointment,
} from "../../model/order-visit-planner";
import {
  DOCTOR_TONES,
  doctorName,
  EDGE_MARKER_PX,
  ROW_PX,
  topOf,
  visitStatusLabel,
  type ConflictDisplay,
  type DayColumnModel,
  type DayEdgePosition,
} from "./types";

const CHIP_CLASS =
  "inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap rounded border px-1 text-[10px] font-medium leading-[14px]";

function laneStyleFor(
  lanes: ReadonlyMap<string, { lane: number; lanes: number }>,
  id: string,
): CSSProperties {
  const place = lanes.get(id);
  if (!place || place.lanes === 1) return { left: 2, right: 2 };
  return {
    left: `calc(${(place.lane * 100) / place.lanes}% + 2px)`,
    width: `calc(${100 / place.lanes}% - 4px)`,
  };
}

function edgeStyleFor(
  edgePositions: ReadonlyMap<string, DayEdgePosition>,
  id: string,
  edge: "top" | "bottom",
): CSSProperties {
  const pos = edgePositions.get(id);
  const total = pos?.total ?? 1;
  const share = 100 / total;
  return {
    ...(edge === "top" ? { top: 1 } : { bottom: 1 }),
    height: EDGE_MARKER_PX,
    ...(total === 1
      ? { left: 2, right: 2 }
      : { left: `calc(${(pos?.index ?? 0) * share}% + 2px)`, width: `calc(${share}% - 4px)` }),
  };
}

const GHOST_CLASS =
  "pointer-events-none absolute inset-x-0.5 z-[1] items-start gap-1 overflow-hidden rounded-md border border-dashed border-primary/60 bg-primary/10 px-1.5 py-0.5 text-[11px] font-semibold leading-4 text-primary";

const PlannerDaySlotGrid = memo(function PlannerDaySlotGrid({
  day,
  dayLabel,
  lang,
  slots,
  covered,
  taken,
  ghostStart,
  ghostEnd,
  hoverRows,
  hasSelectedEstimate,
  saving,
  onSlotClick,
  onDrop,
}: {
  day: string;
  dayLabel: string;
  lang: string;
  slots: readonly number[];
  covered: ReadonlySet<number>;
  taken: ReadonlySet<number>;
  ghostStart: number | null;
  ghostEnd: number | null;
  hoverRows: number;
  hasSelectedEstimate: boolean;
  saving: boolean;
  onSlotClick: (day: string, minutes: number) => void;
  onDrop: (event: DragEvent<HTMLElement>, date: string, start: number) => void;
}) {
  const de = lang === "de";
  const takenLabel = de ? "Patient schon gebucht" : "пациент уже записан";
  const addLabel = de ? "Termin hinzufügen" : "добавить приём";
  const hoverLabel = hasSelectedEstimate
    ? de ? "+ aus KV" : "+ из сметы"
    : de ? "+ Termin" : "+ приём";

  return (
    <>
      {slots.map((minutes) => {
        const isTaken = taken.has(minutes);
        const timeStr = minutesToTime(minutes);
        const selected = ghostStart !== null && ghostEnd !== null && minutes >= ghostStart && minutes < ghostEnd;
        let freeRows = 1;
        while (
          freeRows < hoverRows &&
          minutes + freeRows * GRID_STEP_MINUTES < GRID_END_MINUTES &&
          !covered.has(minutes + freeRows * GRID_STEP_MINUTES)
        ) {
          freeRows += 1;
        }
        return (
          <button
            key={minutes}
            type="button"
            data-slot-time={timeStr}
            aria-label={`${dayLabel} ${timeStr} — ${isTaken ? takenLabel : addLabel}`}
            aria-disabled={isTaken || undefined}
            onClick={() => {
              if (!saving && !isTaken) onSlotClick(day, minutes);
            }}
            onDragOver={(event) => event.preventDefault()}
            onDrop={(event) => onDrop(event, day, minutes)}
            className={cn(
              "group relative block w-full border-b border-border/40 text-left focus-visible:outline-none",
              isTaken && "cursor-not-allowed",
              minutes % 60 === 30 && "border-dashed",
            )}
            style={{ height: ROW_PX }}
          >
            {covered.has(minutes) ? null : (
              <span
                className={cn(GHOST_CLASS, "hidden", !selected && "group-hover:flex group-focus-visible:flex")}
                style={{ top: 1, height: freeRows * ROW_PX - 3 }}
              >
                <span>{hoverLabel}</span>
                <span className="ml-auto font-normal tabular-nums opacity-70">{timeStr}</span>
              </span>
            )}
          </button>
        );
      })}
    </>
  );
});

const PlannerExistingVisitCard = memo(function PlannerExistingVisitCard({
  day,
  slot,
  segment,
  laneStyle,
  existing,
  lang,
  appointmentsHref,
  plannedVisitIds,
  confirmingVisitIdSet,
  isConfirmingAny,
  editableVisitIds,
  isActiveVisit,
  isOpeningVisit,
  onOpenVisit,
  onConfirmVisit,
  onCancelVisit,
  onAddToEstimate,
}: {
  day: string;
  slot: BusySlot;
  segment: GridSegment;
  laneStyle: CSSProperties;
  existing: (PlannerEstimateAppointment & Partial<OrderPipelineAppointment>) | undefined;
  lang: string;
  appointmentsHref?: string;
  plannedVisitIds?: ReadonlySet<string>;
  confirmingVisitIdSet: ReadonlySet<string> | null;
  isConfirmingAny: boolean;
  editableVisitIds?: ReadonlySet<string>;
  isActiveVisit: boolean;
  isOpeningVisit: boolean;
  onOpenVisit: (id: string, day: string) => void;
  onConfirmVisit?: (appointmentId: string) => void;
  onCancelVisit?: (appointmentId: string) => void;
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { start, end } = segment;
  const range = busySpanLabel(slot);
  const who = [slot.doctor_name, slot.provider_name].filter(Boolean).join(" · ");
  const visitId =
    slot.same_order && slot.id && plannedVisitIds?.has(slot.id) && onConfirmVisit ? slot.id : null;
  const editId = slot.same_order && slot.id && editableVisitIds?.has(slot.id) ? slot.id : null;
  const cancelId = editId && onCancelVisit ? editId : null;
  const openThis = () => {
    if (editId) onOpenVisit(editId, day);
  };
  const isNonMedical = existing?.appointment_type === "non_medical";
  const outsideQuote = Boolean(existing?.outside_signed_quote && existing.status !== "cancelled");
  const hiddenFromPatient = Boolean(
    existing && existing.portal_released_at === null && existing.appointment_type !== "internal",
  );
  const detailHref =
    !editId && appointmentsHref && slot.same_order && slot.id
      ? `${appointmentsHref}&appointment=${encodeURIComponent(slot.id)}`
      : null;
  const cardTitle = slot.title ?? tx("Приём пациента", "Termin des Patienten");
  const cardHeight = ((end - start) / GRID_STEP_MINUTES) * ROW_PX - 2;
  const roomy = cardHeight >= 96;
  const showWho = cardHeight >= 70;
  const canAddToEstimate = Boolean(outsideQuote && onAddToEstimate && existing && "date" in existing);
  const status = existing?.status ?? null;
  const statusLabel = !slot.same_order
    ? tx("Другой заказ", "Anderer Auftrag")
    : status
      ? visitStatusLabel(status, tx)
      : tx("Уже записан", "Schon gebucht");

  const confirmButton = visitId ? (
    <button
      type="button"
      data-testid="order-visit-planner-confirm"
      aria-label={tx("Подтвердить приём", "Termin bestätigen")}
      title={tx("Подтвердить приём", "Termin bestätigen")}
      disabled={isConfirmingAny}
      onClick={(event) => {
        event.stopPropagation();
        onConfirmVisit?.(visitId);
      }}
      className={cn(
        "pointer-events-auto inline-flex shrink-0 items-center justify-center gap-1 rounded border border-emerald-600 bg-white text-emerald-700 hover:bg-emerald-50 disabled:opacity-50 dark:bg-slate-900 dark:text-emerald-300",
        roomy ? "h-5 min-w-5 px-1 text-[10px] font-medium" : "size-5",
      )}
    >
      {confirmingVisitIdSet?.has(visitId) ? (
        <LoaderCircle className="size-3 animate-spin" />
      ) : (
        <Check aria-hidden="true" className="size-3" />
      )}
      {roomy ? <span className="hidden @[10rem]:inline">{tx("Подтвердить", "Bestätigen")}</span> : null}
    </button>
  ) : null;

  const cancelButton = cancelId ? (
    <button
      type="button"
      data-testid="order-visit-planner-cancel"
      aria-label={tx("Отменить приём", "Termin absagen")}
      title={tx("Отменить приём", "Termin absagen")}
      disabled={isConfirmingAny}
      onClick={(event) => {
        event.stopPropagation();
        onCancelVisit?.(cancelId);
      }}
      className={cn(
        "pointer-events-auto inline-flex shrink-0 items-center justify-center gap-1 rounded border border-destructive/50 bg-white text-destructive hover:bg-destructive/10 disabled:opacity-50 dark:bg-slate-900",
        roomy ? "h-5 min-w-5 px-1 text-[10px] font-medium" : "size-5",
      )}
    >
      <X aria-hidden="true" className="size-3" />
      {roomy ? <span className="hidden @[10rem]:inline">{tx("Отменить", "Absagen")}</span> : null}
    </button>
  ) : null;

  const addToEstimateButton = canAddToEstimate ? (
    <button
      type="button"
      data-testid="order-visit-planner-existing-add-to-estimate"
      aria-label={tx("Добавить в смету", "In den KV aufnehmen")}
      title={tx("Добавить в смету", "In den KV aufnehmen")}
      onClick={(event) => {
        event.stopPropagation();
        onAddToEstimate?.(existing as OrderPipelineAppointment);
      }}
      className={cn(
        "pointer-events-auto inline-flex h-5 shrink-0 items-center justify-center gap-0.5 rounded border border-amber-400 bg-white text-[10px] font-medium text-amber-900 hover:bg-amber-50 dark:bg-slate-900 dark:text-amber-200",
        roomy ? "px-1" : "min-w-5 px-0.5 @[10rem]:px-1",
      )}
    >
      <Plus aria-hidden="true" className={cn("size-3", roomy && "hidden @[10rem]:inline")} />
      <span className={roomy ? undefined : "hidden @[10rem]:inline"}>{tx("В смету", "In KV")}</span>
    </button>
  ) : null;

  return (
    <div
      data-testid="order-visit-planner-existing"
      data-appointment-type={existing?.appointment_type ?? undefined}
      title={[
        `${statusLabel}: ${range} ${slot.title ?? ""}`.trim(),
        who,
        outsideQuote ? tx("Вне сметы", "Außerhalb KV") : "",
        hiddenFromPatient ? tx("Не видно пациенту", "Für Patienten nicht sichtbar") : "",
      ]
        .filter(Boolean)
        .join(" · ")}
      role={editId ? "button" : undefined}
      tabIndex={editId ? 0 : undefined}
      aria-label={editId ? `${tx("Изменить приём", "Termin bearbeiten")}: ${range} ${slot.title ?? ""}` : undefined}
      onClick={editId ? openThis : undefined}
      onKeyDown={
        editId
          ? (event) => {
              if (event.target !== event.currentTarget) return;
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                openThis();
              }
            }
          : undefined
      }
      className={cn(
        "@container absolute z-[2] flex flex-col overflow-hidden rounded-md border px-1 py-0.5 text-[11px] leading-4 shadow-sm",
        roomy && "gap-0.5 py-1",
        isNonMedical
          ? "border-teal-300 bg-teal-50 text-teal-950 dark:border-teal-800 dark:bg-teal-950/40 dark:text-teal-100"
          : "border-slate-300 bg-white text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100",
        editId
          ? isNonMedical
            ? "cursor-pointer hover:border-teal-400 hover:bg-teal-100/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring dark:hover:bg-teal-950/60"
            : "cursor-pointer hover:border-slate-400 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring dark:hover:bg-slate-800"
          : "pointer-events-none",
        isActiveVisit && "ring-2 ring-primary",
        isOpeningVisit && "opacity-60",
      )}
      style={{
        top: topOf(start) + 1,
        height: cardHeight,
        ...laneStyle,
      }}
    >
      <div className="flex min-w-0 shrink-0 items-start gap-1">
        <div className={cn("min-w-0 flex-1", roomy ? "line-clamp-3" : "truncate")}>
          <span className="font-semibold tabular-nums">{range}</span>{" "}
          {detailHref ? (
            <StaffLink
              to={detailHref}
              data-testid="order-visit-planner-existing-link"
              className="pointer-events-auto font-medium hover:underline"
            >
              {cardTitle}
            </StaffLink>
          ) : (
            <span className="font-medium">{cardTitle}</span>
          )}
        </div>
      </div>
      {who && showWho ? (
        <span className="block shrink-0 truncate text-slate-600 dark:text-slate-300">
          {who}
        </span>
      ) : null}
      <div className="flex min-w-0 shrink-0 items-center gap-1">
        <span className={cn("flex min-w-0 items-center gap-1", roomy ? "flex-wrap" : "flex-1 flex-nowrap overflow-hidden")}>
          <span
            data-testid="order-visit-planner-existing-status"
            className={cn(
              CHIP_CLASS,
              !roomy && "block min-w-0 shrink truncate",
              status && slot.same_order
                ? appointmentStatusBadgeClassName(status as AppointmentStatus)
                : "border-slate-200 bg-slate-100 text-slate-700",
            )}
          >
            {statusLabel}
          </span>
          {outsideQuote ? (
            <span
              data-testid="order-visit-planner-existing-outside-quote"
              className={cn(
                CHIP_CLASS,
                !roomy && "hidden @[10rem]:inline-flex",
                "border-amber-200 bg-amber-100 text-amber-900 dark:border-amber-900 dark:bg-amber-950/70 dark:text-amber-200",
              )}
            >
              {tx("Вне сметы", "Außerhalb KV")}
            </span>
          ) : null}
          {hiddenFromPatient ? (
            <span
              data-testid="order-visit-planner-existing-hidden"
              title={tx("Не видно пациенту", "Für Patienten nicht sichtbar")}
              aria-label={tx("Не видно пациенту", "Für Patienten nicht sichtbar")}
              className={cn(
                CHIP_CLASS,
                !roomy && "hidden @[10rem]:inline-flex",
                "border-slate-200 bg-slate-50 text-slate-600 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300",
              )}
            >
              <EyeOff aria-hidden="true" className="size-3 shrink-0" />
              <span className={roomy ? "hidden @[10rem]:inline" : "hidden"}>
                {tx("Не видно пациенту", "Für Patienten nicht sichtbar")}
              </span>
            </span>
          ) : null}
          {isNonMedical ? (
            <span
              className={cn(
                CHIP_CLASS,
                !roomy && "hidden @[10rem]:inline-flex",
                "border-teal-200 bg-teal-100 text-teal-800 dark:border-teal-800 dark:bg-teal-900/60 dark:text-teal-200",
              )}
            >
              {tx("Немед.", "Nicht-med.")}
            </span>
          ) : null}
        </span>
        {!roomy && (addToEstimateButton || confirmButton || cancelButton) ? (
          <span className="flex shrink-0 gap-0.5">
            {addToEstimateButton}
            {cancelButton}
            {confirmButton}
          </span>
        ) : null}
      </div>
      {roomy && (confirmButton || cancelButton || addToEstimateButton) ? (
        <span className="mt-auto flex shrink-0 flex-wrap items-center gap-0.5 pt-0.5">
          {addToEstimateButton}
          {confirmButton}
          {cancelButton}
        </span>
      ) : null}
    </div>
  );
});

export type PlannerDayColumnProps = {
  column: DayColumnModel;
  lang: string;
  slots: readonly number[];
  totalHeight: number;
  existingById: ReadonlyMap<string, PlannerEstimateAppointment & Partial<OrderPipelineAppointment>>;
  hasPopover: boolean;
  ghostStart: number | null;
  ghostEnd: number | null;
  ghostLabel: string | null;
  hoverRows: number;
  activeDraftKey: string | null;
  activeVisitId: string | null;
  openingVisitId: string | null;
  hasSelectedEstimate: boolean;
  saving: boolean;
  appointmentsHref?: string;
  plannedVisitIds?: ReadonlySet<string>;
  confirmingVisitIdSet: ReadonlySet<string> | null;
  isConfirmingAny: boolean;
  editableVisitIds?: ReadonlySet<string>;
  doctorIndex: ReadonlyMap<string, number>;
  conflictByDraftKey: ReadonlyMap<string, ConflictDisplay>;
  onSlotClick: (day: string, minutes: number) => void;
  onDrop: (event: DragEvent<HTMLElement>, date: string, start: number) => void;
  onStartDrag: (draftKey: string) => void;
  onOpenDraft: (key: string, day?: string) => void;
  onOpenVisit: (id: string, day: string) => void;
  onConfirmVisit?: (appointmentId: string) => void;
  onCancelVisit?: (appointmentId: string) => void;
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
  popoverNode: ReactNode;
};

export const PlannerDayColumn = memo(function PlannerDayColumn({
  column,
  lang,
  slots,
  totalHeight,
  existingById,
  hasPopover,
  ghostStart,
  ghostEnd,
  ghostLabel,
  hoverRows,
  activeDraftKey,
  activeVisitId,
  openingVisitId,
  hasSelectedEstimate,
  saving,
  appointmentsHref,
  plannedVisitIds,
  confirmingVisitIdSet,
  isConfirmingAny,
  editableVisitIds,
  doctorIndex,
  conflictByDraftKey,
  onSlotClick,
  onDrop,
  onStartDrag,
  onOpenDraft,
  onOpenVisit,
  onConfirmVisit,
  onCancelVisit,
  onAddToEstimate,
  popoverNode,
}: PlannerDayColumnProps) {
  const { day, dayBusy, dayDrafts, covered, taken, lanes, edgePositions } = column;
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const dayLabel = plannedDayLabel(day, lang);

  return (
    <div
      data-testid="order-visit-planner-day"
      data-date={day}
      className={cn("relative border-l border-border/70", hasPopover && "z-30")}
      style={{ height: totalHeight }}
    >
      <PlannerDaySlotGrid
        day={day}
        dayLabel={dayLabel}
        lang={lang}
        slots={slots}
        covered={covered}
        taken={taken}
        ghostStart={ghostStart}
        ghostEnd={ghostEnd}
        hoverRows={hoverRows}
        hasSelectedEstimate={hasSelectedEstimate}
        saving={saving}
        onSlotClick={onSlotClick}
        onDrop={onDrop}
      />
      {ghostStart !== null && ghostEnd !== null ? (
        <div
          aria-hidden="true"
          data-testid="order-visit-planner-selection"
          className={cn(GHOST_CLASS, "flex border-solid bg-primary/15")}
          style={{
            top: topOf(ghostStart) + 1,
            height: ((ghostEnd - ghostStart) / GRID_STEP_MINUTES) * ROW_PX - 3,
          }}
        >
          <span className="tabular-nums">{ghostLabel}</span>
        </div>
      ) : null}

      {dayBusy.map(({ slot, segment, id }) => {
        const own = slot.scopes.includes("patient");
        const range = busySpanLabel(slot);
        if (segment.edge) {
          const text = own
            ? `${tx("Уже записан", "Schon gebucht")}: ${range} ${slot.title ?? ""}`
            : `${range} ${tx("Занято", "Belegt")}: ${scopesLabel(slot.scopes, lang)}`;
          return (
            <div
              key={id}
              data-testid="order-visit-planner-edge"
              data-edge={segment.edge}
              title={text.trim()}
              className={cn(
                "pointer-events-none absolute overflow-hidden whitespace-nowrap rounded border px-1 text-[10px] font-semibold leading-[14px] tabular-nums",
                own
                  ? "z-[2] border-slate-300 bg-white text-slate-800 shadow-sm dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                  : "z-[1] border-border bg-card bg-[repeating-linear-gradient(135deg,var(--color-muted)_0_6px,transparent_6px_10px)] text-muted-foreground",
              )}
              style={edgeStyleFor(edgePositions, id, segment.edge)}
            >
              <span className={own ? undefined : "rounded-sm bg-card/90 px-0.5"}>
                {edgeMarkerLabel(segment, lang)}
              </span>
            </div>
          );
        }
        if (own) {
          const editId = slot.same_order && slot.id && editableVisitIds?.has(slot.id) ? slot.id : null;
          const existing = slot.same_order && slot.id ? existingById.get(slot.id) : undefined;
          return (
            <PlannerExistingVisitCard
              key={id}
              day={day}
              slot={slot}
              segment={segment}
              laneStyle={laneStyleFor(lanes, id)}
              existing={existing}
              lang={lang}
              appointmentsHref={appointmentsHref}
              plannedVisitIds={plannedVisitIds}
              confirmingVisitIdSet={confirmingVisitIdSet}
              isConfirmingAny={isConfirmingAny}
              editableVisitIds={editableVisitIds}
              isActiveVisit={Boolean(editId && activeVisitId === editId)}
              isOpeningVisit={Boolean(editId && openingVisitId === editId)}
              onOpenVisit={onOpenVisit}
              onConfirmVisit={onConfirmVisit}
              onCancelVisit={onCancelVisit}
              onAddToEstimate={onAddToEstimate}
            />
          );
        }
        const text = `${tx("Занято", "Belegt")}: ${scopesLabel(slot.scopes, lang)}`;
        return (
          <div
            key={id}
            data-testid="order-visit-planner-busy"
            title={`${range} ${text}`}
            className="pointer-events-none absolute inset-x-0.5 z-[1] overflow-hidden rounded border border-border bg-card bg-[repeating-linear-gradient(135deg,var(--color-muted)_0_6px,transparent_6px_10px)] px-1 text-[11px] leading-4 text-muted-foreground"
            style={{ top: topOf(segment.start) + 1, height: ((segment.end - segment.start) / GRID_STEP_MINUTES) * ROW_PX - 2 }}
          >
            <span className="rounded-sm bg-card/90 px-0.5">
              {`${isMultiDayAppointment(slot) ? range : (slot.time_start ?? "")} ${text}`}
            </span>
          </div>
        );
      })}

      {dayDrafts.map(({ draft, span, segment }) => {
        const multiDay = Boolean(span.end_date);
        const doctorTone = DOCTOR_TONES[(doctorIndex.get(doctorKeyOf(draft.doctor)) ?? 0) % DOCTOR_TONES.length];
        const tone = cn(
          doctorTone,
          conflictByDraftKey.has(draft.key) && "ring-2 ring-rose-500",
          activeDraftKey === draft.key && "ring-2 ring-primary",
        );
        const open = () => onOpenDraft(draft.key, multiDay ? day : undefined);
        if (segment.edge) {
          return (
            <button
              key={draft.key}
              type="button"
              data-testid="order-visit-planner-draft-part"
              data-edge={segment.edge}
              title={`${draftSpanLabel(draft)} ${draftDoctorsLabel(draft)}`}
              onClick={open}
              className={cn(
                "absolute z-[5] overflow-hidden whitespace-nowrap rounded border px-1 text-left text-[10px] font-semibold leading-[14px] tabular-nums text-foreground",
                tone,
              )}
              style={edgeStyleFor(edgePositions, draft.key, segment.edge)}
            >
              {edgeMarkerLabel(segment, lang)}
            </button>
          );
        }
        return (
          <button
            key={draft.key}
            type="button"
            draggable={!saving && segment.startsHere}
            data-testid={segment.startsHere ? "order-visit-planner-draft" : "order-visit-planner-draft-part"}
            title={multiDay ? `${draftSpanLabel(draft)} ${draftDoctorsLabel(draft)}` : undefined}
            onDragStart={() => {
              if (!saving && segment.startsHere) onStartDrag(draft.key);
            }}
            onClick={() => {
              if (!saving) open();
            }}
            className={cn(
              "absolute z-[5] flex items-start overflow-clip rounded border px-1 py-0.5 text-left text-[11px] leading-4 text-foreground",
              tone,
            )}
            style={{
              top: topOf(segment.start) + 1,
              height: ((segment.end - segment.start) / GRID_STEP_MINUTES) * ROW_PX - 2,
              ...laneStyleFor(lanes, draft.key),
            }}
          >
            <span className="sticky top-14 min-w-0 break-words">
              <span className="font-semibold tabular-nums">
                {multiDay ? draftSpanLabel(draft) : minutesToTime(draft.start)}
              </span>{" "}
              {draftDoctorsLabel(draft)}
              {draft.title && draft.title !== doctorName(draft.doctor) ? ` · ${draft.title}` : ""}
              {draft.interpreterNeeded ? ` · ${tx("переводчик", "Dolmetscher")}` : ""}
            </span>
          </button>
        );
      })}
      {popoverNode}
    </div>
  );
});
