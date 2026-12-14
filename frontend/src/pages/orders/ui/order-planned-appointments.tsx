import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CalendarDays, Check, Clock3, EyeOff, Info, LayoutGrid, List, LoaderCircle, Pencil, TriangleAlert, X } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { buttonVariants } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { StaffLink } from "@/components/staff-link";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { updateAppointmentStatus } from "@/pages/appointments/data/appointment-mutations";

import {
  groupAppointmentsByDay,
  groupAppointmentsByDoctor,
  isShownToPatient,
  planningDoctorsFromCareTeam,
  plannedDayLabel,
  plannedTimeLabel,
  unreleasedPlanCount,
  type PlanningDoctor,
} from "../model/order-planned-appointments";
import {
  ORDER_APPOINTMENT_STATUS,
  localizePipelineAppointments,
  type OrderPipeline,
  type OrderPipelineAppointment,
  type OrderPipelineCareTeamMember,
  type OrderPipelineEstimateService,
} from "../model/order-pipeline";
import { storedPlannerDraftCount } from "../model/order-visit-planner";
import type { PlannerWorkType } from "./order-visit-planner";
import { appDateKey } from "@/lib/app-time-zone";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { formatCount } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";

const OrderVisitEditSheet = lazy(() => import("./order-visit-edit-sheet"));
const OrderVisitPlanner = lazy(() =>
  import("./order-visit-planner").then((module) => ({
    default: module.OrderVisitPlanner,
  })),
);

const EMPTY_PLANNING_DOCTORS: PlanningDoctor[] = [];
const EMPTY_SPECIALTY_CODES: string[] = [];
const EMPTY_WORK_TYPES: PlannerWorkType[] = [];
const EMPTY_ESTIMATE_SERVICES: OrderPipelineEstimateService[] = [];
const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

type OrderPlannedAppointmentsProps = {
  orderId: string;
  lang: string;
  reloadNonce: number;
  appointmentsHref: string;
  canReleasePlan?: boolean;
  canPlan?: boolean;
  canDraft?: boolean;
  createPaused?: boolean;
  leadId?: string | null;
  patientId?: string | null;
  onChanged?: () => void;
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
  showReleaseButton?: boolean;
  onPortalStateChange?: (state: { unreleased: number; pendingDrafts: number }) => void;
  onAddNonMedical?: (seed: { mode: "non_medical" | "concierge"; date: string; timeStart: string }) => void;
  onEditNonMedical?: (appointmentId: string) => void;
  programStart?: string | null;
  programEnd?: string | null;
};

type GroupBy = "grid" | "day";

const rowIconButtonClassName =
  "inline-flex size-6 items-center justify-center rounded-md border border-border bg-background text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";

type PlanReleaseButtonProps = {
  count: number;
  busy: boolean;
  lang: string;
  onRelease: () => void;
  pendingDrafts?: number;
  onShowDrafts?: () => void;
};

