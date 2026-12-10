import { useCallback, useEffect, useMemo, useRef, useState, type DragEvent, type ReactNode, type SetStateAction } from "react";
import { Popover } from "@base-ui/react/popover";
import { Check, ChevronLeft, ChevronRight, ClipboardList, ConciergeBell, EyeOff, LoaderCircle, Plus, Trash2, TriangleAlert, X } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Banner } from "@/components/ui-shell";
import { useIsMobile } from "@/hooks/use-mobile";
import { AllDayToggle } from "@/pages/appointments/ui/shared/all-day-toggle";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { addDaysToDateKey, appDateKey } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { appointmentStatusBadgeClassName } from "@/pages/appointments/appearance/status-appearance";
import type { AppointmentStatus } from "@/pages/appointments/model/types";
import { notifyOrderBudgetChanged, plannedVisitsDeltaGross } from "@/components/order-budget/order-budget";
import { OrderBudgetLine, useOrderBudget } from "@/components/order-budget/order-budget-indicator";
import {
  appointmentSelectControlClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import {
  appointmentCoversDay,
  appointmentEndDateBounds,
  isMultiDayAppointment,
} from "@/pages/appointments/model/appointment-span";
import {
  assignableInterpreterOptions,
  type InterpreterOption,
} from "@/pages/appointments/model/types";

import type {
  OrderPipelineAppointment,
  OrderPipelineEstimateService,
} from "../model/order-pipeline";
import type { PlanningDoctor } from "../model/order-planned-appointments";
import { plannedDayLabel } from "../model/order-planned-appointments";
import {
  GRID_DAY_COUNT,
  GRID_START_MINUTES,
  GRID_STEP_MINUTES,
  SAME_DAY_END_MINUTES,
  VISIT_DURATIONS,
  visitDurationLabel,
  DEFAULT_VISIT_MINUTES,
  existingVisitLabel,
  batchFailureText,
  batchPayload,
  buildPlannerEstimateItems,
  clampDraftDuration,
  doctorKeyOf,
  draftAllDoctors,
  draftConflicts,
  draftDoctorIds,
  draftDoctorsLabel,
  draftSavePayload,
  draftsFromSaved,
  savedDraftInterpreterNames,
  gridDays,
  gridRangeLabel,
  gridSlots,
  busyDateWindows,
  busySpanLabel,
  splitAllDayBusy,
  conflictDetailText,
  dedupeBusySlots,
  draftConflictDetails,
  allDayDraftDurationForEnd,
  draftWithAllDay,
  draftDurationForEnd,
  draftDurationForEndTime,
  draftForStartChange,
  draftSpan,
  draftSpanLabel,
  edgeMarkerLabel,
  existingVisitAt,
  gridDaySegment,
  isMultiDayDraft,
  layoutLanes,
  matchDraftEstimateKey,
  patientTakenSlotStarts,
  coveredSlotStarts,
  minutesToTime,
  newDraft,
  scopesLabel,
  sortDoctorsForEstimateItem,
  type BatchFailure,
  type BusySlot,
  type DraftVisit,
  type PlannerEstimateAppointment,
  type PlannerEstimateItem,
  type PlannerWorkType,
  type SavedVisitDraft,
  browserPlannerStore,
  currentPlannerDraftKey,
  nextDraftNumber,
  readStoredPlannerDrafts,
  writeStoredPlannerDrafts,
} from "../model/order-visit-planner";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import {
  buildVisitDateWarnings,
  visitDateWarningText,
  type VisitOrderPeriod,
} from "@/pages/appointments/model/visit-date-warnings";
import type { AppointmentDetail } from "@/pages/appointments/model/types";

import {
  confirmationResetNotice,
  draftFromVisit,
  saveVisitUpdate,
  visitDraftKey,
  visitDraftUnchanged,
  visitUpdatePayload,
} from "../model/order-visit-update";
import { useEndDateRefusal } from "./end-date-refusal";
import { PlanningDoctorPicker } from "./order-appointment-entry";

const ROW_PX = 28;
/** Initial vertical scroll position of the 24h grid: 08:00. */
const DEFAULT_SCROLL_MINUTES = 8 * 60;
/** An edge marker: a visit's part of the day outside the visible hours. */
const EDGE_MARKER_PX = 16;
const INTERPRETER_META_TTL_MS = 120_000;
const DRY_RUN_DELAY_MS = 500;

/** Doctor colours, in the order the doctors are listed. */
const DOCTOR_TONES = [
  "border-sky-500 bg-sky-50 dark:bg-sky-950/40",
  "border-violet-500 bg-violet-50 dark:bg-violet-950/40",
  "border-teal-500 bg-teal-50 dark:bg-teal-950/40",
  "border-amber-500 bg-amber-50 dark:bg-amber-950/40",
  "border-rose-500 bg-rose-50 dark:bg-rose-950/40",
  "border-lime-600 bg-lime-50 dark:bg-lime-950/40",
];
const DOCTOR_SWATCHES = ["bg-sky-500", "bg-violet-500", "bg-teal-500", "bg-amber-500", "bg-rose-500", "bg-lime-600"];

type OrderVisitPlannerProps = {
  orderId: string;
  lang: string;
  doctors: PlanningDoctor[];
  onAddDoctor: (doctor: PlanningDoctor) => void;
  /** The day the grid opens on: the order's next planned day, else today. */
  firstDay?: string;
  /** Visits were created: the plan reloads. */
  onCreated: (count: number) => void;
  /**
   * "draft" for a lead's order: no patient yet, so the grid is saved as a
   * draft that becomes visits once the order has its patient.
   */
  mode?: "create" | "draft";
  /** The request's specialization codes: «Добавить врача» starts on them. */
  preferredSpecialtyCodes?: readonly string[];
  /** A patient order's visits on the grid not created yet, after every change. */
  onPendingChange?: (count: number) => void;
  /**
   * The order's work types from the estimate («Кардиология: Обследование и
   * консультация кардиолога»): shown as high-priority items to plan first.
   */
  workTypes?: readonly PlannerWorkType[];
  /** Medical commercial lines from the order's estimate (`order_leistungen`). */
  estimateServices?: readonly OrderPipelineEstimateService[];
  /** Existing appointments of this order, used to mark estimate items as scheduled and enrich grid cards. */
  existingAppointments?: readonly (PlannerEstimateAppointment & Partial<OrderPipelineAppointment>)[];
  /** Calendar URL for the order so same-order grid cards link directly to the appointment detail. */
  appointmentsHref?: string;
  /** «Добавить в смету» for an existing visit outside the signed quote. */
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
  /** The order's visits still «Запланирован»: their card offers the confirmation. */
  plannedVisitIds?: ReadonlySet<string>;
  /** Visits being confirmed right now. */
  confirmingVisitIds?: readonly string[] | null;
  /** «Подтвердить» on a visit's card: the clinic confirmed the slot. */
  onConfirmVisit?: (appointmentId: string) => void;
  /** «×» on a visit of this order: asks, then cancels it (owner 2026-11-30). */
  onCancelVisit?: (appointmentId: string) => void;
  /**
   * The order's visits that can still be changed: a click on the card opens
   * it in the visit editor (owner 2026-11-30).
   */
  editableVisitIds?: ReadonlySet<string>;
  /** A click on a non-medical visit: its own form, in edit mode. */
  onEditNonMedical?: (appointmentId: string) => void;
  /** A visit was changed in the editor: the plan reloads and surfaces any notice. */
  onVisitUpdated?: (notice?: string) => void;
  /** Reports whether a lead-order draft has unsaved edits. */
  onDraftDirtyChange?: (dirty: boolean) => void;
  /** Opens inline creation of a non-medical appointment or concierge service for the clicked slot. */
  onAddNonMedical?: (seed: { mode: "non_medical" | "concierge"; date: string; timeStart: string }) => void;
  /** Linked order's `date_from..date_to` period for soft date warnings while editing an existing visit. */
  orderPeriod?: VisitOrderPeriod | null;
  /** External reload trigger so inline-created visits appear on the grid immediately. */
  reloadNonce?: number;
};

export type { PlannerWorkType };

type DragPayload = { kind: "draft"; key: string };

/**
 * What the popover next to the grid shows: «Какой врач?» for a slot, or a
 * visit's settings. `day` is the column a visit of several days was clicked
 * in; without it the editor opens at the visit's first visible day.
 */
type Popover =
  | { kind: "slot"; date: string; start: number }
  | { kind: "draft"; key: string; day?: string }
  /** An existing visit of the order, in the same editor. */
  | { kind: "visit"; id: string; day?: string }
  | null;

/** The status a visit card names in the planner grid. */
function visitStatusLabel(status: string, tx: (ru: string, german: string) => string): string {
  switch (status) {
    case "planned":
      return tx("Запланирован", "Geplant");
    case "confirmed":
      return tx("Подтверждён", "Bestätigt");
    case "in_progress":
      return tx("В процессе", "Läuft");
    case "completed":
      return tx("Состоялся", "Stattgefunden");
    case "cancelled":
      return tx("Отменён", "Abgesagt");
    default:
      return tx("Записан", "Gebucht");
  }
}

function failuresOf(error: unknown): BatchFailure[] | null {
  if (!(error instanceof ApiRequestError)) return null;
  const failures = (error.body as { failures?: unknown } | null | undefined)?.failures;
  return Array.isArray(failures) ? (failures as BatchFailure[]) : null;
}

/**
 * Planning grid (stage 6, owner request 2026-11-13; reworked after the
 * owner's «нема UX нормального»): click a time, pick the doctor in the
 * popover next to it, adjust the visit right there; the plan is listed under
 * the grid and «Создать все приёмы» creates every visit in one
 * all-or-nothing request after the server's dry run found no conflict.
 */
export function OrderVisitPlanner({
  orderId,
  lang,
  doctors,
  onAddDoctor,
  firstDay,
  onCreated,
  mode = "create",
  preferredSpecialtyCodes = [],
  onPendingChange,
  workTypes = [],
  estimateServices = [],
  existingAppointments = [],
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
  const tx = (ru: string, german: string) => (de ? german : ru);
  // A patient order's grid not created yet is kept in this browser (bug 77);
  // a lead's order keeps its draft on the server instead.
  const storageKey = draftMode ? null : currentPlannerDraftKey(orderId);
  const [restoredDrafts] = useState<DraftVisit[]>(() =>
    storageKey ? readStoredPlannerDrafts(browserPlannerStore(), storageKey) : [],
  );
  const [startDay, setStartDayState] = useState(
    () => restoredDrafts.map((draft) => draft.date).sort()[0] ?? firstDay ?? appDateKey(),
  );
  // The grid follows its first day (the programme start can arrive later)
  // until the planner moves it or lays out visits.
  const followFirstDayRef = useRef(restoredDrafts.length === 0);
  const setStartDay = (value: SetStateAction<string>) => {
    followFirstDayRef.current = false;
    setStartDayState(value);
  };
  const [drafts, setDrafts] = useState<DraftVisit[]>(restoredDrafts);
  const [selectedEstimateKey, setSelectedEstimateKey] = useState<string | null>(null);
  // The contract budget after creating the grid visits (owner 2026-11-17).
  const budget = useOrderBudget(draftMode ? null : orderId);
  const [popover, setPopover] = useState<Popover>(null);
  // An existing visit opened in the editor: as stored, and the edited copy.
  const [editingVisit, setEditingVisit] = useState<{ detail: AppointmentDetail; draft: DraftVisit } | null>(null);
  const [openingVisitId, setOpeningVisitId] = useState<string | null>(null);
  const [visitSaving, setVisitSaving] = useState(false);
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
  const hasOrderVisits = existingAppointments.some((appointment) => appointment.status !== "cancelled");
  const pendingEstimateCount = useMemo(
    () => estimateItems.filter((item) => item.state === "pending").length,
    [estimateItems],
  );
  // The opened popover: Escape leaves it open while a list inside it is open.
  const popoverElement = useRef<HTMLDivElement | null>(null);
  const bindPopover = useCallback((element: HTMLDivElement | null) => {
    popoverElement.current = element;
  }, []);
  // What the popover hangs from: its slot in the grid, scrolled into the
  // grid's view (a visit opened from the list may lie outside it).
  const isMobile = useIsMobile();
  const [popoverAnchor, setPopoverAnchor] = useState<HTMLElement | null>(null);
  const bindPopoverAnchor = useCallback((element: HTMLElement | null) => {
    setPopoverAnchor(element);
    element?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, []);
  // The popover closes by its own buttons, Escape or another slot only: the
  // pickers inside it open outside its tree, and a click there is no dismissal.
  const keepPopoverOpen = useCallback(() => {}, []);
  const gridScrollRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = gridScrollRef.current;
    if (!el) return;
    el.scrollTop = ((DEFAULT_SCROLL_MINUTES - GRID_START_MINUTES) / GRID_STEP_MINUTES) * ROW_PX;
  }, []);
  const [busy, setBusy] = useState<BusySlot[]>([]);
  const [busyNonce, setBusyNonce] = useState(0);
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const [draftInterpreterNames, setDraftInterpreterNames] = useState<Record<string, string>>({});
  const [serverFailures, setServerFailures] = useState<Map<string, BatchFailure>>(() => new Map());
  const [checking, setChecking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** The grid as last saved as a draft; differs from the grid while unsaved. */
  const [savedDraft, setSavedDraft] = useState(() => JSON.stringify(draftSavePayload([])));
  const nextKey = useRef(nextDraftNumber(restoredDrafts));
  const savingRef = useRef(false);
  const userEditedRef = useRef(false);
  const serverDraftLoadedRef = useRef(false);
  const onAddDoctorRef = useRef(onAddDoctor);
  onAddDoctorRef.current = onAddDoctor;
  const onPendingChangeRef = useRef(onPendingChange);
  onPendingChangeRef.current = onPendingChange;
  const knownDoctorKeys = useRef(new Set<string>());
  knownDoctorKeys.current = new Set(doctors.map(doctorKeyOf));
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

  // The kept grid's doctors join the grid's doctor list once.
  useEffect(() => {
    if (restoredDrafts.length > 0) addMissingDoctors(restoredDrafts);
  }, [restoredDrafts, addMissingDoctors]);

  // Every change of a patient order's grid is kept at once; created or
  // cleared, the entry goes.
  useEffect(() => {
    if (!storageKey) return;
    writeStoredPlannerDrafts(browserPlannerStore(), storageKey, drafts);
    onPendingChangeRef.current?.(drafts.length);
  }, [drafts, storageKey]);

  // The order's saved draft (laid out while it was a lead's order).
  useEffect(() => {
    let cancelled = false;
    apiFetch<{ items: SavedVisitDraft[] }>(`/orders/${orderId}/visit-drafts`)
      .then((result) => {
        if (cancelled || !Array.isArray(result?.items) || result.items.length === 0) return;
        serverDraftLoadedRef.current = true;
        setDraftInterpreterNames(savedDraftInterpreterNames(result.items));
        // Never overwrite edits the user already made or the newer browser draft.
        if (restoredDrafts.length > 0 || userEditedRef.current) return;
        const restored = draftsFromSaved(result.items);
        setDrafts(restored);
        setSavedDraft(JSON.stringify(draftSavePayload(restored)));
        addMissingDoctors(restored);
        if (restored[0]) setStartDay(restored.map((draft) => draft.date).sort()[0]);
      })
      .catch(() => {
        // No draft, or the viewer may not read it: the grid starts empty.
      });
    return () => {
      cancelled = true;
    };
  }, [orderId, restoredDrafts, addMissingDoctors]);
  const dragRef = useRef<DragPayload | null>(null);

  const days = useMemo(() => gridDays(startDay), [startDay]);
  const slots = useMemo(() => gridSlots(), []);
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
    let cancelled = false;
    apiFetch<InterpreterOption[]>("/appointments/meta/interpreters", {
      cacheTtlMs: INTERPRETER_META_TTL_MS,
    })
      .then((rows) => {
        if (!cancelled) setInterpreters(rows);
      })
      .catch(() => {
        // The visit can still be planned without choosing an interpreter.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Taken time of the week; splits across <=31-day windows when drafts sit >31 days away or span >31 days.
  useEffect(() => {
    let cancelled = false;
    const windows = busyWindowsKey
      .split(",")
      .filter(Boolean)
      .map((entry) => {
        const [from, to] = entry.split("..");
        return { from, to };
      });
    if (windows.length === 0) {
      setBusy([]);
      return;
    }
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
        ).then((result) => (Array.isArray(result?.items) ? result.items : []));
      }),
    )
      .then((batches) => {
        if (!cancelled) {
          setBusy(dedupeBusySlots(batches.flat()));
        }
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [orderId, busyWindowsKey, doctorIds, interpreterIds, busyNonce, reloadNonce]);

  const mapFailuresByKey = (
    failures: readonly BatchFailure[],
    snapshotKeys: readonly string[],
  ) => {
    const map = new Map<string, BatchFailure>();
    for (const failure of failures) {
      const key = snapshotKeys[failure.index];
      if (key && !map.has(key)) map.set(key, failure);
    }
    return map;
  };

  // The server's dry run: the same checks as the save, nothing written.
  useEffect(() => {
    // A lead's order cannot hold visits yet: nothing to dry-run.
    if (drafts.length === 0 || draftMode) {
      setServerFailures(new Map());
      setChecking(false);
      return;
    }
    let cancelled = false;
    const snapshotKeys = drafts.map((draft) => draft.key);
    setServerFailures(new Map());
    setError(null);
    setChecking(true);
    const timer = window.setTimeout(() => {
      apiFetch<{ ok: boolean; failures: BatchFailure[] }>(
        `/orders/${orderId}/appointments/batch`,
        { method: "POST", body: JSON.stringify(batchPayload(drafts, true)) },
      )
        .then((result) => {
          if (!cancelled) {
            setServerFailures(
              mapFailuresByKey(Array.isArray(result?.failures) ? result.failures : [], snapshotKeys),
            );
          }
        })
        .catch((reason: unknown) => {
          if (cancelled) return;
          const failures = failuresOf(reason);
          if (failures) setServerFailures(mapFailuresByKey(failures, snapshotKeys));
          else setError(reason instanceof Error ? reason.message : String(reason));
        })
        .finally(() => {
          if (!cancelled) setChecking(false);
        });
    }, DRY_RUN_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [drafts, draftMode, orderId, busyNonce, reloadNonce]);

  const { timedBusy, allDayBusy } = useMemo(() => splitAllDayBusy(busy), [busy]);
  const localConflicts = useMemo(() => draftConflicts(drafts, timedBusy), [drafts, timedBusy]);
  const failureByKey = useMemo(() => {
    const map = new Map<string, BatchFailure>();
    for (const draft of drafts) {
      const failure = serverFailures.get(draft.key);
      if (failure) map.set(draft.key, failure);
    }
    return map;
  }, [drafts, serverFailures]);
  const missingTitle = drafts.some((draft) => !draft.title.trim());
  const draftDirty = JSON.stringify(draftSavePayload(drafts)) !== savedDraft;
  const onDraftDirtyChangeRef = useRef(onDraftDirtyChange);
  onDraftDirtyChangeRef.current = onDraftDirtyChange;
  useEffect(() => {
    onDraftDirtyChangeRef.current?.(draftMode && draftDirty);
  }, [draftMode, draftDirty]);
  const saveDraft = () => {
    if (!draftDirty || missingTitle || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    setError(null);
    const payload = draftSavePayload(drafts);
    apiFetch(`/orders/${orderId}/visit-drafts`, { method: "POST", body: JSON.stringify(payload) })
      .then(() => {
        setSavedDraft(JSON.stringify(payload));
        setNotice(
          tx(
            `Черновик сохранён: ${drafts.length}. Приёмы создадутся из него, когда у заказа появится пациент.`,
            `Entwurf gespeichert: ${drafts.length}. Die Termine werden daraus angelegt, sobald der Auftrag einen Patienten hat.`,
          ),
        );
      })
      .catch((reason: unknown) => setError(reason instanceof Error ? reason.message : String(reason)))
      .finally(() => {
        savingRef.current = false;
        setSaving(false);
      });
  };
  const blocked =
    drafts.length === 0 ||
    localConflicts.size > 0 ||
    failureByKey.size > 0 ||
    missingTitle ||
    checking ||
    saving;

  const clearServerVisitDraftsIfLoaded = () => {
    if (draftMode || !serverDraftLoadedRef.current) return;
    serverDraftLoadedRef.current = false;
    void apiFetch(`/orders/${orderId}/visit-drafts`, {
      method: "POST",
      body: JSON.stringify({ items: [] }),
    }).catch(() => {});
  };

  const placeDraft = (
    doctor: PlanningDoctor | null,
    date: string,
    start: number,
    estimateItem: PlannerEstimateItem | null = selectedEstimateItem,
  ) => {
    if (!doctor || saving || savingRef.current) return;
    userEditedRef.current = true;
    followFirstDayRef.current = false;
    const doctorKey = doctorKeyOf(doctor);
    if (!knownDoctorKeys.current.has(doctorKey)) {
      onAddDoctorRef.current(doctor);
    }
    const key = `draft-${nextKey.current++}`;
    setDrafts((current) => [...current, newDraft(key, doctor, date, start, estimateItem)]);
    setPopover({ kind: "draft", key });
    setSelectedEstimateKey(null);
    setNotice(null);
  };
  const moveDraft = (key: string, date: string, start: number) => {
    if (saving || savingRef.current) return;
    userEditedRef.current = true;
    const maxDuration = Math.max(1, SAME_DAY_END_MINUTES - start);
    const snapDuration = (duration: number) => {
      if (duration <= maxDuration) return duration;
      const valid = [...VISIT_DURATIONS].reverse().find((value) => value <= maxDuration);
      return valid ?? maxDuration;
    };
    setDrafts((current) =>
      current.map((draft) =>
        draft.key === key
          ? {
              ...draft,
              date,
              start,
              // A visit of one day ends by 23:59 (snapped to valid durations); one that runs overnight keeps its length.
              duration: isMultiDayDraft(draft) ? draft.duration : snapDuration(draft.duration),
            }
          : draft,
      ),
    );
    setPopover(null);
  };
  const updateDraft = (key: string, patch: Partial<DraftVisit>) => {
    if (key === editingVisit?.draft.key) {
      if (visitSaving) return;
      setVisitError(null);
      setEditingVisit((current) =>
        current && current.draft.key === key ? { ...current, draft: { ...current.draft, ...patch } } : current,
      );
      return;
    }
    if (saving || savingRef.current) return;
    userEditedRef.current = true;
    setDrafts((current) => current.map((draft) => (draft.key === key ? { ...draft, ...patch } : draft)));
  };
  const addAdditionalDoctor = (draft: DraftVisit, extra: PlanningDoctor) => {
    if (!extra.providerId || !extra.doctorId) return;
    if (draftDoctorIds(draft).includes(extra.doctorId)) return;
    const doctorKey = doctorKeyOf(extra);
    if (!knownDoctorKeys.current.has(doctorKey)) {
      onAddDoctorRef.current(extra);
    }
    const next = [...(draft.additionalDoctors ?? []), extra];
    updateDraft(draft.key, { additionalDoctors: next });
  };
  const removeAdditionalDoctor = (draft: DraftVisit, doctorId: string) => {
    const next = (draft.additionalDoctors ?? []).filter((item) => item.doctorId !== doctorId);
    updateDraft(draft.key, { additionalDoctors: next.length > 0 ? next : undefined });
  };
  const removeDraft = (key: string) => {
    if (saving || savingRef.current) return;
    userEditedRef.current = true;
    setDrafts((current) => {
      const next = current.filter((draft) => draft.key !== key);
      if (next.length === 0) clearServerVisitDraftsIfLoaded();
      return next;
    });
    setPopover(null);
  };
  // Start & end date/time fields set the visit's span. A day before the
  // start or too far away is not taken: the field says why, the visit keeps its end.
  const endDateRefusal = useEndDateRefusal(lang);
  const endDateRefusalRef = useRef(endDateRefusal);
  endDateRefusalRef.current = endDateRefusal;
  const [endTimeError, setEndTimeError] = useState<string | null>(null);
  const changeDraftStart = (draft: DraftVisit, nextDate: string, nextStartTime: string) => {
    const patch = draftForStartChange(draft, nextDate, nextStartTime);
    if (!patch) return;
    endDateRefusal.reset();
    setEndTimeError(null);
    updateDraft(draft.key, patch);
    if (!days.includes(patch.date)) {
      setStartDay(patch.date);
      setPopover(
        popover?.kind === "visit" && draft.key === editingVisit?.draft.key
          ? { kind: "visit", id: popover.id }
          : { kind: "draft", key: draft.key },
      );
    }
  };
  const changeDraftEnd = (draft: DraftVisit, endDate: string, timeEnd: string) => {
    const next = draft.allDay ? allDayDraftDurationForEnd(draft, endDate) : draftDurationForEnd(draft, endDate, timeEnd);
    if (next.problem === null) {
      setEndTimeError(null);
      updateDraft(draft.key, { duration: next.duration });
    }
  };
  const changeDraftEndTime = (draft: DraftVisit, timeEnd: string) => {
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
  };
  // Another visit's editor (or none) starts without the refusal of the last one.
  const editedDraftKey =
    popover?.kind === "draft" ? popover.key : popover?.kind === "visit" ? visitDraftKey(popover.id) : null;
  useEffect(() => {
    endDateRefusalRef.current.reset();
    setEndTimeError(null);
  }, [editedDraftKey]);
  // Closed, the visit's editor forgets the unsaved change.
  useEffect(() => {
    if (popover?.kind !== "visit") {
      setEditingVisit(null);
      setVisitError(null);
    }
  }, [popover]);

  const openVisit = (id: string, day: string) => {
    if (saving || savingRef.current || openingVisitId || visitSaving) return;
    if (existingById.get(id)?.appointment_type === "non_medical" && onEditNonMedical) {
      setPopover(null);
      onEditNonMedical(id);
      return;
    }
    followFirstDayRef.current = false;
    setOpeningVisitId(id);
    setError(null);
    apiFetch<AppointmentDetail>(`/appointments/${encodeURIComponent(id)}`, { forceFresh: true })
      .then((detail) => {
        if (detail.type === "non_medical") {
          setPopover(null);
          onEditNonMedical?.(id);
          return;
        }
        setEditingVisit({ detail, draft: draftFromVisit(detail) });
        setVisitError(null);
        setPopover({ kind: "visit", id, day });
      })
      .catch((reason: unknown) => setError(reason instanceof Error ? reason.message : String(reason)))
      .finally(() => setOpeningVisitId(null));
  };
  const saveVisit = () => {
    if (!editingVisit || visitSaving) return;
    if (endDateRefusal.refused) {
      endDateRefusal.show();
      return;
    }
    if (endTimeError) return;
    const { detail, draft } = editingVisit;
    if (visitDraftUnchanged(detail, draft)) {
      setPopover(null);
      return;
    }
    if (!draft.title.trim()) {
      setVisitError(tx("Укажите название приёма", "Bezeichnung des Termins angeben"));
      return;
    }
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
          formatScheduleConflictError(reason, tx("Не удалось сохранить приём", "Termin konnte nicht gespeichert werden")),
        ),
      )
      .finally(() => setVisitSaving(false));
  };
  useEffect(() => {
    // Only the programme start of an order without visits arrives late.
    if (followFirstDayRef.current && !hasOrderVisits && firstDay) setStartDayState(firstDay);
  }, [firstDay, hasOrderVisits]);

  useEffect(() => {
    if (!popover) return;
    // Checked in the capture phase, before an open list in the editor (the
    // interpreter picker) closes itself on the same key: that Escape closes
    // only the list, not the editor with it.
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (popoverElement.current?.querySelector('[aria-expanded="true"]')) return;
      // The same for the open calendar or time list of «Дата окончания» / «Конец».
      if (document.querySelector(".gmed-picker-paper")) return;
      setPopover(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [popover]);

  const onDrop = (event: DragEvent<HTMLElement>, date: string, start: number) => {
    event.preventDefault();
    const payload = dragRef.current;
    dragRef.current = null;
    if (!payload || saving || savingRef.current) return;
    moveDraft(payload.key, date, start);
  };

  const createAll = () => {
    if (blocked || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    setError(null);
    const count = drafts.length;
    const submittedKeys = drafts.map((draft) => draft.key);
    apiFetch<{ created: Array<{ index: number; id: string }> }>(
      `/orders/${orderId}/appointments/batch`,
      { method: "POST", body: JSON.stringify(batchPayload(drafts, false)) },
    )
      .then(() => {
        // Clear stored drafts synchronously so switching tabs mid-request never leaves a stale blocker.
        if (storageKey) writeStoredPlannerDrafts(browserPlannerStore(), storageKey, []);
        onPendingChangeRef.current?.(0);
        serverDraftLoadedRef.current = false;
        setDrafts([]);
        setPopover(null);
        setServerFailures(new Map());
        setNotice(
          tx(
            `Создано приёмов: ${count}. Пациент увидит их после «Показать план пациенту».`,
            `Termine angelegt: ${count}. Der Patient sieht sie nach «Plan dem Patienten zeigen».`,
          ),
        );
        setBusyNonce((value) => value + 1);
        onCreated(count);
        notifyOrderBudgetChanged(orderId);
      })
      .catch((reason: unknown) => {
        const failures = failuresOf(reason);
        if (failures) setServerFailures(mapFailuresByKey(failures, submittedKeys));
        else setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        savingRef.current = false;
        setSaving(false);
      });
  };

  const conflictDetails = useMemo(() => draftConflictDetails(drafts, timedBusy), [drafts, timedBusy]);
  // Names what the visit clashes with: «пациент уже записан на 08:00 Check up (Hölzenbein)».
  const conflictText = (draft: DraftVisit): { text: string; title?: string } | null => {
    const details = conflictDetails.get(draft.key);
    if (details?.length) {
      return { text: details.map((detail) => conflictDetailText(detail, lang)).join("; ") };
    }
    const local = localConflicts.get(draft.key);
    if (local) return { text: `${tx("накладка", "Überschneidung")}: ${scopesLabel(local, lang)}` };
    const failure = failureByKey.get(draft.key);
    if (failure) return { text: batchFailureText(failure, lang), title: failure.message };
    return null;
  };
  const conflictCount = drafts.filter((draft) => conflictText(draft)).length;
  const sortedDrafts = [...drafts].sort((a, b) =>
    `${a.date} ${minutesToTime(a.start)}`.localeCompare(`${b.date} ${minutesToTime(b.start)}`),
  );
  const doctorName = (doctor: PlanningDoctor) => doctor.doctorName ?? doctor.providerName;
  // A new «Весь день» visit is a chip in its days' header, as a stored one.
  const timedDrafts = drafts.filter((draft) => !draft.allDay);
  const allDayDrafts = drafts.filter((draft) => draft.allDay);
  const allDayChipClass =
    "mt-1 block truncate rounded border border-sky-200 bg-sky-50 px-1 py-0.5 text-left text-[11px] font-normal text-sky-900 dark:border-sky-800 dark:bg-sky-950/50 dark:text-sky-100";
  const draftWhenLabel = (draft: DraftVisit) => {
    if (!draft.allDay) return draftSpanLabel(draft);
    const endDate = draftSpan(draft).end_date;
    return endDate
      ? `${tx("Весь день", "Ganztägig")} – ${plannedDayLabel(endDate, lang)}`
      : tx("Весь день", "Ganztägig");
  };

  const totalHeight = slots.length * ROW_PX;
  const toneOf = (doctor: PlanningDoctor) =>
    DOCTOR_TONES[(doctorIndex.get(doctorKeyOf(doctor)) ?? 0) % DOCTOR_TONES.length];
  const swatchOf = (doctor: PlanningDoctor) =>
    DOCTOR_SWATCHES[(doctorIndex.get(doctorKeyOf(doctor)) ?? 0) % DOCTOR_SWATCHES.length];
  const topOf = (minutes: number) => ((minutes - GRID_START_MINUTES) / GRID_STEP_MINUTES) * ROW_PX;

  const step = drafts.length > 0 ? 3 : popover?.kind === "slot" ? 2 : 1;
  const steps = [
    tx("Кликните время в сетке", "Uhrzeit im Raster anklicken"),
    tx("Выберите врача", "Arzt wählen"),
    draftMode
      ? tx("Сохраните черновик", "Entwurf speichern")
      : tx("Создайте все приёмы", "Alle Termine anlegen"),
  ];

  const activeDraft =
    popover?.kind === "draft"
      ? drafts.find((draft) => draft.key === popover.key) ?? null
      : popover?.kind === "visit" && editingVisit?.draft.key === visitDraftKey(popover.id)
        ? editingVisit.draft
        : null;
  const activeSpan = activeDraft ? draftSpan(activeDraft) : null;
  // The doctors the opened visit can move to: the grid's, with its own first.
  const visitDoctorOptions =
    popover?.kind === "visit" && activeDraft
      ? [
          activeDraft.doctor,
          ...doctors.filter((doctor) => doctorKeyOf(doctor) !== doctorKeyOf(activeDraft.doctor)),
        ]
      : [];
  // The editor opens next to the clicked part of the visit, else at its first day on the grid.
  const activeAnchor = (() => {
    if (!activeDraft || !activeSpan || (popover?.kind !== "draft" && popover?.kind !== "visit")) return null;
    const clicked = popover.day && days.includes(popover.day) ? [popover.day] : [];
    for (const day of [...clicked, ...days]) {
      const segment = gridDaySegment(activeSpan, day);
      if (segment) return { date: day, start: day === activeDraft.date ? activeDraft.start : segment.start };
    }
    return { date: activeDraft.date, start: activeDraft.start };
  })();
  const popoverDate = popover?.kind === "slot" ? popover.date : activeAnchor?.date ?? null;
  const popoverStart = popover?.kind === "slot" ? popover.start : activeAnchor?.start ?? null;
  // A stored or new all-day visit is a chip in the day header: its editor hangs from there.
  const popoverInHeader =
    (popover?.kind === "visit" && Boolean(editingVisit?.detail.all_day)) ||
    (popover?.kind === "draft" && Boolean(activeDraft?.allDay));
  // A timed visit just marked «Весь день» keeps the editor at its stored time.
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
  const interpreterOptions = (() => {
    const base = assignableInterpreterOptions(interpreters, activeDraft?.interpreterId);
    const keptId = activeDraft?.interpreterId;
    const keptName = keptId ? draftInterpreterNames[keptId] : undefined;
    // The draft's own interpreter stays choosable when the viewer's list leaves it out.
    if (!keptId || !keptName || base.some((option) => option.id === keptId)) return base;
    return [...base, { id: keptId, name: keptName, role: "", assignable: false }];
  })();

  const renderPopover = (day: string, dayIndex: number) => {
    if (!popover || popoverDate !== day || popoverStart === null) return null;
    // The slot the popover belongs to; an all-day visit's editor hangs from its chip in the day header.
    const anchor = popoverInHeader ? null : (
      <div
        ref={bindPopoverAnchor}
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0"
        style={{ top: topOf(popoverAnchorStart ?? popoverStart), height: ROW_PX }}
      />
    );
    const shellBase =
      "w-auto max-w-[min(22rem,calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right)))] space-y-2 rounded-xl border border-border bg-card p-3 text-[13px] shadow-xl";
    // On top of the page, not inside the grid's scroll box (owner 2026-12-10:
    // the lower part was cut off): next to its slot, flipped and shifted into
    // the viewport, scrolling inside when taller than the room there.
    const frame = (testId: string, className: string, children: ReactNode) =>
      isMobile ? (
        <>
          {anchor}
          <div
            aria-hidden="true"
            className="fixed inset-0 z-40 bg-black/30 touch-none"
            onClick={() => setPopover(null)}
          />
          <div
            data-testid={testId}
            ref={bindPopover}
            className={cn(
              className,
              "fixed inset-x-2 left-[max(0.5rem,var(--safe-area-left))] right-[max(0.5rem,var(--safe-area-right))] bottom-[max(0.75rem,var(--safe-area-bottom))] top-auto z-50 mx-auto max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] pb-[max(0.75rem,var(--safe-area-bottom))]",
            )}
          >
            {children}
          </div>
        </>
      ) : (
        <>
          {anchor}
          {popoverAnchor ? (
            <Popover.Root open modal={false} onOpenChange={keepPopoverOpen}>
              <Popover.Portal>
                <Popover.Positioner
                  data-overlay-interaction-root=""
                  anchor={popoverAnchor}
                  side={dayIndex < Math.ceil(days.length / 2) ? "right" : "left"}
                  align="start"
                  sideOffset={6}
                  collisionPadding={12}
                  className="isolate z-[300]"
                >
                  <Popover.Popup
                    data-overlay-interaction-root=""
                    data-testid={testId}
                    ref={bindPopover}
                    initialFocus={false}
                    finalFocus={false}
                    className={cn(
                      className,
                      "max-h-[var(--available-height)] overflow-y-auto overscroll-contain outline-none",
                    )}
                  >
                    {children}
                  </Popover.Popup>
                </Popover.Positioner>
              </Popover.Portal>
            </Popover.Root>
          ) : null}
        </>
      );
    if (popover.kind === "slot") {
      const slotDoctors = sortDoctorsForEstimateItem(doctors, selectedEstimateItem);
      const slotPreferredSpecialties = selectedEstimateItem?.specializationCode
        ? [
            selectedEstimateItem.specializationCode,
            ...preferredSpecialtyCodes.filter((code) => code !== selectedEstimateItem.specializationCode),
          ]
        : preferredSpecialtyCodes;
      const slotDuration = selectedEstimateItem?.durationMinutes ?? DEFAULT_VISIT_MINUTES;
      return frame(
        "order-visit-planner-choose",
        cn(shellBase, "lg:w-72"),
        <>
          <div className="font-semibold">
            {tx("Какой врач?", "Welcher Arzt?")}{" "}
            <span className="font-normal text-muted-foreground tabular-nums">
              {plannedDayLabel(day, lang)}, {minutesToTime(popover.start)}
            </span>
          </div>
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
                onClick={() => setSelectedEstimateKey(null)}
                className="inline-flex size-8 shrink-0 items-center justify-center rounded p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-6"
              >
                <X aria-hidden="true" className="size-3.5" />
              </button>
            </div>
          ) : null}
          {(() => {
            const existing = existingVisitAt(popover.date, popover.start, slotDuration, timedBusy);
            return existing ? (
              <p
                data-testid="order-visit-planner-choose-warning"
                className="rounded-md border border-amber-200 bg-amber-50 px-2 py-1.5 text-xs text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
              >
                {tx(
                  `Пересечётся с приёмом пациента ${existingVisitLabel(existing)}. После выбора сократите длительность или возьмите другое время.`,
                  `Überschneidet sich mit dem Termin des Patienten ${existingVisitLabel(existing)}. Danach Dauer kürzen oder andere Zeit wählen.`,
                )}
              </p>
            ) : null;
          })()}
          {slotDoctors.length > 0 ? (
            <div className="space-y-1">
              {slotDoctors.map(({ doctor, fromEstimate }) => (
                <button
                  key={doctorKeyOf(doctor)}
                  type="button"
                  data-testid="order-visit-planner-doctor"
                  onClick={() => placeDraft(doctor, popover.date, popover.start)}
                  className={cn(
                    "flex min-h-10 w-full items-center gap-2 rounded-lg border px-2 py-1.5 text-left hover:border-orange-400 hover:bg-orange-50 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0 dark:hover:bg-orange-950/30",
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
          ) : (
            <p className="text-xs text-muted-foreground">
              {tx("В заказе ещё нет врачей — добавьте:", "Noch keine Ärzte im Auftrag – hinzufügen:")}
            </p>
          )}
          <PlanningDoctorPicker
            lang={lang}
            stacked
            preferredSpecialtyCodes={slotPreferredSpecialties}
            onAdd={(doctor) => {
              onAddDoctor(doctor);
              placeDraft(doctor, popover.date, popover.start);
            }}
          />
          {!draftMode && onAddNonMedical ? (
            <div className="grid grid-cols-1 gap-1.5 border-t border-border/60 pt-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                data-testid="order-visit-planner-non-medical"
                className="min-h-9 w-full justify-center gap-1.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
                onClick={() => {
                  const slot = {
                    mode: "non_medical" as const,
                    date: popover.date,
                    timeStart: minutesToTime(popover.start),
                  };
                  setPopover(null);
                  onAddNonMedical(slot);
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
                  const slot = {
                    mode: "concierge" as const,
                    date: popover.date,
                    timeStart: minutesToTime(popover.start),
                  };
                  setPopover(null);
                  onAddNonMedical(slot);
                }}
              >
                <ConciergeBell aria-hidden="true" className="size-3.5" />
                {tx("Консьерж-услуга", "Concierge-Service")}
              </Button>
            </div>
          ) : null}
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="min-h-9 w-full pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
            onClick={() => setPopover(null)}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
        </>,
      );
    }
    if (!activeDraft || !activeSpan) return null;
    const activeEndDate = activeSpan.end_date;
    // A visit dated in the past or outside the order's period is warned, still
    // saved (QA T2-12); a stored visit kept on its day and end date is not warned again.
    const unchangedExistingVisit =
      popover.kind === "visit"
      && editingVisit
      && editingVisit.detail.date === activeDraft.date
      && (editingVisit.detail.end_date ?? null) === (activeEndDate ?? null);
    const editDateWarnings = unchangedExistingVisit
      ? []
      : buildVisitDateWarnings({
          status: popover.kind === "visit" && editingVisit ? editingVisit.detail.status : "planned",
          date: activeDraft.date,
          endDate: activeEndDate,
          orderPeriod,
        });
    const allDay = Boolean(activeDraft.allDay);
    // «Весь день» as in the appointment form: a new grid visit, or an existing
    // one outside a series.
    const allDayEditable =
      popover.kind === "draft" ||
      (popover.kind === "visit" && Boolean(editingVisit) && !editingVisit?.detail.recurrence_series_id);
    return frame(
      "order-visit-planner-editor",
      cn(
        shellBase,
        "max-w-[min(26rem,calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right)))] lg:w-[26rem] lg:max-w-[calc(100vw-2rem)]",
      ),
      <>
        <div>
          {popover.kind === "visit" ? (
            <NativeComboboxSelect
              aria-label={tx("Врач", "Arzt")}
              data-testid="order-visit-planner-editor-doctor"
              value={doctorKeyOf(activeDraft.doctor)}
              onChange={(event) => {
                const next = visitDoctorOptions.find((doctor) => doctorKeyOf(doctor) === event.target.value);
                if (!next) return;
                const filteredAdditional = (activeDraft.additionalDoctors ?? []).filter(
                  (item) => item.doctorId !== next.doctorId,
                );
                updateDraft(activeDraft.key, {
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
        {(() => {
          const activeDoctorIds = draftDoctorIds(activeDraft);
          const extraCandidates = doctors.filter(
            (doctor) => Boolean(doctor.doctorId) && !activeDoctorIds.includes(doctor.doctorId!),
          );
          const additionalDoctors = activeDraft.additionalDoctors ?? [];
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
                        onClick={() => extra.doctorId && removeAdditionalDoctor(activeDraft, extra.doctorId)}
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
                    const picked = extraCandidates.find((item) => doctorKeyOf(item) === event.target.value);
                    if (picked) addAdditionalDoctor(activeDraft, picked);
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
                  addAdditionalDoctor(activeDraft, picked);
                }}
              />
            </div>
          );
        })()}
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
            onChange={(event) => updateDraft(activeDraft.key, { title: event.target.value })}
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
              const picked = estimateItems.find((item) => item.key === event.target.value);
              if (!picked) return;
              // Visit titles use the German canonical name; also apply catalog duration when untouched.
              const nextPatch: Partial<DraftVisit> = { title: picked.visitTitle };
              if (!activeEndDate && picked.durationMinutes && activeDraft.duration === DEFAULT_VISIT_MINUTES) {
                nextPatch.duration = clampDraftDuration(activeDraft.start, picked.durationMinutes);
              }
              setEndTimeError(null);
              updateDraft(activeDraft.key, nextPatch);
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
        {allDayEditable ? (
          <AllDayToggle
            form={{ allDay }}
            disabled={visitSaving}
            onChange={(patch) => {
              const next = draftWithAllDay(
                activeDraft,
                Boolean(patch.allDay),
                popover.kind === "visit" && editingVisit ? draftFromVisit(editingVisit.detail) : null,
              );
              endDateRefusal.reset();
              setEndTimeError(null);
              updateDraft(activeDraft.key, next);
            }}
          />
        ) : null}
        {/* The durations are for a visit of one day; an end day sets the length itself. */}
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
                  setEndTimeError(null);
                  updateDraft(activeDraft.key, { duration: minutes });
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
                if (event.target.value) changeDraftStart(activeDraft, event.target.value, activeSpan.time_start);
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
                if (event.target.value) changeDraftStart(activeDraft, activeDraft.date, event.target.value);
              }}
              className="h-9 text-base text-foreground pointer-coarse:text-base lg:h-8 lg:text-[13px]"
            />
          </label>
          )}
          <label className="space-y-1 text-xs text-muted-foreground">
            <span className="block">{tx("Дата завершения", "Enddatum")}</span>
            {endDateRefusal.wrap(
              <Input
                // Each visit starts with its own field: nothing typed for another one stays in it.
                key={`end-date-${activeDraft.key}`}
                type="date"
                data-testid="order-visit-planner-end-date"
                {...appointmentEndDateBounds(activeDraft.date)}
                value={activeEndDate ?? activeDraft.date}
                aria-invalid={endDateRefusal.message ? true : undefined}
                onPickerValidation={endDateRefusal.onPickerValidation}
                onChange={(event) => changeDraftEnd(activeDraft, event.target.value, activeSpan.time_end)}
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
                // A half-typed time is no end yet: the visit keeps the one it has.
                if (event.target.value) changeDraftEndTime(activeDraft, event.target.value);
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
          <div
            role="status"
            data-testid="order-visit-planner-date-warnings"
            className="space-y-1"
          >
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
        <label className="flex min-h-9 items-center gap-2 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0">
          <input
            type="checkbox"
            checked={activeDraft.interpreterNeeded}
            onChange={(event) =>
              updateDraft(activeDraft.key, {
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
            onChange={(event) => updateDraft(activeDraft.key, { interpreterId: event.target.value })}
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
        {/* Two lines each: the whole text stays readable while typing (owner 2026-11-28). */}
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
            onChange={(event) => updateDraft(activeDraft.key, { patientPlanText: event.target.value.replace(/[\r\n]+/g, " ") })}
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
            onChange={(event) => updateDraft(activeDraft.key, { patientPreparationNote: event.target.value.replace(/[\r\n]+/g, " ") })}
            className={cn(
              appointmentTextareaControlClassName,
              "min-h-[3.25rem] resize-y text-base pointer-coarse:text-base lg:text-[13px]",
              fieldAudienceInputClass("patient"),
            )}
          />
        </div>
        {popover.kind === "visit" ? (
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
                onClick={() => setPopover(null)}
              >
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button
                type="button"
                size="sm"
                className="min-h-9 gap-1 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
                data-testid="order-visit-planner-editor-save"
                disabled={visitSaving}
                onClick={saveVisit}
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
            onClick={() => removeDraft(activeDraft.key)}
          >
            <Trash2 className="size-3.5" />
            {tx("Убрать", "Entfernen")}
          </Button>
          <Button
            type="button"
            size="sm"
            className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
            onClick={() => {
              // End date or end time was refused: the editor stays and says why
              // instead of closing over the visit's previous end.
              if (endDateRefusal.refused) endDateRefusal.show();
              else if (!endTimeError) setPopover(null);
            }}
          >
            {tx("Готово", "Fertig")}
          </Button>
        </div>
        )}
      </>,
    );
  };

  return (
    <div data-testid="order-visit-planner" data-mode={mode} className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <ol className="flex flex-wrap gap-1.5" data-testid="order-visit-planner-steps">
          {steps.map((label, index) => {
            const number = index + 1;
            const done = number < step;
            const current = number === step;
            // Step 3 is the action itself, next to the grid: nothing is saved before it (bug 77).
            if (number === 3 && current && !draftMode) {
              return (
                <li key={label} aria-current="step">
                  <Button
                    type="button"
                    size="sm"
                    className="h-7 gap-1.5 rounded-full bg-orange-500 px-2.5 text-xs text-white hover:bg-orange-600"
                    data-testid="order-visit-planner-create-step"
                    disabled={blocked}
                    onClick={createAll}
                  >
                    {saving || checking ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : (
                      <span className="grid size-5 place-items-center rounded-full bg-white/25 text-[11px] font-semibold">3</span>
                    )}
                    {tx(`Создать все приёмы (${drafts.length})`, `Alle Termine anlegen (${drafts.length})`)}
                  </Button>
                </li>
              );
            }
            return (
              <li
                key={label}
                aria-current={current ? "step" : undefined}
                className={cn(
                  "flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs",
                  current ? "border-orange-500 text-foreground" : "border-border/70 text-muted-foreground",
                )}
              >
                <span
                  className={cn(
                    "grid size-5 place-items-center rounded-full text-[11px] font-semibold",
                    done ? "bg-emerald-600 text-white" : current ? "bg-orange-500 text-white" : "bg-muted",
                  )}
                >
                  {done ? <Check className="size-3" /> : number}
                </span>
                {label}
              </li>
            );
          })}
        </ol>
        <span
          data-testid="order-visit-planner-legend"
          className="inline-flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground"
        >
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden="true" className="inline-block h-3 w-4 rounded-sm border border-slate-300 bg-white shadow-sm dark:border-slate-700 dark:bg-slate-900" />
            {tx("приём пациента", "Termin des Patienten")}
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden="true" className="inline-block h-3 w-4 rounded-sm border border-teal-300 bg-teal-50 shadow-sm dark:border-teal-800 dark:bg-teal-950/40" />
            {tx("немедицинский приём", "nicht-medizinischer Termin")}
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span
              aria-hidden="true"
              className="inline-block h-3 w-4 rounded-sm border border-border bg-card bg-[repeating-linear-gradient(135deg,var(--color-muted)_0_3px,transparent_3px_6px)]"
            />
            {tx("занято у врача или переводчика", "Arzt oder Dolmetscher belegt")}
          </span>
        </span>
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="outline"
            size="icon-sm"
            aria-label={tx("Предыдущая неделя", "Vorherige Woche")}
            onClick={() => setStartDay((day) => addDaysToDateKey(day, -GRID_DAY_COUNT))}
          >
            <ChevronLeft className="size-4" />
          </Button>
          <span className="px-1 text-center text-xs font-medium tabular-nums whitespace-nowrap" data-testid="order-visit-planner-range">
            {gridRangeLabel(days)}
          </span>
          <Button
            type="button"
            variant="outline"
            size="icon-sm"
            aria-label={tx("Следующая неделя", "Nächste Woche")}
            onClick={() => setStartDay((day) => addDaysToDateKey(day, GRID_DAY_COUNT))}
          >
            <ChevronRight className="size-4" />
          </Button>
        </div>
      </div>

      {estimateItems.length > 0 ? (
        <div
          data-testid="order-visit-planner-estimate"
          className="space-y-2 rounded-lg border border-border/70 bg-muted/20 px-3 py-2"
        >
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="inline-flex items-center gap-1.5 font-semibold text-foreground">
                <ClipboardList aria-hidden="true" className="size-3.5 text-muted-foreground" />
                {tx("По смете", "Aus dem Kostenvoranschlag")}
              </span>
              {pendingEstimateCount > 0 ? (
                <span
                  data-testid="order-visit-planner-estimate-summary"
                  className="rounded-full border border-amber-200 bg-amber-50/90 px-2 py-0.5 text-[11px] font-medium text-amber-800 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
                >
                  {tx(
                    `осталось ${pendingEstimateCount} из ${estimateItems.length}`,
                    `${pendingEstimateCount} von ${estimateItems.length} offen`,
                  )}
                </span>
              ) : (
                <span
                  data-testid="order-visit-planner-estimate-summary"
                  className="inline-flex items-center gap-1 text-[11px] font-medium text-muted-foreground"
                >
                  <Check aria-hidden="true" className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                  {tx(
                    `все ${estimateItems.length} в плане`,
                    `alle ${estimateItems.length} eingeplant`,
                  )}
                </span>
              )}
            </div>
            {selectedEstimateItem ? (
              <div className="flex items-center gap-1.5 text-[11px] text-foreground">
                <span>
                  {tx(
                    `Выбрано: «${selectedEstimateItem.label}» — кликните время в сетке`,
                    `Ausgewählt: «${selectedEstimateItem.label}» — Zeit im Raster anklicken`,
                  )}
                </span>
                <button
                  type="button"
                  data-testid="order-visit-planner-estimate-clear"
                  onClick={() => setSelectedEstimateKey(null)}
                  className="inline-flex items-center gap-0.5 rounded border border-border bg-background px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground hover:text-foreground"
                >
                  <X aria-hidden="true" className="size-3" />
                  {tx("Сбросить", "Aufheben")}
                </button>
              </div>
            ) : pendingEstimateCount > 0 ? (
              <span className="text-[11px] text-muted-foreground">
                {tx(
                  "Выберите услугу сметы и кликните время в сетке (или сразу время для приёма вне сметы)",
                  "Leistung wählen und Zeit im Raster anklicken (oder direkt Zeit für Termin außerhalb des KV)",
                )}
              </span>
            ) : null}
          </div>
          <div className="flex flex-wrap gap-1.5">
            {estimateItems.map((item) => {
              const selected = selectedEstimateKey === item.key;
              const isPending = item.state === "pending";
              const isDraft = item.state === "draft";
              return (
                <button
                  key={item.key}
                  type="button"
                  data-testid="order-visit-planner-estimate-item"
                  data-estimate-state={item.state}
                  aria-pressed={selected}
                  title={[
                    item.subtitle,
                    item.label,
                    item.durationMinutes ? visitDurationLabel(item.durationMinutes, de) : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  onClick={() => setSelectedEstimateKey(selected ? null : item.key)}
                  className={cn(
                    "inline-flex max-w-[24rem] items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    selected
                      ? "border-foreground bg-foreground text-background shadow-xs"
                      : isPending
                        ? "border-border bg-card text-foreground hover:border-foreground/45 hover:bg-background"
                        : isDraft
                          ? "border-orange-300/80 bg-orange-50/60 text-foreground hover:border-orange-400 dark:border-orange-900 dark:bg-orange-950/30"
                          : "border-border/60 bg-muted/40 text-muted-foreground hover:border-border hover:text-foreground",
                  )}
                >
                  {isPending ? (
                    <span
                      aria-hidden="true"
                      className={cn(
                        "size-1.5 shrink-0 rounded-full",
                        selected ? "bg-background" : "bg-amber-500",
                      )}
                    />
                  ) : isDraft ? (
                    <span
                      aria-hidden="true"
                      className={cn(
                        "size-1.5 shrink-0 rounded-full",
                        selected ? "bg-background" : "bg-orange-500",
                      )}
                    />
                  ) : (
                    <Check
                      aria-hidden="true"
                      className={cn(
                        "size-3 shrink-0",
                        selected ? "text-background" : "text-emerald-600/80 dark:text-emerald-400",
                      )}
                    />
                  )}
                  <span className="truncate font-medium">{item.label}</span>
                  {item.durationMinutes ? (
                    <span
                      className={cn(
                        "shrink-0 tabular-nums text-[11px]",
                        selected ? "text-background/80" : "text-muted-foreground",
                      )}
                    >
                      {visitDurationLabel(item.durationMinutes, de)}
                    </span>
                  ) : null}
                  {item.plannedCount > 1 ? (
                    <span
                      className={cn(
                        "shrink-0 tabular-nums text-[11px]",
                        selected ? "text-background/80" : "text-muted-foreground",
                      )}
                    >
                      ×{item.plannedCount}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </div>
        </div>
      ) : null}

      <div ref={gridScrollRef} className="max-h-[36rem] overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border/70">
        <div
          className="grid min-w-[40rem]"
          style={{ gridTemplateColumns: `3rem repeat(${days.length}, minmax(7rem, 1fr))` }}
        >
          {/* The hour column stays in view while the days scroll sideways (QA T2-25). */}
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
                      onClick={() => setPopover({ kind: "draft", key: draft.key, day })}
                      className={cn(
                        allDayChipClass,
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
                  const chipClass = allDayChipClass;
                  // A visit of this order opens in the grid's editor, as a timed one does.
                  const editId = slot.same_order && slot.id && editableVisitIds?.has(slot.id) ? slot.id : null;
                  if (editId) {
                    return (
                      <button
                        key={editId}
                        type="button"
                        data-testid="order-visit-planner-all-day"
                        title={[text, who].filter(Boolean).join(" · ")}
                        disabled={openingVisitId === editId}
                        onClick={() => openVisit(editId, day)}
                        className={cn(
                          chipClass,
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
                      className={cn(chipClass, "hover:underline")}
                    >
                      {text}
                    </StaffLink>
                  ) : (
                    <span
                      key={slot.id ?? index}
                      data-testid="order-visit-planner-all-day"
                      title={[text, who].filter(Boolean).join(" · ")}
                      className={chipClass}
                    >
                      {text}
                    </span>
                  );
                })}
              </div>
            );
          })}
          <div className="sticky left-0 z-10 bg-card" style={{ height: totalHeight }}>
            {slots.map((minutes, index) =>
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
          {days.map((day, dayIndex) => {
            const covered = coveredSlotStarts(day, timedBusy, timedDrafts);
            const taken = patientTakenSlotStarts(day, timedBusy);
            // Every visit that touches the day, with its part of it: one that
            // began the day before takes the morning, one that ends later the evening.
            const dayBusy = timedBusy.flatMap((slot, index) => {
              const segment = gridDaySegment(slot, day);
              return segment ? [{ slot, segment, id: `busy-${index}` }] : [];
            });
            const dayDrafts = timedDrafts.flatMap((draft) => {
              const span = draftSpan(draft);
              const segment = gridDaySegment(span, day);
              return segment ? [{ draft, span, segment }] : [];
            });
            // The patient's existing visits and the new ones share the column side by side.
            const lanes = layoutLanes([
              ...dayBusy
                .filter(({ slot, segment }) => !segment.edge && slot.scopes.includes("patient"))
                .map(({ id, segment }) => ({ id, start: segment.start, end: segment.end })),
              ...dayDrafts
                .filter(({ segment }) => !segment.edge)
                .map(({ draft, segment }) => ({ id: draft.key, start: segment.start, end: segment.end })),
            ]);
            const laneStyle = (id: string) => {
              const place = lanes.get(id);
              if (!place || place.lanes === 1) return { left: 2, right: 2 };
              return {
                left: `calc(${(place.lane * 100) / place.lanes}% + 2px)`,
                width: `calc(${100 / place.lanes}% - 4px)`,
              };
            };
            // Parts outside the visible hours: markers side by side at the column's edge.
            const edgeIds = { top: [] as string[], bottom: [] as string[] };
            for (const { id, segment } of dayBusy) if (segment.edge) edgeIds[segment.edge].push(id);
            for (const { draft, segment } of dayDrafts) if (segment.edge) edgeIds[segment.edge].push(draft.key);
            const edgeStyle = (id: string, edge: "top" | "bottom") => {
              const ids = edgeIds[edge];
              const share = 100 / ids.length;
              return {
                ...(edge === "top" ? { top: 1 } : { bottom: 1 }),
                height: EDGE_MARKER_PX,
                ...(ids.length === 1
                  ? { left: 2, right: 2 }
                  : { left: `calc(${ids.indexOf(id) * share}% + 2px)`, width: `calc(${share}% - 4px)` }),
              };
            };
            return (
            <div
              key={day}
              data-testid="order-visit-planner-day"
              data-date={day}
              className={cn("relative border-l border-border/70", popoverDate === day && "z-30")}
              style={{ height: totalHeight }}
            >
              {slots.map((minutes) => (
                <button
                  key={minutes}
                  type="button"
                  data-slot-time={minutesToTime(minutes)}
                  aria-label={`${plannedDayLabel(day, lang)} ${minutesToTime(minutes)} — ${
                    taken.has(minutes)
                      ? tx("пациент уже записан", "Patient schon gebucht")
                      : tx("добавить приём", "Termin hinzufügen")
                  }`}
                  aria-disabled={taken.has(minutes) || undefined}
                  onClick={() => {
                    // The patient cannot be at two visits: a taken slot offers nothing.
                    if (!saving && !taken.has(minutes)) setPopover({ kind: "slot", date: day, start: minutes });
                  }}
                  onDragOver={(event) => event.preventDefault()}
                  onDrop={(event) => onDrop(event, day, minutes)}
                  className={cn(
                    "group block w-full border-b border-border/40 text-left focus-visible:outline-none",
                    taken.has(minutes)
                      ? "cursor-not-allowed"
                      : "hover:bg-orange-50 focus-visible:bg-orange-50 dark:hover:bg-orange-950/30",
                    minutes % 60 === 30 && "border-dashed",
                    popover?.kind === "slot" &&
                      popover.date === day &&
                      popover.start === minutes &&
                      "bg-orange-100 dark:bg-orange-950/50",
                  )}
                  style={{ height: ROW_PX }}
                >
                  {covered.has(minutes) ? null : (
                    <span className="hidden pl-1.5 text-[11px] font-semibold text-orange-600 group-hover:inline group-focus-visible:inline">
                      + {selectedEstimateItem ? tx("из сметы", "aus KV") : tx("приём", "Termin")}
                    </span>
                  )}
                </button>
              ))}
              {dayBusy
                .map(({ slot, segment, id }) => {
                  const { start, end } = segment;
                  const own = slot.scopes.includes("patient");
                  // «10:00–11:00», or both days of taken time that ends on a later day.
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
                        style={edgeStyle(id, segment.edge)}
                      >
                        <span className={own ? undefined : "rounded-sm bg-card/90 px-0.5"}>
                          {edgeMarkerLabel(segment, lang)}
                        </span>
                      </div>
                    );
                  }
                  if (own) {
                    const who = [slot.doctor_name, slot.provider_name].filter(Boolean).join(" · ");
                    // A visit of this order still «Запланирован»: the clinic's
                    // confirmation is set on its card (owner 2026-11-28).
                    const visitId = slot.same_order && slot.id && plannedVisitIds?.has(slot.id) && onConfirmVisit ? slot.id : null;
                    // A click on the card opens the visit in the editor the grid
                    // creates visits with (owner 2026-11-30).
                    const editId =
                      slot.same_order && slot.id && editableVisitIds?.has(slot.id) ? slot.id : null;
                    const cancelId = editId && onCancelVisit ? editId : null;
                    const openThis = () => {
                      if (editId) openVisit(editId, day);
                    };
                    const existing = slot.same_order && slot.id ? existingById.get(slot.id) : undefined;
                    const isNonMedical = existing?.appointment_type === "non_medical";
                    const outsideQuote = Boolean(
                      existing?.outside_signed_quote && existing.status !== "cancelled",
                    );
                    const hiddenFromPatient = Boolean(
                      existing &&
                        existing.portal_released_at === null &&
                        existing.appointment_type !== "internal",
                    );
                    const detailHref =
                      !editId && appointmentsHref && slot.same_order && slot.id
                        ? `${appointmentsHref}&appointment=${encodeURIComponent(slot.id)}`
                        : null;
                    const cardTitle = slot.title ?? tx("Приём пациента", "Termin des Patienten");
                    const cardHeight = ((end - start) / GRID_STEP_MINUTES) * ROW_PX - 2;
                    // A card tall enough for a row of buttons names its actions;
                    // a short card keeps them as icons beside the time, one line
                    // of title and one line of marks.
                    const roomy = cardHeight >= 96;
                    const showWho = cardHeight >= 70;
                    const canAddToEstimate = Boolean(outsideQuote && onAddToEstimate && existing && "date" in existing);
                    const status = existing?.status ?? null;
                    const statusLabel = !slot.same_order
                      ? tx("Другой заказ", "Anderer Auftrag")
                      : status
                        ? visitStatusLabel(status, tx)
                        : tx("Уже записан", "Schon gebucht");
                    const chipClass = "inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap rounded border px-1 text-[10px] font-medium leading-[14px]";
                    const confirmButton = visitId ? (
                      <button
                        type="button"
                        data-testid="order-visit-planner-confirm"
                        aria-label={tx("Подтвердить приём", "Termin bestätigen")}
                        title={tx("Подтвердить приём", "Termin bestätigen")}
                        disabled={Boolean(confirmingVisitIds)}
                        onClick={(event) => {
                          event.stopPropagation();
                          onConfirmVisit?.(visitId);
                        }}
                        className={cn(
                          "pointer-events-auto inline-flex shrink-0 items-center justify-center gap-1 rounded border border-emerald-600 bg-white text-emerald-700 hover:bg-emerald-50 disabled:opacity-50 dark:bg-slate-900 dark:text-emerald-300",
                          roomy ? "h-5 min-w-5 px-1 text-[10px] font-medium" : "size-5",
                        )}
                      >
                        {confirmingVisitIds?.includes(visitId) ? (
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
                        disabled={Boolean(confirmingVisitIds)}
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
                        key={id}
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
                          popover?.kind === "visit" && popover.id === editId && "ring-2 ring-orange-500",
                          openingVisitId === editId && editId && "opacity-60",
                        )}
                        style={{
                          top: topOf(start) + 1,
                          height: cardHeight,
                          ...laneStyle(id),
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
                              chipClass,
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
                              className={cn(chipClass, !roomy && "hidden @[10rem]:inline-flex", "border-amber-200 bg-amber-100 text-amber-900 dark:border-amber-900 dark:bg-amber-950/70 dark:text-amber-200")}
                            >
                              {tx("Вне сметы", "Außerhalb KV")}
                            </span>
                          ) : null}
                          {hiddenFromPatient ? (
                            <span
                              data-testid="order-visit-planner-existing-hidden"
                              title={tx("Не видно пациенту", "Für Patienten nicht sichtbar")}
                              aria-label={tx("Не видно пациенту", "Für Patienten nicht sichtbar")}
                              className={cn(chipClass, !roomy && "hidden @[10rem]:inline-flex", "border-slate-200 bg-slate-50 text-slate-600 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300")}
                            >
                              <EyeOff aria-hidden="true" className="size-3 shrink-0" />
                              <span className={roomy ? "hidden @[10rem]:inline" : "hidden"}>{tx("Не видно пациенту", "Für Patienten nicht sichtbar")}</span>
                            </span>
                          ) : null}
                          {isNonMedical ? (
                            <span className={cn(chipClass, !roomy && "hidden @[10rem]:inline-flex", "border-teal-200 bg-teal-100 text-teal-800 dark:border-teal-800 dark:bg-teal-900/60 dark:text-teal-200")}>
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
                  }
                  const text = `${tx("Занято", "Belegt")}: ${scopesLabel(slot.scopes, lang)}`;
                  return (
                    <div
                      key={id}
                      data-testid="order-visit-planner-busy"
                      title={`${range} ${text}`}
                      className="pointer-events-none absolute inset-x-0.5 z-[1] overflow-hidden rounded border border-border bg-card bg-[repeating-linear-gradient(135deg,var(--color-muted)_0_6px,transparent_6px_10px)] px-1 text-[11px] leading-4 text-muted-foreground"
                      style={{ top: topOf(start) + 1, height: ((end - start) / GRID_STEP_MINUTES) * ROW_PX - 2 }}
                    >
                      <span className="rounded-sm bg-card/90 px-0.5">
                        {`${isMultiDayAppointment(slot) ? range : (slot.time_start ?? "")} ${text}`}
                      </span>
                    </div>
                  );
                })}
              {dayDrafts.map(({ draft, span, segment }) => {
                const multiDay = Boolean(span.end_date);
                const tone = cn(
                  toneOf(draft.doctor),
                  conflictText(draft) && "ring-2 ring-rose-500",
                  popover?.kind === "draft" && popover.key === draft.key && "ring-2 ring-orange-500",
                );
                // A visit of several days opens its editor next to the clicked day.
                const open = () =>
                  setPopover(multiDay ? { kind: "draft", key: draft.key, day } : { kind: "draft", key: draft.key });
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
                      style={edgeStyle(draft.key, segment.edge)}
                    >
                      {edgeMarkerLabel(segment, lang)}
                    </button>
                  );
                }
                return (
                  <button
                    key={draft.key}
                    type="button"
                    // The visit is moved by its first day; its later days follow.
                    draggable={!saving && segment.startsHere}
                    data-testid={segment.startsHere ? "order-visit-planner-draft" : "order-visit-planner-draft-part"}
                    title={multiDay ? `${draftSpanLabel(draft)} ${draftDoctorsLabel(draft)}` : undefined}
                    onDragStart={() => {
                      if (!saving && segment.startsHere) dragRef.current = { kind: "draft", key: draft.key };
                    }}
                    onClick={() => {
                      if (!saving) open();
                    }}
                    className={cn(
                      "absolute z-[5] overflow-hidden rounded border px-1 text-left text-[11px] leading-4 text-foreground",
                      tone,
                    )}
                    style={{
                      top: topOf(segment.start) + 1,
                      height: ((segment.end - segment.start) / GRID_STEP_MINUTES) * ROW_PX - 2,
                      ...laneStyle(draft.key),
                    }}
                  >
                    <span className="font-semibold tabular-nums">
                      {multiDay ? draftSpanLabel(draft) : minutesToTime(draft.start)}
                    </span>{" "}
                    {draftDoctorsLabel(draft)}
                    {draft.title && draft.title !== doctorName(draft.doctor) ? ` · ${draft.title}` : ""}
                    {draft.interpreterNeeded ? ` · ${tx("переводчик", "Dolmetscher")}` : ""}
                  </button>
                );
              })}
              {renderPopover(day, dayIndex)}
            </div>
            );
          })}
        </div>
      </div>

      {/* The list of visits not created yet; «План пуст» only without any visit. */}
      {sortedDrafts.length === 0 && hasOrderVisits ? null : (
      <div data-testid="order-visit-planner-plan" className="overflow-hidden rounded-lg border border-border/70">
        {sortedDrafts.length === 0 ? (
          <p className="px-3 py-2.5 text-xs text-muted-foreground">
            {tx("План пуст", "Plan ist leer")}
          </p>
        ) : (
          <>
            <ul className="divide-y divide-border/60 md:hidden">
              {sortedDrafts.map((draft) => {
                const problem = conflictText(draft);
                const interpreterText = draft.interpreterNeeded
                  ? (draft.interpreterId ? interpreterNameById.get(draft.interpreterId) : null) ||
                    tx("нужен", "benötigt")
                  : "—";
                return (
                  <li key={draft.key}>
                    <button
                      type="button"
                      data-testid="order-visit-planner-plan-card"
                      onClick={() => {
                        if (!days.includes(draft.date)) setStartDay(draft.date);
                        setPopover({ kind: "draft", key: draft.key });
                      }}
                      className="flex min-h-11 w-full flex-col gap-1.5 px-3 py-2.5 text-left text-[13px] transition-colors hover:bg-muted/30"
                    >
                      <div className="flex flex-wrap items-baseline justify-between gap-2">
                        <span className="font-semibold text-foreground">{plannedDayLabel(draft.date, lang)}</span>
                        <span className="font-mono text-xs tabular-nums text-muted-foreground">{draftWhenLabel(draft)}</span>
                      </div>
                      <div className="min-w-0 break-words font-medium text-foreground">
                        {draftDoctorsLabel(draft)}
                        {/* A title that is the clinic's name is not repeated («X · X», QA T2-28). */}
                        {draft.title && draft.title !== draftDoctorsLabel(draft) ? <span className="font-normal text-muted-foreground"> · {draft.title}</span> : null}
                      </div>
                      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                        <span className="text-muted-foreground">
                          {tx("Переводчик", "Dolmetscher")}: <span className="text-foreground">{interpreterText}</span>
                        </span>
                        <span title={problem?.title}>
                          {problem ? (
                            <span className="inline-flex items-center gap-1 text-rose-700 dark:text-rose-400">
                              <TriangleAlert className="size-3.5 shrink-0" />
                              <span className="break-words">{problem.text}</span>
                            </span>
                          ) : (
                            <Check className="size-4 text-emerald-600" aria-label={tx("без накладок", "keine Überschneidung")} />
                          )}
                        </span>
                      </div>
                    </button>
                  </li>
                );
              })}
            </ul>
            <div className="hidden overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] md:block">
              <table className="w-full min-w-[40rem] text-[13px]">
                <thead className="bg-muted/40 text-left text-[11px] uppercase tracking-wide text-muted-foreground">
                  <tr>
                    <th className="px-3 py-1.5 font-semibold">{tx("День", "Tag")}</th>
                    <th className="px-3 py-1.5 font-semibold">{tx("Время", "Zeit")}</th>
                    <th className="px-3 py-1.5 font-semibold">{tx("Врач", "Arzt")}</th>
                    <th className="px-3 py-1.5 font-semibold">{tx("Название", "Bezeichnung")}</th>
                    <th className="px-3 py-1.5 font-semibold">{tx("Переводчик", "Dolmetscher")}</th>
                    <th className="px-3 py-1.5 font-semibold" />
                  </tr>
                </thead>
                <tbody>
                  {sortedDrafts.map((draft) => {
                    const problem = conflictText(draft);
                    return (
                      <tr
                        key={draft.key}
                        data-testid="order-visit-planner-plan-row"
                        tabIndex={0}
                        onClick={() => {
                          if (!days.includes(draft.date)) setStartDay(draft.date);
                          setPopover({ kind: "draft", key: draft.key });
                        }}
                        onKeyDown={(event) => {
                          if (event.key === "Enter" || event.key === " ") {
                            event.preventDefault();
                            if (!days.includes(draft.date)) setStartDay(draft.date);
                            setPopover({ kind: "draft", key: draft.key });
                          }
                        }}
                        className="cursor-pointer border-t border-border/60 hover:bg-muted/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                      >
                        <td className="px-3 py-1.5">{plannedDayLabel(draft.date, lang)}</td>
                        <td className="px-3 py-1.5 tabular-nums">{draftWhenLabel(draft)}</td>
                        <td className="px-3 py-1.5">{draftDoctorsLabel(draft)}</td>
                        <td className="px-3 py-1.5">{draft.title || "—"}</td>
                        <td className="px-3 py-1.5">
                          {draft.interpreterNeeded
                            ? (draft.interpreterId ? interpreterNameById.get(draft.interpreterId) : null) ||
                              tx("нужен", "benötigt")
                            : "—"}
                        </td>
                        <td className="px-3 py-1.5 text-xs" title={problem?.title}>
                          {problem ? (
                            <span className="inline-flex items-center gap-1 text-rose-700 dark:text-rose-400">
                              <TriangleAlert className="size-3.5" />
                              {problem.text}
                            </span>
                          ) : (
                            <Check className="size-4 text-emerald-600" aria-label={tx("без накладок", "keine Überschneidung")} />
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </>
        )}
      </div>
      )}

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

      <div
        data-testid="order-visit-planner-footer"
        className={cn(
          "flex flex-wrap items-center justify-between gap-3",
          drafts.length > 0 && "rounded-lg border border-orange-300 px-3 py-2",
        )}
      >
        <div className="min-w-0 flex-1 text-xs" data-testid="order-visit-planner-conflicts" aria-live="polite">
          {conflictCount > 0 ? (
            <span className="text-rose-700 dark:text-rose-400">
              {tx(
                `Накладки: ${conflictCount}. Перетащите блок или измените время.`,
                `Überschneidungen: ${conflictCount}. Block verschieben oder Zeit ändern.`,
              )}
            </span>
          ) : drafts.length > 0 && !checking ? (
            <span className="text-emerald-700 dark:text-emerald-400">{tx("Накладок нет", "Keine Überschneidungen")}</span>
          ) : null}
          {missingTitle ? (
            <span className="ml-2 text-rose-700">{tx("У приёма нет названия", "Ein Termin hat keine Bezeichnung")}</span>
          ) : null}
        </div>
        {!draftMode && drafts.length > 0 ? (
          <OrderBudgetLine
            budget={budget}
            lang={de ? "de" : "ru"}
            deltaGross={(loaded) => plannedVisitsDeltaGross(loaded, drafts.length)}
            testId="order-visit-planner-budget"
          />
        ) : null}
        <div className="flex flex-wrap items-center gap-2">
          {drafts.length > 0 ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-9"
              disabled={saving}
              onClick={() => {
                userEditedRef.current = true;
                clearServerVisitDraftsIfLoaded();
                setDrafts([]);
                setPopover(null);
              }}
            >
              {tx("Очистить", "Leeren")}
            </Button>
          ) : null}
          {draftMode ? (
            <Button
              type="button"
              className="h-9 gap-1.5"
              data-testid="order-visit-planner-save-draft"
              disabled={!draftDirty || missingTitle || saving}
              onClick={saveDraft}
            >
              {saving ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {tx(`Сохранить черновик (${drafts.length})`, `Entwurf speichern (${drafts.length})`)}
            </Button>
          ) : (
            <Button
              type="button"
              className="h-9 gap-1.5"
              data-testid="order-visit-planner-create"
              disabled={blocked}
              onClick={createAll}
            >
              {saving || checking ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {tx(`Создать все приёмы (${drafts.length})`, `Alle Termine anlegen (${drafts.length})`)}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
