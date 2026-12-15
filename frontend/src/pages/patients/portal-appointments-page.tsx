import { PortalInfoRow as InfoRow, PortalListItem as ListItem, PortalDateChip, PortalSection as Section, PortalSummary } from "./ui/portal-page-layout";
import {
  Fragment,
  Suspense,
  lazy,
  startTransition,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import {
  Building2,
  CalendarDays,
  History,
  LoaderCircle,
  MapPin,
  Milestone,
  Plus,
  RefreshCw,
  UserRound,
  Video,
} from "lucide-react";

import {
  ScreenTranslateButton,
  ScreenTranslationDisclaimer,
  useScreenTranslation,
} from "@/components/screen-translation";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import {
  Banner,
  CountBadge,
  EmptyCell,
  PageHeader,
  StatusBadge,
  SuccessBanner,
  TabLoader,
  TabShell,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import {
  isMultiDayAppointment,
  multiDayAppointmentLabel,
} from "@/pages/appointments/model/appointment-span";
import { useAuth } from "@/lib/auth";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { isPortalSubscriptionPaused } from "@/lib/portal-subscription";
import { formatPluralCount, uiText, useLang, useLanguageBound, type Translations } from "@/lib/i18n";
import { usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  formatAppointmentVideoCallSummary,
  isWithinAppointmentCallWindow,
  useAppointmentWindowTick,
} from "@/lib/video-call/appointment-window";
import { videoCallTexts } from "@/lib/video-call/texts";
import {
  fetchPortalAppointmentsWorkspace,
  runWithFinally,
  withdrawPortalAppointmentRequest,
} from "@/pages/patients/data/portal-api";
import {
  appointmentRequestStatusTone,
  appointmentStatusTone,
  followupStatusTone,
  PORTAL_REQUEST_DATE_OR_REASON_KEY,
  PORTAL_REQUEST_DATE_PROBLEM_KEYS,
  portalPreferredDateRange,
  portalOrderPhaseLabel as sharedPortalOrderPhaseLabel,
  usePortalLabels,
} from "@/pages/patients/model/portal-shared";
import {
  isUpcomingPortalAppointment,
  orderPortalVisits,
} from "@/pages/appointments/model/portal-appointment-visibility";
import type {
  PortalAppointmentItem,
  PortalAppointmentRequestItem,
  PortalFollowupMilestoneItem,
} from "@/pages/patients/model/portal-shared";
import { cn } from "@/lib/utils";

const LazyPortalAppointmentRequestDialog = lazy(() =>
  import("./ui/sections/portal-appointment-request-dialog").then((module) => ({
    default: module.PortalAppointmentRequestDialog,
  })),
);

type PatientAppointmentsState = {
  appointments: PortalAppointmentItem[];
  requests: PortalAppointmentRequestItem[];
  followupMilestones: PortalFollowupMilestoneItem[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  notice: string;
  requestSheetOpen: boolean;
  version: number;
};

type PatientAppointmentsPatch =
  | Partial<PatientAppointmentsState>
  | ((current: PatientAppointmentsState) => Partial<PatientAppointmentsState>);

function patientAppointmentsReducer(
  state: PatientAppointmentsState,
  patch: PatientAppointmentsPatch,
): PatientAppointmentsState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function createPatientAppointmentsState(): PatientAppointmentsState {
  return {
    appointments: [],
    requests: [],
    followupMilestones: [],
    loading: true,
    refreshing: false,
    error: "",
    notice: "",
    requestSheetOpen: false,
    version: 0,
  };
}

const PORTAL_APPOINTMENT_REALTIME_EVENTS = [
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment_request.created",
  "appointment_request.reviewed",
  "appointment_request.converted",
  "appointment_request.cancelled",
  "order.phase_changed",
  "order.followup_flow_updated",
  "order.external_invoice_overdue",
  "video_call.ringing",
  "video_call.updated",
  "video_call.ended",
] as const;

function portalOrderPhaseLabel(
  value: string | null | undefined,
) {
  return sharedPortalOrderPhaseLabel(value);
}

const PORTAL_APPOINTMENTS_EN: Partial<Translations> = {
  appointments_until: "until",
  common_cancel: "Cancel",
  portal_appointments_1_month: "1 month",
  portal_appointments_1_week: "1 week",
  portal_appointments_6_month: "6 months",
  portal_appointments_additional_note: "Additional note",
  portal_appointments_afternoon: "Afternoon",
  portal_appointments_appointment: "Visit",
  portal_appointments_appointment_request_sent_to_the_care_team:
    "Appointment request sent to your care team.",
  portal_appointments_cardiology_diagnostics_transfer_hotel_etc:
    "Cardiology, diagnostics, transfer, hotel, etc.",
  portal_appointments_care_path: "Care path",
  portal_appointments_clinic_city_or_remote_request: "Clinic, city, or remote consultation",
  portal_appointments_closure_anchor: "Treatment completion",
  portal_appointments_control: "Control",
  portal_appointments_doctor_directed: "Doctor-directed",
  portal_appointments_evening: "Evening",
  portal_appointments_failed_to_load_appointment_workspace: "Failed to load visits.",
  portal_appointments_failed_to_send_appointment_request: "Failed to send appointment request.",
  portal_appointments_flexible: "Flexible",
  portal_appointments_follow_up: "Follow-up",
  portal_appointments_follow_up_milestones: "Follow-up milestones",
  portal_appointments_group_request_details: "Request details",
  portal_appointments_group_schedule_preferences: "Preferred schedule",
  portal_appointments_group_visit_context: "Visit context",
  portal_appointments_in_progress: "In progress",
  portal_appointments_location_preference: "Preferred location",
  portal_appointments_medical: "Medical",
  portal_appointments_midday: "Midday",
  portal_appointments_morning: "Morning",
  portal_appointments_my_appointments: "My visits",
  portal_appointments_next_slot: "Next visit",
  portal_appointments_no_appointments_yet: "No visits scheduled yet.",
  portal_appointments_no_follow_up_milestones_are_visible_yet: "No follow-up milestones yet.",
  portal_appointments_no_requests_submitted_yet: "No requests submitted yet.",
  portal_appointments_non_medical: "Non-medical",
  portal_appointments_on: "on",
  portal_appointments_open_requests: "Open requests",
  portal_appointments_optional_logistical_or_clinical_context:
    "Optional logistical or clinical notes",
  portal_appointments_package_end: "Package end",
  portal_appointments_preferred_from: "Preferred from",
  portal_appointments_preferred_period: "Preferred period",
  portal_appointments_preferred_to: "Preferred until",
  portal_appointments_preventive: "Preventive",
  portal_appointments_ready: "Completed",
  portal_appointments_reason: "Reason",
  portal_appointments_refresh: "Refresh",
  portal_appointments_regular: "Regular",
  portal_appointments_request_a_visit: "Request a visit",
  portal_appointments_request_history: "Request history",
  portal_appointments_requested: "Requested",
  portal_appointments_results_handoff: "Results handoff",
  portal_appointments_review_note: "Care team note",
  portal_appointments_scheduled_as: "Scheduled as",
  portal_appointments_scheduled_visits: "Scheduled visits",
  portal_appointments_send_appointment_request: "Request a visit",
  portal_appointments_shared_documents_count_one: "{count} shared document",
  portal_appointments_shared_documents_count_few: "{count} shared documents",
  portal_appointments_shared_documents_count_many: "{count} shared documents",
  portal_appointments_specialty_or_topic: "Specialty or topic",
  portal_appointments_time_window: "Time of day",
  portal_appointments_type: "Type",
  portal_appointments_upcoming_visits: "Upcoming visits",
  portal_appointments_what_do_you_need_and_what_should_the_team_consider:
    "What do you need and what should the team keep in mind?",
};

const PORTAL_APPOINTMENTS_ES: Partial<Translations> = {
  appointments_until: "hasta",
  common_cancel: "Cancelar",
  portal_appointments_1_month: "1 mes",
  portal_appointments_1_week: "1 semana",
  portal_appointments_6_month: "6 meses",
  portal_appointments_additional_note: "Nota adicional",
  portal_appointments_afternoon: "Tarde",
  portal_appointments_appointment: "Cita",
  portal_appointments_appointment_request_sent_to_the_care_team:
    "Solicitud de cita enviada a su equipo médico.",
  portal_appointments_cardiology_diagnostics_transfer_hotel_etc:
    "Cardiología, diagnóstico, traslado, hotel, etc.",
  portal_appointments_care_path: "Tipo de atención",
  portal_appointments_clinic_city_or_remote_request: "Clínica, ciudad o consulta en línea",
  portal_appointments_closure_anchor: "Fin del tratamiento",
  portal_appointments_control: "Control",
  portal_appointments_doctor_directed: "Indicado por el médico",
  portal_appointments_evening: "Noche",
  portal_appointments_failed_to_load_appointment_workspace: "No se pudieron cargar las citas.",
  portal_appointments_failed_to_send_appointment_request: "No se pudo enviar la solicitud de cita.",
  portal_appointments_flexible: "Flexible",
  portal_appointments_follow_up: "Seguimiento",
  portal_appointments_follow_up_milestones: "Hitos de seguimiento",
  portal_appointments_group_request_details: "Detalles de la solicitud",
  portal_appointments_group_schedule_preferences: "Preferencias de horario",
  portal_appointments_group_visit_context: "Contexto de la cita",
  portal_appointments_in_progress: "En curso",
  portal_appointments_location_preference: "Ubicación preferida",
  portal_appointments_medical: "Médica",
  portal_appointments_midday: "Mediodía",
  portal_appointments_morning: "Mañana",
  portal_appointments_my_appointments: "Mis citas",
  portal_appointments_next_slot: "Próxima cita",
  portal_appointments_no_appointments_yet: "Aún no hay citas programadas.",
  portal_appointments_no_follow_up_milestones_are_visible_yet: "Aún no hay hitos de seguimiento.",
  portal_appointments_no_requests_submitted_yet: "Aún no se han enviado solicitudes.",
  portal_appointments_non_medical: "No médica",
  portal_appointments_on: "el",
  portal_appointments_open_requests: "Solicitudes abiertas",
  portal_appointments_optional_logistical_or_clinical_context:
    "Notas logísticas o clínicas opcionales",
  portal_appointments_package_end: "Fin del paquete",
  portal_appointments_preferred_from: "Fecha preferida desde",
  portal_appointments_preferred_period: "Período preferido",
  portal_appointments_preferred_to: "Fecha preferida hasta",
  portal_appointments_preventive: "Preventiva",
  portal_appointments_ready: "Completado",
  portal_appointments_reason: "Motivo",
  portal_appointments_refresh: "Actualizar",
  portal_appointments_regular: "Habitual",
  portal_appointments_request_a_visit: "Solicitar una cita",
  portal_appointments_request_history: "Historial de solicitudes",
  portal_appointments_requested: "Solicitada",
  portal_appointments_results_handoff: "Entrega de resultados",
  portal_appointments_review_note: "Nota del equipo",
  portal_appointments_scheduled_as: "Programada como",
  portal_appointments_scheduled_visits: "Citas programadas",
  portal_appointments_send_appointment_request: "Solicitar una cita",
  portal_appointments_shared_documents_count_one: "{count} documento compartido",
  portal_appointments_shared_documents_count_few: "{count} documentos compartidos",
  portal_appointments_shared_documents_count_many: "{count} documentos compartidos",
  portal_appointments_specialty_or_topic: "Especialidad o tema",
  portal_appointments_time_window: "Franja horaria",
  portal_appointments_type: "Tipo",
  portal_appointments_upcoming_visits: "Próximas citas",
  portal_appointments_what_do_you_need_and_what_should_the_team_consider:
    "¿Qué necesita y qué debe tener en cuenta el equipo?",
};

const PORTAL_APPOINTMENTS_UI_EN: Record<string, string> = {
  portal_paused_appointments_note:
    "Your subscription is paused: scheduled visits remain visible, while new requests are unavailable.",
  portal_appointment_request_title_medical: "Medical visit request",
  portal_appointment_request_title_non_medical: "Non-medical appointment request",
  portal_request_visit_cancelled_badge: "Visit cancelled",
  portal_request_cancelled_reason: "Cancellation reason",
  portal_request_withdrawn_notice: "Appointment request withdrawn.",
  portal_request_visit_cancelled_note: "The scheduled visit «{title}» ({date}) was cancelled.",
  portal_request_withdraw: "Withdraw request",
  portal_request_withdraw_confirm: "Confirm withdrawal",
  portal_request_withdraw_failed: "Failed to withdraw the appointment request.",
  [PORTAL_REQUEST_DATE_PROBLEM_KEYS.inverted]: "The end date cannot be earlier than the start date.",
  [PORTAL_REQUEST_DATE_PROBLEM_KEYS.past]: "The preferred date cannot be in the past.",
  [PORTAL_REQUEST_DATE_OR_REASON_KEY]: "Please specify a preferred date or the reason for your request.",
};

const PORTAL_APPOINTMENTS_UI_ES: Record<string, string> = {
  portal_paused_appointments_note:
    "Su suscripción está en pausa: las citas programadas siguen visibles, pero no se pueden enviar nuevas solicitudes.",
  portal_appointment_request_title_medical: "Solicitud de cita médica",
  portal_appointment_request_title_non_medical: "Solicitud de cita no médica",
  portal_request_visit_cancelled_badge: "Cita cancelada",
  portal_request_cancelled_reason: "Motivo de cancelación",
  portal_request_withdrawn_notice: "Solicitud de cita retirada.",
  portal_request_visit_cancelled_note: "La cita programada «{title}» ({date}) fue cancelada.",
  portal_request_withdraw: "Retirar solicitud",
  portal_request_withdraw_confirm: "Confirmar retirada",
  portal_request_withdraw_failed: "No se pudo retirar la solicitud de cita.",
  [PORTAL_REQUEST_DATE_PROBLEM_KEYS.inverted]:
    "La fecha de fin no puede ser anterior a la fecha de inicio.",
  [PORTAL_REQUEST_DATE_PROBLEM_KEYS.past]: "La fecha preferida no puede estar en el pasado.",
  [PORTAL_REQUEST_DATE_OR_REASON_KEY]:
    "Indique una fecha preferida o el motivo de su solicitud.",
};

function appointmentUiText(
  key: string,
  portalLang: PortalLang,
  fallbackLang: "de" | "ru",
  params?: Record<string, string>,
): string {
  const override =
    portalLang === "en"
      ? PORTAL_APPOINTMENTS_UI_EN[key]
      : portalLang === "es"
        ? PORTAL_APPOINTMENTS_UI_ES[key]
        : undefined;
  if (override !== undefined) {
    if (!params) return override;
    return Object.entries(params).reduce(
      (result, [token, value]) => result.replaceAll(`{${token}}`, value),
      override,
    );
  }
  return uiText(key, fallbackLang, params);
}

/**
 * Withdraws an open appointment request (asks once more before doing it).
 * The server cancels it and tells the care team.
 */
function WithdrawRequestButton({
  requestId,
  onWithdrawn,
  onError,
}: {
  requestId: string;
  onWithdrawn: () => void;
  onError: (message: string) => void;
}) {
  const { lang, t } = useLang();
  const { portalLang, ptx } = usePortalLang();
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!confirming) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) setConfirming(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, confirming]);
  async function withdraw() {
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          await withdrawPortalAppointmentRequest(requestId);
          onWithdrawn();
        } catch {
          onError(appointmentUiText("portal_request_withdraw_failed", portalLang, lang));
        }
      },
      () => {
        setBusy(false);
        setConfirming(false);
      },
    );
  }
  return (
    <div className="flex flex-wrap justify-end gap-2">
      {confirming ? (
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="min-h-11 flex-1 rounded-lg sm:h-8 sm:min-h-0 sm:flex-none"
          disabled={busy}
          onClick={() => setConfirming(false)}
        >
          {ptx({ de: t.common_cancel, ru: t.common_cancel, en: "Cancel", es: "Cancelar" })}
        </Button>
      ) : null}
      <Button
        type="button"
        size="sm"
        variant={confirming ? "destructive" : "outline"}
        className="min-h-11 flex-1 rounded-lg sm:h-8 sm:min-h-0 sm:flex-none"
        disabled={busy}
        onClick={() => (confirming ? void withdraw() : setConfirming(true))}
      >
        {busy ? <LoaderCircle className="mr-2 size-3.5 animate-spin" /> : null}
        {confirming
          ? appointmentUiText("portal_request_withdraw_confirm", portalLang, lang)
          : appointmentUiText("portal_request_withdraw", portalLang, lang)}
      </Button>
    </div>
  );
}

