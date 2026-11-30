import { Suspense, lazy, useEffect, useMemo, useRef, useState } from "react";
import { Stethoscope, CalendarDays, Check, Clock3, EyeOff, Info, LayoutGrid, LoaderCircle, Pencil, Plus, TriangleAlert, X } from "lucide-react";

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
  groupAppointmentsForDoctorView,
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
import { AppointmentEntryRow, PlanningDoctorPicker } from "./order-appointment-entry";
import { storedPlannerDraftCount } from "../model/order-visit-planner";
import { OrderVisitPlanner, type PlannerWorkType } from "./order-visit-planner";
import { appDateKey } from "@/lib/app-time-zone";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { formatCount } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";

// The appointment page's editor: loaded once a visit is edited.
const OrderVisitEditSheet = lazy(() => import("./order-visit-edit-sheet"));

type OrderPlannedAppointmentsProps = {
  orderId: string;
  lang: string;
  reloadNonce: number;
  /** Calendar of the order; carries the patient and the way back to the order. */
  appointmentsHref: string;
  /** The viewer plans this order and may show the plan to the patient. */
  canReleasePlan?: boolean;
  /** The viewer may add appointments under the doctors (plan stage 3). */
  canPlan?: boolean;
  /**
   * A lead's order (no patient yet): the planner lays the doctors out on the
   * grid as a draft that becomes visits once the order has its patient.
   */
  canDraft?: boolean;
  /** The order's lead: its requested specializations lead the doctor picker. */
  leadId?: string | null;
  patientId?: string | null;
  /** An appointment was added: the other planning blocks reload. */
  onChanged?: () => void;
  /** «Добавить в смету» for a visit whose doctor the signed estimate lacks. */
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
  /** Show the «Показать план пациенту» button in this header (default true). */
  showReleaseButton?: boolean;
  /** Report portal-release counts upward so step 2 can show a live badge. */
  onPortalStateChange?: (state: { unreleased: number; pendingDrafts: number }) => void;
  /** Opens inline creation of a non-medical appointment right inside the order. */
  onAddNonMedical?: (seed: { date: string; timeStart: string }) => void;
  /** Opens a non-medical visit of the order in its own form, to change it. */
  onEditNonMedical?: (appointmentId: string) => void;
  /** The order's programme start (`date_from`): the grid opens there while it has no visit. */
  programStart?: string | null;
};

type GroupBy = "grid" | "day" | "doctor";

const rowIconButtonClassName =
  "inline-flex size-6 items-center justify-center rounded-md border border-border bg-background text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";

type PlanReleaseButtonProps = {
  count: number;
  busy: boolean;
  lang: string;
  onRelease: () => void;
  /** Grid visits not created yet: the release waits for them (bug 77). */
  pendingDrafts?: number;
  /** «Сначала создайте приёмы (N)» opens the grid. */
  onShowDrafts?: () => void;
};

/**
 * «Показать план пациенту (N)»: the planned appointments the portal does not
 * show yet become visible to the patient at once (owner decision 2026-11-02).
 * While the grid holds visits not created yet, the release is held with the
 * blocker that names them: it would show the patient a plan without them.
 */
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

/**
 * A doctor outside the signed quote may be planned (owner decision
 * 2026-11-02, question 5); completing the visit then adds an invoice line.
 */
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
  /** Several visits share it: a small marker, the explanation sits in the summary above. */
  compact?: boolean;
  /** «Добавить в смету»: the order's service sheet, prefilled for this doctor. */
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

/** "не видно пациенту" next to an appointment the patient does not see yet. */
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

/**
 * The order's appointments right in the planning section, by day or by doctor,
 * so the plan can be read without going to the calendar.
 */
