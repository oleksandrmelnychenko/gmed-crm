import {
  ScreenTranslateButton,
  ScreenTranslationDisclaimer,
  useScreenTranslation,
} from "@/components/screen-translation";
import { PortalListItem as ListItem, PortalDateChip, PortalSection as Section, PortalComplete } from "./ui/portal-page-layout";
import { startTransition, useCallback, useEffect, useMemo, useReducer, useState } from "react";
import {
  ArrowUpRight,
  CircleAlert,
  ClipboardCheck,
  CalendarDays,
  Download,
  FileText,
  LayoutGrid,
  LoaderCircle,
  MessageSquare,
  ReceiptText,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Video,
} from "lucide-react";

import { useVideoCall } from "@/components/video-call/video-call-provider";
import { Button, buttonVariants } from "@/components/ui/button";
import { StaffLink } from "@/components/staff-link";
import { StatusChip } from "@/components/ui/status-chip";
import {
  Banner,
  CountBadge,
  EmptyCell,
  PageHeader,
  StatusBadge,
  TabLoader,
  TabShell,
  tokens,
} from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import { formatPluralCount, useLang, type Translations } from "@/lib/i18n";
import { usePortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  formatAppointmentVideoCallSummary,
  isWithinAppointmentCallWindow,
  useAppointmentWindowTick,
} from "@/lib/video-call/appointment-window";
import { videoCallTexts } from "@/lib/video-call/texts";
import { localizeRequiredDocumentLabel } from "@/lib/required-document-labels";
import {
  downloadPatientPortalExport,
  fetchPatientPortalWorkspace,
  runWithFinally,
} from "@/pages/patients/data/portal-api";
import {
  conciergeServiceStatusTone,
  feedbackStatusTone,
  invoiceStatusTone,
  nextActionTone,
  portalAppointmentPlaceLabel,
  portalInvoiceIsThirdParty,
  portalServiceStatus,
  portalThirdPartyPayerLabel,
  portalUpcomingServices,
  privacyStatusTone,
  recommendationStatusTone,
  usePortalLabels,
  portalRecommendationDoctor,
} from "@/pages/patients/model/portal-shared";
import {
  isMultiDayAppointment,
  multiDayAppointmentLabel,
} from "@/pages/appointments/model/appointment-span";
import { isUpcomingPortalAppointment } from "@/pages/appointments/model/portal-appointment-visibility";
import {
  formatNextActionKind,
  nextActionButtonLabel,
  nextActionDescription,
} from "@/pages/patients/model/portal-next-actions";
import type {
  PortalAppointmentItem,
  PortalConciergeServiceItem,
  PortalDocumentAlertsSummary,
  PortalDocumentItem,
  PortalFeedbackItem,
  PortalInvoiceItem,
  PortalNextActionItem,
  PortalPrivacyRequest,
  PortalRecommendationItem,
} from "@/pages/patients/model/portal-shared";
import { cn } from "@/lib/utils";
import { PortalPayOnlineButton } from "@/pages/patients/ui/portal-pay-online-button";
import type { OwnMeasurements } from "@/pages/patients/ui/portal-vitals-model";
import { PortalVitalsTrends, type PortalVitalPoint } from "@/pages/patients/ui/portal-vitals-trends";
import { portalRequiredDocumentProgress } from "@/pages/patients/model/portal-required-documents";
import { portalServiceContext } from "./model/portal-service-context";

const PATIENT_DASHBOARD_REALTIME_EVENTS = [
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment_request.created",
  "appointment_request.reviewed",
  "appointment_request.converted",
  "appointment_request.cancelled",
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "document.uploaded",
  "document.payment_proof_uploaded",
  "document.generated",
  "document.updated",
  "document.deleted",
  "document.portal_released",
  "document.portal_revoked",
  "document.confirmed",
  "document.translation_requested",
  "document.translation_updated",
  "recommendation.created",
  "recommendation.updated",
  "recommendation.patient_decision",
  "recommendation.appointment_requested",
  "invoice.created",
  "invoice.status_changed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "privacy_request.created",
  "privacy_request.reviewed",
  "privacy_request.executed",
  "feedback.submitted",
  "feedback.reviewed",
  "order.phase_changed",
  "order.followup_flow_updated",
  "order.external_invoice_overdue",
  "video_call.ringing",
  "video_call.updated",
  "video_call.ended",
] as const;

function invoiceAmountsVisible(invoice: PortalInvoiceItem) {
  return invoice.portal_visibility?.amounts_visible_to_patient ?? true;
}

/**
 * Whether an invoice is still open. With hidden amounts the balance is not
 * sent, so the status decides — the tile "My invoices" lost its number and
 * the card read "Open: not set" (global QA 2026-11-10).
 */
function isOpenInvoice(invoice: PortalInvoiceItem) {
  if (portalInvoiceIsThirdParty(invoice)) return false;
  if (invoiceAmountsVisible(invoice)) return Number(invoice.amount_to_pay ?? invoice.balance_due ?? 0) > 0;
  return ["sent", "partially_paid", "overdue"].includes(invoice.display_status ?? invoice.status);
}

function nextActionPriorityRank(priority?: string | null) {
  switch (priority) {
    case "urgent":
      return 0;
    case "high":
      return 1;
    case "normal":
      return 2;
    case "low":
      return 3;
    default:
      return 4;
  }
}

function compareNextActions(a: PortalNextActionItem, b: PortalNextActionItem) {
  const priorityDiff = nextActionPriorityRank(a.priority) - nextActionPriorityRank(b.priority);
  if (priorityDiff !== 0) return priorityDiff;
  const aDue = a.due_at ? Date.parse(a.due_at) : Number.POSITIVE_INFINITY;
  const bDue = b.due_at ? Date.parse(b.due_at) : Number.POSITIVE_INFINITY;
  return aDue - bDue;
}

