import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  ArrowUpRight,
  CalendarDays,
  CalendarRange,
  Check,
  CheckCircle2,
  CircleAlert,
  Eye,
  FileText,
  Languages,
  LoaderCircle,
  Plus,
  Send,
  SlidersHorizontal,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { servicesPermissions } from "@/pages/services.model";

import { updateOrderPlanningPreparation } from "../data/order-api";
import { runWithFinally } from "../model/async-task";
import { PLANNING_ANCHOR_IDS } from "../model/blocking-reasons";
import { interpreterPlanningLine } from "../model/interpreter-assignment";
import { unreleasedPlanCount } from "../model/order-planned-appointments";
import {
  localizePipelineAppointments,
  type OrderPipeline,
  type OrderPipelineAppointment,
} from "../model/order-pipeline";
import { storedPlannerDraftCount } from "../model/order-visit-planner";
import type { OrderDetail, OrderPlanningFormState } from "../model/types";
import type { OrderPlanningStep } from "../sections";
import type { NonMedicalAppointmentSeed } from "./order-non-medical-appointment-dialog";
import {
  OrderPlannedAppointments,
  PlanReleaseButton,
} from "./order-planned-appointments";

const OrderConciergeServicesList = lazy(() =>
  import("./order-concierge-services").then((module) => ({
    default: module.OrderConciergeServicesList,
  })),
);
const OrderInterpreterCallout = lazy(() =>
  import("./order-interpreter-callout").then((module) => ({
    default: module.OrderInterpreterCallout,
  })),
);
const OrderInterpretersByDay = lazy(() =>
  import("./order-interpreters-by-day").then((module) => ({
    default: module.OrderInterpretersByDay,
  })),
);
const OrderNonMedicalAppointmentDialog = lazy(() =>
  import("./order-non-medical-appointment-dialog").then((module) => ({
    default: module.OrderNonMedicalAppointmentDialog,
  })),
);
const OrderPlanAgreement = lazy(() =>
  import("./order-plan-agreement").then((module) => ({
    default: module.OrderPlanAgreement,
  })),
);

export type OrderPlanningWorkspaceProps = {
  orderDetail: OrderDetail;
  lang: Lang;
  reloadNonce: number;
  activeStep: OrderPlanningStep;
  planningReadinessApplicable: boolean;
  canManagePhase: boolean;
  canReleaseOrderPlan: boolean;
  canDraftOrderPlan: boolean;
  canEditPlanAgreement: boolean;
  orderStepsLocked: boolean;
  interpretersByDayShown: boolean;
  interpreterDaysEmpty: boolean;
  detailPatientId: string | null;
  detailLeadId: string | null;
  detailAppointmentsHref: string;
  detailNewAppointmentHref: string;
  detailDocumentsHref: string;
  newAppointmentLabel: string;
  planningForm: OrderPlanningFormState;
  planningBusy: boolean;
  planningError: string | null;
  selectClassName: string;
  checkboxClass: string;
  l: (key: string, values?: Record<string, string | number>) => string;
  treatmentPlanStatusLabel: (status: string) => string;
  preparationDocumentStatusLabel: (status: string) => string;
  interpreterBriefingStatusLabel: (status: string) => string;
  localizedBlockingReason: (reason: string) => string;
  onStepChange: (step: OrderPlanningStep) => void;
  onScrollToAnchor: (anchorId: string) => void;
  onNavigate: (href: string) => void;
  onReload: () => void;
  onInterpreterDaysEmptyChange: (empty: boolean) => void;
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
  onPlanningFormChange: (
    updater: (current: OrderPlanningFormState) => OrderPlanningFormState,
  ) => void;
  onSavePrepAndBriefing: () => void;
};

