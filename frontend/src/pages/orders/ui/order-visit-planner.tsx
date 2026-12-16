import { memo, useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from "react";

import { notifyOrderBudgetChanged } from "@/components/order-budget/order-budget";
import { useOrderBudget } from "@/components/order-budget/order-budget-indicator";
import { Banner } from "@/components/ui-shell";
import { useIsMobile } from "@/hooks/use-mobile";
import { apiFetch } from "@/lib/api";
import { addDaysToDateKey, appDateKey } from "@/lib/app-time-zone";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import {
  assignableInterpreterOptions,
  type AppointmentDetail,
  type InterpreterOption,
} from "@/pages/appointments/model/types";

import type { PlanningDoctor } from "../model/order-planned-appointments";
import {
  allDayDraftDurationForEnd,
  allDayPlacement,
  batchFailureText,
  batchPayload,
  browserPlannerStore,
  buildPlannerEstimateItems,
  busyDateWindows,
  clampDraftDuration,
  conflictDetailText,
  currentPlannerDraftKey,
  dedupeBusySlots,
  DEFAULT_VISIT_MINUTES,
  doctorKeyOf,
  draftAllDoctors,
  draftConflictDetails,
  draftConflicts,
  draftDoctorIds,
  draftDurationForEnd,
  draftDurationForEndTime,
  draftForStartChange,
  draftSavePayload,
  draftsFromSaved,
  draftSpan,
  GRID_DAY_COUNT,
  GRID_START_MINUTES,
  GRID_STEP_MINUTES,
  gridDays,
  gridDaySegment,
  isMultiDayDraft,
  minutesToTime,
  newDraft,
  nextDraftNumber,
  readStoredPlannerDrafts,
  SAME_DAY_END_MINUTES,
  savedDraftInterpreterNames,
  scopesLabel,
  splitAllDayBusy,
  VISIT_DURATIONS,
  writeStoredPlannerDrafts,
  type BatchFailure,
  type BusySlot,
  type DraftVisit,
  type PlannerEstimateItem,
  type PlannerWorkType,
  type SavedVisitDraft,
  type SlotPlacement,
} from "../model/order-visit-planner";
import {
  confirmationResetNotice,
  draftFromVisit,
  saveVisitUpdate,
  visitDraftKey,
  visitDraftUnchanged,
  visitUpdatePayload,
} from "../model/order-visit-update";
import { useEndDateRefusal } from "./end-date-refusal";
import { PlannerDayColumn } from "./visit-planner/planner-day-column";
import { PlannerDayHeaders } from "./visit-planner/planner-day-headers";
import { PlannerDraftList } from "./visit-planner/planner-draft-list";
import { PlannerEstimateBar } from "./visit-planner/planner-estimate-bar";
import { PlannerFooter } from "./visit-planner/planner-footer";
import { PlannerHeader } from "./visit-planner/planner-header";
import { PlannerSlotPopover } from "./visit-planner/planner-slot-popover";
import { useSlotRange } from "./visit-planner/use-slot-range";
import { PlannerVisitEditorPopover } from "./visit-planner/planner-visit-editor-popover";
import {
  buildAllDayHeaderBuckets,
  buildDayColumnModels,
  DEFAULT_SCROLL_MINUTES,
  DOCTOR_SWATCHES,
  DRY_RUN_DELAY_MS,
  earliestDraftDate,
  failuresOf,
  GRID_SLOTS,
  INTERPRETER_META_TTL_MS,
  mapFailuresByKey,
  ROW_PX,
  type ConflictDisplay,
  type DayColumnModel,
  type DragPayload,
  type OrderVisitPlannerProps,
  type PlannerPopoverState,
} from "./visit-planner/types";

export type { PlannerWorkType };

const EMPTY_STRING_ARRAY: readonly string[] = [];
const EMPTY_WORK_TYPES: readonly PlannerWorkType[] = [];
const EMPTY_ESTIMATE_SERVICES: NonNullable<OrderVisitPlannerProps["estimateServices"]> = [];
const EMPTY_EXISTING_APPOINTMENTS: NonNullable<OrderVisitPlannerProps["existingAppointments"]> = [];
const EMPTY_BUSY: readonly BusySlot[] = [];
const EMPTY_FAILURES: ReadonlyMap<string, BatchFailure> = new Map();
const TOTAL_GRID_HEIGHT = GRID_SLOTS.length * ROW_PX;

const PlannerTimeAxis = memo(function PlannerTimeAxis() {
  return (
    <div className="sticky left-0 z-10 bg-card" style={{ height: TOTAL_GRID_HEIGHT }}>
      {GRID_SLOTS.map((minutes, index) =>
        minutes % 60 === 0 ? (
          <div
            key={minutes}
            className="absolute right-1 text-[11px] text-muted-foreground tabular-nums"
            style={{ top: index * ROW_PX - 1 }}
          >
            {minutesToTime(minutes)}
          </div>
        ) : null,
      )}
    </div>
  );
});

/** Brings the anchor into the grid's own scroll box; the page around it never moves. */
function scrollGridTo(grid: HTMLElement, element: HTMLElement) {
  const box = grid.getBoundingClientRect();
  const target = element.getBoundingClientRect();
  const head = grid.querySelector<HTMLElement>("[data-planner-head]");
  const top = box.top + (head?.offsetHeight ?? 0);
  const left = box.left + (head?.offsetWidth ?? 0);
  if (!element.closest("[data-planner-day-head]")) {
    if (target.top < top) grid.scrollTop -= top - target.top;
    else if (target.bottom > box.bottom) grid.scrollTop += target.bottom - box.bottom;
  }
  if (target.left < left) grid.scrollLeft -= left - target.left;
  else if (target.right > box.right) grid.scrollLeft += target.right - box.right;
}

function popoverEditedKey(state: PlannerPopoverState): string | null {
  if (!state) return null;
  if (state.kind === "draft") return state.key;
  if (state.kind === "visit") return visitDraftKey(state.id);
  return null;
}

function snapDurationToSameDay(duration: number, maxDuration: number): number {
  if (duration <= maxDuration) return duration;
  for (let i = VISIT_DURATIONS.length - 1; i >= 0; i -= 1) {
    if (VISIT_DURATIONS[i] <= maxDuration) return VISIT_DURATIONS[i];
  }
  return maxDuration;
}

function resolveActivePopoverAnchor(
  popover: PlannerPopoverState,
  activeDraft: DraftVisit | null,
  activeSpan: ReturnType<typeof draftSpan> | null,
  days: readonly string[],
  daysSet: ReadonlySet<string>,
): { date: string; start: number } | null {
  if (!activeDraft || !activeSpan || (popover?.kind !== "draft" && popover?.kind !== "visit")) {
    return null;
  }
  if (popover.day && daysSet.has(popover.day)) {
    const clickedSegment = gridDaySegment(activeSpan, popover.day);
    if (clickedSegment) {
      return {
        date: popover.day,
        start: popover.day === activeDraft.date ? activeDraft.start : clickedSegment.start,
      };
    }
  }
  for (const day of days) {
    const segment = gridDaySegment(activeSpan, day);
    if (segment) {
      return { date: day, start: day === activeDraft.date ? activeDraft.start : segment.start };
    }
  }
  return { date: activeDraft.date, start: activeDraft.start };
}

type PlannerGridSectionProps = {
  gridScrollRef: RefObject<HTMLDivElement | null>;
  days: readonly string[];
  dayColumns: ReadonlyMap<string, DayColumnModel>;
  allDayByDay: ReturnType<typeof buildAllDayHeaderBuckets>;
  lang: string;
  existingById: ReadonlyMap<
    string,
    NonNullable<OrderVisitPlannerProps["existingAppointments"]>[number]
  >;
  popover: PlannerPopoverState;
  popoverDate: string | null;
  popoverInHeader: boolean;
  hasSelectedEstimate: boolean;
  saving: boolean;
  openingVisitId: string | null;
  appointmentsHref?: string;
  plannedVisitIds?: ReadonlySet<string>;
  confirmingVisitIdSet: ReadonlySet<string> | null;
  isConfirmingAny: boolean;
  editableVisitIds?: ReadonlySet<string>;
  doctorIndex: ReadonlyMap<string, number>;
  conflictByDraftKey: ReadonlyMap<string, ConflictDisplay>;
  bindPopoverAnchor: (element: HTMLElement | null) => void;
  onSelectHeaderDraft: (key: string, day: string) => void;
  onSlotClick: (day: string, minutes: number) => void;
  onAllDayClick: (day: string) => void;
  onPointerDown: (event: ReactPointerEvent<HTMLElement>) => void;
  selection: SlotPlacement | null;
  hoverDuration: number;
  onDrop: (event: DragEvent<HTMLElement>, date: string, start: number) => void;
  onStartDrag: (draftKey: string) => void;
  onOpenDraft: (key: string, day?: string) => void;
  onOpenVisit: (id: string, day: string) => void;
  onConfirmVisit?: (appointmentId: string) => void;
  onCancelVisit?: (appointmentId: string) => void;
  onAddToEstimate?: OrderVisitPlannerProps["onAddToEstimate"];
  renderDayPopover: (day: string, dayIndex: number) => ReactNode;
};

function PlannerGridSection({
  gridScrollRef,
  days,
  dayColumns,
  allDayByDay,
  lang,
  existingById,
  popover,
  popoverDate,
  popoverInHeader,
  hasSelectedEstimate,
  saving,
  openingVisitId,
  appointmentsHref,
  plannedVisitIds,
  confirmingVisitIdSet,
  isConfirmingAny,
  editableVisitIds,
  doctorIndex,
  conflictByDraftKey,
  bindPopoverAnchor,
  onSelectHeaderDraft,
  onSlotClick,
  onAllDayClick,
  onPointerDown,
  selection,
  hoverDuration,
  onDrop,
  onStartDrag,
  onOpenDraft,
  onOpenVisit,
  onConfirmVisit,
  onCancelVisit,
  onAddToEstimate,
  renderDayPopover,
}: PlannerGridSectionProps) {
  const headerActiveDraftKey = popover?.kind === "draft" ? popover.key : null;
  const headerActiveVisitId = popover?.kind === "visit" ? popover.id : null;
  const popoverHeaderDay = popoverInHeader ? popoverDate : null;
  const selectionSpan = selection
    ? draftSpan({ ...selection, duration: selection.duration ?? clampDraftDuration(selection.start, hoverDuration) })
    : null;
  const selectionLabel = selectionSpan
    ? selectionSpan.end_date
      ? `${selectionSpan.time_start} – ${selectionSpan.end_date.slice(8, 10)}.${selectionSpan.end_date.slice(5, 7)}., ${selectionSpan.time_end}`
      : `${selectionSpan.time_start}–${selectionSpan.time_end}`
    : null;

  return (
    <div
      ref={gridScrollRef}
      onPointerDown={onPointerDown}
      className="max-h-[36rem] select-none overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border/70"
    >
      <div
        className="grid min-w-[40rem]"
        style={{ gridTemplateColumns: `3rem repeat(${days.length}, minmax(7rem, 1fr))` }}
      >
        <PlannerDayHeaders
          days={days}
          lang={lang}
          allDayByDay={allDayByDay}
          activeDraftKey={headerActiveDraftKey}
          activeVisitId={headerActiveVisitId}
          popoverHeaderDay={popoverHeaderDay}
          saving={saving}
          openingVisitId={openingVisitId}
          appointmentsHref={appointmentsHref}
          editableVisitIds={editableVisitIds}
          bindPopoverAnchor={bindPopoverAnchor}
          conflictByDraftKey={conflictByDraftKey}
          onSelectDraft={onSelectHeaderDraft}
          onOpenVisit={onOpenVisit}
          selectedFrom={selection?.allDay ? selection.date : null}
          selectedTo={selection?.allDay ? selectionSpan?.end_date ?? selection.date : null}
          onAllDayClick={onAllDayClick}
        />
        <PlannerTimeAxis />
        {days.map((day, dayIndex) => {
          const column = dayColumns.get(day)!;
          const hasPopover = popoverDate === day;
          const ghost = selectionSpan && !selection?.allDay ? gridDaySegment(selectionSpan, day) : null;
          const activeDraftKey =
            popover?.kind === "draft" && column.draftKeys.has(popover.key) ? popover.key : null;
          const activeVisitId =
            popover?.kind === "visit" && column.visitIds.has(popover.id) ? popover.id : null;
          const openingVisitOnDay =
            openingVisitId && column.visitIds.has(openingVisitId) ? openingVisitId : null;
          return (
            <PlannerDayColumn
              key={day}
              column={column}
              lang={lang}
              slots={GRID_SLOTS}
              totalHeight={TOTAL_GRID_HEIGHT}
              existingById={existingById}
              hasPopover={hasPopover}
              ghostStart={ghost?.start ?? null}
              ghostEnd={ghost?.end ?? null}
              ghostLabel={ghost ? selectionLabel : null}
              hoverRows={Math.ceil(hoverDuration / GRID_STEP_MINUTES)}
              activeDraftKey={activeDraftKey}
              activeVisitId={activeVisitId}
              openingVisitId={openingVisitOnDay}
              hasSelectedEstimate={hasSelectedEstimate}
              saving={saving}
              appointmentsHref={appointmentsHref}
              plannedVisitIds={plannedVisitIds}
              confirmingVisitIdSet={confirmingVisitIdSet}
              isConfirmingAny={isConfirmingAny}
              editableVisitIds={editableVisitIds}
              doctorIndex={doctorIndex}
              conflictByDraftKey={conflictByDraftKey}
              onSlotClick={onSlotClick}
              onDrop={onDrop}
              onStartDrag={onStartDrag}
              onOpenDraft={onOpenDraft}
              onOpenVisit={onOpenVisit}
              onConfirmVisit={onConfirmVisit}
              onCancelVisit={onCancelVisit}
              onAddToEstimate={onAddToEstimate}
              popoverNode={hasPopover ? renderDayPopover(day, dayIndex) : null}
            />
          );
        })}
      </div>
    </div>
  );
}

export function OrderVisitPlanner({
  orderId,
  lang,
  doctors,
  onAddDoctor,
  firstDay,
  onCreated,
  mode = "create",
  preferredSpecialtyCodes = EMPTY_STRING_ARRAY,
  onPendingChange,
  workTypes = EMPTY_WORK_TYPES,
  estimateServices = EMPTY_ESTIMATE_SERVICES,
  existingAppointments = EMPTY_EXISTING_APPOINTMENTS,
  appointmentsHref,
  onAddToEstimate,
  plannedVisitIds,
  confirmingVisitIds,
  onConfirmVisit,
  onCancelVisit,
  editableVisitIds,
  onEditNonMedical,
  onVisitUpdated,
  onDraftDirtyChange,
  onAddNonMedical,
  orderPeriod = null,
  reloadNonce = 0,
}: OrderVisitPlannerProps) {
  const existingById = useMemo(
    () => new Map(existingAppointments.map((item) => [item.id, item])),
    [existingAppointments],
  );
  const draftMode = mode === "draft";
  const de = lang === "de";
  const storageKey = draftMode ? null : currentPlannerDraftKey(orderId);
  const [restoredDrafts] = useState<DraftVisit[]>(() =>
    storageKey ? readStoredPlannerDrafts(browserPlannerStore(), storageKey) : [],
  );
  const [defaultStartDay] = useState(() => firstDay ?? appDateKey());
  const [manualStartDay, setManualStartDay] = useState<string | null>(
    () => earliestDraftDate(restoredDrafts) ?? null,
  );
  const hasOrderVisits = useMemo(
    () => existingAppointments.some((appointment) => appointment.status !== "cancelled"),
    [existingAppointments],
  );
  const startDay = manualStartDay ?? (!hasOrderVisits && firstDay ? firstDay : defaultStartDay);
  const startDayRef = useRef(startDay);

  const [drafts, setDrafts] = useState<DraftVisit[]>(restoredDrafts);
  const draftsRef = useRef(drafts);
  const [selectedEstimateKey, setSelectedEstimateKey] = useState<string | null>(null);
  const budget = useOrderBudget(draftMode ? null : orderId);
  const [popover, setPopoverRaw] = useState<PlannerPopoverState>(null);
  const popoverRef = useRef<PlannerPopoverState>(null);
  const [editingVisit, setEditingVisit] = useState<{ detail: AppointmentDetail; draft: DraftVisit } | null>(null);
  const editingVisitRef = useRef(editingVisit);
  const [openingVisitId, setOpeningVisitId] = useState<string | null>(null);
  const openingVisitIdRef = useRef<string | null>(null);
  const [visitSaving, setVisitSaving] = useState(false);
  const visitSavingRef = useRef(false);
  const [visitError, setVisitError] = useState<string | null>(null);
  const { buildScheduleNotice, formatScheduleConflictError } = useScheduleWarnings();

  const estimateItems = useMemo(
    () =>
      buildPlannerEstimateItems({
        workTypes,
        estimateServices,
        appointments: existingAppointments,
        drafts,
        lang,
      }),
    [workTypes, estimateServices, existingAppointments, drafts, lang],
  );
  const selectedEstimateItem: PlannerEstimateItem | null = useMemo(
    () =>
      selectedEstimateKey
        ? estimateItems.find((item) => item.key === selectedEstimateKey) ?? null
        : null,
    [estimateItems, selectedEstimateKey],
  );
  const selectedEstimateItemRef = useRef(selectedEstimateItem);
  const pendingEstimateCount = useMemo(() => {
    let count = 0;
    for (const item of estimateItems) {
      if (item.state === "pending") count += 1;
    }
    return count;
  }, [estimateItems]);

  const popoverElement = useRef<HTMLDivElement | null>(null);
  const bindPopover = useCallback((element: HTMLDivElement | null) => {
    popoverElement.current = element;
  }, []);
  const isMobile = useIsMobile();
  const gridScrollRef = useRef<HTMLDivElement | null>(null);
  const [popoverAnchor, setPopoverAnchor] = useState<HTMLElement | null>(null);
  const bindPopoverAnchor = useCallback((element: HTMLElement | null) => {
    setPopoverAnchor(element);
    const grid = gridScrollRef.current;
    if (element && grid) scrollGridTo(grid, element);
  }, []);
  const keepPopoverOpen = useCallback(() => {}, []);
  useEffect(() => {
    const el = gridScrollRef.current;
    if (!el) return;
    el.scrollTop = ((DEFAULT_SCROLL_MINUTES - GRID_START_MINUTES) / GRID_STEP_MINUTES) * ROW_PX;
  }, []);

  const [busy, setBusy] = useState<BusySlot[]>([]);
  const [busyNonce, setBusyNonce] = useState(0);
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const [draftInterpreterNames, setDraftInterpreterNames] = useState<Record<string, string>>({});
  const [dryRunResult, setDryRunResult] = useState<{
    signature: string;
    failures: Map<string, BatchFailure>;
    error: string | null;
  } | null>(null);
  const [saving, setSaving] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [savedDraft, setSavedDraft] = useState(() => JSON.stringify(draftSavePayload([])));
  const savedDraftRef = useRef(savedDraft);
  const nextKey = useRef<number | null>(null);
  const savingRef = useRef(false);
  const userEditedRef = useRef(false);
  const serverDraftLoadedRef = useRef(false);
  const onAddDoctorRef = useRef(onAddDoctor);
  const onPendingChangeRef = useRef(onPendingChange);
  const onDraftDirtyChangeRef = useRef(onDraftDirtyChange);
  const onEditNonMedicalRef = useRef(onEditNonMedical);
  const existingByIdRef = useRef(existingById);
  const knownDoctorKeys = useRef(new Set<string>());
  const draftModeRef = useRef(draftMode);
  const storageKeyRef = useRef(storageKey);

  const endDateRefusal = useEndDateRefusal(lang);
  const resetEndDateRefusal = endDateRefusal.reset;
  const [endTimeError, setEndTimeError] = useState<string | null>(null);

  const days = useMemo(() => gridDays(startDay), [startDay]);
  const daysRef = useRef(days);
  const daysSet = useMemo(() => new Set(days), [days]);

  useLayoutEffect(() => {
    startDayRef.current = startDay;
    draftsRef.current = drafts;
    popoverRef.current = popover;
    editingVisitRef.current = editingVisit;
    openingVisitIdRef.current = openingVisitId;
    visitSavingRef.current = visitSaving;
    selectedEstimateItemRef.current = selectedEstimateItem;
    savedDraftRef.current = savedDraft;
    onAddDoctorRef.current = onAddDoctor;
    onPendingChangeRef.current = onPendingChange;
    onDraftDirtyChangeRef.current = onDraftDirtyChange;
    onEditNonMedicalRef.current = onEditNonMedical;
    existingByIdRef.current = existingById;
    knownDoctorKeys.current = new Set(doctors.map(doctorKeyOf));
    draftModeRef.current = draftMode;
    storageKeyRef.current = storageKey;
    daysRef.current = days;
  }, [
    startDay,
    drafts,
    popover,
    editingVisit,
    openingVisitId,
    visitSaving,
    selectedEstimateItem,
    savedDraft,
    onAddDoctor,
    onPendingChange,
    onDraftDirtyChange,
    onEditNonMedical,
    existingById,
    doctors,
    draftMode,
    storageKey,
    days,
  ]);

  const setPopover = useCallback(
    (next: PlannerPopoverState) => {
      const prevEdited = popoverEditedKey(popoverRef.current);
      const nextEdited = popoverEditedKey(next);
      if (prevEdited !== nextEdited) {
        resetEndDateRefusal();
        setEndTimeError(null);
      }
      if (next?.kind !== "visit") {
        setEditingVisit(null);
        setVisitError(null);
      }
      popoverRef.current = next;
      setPopoverRaw(next);
    },
    [resetEndDateRefusal],
  );

  const commitDrafts = useCallback(
    (
      updater: DraftVisit[] | ((current: DraftVisit[]) => DraftVisit[]),
      options?: { savedSnapshot?: string },
    ) => {
      const next = typeof updater === "function" ? updater(draftsRef.current) : updater;
      draftsRef.current = next;
      setDrafts(next);
      if (options?.savedSnapshot !== undefined) {
        savedDraftRef.current = options.savedSnapshot;
        setSavedDraft(options.savedSnapshot);
      }
      if (storageKeyRef.current) {
        writeStoredPlannerDrafts(browserPlannerStore(), storageKeyRef.current, next);
        onPendingChangeRef.current?.(next.length);
      }
      if (draftModeRef.current) {
        const isDirty = JSON.stringify(draftSavePayload(next)) !== savedDraftRef.current;
        onDraftDirtyChangeRef.current?.(isDirty);
      }
    },
    [],
  );

  const addMissingDoctors = useCallback((restored: readonly DraftVisit[]) => {
    const added = new Set<string>();
    for (const draft of restored) {
      for (const doctor of draftAllDoctors(draft)) {
        const key = doctorKeyOf(doctor);
        if (!knownDoctorKeys.current.has(key) && !added.has(key)) {
          added.add(key);
          onAddDoctorRef.current(doctor);
        }
      }
    }
  }, []);

  useEffect(() => {
    if (restoredDrafts.length > 0) {
      addMissingDoctors(restoredDrafts);
    }
  }, [restoredDrafts, addMissingDoctors]);

  useEffect(() => {
    const controller = new AbortController();
    apiFetch<{ items: SavedVisitDraft[] }>(`/orders/${orderId}/visit-drafts`, {
      signal: controller.signal,
    })
      .then((result) => {
        if (controller.signal.aborted || !Array.isArray(result?.items) || result.items.length === 0) return;
        serverDraftLoadedRef.current = true;
        setDraftInterpreterNames(savedDraftInterpreterNames(result.items));
        if (restoredDrafts.length > 0 || userEditedRef.current) return;
        const restored = draftsFromSaved(result.items);
        const savedSnapshot = JSON.stringify(draftSavePayload(restored));
        commitDrafts(restored, { savedSnapshot });
        addMissingDoctors(restored);
        const earliest = earliestDraftDate(restored);
        if (earliest) setManualStartDay(earliest);
      })
      .catch(() => {});
    return () => {
      controller.abort();
    };
  }, [orderId, restoredDrafts, addMissingDoctors, commitDrafts]);

  const dragRef = useRef<DragPayload | null>(null);

  const doctorIndex = useMemo(
    () => new Map(doctors.map((doctor, index) => [doctorKeyOf(doctor), index])),
    [doctors],
  );
  const doctorIds = useMemo(() => {
    const ids = new Set<string>();
    for (const doctor of doctors) {
      if (doctor.doctorId) ids.add(doctor.doctorId);
    }
    for (const draft of drafts) {
      for (const id of draftDoctorIds(draft)) ids.add(id);
    }
    if (editingVisit) {
      for (const id of draftDoctorIds(editingVisit.draft)) ids.add(id);
    }
    return [...ids].sort().join(",");
  }, [doctors, drafts, editingVisit]);
  const interpreterIds = useMemo(
    () => [...new Set(drafts.map((draft) => draft.interpreterId).filter(Boolean))].sort().join(","),
    [drafts],
  );
  const busyWindowsKey = useMemo(
    () =>
      busyDateWindows(days, drafts)
        .map((window) => `${window.from}..${window.to}`)
        .join(","),
    [days, drafts],
  );

  useEffect(() => {
    const controller = new AbortController();
    apiFetch<InterpreterOption[]>("/appointments/meta/interpreters", {
      cacheTtlMs: INTERPRETER_META_TTL_MS,
      signal: controller.signal,
    })
      .then((rows) => {
        if (!controller.signal.aborted) setInterpreters(rows);
      })
      .catch(() => {});
    return () => {
      controller.abort();
    };
  }, []);

  useEffect(() => {
    if (!busyWindowsKey) return;
    let cancelled = false;
    const controller = new AbortController();
    const windows = busyWindowsKey
      .split(",")
      .filter(Boolean)
      .map((entry) => {
        const [from, to] = entry.split("..");
        return { from, to };
      });
    Promise.all(
      windows.map(({ from, to }) => {
        const params = new URLSearchParams({
          from,
          to,
          doctor_ids: doctorIds,
          interpreter_ids: interpreterIds,
        });
        return apiFetch<{ items: BusySlot[] }>(
          `/orders/${orderId}/appointments/busy?${params.toString()}`,
          { signal: controller.signal },
        ).then((result) => (Array.isArray(result?.items) ? result.items : []));
      }),
    )
      .then((batches) => {
        if (cancelled) return;
        setBusy(dedupeBusySlots(batches.flat()));
      })
      .catch((reason: unknown) => {
        if (cancelled) return;
        setActionError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [orderId, busyWindowsKey, doctorIds, interpreterIds, busyNonce, reloadNonce]);

  const dryRunBody = useMemo(
    () => (draftMode || drafts.length === 0 ? null : JSON.stringify(batchPayload(drafts, true))),
    [draftMode, drafts],
  );
  const dryRunSignature = dryRunBody ? `${orderId}:${busyNonce}:${reloadNonce}:${dryRunBody}` : null;

  useEffect(() => {
    if (!dryRunSignature || !dryRunBody) return;
    const controller = new AbortController();
    const snapshotKeys = draftsRef.current.map((draft) => draft.key);
    const timer = window.setTimeout(() => {
      apiFetch<{ ok: boolean; failures: BatchFailure[] }>(
        `/orders/${orderId}/appointments/batch`,
        { method: "POST", body: dryRunBody, signal: controller.signal },
      )
        .then((result) => {
          if (!controller.signal.aborted) {
            setDryRunResult({
              signature: dryRunSignature,
              failures: mapFailuresByKey(
                Array.isArray(result?.failures) ? result.failures : [],
                snapshotKeys,
              ),
              error: null,
            });
          }
        })
        .catch((reason: unknown) => {
          if (controller.signal.aborted) return;
          const failures = failuresOf(reason);
          setDryRunResult({
            signature: dryRunSignature,
            failures: failures ? mapFailuresByKey(failures, snapshotKeys) : new Map(),
            error: failures ? null : reason instanceof Error ? reason.message : String(reason),
          });
        });
    }, DRY_RUN_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [dryRunBody, dryRunSignature, orderId]);

  const currentDryRun =
    dryRunSignature && dryRunResult?.signature === dryRunSignature ? dryRunResult : null;
  const checking = Boolean(dryRunSignature) && currentDryRun === null;
  const serverFailures: ReadonlyMap<string, BatchFailure> = currentDryRun?.failures ?? EMPTY_FAILURES;
  const error = actionError ?? currentDryRun?.error ?? null;

  const effectiveBusy = busyWindowsKey ? busy : EMPTY_BUSY;
  const { timedBusy, allDayBusy } = useMemo(() => splitAllDayBusy(effectiveBusy), [effectiveBusy]);
  const localConflicts = useMemo(() => draftConflicts(drafts, timedBusy), [drafts, timedBusy]);
  const conflictDetails = useMemo(() => draftConflictDetails(drafts, timedBusy), [drafts, timedBusy]);

  const conflictByDraftKey = useMemo(() => {
    const map = new Map<string, ConflictDisplay>();
    const overlapPrefix = de ? "Überschneidung" : "накладка";
    for (const draft of drafts) {
      const details = conflictDetails.get(draft.key);
      if (details?.length) {
        map.set(draft.key, {
          text: details.map((detail) => conflictDetailText(detail, lang)).join("; "),
        });
        continue;
      }
      const local = localConflicts.get(draft.key);
      if (local) {
        map.set(draft.key, { text: `${overlapPrefix}: ${scopesLabel(local, lang)}` });
        continue;
      }
      const failure = serverFailures.get(draft.key);
      if (failure) {
        map.set(draft.key, { text: batchFailureText(failure, lang), title: failure.message });
      }
    }
    return map;
  }, [conflictDetails, de, drafts, lang, localConflicts, serverFailures]);

  const conflictCount = conflictByDraftKey.size;
  const missingTitle = useMemo(() => drafts.some((draft) => !draft.title.trim()), [drafts]);
  const draftDirty = useMemo(
    () => (draftMode ? JSON.stringify(draftSavePayload(drafts)) !== savedDraft : false),
    [draftMode, drafts, savedDraft],
  );
  const blocked =
    drafts.length === 0 ||
    localConflicts.size > 0 ||
    serverFailures.size > 0 ||
    missingTitle ||
    checking ||
    saving;

  const { sortedDrafts, timedDrafts, allDayDrafts, draftByKey } = useMemo(() => {
    const timed: DraftVisit[] = [];
    const allDay: DraftVisit[] = [];
    const byKey = new Map<string, DraftVisit>();
    for (const draft of drafts) {
      byKey.set(draft.key, draft);
      if (draft.allDay) allDay.push(draft);
      else timed.push(draft);
    }
    const sorted = [...drafts].sort((a, b) =>
      `${a.date} ${minutesToTime(a.start)}`.localeCompare(`${b.date} ${minutesToTime(b.start)}`),
    );
    return { sortedDrafts: sorted, timedDrafts: timed, allDayDrafts: allDay, draftByKey: byKey };
  }, [drafts]);

  const dayColumns = useMemo(
    () => buildDayColumnModels(days, timedBusy, timedDrafts),
    [days, timedBusy, timedDrafts],
  );
  const allDayByDay = useMemo(
    () => buildAllDayHeaderBuckets(days, allDayBusy, allDayDrafts),
    [days, allDayBusy, allDayDrafts],
  );
  const confirmingVisitIdSet = useMemo(
    () => (confirmingVisitIds ? new Set(confirmingVisitIds) : null),
    [confirmingVisitIds],
  );
  const isConfirmingAny = Boolean(confirmingVisitIds);

  const clearServerVisitDraftsIfLoaded = useCallback(() => {
    if (draftModeRef.current || !serverDraftLoadedRef.current) return;
    serverDraftLoadedRef.current = false;
    void apiFetch(`/orders/${orderId}/visit-drafts`, {
      method: "POST",
      body: JSON.stringify({ items: [] }),
    }).catch(() => {});
  }, [orderId]);

  const saveDraft = useCallback(() => {
    if (!draftDirty || missingTitle || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    setActionError(null);
    const currentDrafts = draftsRef.current;
    const payload = draftSavePayload(currentDrafts);
    const snapshot = JSON.stringify(payload);
    apiFetch(`/orders/${orderId}/visit-drafts`, { method: "POST", body: snapshot })
      .then(() => {
        savedDraftRef.current = snapshot;
        setSavedDraft(snapshot);
        onDraftDirtyChangeRef.current?.(false);
        setNotice(
          de
            ? `Entwurf gespeichert: ${currentDrafts.length}. Die Termine werden daraus angelegt, sobald der Auftrag einen Patienten hat.`
            : `Черновик сохранён: ${currentDrafts.length}. Приёмы создадутся из него, когда у заказа появится пациент.`,
        );
      })
      .catch((reason: unknown) =>
        setActionError(reason instanceof Error ? reason.message : String(reason)),
      )
      .finally(() => {
        savingRef.current = false;
        setSaving(false);
      });
  }, [de, draftDirty, missingTitle, orderId]);

  const placeDraft = useCallback(
    (
      doctor: PlanningDoctor | null,
      date: string,
      start: number,
      estimateItem?: PlannerEstimateItem | null,
      placed?: SlotPlacement,
    ) => {
      if (!doctor || savingRef.current) return;
      const resolvedEstimateItem =
        estimateItem === undefined ? selectedEstimateItemRef.current : estimateItem;
      userEditedRef.current = true;
      setManualStartDay((current) => current ?? startDayRef.current);
      const doctorKey = doctorKeyOf(doctor);
      if (!knownDoctorKeys.current.has(doctorKey)) {
        onAddDoctorRef.current(doctor);
      }
      if (nextKey.current === null) {
        nextKey.current = nextDraftNumber(restoredDrafts);
      }
      const key = `draft-${nextKey.current++}`;
      commitDrafts((current) => [...current, newDraft(key, doctor, date, start, resolvedEstimateItem, placed)]);
      setActionError(null);
      setPopover({ kind: "draft", key });
      setSelectedEstimateKey(null);
      setNotice(null);
    },
    [commitDrafts, restoredDrafts, setPopover],
  );

  const moveDraft = useCallback(
    (key: string, date: string, start: number) => {
      if (savingRef.current) return;
      userEditedRef.current = true;
      const maxDuration = Math.max(1, SAME_DAY_END_MINUTES - start);
      commitDrafts((current) =>
        current.map((draft) =>
          draft.key === key
            ? {
                ...draft,
                date,
                start,
                duration: isMultiDayDraft(draft)
                  ? draft.duration
                  : snapDurationToSameDay(draft.duration, maxDuration),
              }
            : draft,
        ),
      );
      setActionError(null);
      setPopover(null);
    },
    [commitDrafts, setPopover],
  );

  const updateDraft = useCallback(
    (key: string, patch: Partial<DraftVisit>) => {
      if (key === editingVisitRef.current?.draft.key) {
        if (visitSavingRef.current) return;
        setVisitError(null);
        setEditingVisit((current) =>
          current && current.draft.key === key
            ? { ...current, draft: { ...current.draft, ...patch } }
            : current,
        );
        return;
      }
      if (savingRef.current) return;
      userEditedRef.current = true;
      setActionError(null);
      commitDrafts((current) =>
        current.map((draft) => (draft.key === key ? { ...draft, ...patch } : draft)),
      );
    },
    [commitDrafts],
  );

  const addAdditionalDoctor = useCallback(
    (draft: DraftVisit, extra: PlanningDoctor) => {
      if (!extra.providerId || !extra.doctorId) return;
      if (draftDoctorIds(draft).includes(extra.doctorId)) return;
      const doctorKey = doctorKeyOf(extra);
      if (!knownDoctorKeys.current.has(doctorKey)) {
        onAddDoctorRef.current(extra);
      }
      const next = [...(draft.additionalDoctors ?? []), extra];
      updateDraft(draft.key, { additionalDoctors: next });
    },
    [updateDraft],
  );

  const removeAdditionalDoctor = useCallback(
    (draft: DraftVisit, doctorId: string) => {
      const next = (draft.additionalDoctors ?? []).filter((item) => item.doctorId !== doctorId);
      updateDraft(draft.key, { additionalDoctors: next.length > 0 ? next : undefined });
    },
    [updateDraft],
  );

  const removeDraft = useCallback(
    (key: string) => {
      if (savingRef.current) return;
      userEditedRef.current = true;
      const willBeEmpty = draftsRef.current.every((draft) => draft.key === key);
      commitDrafts((current) => current.filter((draft) => draft.key !== key));
      if (willBeEmpty) clearServerVisitDraftsIfLoaded();
      setActionError(null);
      setPopover(null);
    },
    [clearServerVisitDraftsIfLoaded, commitDrafts, setPopover],
  );

  const changeDraftStart = useCallback(
    (draft: DraftVisit, nextDate: string, nextStartTime: string) => {
      const patch = draftForStartChange(draft, nextDate, nextStartTime);
      if (!patch) return;
      resetEndDateRefusal();
      setEndTimeError(null);
      updateDraft(draft.key, patch);
      if (!daysRef.current.includes(patch.date)) {
        setManualStartDay(patch.date);
        const currentPopover = popoverRef.current;
        setPopover(
          currentPopover?.kind === "visit" && draft.key === editingVisitRef.current?.draft.key
            ? { kind: "visit", id: currentPopover.id }
            : { kind: "draft", key: draft.key },
        );
      }
    },
    [resetEndDateRefusal, setPopover, updateDraft],
  );

  const changeDraftEnd = useCallback(
    (draft: DraftVisit, endDate: string, timeEnd: string) => {
      const next = draft.allDay
        ? allDayDraftDurationForEnd(draft, endDate)
        : draftDurationForEnd(draft, endDate, timeEnd);
      if (next.problem === null) {
        setEndTimeError(null);
        updateDraft(draft.key, { duration: next.duration });
      }
    },
    [updateDraft],
  );

  const changeDraftEndTime = useCallback(
    (draft: DraftVisit, timeEnd: string) => {
      const next = draftDurationForEndTime(draft, timeEnd);
      if (!next) return;
      if (next.problem !== null) {
        setEndTimeError(
          de
            ? "Die Endzeit muss nach der Startzeit liegen"
            : "Время завершения должно быть позже начала",
        );
        return;
      }
      setEndTimeError(null);
      updateDraft(draft.key, { duration: next.duration });
    },
    [de, updateDraft],
  );

  const openVisit = useCallback(
    (id: string, day: string) => {
      if (savingRef.current || openingVisitIdRef.current || visitSavingRef.current) return;
      if (existingByIdRef.current.get(id)?.appointment_type === "non_medical" && onEditNonMedicalRef.current) {
        setPopover(null);
        onEditNonMedicalRef.current(id);
        return;
      }
      setManualStartDay((current) => current ?? startDayRef.current);
      openingVisitIdRef.current = id;
      setOpeningVisitId(id);
      setActionError(null);
      apiFetch<AppointmentDetail>(`/appointments/${encodeURIComponent(id)}`, { forceFresh: true })
        .then((detail) => {
          if (detail.type === "non_medical") {
            setPopover(null);
            onEditNonMedicalRef.current?.(id);
            return;
          }
          setEditingVisit({ detail, draft: draftFromVisit(detail) });
          setVisitError(null);
          setPopover({ kind: "visit", id, day });
        })
        .catch((reason: unknown) =>
          setActionError(reason instanceof Error ? reason.message : String(reason)),
        )
        .finally(() => {
          openingVisitIdRef.current = null;
          setOpeningVisitId(null);
        });
    },
    [setPopover],
  );

  const saveVisit = useCallback(() => {
    const currentEditing = editingVisitRef.current;
    if (!currentEditing || visitSavingRef.current) return;
    if (endDateRefusal.refused) {
      endDateRefusal.show();
      return;
    }
    if (endTimeError) return;
    const { detail, draft } = currentEditing;
    if (visitDraftUnchanged(detail, draft)) {
      setPopover(null);
      return;
    }
    if (!draft.title.trim()) {
      setVisitError(de ? "Bezeichnung des Termins angeben" : "Укажите название приёма");
      return;
    }
    visitSavingRef.current = true;
    setVisitSaving(true);
    setVisitError(null);
    saveVisitUpdate(detail, visitUpdatePayload(detail, draft))
      .then(({ conflicts, confirmationReset }) => {
        setPopover(null);
        const text = [
          confirmationReset ? confirmationResetNotice(lang) : "",
          buildScheduleNotice(conflicts, []),
        ]
          .filter(Boolean)
          .join(" ");
        if (onVisitUpdated) {
          onVisitUpdated(text);
        } else {
          setNotice(text || null);
        }
        setBusyNonce((value) => value + 1);
        notifyOrderBudgetChanged(orderId);
      })
      .catch((reason: unknown) =>
        setVisitError(
          formatScheduleConflictError(
            reason,
            de ? "Termin konnte nicht gespeichert werden" : "Не удалось сохранить приём",
          ),
        ),
      )
      .finally(() => {
        visitSavingRef.current = false;
        setVisitSaving(false);
      });
  }, [
    buildScheduleNotice,
    de,
    endDateRefusal,
    endTimeError,
    formatScheduleConflictError,
    lang,
    onVisitUpdated,
    orderId,
    setPopover,
  ]);

  const popoverOpen = popover !== null;
  const handleEscapeKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    if (popoverElement.current?.querySelector('[aria-expanded="true"]')) return;
    if (document.querySelector(".gmed-picker-paper")) return;
    setPopover(null);
  });
  useEffect(() => {
    if (!popoverOpen) return;
    const onKey = (event: KeyboardEvent) => handleEscapeKey(event);
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [popoverOpen]);

  const onDrop = useCallback(
    (event: DragEvent<HTMLElement>, date: string, start: number) => {
      event.preventDefault();
      const payload = dragRef.current;
      dragRef.current = null;
      if (!payload || savingRef.current) return;
      moveDraft(payload.key, date, start);
    },
    [moveDraft],
  );
  const onStartDrag = useCallback((key: string) => {
    dragRef.current = { kind: "draft", key };
  }, []);
  const handleSlotClick = useCallback(
    (date: string, start: number) => setPopover({ kind: "slot", date, start }),
    [setPopover],
  );
  const handleAllDayClick = useCallback(
    (day: string) => setPopover({ kind: "slot", ...allDayPlacement(day, day) }),
    [setPopover],
  );
  const handlePlaceInSlot = useCallback(
    (doctor: PlanningDoctor, slot: SlotPlacement) =>
      placeDraft(doctor, slot.date, slot.start, undefined, slot),
    [placeDraft],
  );
  const handleRangePicked = useCallback(
    (range: SlotPlacement) => setPopover({ kind: "slot", ...range }),
    [setPopover],
  );
  const { range: draggedRange, onPointerDown } = useSlotRange({
    gridRef: gridScrollRef,
    disabled: saving,
    onPick: handleRangePicked,
  });
  const handleOpenDraft = useCallback(
    (key: string, clickedDay?: string) =>
      setPopover(clickedDay ? { kind: "draft", key, day: clickedDay } : { kind: "draft", key }),
    [setPopover],
  );
  const handleSelectHeaderDraft = useCallback(
    (key: string, day: string) => setPopover({ kind: "draft", key, day }),
    [setPopover],
  );
  const handleSelectPlanDraft = useCallback(
    (draft: DraftVisit) => {
      if (!daysRef.current.includes(draft.date)) setManualStartDay(draft.date);
      setPopover({ kind: "draft", key: draft.key });
    },
    [setPopover],
  );
  const handlePrevWeek = useCallback(() => {
    setManualStartDay((day) => addDaysToDateKey(day ?? startDayRef.current, -GRID_DAY_COUNT));
  }, []);
  const handleNextWeek = useCallback(() => {
    setManualStartDay((day) => addDaysToDateKey(day ?? startDayRef.current, GRID_DAY_COUNT));
  }, []);
  const handleClearDrafts = useCallback(() => {
    userEditedRef.current = true;
    clearServerVisitDraftsIfLoaded();
    commitDrafts([]);
    setActionError(null);
    setPopover(null);
  }, [clearServerVisitDraftsIfLoaded, commitDrafts, setPopover]);

  const createAll = useCallback(() => {
    if (blocked || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    setActionError(null);
    const currentDrafts = draftsRef.current;
    const count = currentDrafts.length;
    const submittedKeys = currentDrafts.map((draft) => draft.key);
    apiFetch<{ created: Array<{ index: number; id: string }> }>(
      `/orders/${orderId}/appointments/batch`,
      { method: "POST", body: JSON.stringify(batchPayload(currentDrafts, false)) },
    )
      .then(() => {
        serverDraftLoadedRef.current = false;
        commitDrafts([]);
        setPopover(null);
        setDryRunResult(null);
        setNotice(
          de
            ? `Termine angelegt: ${count}. Der Patient sieht sie nach «Plan dem Patienten zeigen».`
            : `Создано приёмов: ${count}. Пациент увидит их после «Показать план пациенту».`,
        );
        setBusyNonce((value) => value + 1);
        onCreated(count);
        notifyOrderBudgetChanged(orderId);
      })
      .catch((reason: unknown) => {
        const failures = failuresOf(reason);
        if (failures && dryRunSignature) {
          setDryRunResult({
            signature: dryRunSignature,
            failures: mapFailuresByKey(failures, submittedKeys),
            error: null,
          });
        } else {
          setActionError(reason instanceof Error ? reason.message : String(reason));
        }
      })
      .finally(() => {
        savingRef.current = false;
        setSaving(false);
      });
  }, [blocked, commitDrafts, de, dryRunSignature, onCreated, orderId, setPopover]);

  const swatchOf = useCallback(
    (doctor: PlanningDoctor) =>
      DOCTOR_SWATCHES[(doctorIndex.get(doctorKeyOf(doctor)) ?? 0) % DOCTOR_SWATCHES.length],
    [doctorIndex],
  );

  const step = drafts.length > 0 ? 3 : popover?.kind === "slot" ? 2 : 1;

  const activeDraft =
    popover?.kind === "draft"
      ? (draftByKey.get(popover.key) ?? null)
      : popover?.kind === "visit" && editingVisit?.draft.key === visitDraftKey(popover.id)
        ? editingVisit.draft
        : null;
  const activeSpan = useMemo(() => (activeDraft ? draftSpan(activeDraft) : null), [activeDraft]);
  const visitDoctorOptions = useMemo(
    () =>
      popover?.kind === "visit" && activeDraft
        ? [
            activeDraft.doctor,
            ...doctors.filter((doctor) => doctorKeyOf(doctor) !== doctorKeyOf(activeDraft.doctor)),
          ]
        : [],
    [activeDraft, doctors, popover?.kind],
  );
  const activeAnchor = useMemo(
    () => resolveActivePopoverAnchor(popover, activeDraft, activeSpan, days, daysSet),
    [popover, activeDraft, activeSpan, days, daysSet],
  );
  const popoverDate = popover?.kind === "slot" ? popover.date : activeAnchor?.date ?? null;
  const popoverStart = popover?.kind === "slot" ? popover.start : activeAnchor?.start ?? null;
  const popoverInHeader =
    (popover?.kind === "visit" && Boolean(editingVisit?.detail.all_day)) ||
    (popover?.kind === "draft" && Boolean(activeDraft?.allDay)) ||
    (popover?.kind === "slot" && Boolean(popover.allDay));
  const popoverAnchorStart =
    popover?.kind === "visit" && activeDraft?.allDay && editingVisit && !editingVisit.detail.all_day
      ? draftFromVisit(editingVisit.detail).start
      : popoverStart;
  const interpreterNameById = useMemo(
    () =>
      new Map([
        ...Object.entries(draftInterpreterNames),
        ...interpreters.map((item) => [item.id, item.name] as [string, string]),
      ]),
    [draftInterpreterNames, interpreters],
  );
  const interpreterOptions = useMemo(() => {
    if (!activeDraft) return [];
    const base = assignableInterpreterOptions(interpreters, activeDraft.interpreterId);
    const keptId = activeDraft.interpreterId;
    const keptName = keptId ? draftInterpreterNames[keptId] : undefined;
    if (!keptId || !keptName || base.some((option) => option.id === keptId)) return base;
    return [...base, { id: keptId, name: keptName, role: "", assignable: false }];
  }, [activeDraft, draftInterpreterNames, interpreters]);

  const closePopover = useCallback(() => setPopover(null), [setPopover]);
  const clearEstimate = useCallback(() => setSelectedEstimateKey(null), []);
  const clearEndTimeError = useCallback(() => setEndTimeError(null), []);

  const renderDayPopover = (day: string, dayIndex: number) => {
    if (!popover || popoverDate !== day || popoverStart === null) return null;
    const sharedFrameProps = {
      isMobile,
      popoverInHeader,
      popoverAnchorStart,
      popoverStart,
      popoverAnchor,
      dayIndex,
      dayCount: days.length,
      bindPopover,
      bindPopoverAnchor,
      keepPopoverOpen,
      onClose: closePopover,
    };
    if (popover.kind === "slot") {
      return (
        <PlannerSlotPopover
          {...sharedFrameProps}
          slot={popover}
          lang={lang}
          draftMode={draftMode}
          doctors={doctors}
          preferredSpecialtyCodes={preferredSpecialtyCodes}
          selectedEstimateItem={selectedEstimateItem}
          timedBusy={timedBusy}
          swatchOf={swatchOf}
          onClearEstimate={clearEstimate}
          onPlaceDraft={handlePlaceInSlot}
          onAddNonMedical={onAddNonMedical}
        />
      );
    }
    if (!activeDraft || !activeSpan) return null;
    return (
      <PlannerVisitEditorPopover
        {...sharedFrameProps}
        popoverKind={popover.kind}
        lang={lang}
        activeDraft={activeDraft}
        activeSpan={activeSpan}
        editingVisit={editingVisit}
        doctors={doctors}
        visitDoctorOptions={visitDoctorOptions}
        preferredSpecialtyCodes={preferredSpecialtyCodes}
        estimateItems={estimateItems}
        interpreterOptions={interpreterOptions}
        orderPeriod={orderPeriod}
        endDateRefusal={endDateRefusal}
        endTimeError={endTimeError}
        visitSaving={visitSaving}
        visitError={visitError}
        onUpdateDraft={updateDraft}
        onAddDoctor={onAddDoctor}
        onAddAdditionalDoctor={addAdditionalDoctor}
        onRemoveAdditionalDoctor={removeAdditionalDoctor}
        onChangeDraftStart={changeDraftStart}
        onChangeDraftEnd={changeDraftEnd}
        onChangeDraftEndTime={changeDraftEndTime}
        onClearEndTimeError={clearEndTimeError}
        onRemoveDraft={removeDraft}
        onSaveVisit={saveVisit}
      />
    );
  };

  return (
    <div data-testid="order-visit-planner" data-mode={mode} className="space-y-3 [overflow-anchor:none]">
      <PlannerHeader
        lang={lang}
        draftMode={draftMode}
        draftCount={drafts.length}
        step={step}
        blocked={blocked}
        saving={saving}
        checking={checking}
        days={days}
        onCreateAll={createAll}
        onPrevWeek={handlePrevWeek}
        onNextWeek={handleNextWeek}
      />

      <PlannerEstimateBar
        lang={lang}
        estimateItems={estimateItems}
        selectedEstimateItem={selectedEstimateItem}
        selectedEstimateKey={selectedEstimateKey}
        pendingEstimateCount={pendingEstimateCount}
        onSelectEstimateKey={setSelectedEstimateKey}
      />

      <PlannerGridSection
        gridScrollRef={gridScrollRef}
        days={days}
        dayColumns={dayColumns}
        allDayByDay={allDayByDay}
        lang={lang}
        existingById={existingById}
        popover={popover}
        popoverDate={popoverDate}
        popoverInHeader={popoverInHeader}
        hasSelectedEstimate={selectedEstimateItem !== null}
        saving={saving}
        openingVisitId={openingVisitId}
        appointmentsHref={appointmentsHref}
        plannedVisitIds={plannedVisitIds}
        confirmingVisitIdSet={confirmingVisitIdSet}
        isConfirmingAny={isConfirmingAny}
        editableVisitIds={editableVisitIds}
        doctorIndex={doctorIndex}
        conflictByDraftKey={conflictByDraftKey}
        bindPopoverAnchor={bindPopoverAnchor}
        onSelectHeaderDraft={handleSelectHeaderDraft}
        onSlotClick={handleSlotClick}
        onAllDayClick={handleAllDayClick}
        onPointerDown={onPointerDown}
        selection={draggedRange ?? (popover?.kind === "slot" ? popover : null)}
        hoverDuration={selectedEstimateItem?.durationMinutes ?? DEFAULT_VISIT_MINUTES}
        onDrop={onDrop}
        onStartDrag={onStartDrag}
        onOpenDraft={handleOpenDraft}
        onOpenVisit={openVisit}
        onConfirmVisit={onConfirmVisit}
        onCancelVisit={onCancelVisit}
        onAddToEstimate={onAddToEstimate}
        renderDayPopover={renderDayPopover}
      />

      <PlannerDraftList
        lang={lang}
        sortedDrafts={sortedDrafts}
        hasOrderVisits={hasOrderVisits}
        interpreterNameById={interpreterNameById}
        conflictByDraftKey={conflictByDraftKey}
        onSelectDraft={handleSelectPlanDraft}
      />

      {error ? <Banner tone="error">{error}</Banner> : null}
      {notice ? (
        <p
          role="status"
          data-testid="order-visit-planner-notice"
          className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-[13px] text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-300"
        >
          {notice}
        </p>
      ) : null}

      <PlannerFooter
        lang={lang}
        draftMode={draftMode}
        draftCount={drafts.length}
        conflictCount={conflictCount}
        missingTitle={missingTitle}
        checking={checking}
        saving={saving}
        draftDirty={draftDirty}
        blocked={blocked}
        budget={budget}
        onClear={handleClearDrafts}
        onSaveDraft={saveDraft}
        onCreateAll={createAll}
      />
    </div>
  );
}