interface PatientDashboardState {
  loading: boolean;
  refreshing: boolean;
  documents: PortalDocumentItem[];
  documentAlerts: PortalDocumentAlertsSummary | null;
  appointments: PortalAppointmentItem[];
  services: PortalConciergeServiceItem[];
  invoices: PortalInvoiceItem[];
  recommendations: PortalRecommendationItem[];
  nextActions: PortalNextActionItem[];
  requests: PortalPrivacyRequest[];
  feedback: PortalFeedbackItem[];
  error: string;
  loadFailed: boolean;
  failedCount: number;
  nextActionsFailed: boolean;
  version: number;
  exportBusy: boolean;
}

type PatientDashboardAction =
  | Partial<PatientDashboardState>
  | ((current: PatientDashboardState) => Partial<PatientDashboardState>);

const INITIAL_PATIENT_DASHBOARD_STATE: PatientDashboardState = {
  loading: true,
  refreshing: false,
  documents: [],
  documentAlerts: null,
  appointments: [],
  services: [],
  invoices: [],
  recommendations: [],
  nextActions: [],
  requests: [],
  feedback: [],
  error: "",
  loadFailed: false,
  failedCount: 0,
  nextActionsFailed: false,
  version: 0,
  exportBusy: false,
};

function patientDashboardReducer(
  current: PatientDashboardState,
  action: PatientDashboardAction,
): PatientDashboardState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

const PORTAL_DASHBOARD_EN: Partial<Translations> = {
  nav_portal_overview: "Overview",
  portal_dashboard_amount: "Amount",
  portal_dashboard_contact_care_team: "Contact care team",
  portal_dashboard_due: "Due",
  portal_dashboard_due_2: "Due by",
  portal_dashboard_export_my_data: "Export my data",
  portal_dashboard_failed_to_export_patient_data: "Failed to export patient data.",
  portal_dashboard_failed_to_load_portal_workspace: "Failed to load the portal overview.",
  portal_dashboard_fulfilled: "Fulfilled",
  portal_dashboard_general_feedback: "General feedback",
  portal_dashboard_missing_required_document_one: "{count} required document is still missing",
  portal_dashboard_missing_required_document_many: "{count} required documents are still missing",
  portal_dashboard_my_services: "My services",
  portal_dashboard_next_actions: "Next steps",
  portal_dashboard_next_action_appointment_request: "Appointment request",
  portal_dashboard_next_action_concierge_service: "Concierge service",
  portal_dashboard_next_action_document_confirmation: "Document confirmation",
  portal_dashboard_next_action_document_confirmation_hint: "Please review the released document and confirm receipt.",
  portal_dashboard_next_action_feedback_request: "Feedback",
  portal_dashboard_next_action_invoice_payment: "Invoice payment",
  portal_dashboard_next_action_invoice_payment_hint: "Open invoice awaiting settlement.",
  portal_dashboard_next_action_package_approval: "Package approval",
  portal_dashboard_next_action_privacy_request: "Privacy request",
  portal_dashboard_next_action_recommendation_decision: "Medical recommendation",
  portal_dashboard_next_action_upcoming_appointment: "Upcoming visit",
  portal_dashboard_no_due_date: "No due date",
  portal_dashboard_no_feedback_submitted_yet: "No feedback submitted yet.",
  portal_dashboard_no_invoices_released_to_the_portal_yet: "No invoices released to the portal yet.",
  portal_dashboard_no_open_portal_actions_right_now: "No open actions right now.",
  portal_dashboard_no_privacy_requests_submitted_yet: "No privacy requests submitted yet.",
  portal_dashboard_no_recommendations_released_yet: "No medical recommendations released yet.",
  portal_dashboard_no_services_yet: "No services yet.",
  portal_dashboard_open: "Open",
  portal_dashboard_open_all: "View all",
  portal_dashboard_open_appointments: "Open visits",
  portal_dashboard_open_documents: "Open documents",
  portal_dashboard_open_invoices: "Open invoices",
  portal_dashboard_open_recommendations: "Open recommendations",
  portal_dashboard_priority: "Priority",
  portal_dashboard_privacy_request_history: "Privacy requests",
  portal_dashboard_recent_feedback: "Recent feedback",
  portal_dashboard_recommendations: "Medical recommendations",
  portal_dashboard_refresh: "Refresh",
  portal_dashboard_requested: "Requested",
  portal_dashboard_required_documents: "Required documents",
  portal_dashboard_upload_the_missing_items_in_the_portal_so_your_care_team_can_con:
    "Please upload the missing documents in the portal so your care team can proceed.",
  portal_invoices_hidden: "Hidden",
};