export function OrderPlanningWorkspace({
  orderDetail,
  lang,
  reloadNonce,
  activeStep,
  planningReadinessApplicable,
  canManagePhase,
  canReleaseOrderPlan,
  canDraftOrderPlan,
  canEditPlanAgreement,
  orderStepsLocked,
  interpretersByDayShown,
  interpreterDaysEmpty,
  detailPatientId,
  detailLeadId,
  detailAppointmentsHref,
  detailNewAppointmentHref,
  detailDocumentsHref,
  newAppointmentLabel,
  planningForm,
  planningBusy,
  planningError,
  selectClassName,
  l,
  treatmentPlanStatusLabel,
  preparationDocumentStatusLabel,
  interpreterBriefingStatusLabel,
  onStepChange,
  onNavigate,
  onReload,
  onInterpreterDaysEmptyChange,
  onAddToEstimate,
  onPlanningFormChange,
  onSavePrepAndBriefing,
}: OrderPlanningWorkspaceProps) {
  const planning = orderDetail.planning_preparation;
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const [scopeSaving, setScopeSaving] = useState(false);
  const scopeSavingRef = useRef(false);
  const [scopeErrorState, setScopeErrorState] = useState<{
    orderId: string;
    message: string;
  } | null>(null);
  const scopeError = scopeErrorState?.orderId === orderDetail.id ? scopeErrorState.message : null;
  const portalReloadKey = `${orderDetail.id}:${reloadNonce}`;
  const [portalState, setPortalState] = useState<{
    orderId: string;
    loadedKey: string;
    unreleased: number;
    pendingDrafts: number;
  }>({
    orderId: orderDetail.id,
    loadedKey: "",
    unreleased: 0,
    pendingDrafts: detailPatientId ? storedPlannerDraftCount(orderDetail.id) : 0,
  });
  const effectivePortalState = !detailPatientId
    ? {
        orderId: orderDetail.id,
        loadedKey: "",
        unreleased: 0,
        pendingDrafts: 0,
      }
    : portalState.orderId === orderDetail.id
      ? portalState
      : {
          orderId: orderDetail.id,
          loadedKey: "",
          unreleased: 0,
          pendingDrafts: storedPlannerDraftCount(orderDetail.id),
        };
  const [releasingPortal, setReleasingPortal] = useState(false);
  const [confirmPortalReleaseOrderId, setConfirmPortalReleaseOrderId] = useState<string | null>(
    null,
  );
  const confirmPortalRelease = confirmPortalReleaseOrderId === orderDetail.id;
  const [portalReleaseErrorState, setPortalReleaseErrorState] = useState<{
    orderId: string;
    message: string;
  } | null>(null);
  const portalReleaseError =
    portalReleaseErrorState?.orderId === orderDetail.id ? portalReleaseErrorState.message : null;
  const releasingPortalRef = useRef(false);
  const [nonMedicalDialogState, setNonMedicalDialogState] = useState<{
    orderId: string;
    seed: NonMedicalAppointmentSeed;
  } | null>(null);
  const nonMedicalDialogSeed =
    nonMedicalDialogState?.orderId === orderDetail.id ? nonMedicalDialogState.seed : null;
  const [nonMedicalNoticeState, setNonMedicalNoticeState] = useState<{
    orderId: string;
    text: string;
  } | null>(null);
  const nonMedicalNotice =
    nonMedicalNoticeState?.orderId === orderDetail.id ? nonMedicalNoticeState.text : "";
  const { user } = useAuth();
  const portalLoadedKeyRef = useRef("");
  const orderPeriod = useMemo(
    () =>
      orderDetail.date_from || orderDetail.date_to
        ? {
            dateFrom: orderDetail.date_from ?? null,
            dateTo: orderDetail.date_to ?? null,
          }
        : null,
    [orderDetail.date_from, orderDetail.date_to],
  );

  useEffect(() => {
    if (!detailPatientId || activeStep === "appointments") return;
    if (portalLoadedKeyRef.current === portalReloadKey) return;
    const controller = new AbortController();
    apiFetch<OrderPipeline>(`/orders/${orderDetail.id}/pipeline`, {
      signal: controller.signal,
    })
      .then((pipeline) => {
        if (controller.signal.aborted) return;
        const localized = localizePipelineAppointments(pipeline).appointments;
        portalLoadedKeyRef.current = portalReloadKey;
        setPortalState({
          orderId: orderDetail.id,
          loadedKey: portalReloadKey,
          unreleased: unreleasedPlanCount(localized),
          pendingDrafts: storedPlannerDraftCount(orderDetail.id),
        });
      })
      .catch(() => {
      });
    return () => {
      controller.abort();
    };
  }, [activeStep, detailPatientId, orderDetail.id, portalReloadKey]);

  const handlePortalStateChange = useCallback(
    (next: { unreleased: number; pendingDrafts: number }) => {
      portalLoadedKeyRef.current = portalReloadKey;
      setPortalState((current) =>
        current.orderId === orderDetail.id &&
        current.loadedKey === portalReloadKey &&
        current.unreleased === next.unreleased &&
        current.pendingDrafts === next.pendingDrafts
          ? current
          : { orderId: orderDetail.id, loadedKey: portalReloadKey, ...next },
      );
    },
    [orderDetail.id, portalReloadKey],
  );

  if (!planning) return null;

  const canEditScope = canManagePhase && !orderStepsLocked;
  const medicalRequired = planning.medical_required ?? true;

  const toggleScope = async (patch: {
    medical_required?: boolean;
    non_medical_required?: boolean;
    interpreter_required?: boolean;
  }) => {
    if (!canEditScope || scopeSavingRef.current) return;
    scopeSavingRef.current = true;
    setScopeSaving(true);
    setScopeErrorState(null);
    await runWithFinally(
      async () => {
        try {
          const payload: Record<string, unknown> = { ...patch };
          if (patch.interpreter_required === false) {
            payload.interpreter_briefing_status = "not_needed";
          } else if (
            patch.interpreter_required === true &&
            planning.interpreter_briefing_status === "not_needed"
          ) {
            payload.interpreter_briefing_status = "pending";
          }
          await updateOrderPlanningPreparation(orderDetail.id, payload);
          onReload();
        } catch (error) {
          setScopeErrorState({
            orderId: orderDetail.id,
            message:
              error instanceof Error ? error.message : l("orders_error_update_planning"),
          });
        }
      },
      () => {
        scopeSavingRef.current = false;
        setScopeSaving(false);
      },
    );
  };

  const handleReleaseToPortal = () => {
    setConfirmPortalReleaseOrderId(null);
    if (releasingPortalRef.current || effectivePortalState.pendingDrafts > 0) return;
    releasingPortalRef.current = true;
    setReleasingPortal(true);
    setPortalReleaseErrorState(null);
    apiFetch(`/orders/${orderDetail.id}/appointments/release-to-portal`, {
      method: "POST",
    })
      .then(() => {
        onReload();
      })
      .catch((reason: unknown) => {
        setPortalReleaseErrorState({
          orderId: orderDetail.id,
          message: reason instanceof Error ? reason.message : String(reason),
        });
      })
      .finally(() => {
        releasingPortalRef.current = false;
        setReleasingPortal(false);
      });
  };

  const prepDirty =
    planningForm.preparationDocumentsStatus !==
      (planning.preparation_documents_status ?? "pending") ||
    (planning.interpreter_required &&
      planningForm.interpreterBriefingStatus !==
        (planning.interpreter_briefing_status ?? "pending"));

  const medicalCountsHidden =
    planning.medical_total == null || planning.medical_confirmed == null;
  const step1Ready =
    (!medicalRequired ||
      (medicalCountsHidden
        ? planning.medical_bookings_ready
        : (planning.medical_total ?? 0) > 0 &&
          planning.medical_confirmed === planning.medical_total)) &&
    (!planning.non_medical_required || planning.non_medical_confirmed > 0);
  const step1MedicalPart = !medicalRequired
    ? tx("не треб.", "n. erf.")
    : medicalCountsHidden
      ? planning.non_medical_required
        ? tx("мед. —", "med. —")
        : "—"
      : `${planning.medical_confirmed}/${planning.medical_total} ${planning.non_medical_required ? tx("мед.", "med.") : tx("подтв.", "best.")}`;
  const step1Badge = planning.non_medical_required
    ? `${step1MedicalPart} · ${tx("немед.", "n.-med.")} ${planning.non_medical_confirmed}`
    : step1MedicalPart;

  const planDone = planning.treatment_plan_status === "finalized";
  const hasAnyAppointments =
    (planning.medical_total ?? 0) + planning.non_medical_total > 0 ||
    effectivePortalState.unreleased > 0;
  const step2Ready = planDone && effectivePortalState.unreleased === 0;
  const step2Badge =
    effectivePortalState.unreleased > 0
      ? `${treatmentPlanStatusLabel(planning.treatment_plan_status)} · ${tx(`скрыто ${effectivePortalState.unreleased}`, `${effectivePortalState.unreleased} verb.`)}`
      : treatmentPlanStatusLabel(planning.treatment_plan_status);

  const interpretersBookingsReady =
    !planning.interpreter_required ||
    (planning.interpreter_assignment_ready &&
      planning.interpreter_confirmation_ready);
  const briefingReady =
    !planning.interpreter_required || planning.interpreter_briefing_ready;
  const prepDocsReady =
    planning.preparation_documents_ready ??
    planning.preparation_documents_status !== "pending";
  const step3Ready = interpretersBookingsReady && briefingReady && prepDocsReady;
  const step3Badge = step3Ready
    ? tx("Готово", "Bereit")
    : !interpretersBookingsReady
      ? tx("Переводчики не подтв.", "Dolmetscher offen")
      : !prepDocsReady && !briefingReady
        ? tx("Документы и брифинг", "Unterlagen & Briefing")
        : !prepDocsReady
          ? tx("Подг. документы не отправлены", "Unterlagen offen")
          : tx("Нужен брифинг", "Briefing offen");

  const canCreateNonMedicalAppointment = Boolean(
    detailNewAppointmentHref && detailPatientId && !orderStepsLocked,
  );
  const conciergeCreateHref = detailPatientId
    ? `/services?patient=${encodeURIComponent(detailPatientId)}&order=${encodeURIComponent(orderDetail.id)}`
    : "";
  const canCreateConciergeService =
    Boolean(detailPatientId && !orderStepsLocked) &&
    (canCreateNonMedicalAppointment || servicesPermissions(user).canCreateService);
  const orderPaused = orderDetail.status === "paused";
  const pausedTitle = tx("Заказ на паузе", "Auftrag pausiert");

  return (
    <section
      data-testid="order-planning-workspace"
      className="@container space-y-3 rounded-xl border border-border/70 bg-card p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={CalendarRange}>
              {tx("План и приёмы", "Plan & Termine")}
            </SectionHeading>
          </h2>
          {planningReadinessApplicable ? (
            <Badge
              variant="outline"
              className={cn(
                "inline-flex items-center gap-1 rounded-full",
                planning.planning_ready
                  ? "border-border bg-muted/40 text-muted-foreground"
                  : "border-amber-200 bg-amber-50 text-amber-700",
              )}
            >
              {planning.planning_ready ? (
                <CheckCircle2 aria-hidden className="size-3 text-emerald-600 dark:text-emerald-400" />
              ) : null}
              {planning.planning_ready ? l("orders_bereit") : l("orders_blockiert")}
            </Badge>
          ) : null}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {detailAppointmentsHref ? (
            <StaffLink
              to={detailAppointmentsHref}
              data-testid="order-planning-open-calendar"
              data-slot="button"
              data-variant="default"
              data-size="sm"
              className={buttonVariants({ variant: "default", size: "sm" })}
            >
              <CalendarDays className="size-3.5" />
              {tx("Открыть в календаре", "Im Kalender öffnen")}
              <ArrowUpRight className="size-3.5" />
            </StaffLink>
          ) : null}
          {detailNewAppointmentHref && orderPaused ? (
            <Button
              type="button"
              size="sm"
              disabled
              title={pausedTitle}
              data-testid="order-planning-new-appointment-paused"
            >
              <Plus className="size-3.5" />
              {newAppointmentLabel}
            </Button>
          ) : detailNewAppointmentHref ? (
            <StaffLink
              to={detailNewAppointmentHref}
              data-slot="button"
              data-variant="default"
              data-size="sm"
              className={buttonVariants({ variant: "default", size: "sm" })}
            >
              <Plus className="size-3.5" />
              {newAppointmentLabel}
            </StaffLink>
          ) : null}
        </div>
      </div>

      <div
        data-testid="order-planning-scope-bar"
        className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5 rounded-lg border border-border/70 bg-muted/20 px-3 py-1.5 text-xs"
      >
        <span className="font-medium text-muted-foreground">
          {tx("Состав плана:", "Planumfang:")}
        </span>
        {canEditScope ? (
          <>
            {(
              [
                {
                  key: "medical",
                  field: "medical_required",
                  checked: medicalRequired,
                  label: tx("Мед. приёмы", "Med. Termine"),
                },
                {
                  key: "non_medical",
                  field: "non_medical_required",
                  checked: planning.non_medical_required,
                  label: tx("Немед. услуги", "Nicht-med. Services"),
                },
                {
                  key: "interpreter",
                  field: "interpreter_required",
                  checked: planning.interpreter_required,
                  label: tx("Переводчик", "Dolmetscher"),
                },
              ] as const
            ).map((item) => (
              <label
                key={item.key}
                className={cn(
                  "inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-medium transition-colors select-none focus-within:ring-2 focus-within:ring-ring",
                  item.checked
                    ? "border-border bg-background text-foreground shadow-[0_1px_1px_rgba(15,23,42,0.03)]"
                    : "border-dashed border-border/70 bg-transparent text-muted-foreground hover:text-foreground",
                  scopeSaving && "cursor-not-allowed opacity-60",
                )}
              >
                <input
                  type="checkbox"
                  className="sr-only"
                  checked={item.checked}
                  disabled={scopeSaving}
                  onChange={(event) => void toggleScope({ [item.field]: event.target.checked })}
                />
                <span
                  aria-hidden
                  className={cn(
                    "flex size-3.5 items-center justify-center rounded-sm border",
                    item.checked
                      ? "border-primary bg-primary text-primary-foreground"
                      : "border-muted-foreground/40 bg-background",
                  )}
                >
                  {item.checked ? <Check className="size-2.5 stroke-[3]" /> : null}
                </span>
                <span>{item.label}</span>
              </label>
            ))}
            {scopeSaving ? (
              <LoaderCircle className="size-3.5 animate-spin text-muted-foreground" />
            ) : null}
          </>
        ) : (
          <div className="flex flex-wrap items-center gap-1.5">
            <StatusBadge tone={medicalRequired ? "info" : "neutral"}>
              {tx("Мед. приёмы", "Med. Termine")}:{" "}
              {medicalRequired ? tx("да", "ja") : tx("нет", "nein")}
            </StatusBadge>
            <StatusBadge tone={planning.non_medical_required ? "info" : "neutral"}>
              {tx("Немед. услуги", "Nicht-med. Services")}:{" "}
              {planning.non_medical_required ? tx("да", "ja") : tx("нет", "nein")}
            </StatusBadge>
            <StatusBadge tone={planning.interpreter_required ? "info" : "neutral"}>
              {tx("Переводчик", "Dolmetscher")}:{" "}
              {planning.interpreter_required ? tx("да", "ja") : tx("нет", "nein")}
            </StatusBadge>
          </div>
        )}
      </div>

      {!planning.non_medical_required && planning.non_medical_total > 0 ? (
        <div
          data-testid="order-planning-non-medical-hint"
          className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-900"
        >
          {tx(
            `В плане немедицинских приёмов: ${planning.non_medical_total}. Если их нужно подтвердить до исполнения, включите «Немед. услуги».`,
            `Im Plan: ${planning.non_medical_total} nicht-medizinische(r) Termin(e). Sollen sie vor der Durchführung bestätigt sein, „Nicht-med. Services“ einschalten.`,
          )}
        </div>
      ) : null}

      {scopeError ? <Banner tone="error">{scopeError}</Banner> : null}
      {planningError ? <Banner tone="error">{planningError}</Banner> : null}

      <div
        role="tablist"
        aria-label={tx("Шаги планирования", "Planungsschritte")}
        data-testid="order-planning-steps"
        className="grid gap-2 @min-[42rem]:grid-cols-3"
      >
        {(
          [
            {
              key: "appointments" as const,
              number: "1",
              title: tx("Приёмы и клиники", "Termine & Kliniken"),
              badge: step1Badge,
              ready: step1Ready,
              icon: CalendarDays,
            },
            {
              key: "plan" as const,
              number: "2",
              title: tx("План пациенту и портал", "Plan & Patientenportal"),
              badge: step2Badge,
              ready: step2Ready,
              icon: Send,
            },
            {
              key: "interpreters" as const,
              number: "3",
              title: tx("Переводчики и подготовка", "Dolmetscher & Vorbereitung"),
              badge: step3Badge,
              ready: step3Ready,
              icon: Languages,
            },
          ] as const
        ).map((step) => {
          const isActive = activeStep === step.key;
          const Icon = step.icon;
          return (
            <button
              key={step.key}
              type="button"
              role="tab"
              aria-selected={isActive}
              data-testid={`order-planning-step-tab-${step.key}`}
              onClick={() => onStepChange(step.key)}
              className={cn(
                "flex min-w-0 items-center justify-between gap-2 rounded-xl border px-3 py-2 text-left transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                isActive
                  ? "border-foreground/35 bg-card shadow-[0_1px_2px_rgba(15,23,42,0.06)]"
                  : "border-border/70 bg-muted/15 hover:border-border hover:bg-muted/35",
              )}
            >
              <div className="flex min-w-0 flex-1 items-center gap-2.5">
                <span
                  aria-hidden="true"
                  className="shrink-0 font-mono text-2xl leading-none font-semibold tabular-nums text-[var(--dot,#ed6e2c)]"
                >
                  {step.number}
                </span>
                <Icon className="size-3.5 shrink-0 text-muted-foreground" />
                <span className="shrink-0 whitespace-nowrap text-xs font-semibold text-foreground">{step.title}</span>
                <StatusChip
                  tone={step.ready ? "success" : "warning"}
                  data-testid={`order-planning-step-status-${step.key}`}
                  className="ml-auto min-w-0 py-0 text-[11px] leading-[18px] [&>svg]:size-3"
                >
                  {step.ready ? (
                    <Check aria-hidden="true" />
                  ) : (
                    <CircleAlert aria-hidden="true" />
                  )}
                  <span className="truncate">{step.badge}</span>
                </StatusChip>
              </div>
            </button>
          );
        })}
      </div>

      {activeStep === "appointments" ? (
        <div className="space-y-3" data-testid="order-planning-step-panel-appointments">
          <div id={PLANNING_ANCHOR_IDS.appointments} className="scroll-mt-4">
            <OrderPlannedAppointments
              key={orderDetail.id}
              orderId={orderDetail.id}
              lang={lang}
              reloadNonce={reloadNonce}
              appointmentsHref={detailAppointmentsHref}
              canReleasePlan={canReleaseOrderPlan}
              showReleaseButton={false}
              onPortalStateChange={handlePortalStateChange}
              canPlan={Boolean(detailNewAppointmentHref)}
              canDraft={canDraftOrderPlan}
              createPaused={orderPaused}
              onAddToEstimate={onAddToEstimate}
              leadId={detailLeadId}
              patientId={detailPatientId}
              onAddNonMedical={
                canCreateNonMedicalAppointment && !orderPaused
                  ? (seed) => {
                      setNonMedicalNoticeState(null);
                      setNonMedicalDialogState({ orderId: orderDetail.id, seed });
                    }
                  : undefined
              }
              onEditNonMedical={
                detailPatientId
                  ? (appointmentId) => {
                      setNonMedicalNoticeState(null);
                      setNonMedicalDialogState({
                        orderId: orderDetail.id,
                        seed: { appointmentId },
                      });
                    }
                  : undefined
              }
              onChanged={onReload}
              programStart={orderDetail.date_from ?? null}
              programEnd={orderDetail.date_to ?? null}
            />
          </div>
          {nonMedicalNotice ? <Banner tone="warning">{nonMedicalNotice}</Banner> : null}

          {canReleaseOrderPlan && effectivePortalState.unreleased > 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900">
              <span>
                {tx(
                  `В портале пациента ещё не показаны приёмы: ${effectivePortalState.unreleased}. Опубликуйте план и зафиксируйте согласование на шаге 2.`,
                  `Noch nicht im Patientenportal sichtbar: ${effectivePortalState.unreleased} Termin(e). Im Schritt 2 freigeben und abstimmen.`,
                )}
              </span>
              <Button
                type="button"
                size="sm"
                className="h-7 rounded-md text-xs"
                onClick={() => onStepChange("plan")}
              >
                {tx("Перейти к шагу 2", "Zu Schritt 2")}
                <ArrowRight className="size-3.5" />
              </Button>
            </div>
          ) : null}

          {detailPatientId &&
          (Boolean(detailNewAppointmentHref) ||
            planning.non_medical_required ||
            planning.non_medical_total > 0) ? (
            <div
              id={PLANNING_ANCHOR_IDS.nonMedical}
              data-testid="order-planning-non-medical-card"
              className={cn(
                "scroll-mt-4 rounded-lg border p-3",
                planning.non_medical_required && planning.non_medical_confirmed === 0
                  ? "border-amber-300 bg-amber-50/35 dark:border-amber-800/70 dark:bg-amber-950/20"
                  : "border-border bg-card",
              )}
            >
              <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-semibold text-foreground">
                    {tx("Немедицинские услуги и консьерж", "Nicht-medizinische Services & Concierge")}
                  </span>
                  {planning.non_medical_required ? (
                    <StatusBadge
                      tone={planning.non_medical_confirmed > 0 ? "success" : "warning"}
                    >
                      {planning.non_medical_confirmed > 0
                        ? tx(
                            `Подтверждено: ${planning.non_medical_confirmed}`,
                            `Bestätigt: ${planning.non_medical_confirmed}`,
                          )
                        : tx(
                            "Нужно подтверждённое бронирование",
                            "Bestätigte Buchung erforderlich",
                          )}
                    </StatusBadge>
                  ) : null}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {canCreateNonMedicalAppointment ? (
                    <Button
                      type="button"
                      size="sm"
                      data-testid="order-planning-add-non-medical-appointment"
                      className="h-7 gap-1 text-xs"
                      disabled={orderPaused}
                      title={orderPaused ? pausedTitle : undefined}
                      onClick={() => {
                        setNonMedicalNoticeState(null);
                        setNonMedicalDialogState({
                          orderId: orderDetail.id,
                          seed: { mode: "non_medical" },
                        });
                      }}
                    >
                      <Plus className="size-3.5" />
                      {tx("Немедицинский приём", "Nicht-med. Termin")}
                    </Button>
                  ) : null}
                  {canCreateConciergeService ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      data-testid="order-planning-add-concierge-service"
                      className="h-7 gap-1 border-teal-300/80 bg-background text-xs text-teal-900 hover:bg-teal-50 dark:border-teal-800 dark:text-teal-200 dark:hover:bg-teal-950/40"
                      disabled={orderPaused}
                      title={orderPaused ? pausedTitle : undefined}
                      onClick={() => {
                        setNonMedicalNoticeState(null);
                        setNonMedicalDialogState({
                          orderId: orderDetail.id,
                          seed: { mode: "concierge" },
                        });
                      }}
                    >
                      <Plus className="size-3.5" />
                      {tx("Консьерж-услуга", "Concierge-Service")}
                    </Button>
                  ) : null}
                  {conciergeCreateHref ? (
                    <StaffLink
                      to={conciergeCreateHref}
                      className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
                    >
                      {tx("Все услуги", "Alle Services")}
                      <ArrowUpRight className="size-3.5" />
                    </StaffLink>
                  ) : null}
                </div>
              </div>
              {planning.non_medical_required && planning.non_medical_confirmed === 0 ? (
                <p className="mb-2 text-xs leading-5 text-amber-900 dark:text-amber-200">
                  {tx(
                    "Добавьте немедицинский приём (трансфер, отель, сопровождение) и подтвердите его, либо создайте и подтвердите консьерж-услугу для этого заказа. Если немедицинские услуги не нужны — снимите галочку «Немед. услуги» выше.",
                    "Legen Sie einen nicht-medizinischen Termin (Transfer, Hotel, Begleitung) an und bestätigen Sie ihn, oder erstellen und bestätigen Sie einen Concierge-Service für diesen Auftrag. Werden keine benötigt, oben „Nicht-med. Services“ abwählen.",
                  )}
                </p>
              ) : null}
              <Suspense fallback={null}>
                <OrderConciergeServicesList
                  orderId={orderDetail.id}
                  patientId={detailPatientId}
                  lang={lang}
                  reloadNonce={reloadNonce}
                />
              </Suspense>
            </div>
          ) : null}
        </div>
      ) : null}

      {activeStep === "plan" ? (
        <div className="space-y-3" data-testid="order-planning-step-panel-plan">
          {detailPatientId ? (
            <section
              data-testid="order-plan-portal-card"
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border bg-muted/15 px-3.5 py-3"
            >
              <div className="min-w-0 space-y-0.5">
                <div className="flex items-center gap-1.5 text-xs font-semibold text-foreground">
                  <Eye className="size-3.5 text-muted-foreground" />
                  {tx("Видимость плана в портале пациента", "Sichtbarkeit im Patientenportal")}
                </div>
                <p className="text-xs text-muted-foreground">
                  {effectivePortalState.unreleased > 0
                    ? tx(
                        `Скрыто от пациента приёмов: ${effectivePortalState.unreleased}. Нажмите «Показать план пациенту», чтобы пациент увидел расписание в портале.`,
                        `Noch für den Patienten verborgen: ${effectivePortalState.unreleased} Termin(e). Mit «Plan dem Patienten zeigen» im Portal freigeben.`,
                      )
                    : !hasAnyAppointments
                      ? tx(
                          "Запланированных приёмов пока нет — добавьте приёмы на шаге 1.",
                          "Noch keine Termine geplant – legen Sie diese in Schritt 1 an.",
                        )
                      : tx(
                          "Все запланированные приёмы уже видны пациенту в портале.",
                          "Alle geplanten Termine sind für den Patienten im Portal sichtbar.",
                        )}
                </p>
                {portalReleaseError ? (
                  <p className="text-xs font-medium text-destructive">{portalReleaseError}</p>
                ) : null}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {hasAnyAppointments &&
                effectivePortalState.unreleased === 0 &&
                effectivePortalState.pendingDrafts === 0 ? (
                  <span className="inline-flex items-center gap-1 text-xs font-medium text-muted-foreground">
                    <CheckCircle2 aria-hidden className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                    {tx("Опубликовано в портале", "Im Portal freigegeben")}
                  </span>
                ) : null}
                {canReleaseOrderPlan ? (
                  <PlanReleaseButton
                    count={effectivePortalState.unreleased}
                    busy={releasingPortal}
                    lang={lang}
                    onRelease={() => setConfirmPortalReleaseOrderId(orderDetail.id)}
                    pendingDrafts={effectivePortalState.pendingDrafts}
                    onShowDrafts={() => onStepChange("appointments")}
                  />
                ) : null}
              </div>

              {confirmPortalRelease &&
              effectivePortalState.unreleased > 0 &&
              effectivePortalState.pendingDrafts === 0 ? (
                <DirtyDismissConfirmDialog
                  open
                  title={tx("Показать план пациенту?", "Plan dem Patienten zeigen?")}
                  message={tx(
                    `Пациент увидит в портале приёмы плана (${effectivePortalState.unreleased}) и получит уведомление. Раздел «Мои визиты» открыт в портале только при активном тарифе в заказе.`,
                    `Der Patient sieht die Termine des Plans (${effectivePortalState.unreleased}) im Portal und wird benachrichtigt. Der Bereich «Meine Termine» ist im Portal nur mit einem aktiven Tarif im Auftrag geöffnet.`,
                  )}
                  cancelLabel={tx("Отмена", "Abbrechen")}
                  confirmLabel={tx("Показать", "Zeigen")}
                  confirmDisabled={releasingPortal}
                  onCancel={() => setConfirmPortalReleaseOrderId(null)}
                  onConfirm={handleReleaseToPortal}
                />
              ) : null}
            </section>
          ) : null}

          <div id={PLANNING_ANCHOR_IDS.planAgreement} className="scroll-mt-4">
            <Suspense
              fallback={
                <div className="flex items-center gap-2 rounded-xl border border-border bg-card p-3 text-xs text-muted-foreground">
                  <LoaderCircle className="size-3.5 animate-spin" />
                  {tx("Загружаем план…", "Plan wird geladen…")}
                </div>
              }
            >
              <OrderPlanAgreement
                key={orderDetail.id}
                orderId={orderDetail.id}
                patientId={detailPatientId}
                lang={lang}
                status={planning.treatment_plan_status}
                note={planning.treatment_plan_note}
                statusUpdatedAt={planning.treatment_plan_status_updated_at}
                statusUpdatedByName={planning.treatment_plan_status_updated_by_name}
                appointmentsLastAddedAt={planning.appointments_last_added_at}
                canEdit={canEditPlanAgreement}
                reloadNonce={reloadNonce}
                onChanged={onReload}
              />
            </Suspense>
          </div>
        </div>
      ) : null}

      {activeStep === "interpreters" ? (
        <div className="space-y-3" data-testid="order-planning-step-panel-interpreters">
          <div
            id={PLANNING_ANCHOR_IDS.interpreters}
            className="scroll-mt-4 space-y-2 empty:hidden"
          >
            <Suspense
              fallback={
                <div className="flex items-center gap-2 rounded-xl border border-border bg-card p-3 text-xs text-muted-foreground">
                  <LoaderCircle className="size-3.5 animate-spin" />
                  {tx("Загружаем переводчиков…", "Dolmetscher werden geladen…")}
                </div>
              }
            >
              {!interpretersByDayShown || interpreterDaysEmpty ? (
                <OrderInterpreterCallout
                  orderId={orderDetail.id}
                  patientId={detailPatientId}
                  lang={lang}
                  reloadNonce={reloadNonce}
                  planning={planning}
                  appointmentsHref={detailAppointmentsHref}
                  onNavigate={onNavigate}
                />
              ) : null}

              <OrderInterpretersByDay
                orderId={orderDetail.id}
                patientId={detailPatientId}
                lang={lang}
                reloadNonce={reloadNonce}
                locked={orderStepsLocked}
                onChanged={onReload}
                onEmptyChange={onInterpreterDaysEmptyChange}
              />
            </Suspense>
          </div>

          <div
            id={PLANNING_ANCHOR_IDS.control}
            className={cn(
              "scroll-mt-4 rounded-xl border p-3.5",
              !prepDocsReady || !briefingReady
                ? "border-amber-300 bg-amber-50/35 dark:border-amber-800/70 dark:bg-amber-950/20"
                : "border-border bg-card",
            )}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-[13px] font-semibold text-foreground">
                <SectionHeading icon={SlidersHorizontal}>
                  {tx("Подготовительные документы и брифинг", "Vorbereitungsunterlagen & Briefing")}
                </SectionHeading>
              </h3>
              <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <span>{interpreterPlanningLine(planning, l)}</span>
                {detailDocumentsHref ? (
                  <StaffLink
                    to={detailDocumentsHref}
                    className="inline-flex items-center gap-1 font-medium text-primary hover:underline"
                  >
                    <FileText className="size-3.5" />
                    {tx("Документы заказа", "Auftragsdokumente")}
                  </StaffLink>
                ) : null}
              </div>
            </div>

            {canManagePhase ? (
              <div className="mt-3 grid gap-3 @min-[32rem]:grid-cols-2">
                <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
                  <span className="flex flex-wrap items-center justify-between gap-1.5">
                    <span>{l("orders_vorbereitungsunterlagen")}</span>
                    {!prepDocsReady ? (
                      <StatusBadge tone="warning">
                        {tx("Требует действия", "Offen")}
                      </StatusBadge>
                    ) : null}
                  </span>
                  <NativeComboboxSelect
                    aria-label={l("orders_vorbereitungsunterlagen")}
                    value={planningForm.preparationDocumentsStatus}
                    disabled={orderStepsLocked}
                    onChange={(event) =>
                      onPlanningFormChange((current) => ({
                        ...current,
                        preparationDocumentsStatus:
                          event.target.value as OrderPlanningFormState["preparationDocumentsStatus"],
                      }))
                    }
                    className={cn(
                      selectClassName,
                      "min-h-8 py-1 text-[13px]",
                      !prepDocsReady &&
                        planningForm.preparationDocumentsStatus === "pending" &&
                        "border-amber-400 bg-background",
                    )}
                  >
                    <option value="pending">
                      {preparationDocumentStatusLabel("pending")}
                    </option>
                    <option value="sent">
                      {preparationDocumentStatusLabel("sent")}
                    </option>
                    <option value="not_required">
                      {preparationDocumentStatusLabel("not_required")}
                    </option>
                  </NativeComboboxSelect>
                </label>

                <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
                  <span className="flex flex-wrap items-center justify-between gap-1.5">
                    <span>{l("orders_dolmetscher_briefing")}</span>
                    {planning.interpreter_required && !briefingReady ? (
                      <StatusBadge tone="warning">
                        {tx("Требует действия", "Offen")}
                      </StatusBadge>
                    ) : null}
                  </span>
                  <NativeComboboxSelect
                    aria-label={l("orders_dolmetscher_briefing")}
                    value={planningForm.interpreterBriefingStatus}
                    disabled={!planning.interpreter_required || orderStepsLocked}
                    onChange={(event) =>
                      onPlanningFormChange((current) => ({
                        ...current,
                        interpreterBriefingStatus:
                          event.target.value as OrderPlanningFormState["interpreterBriefingStatus"],
                      }))
                    }
                    className={cn(
                      selectClassName,
                      "min-h-8 py-1 text-[13px]",
                      planning.interpreter_required &&
                        !briefingReady &&
                        planningForm.interpreterBriefingStatus !== "completed" &&
                        "border-amber-400 bg-background",
                    )}
                  >
                    <option value="not_needed">
                      {interpreterBriefingStatusLabel("not_needed")}
                    </option>
                    <option value="pending">
                      {interpreterBriefingStatusLabel("pending")}
                    </option>
                    <option value="completed">
                      {interpreterBriefingStatusLabel("completed")}
                    </option>
                  </NativeComboboxSelect>
                </label>

                <div className="flex flex-wrap items-center justify-between gap-2 @min-[32rem]:col-span-2">
                  {!prepDirty && (!prepDocsReady || !briefingReady) && !orderStepsLocked ? (
                    <span className="text-xs text-amber-900 dark:text-amber-200">
                      {!prepDocsReady
                        ?
                          tx(
                            `Выберите «${preparationDocumentStatusLabel("sent")}» или «${preparationDocumentStatusLabel("not_required")}» для подготовительных документов и нажмите «Сохранить подготовку».`,
                            `Wählen Sie bei Vorbereitungsunterlagen „${preparationDocumentStatusLabel("sent")}“ oder „${preparationDocumentStatusLabel("not_required")}“ und klicken Sie auf „Vorbereitung speichern“.`,
                          )
                        : tx(
                            "Отметьте брифинг переводчика как завершённый и нажмите «Сохранить подготовку».",
                            "Markieren Sie das Dolmetscher-Briefing als abgeschlossen und klicken Sie auf „Vorbereitung speichern“.",
                          )}
                    </span>
                  ) : (
                    <span />
                  )}
                  <Button
                    type="button"
                    size="sm"
                    onClick={onSavePrepAndBriefing}
                    disabled={planningBusy || !prepDirty || orderStepsLocked}
                  >
                    {planningBusy ? (
                      <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                    ) : null}
                    {tx("Сохранить подготовку", "Vorbereitung speichern")}
                  </Button>
                </div>
              </div>
            ) : (
              <dl className="mt-3 grid gap-3 text-xs sm:grid-cols-2">
                <div>
                  <dt className="text-muted-foreground">
                    {l("orders_vorbereitungsunterlagen")}
                  </dt>
                  <dd className="mt-0.5 font-medium text-foreground">
                    {preparationDocumentStatusLabel(
                      planning.preparation_documents_status,
                    )}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">
                    {l("orders_dolmetscher_briefing")}
                  </dt>
                  <dd className="mt-0.5 font-medium text-foreground">
                    {interpreterBriefingStatusLabel(
                      planning.interpreter_briefing_status,
                    )}
                  </dd>
                </div>
              </dl>
            )}
          </div>
        </div>
      ) : null}

      {detailPatientId && nonMedicalDialogSeed !== null ? (
        <Suspense fallback={null}>
          <OrderNonMedicalAppointmentDialog
            open
            orderId={orderDetail.id}
            patientId={detailPatientId}
            seed={nonMedicalDialogSeed}
            lang={lang}
            orderPeriod={orderPeriod}
            canCreateCalendarSlot={canCreateNonMedicalAppointment}
            onClose={() => setNonMedicalDialogState(null)}
            onCreated={(notice) => {
              setNonMedicalNoticeState({ orderId: orderDetail.id, text: notice });
              onReload();
            }}
          />
        </Suspense>
      ) : null}
    </section>
  );
}