function usePatientAppointmentsPageContent() {
  const {
    appointmentCarePathKindLabel,
    appointmentTimeOfDayLabel,
    appointmentTypeLabel,
    formatPortalDate,
    portalStatusLabel,
  } = usePortalLabels();
  const { portalOrderPhaseLabel } = useLanguageHelpers();
  const { lang, t: baseT } = useLang();
  const { portalLang, ptx } = usePortalLang();
  const t = useMemo<Translations>(() => {
    if (portalLang === "en") return { ...baseT, ...PORTAL_APPOINTMENTS_EN };
    if (portalLang === "es") return { ...baseT, ...PORTAL_APPOINTMENTS_ES };
    return baseT;
  }, [baseT, portalLang]);
  const { user } = useAuth();
  const videoCall = useVideoCall();
  const callTexts = videoCallTexts(portalLang);
  const [joiningAppointmentId, setJoiningAppointmentId] = useState<string | null>(null);
  // A paused subscription shows what is agreed, read-only: no new request
  // and no change to an open one (owner decision 2026-11-10).
  const subscriptionPaused = isPortalSubscriptionPaused(user ?? null, usePortalPatientId(user?.id));
  const [pageState, dispatchPageState] = useReducer(
    patientAppointmentsReducer,
    undefined,
    createPatientAppointmentsState,
  );
  const {
    appointments,
    requests,
    followupMilestones,
    loading,
    refreshing,
    error,
    notice,
    requestSheetOpen,
    version,
  } = pageState;
  const setVersion: Dispatch<SetStateAction<number>> = (nextValue) => {
    dispatchPageState((current) => ({
      version:
        typeof nextValue === "function"
          ? nextValue(current.version)
          : nextValue,
    }));
  };
  const setRequestSheetOpen = (open: boolean) => {
    dispatchPageState({ requestSheetOpen: open });
  };

  useRealtimeSubscription(PORTAL_APPOINTMENT_REALTIME_EVENTS, () => {
    clearApiCache("/me/appointments");
    clearApiCache("/me/appointment-requests");
    clearApiCache("/me/followup-milestones");
    setVersion((value) => value + 1);
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchPageState((current) => ({ refreshing: !current.loading }));

      try {
        const workspace = await fetchPortalAppointmentsWorkspace();

        if (cancelled) return;
        startTransition(() => {
          dispatchPageState({
            appointments: workspace.appointments,
            requests: workspace.requests,
            followupMilestones: workspace.followupMilestones,
            error: "",
            loading: false,
            refreshing: false,
          });
        });
      } catch (err) {
        if (cancelled) return;
        dispatchPageState({
          error:
            err instanceof Error
              ? err.message
              : t.portal_appointments_failed_to_load_appointment_workspace,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [t.portal_appointments_failed_to_load_appointment_workspace, version]);

  const upcomingAppointments = useMemo(
    () => appointments.filter((item) => isUpcomingPortalAppointment(item)),
    [appointments],
  );
  const openRequests = useMemo(
    () => requests.filter((item) => !["rejected", "converted", "cancelled"].includes(item.status)),
    [requests],
  );
  // A cancelled visit stays in the list with its status but is not counted
  // as scheduled (global QA 2026-11-10). Nor is a past one: the badge counts
  // what «Мои визиты» on the home page counts (QA 2026-11-12, B S3-4).
  const scheduledCount = upcomingAppointments.length;
  const appointmentsById = useMemo(
    () => new Map(appointments.map((item) => [item.id, item])),
    [appointments],
  );
  const { items: orderedAppointments, firstPastIndex: firstPastVisitIndex } = useMemo(
    () => orderPortalVisits(appointments),
    [appointments],
  );
  const hasActiveOnlineAppointment = useMemo(
    () => appointments.some((item) => Boolean(item.is_online) && item.status !== "cancelled"),
    [appointments],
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
  const nextAppointment = useMemo(
    () => {
      let next: PortalAppointmentItem | null = null;
      for (const appointment of upcomingAppointments) {
        if (
          !next ||
          `${appointment.date}${appointment.time_start ?? ""}`.localeCompare(
            `${next.date}${next.time_start ?? ""}`,
          ) < 0
        ) {
          next = appointment;
        }
      }
      return next;
    },
    [upcomingAppointments],
  );

  const translation = useScreenTranslation(
    [
      ...orderedAppointments.map((item) => item.title),
      ...followupMilestones.map((item) => item.followup_summary),
      ...requests.flatMap((item) => [item.review_note, item.converted_appointment_title]),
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
    <TabShell className="mt-0 w-full min-h-0 min-w-0 max-w-none space-y-3">
      <PageHeader
        // A paused subscription keeps the agreed visits readable; new requests are closed.
        title={t.portal_appointments_my_appointments}
        actions={
          <>
            <ScreenTranslateButton translation={translation} lang={portalLang} />
            <Button
              variant="outline"
              className="min-h-11 rounded-lg sm:h-9 sm:min-h-0 pointer-coarse:min-h-11"
              onClick={() => {
                clearApiCache("/me/appointments");
                clearApiCache("/me/appointment-requests");
                clearApiCache("/me/followup-milestones");
                setVersion((value) => value + 1);
              }}
            >
              {refreshing ? <LoaderCircle className="size-4 animate-spin" /> : <RefreshCw className="size-4" />}
              {t.portal_appointments_refresh}
            </Button>
          </>
        }
      />

      <ScreenTranslationDisclaimer translation={translation} lang={portalLang} />

      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      {error ? <Banner tone="error">{error}</Banner> : null}

      {subscriptionPaused ? (
        <Banner tone="warning" withIcon>
          <span data-testid="portal-appointments-paused">{appointmentUiText("portal_paused_appointments_note", portalLang, lang)}</span>
        </Banner>
      ) : null}

      <PortalSummary items={[
        { label: t.portal_appointments_upcoming_visits, value: upcomingAppointments.length, visible: upcomingAppointments.length > 0 },
        { label: t.portal_appointments_open_requests, value: openRequests.length, visible: openRequests.length > 0 },
        { label: t.portal_appointments_next_slot, value: nextAppointment ? <PortalDateChip>{isMultiDayAppointment(nextAppointment) ? multiDayAppointmentLabel({ date: nextAppointment.date, end_date: nextAppointment.end_date }, formatPortalDate) : formatPortalDate(nextAppointment.date)}</PortalDateChip> : "", visible: Boolean(nextAppointment) },
      ]} />

      <section className="space-y-3">
        <section className="space-y-3">
          <Section
            icon={CalendarDays} title={t.portal_appointments_scheduled_visits}
            accessory={
              <div className="flex flex-wrap items-center justify-end gap-2">
                {scheduledCount > 0 ? <CountBadge>{scheduledCount}</CountBadge> : null}
                {subscriptionPaused ? null : (
                  <Button className="h-auto min-h-11 whitespace-normal rounded-lg text-center text-xs sm:h-8 sm:min-h-0 sm:whitespace-nowrap pointer-coarse:min-h-11" onClick={() => setRequestSheetOpen(true)}>
                    <Plus className="size-4 shrink-0" />{t.portal_appointments_send_appointment_request}
                  </Button>
                )}
              </div>
            }
          >

            {appointments.length === 0 ? (
              <EmptyCell>
                <p className="text-base font-semibold text-foreground">{t.portal_appointments_no_appointments_yet}</p>
              </EmptyCell>
            ) : (
              <div>
                {orderedAppointments.map((item, index) => (
                  <Fragment key={item.id}>
                  {/* The list is the server's: today's and coming visits first, in date order, then
                      the past ones, newest first. The line says where the past ones begin — without
                      it the list read as out of date order (verification 2026-11-10). */}
                  {index > 0 && index === firstPastVisitIndex ? (
                    <p className="border-t border-border/60 pb-1 pt-3 text-xs font-semibold text-muted-foreground" data-testid="portal-appointments-past-heading">
                      {ptx({
                        de: "Vergangene Termine",
                        ru: "Прошедшие визиты",
                        en: "Past visits",
                        es: "Citas pasadas",
                      })}
                    </p>
                  ) : null}
                  <ListItem className="space-y-1.5 rounded-none border-0 border-b border-border/60 bg-transparent px-0 py-2.5 shadow-none first:pt-0 last:border-b-0 last:pb-0">
                    <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1.5">
                      <h2 className="min-w-0 flex-1 basis-56 text-sm font-semibold leading-snug text-foreground [overflow-wrap:anywhere]">{tr(item.title)}</h2>
                      <div className="flex flex-wrap items-center gap-2 text-sm font-medium tabular-nums" data-slot="visit-schedule">
                        {item.date || item.time_start || item.time_end ? (
                          isMultiDayAppointment(item) ? (
                            <PortalDateChip><time dateTime={item.date}>{multiDayAppointmentLabel(item, formatPortalDate)}</time></PortalDateChip>
                          ) : (
                            <PortalDateChip>
                              {item.date ? <time dateTime={item.date}>{formatPortalDate(item.date)}</time> : null}
                              {item.time_start ? (item.date ? " · " : "") + item.time_start.slice(0, 5) + (item.time_end ? "–" + item.time_end.slice(0, 5) : "") : item.time_end ? (item.date ? " · " : "") + t.appointments_until + " " + item.time_end.slice(0, 5) : ""}
                            </PortalDateChip>
                          )
                        ) : null}
                        <StatusBadge status={item.status} className={appointmentStatusTone(item.status)}>
                          {portalStatusLabel(item.status)}
                        </StatusBadge>
                        {item.is_online ? (
                          <StatusChip tone="info" data-testid="portal-appointment-online-badge">
                            <Video aria-hidden="true" className="size-3.5" />
                            {callTexts.online}
                          </StatusChip>
                        ) : null}
                      </div>
                    </div>
                    <div className="flex flex-wrap items-start gap-x-4 gap-y-2 text-sm text-foreground">
                      {item.doctor_name ? <span className="inline-flex min-w-0 items-start gap-1.5"><UserRound aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" /><span>{item.doctor_name}</span></span> : null}
                      {item.provider_name && !item.location?.toLocaleLowerCase().includes(item.provider_name.toLocaleLowerCase()) ? <span className="inline-flex min-w-0 items-start gap-1.5"><Building2 aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" /><span>{item.provider_name}</span></span> : null}
                      {item.location ? (
                        <span className="inline-flex min-w-0 items-start gap-1.5 text-muted-foreground"><MapPin aria-hidden="true" className="mt-0.5 size-4 shrink-0" /><span>{item.location}</span></span>
                      ) : null}
                      {[item.appointment_type ? appointmentTypeLabel(item.appointment_type) : null, item.care_path_kind ? appointmentCarePathKindLabel(item.care_path_kind) : null].filter(Boolean).length > 0 ? (
                        <span className="text-muted-foreground">
                          {[item.appointment_type ? appointmentTypeLabel(item.appointment_type) : null, item.care_path_kind ? appointmentCarePathKindLabel(item.care_path_kind) : null].filter(Boolean).join(" · ")}
                        </span>
                      ) : null}
                    </div>
                    {item.video_call || (videoCall.enabled && isWithinAppointmentCallWindow(item, nowMs)) ? (
                      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                        {item.video_call ? (
                          <span
                            data-testid="portal-appointment-video-call-history"
                            className="inline-flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums"
                          >
                            <Video aria-hidden="true" className="size-3.5 shrink-0" />
                            {formatAppointmentVideoCallSummary(item.video_call, portalLang)}
                          </span>
                        ) : <span />}
                        {videoCall.enabled && isWithinAppointmentCallWindow(item, nowMs) ? (
                          <Button
                            type="button"
                            size="sm"
                            data-testid="portal-appointment-join-call"
                            className="min-h-11 gap-1.5 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                            disabled={joiningAppointmentId === item.id || videoCall.snapshot.phase !== "idle"}
                            onClick={() => void handleJoinOnlineAppointment(item.id)}
                          >
                            {joiningAppointmentId === item.id ? (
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
                  </Fragment>
                ))}
              </div>
            )}
          </Section>

          {followupMilestones.length > 0 ? (
          <Section
            icon={Milestone} title={t.portal_appointments_follow_up_milestones}
            accessory={<CountBadge>{followupMilestones.length}</CountBadge>}
          >

            {followupMilestones.length === 0 ? (
              <EmptyCell>
                {t.portal_appointments_no_follow_up_milestones_are_visible_yet}
              </EmptyCell>
            ) : (
              <div className="space-y-3">
                {followupMilestones.map((item) => {
                  const milestoneRows = [
                    {
                      label: t.portal_appointments_doctor_directed,
                      value: portalStatusLabel(item.doctor_followup_status),
                      tone: followupStatusTone(item.doctor_followup_status),
                    },
                    {
                      label: t.portal_appointments_1_week,
                      value: portalStatusLabel(item.followup_1w_status),
                      tone: followupStatusTone(item.followup_1w_status),
                      date: item.recommended_followup_1w_at,
                    },
                    {
                      label: t.portal_appointments_1_month,
                      value: portalStatusLabel(item.followup_1m_status),
                      tone: followupStatusTone(item.followup_1m_status),
                      date: item.recommended_followup_1m_at,
                    },
                    {
                      label: t.portal_appointments_6_month,
                      value: portalStatusLabel(item.followup_6m_status),
                      tone: followupStatusTone(item.followup_6m_status),
                      date: item.recommended_followup_6m_at,
                    },
                    {
                      label: t.portal_appointments_package_end,
                      value: portalStatusLabel(item.package_end_status),
                      tone: followupStatusTone(item.package_end_status),
                      date: item.package_end_date ?? item.suggested_package_end_date,
                    },
                    {
                      label: t.portal_appointments_results_handoff,
                      value: portalStatusLabel(item.results_handoff_status),
                      tone: followupStatusTone(item.results_handoff_status),
                      hint:
                        portalLang === "en" || portalLang === "es"
                          ? (item.results_portal_shares === 1
                              ? t.portal_appointments_shared_documents_count_one
                              : t.portal_appointments_shared_documents_count_many
                            ).replace("{count}", String(item.results_portal_shares))
                          : formatPluralCount(lang, item.results_portal_shares, {
                              one: t.portal_appointments_shared_documents_count_one,
                              few: t.portal_appointments_shared_documents_count_few,
                              many: t.portal_appointments_shared_documents_count_many,
                            }),
                    },
                  ];

                  return (
                    <ListItem key={item.order_id} className="space-y-2">
                      <div className="flex flex-wrap items-start justify-between gap-2">
                        <div className="min-w-0">
                          <p className="text-sm font-semibold text-foreground">
                            {item.order_number} / {portalOrderPhaseLabel(item.phase)}
                          </p>
                          {item.closure_anchor_at ? (
                            <p className="mt-1 text-xs text-muted-foreground">
                              {t.portal_appointments_closure_anchor} <PortalDateChip timestamp={item.closure_anchor_at} />
                            </p>
                          ) : null}
                        </div>
                        <StatusBadge tone={item.followup_ready ? "success" : "warning"}>
                          {item.followup_ready ? t.portal_appointments_ready : t.portal_appointments_in_progress}
                        </StatusBadge>
                      </div>

                      <dl className="divide-y divide-border/50 rounded-lg border border-border/60 bg-muted/20 px-3 sm:hidden">
                        {milestoneRows.map((milestone) => (
                          <div key={milestone.label} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 py-2 text-xs">
                            <dt className="min-w-0 text-muted-foreground">{milestone.label}</dt>
                            <dd className="flex flex-wrap items-center justify-end gap-1.5">
                              <StatusBadge className={milestone.tone}>{milestone.value}</StatusBadge>
                              {milestone.date ? <PortalDateChip timestamp={milestone.date} /> : milestone.hint ? <span className="text-xs text-muted-foreground">{milestone.hint}</span> : null}
                            </dd>
                          </div>
                        ))}
                      </dl>
                      <div className="hidden gap-2 sm:grid sm:grid-cols-2 xl:grid-cols-3">
                        {milestoneRows.map((milestone) => (
                            <InfoRow
                              key={milestone.label}
                              label={milestone.label}
                              value={
                                <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
                                  <StatusBadge className={milestone.tone}>{milestone.value}</StatusBadge>
                                  {milestone.date ? <PortalDateChip timestamp={milestone.date} /> : milestone.hint ? <span className="text-xs text-muted-foreground">{milestone.hint}</span> : null}
                                </span>
                              }
                            />
                        ))}
                      </div>

                      {item.followup_summary ? (
                        <div className={cn("rounded-lg px-3 py-2 text-sm text-muted-foreground", tokens.surface.mutedCard)}>
                          {tr(item.followup_summary)}
                        </div>
                      ) : null}
                    </ListItem>
                  );
                })}
              </div>
            )}
          </Section>
          ) : null}

          {requests.length > 0 ? (
          <Section
            icon={History} title={t.portal_appointments_request_history}
            accessory={<CountBadge>{requests.length}</CountBadge>}
          >

            {requests.length === 0 ? (
              <EmptyCell>
                {t.portal_appointments_no_requests_submitted_yet}
              </EmptyCell>
            ) : (
              <div className="space-y-3">
                {requests.map((item) => {
                  const preferredDates = portalPreferredDateRange(
                    item.preferred_date_from,
                    item.preferred_date_to,
                  );
                  // The visit made from the request was cancelled later: the
                  // card no longer says "scheduled as …".
                  const convertedVisitCancelled =
                    Boolean(item.converted_appointment_id) &&
                    appointmentsById.get(item.converted_appointment_id ?? "")?.status === "cancelled";
                  // What the patient wrote, to read again (global QA 2026-11-10).
                  const writtenDetails = [
                    { label: t.portal_appointments_specialty_or_topic, value: item.specialty },
                    { label: t.portal_appointments_location_preference, value: item.location },
                    { label: t.portal_appointments_reason, value: item.reason },
                    { label: t.portal_appointments_additional_note, value: item.notes },
                  ].filter((detail) => detail.value?.trim());
                  return (
                    <ListItem key={item.id} className="space-y-2">
                      <div className="flex flex-wrap items-start justify-between gap-2">
                        <div className="min-w-0">
                          <p className="text-sm font-semibold text-foreground">
                            {item.appointment_type === "non_medical"
                              ? appointmentUiText("portal_appointment_request_title_non_medical", portalLang, lang)
                              : appointmentUiText("portal_appointment_request_title_medical", portalLang, lang)}
                          </p>
                          {item.care_path_kind || item.requested_at ? (
                            <div className="mt-1 flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted-foreground">
                              {item.care_path_kind ? <span>{appointmentCarePathKindLabel(item.care_path_kind)}</span> : null}
                              {item.requested_at ? <span>{t.portal_appointments_requested} <PortalDateChip timestamp={item.requested_at} /></span> : null}
                            </div>
                          ) : null}
                        </div>
                        {convertedVisitCancelled ? (
                          <StatusBadge status="cancelled" className={appointmentRequestStatusTone("cancelled")}>
                            {appointmentUiText("portal_request_visit_cancelled_badge", portalLang, lang)}
                          </StatusBadge>
                        ) : (
                          <StatusBadge status={item.status} className={appointmentRequestStatusTone(item.status)}>
                            {portalStatusLabel(item.status)}
                          </StatusBadge>
                        )}
                      </div>
                      {preferredDates.value || item.preferred_time_of_day ? (
                        <div className={cn("grid gap-2", preferredDates.value && item.preferred_time_of_day && "grid-cols-1 sm:grid-cols-2")}>
                          {preferredDates.value ? (
                            <InfoRow
                              className={cn("rounded-lg p-3", tokens.surface.mutedCard)}
                              label={
                                preferredDates.kind === "period"
                                  ? t.portal_appointments_preferred_period
                                  : preferredDates.kind === "to"
                                    ? t.portal_appointments_preferred_to
                                    : t.portal_appointments_preferred_from
                              }
                              value={<PortalDateChip>{preferredDates.value}</PortalDateChip>}
                            />
                          ) : null}
                          {item.preferred_time_of_day ? (
                            <InfoRow
                              className={cn("rounded-lg p-3", tokens.surface.mutedCard)}
                              label={t.portal_appointments_time_window}
                              value={appointmentTimeOfDayLabel(item.preferred_time_of_day)}
                            />
                          ) : null}
                        </div>
                      ) : null}
                      {writtenDetails.length > 0 ? (
                        <dl className="grid gap-x-4 gap-y-1.5 text-sm sm:grid-cols-2" data-testid="portal-request-written-details">
                          {writtenDetails.map((detail) => (
                            <div key={detail.label} className="min-w-0">
                              <dt className="text-xs text-muted-foreground">{detail.label}</dt>
                              <dd className="whitespace-pre-wrap text-foreground [overflow-wrap:anywhere]">{detail.value}</dd>
                            </div>
                          ))}
                        </dl>
                      ) : null}
                      {item.review_note ? (
                        <div className={cn("rounded-lg px-3 py-2 text-sm text-muted-foreground", tokens.surface.mutedCard)}>
                          {t.portal_appointments_review_note}: {tr(item.review_note)}
                        </div>
                      ) : null}
                      {item.status === "cancelled" && item.cancellation_reason ? (
                        <div className={cn("rounded-lg px-3 py-2 text-sm text-muted-foreground", tokens.surface.mutedCard)}>
                          {appointmentUiText("portal_request_cancelled_reason", portalLang, lang)}: {item.cancellation_reason}
                        </div>
                      ) : null}
                      {!subscriptionPaused && (item.status === "requested" || item.status === "approved") ? (
                        <WithdrawRequestButton
                          requestId={item.id}
                          onWithdrawn={() => {
                            clearApiCache("/me/appointment-requests");
                            dispatchPageState((current) => ({
                              notice: appointmentUiText("portal_request_withdrawn_notice", portalLang, lang),
                              version: current.version + 1,
                            }));
                          }}
                          onError={(message) => dispatchPageState({ error: message })}
                        />
                      ) : null}
                      {item.converted_appointment_id && convertedVisitCancelled ? (
                        <div
                          className={cn("rounded-lg px-3 py-2 text-sm text-muted-foreground", tokens.surface.mutedCard)}
                          data-testid="portal-request-visit-cancelled"
                        >
                          {appointmentUiText("portal_request_visit_cancelled_note", portalLang, lang, {
                            title:
                              (item.converted_appointment_title
                                ? tr(item.converted_appointment_title)
                                : null) || t.portal_appointments_appointment,
                            date: formatPortalDate(item.converted_appointment_date),
                          })}
                        </div>
                      ) : item.converted_appointment_id ? (
                        <p className="text-xs text-muted-foreground">
                          {t.portal_appointments_scheduled_as}{" "}
                          <span className="font-medium text-foreground">
                            {(item.converted_appointment_title
                              ? tr(item.converted_appointment_title)
                              : null) || t.portal_appointments_appointment}
                          </span>
                          {item.converted_appointment_date ? ` ${t.portal_appointments_on} ${formatPortalDate(item.converted_appointment_date)}` : null}
                        </p>
                      ) : null}
                    </ListItem>
                  );
                })}
              </div>
            )}
          </Section>
          ) : null}
        </section>

        {requestSheetOpen ? (
          <Suspense fallback={null}>
            <LazyPortalAppointmentRequestDialog
              open
              t={t}
              portalLang={portalLang}
              lang={lang}
              resolveUiText={appointmentUiText}
              onOpenChange={setRequestSheetOpen}
              onSubmitted={() =>
                dispatchPageState((current) => ({
                  notice: t.portal_appointments_appointment_request_sent_to_the_care_team,
                  requestSheetOpen: false,
                  version: current.version + 1,
                }))
              }
            />
          </Suspense>
        ) : null}
      </section>
    </TabShell>
  );
}

export function PatientAppointmentsPage(...args: Parameters<typeof usePatientAppointmentsPageContent>) {
  return usePatientAppointmentsPageContent(...args);
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  portalOrderPhaseLabel,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