const PORTAL_DASHBOARD_ES: Partial<Translations> = {
  nav_portal_overview: "Resumen",
  portal_dashboard_amount: "Importe",
  portal_dashboard_contact_care_team: "Contactar con el equipo",
  portal_dashboard_due: "Vencimiento",
  portal_dashboard_due_2: "Vence el",
  portal_dashboard_export_my_data: "Exportar mis datos",
  portal_dashboard_failed_to_export_patient_data: "No se pudieron exportar los datos del paciente.",
  portal_dashboard_failed_to_load_portal_workspace: "No se pudo cargar el resumen del portal.",
  portal_dashboard_fulfilled: "Completados",
  portal_dashboard_general_feedback: "Comentario general",
  portal_dashboard_missing_required_document_one: "Falta {count} documento obligatorio",
  portal_dashboard_missing_required_document_many: "Faltan {count} documentos obligatorios",
  portal_dashboard_my_services: "Mis servicios",
  portal_dashboard_next_actions: "Próximos pasos",
  portal_dashboard_next_action_appointment_request: "Solicitud de cita",
  portal_dashboard_next_action_concierge_service: "Servicio de conserjería",
  portal_dashboard_next_action_document_confirmation: "Confirmación de documento",
  portal_dashboard_next_action_document_confirmation_hint: "Revise el documento publicado y confirme su recepción.",
  portal_dashboard_next_action_feedback_request: "Valoración",
  portal_dashboard_next_action_invoice_payment: "Pago de factura",
  portal_dashboard_next_action_invoice_payment_hint: "Factura pendiente de pago.",
  portal_dashboard_next_action_package_approval: "Aprobación de paquete",
  portal_dashboard_next_action_privacy_request: "Solicitud de privacidad",
  portal_dashboard_next_action_recommendation_decision: "Recomendación médica",
  portal_dashboard_next_action_upcoming_appointment: "Próxima cita",
  portal_dashboard_no_due_date: "Sin fecha límite",
  portal_dashboard_no_feedback_submitted_yet: "Aún no se han enviado comentarios.",
  portal_dashboard_no_invoices_released_to_the_portal_yet: "Aún no hay facturas publicadas en el portal.",
  portal_dashboard_no_open_portal_actions_right_now: "No hay tareas pendientes en este momento.",
  portal_dashboard_no_privacy_requests_submitted_yet: "Aún no se han enviado solicitudes de privacidad.",
  portal_dashboard_no_recommendations_released_yet: "Aún no hay recomendaciones médicas publicadas.",
  portal_dashboard_no_services_yet: "Aún no hay servicios.",
  portal_dashboard_open: "Pendiente",
  portal_dashboard_open_all: "Ver todo",
  portal_dashboard_open_appointments: "Abrir citas",
  portal_dashboard_open_documents: "Abrir documentos",
  portal_dashboard_open_invoices: "Abrir facturas",
  portal_dashboard_open_recommendations: "Abrir recomendaciones",
  portal_dashboard_priority: "Prioritarias",
  portal_dashboard_privacy_request_history: "Solicitudes de privacidad",
  portal_dashboard_recent_feedback: "Comentarios recientes",
  portal_dashboard_recommendations: "Recomendaciones médicas",
  portal_dashboard_refresh: "Actualizar",
  portal_dashboard_requested: "Solicitado",
  portal_dashboard_required_documents: "Documentos obligatorios",
  portal_dashboard_upload_the_missing_items_in_the_portal_so_your_care_team_can_con:
    "Suba los documentos que faltan en el portal para que su equipo médico pueda continuar.",
  portal_invoices_hidden: "Oculto",
};

const PORTAL_DASHBOARD_UI_EN: Record<string, string> = {
  portal_documents_own_complete_consents_pending: "All your documents have been uploaded.",
  portal_documents_consent_sent_by_gmed: "Consent forms are sent by GMED for signature.",
  portal_recommendation_valid_to: "Valid until {date}",
  feedback_nps_label: "NPS",
};

const PORTAL_DASHBOARD_UI_ES: Record<string, string> = {
  portal_documents_own_complete_consents_pending: "Todos sus documentos ya están subidos.",
  portal_documents_consent_sent_by_gmed: "GMED envía los consentimientos para su firma.",
  portal_recommendation_valid_to: "Válido hasta {date}",
  feedback_nps_label: "NPS",
};

// List rows inside a card are divided lines, not cards of their own.
const ROW = "rounded-none border-0 border-b border-border/60 bg-transparent px-0 py-2.5 shadow-none first:pt-0 last:border-b-0 last:pb-0";