export function PlanReleaseButton({
  count,
  busy,
  lang,
  onRelease,
  pendingDrafts = 0,
  onShowDrafts,
}: PlanReleaseButtonProps) {
  if (count <= 0 && pendingDrafts <= 0) return null;
  const label = lang === "de" ? "Plan dem Patienten zeigen" : "Показать план пациенту";
  const held = pendingDrafts > 0;
  return (
    <>
      {held ? (
        <button
          type="button"
          data-testid="order-plan-release-blocker"
          onClick={onShowDrafts}
          className="inline-flex items-center gap-1 rounded-md border border-rose-200 bg-rose-50 px-2 py-1 text-xs font-medium text-rose-800 hover:bg-rose-100 dark:border-rose-900 dark:bg-rose-950/40 dark:text-rose-200"
        >
          <TriangleAlert aria-hidden="true" className="size-3.5" />
          {lang === "de"
            ? `Erst Termine anlegen (${pendingDrafts})`
            : `Сначала создайте приёмы (${pendingDrafts})`}
        </button>
      ) : null}
      <button
        type="button"
        data-testid="order-plan-release"
        disabled={busy || held}
        onClick={onRelease}
        data-slot="button"
        data-variant="outline"
        data-size="sm"
        className={buttonVariants({
          variant: "outline",
          size: "sm",
          className:
            "border-foreground bg-foreground text-background hover:bg-foreground/90 hover:text-background disabled:border-border disabled:bg-muted disabled:text-muted-foreground",
        })}
      >
        {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
        {count > 0 ? `${label} (${count})` : label}
      </button>
    </>
  );
}

export function outsideQuoteWhy(lang: string) {
  return lang === "de"
    ? "Der Patient hat einen KV ohne diesen Arzt unterschrieben: nach dem Termin entsteht eine Rechnungszeile über die unterschriebene Summe hinaus. In den KV aufnehmen und die neue Version unterschreiben lassen."
    : "Клиент подписал смету без этого врача: после приёма появится строка счёта сверх подписанной суммы. Добавьте врача в смету и дайте подписать новую версию.";
}

export function OutsideQuoteWarning({
  lang,
  compact = false,
  onAdd,
}: {
  lang: string;
  compact?: boolean;
  onAdd?: () => void;
}) {
  const addLabel = lang === "de" ? "In den KV aufnehmen" : "Добавить в смету";
  const addButton = onAdd ? (
    <button
      type="button"
      data-testid="order-planned-appointment-add-to-estimate"
      onClick={onAdd}
      className="shrink-0 rounded-md border border-amber-300 bg-white px-2 py-0.5 text-[11px] font-semibold text-amber-900 hover:bg-amber-100 dark:bg-amber-950/40 dark:text-amber-100"
    >
      {addLabel}
    </button>
  ) : null;
  if (compact) {
    return (
      <span
        data-testid="order-planned-appointment-outside-quote"
        title={outsideQuoteWhy(lang)}
        className="mt-1.5 inline-flex items-center gap-1.5 rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-900"
      >
        <Info aria-hidden="true" className="size-3" />
        {lang === "de" ? "außerhalb des KV" : "вне сметы"}
        {addButton}
      </span>
    );
  }
  return (
    <div
      data-testid="order-planned-appointment-outside-quote"
      title={outsideQuoteWhy(lang)}
      className="mt-2 flex flex-wrap items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 text-xs leading-5 text-amber-900"
    >
      <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
      <span className="min-w-0 flex-1">
      {lang === "de"
        ? "Arzt nicht im unterschriebenen KV – beim Abschluss des Termins entsteht eine neue Rechnungszeile"
        : "Врача нет в подписанном КВ — при завершении приёма появится новая строка счёта"}</span>
      {addButton}
    </div>
  );
}

export function HiddenFromPatientMarker({ lang }: { lang: string }) {
  return (
    <span
      data-testid="order-planned-appointment-hidden"
      className="inline-flex items-center gap-1 rounded-full border border-border/70 px-1.5 py-px text-[10px] font-medium text-muted-foreground"
    >
      <EyeOff aria-hidden="true" className="size-3" />
      {lang === "de" ? "für Patienten nicht sichtbar" : "не видно пациенту"}
    </span>
  );
}

export function OrderPlannedAppointments({
  orderId,
  lang,
  reloadNonce,
  appointmentsHref,
  canReleasePlan = false,
  canPlan = false,
  canDraft = false,
  createPaused = false,
  leadId = null,
  patientId = null,
  onChanged,
  onAddToEstimate,
  showReleaseButton = true,
  onPortalStateChange,
  onAddNonMedical,
  onEditNonMedical,
  programStart = null,
  programEnd = null,
}: OrderPlannedAppointmentsProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const planning = canPlan && Boolean(patientId);
  const drafting = canDraft && !planning;
  const gridAllowed = (planning || drafting) && !createPaused;
  const [groupBy, setGroupBy] = useState<GroupBy>(gridAllowed ? "grid" : "day");
  const effectiveGroupBy: GroupBy =
    gridAllowed ? groupBy : groupBy === "grid" ? "day" : groupBy;
  const [loaded, setLoaded] = useState<{
    orderId: string;
    items: OrderPipelineAppointment[];
    careTeam: OrderPipelineCareTeamMember[];
    workTypes: PlannerWorkType[];
    estimateServices: OrderPipelineEstimateService[];
  } | null>(null);
  const [addedDoctors, setAddedDoctors] = useState<{
    orderId: string;
    doctors: PlanningDoctor[];
  }>({ orderId, doctors: [] });
  const [entryNoticeState, setEntryNoticeState] = useState<{
    orderId: string;
    text: string;
  } | null>(null);
  const entryNotice = entryNoticeState?.orderId === orderId ? entryNoticeState.text : "";
  const [loadErrorState, setLoadErrorState] = useState<{
    key: string;
    message: string;
  } | null>(null);
  const [actionErrorState, setActionErrorState] = useState<{
    orderId: string;
    message: string;
  } | null>(null);
  const actionError = actionErrorState?.orderId === orderId ? actionErrorState.message : null;
  const [releaseNonce, setReleaseNonce] = useState(0);
  const loadKey = `${orderId}:${reloadNonce}:${releaseNonce}`;
  const loadError = loadErrorState?.key === loadKey ? loadErrorState.message : null;
  const [releasing, setReleasing] = useState(false);
  const [confirmRelease, setConfirmRelease] = useState(false);
  const draftDirtyRef = useRef<{ orderId: string; dirty: boolean }>({ orderId, dirty: false });
  const handleDraftDirtyChange = useCallback(
    (dirty: boolean) => {
      draftDirtyRef.current = { orderId, dirty };
    },
    [orderId],
  );
  const [pendingViewSwitchState, setPendingViewSwitchState] = useState<{
    orderId: string;
    target: GroupBy;
  } | null>(null);
  const pendingViewSwitch =
    pendingViewSwitchState?.orderId === orderId ? pendingViewSwitchState.target : null;
  const releasingRef = useRef(false);
  const [pending, setPending] = useState<{ orderId: string; count: number } | null>(null);
  const pendingDrafts = planning
    ? pending?.orderId === orderId
      ? pending.count
      : storedPlannerDraftCount(orderId)
    : 0;
  const onPortalStateChangeRef = useRef(onPortalStateChange);
  const pendingDraftsRef = useRef(pendingDrafts);
  useEffect(() => {
    onPortalStateChangeRef.current = onPortalStateChange;
    pendingDraftsRef.current = pendingDrafts;
  }, [onPortalStateChange, pendingDrafts]);

  const releasePlan = () => {
    setConfirmRelease(false);
    if (releasingRef.current || pendingDrafts > 0) return;
    releasingRef.current = true;
    setReleasing(true);
    setActionErrorState(null);
    apiFetch(`/orders/${orderId}/appointments/release-to-portal`, { method: "POST" })
      .then(() => {
        setReleaseNonce((value) => value + 1);
        onChanged?.();
      })
      .catch((reason: unknown) => {
        setActionErrorState({
          orderId,
          message: reason instanceof Error ? reason.message : String(reason),
        });
      })
      .finally(() => {
        releasingRef.current = false;
        setReleasing(false);
      });
  };

  useEffect(() => {
    const controller = new AbortController();
    apiFetch<OrderPipeline>(`/orders/${orderId}/pipeline`, { signal: controller.signal })
      .then((pipeline) => {
        if (controller.signal.aborted) return;
        const localized = localizePipelineAppointments(pipeline).appointments;
        setLoaded({
          orderId,
          items: localized,
          careTeam: pipeline.care_team ?? [],
          workTypes: pipeline.medical?.visible ? (pipeline.medical.work_types ?? []) : [],
          estimateServices: pipeline.medical?.visible ? (pipeline.medical.estimate_services ?? []) : [],
        });
        onPortalStateChangeRef.current?.({
          unreleased: unreleasedPlanCount(localized),
          pendingDrafts: pendingDraftsRef.current,
        });
      })
      .catch((reason: unknown) => {
        if (controller.signal.aborted) return;
        setLoadErrorState({
          key: loadKey,
          message: reason instanceof Error ? reason.message : String(reason),
        });
      });
    return () => {
      controller.abort();
    };
  }, [loadKey, orderId]);

  const appointments = loaded?.orderId === orderId ? loaded.items : null;
  const careTeam = loaded?.orderId === orderId ? loaded.careTeam : null;
  const extraDoctors =
    addedDoctors.orderId === orderId ? addedDoctors.doctors : EMPTY_PLANNING_DOCTORS;
  const {
    unreleased,
    unconfirmed,
    plannedVisitIds,
    editableVisitIds,
    outsideQuoteCount,
    appointmentsById,
  } = useMemo(() => {
    const nextUnconfirmed: OrderPipelineAppointment[] = [];
    const nextPlannedIds = new Set<string>();
    const nextEditableIds = new Set<string>();
    const nextById = new Map<string, OrderPipelineAppointment>();
    let nextOutsideQuoteCount = 0;
    for (const appointment of appointments ?? []) {
      nextById.set(appointment.id, appointment);
      if (appointment.status === "planned" && !appointment.is_blocked) {
        nextUnconfirmed.push(appointment);
        nextPlannedIds.add(appointment.id);
      }
      if (
        !appointment.is_blocked &&
        appointment.status !== "completed" &&
        appointment.status !== "cancelled"
      ) {
        nextEditableIds.add(appointment.id);
      }
      if (appointment.outside_signed_quote && appointment.status !== "cancelled") {
        nextOutsideQuoteCount += 1;
      }
    }
    return {
      unreleased: appointments ? unreleasedPlanCount(appointments) : 0,
      unconfirmed: nextUnconfirmed,
      plannedVisitIds: nextPlannedIds,
      editableVisitIds: nextEditableIds,
      outsideQuoteCount: nextOutsideQuoteCount,
      appointmentsById: nextById,
    };
  }, [appointments]);
  const [confirming, setConfirming] = useState<string[] | null>(null);
  const confirmingSet = useMemo(() => (confirming ? new Set(confirming) : null), [confirming]);
  const [confirmAllOpen, setConfirmAllOpen] = useState(false);
  const [confirmOneId, setConfirmOneId] = useState<string | null>(null);
  const confirmOne = confirmOneId ? (appointmentsById.get(confirmOneId) ?? null) : null;
  const [cancelOneId, setCancelOneId] = useState<string | null>(null);
  const cancelOne = cancelOneId ? (appointmentsById.get(cancelOneId) ?? null) : null;
  const [editId, setEditId] = useState<string | null>(null);
  const handleEditSaved = (notice: string) => {
    setEditId(null);
    setEntryNoticeState({ orderId, text: notice });
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };
  const cancelVisit = async (id: string) => {
    if (confirmingRef.current) return;
    confirmingRef.current = true;
    setConfirming([id]);
    setActionErrorState(null);
    try {
      await updateAppointmentStatus(id, "cancelled");
    } catch (reason) {
      setActionErrorState({
        orderId,
        message: reason instanceof Error ? reason.message : String(reason),
      });
    }
    confirmingRef.current = false;
    setConfirming(null);
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };
  const confirmingRef = useRef(false);
  const confirmVisits = async (ids: string[]) => {
    setConfirmAllOpen(false);
    if (confirmingRef.current || ids.length === 0) return;
    confirmingRef.current = true;
    setConfirming(ids);
    setActionErrorState(null);
    const settled = await Promise.allSettled(
      ids.map((id) => updateAppointmentStatus(id, "confirmed")),
    );
    let failed = 0;
    let firstError = "";
    for (const outcome of settled) {
      if (outcome.status === "rejected") {
        failed += 1;
        if (!firstError) {
          firstError =
            outcome.reason instanceof Error ? outcome.reason.message : String(outcome.reason);
        }
      }
    }
    confirmingRef.current = false;
    setConfirming(null);
    if (failed > 0) {
      setActionErrorState({
        orderId,
        message:
          ids.length === 1
            ? firstError
            : `${tx("Не подтверждено приёмов", "Nicht bestätigte Termine")}: ${failed}. ${firstError}`,
      });
    }
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };
  const gridShown = gridAllowed && effectiveGroupBy === "grid";
  const [requestedSpecialties, setRequestedSpecialties] = useState<{
    leadId: string;
    codes: string[];
    programDateFrom: string | null;
  } | null>(null);
  useEffect(() => {
    if (!leadId || !(planning || drafting)) return;
    const controller = new AbortController();
    apiFetch<{ requested_specialties?: unknown; program_date_from?: unknown }>(
      `/leads/${leadId}`,
      { signal: controller.signal },
    )
      .then((lead) => {
        if (controller.signal.aborted) return;
        const codes = Array.isArray(lead?.requested_specialties)
          ? lead.requested_specialties.filter((code): code is string => typeof code === "string")
          : [];
        const programDateFrom =
          typeof lead?.program_date_from === "string" && ISO_DATE_RE.test(lead.program_date_from)
            ? lead.program_date_from
            : null;
        setRequestedSpecialties({ leadId, codes, programDateFrom });
      })
      .catch(() => {
      });
    return () => {
      controller.abort();
    };
  }, [leadId, planning, drafting]);
  const preferredSpecialtyCodes =
    requestedSpecialties && requestedSpecialties.leadId === leadId
      ? requestedSpecialties.codes
      : EMPTY_SPECIALTY_CODES;
  const gridDoctors = useMemo(() => {
    if (!gridShown || !appointments) return [];
    const specialtyByKey = new Map<string, string>();
    for (const member of careTeam ?? []) {
      if (member.doctor_specialty) {
        specialtyByKey.set(`${member.provider_id}:${member.doctor_id ?? ""}`, member.doctor_specialty);
      }
    }
    const medicalAppointments = appointments.filter(
      (appointment) => appointment.appointment_type !== "non_medical",
    );
    return groupAppointmentsByDoctor(medicalAppointments, [
      ...planningDoctorsFromCareTeam(careTeam ?? []),
      ...extraDoctors,
    ]).flatMap((group) => {
      if (!group.providerId) return [];
      const specialty = specialtyByKey.get(`${group.providerId}:${group.doctorId ?? ""}`);
      return [
        {
          providerId: group.providerId,
          providerName: group.providerName ?? "",
          doctorId: group.doctorId,
          doctorName: group.doctorName,
          ...(specialty ? { specialty } : {}),
        },
      ];
    });
  }, [appointments, careTeam, extraDoctors, gridShown]);
  const programFirstDay =
    programStart ||
    (requestedSpecialties && requestedSpecialties.leadId === leadId ? requestedSpecialties.programDateFrom : null);
  const orderPeriod = useMemo(
    () => (programStart || programEnd ? { dateFrom: programStart, dateTo: programEnd } : null),
    [programStart, programEnd],
  );
  const gridFirstDay = useMemo(() => {
    const today = appDateKey();
    let earliestUpcoming: string | null = null;
    let hasPlanned = false;
    for (const appointment of appointments ?? []) {
      if (appointment.status === "cancelled") continue;
      hasPlanned = true;
      if (appointmentLastDay(appointment) >= today) {
        const candidate = appointment.date < today ? today : appointment.date;
        if (earliestUpcoming === null || candidate < earliestUpcoming) {
          earliestUpcoming = candidate;
        }
      }
    }
    if (earliestUpcoming) return earliestUpcoming;
    return !hasPlanned && programFirstDay && programFirstDay > today ? programFirstDay : today;
  }, [appointments, programFirstDay]);
  const addDoctor = (doctor: PlanningDoctor) =>
    setAddedDoctors((current) => ({
      orderId,
      doctors: [...(current.orderId === orderId ? current.doctors : []), doctor],
    }));

  const groups = useMemo(() => {
    if (!appointments || effectiveGroupBy === "grid") return [];
    return groupAppointmentsByDay(appointments);
  }, [appointments, effectiveGroupBy]);

  const handleCreated = (notice: string) => {
    setEntryNoticeState({ orderId, text: notice });
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };

  const groupTitle = (group: (typeof groups)[number]) =>
    group.date ? plannedDayLabel(group.date, lang) : tx("Без даты", "Ohne Datum");

  return (
    <div data-testid="order-planned-appointments" className="rounded-lg border border-border bg-card p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-[13px] font-semibold text-foreground">
          <SectionHeading icon={CalendarDays}>{tx("Приёмы заказа", "Termine des Auftrags")}</SectionHeading>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {planning && unconfirmed.length > 0 ? (
            <button
              type="button"
              data-testid="order-planned-appointments-confirm-all"
              disabled={confirming !== null}
              onClick={() => setConfirmAllOpen(true)}
              data-slot="button" data-variant="default" data-size="sm" className={buttonVariants({ variant: "default", size: "sm" })}
            >
              {confirming && confirming.length > 1 ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : (
                <Check aria-hidden="true" className="size-3.5" />
              )}
              {tx(`Подтвердить все (${unconfirmed.length})`, `Alle bestätigen (${unconfirmed.length})`)}
            </button>
          ) : null}
          {confirmAllOpen && unconfirmed.length > 0 ? (
            <DirtyDismissConfirmDialog
              open
              title={tx("Клиника подтвердила приёмы?", "Hat die Klinik die Termine bestätigt?")}
              message={tx(
                `Приёмы (${unconfirmed.length}) получат статус «Подтверждён».`,
                `Die Termine (${unconfirmed.length}) erhalten den Status „Bestätigt“.`,
              )}
              cancelLabel={tx("Отмена", "Abbrechen")}
              confirmLabel={tx("Подтвердить", "Bestätigen")}
              confirmDisabled={confirming !== null}
              onCancel={() => setConfirmAllOpen(false)}
              onConfirm={() => void confirmVisits(unconfirmed.map((appointment) => appointment.id))}
            />
          ) : null}
          {canReleasePlan && showReleaseButton ? (
            <PlanReleaseButton
              count={unreleased}
              busy={releasing}
              lang={lang}
              onRelease={() => setConfirmRelease(true)}
              pendingDrafts={pendingDrafts}
              onShowDrafts={() => setGroupBy("grid")}
            />
          ) : null}
          {confirmRelease && unreleased > 0 && pendingDrafts === 0 ? (
            <DirtyDismissConfirmDialog
              open
              title={tx("Показать план пациенту?", "Plan dem Patienten zeigen?")}
              message={tx(
                `Пациент увидит в портале приёмы плана (${unreleased}) и получит уведомление. Раздел «Мои визиты» открыт в портале только при активном тарифе в заказе.`,
                `Der Patient sieht die Termine des Plans (${unreleased}) im Portal und wird benachrichtigt. Der Bereich «Meine Termine» ist im Portal nur mit einem aktiven Tarif im Auftrag geöffnet.`,
              )}
              cancelLabel={tx("Отмена", "Abbrechen")}
              confirmLabel={tx("Показать", "Zeigen")}
              confirmDisabled={releasing}
              onCancel={() => setConfirmRelease(false)}
              onConfirm={releasePlan}
            />
          ) : null}
          {gridAllowed ? (
            <div className="inline-flex rounded-lg border border-border/70 bg-muted/30 p-0.5" role="group">
              {(
                [
                  ["grid", tx("Сетка", "Raster"), LayoutGrid],
                  ["day", tx("Список", "Liste"), List],
                ] as const
              ).map(([value, label, Icon]) => (
                <button
                  key={value}
                  type="button"
                  aria-pressed={effectiveGroupBy === value}
                  onClick={() => {
                    if (
                      effectiveGroupBy === "grid" &&
                      value !== "grid" &&
                      drafting &&
                      draftDirtyRef.current.orderId === orderId &&
                      draftDirtyRef.current.dirty
                    ) {
                      setPendingViewSwitchState({ orderId, target: value });
                      return;
                    }
                    setGroupBy(value);
                  }}
                  data-workspace-tab
                  className="inline-flex h-[30px] items-center gap-1.5 rounded-md px-2.5 max-sm:h-10 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <Icon aria-hidden="true" className="size-3.5 shrink-0" />
                  {label}
                  {value === "grid" && effectiveGroupBy !== "grid" && pendingDrafts > 0 ? (
                    <span
                      data-testid="order-planned-appointments-grid-pending"
                      aria-label={tx(`не создано: ${pendingDrafts}`, `nicht angelegt: ${pendingDrafts}`)}
                      className="grid h-4 min-w-4 place-items-center rounded-full bg-orange-500 px-1 text-[10px] font-semibold text-white tabular-nums"
                    >
                      {pendingDrafts}
                    </span>
                  ) : null}
                </button>
              ))}
            </div>
          ) : null}
        </div>
      </div>

      <div className="mt-2 space-y-2">
        {outsideQuoteCount >= 2 ? (
          <div
            data-testid="order-planned-appointments-outside-quote-summary"
            title={outsideQuoteWhy(lang)}
            className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 text-xs leading-5 text-amber-900"
          >
            <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
            <span>
              {tx(
                `${formatCount("ru", outsideQuoteCount, { ru: ["приём", "приёма", "приёмов"], de: ["Termin", "Termine"] })} вне подписанной сметы — при завершении появятся новые строки счёта. Добавьте их в смету («Добавить в смету» у приёма).`,
                `${formatCount("de", outsideQuoteCount, { ru: ["приём", "приёма", "приёмов"], de: ["Termin", "Termine"] })} außerhalb des unterschriebenen KV – beim Abschluss entstehen neue Rechnungszeilen. Über «In den KV aufnehmen» am Termin ergänzen.`,
              )}
            </span>
          </div>
        ) : null}
        {actionError ? <Banner tone="error">{actionError}</Banner> : null}
        {loadError ? <Banner tone="error">{loadError}</Banner> : null}
        {!loadError && !appointments ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <LoaderCircle className="size-4 animate-spin" />
            {tx("Загружаем приёмы…", "Termine werden geladen…")}
          </div>
        ) : null}
        {entryNotice ? <Banner tone="warning">{entryNotice}</Banner> : null}
        {gridShown && appointments ? (
          <Suspense
            fallback={
              <div className="flex items-center gap-2 py-2 text-sm text-muted-foreground">
                <LoaderCircle className="size-4 animate-spin" />
                {tx("Загружаем сетку планирования…", "Planungsraster wird geladen…")}
              </div>
            }
          >
            <OrderVisitPlanner
              key={orderId}
              orderId={orderId}
              lang={lang}
              doctors={gridDoctors}
              onAddDoctor={addDoctor}
              firstDay={gridFirstDay}
              onCreated={() => handleCreated("")}
              mode={drafting ? "draft" : "create"}
              preferredSpecialtyCodes={preferredSpecialtyCodes}
              onPendingChange={(count) => {
                setPending({ orderId, count });
                onPortalStateChange?.({ unreleased, pendingDrafts: planning ? count : 0 });
              }}
              workTypes={loaded?.orderId === orderId ? loaded.workTypes : EMPTY_WORK_TYPES}
              estimateServices={
                loaded?.orderId === orderId ? loaded.estimateServices : EMPTY_ESTIMATE_SERVICES
              }
              existingAppointments={appointments}
              appointmentsHref={appointmentsHref}
              onAddToEstimate={onAddToEstimate}
              plannedVisitIds={planning ? plannedVisitIds : undefined}
              confirmingVisitIds={confirming}
              onConfirmVisit={setConfirmOneId}
              onCancelVisit={setCancelOneId}
              editableVisitIds={planning ? editableVisitIds : undefined}
              onEditNonMedical={onEditNonMedical}
              onVisitUpdated={(notice) => handleCreated(notice ?? "")}
              onDraftDirtyChange={handleDraftDirtyChange}
              onAddNonMedical={onAddNonMedical}
              orderPeriod={orderPeriod}
              reloadNonce={reloadNonce}
            />
          </Suspense>
        ) : null}
        {pendingViewSwitch !== null ? (
          <DirtyDismissConfirmDialog
            open
            title={tx("Есть несохранённый черновик плана", "Ungespeicherter Planentwurf")}
            message={tx(
              "Переключение в список сбросит несохранённые изменения черновика. Сохраните черновик или подтвердите переход без сохранения.",
              "Beim Wechsel in die Liste gehen ungespeicherte Entwurfsänderungen verloren. Speichern Sie den Entwurf oder wechseln Sie ohne Speichern.",
            )}
            cancelLabel={tx("Остаться в сетке", "Im Raster bleiben")}
            confirmLabel={tx("Перейти без сохранения", "Ohne Speichern wechseln")}
            onCancel={() => setPendingViewSwitchState(null)}
            onConfirm={() => {
              const next = pendingViewSwitch;
              setPendingViewSwitchState(null);
              draftDirtyRef.current = { orderId, dirty: false };
              setGroupBy(next);
            }}
          />
        ) : null}
        {planning && confirmOne !== null ? (
          <DirtyDismissConfirmDialog
            open
            title={tx("Клиника подтвердила приём?", "Hat die Klinik den Termin bestätigt?")}
            message={`${[plannedDayLabel(confirmOne.date, lang), plannedTimeLabel(confirmOne), confirmOne.title].filter(Boolean).join(" · ")}. ${tx("Приём получит статус «Подтверждён».", "Der Termin erhält den Status „Bestätigt“.")}`}
            cancelLabel={tx("Отмена", "Abbrechen")}
            confirmLabel={tx("Подтвердить", "Bestätigen")}
            confirmDisabled={confirming !== null}
            onCancel={() => setConfirmOneId(null)}
            onConfirm={() => {
              const id = confirmOneId;
              setConfirmOneId(null);
              if (id) void confirmVisits([id]);
            }}
          />
        ) : null}
        {planning && cancelOne !== null ? (
          <DirtyDismissConfirmDialog
            open
            title={tx("Отменить приём?", "Termin absagen?")}
            message={`${[plannedDayLabel(cancelOne.date, lang), plannedTimeLabel(cancelOne), cancelOne.title].filter(Boolean).join(" · ")}. ${tx("Приём получит статус «Отменён».", "Der Termin erhält den Status „Abgesagt“.")}`}
            cancelLabel={tx("Назад", "Zurück")}
            confirmLabel={tx("Отменить приём", "Termin absagen")}
            confirmDisabled={confirming !== null}
            onCancel={() => setCancelOneId(null)}
            onConfirm={() => {
              const id = cancelOneId;
              setCancelOneId(null);
              if (id) void cancelVisit(id);
            }}
          />
        ) : null}
        {appointments && !gridShown && groups.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {tx("В плане ещё нет приёмов.", "Im Plan sind noch keine Termine.")}
          </p>
        ) : null}
        {groups.map((group) => (
          <section key={group.key} data-testid="order-planned-appointments-group">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="flex min-w-0 flex-wrap items-center gap-2 text-xs font-semibold text-foreground">
                <StatusChip tone="info">{group.date ? <CalendarDays aria-hidden="true" /> : null}{groupTitle(group)}</StatusChip>
              </h3>
              {group.appointments.length > 0 ? (
                <span className="text-xs tabular-nums text-muted-foreground">{group.appointments.length}</span>
              ) : null}
            </div>
            {group.appointments.length > 0 ? (
            <div className="mt-1.5 overflow-hidden rounded-lg border border-border/60 bg-card">
            <ul className="divide-y divide-border/60">
              {group.appointments.map((appointment) => {
                const status = ORDER_APPOINTMENT_STATUS[appointment.status];
                const time = plannedTimeLabel(appointment);
                const meta = [
                  appointment.doctor_name,
                  appointment.provider_name,
                  appointment.interpreter_name
                    ? `${tx("Переводчик", "Dolmetscher")}: ${appointment.interpreter_name}`
                    : null,
                ]
                  .filter((part) => part && part.trim() !== appointment.title.trim())
                  .join(" · ");
                const canConfirm = planning && appointment.status === "planned" && !appointment.is_blocked;
                const canChange = planning && editableVisitIds.has(appointment.id);
                return (
                  <li
                    key={appointment.id}
                    data-testid="order-planned-appointment"
                    className="flex flex-wrap items-center gap-x-2 gap-y-1 px-3 py-1.5 text-[13px]"
                  >
                    {time ? (
                      <StatusChip tone="info" className="shrink-0 tabular-nums">
                        <Clock3 aria-hidden="true" />
                        {time}
                      </StatusChip>
                    ) : null}
                    <span className="min-w-0 flex-1 truncate">
                      <StaffLink
                        to={`${appointmentsHref}&appointment=${encodeURIComponent(appointment.id)}`}
                        className="font-semibold text-foreground hover:underline"
                      >
                        {appointment.title}
                      </StaffLink>
                      {meta ? <span className="text-xs text-muted-foreground"> · {meta}</span> : null}
                    </span>
                    <span className="flex shrink-0 flex-wrap items-center gap-1.5">
                      {isShownToPatient(appointment) ? null : (
                        <HiddenFromPatientMarker lang={lang} />
                      )}
                      <StatusBadge tone={status?.tone ?? "neutral"}>
                        {status ? (de ? status.de : status.ru) : appointment.status}
                      </StatusBadge>
                      {canChange ? (
                        <button
                          type="button"
                          data-testid="order-planned-appointment-edit"
                          aria-label={tx("Изменить приём", "Termin bearbeiten")}
                          title={tx("Изменить приём", "Termin bearbeiten")}
                          disabled={confirming !== null}
                          onClick={() =>
                            appointment.appointment_type === "non_medical" && onEditNonMedical
                              ? onEditNonMedical(appointment.id)
                              : setEditId(appointment.id)
                          }
                          className={rowIconButtonClassName}
                        >
                          <Pencil aria-hidden="true" className="size-3.5" />
                        </button>
                      ) : null}
                      {canConfirm ? (
                        <button
                          type="button"
                          data-testid="order-planned-appointment-confirm"
                          aria-label={tx("Подтвердить", "Bestätigen")}
                          title={tx("Подтвердить", "Bestätigen")}
                          disabled={confirming !== null}
                          onClick={() => setConfirmOneId(appointment.id)}
                          className={cn(rowIconButtonClassName, "border-emerald-600 text-emerald-700 hover:bg-emerald-50 dark:text-emerald-300")}
                        >
                          {confirmingSet?.has(appointment.id) ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : (
                            <Check aria-hidden="true" className="size-3.5" />
                          )}
                        </button>
                      ) : null}
                      {canChange ? (
                        <button
                          type="button"
                          data-testid="order-planned-appointment-cancel"
                          aria-label={tx("Отменить приём", "Termin absagen")}
                          title={tx("Отменить приём", "Termin absagen")}
                          disabled={confirming !== null}
                          onClick={() => setCancelOneId(appointment.id)}
                          className={cn(rowIconButtonClassName, "border-destructive/50 text-destructive hover:bg-destructive/10")}
                        >
                          <X aria-hidden="true" className="size-3.5" />
                        </button>
                      ) : null}
                    </span>
                    {appointment.outside_signed_quote ? (
                      <div className="basis-full">
                        <OutsideQuoteWarning
                          lang={lang}
                          compact={outsideQuoteCount >= 2}
                          onAdd={onAddToEstimate ? () => onAddToEstimate(appointment) : undefined}
                        />
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
            </div>
            ) : null}
          </section>
        ))}
        {editId ? (
          <Suspense fallback={null}>
            <OrderVisitEditSheet
              key={editId}
              orderId={orderId}
              appointmentId={editId}
              lang={lang}
              orderPeriod={orderPeriod}
              onClose={() => setEditId(null)}
              onSaved={handleEditSaved}
              onError={(message) => {
                setEditId(null);
                setActionErrorState({ orderId, message });
              }}
            />
          </Suspense>
        ) : null}
      </div>
    </div>
  );
}