export function OrderPlannedAppointments({
  orderId,
  lang,
  reloadNonce,
  appointmentsHref,
  canReleasePlan = false,
  canPlan = false,
  canDraft = false,
  leadId = null,
  patientId = null,
  onChanged,
  onAddToEstimate,
  showReleaseButton = true,
  onPortalStateChange,
  onAddNonMedical,
  onEditNonMedical,
  programStart = null,
}: OrderPlannedAppointmentsProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const planning = canPlan && Boolean(patientId);
  // Planners start with the doctors: visits are added under them.
  // Planners start on the grid (stage 6): doctors laid out on days and hours.
  const drafting = canDraft && !planning;
  const gridAllowed = planning || drafting;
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
  const [entryNotice, setEntryNotice] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [releaseNonce, setReleaseNonce] = useState(0);
  const [releasing, setReleasing] = useState(false);
  const [confirmRelease, setConfirmRelease] = useState(false);
  const releasingRef = useRef(false);
  // Grid visits of a patient order not created yet (kept in this browser).
  const [pending, setPending] = useState<{ orderId: string; count: number } | null>(null);
  const pendingDrafts = planning
    ? pending?.orderId === orderId
      ? pending.count
      : storedPlannerDraftCount(orderId)
    : 0;

  useEffect(() => {
    setActionError(null);
    setEntryNotice("");
  }, [orderId]);

  const releasePlan = () => {
    setConfirmRelease(false);
    if (releasingRef.current || pendingDrafts > 0) return;
    releasingRef.current = true;
    setReleasing(true);
    setActionError(null);
    apiFetch(`/orders/${orderId}/appointments/release-to-portal`, { method: "POST" })
      .then(() => setReleaseNonce((value) => value + 1))
      .catch((reason: unknown) => {
        setActionError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        releasingRef.current = false;
        setReleasing(false);
      });
  };

  useEffect(() => {
    let cancelled = false;
    setLoadError(null);
    apiFetch<OrderPipeline>(`/orders/${orderId}/pipeline`)
      .then((pipeline) => {
        if (!cancelled) {
          setLoaded({
            orderId,
            items: localizePipelineAppointments(pipeline).appointments,
            careTeam: pipeline.care_team ?? [],
            // The estimate's work types & medical service lines: high-priority items on the planning grid.
            workTypes: pipeline.medical?.visible ? (pipeline.medical.work_types ?? []) : [],
            estimateServices: pipeline.medical?.visible ? (pipeline.medical.estimate_services ?? []) : [],
          });
        }
      })
      .catch((reason: unknown) => {
        if (!cancelled) setLoadError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [orderId, reloadNonce, releaseNonce]);

  const appointments = loaded?.orderId === orderId ? loaded.items : null;
  const careTeam = loaded?.orderId === orderId ? loaded.careTeam : null;
  const extraDoctors = addedDoctors.orderId === orderId ? addedDoctors.doctors : [];
  const unreleased = appointments ? unreleasedPlanCount(appointments) : 0;

  useEffect(() => {
    if (!onPortalStateChange) return;
    onPortalStateChange({ unreleased, pendingDrafts });
  }, [onPortalStateChange, pendingDrafts, unreleased]);
  // «Запланирован» is GMED's plan; «Подтверждён» says the clinic confirmed the
  // slot. The planner sets it here, one visit or all at once (owner 2026-11-28:
  // visits just created read as «не подтверждены» with no way to confirm them).
  const unconfirmed = (appointments ?? []).filter(
    (appointment) => appointment.status === "planned" && !appointment.is_blocked,
  );
  const plannedVisitIds = useMemo(
    () => new Set((appointments ?? []).filter((item) => item.status === "planned" && !item.is_blocked).map((item) => item.id)),
    [appointments],
  );
  const [confirming, setConfirming] = useState<string[] | null>(null);
  const [confirmAllOpen, setConfirmAllOpen] = useState(false);
  // The grid's card has room for a mark only: its click asks before it
  // confirms (owner 2026-11-28: «этот чекбокс что означает?»).
  const [confirmOneId, setConfirmOneId] = useState<string | null>(null);
  const confirmOne = (appointments ?? []).find((item) => item.id === confirmOneId) ?? null;
  // «×» on a visit in the grid: cancel it after a question (owner 2026-11-30).
  const [cancelOneId, setCancelOneId] = useState<string | null>(null);
  const cancelOne = (appointments ?? []).find((item) => item.id === cancelOneId) ?? null;
  // The pencil (grid card or list row) edits the visit right here instead of
  // sending the planner to the calendar (owner 2026-11-30: «чому РЕДІРЕКТ?»).
  const [editId, setEditId] = useState<string | null>(null);
  const editableVisitIds = useMemo(
    () =>
      new Set(
        (appointments ?? [])
          .filter((item) => !item.is_blocked && item.status !== "completed" && item.status !== "cancelled")
          .map((item) => item.id),
      ),
    [appointments],
  );
  const handleEditSaved = (notice: string) => {
    setEditId(null);
    setEntryNotice(notice);
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };
  // One add row open at a time, from its group's «+ Приём».
  const [openEntryKey, setOpenEntryKey] = useState<string | null>(null);
  const cancelVisit = async (id: string) => {
    if (confirmingRef.current) return;
    confirmingRef.current = true;
    setConfirming([id]);
    setActionError(null);
    try {
      await updateAppointmentStatus(id, "cancelled");
    } catch (reason) {
      setActionError(reason instanceof Error ? reason.message : String(reason));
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
    setActionError(null);
    let failed = 0;
    let firstError = "";
    for (const id of ids) {
      try {
        await updateAppointmentStatus(id, "confirmed");
      } catch (reason) {
        failed += 1;
        if (!firstError) firstError = reason instanceof Error ? reason.message : String(reason);
      }
    }
    confirmingRef.current = false;
    setConfirming(null);
    if (failed > 0) {
      setActionError(
        ids.length === 1
          ? firstError
          : `${tx("Не подтверждено приёмов", "Nicht bestätigte Termine")}: ${failed}. ${firstError}`,
      );
    }
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };
  const outsideQuoteCount = (appointments ?? []).filter(
    (appointment) => appointment.outside_signed_quote && appointment.status !== "cancelled",
  ).length;
  const gridShown = gridAllowed && effectiveGroupBy === "grid";
  const [requestedSpecialties, setRequestedSpecialties] = useState<{
    leadId: string;
    codes: string[];
    programDateFrom: string | null;
  } | null>(null);
  useEffect(() => {
    if (!leadId || !(planning || drafting)) return;
    let cancelled = false;
    apiFetch<{ requested_specialties?: unknown; program_date_from?: unknown }>(`/leads/${leadId}`)
      .then((lead) => {
        if (cancelled) return;
        const codes = Array.isArray(lead?.requested_specialties)
          ? lead.requested_specialties.filter((code): code is string => typeof code === "string")
          : [];
        const programDateFrom =
          typeof lead?.program_date_from === "string" && /^\d{4}-\d{2}-\d{2}$/.test(lead.program_date_from)
            ? lead.program_date_from
            : null;
        setRequestedSpecialties({ leadId, codes, programDateFrom });
      })
      .catch(() => {
        // The picker then starts on every specialization.
      });
    return () => {
      cancelled = true;
    };
  }, [leadId, planning, drafting]);
  const preferredSpecialtyCodes =
    requestedSpecialties && requestedSpecialties.leadId === leadId ? requestedSpecialties.codes : [];
  // The grid's doctors: the care team, the doctors already booked, the added ones.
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
  // The programme's first day: the order's period, else the request's wish.
  const programFirstDay =
    programStart ||
    (requestedSpecialties && requestedSpecialties.leadId === leadId ? requestedSpecialties.programDateFrom : null);
  const gridFirstDay = useMemo(() => {
    const today = appDateKey();
    const next = (appointments ?? [])
      // A visit that began earlier and still runs counts for today.
      .filter((appointment) => appointment.status !== "cancelled" && appointmentLastDay(appointment) >= today)
      .map((appointment) => (appointment.date < today ? today : appointment.date))
      .sort()[0];
    if (next) return next;
    // No visit yet: the week the programme starts, not today (DEV walkthrough 2026-11-30).
    const planned = (appointments ?? []).some((appointment) => appointment.status !== "cancelled");
    return !planned && programFirstDay && programFirstDay > today ? programFirstDay : today;
  }, [appointments, programFirstDay]);
  const addDoctor = (doctor: PlanningDoctor) =>
    setAddedDoctors((current) => ({
      orderId,
      doctors: [...(current.orderId === orderId ? current.doctors : []), doctor],
    }));

  const groups = useMemo(() => {
    if (!appointments || effectiveGroupBy === "grid") return [];
    if (effectiveGroupBy === "day") return groupAppointmentsByDay(appointments);
    return groupAppointmentsForDoctorView(
      appointments,
      planning ? [...planningDoctorsFromCareTeam(careTeam ?? []), ...extraDoctors] : [],
    );
  }, [appointments, careTeam, extraDoctors, effectiveGroupBy, planning]);
  const entriesShown = planning && effectiveGroupBy === "doctor" && Boolean(appointments);

  const handleCreated = (notice: string) => {
    setEntryNotice(notice);
    if (onChanged) onChanged();
    else setReleaseNonce((value) => value + 1);
  };

  const groupTitle = (group: (typeof groups)[number]) => {
    if (group.date) return plannedDayLabel(group.date, lang);
    if (group.nonMedical) return tx("Немедицинские", "Nicht-medizinisch");
    return group.doctorName ?? tx("Без врача", "Ohne Arzt");
  };
  // The doctor's clinic; a visit without a doctor stands under its clinic.
  const groupHint = (group: (typeof groups)[number]) =>
    group.date || group.nonMedical ? null : group.providerName;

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
          <DirtyDismissConfirmDialog
            open={confirmAllOpen && unconfirmed.length > 0}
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
          <DirtyDismissConfirmDialog
            open={confirmRelease && unreleased > 0 && pendingDrafts === 0}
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
          <div className="inline-flex rounded-lg border border-border/70 bg-muted/30 p-0.5" role="group">
            {(
              [
                ...(gridAllowed ? ([["grid", tx("Сетка", "Raster"), LayoutGrid]] as const) : []),
                ["day", tx("По дням", "Nach Tagen"), CalendarDays],
                ["doctor", tx("По врачам", "Nach Ärzten"), Stethoscope],
              ] as const
            ).map(([value, label, Icon]) => (
              <button
                key={value}
                type="button"
                aria-pressed={effectiveGroupBy === value}
                onClick={() => setGroupBy(value)}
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
            onPendingChange={(count) => setPending({ orderId, count })}
            workTypes={loaded?.orderId === orderId ? loaded.workTypes : []}
            estimateServices={loaded?.orderId === orderId ? loaded.estimateServices : []}
            existingAppointments={appointments}
            plannedVisitIds={planning ? plannedVisitIds : undefined}
            confirmingVisitIds={confirming}
            onConfirmVisit={setConfirmOneId}
            onCancelVisit={setCancelOneId}
            editableVisitIds={planning ? editableVisitIds : undefined}
            onEditNonMedical={onEditNonMedical}
            onVisitUpdated={() => handleCreated("")}
            onAddNonMedical={onAddNonMedical}
            reloadNonce={reloadNonce}
          />
        ) : null}
        {gridShown ? (
          <DirtyDismissConfirmDialog
            open={confirmOne !== null}
            title={tx("Клиника подтвердила приём?", "Hat die Klinik den Termin bestätigt?")}
            message={
              confirmOne
                ? `${[plannedDayLabel(confirmOne.date, lang), plannedTimeLabel(confirmOne), confirmOne.title].filter(Boolean).join(" · ")}. ${tx("Приём получит статус «Подтверждён».", "Der Termin erhält den Status „Bestätigt“.")}`
                : ""
            }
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
        {planning ? (
          <DirtyDismissConfirmDialog
            open={cancelOne !== null}
            title={tx("Отменить приём?", "Termin absagen?")}
            message={
              cancelOne
                ? `${[plannedDayLabel(cancelOne.date, lang), plannedTimeLabel(cancelOne), cancelOne.title].filter(Boolean).join(" · ")}. ${tx("Приём получит статус «Отменён».", "Der Termin erhält den Status „Abgesagt“.")}`
                : ""
            }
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
        {groups.map((group) => {
          const entryOpen = openEntryKey === group.key;
          const canAddHere = entriesShown && Boolean(patientId) && Boolean(group.providerId);
          return (
          <section key={group.key} data-testid="order-planned-appointments-group">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="flex min-w-0 flex-wrap items-center gap-2 text-xs font-semibold text-foreground">
                <StatusChip tone={group.nonMedical ? "neutral" : "info"}>{group.date ? <CalendarDays aria-hidden="true" /> : null}{groupTitle(group)}</StatusChip>
                {groupHint(group) ? (
                  <span className="font-normal text-muted-foreground">{groupHint(group)}</span>
                ) : null}
              </h3>
              {group.appointments.length > 0 ? (
                <span className="text-xs tabular-nums text-muted-foreground">{group.appointments.length}</span>
              ) : null}
              {canAddHere && !entryOpen ? (
                <button
                  type="button"
                  data-testid="order-planned-appointments-add-visit"
                  onClick={() => setOpenEntryKey(group.key)}
                  className="ml-auto inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs font-medium text-primary hover:bg-primary/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <Plus aria-hidden="true" className="size-3.5" />
                  {tx("Приём", "Termin")}
                </button>
              ) : null}
            </div>
            {group.appointments.length > 0 || (canAddHere && entryOpen) ? (
            <div className="mt-1.5 overflow-hidden rounded-lg border border-border/60 bg-card">
            {group.appointments.length > 0 ? (
            <ul className="divide-y divide-border/60">
              {group.appointments.map((appointment) => {
                const status = ORDER_APPOINTMENT_STATUS[appointment.status];
                const time = plannedTimeLabel(appointment);
                const meta = [
                  effectiveGroupBy === "day" ? appointment.doctor_name : null,
                  effectiveGroupBy === "day" || group.nonMedical ? appointment.provider_name : null,
                  appointment.interpreter_name
                    ? `${tx("Переводчик", "Dolmetscher")}: ${appointment.interpreter_name}`
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ");
                const canConfirm = planning && appointment.status === "planned" && !appointment.is_blocked;
                const canChange = planning && editableVisitIds.has(appointment.id);
                return (
                  <li
                    key={appointment.id}
                    data-testid="order-planned-appointment"
                    className="flex flex-wrap items-center gap-x-2 gap-y-1 px-3 py-1.5 text-[13px]"
                  >
                    {time || effectiveGroupBy !== "day" ? (
                      <StatusChip tone="info" className="shrink-0 tabular-nums">
                        <Clock3 aria-hidden="true" />
                        {[effectiveGroupBy !== "day" ? plannedDayLabel(appointment.date, lang) : null, time]
                          .filter(Boolean)
                          .join(" ")}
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
                          onClick={() => void confirmVisits([appointment.id])}
                          className={cn(rowIconButtonClassName, "border-emerald-600 text-emerald-700 hover:bg-emerald-50 dark:text-emerald-300")}
                        >
                          {confirming?.includes(appointment.id) ? (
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
            ) : null}
            {canAddHere && entryOpen && patientId && group.providerId ? (
              <div className={group.appointments.length > 0 ? "border-t border-border/60" : undefined}>
                <AppointmentEntryRow
                  key={`${orderId}:${group.key}`}
                  orderId={orderId}
                  patientId={patientId}
                  lang={lang}
                  defaultDate={group.appointments.at(-1)?.date}
                  doctor={{
                    providerId: group.providerId,
                    providerName: group.providerName ?? "",
                    doctorId: group.doctorId,
                    doctorName: group.doctorName,
                  }}
                  onCreated={handleCreated}
                  onCancel={() => setOpenEntryKey(null)}
                />
              </div>
            ) : null}
            </div>
            ) : null}
          </section>
          );
        })}
        {entriesShown ? (
          <PlanningDoctorPicker
            lang={lang}
            onAdd={addDoctor}
            preferredSpecialtyCodes={preferredSpecialtyCodes}
            quiet
          />
        ) : null}
        {editId ? (
          <Suspense fallback={null}>
            <OrderVisitEditSheet
              key={editId}
              appointmentId={editId}
              lang={lang}
              onClose={() => setEditId(null)}
              onSaved={handleEditSaved}
              onError={(message) => {
                setEditId(null);
                setActionError(message);
              }}
            />
          </Suspense>
        ) : null}
      </div>
    </div>
  );
}