function usePatientDashboardPageContent() {
  const {
    conciergeServiceKindLabel,
    feedbackStatusLabel,
    formatPortalCurrency,
    formatPortalDate,
    portalStatusLabel,
    privacyRequestLabel,
    recommendationPriorityLabel,
    recommendationTypeLabel,
  } = usePortalLabels();
  const { lang, t: baseT } = useLang();
  const { portalLang, ptx } = usePortalLang();
  const videoCall = useVideoCall();
  const callTexts = videoCallTexts(portalLang);
  const [joiningAppointmentId, setJoiningAppointmentId] = useState<string | null>(null);
  const t = useMemo<Translations>(() => {
    if (portalLang === "en") return { ...baseT, ...PORTAL_DASHBOARD_EN };
    if (portalLang === "es") return { ...baseT, ...PORTAL_DASHBOARD_ES };
    return baseT;
  }, [baseT, portalLang]);
  const [dashboardState, dispatchDashboardState] = useReducer(
    patientDashboardReducer,
    INITIAL_PATIENT_DASHBOARD_STATE,
  );
  const {
    appointments,
    documentAlerts,
    error,
    exportBusy,
    failedCount,
    feedback,
    invoices,
    loadFailed,
    loading,
    nextActions,
    nextActionsFailed,
    recommendations,
    refreshing,
    requests,
    services,
    version,
  } = dashboardState;
  const [vitals, setVitals] = useState<PortalVitalPoint[]>([]);
  const [ownVitals, setOwnVitals] = useState<OwnMeasurements | null>(null);
  const loadOwnVitals = useCallback(async () => {
    // Refused in a closed cabinet: the clinic's values stay, without own ones.
    // Anything but the expected answer must not take the overview down with it.
    const value = await apiFetch<OwnMeasurements>("/me/measurements", { cache: "no-store" }).catch(() => null);
    setOwnVitals(value && Array.isArray(value.widgets) && Array.isArray(value.entries) ? value : null);
  }, []);
  useEffect(() => { void loadOwnVitals(); }, [loadOwnVitals, version]);
  useEffect(() => {
    let cancelled = false;
    apiFetch<{ vitals_history?: PortalVitalPoint[] }>("/me/clinical", { cache: "no-store" })
      .then((value) => { if (!cancelled) setVitals(value.vitals_history ?? []); })
      .catch(() => { if (!cancelled) setVitals([]); });
    return () => { cancelled = true; };
  }, [version]);
  const l = useCallback(
    (key: string) => {
      if (portalLang === "en" && key in PORTAL_DASHBOARD_UI_EN) return PORTAL_DASHBOARD_UI_EN[key];
      if (portalLang === "es" && key in PORTAL_DASHBOARD_UI_ES) return PORTAL_DASHBOARD_UI_ES[key];
      return baseT.uiText[key] ?? key;
    },
    [baseT, portalLang],
  );

  const refreshWorkspace = useCallback(() => {
    clearApiCache("/me/appointments");
    clearApiCache("/me/appointment-requests");
    clearApiCache("/me/concierge-services");
    clearApiCache("/me/documents");
    clearApiCache("/me/document-alerts");
    clearApiCache("/me/invoices");
    clearApiCache("/me/recommendations");
    clearApiCache("/me/next-actions");
    clearApiCache("/me/translation-requests");
    clearApiCache("/me/privacy-requests");
    clearApiCache("/me/feedback");
    clearApiCache("/me/followup-milestones");
    clearApiCache("/me/clinical");
    dispatchDashboardState((current) => ({ version: current.version + 1 }));
  }, []);

  useRealtimeSubscription(PATIENT_DASHBOARD_REALTIME_EVENTS, refreshWorkspace);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchDashboardState((current) => ({
        refreshing: !current.loading,
        error: "",
      }));

      try {
        const workspace = await fetchPatientPortalWorkspace();

        if (cancelled) return;
        startTransition(() =>
          dispatchDashboardState({
            appointments: workspace.appointments,
            services: workspace.services,
            documents: workspace.documents,
            documentAlerts: workspace.documentAlerts,
            invoices: workspace.invoices,
            recommendations: workspace.recommendations,
            nextActions: workspace.nextActions,
            requests: workspace.privacyRequests,
            feedback: workspace.feedback,
            error: "",
            loadFailed: false,
            failedCount: workspace.failedCount,
            nextActionsFailed: workspace.nextActionsFailed,
            loading: false,
            refreshing: false,
          }),
        );
      } catch (err) {
        if (cancelled) return;
        dispatchDashboardState({
          error: err instanceof Error ? err.message : t.portal_dashboard_failed_to_load_portal_workspace,
          loadFailed: true,
          failedCount: 0,
          nextActionsFailed: true,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [t.portal_dashboard_failed_to_load_portal_workspace, version]);

  const upcomingAppointmentItems = useMemo(
    () =>
      appointments
        .filter((item) => isUpcomingPortalAppointment(item))
        .toSorted((a, b) =>
          `${a.date} ${a.time_start ?? ""}`.localeCompare(`${b.date} ${b.time_start ?? ""}`),
        ),
    [appointments],
  );
  const appointmentsById = useMemo(
    () => new Map(appointments.map((item) => [item.id, item])),
    [appointments],
  );
  const recentFeedback = useMemo(() => feedback.slice(0, 4), [feedback]);
  const recentServices = useMemo(() => portalUpcomingServices(services, 4), [services]);
  const openInvoices = useMemo(() => invoices.filter((item) => isOpenInvoice(item)), [invoices]);
  const recentInvoices = useMemo(() => openInvoices.slice(0, 4), [openInvoices]);
  const overviewActions = useMemo(
    () => nextActions.filter((item) => item.kind !== "invoice_payment" && item.kind !== "upcoming_appointment"),
    [nextActions],
  );
  const topNextActions = useMemo(
    () => overviewActions.toSorted(compareNextActions).slice(0, 6),
    [overviewActions],
  );
  const urgentNextActionCount = useMemo(
    () => overviewActions.filter((item) => ["urgent", "high"].includes(item.priority)).length,
    [overviewActions],
  );
  const nextActionKindSummary = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of overviewActions) {
      counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1);
    }
    return Array.from(counts.entries());
  }, [overviewActions]);
  const requiredDocuments = useMemo(
    () => (documentAlerts ? portalRequiredDocumentProgress(documentAlerts) : null),
    [documentAlerts],
  );
  const activeRecommendations = useMemo(
    () => recommendations.filter((item) => !["completed", "declined", "cancelled", "superseded"].includes(item.status)),
    [recommendations],
  );
  const recentRecommendations = useMemo(() => activeRecommendations.slice(0, 4), [activeRecommendations]);
  const hasActiveOnlineAppointment = useMemo(
    () => upcomingAppointmentItems.some((item) => Boolean(item.is_online) && item.status !== "cancelled"),
    [upcomingAppointmentItems],
  );
  const nowMs = useAppointmentWindowTick(hasActiveOnlineAppointment);
  async function handleJoinOnlineAppointment(appointmentId: string) {
    if (joiningAppointmentId) return;
    setJoiningAppointmentId(appointmentId);
    try {
      await videoCall.openAppointmentCall(appointmentId);
    } finally {
      setJoiningAppointmentId(null);
    }
  }
  const upcomingEvents = useMemo(() => {
    const today = appDateKey();
    const visits = upcomingAppointmentItems.map((item) => ({
      key: `visit-${item.id}`,
      date: item.date.slice(0, 10),
      time: item.time_start ?? null,
      span: isMultiDayAppointment(item)
        ? {
            date: item.date,
            end_date: item.end_date,
            time_start: item.time_start,
            time_end: item.time_end,
          }
        : null,
      title: item.title,
      detail: portalAppointmentPlaceLabel(item),
      kindLabel: ptx({ de: "Termin", ru: "Визит", en: "Visit", es: "Cita" }),
      href: "/appointments",
      overdue: false,
      appointment: item,
    }));
    const instructions = activeRecommendations.filter((item) => item.due_at).map((item) => ({
      key: `recommendation-${item.recommendation_id || item.id}`,
      date: (item.due_at ?? "").slice(0, 10),
      time: null,
      span: null,
      title: item.title,
      detail: portalRecommendationDoctor(item) ?? "",
      kindLabel: ptx({
        de: "Ärztliche Empfehlung",
        ru: "Назначение врача",
        en: "Medical recommendation",
        es: "Recomendación médica",
      }),
      href: "/recommendations",
      overdue: (item.due_at ?? "").slice(0, 10) < today,
      appointment: null as PortalAppointmentItem | null,
    }));
    return [...visits, ...instructions].toSorted((a, b) => `${a.date} ${a.time ?? ""}`.localeCompare(`${b.date} ${b.time ?? ""}`)).slice(0, 8);
  }, [activeRecommendations, ptx, upcomingAppointmentItems]);
  const recentRequests = useMemo(() => requests.slice(0, 4), [requests]);

  function nextActionText(item: PortalNextActionItem) {
    if (item.kind === "upcoming_appointment") {
      const appointment = appointmentsById.get(item.entity_id);
      if (appointment) return portalAppointmentPlaceLabel(appointment);
    }
    return nextActionDescription(item, t);
  }

  async function handleExportData() {
    dispatchDashboardState({ exportBusy: true });
    await runWithFinally(
      async () => {
        try {
          await downloadPatientPortalExport();
        } catch (err) {
          dispatchDashboardState({
            error: err instanceof Error ? err.message : t.portal_dashboard_failed_to_export_patient_data,
          });
        }
      },
      () => {
        dispatchDashboardState({ exportBusy: false });
      },
    );
  }

  const translation = useScreenTranslation(
    [
      ...recentRecommendations.map((item) => item.title),
      ...upcomingEvents.map((item) => item.title),
      ...topNextActions.flatMap((item) => [item.title, item.kind === "recommendation" ? nextActionText(item) : null]),
      ...recentServices.map((item) => item.title),
    ],
    portalLang,
  );
  const { tr } = translation;

  if (loading) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  return (
    <TabShell className="portal-dashboard mt-0 w-full min-h-0 max-w-none space-y-3">
      <PageHeader
        title={t.nav_portal_overview}
        actions={
          <>
            <ScreenTranslateButton translation={translation} lang={portalLang} />
            <Button
              variant="outline"
              className={cn(tokens.control.primaryButton, "max-sm:h-auto max-sm:min-h-11 max-sm:whitespace-normal max-sm:px-3 max-sm:py-2 max-sm:text-center max-sm:leading-snug")}
              onClick={() => void handleExportData()}
              disabled={exportBusy}
            >
              {exportBusy ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : <Download className="size-4 shrink-0" />}
              {t.portal_dashboard_export_my_data}
            </Button>
            <Button
              variant="outline"
              className={cn(tokens.control.primaryButton, "max-sm:min-h-11")}
              onClick={refreshWorkspace}
            >
              {refreshing ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : <RefreshCw className="size-4 shrink-0" />}
              {t.portal_dashboard_refresh}
            </Button>
          </>
        }
      />

      <ScreenTranslationDisclaimer translation={translation} lang={portalLang} />

      {error ? (
        <Banner tone="error" withIcon>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>{error}</span>
            {loadFailed ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="min-h-10 gap-1.5 rounded-md px-3 text-xs sm:h-7 sm:min-h-0 sm:px-2.5 pointer-coarse:h-auto pointer-coarse:min-h-11"
                onClick={refreshWorkspace}
              >
                <RefreshCw className={cn("size-3.5", refreshing && "animate-spin")} />
                {ptx({ de: "Erneut versuchen", ru: "Повторить", en: "Try again", es: "Reintentar" })}
              </Button>
            ) : null}
          </div>
        </Banner>
      ) : null}

      {!loadFailed && failedCount > 0 ? (
        <Banner tone="warning" withIcon>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>
              {ptx({
                de: "Einige Bereiche konnten nicht geladen werden.",
                ru: "Часть разделов не удалось загрузить.",
                en: "Some sections could not be loaded.",
                es: "No se pudieron cargar algunas secciones.",
              })}
            </span>
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="min-h-10 gap-1.5 rounded-md px-3 text-xs sm:h-7 sm:min-h-0 sm:px-2.5 pointer-coarse:h-auto pointer-coarse:min-h-11"
              onClick={refreshWorkspace}
            >
              <RefreshCw className={cn("size-3.5", refreshing && "animate-spin")} />
              {ptx({ de: "Erneut versuchen", ru: "Повторить", en: "Try again", es: "Reintentar" })}
            </Button>
          </div>
        </Banner>
      ) : null}

        <Section
          className="portal-next-actions"
          icon={LayoutGrid}
          title={t.portal_dashboard_next_actions}
          accessory={
urgentNextActionCount > 0 ? <CountBadge>{t.portal_dashboard_priority}: {urgentNextActionCount}</CountBadge> : undefined
          }
        >
          <div className="portal-action-list">
            {topNextActions.length === 0 ? (
              loadFailed || nextActionsFailed ? (
                <EmptyCell>{t.portal_dashboard_failed_to_load_portal_workspace}</EmptyCell>
              ) : (
                <div className="py-3"><PortalComplete>{t.portal_dashboard_no_open_portal_actions_right_now}</PortalComplete></div>
              )
            ) : (
              topNextActions.map((item, index) => {
                const actionLinkClass = cn(
                  "portal-action-link inline-flex min-h-11 w-full items-center justify-center gap-2 rounded-lg px-3 py-2 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-8 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11",
                  index === 0
                    ? "bg-primary text-primary-foreground hover:bg-primary/90"
                    : "border border-border bg-card text-foreground hover:border-ring hover:bg-muted",
                );
                const actionLinkContent = (
                  <>
                    {nextActionButtonLabel(item, t)}
                    <ArrowUpRight aria-hidden="true" className="size-3.5 shrink-0" />
                  </>
                );
                return (
                <ListItem key={`${item.id}:${item.kind}:${item.entity_id}`} className={cn("portal-action-row flex flex-col gap-3 sm:flex-row sm:items-center", index === 0 && "portal-action-featured")}>
                  <div className="portal-action-content min-w-0 flex-1">
                    <div className="portal-action-badges flex flex-wrap items-center gap-2">
                      {item.kind !== "upcoming_appointment" || nextActionKindSummary.length > 1 ? <StatusBadge className={nextActionTone(item.kind, item.priority)}>
                        {formatNextActionKind(item.kind, t)}
                      </StatusBadge> : null}
                      {item.priority && item.priority !== "normal" ? <CountBadge>{recommendationPriorityLabel(item.priority)}</CountBadge> : null}
                    </div>
                    <p className="portal-action-title text-sm font-semibold text-foreground">{tr(item.title)}</p>
                    {nextActionText(item) ? (
                      <p className="portal-action-description mt-1 text-sm text-muted-foreground">{item.kind === "recommendation" ? tr(nextActionText(item)) : nextActionText(item)}</p>
                    ) : null}
                    {(item.due_at || item.amount) ? (
                      <div className="portal-action-meta mt-2 flex flex-wrap items-center gap-2">
                        {item.due_at ? (
                          item.kind === "recommendation" ? <PortalDateChip>{formatPortalDate(item.due_at)}</PortalDateChip> : <PortalDateChip timestamp={item.due_at} />
                        ) : null}
                        {item.amount ? (
                          <StatusChip tone="warning"><span>{t.portal_dashboard_amount}:</span> <span className="money">{formatPortalCurrency(item.amount, item.currency)}</span></StatusChip>
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                  <div className="flex w-full shrink-0 sm:w-auto sm:justify-end">
                    {/^https?:\/\//i.test(item.action_url) ? (
                      <a href={item.action_url} className={actionLinkClass}>
                        {actionLinkContent}
                      </a>
                    ) : (
                      <StaffLink to={item.action_url} className={actionLinkClass}>
                        {actionLinkContent}
                      </StaffLink>
                    )}
                  </div>
                </ListItem>
                );
              })
            )}
          </div>
        </Section>

      {documentAlerts && documentAlerts.configured_rule_count > 0 ? (
        documentAlerts.document_pack_complete || documentAlerts.missing_documents.length === 0 ? (
          null
        ) : requiredDocuments ? (
          // Own documents and consents are named apart: consents are not uploaded, GMED
          // sends them for signing (QA 2026-10-12 B2-13, global QA 2026-11-10).
          <Section
            icon={ClipboardCheck}
            title={t.portal_dashboard_required_documents}
            data-testid={requiredDocuments.ownMissing.length === 0 ? "portal-dashboard-consents-pending" : undefined}
            accessory={
              <div className="flex flex-wrap items-center justify-end gap-2">
                {requiredDocuments.ownTotal > 0 ? (
                  <CountBadge>
                    {t.portal_dashboard_fulfilled}: {requiredDocuments.ownFulfilled}/{requiredDocuments.ownTotal}
                  </CountBadge>
                ) : null}
                <StaffLink
                  to="/documents"
                  data-slot="button"
                  className={cn(buttonVariants({ variant: requiredDocuments.ownMissing.length > 0 ? "default" : "outline" }), "min-h-11 rounded-lg text-xs sm:h-8 sm:min-h-0 pointer-coarse:min-h-11")}
                >
                  {t.portal_dashboard_open_documents}
                </StaffLink>
              </div>
            }
          >
            <div className="space-y-2">
              {requiredDocuments.ownMissing.length === 0 ? (
                <PortalComplete>{l("portal_documents_own_complete_consents_pending")}</PortalComplete>
              ) : (
                <div className="flex flex-wrap items-center gap-2">
                  <CircleAlert aria-hidden="true" className="size-4 shrink-0 text-amber-600 dark:text-amber-400" />
                  <p className="min-w-0 flex-1 basis-48 text-sm font-medium text-foreground">
                    {portalLang === "en" || portalLang === "es"
                      ? (requiredDocuments.ownMissing.length === 1
                          ? t.portal_dashboard_missing_required_document_one
                          : t.portal_dashboard_missing_required_document_many
                        ).replace("{count}", String(requiredDocuments.ownMissing.length))
                      : formatPluralCount(lang, requiredDocuments.ownMissing.length, {
                          one: t.portal_dashboard_missing_required_document_one,
                          few: t.portal_dashboard_missing_required_document_many,
                          many: t.portal_dashboard_missing_required_document_many,
                        })}
                  </p>
                  {requiredDocuments.ownMissing.map((item) => (
                    <StatusBadge key={item.key} tone="warning">
                      {localizeRequiredDocumentLabel(item.key, item.label, l)}
                    </StatusBadge>
                  ))}
                </div>
              )}
              {requiredDocuments.consentsMissing.length > 0 ? (
                <p className={tokens.text.muted} data-testid="portal-dashboard-consent-hint">
                  {l("portal_documents_consent_sent_by_gmed")}
                </p>
              ) : null}
            </div>
          </Section>
        ) : null
      ) : null}

      <section className="grid items-start gap-3 lg:grid-cols-2">
        <div className="min-w-0 space-y-3">
        <Section
          icon={CalendarDays}
          title={ptx({
            de: "Anstehende Termine",
            ru: "Предстоящие события",
            en: "Upcoming events",
            es: "Próximos eventos",
          })}
          data-testid="portal-upcoming-events"
        >
          <div className="space-y-2">
            {upcomingEvents.length === 0 ? (
              <EmptyCell>
                {ptx({
                  de: "Keine anstehenden Termine.",
                  ru: "Предстоящих событий нет.",
                  en: "No upcoming events.",
                  es: "No hay próximos eventos.",
                })}
              </EmptyCell>
            ) : (
              upcomingEvents.map((item) => {
                const appt = item.appointment;
                const canJoinCall = Boolean(
                  videoCall.enabled && appt && isWithinAppointmentCallWindow(appt, nowMs),
                );
                return (
                <ListItem key={item.key} className={ROW}>
                  <StaffLink to={item.href} className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1.5 rounded-lg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                    <div className="min-w-0 flex-1 basis-56">
                      <p className="text-sm font-semibold text-foreground [overflow-wrap:anywhere]">{tr(item.title)}</p>
                      {item.detail ? <p className={cn("mt-0.5", tokens.text.muted)}>{item.detail}</p> : null}
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      <StatusChip>{item.kindLabel}</StatusChip>
                      {appt?.is_online ? (
                        <StatusChip tone="info" data-testid="portal-dashboard-online-badge">
                          <Video aria-hidden="true" className="size-3.5" />
                          {callTexts.online}
                        </StatusChip>
                      ) : null}
                      <PortalDateChip>
                        {item.span
                          ? multiDayAppointmentLabel(item.span, formatPortalDate)
                          : `${formatPortalDate(item.date)}${item.time ? ` · ${item.time.slice(0, 5)}` : ""}`}
                      </PortalDateChip>
                      {item.overdue ? (
                        <StatusChip tone="warning">
                          <CircleAlert aria-hidden="true" className="size-3.5" />
                          {ptx({ de: "Überfällig", ru: "Просрочено", en: "Overdue", es: "Vencido" })}
                        </StatusChip>
                      ) : null}
                    </div>
                  </StaffLink>
                  {appt && (appt.video_call || canJoinCall) ? (
                    <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
                      {appt.video_call ? (
                        <span
                          data-testid="portal-dashboard-video-call-history"
                          className="inline-flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums"
                        >
                          <Video aria-hidden="true" className="size-3.5 shrink-0" />
                          {formatAppointmentVideoCallSummary(appt.video_call, portalLang)}
                        </span>
                      ) : <span />}
                      {canJoinCall ? (
                        <Button
                          type="button"
                          size="sm"
                          data-testid="portal-dashboard-join-call"
                          className="min-h-11 gap-1.5 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                          disabled={joiningAppointmentId === appt.id || videoCall.snapshot.phase !== "idle"}
                          onClick={() => void handleJoinOnlineAppointment(appt.id)}
                        >
                          {joiningAppointmentId === appt.id ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : (
                            <Video aria-hidden="true" className="size-3.5" />
                          )}
                          {callTexts.join_call_short}
                        </Button>
                      ) : null}
                    </div>
                  ) : null}
                </ListItem>
                );
              })
            )}
          </div>
        </Section>

        </div>
        <div className="min-w-0 space-y-3">
        {recentInvoices.length > 0 ? (
        <Section
          icon={ReceiptText}
          title={ptx({
            de: "Offene Rechnungen",
            ru: "Неоплаченные счета",
            en: "Open invoices",
            es: "Facturas pendientes",
          })}
          accessory={
            <StaffLink to="/invoices" className="inline-flex min-h-10 items-center rounded-md px-1.5 text-sm font-medium text-primary hover:underline sm:min-h-0 sm:px-0 pointer-coarse:min-h-11 pointer-coarse:px-1.5 lg:pointer-fine:min-h-0 lg:pointer-fine:px-0">
              {t.portal_dashboard_open_all}
            </StaffLink>
          }
        >
          <div className="space-y-2">
            {recentInvoices.length === 0 ? (
              <EmptyCell>{t.portal_dashboard_no_invoices_released_to_the_portal_yet}</EmptyCell>
            ) : (
              recentInvoices.map((item) => (
                <ListItem key={item.id} className={ROW}>
                  <div className="flex flex-wrap items-start justify-between gap-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-semibold text-foreground">{item.invoice_number}</p>
                      <div className="mt-2 flex flex-wrap items-center gap-2">
                        {item.order_number ? <StatusChip>{item.order_number}</StatusChip> : null}
                        <span className="font-mono text-xs text-muted-foreground">{t.portal_dashboard_due_2}</span>
                        <PortalDateChip>{formatPortalDate(item.due_date)}</PortalDateChip>
                      </div>
                    </div>
                    <StatusBadge status={item.status} className={invoiceStatusTone(item.status)}>
                      {portalStatusLabel(item.status)}
                    </StatusBadge>
                  </div>
                  <div className="mt-2.5 flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center">{portalInvoiceIsThirdParty(item) ? (
                    <StatusChip tone="neutral" data-testid="portal-dashboard-invoice-payer">
                      {portalThirdPartyPayerLabel(item.third_party_payer_name, item.status === "paid", portalLang)}
                    </StatusChip>
                  ) : (
                    <StatusChip tone={isOpenInvoice(item) ? "warning" : "success"}>
                      <span>{t.portal_dashboard_open}:</span>
                      {invoiceAmountsVisible(item)
                        ? <span className="money">{formatPortalCurrency(item.amount_to_pay ?? item.balance_due, item.currency)}</span>
                        : <span>{t.portal_invoices_hidden}</span>}
                    </StatusChip>
                  )}
                  <PortalPayOnlineButton invoice={item} className="rounded-lg sm:h-8" />
                  </div>
                </ListItem>
              ))
            )}
          </div>
        </Section>
        ) : null}
        <Section
          icon={FileText}
          title={t.portal_dashboard_recommendations}
          accessory={
            <StaffLink to="/recommendations" className="inline-flex min-h-10 items-center rounded-md px-1.5 text-sm font-medium text-primary hover:underline sm:min-h-0 sm:px-0 pointer-coarse:min-h-11 pointer-coarse:px-1.5 lg:pointer-fine:min-h-0 lg:pointer-fine:px-0">
              {t.portal_dashboard_open_all}
            </StaffLink>
          }
        >
          <div className="space-y-2">
            {recentRecommendations.length === 0 ? (
              <EmptyCell>{t.portal_dashboard_no_recommendations_released_yet}</EmptyCell>
            ) : (
              recentRecommendations.map((item) => (
                <ListItem key={item.recommendation_id || item.id} className={ROW}>
                  <div className="flex flex-wrap items-start justify-between gap-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-semibold text-foreground">{tr(item.title)}</p>
                      <p className={cn("mt-1", tokens.text.muted)}>
                        {[portalRecommendationDoctor(item), recommendationTypeLabel(item.recommendation_type)]
                          .filter(Boolean)
                          .join(" / ")}
                      </p>
                    </div>
                    <StatusBadge status={item.status} className={recommendationStatusTone(item.status)}>
                      {portalStatusLabel(item.status)}
                    </StatusBadge>
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-2 text-sm">
                    {item.due_at
                      ? <PortalDateChip>{formatPortalDate(item.due_at)}</PortalDateChip>
                      : item.valid_to
                        ? <PortalDateChip>{l("portal_recommendation_valid_to").replace("{date}", formatPortalDate(item.valid_to))}</PortalDateChip>
                        : t.portal_dashboard_no_due_date}
                  </div>
                </ListItem>
              ))
            )}
          </div>
        </Section>

        </div>
      </section>

        <PortalVitalsTrends points={vitals} own={ownVitals} onOwnChanged={loadOwnVitals} />

      <section className="grid items-start gap-3 lg:grid-cols-2">
        {recentServices.length > 0 ? (
        <Section
          icon={Sparkles}
          title={t.portal_dashboard_my_services}
          accessory={
            <StaffLink to="/services" className="inline-flex min-h-10 items-center rounded-md px-1.5 text-sm font-medium text-primary hover:underline sm:min-h-0 sm:px-0 pointer-coarse:min-h-11 pointer-coarse:px-1.5 lg:pointer-fine:min-h-0 lg:pointer-fine:px-0">
              {t.portal_dashboard_open_all}
            </StaffLink>
          }
        >
          <div className="space-y-2">
            {recentServices.length === 0 ? (
              <EmptyCell>{t.portal_dashboard_no_services_yet}</EmptyCell>
            ) : (
              recentServices.map((item) => (
                <ListItem key={item.id} className={ROW}>
                  <div className="flex flex-wrap items-start justify-between gap-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-semibold text-foreground">{tr(item.title)}</p>
                      {portalServiceContext(item) ? (
                        <p className={cn("mt-1", tokens.text.muted)}>{portalServiceContext(item)}</p>
                      ) : null}
                    </div>
                    <StatusBadge status={portalServiceStatus(item)} className={conciergeServiceStatusTone(item.status)}>
                      {portalStatusLabel(portalServiceStatus(item))}
                    </StatusBadge>
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-2">
                    <StatusChip>{conciergeServiceKindLabel(item.service_kind)}</StatusChip>
                    {item.starts_at ? <PortalDateChip timestamp={item.starts_at} /> : null}
                  </div>
                </ListItem>
              ))
            )}
          </div>
        </Section>
        ) : null}

        {recentRequests.length > 0 ? (
        <Section
          icon={ShieldCheck}
          title={t.portal_dashboard_privacy_request_history}
          accessory={
            <StaffLink to="/privacy" className="inline-flex min-h-10 items-center rounded-md px-1.5 text-sm font-medium text-primary hover:underline sm:min-h-0 sm:px-0 pointer-coarse:min-h-11 pointer-coarse:px-1.5 lg:pointer-fine:min-h-0 lg:pointer-fine:px-0">
              {t.portal_dashboard_open_all}
            </StaffLink>
          }
        >
          <div className="space-y-2">
            {recentRequests.length === 0 ? (
              <EmptyCell>{t.portal_dashboard_no_privacy_requests_submitted_yet}</EmptyCell>
            ) : (
              recentRequests.map((item) => (
                <ListItem key={item.id} className={ROW}>
                  <div className="flex flex-wrap items-start justify-between gap-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-semibold text-foreground">
                        {privacyRequestLabel(item.request_type)}
                      </p>
                      <div className="mt-2 flex flex-wrap items-center gap-2">
                        <span className="font-mono text-xs text-muted-foreground">{t.portal_dashboard_requested}</span>
                        <PortalDateChip timestamp={item.requested_at} />
                      </div>
                    </div>
                    <StatusBadge status={item.status} className={privacyStatusTone(item.status)}>
                      {portalStatusLabel(item.status)}
                    </StatusBadge>
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-2">
                    <span className="font-mono text-xs text-muted-foreground">{t.portal_dashboard_due}</span>
                    <PortalDateChip>{formatPortalDate(item.due_at)}</PortalDateChip>
                  </div>
                </ListItem>
              ))
            )}
          </div>
        </Section>
        ) : null}

        {recentFeedback.length > 0 ? (
        <Section
          icon={MessageSquare}
          title={t.portal_dashboard_recent_feedback}
          accessory={
            <StaffLink to="/feedback" className="inline-flex min-h-10 items-center rounded-md px-1.5 text-sm font-medium text-primary hover:underline sm:min-h-0 sm:px-0 pointer-coarse:min-h-11 pointer-coarse:px-1.5 lg:pointer-fine:min-h-0 lg:pointer-fine:px-0">
              {t.portal_dashboard_open_all}
            </StaffLink>
          }
        >
          <div className="space-y-2">
            {recentFeedback.length === 0 ? (
              <EmptyCell>{t.portal_dashboard_no_feedback_submitted_yet}</EmptyCell>
            ) : (
              recentFeedback.map((item) => (
                <ListItem key={item.id} className={ROW}>
                  <div className="flex flex-wrap items-start justify-between gap-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-semibold text-foreground">
                        {item.appointment_title || item.provider_name || t.portal_dashboard_general_feedback}
                      </p>
                      <div className="mt-2 flex flex-wrap items-center gap-2">
                        <StatusChip>{l("feedback_nps_label")} {item.nps_score}</StatusChip>
                        <PortalDateChip timestamp={item.submitted_at} />
                      </div>
                    </div>
                    <StatusBadge status={item.status} className={feedbackStatusTone(item.status)}>
                      {feedbackStatusLabel(item.status)}
                    </StatusBadge>
                  </div>
                </ListItem>
              ))
            )}
          </div>
        </Section>
        ) : null}
      </section>
    </TabShell>
  );
}

export function PatientDashboardPage(...args: Parameters<typeof usePatientDashboardPageContent>) {
  return usePatientDashboardPageContent(...args);
}
