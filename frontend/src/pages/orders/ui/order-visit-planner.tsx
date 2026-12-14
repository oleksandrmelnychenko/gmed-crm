import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type SetStateAction } from "react";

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
  batchFailureText,
  batchPayload,
  browserPlannerStore,
  buildPlannerEstimateItems,
  busyDateWindows,
  conflictDetailText,
  currentPlannerDraftKey,
  dedupeBusySlots,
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
  gridSlots,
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
import { PlannerVisitEditorPopover } from "./visit-planner/planner-visit-editor-popover";
import {
  DEFAULT_SCROLL_MINUTES,
  DOCTOR_SWATCHES,
  DOCTOR_TONES,
  DRY_RUN_DELAY_MS,
  failuresOf,
  INTERPRETER_META_TTL_MS,
  mapFailuresByKey,
  ROW_PX,
  type ConflictDisplay,
  type DragPayload,
  type OrderVisitPlannerProps,
  type PlannerPopoverState,
} from "./visit-planner/types";

export type { PlannerWorkType };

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
  const storageKey = draftMode ? null : currentPlannerDraftKey(orderId);
  const [restoredDrafts] = useState<DraftVisit[]>(() =>
    storageKey ? readStoredPlannerDrafts(browserPlannerStore(), storageKey) : [],
  );
  const [startDay, setStartDayState] = useState(
    () => restoredDrafts.map((draft) => draft.date).sort()[0] ?? firstDay ?? appDateKey(),
  );
  const followFirstDayRef = useRef(restoredDrafts.length === 0);
  const setStartDay = (value: SetStateAction<string>) => {
    followFirstDayRef.current = false;
    setStartDayState(value);
  };
  const [drafts, setDrafts] = useState<DraftVisit[]>(restoredDrafts);
  const [selectedEstimateKey, setSelectedEstimateKey] = useState<string | null>(null);
  const budget = useOrderBudget(draftMode ? null : orderId);
  const [popover, setPopover] = useState<PlannerPopoverState>(null);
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
  const popoverElement = useRef<HTMLDivElement | null>(null);
  const bindPopover = useCallback((element: HTMLDivElement | null) => {
    popoverElement.current = element;
  }, []);
  const isMobile = useIsMobile();
  const [popoverAnchor, setPopoverAnchor] = useState<HTMLElement | null>(null);
  const bindPopoverAnchor = useCallback((element: HTMLElement | null) => {
    setPopoverAnchor(element);
    element?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, []);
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
  const [savedDraft, setSavedDraft] = useState(() => JSON.stringify(draftSavePayload([])));
  const nextKey = useRef<number | null>(null);
  const savingRef = useRef(false);
  const userEditedRef = useRef(false);
  const serverDraftLoadedRef = useRef(false);
  const onAddDoctorRef = useRef(onAddDoctor);
  const onPendingChangeRef = useRef(onPendingChange);
  const knownDoctorKeys = useRef(new Set<string>());
  useLayoutEffect(() => {
    onAddDoctorRef.current = onAddDoctor;
    onPendingChangeRef.current = onPendingChange;
    knownDoctorKeys.current = new Set(doctors.map(doctorKeyOf));
  }, [onAddDoctor, onPendingChange, doctors]);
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
    if (restoredDrafts.length > 0) addMissingDoctors(restoredDrafts);
  }, [restoredDrafts, addMissingDoctors]);

  useEffect(() => {
    if (!storageKey) return;
    writeStoredPlannerDrafts(browserPlannerStore(), storageKey, drafts);
    onPendingChangeRef.current?.(drafts.length);
  }, [drafts, storageKey]);

  useEffect(() => {
    let cancelled = false;
    apiFetch<{ items: SavedVisitDraft[] }>(`/orders/${orderId}/visit-drafts`)
      .then((result) => {
        if (cancelled || !Array.isArray(result?.items) || result.items.length === 0) return;
        serverDraftLoadedRef.current = true;
        setDraftInterpreterNames(savedDraftInterpreterNames(result.items));
        if (restoredDrafts.length > 0 || userEditedRef.current) return;
        const restored = draftsFromSaved(result.items);
        setDrafts(restored);
        setSavedDraft(JSON.stringify(draftSavePayload(restored)));
        addMissingDoctors(restored);
        if (restored[0]) setStartDay(restored.map((draft) => draft.date).sort()[0]);
      })
      .catch(() => {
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
      });
    return () => {
      cancelled = true;
    };
  }, []);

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

  useEffect(() => {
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
  useLayoutEffect(() => {
    onDraftDirtyChangeRef.current = onDraftDirtyChange;
  }, [onDraftDirtyChange]);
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
    if (nextKey.current === null) {
      nextKey.current = nextDraftNumber(restoredDrafts);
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
    const willBeEmpty = drafts.every((draft) => draft.key === key);
    setDrafts((current) => current.filter((draft) => draft.key !== key));
    if (willBeEmpty) clearServerVisitDraftsIfLoaded();
    setPopover(null);
  };
  const endDateRefusal = useEndDateRefusal(lang);
  const endDateRefusalRef = useRef(endDateRefusal);
  useLayoutEffect(() => {
    endDateRefusalRef.current = endDateRefusal;
  }, [endDateRefusal]);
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
  const editedDraftKey =
    popover?.kind === "draft" ? popover.key : popover?.kind === "visit" ? visitDraftKey(popover.id) : null;
  useEffect(() => {
    endDateRefusalRef.current.reset();
    setEndTimeError(null);
  }, [editedDraftKey]);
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
    if (followFirstDayRef.current && !hasOrderVisits && firstDay) setStartDayState(firstDay);
  }, [firstDay, hasOrderVisits]);

  useEffect(() => {
    if (!popover) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (popoverElement.current?.querySelector('[aria-expanded="true"]')) return;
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
  const onStartDrag = (key: string) => {
    dragRef.current = { kind: "draft", key };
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
  const conflictText = (draft: DraftVisit): ConflictDisplay | null => {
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
  const timedDrafts = drafts.filter((draft) => !draft.allDay);
  const allDayDrafts = drafts.filter((draft) => draft.allDay);

  const totalHeight = slots.length * ROW_PX;
  const toneOf = (doctor: PlanningDoctor) =>
    DOCTOR_TONES[(doctorIndex.get(doctorKeyOf(doctor)) ?? 0) % DOCTOR_TONES.length];
  const swatchOf = (doctor: PlanningDoctor) =>
    DOCTOR_SWATCHES[(doctorIndex.get(doctorKeyOf(doctor)) ?? 0) % DOCTOR_SWATCHES.length];

  const step = drafts.length > 0 ? 3 : popover?.kind === "slot" ? 2 : 1;

  const activeDraft =
    popover?.kind === "draft"
      ? drafts.find((draft) => draft.key === popover.key) ?? null
      : popover?.kind === "visit" && editingVisit?.draft.key === visitDraftKey(popover.id)
        ? editingVisit.draft
        : null;
  const activeSpan = activeDraft ? draftSpan(activeDraft) : null;
  const visitDoctorOptions =
    popover?.kind === "visit" && activeDraft
      ? [
          activeDraft.doctor,
          ...doctors.filter((doctor) => doctorKeyOf(doctor) !== doctorKeyOf(activeDraft.doctor)),
        ]
      : [];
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
  const popoverInHeader =
    (popover?.kind === "visit" && Boolean(editingVisit?.detail.all_day)) ||
    (popover?.kind === "draft" && Boolean(activeDraft?.allDay));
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
    if (!keptId || !keptName || base.some((option) => option.id === keptId)) return base;
    return [...base, { id: keptId, name: keptName, role: "", assignable: false }];
  })();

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
      onClose: () => setPopover(null),
    };
    if (popover.kind === "slot") {
      return (
        <PlannerSlotPopover
          {...sharedFrameProps}
          day={day}
          slotDate={popover.date}
          slotStart={popover.start}
          lang={lang}
          draftMode={draftMode}
          doctors={doctors}
          preferredSpecialtyCodes={preferredSpecialtyCodes}
          selectedEstimateItem={selectedEstimateItem}
          timedBusy={timedBusy}
          swatchOf={swatchOf}
          onClearEstimate={() => setSelectedEstimateKey(null)}
          onPlaceDraft={(doctor, date, start) => placeDraft(doctor, date, start)}
          onAddDoctor={onAddDoctor}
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
        onClearEndTimeError={() => setEndTimeError(null)}
        onRemoveDraft={removeDraft}
        onSaveVisit={saveVisit}
      />
    );
  };

  return (
    <div data-testid="order-visit-planner" data-mode={mode} className="space-y-3">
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
        onPrevWeek={() => setStartDay((day) => addDaysToDateKey(day, -GRID_DAY_COUNT))}
        onNextWeek={() => setStartDay((day) => addDaysToDateKey(day, GRID_DAY_COUNT))}
      />

      <PlannerEstimateBar
        lang={lang}
        estimateItems={estimateItems}
        selectedEstimateItem={selectedEstimateItem}
        selectedEstimateKey={selectedEstimateKey}
        pendingEstimateCount={pendingEstimateCount}
        onSelectEstimateKey={setSelectedEstimateKey}
      />

      <div ref={gridScrollRef} className="max-h-[36rem] overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border/70">
        <div
          className="grid min-w-[40rem]"
          style={{ gridTemplateColumns: `3rem repeat(${days.length}, minmax(7rem, 1fr))` }}
        >
          <PlannerDayHeaders
            days={days}
            lang={lang}
            allDayBusy={allDayBusy}
            allDayDrafts={allDayDrafts}
            popover={popover}
            popoverInHeader={popoverInHeader}
            popoverDate={popoverDate}
            saving={saving}
            openingVisitId={openingVisitId}
            appointmentsHref={appointmentsHref}
            editableVisitIds={editableVisitIds}
            bindPopoverAnchor={bindPopoverAnchor}
            conflictText={conflictText}
            onSelectDraft={(key, day) => setPopover({ kind: "draft", key, day })}
            onOpenVisit={openVisit}
          />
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
          {days.map((day, dayIndex) => (
            <PlannerDayColumn
              key={day}
              day={day}
              lang={lang}
              slots={slots}
              totalHeight={totalHeight}
              timedBusy={timedBusy}
              timedDrafts={timedDrafts}
              existingById={existingById}
              popover={popover}
              popoverDate={popoverDate}
              selectedEstimateItem={selectedEstimateItem}
              saving={saving}
              openingVisitId={openingVisitId}
              appointmentsHref={appointmentsHref}
              plannedVisitIds={plannedVisitIds}
              confirmingVisitIds={confirmingVisitIds}
              editableVisitIds={editableVisitIds}
              toneOf={toneOf}
              conflictText={conflictText}
              onSlotClick={(date, start) => setPopover({ kind: "slot", date, start })}
              onDrop={onDrop}
              onStartDrag={onStartDrag}
              onOpenDraft={(key, clickedDay) =>
                setPopover(clickedDay ? { kind: "draft", key, day: clickedDay } : { kind: "draft", key })
              }
              onOpenVisit={openVisit}
              onConfirmVisit={onConfirmVisit}
              onCancelVisit={onCancelVisit}
              onAddToEstimate={onAddToEstimate}
              popoverNode={renderDayPopover(day, dayIndex)}
            />
          ))}
        </div>
      </div>

      <PlannerDraftList
        lang={lang}
        sortedDrafts={sortedDrafts}
        hasOrderVisits={hasOrderVisits}
        interpreterNameById={interpreterNameById}
        conflictText={conflictText}
        onSelectDraft={(draft) => {
          if (!days.includes(draft.date)) setStartDay(draft.date);
          setPopover({ kind: "draft", key: draft.key });
        }}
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
        onClear={() => {
          userEditedRef.current = true;
          clearServerVisitDraftsIfLoaded();
          setDrafts([]);
          setPopover(null);
        }}
        onSaveDraft={saveDraft}
        onCreateAll={createAll}
      />
    </div>
  );
}
