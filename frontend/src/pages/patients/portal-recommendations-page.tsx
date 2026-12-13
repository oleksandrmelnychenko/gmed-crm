import { doctorNameWithTitle } from "@/lib/doctor-name";
import {
  ScreenTranslateButton,
  ScreenTranslationDisclaimer,
  useScreenTranslation,
} from "@/components/screen-translation";
import {
  FieldAudienceBadge,
  fieldAudienceInputClass,
  FieldLabelWithAudience,
} from "@/components/ui/field-audience-badge";
import { PortalInfoRow, PortalListItem, PortalDateChip } from "./ui/portal-page-layout";
import { startTransition, useEffect, useMemo, useReducer, type FormEvent, type ReactNode, type SetStateAction } from "react";
import { CalendarPlus, CheckCircle2, ClipboardPenLine, ListChecks, LoaderCircle, MessageCircle, RefreshCw, XCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Banner,
  CountBadge,
  EmptyCell,
  Field,
  ListItem,
  PageHeader,
  Section,
  StatusBadge,
  TabLoader,
  TabShell,
  SuccessBanner,
  checkboxClass,
  inputClass,
  textareaClass,
  tokens,
} from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKeyOf, formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { isPortalSubscriptionPaused } from "@/lib/portal-subscription";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { portalText, usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { appointmentRequestStands } from "@/pages/patients/model/portal-shared";
import {
  decidePortalRecommendation,
  fetchPortalRecommendations,
  requestRecommendationAppointment,
} from "@/pages/patients/data/portal-api";
import {
  documentCategoryLabel,
  recommendationStatusTone,
  usePortalLabels,
  portalRecommendationDoctor,
} from "@/pages/patients/model/portal-shared";
import type { PortalRecommendationItem } from "@/pages/patients/model/portal-shared";
import { cn } from "@/lib/utils";
import { doctorSpecialtyLabel, type SpecializationLabelLang } from "@/pages/providers/model/specialization-labels";
import type { SpecializationItem } from "@/pages/providers/model/types";

const PORTAL_RECOMMENDATION_REALTIME_EVENTS = [
  "recommendation.created",
  "recommendation.updated",
  "recommendation.patient_decision",
  "recommendation.appointment_requested",
  "appointment_request.created",
] as const;

interface PatientRecommendationsState {
  recommendations: PortalRecommendationItem[];
  loading: boolean;
  refreshing: boolean;
  busyId: string | null;
  /** The recommendation whose decline waits for the patient's "yes". */
  confirmDeclineId: string | null;
  error: string;
  notice: string;
  version: number;
}

type PatientRecommendationsAction =
  | Partial<PatientRecommendationsState>
  | ((current: PatientRecommendationsState) => Partial<PatientRecommendationsState>);

const INITIAL_PATIENT_RECOMMENDATIONS_STATE: PatientRecommendationsState = {
  recommendations: [],
  loading: true,
  refreshing: false,
  busyId: null,
  confirmDeclineId: null,
  error: "",
  notice: "",
  version: 0,
};

/**
 * "Recommended on …" and "valid until …" of a recommendation as one line,
 * empty when staff set neither (global QA 2026-11-10: the card showed no
 * date although a validity was set).
 */
function recommendationPeriodParts(
  item: Pick<PortalRecommendationItem, "recommended_on" | "valid_from" | "valid_to">,
  formatDate: (value?: string | null) => string,
  lang: PortalLang,
): string[] {
  const parts: string[] = [];
  if (item.recommended_on) {
    const date = formatDate(item.recommended_on);
    parts.push(
      portalText(lang, {
        ru: `Рекомендовано ${date}`,
        de: `Empfohlen am ${date}`,
        en: `Recommended on ${date}`,
        es: `Recomendado el ${date}`,
      }),
    );
  }
  if (item.valid_from && item.valid_to) {
    const from = formatDate(item.valid_from);
    const to = formatDate(item.valid_to);
    parts.push(
      portalText(lang, {
        ru: `Актуально ${from} – ${to}`,
        de: `Gültig ${from} – ${to}`,
        en: `Valid ${from} – ${to}`,
        es: `Vigente del ${from} al ${to}`,
      }),
    );
  } else if (item.valid_to) {
    const date = formatDate(item.valid_to);
    parts.push(
      portalText(lang, {
        ru: `Актуально до ${date}`,
        de: `Gültig bis ${date}`,
        en: `Valid until ${date}`,
        es: `Vigente hasta el ${date}`,
      }),
    );
  } else if (item.valid_from) {
    const date = formatDate(item.valid_from);
    parts.push(
      portalText(lang, {
        ru: `Актуально с ${date}`,
        de: `Gültig ab ${date}`,
        en: `Valid from ${date}`,
        es: `Vigente desde el ${date}`,
      }),
    );
  }
  return parts;
}

export function portalRecommendationsText(lang: PortalLang) {
  return {
    title: portalText(lang, {
      ru: "Медицинские рекомендации",
      de: "Medizinische Empfehlungen",
      en: "Medical recommendations",
      es: "Recomendaciones médicas",
    }),
    active: portalText(lang, {
      ru: "Активные",
      de: "Aktiv",
      en: "Active",
      es: "Activas",
    }),
    refresh: portalText(lang, {
      ru: "Обновить",
      de: "Aktualisieren",
      en: "Refresh",
      es: "Actualizar",
    }),
    pausedNote: portalText(lang, {
      ru: "Абонемент на паузе — новые запросы на запись временно недоступны.",
      de: "Ihr Abonnement ist pausiert – neue Terminanfragen sind vorübergehend nicht möglich.",
      en: "Your membership is paused — new appointment requests are temporarily unavailable.",
      es: "Su suscripción está en pausa; las nuevas solicitudes de cita no están disponibles temporalmente.",
    }),
    emptyTitle: portalText(lang, {
      ru: "Пока нет доступных медицинских рекомендаций.",
      de: "Derzeit liegen noch keine medizinischen Empfehlungen vor.",
      en: "No medical recommendations available yet.",
      es: "Todavía no hay recomendaciones médicas disponibles.",
    }),
    careTeam: portalText(lang, {
      ru: "Медицинская команда GMED",
      de: "GMED-Betreuungsteam",
      en: "GMED care team",
      es: "Equipo médico de GMED",
    }),
    due: portalText(lang, {
      ru: "Срок",
      de: "Fällig",
      en: "Due",
      es: "Plazo",
    }),
    yourDecision: portalText(lang, {
      ru: "Ваше решение",
      de: "Ihre Entscheidung",
      en: "Your decision",
      es: "Su decisión",
    }),
    appointmentRequestLabel: portalText(lang, {
      ru: "Запрос на визит",
      de: "Terminanfrage",
      en: "Appointment request",
      es: "Solicitud de cita",
    }),
    schedule: portalText(lang, {
      ru: "Записаться",
      de: "Termin anfragen",
      en: "Request appointment",
      es: "Solicitar cita",
    }),
    requestCreated: portalText(lang, {
      ru: "Запрос отправлен",
      de: "Anfrage gesendet",
      en: "Request sent",
      es: "Solicitud enviada",
    }),
    alreadyDone: portalText(lang, {
      ru: "Уже пройдено",
      de: "Bereits erledigt",
      en: "Already completed",
      es: "Ya realizado",
    }),
    needConsultation: portalText(lang, {
      ru: "Нужна консультация",
      de: "Rücksprache gewünscht",
      en: "Need consultation",
      es: "Necesito consulta",
    }),
    decline: portalText(lang, {
      ru: "Отказаться",
      de: "Ablehnen",
      en: "Decline",
      es: "Rechazar",
    }),
    declineConfirmTitle: portalText(lang, {
      ru: "Отказаться от этой рекомендации?",
      de: "Diese Empfehlung ablehnen?",
      en: "Decline this recommendation?",
      es: "¿Rechazar esta recomendación?",
    }),
    declineConfirmBody: portalText(lang, {
      ru: "Рекомендация будет закрыта, а связанный запрос на запись (если он был создан) — отменён.",
      de: "Die Empfehlung wird geschlossen und eine eventuell offene Terminanfrage wird zurückgezogen.",
      en: "The recommendation will be closed and any open appointment request will be withdrawn.",
      es: "La recomendación se cerrará y cualquier solicitud de cita abierta quedará anulada.",
    }),
    declineConfirmYes: portalText(lang, {
      ru: "Да, отказаться",
      de: "Ja, ablehnen",
      en: "Yes, decline",
      es: "Sí, rechazar",
    }),
    declineConfirmNo: portalText(lang, {
      ru: "Оставить",
      de: "Behalten",
      en: "Keep",
      es: "Mantener",
    }),
    declinedNote: portalText(lang, {
      ru: "Вы отказались от этой рекомендации. Если передумали, можно запросить консультацию.",
      de: "Sie haben diese Empfehlung abgelehnt. Bei Fragen können Sie jederzeit eine Rücksprache anfragen.",
      en: "You declined this recommendation. If you change your mind, you can request a consultation.",
      es: "Rechazó esta recomendación. Si cambia de opinión, puede solicitar una consulta.",
    }),
    appointmentRequestCreated: portalText(lang, {
      ru: "Запрос на запись создан и передан команде GMED.",
      de: "Ihre Terminanfrage wurde erstellt und an das GMED-Team übermittelt.",
      en: "Your appointment request has been created and sent to the GMED team.",
      es: "Su solicitud de cita se ha creado y enviado al equipo de GMED.",
    }),
    decisionSaved: portalText(lang, {
      ru: "Ваше решение сохранено.",
      de: "Ihre Entscheidung wurde gespeichert.",
      en: "Your decision has been saved.",
      es: "Su decisión se ha guardado.",
    }),
    failedToLoad: portalText(lang, {
      ru: "Не удалось загрузить рекомендации.",
      de: "Empfehlungen konnten nicht geladen werden.",
      en: "Failed to load recommendations.",
      es: "No se pudieron cargar las recomendaciones.",
    }),
    failedToSaveAction: portalText(lang, {
      ru: "Не удалось сохранить действие.",
      de: "Die Aktion konnte nicht gespeichert werden.",
      en: "Failed to save your action.",
      es: "No se pudo guardar su acción.",
    }),
  };
}

function patientRecommendationsReducer(
  current: PatientRecommendationsState,
  action: PatientRecommendationsAction,
): PatientRecommendationsState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

export function PatientRecommendationsPage() {
  const { portalLang } = usePortalLang();
  const copy = portalRecommendationsText(portalLang);
  const {
    formatPortalDate,
    portalStatusLabel,
    recommendationDecisionLabel,
    recommendationTypeLabel,
  } = usePortalLabels(portalLang);
  const { user } = useAuth();
  const [recommendationsState, dispatchRecommendationsState] = useReducer(
    patientRecommendationsReducer,
    INITIAL_PATIENT_RECOMMENDATIONS_STATE,
  );
  const {
    busyId,
    confirmDeclineId,
    error,
    loading,
    notice,
    recommendations,
    refreshing,
    version,
  } = recommendationsState;
  const isPatientPortalUser = user?.role === "patient";
  const subscriptionPaused = isPortalSubscriptionPaused(user ?? null, usePortalPatientId(user?.id));

  useRealtimeSubscription(PORTAL_RECOMMENDATION_REALTIME_EVENTS, () => {
    clearApiCache("/me/recommendations");
    clearApiCache("/me/next-actions");
    dispatchRecommendationsState((current) => ({ version: current.version + 1 }));
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      if (!isPatientPortalUser) {
        dispatchRecommendationsState({
          recommendations: [],
          error: "",
          loading: false,
          refreshing: false,
        });
        return;
      }

      dispatchRecommendationsState((current) => ({
        refreshing: !current.loading,
        error: "",
      }));

      try {
        const rows = await fetchPortalRecommendations();
        if (cancelled) return;
        startTransition(() =>
          dispatchRecommendationsState({
            recommendations: rows,
            error: "",
            loading: false,
            refreshing: false,
          }),
        );
      } catch (err) {
        if (cancelled) return;
        dispatchRecommendationsState({
          error: err instanceof Error ? err.message : copy.failedToLoad,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [copy.failedToLoad, isPatientPortalUser, version]);

  const activeCount = useMemo(
    () => recommendations.filter((item) => item.status === "active").length,
    [recommendations],
  );

  async function handleDecision(recommendationId: string, decision: string) {
    if (!isPatientPortalUser) {
      return;
    }

    dispatchRecommendationsState({
      busyId: `${recommendationId}:${decision}`,
      confirmDeclineId: null,
      error: "",
      notice: "",
    });

    try {
      const successNotice =
        decision === "schedule"
          ? copy.appointmentRequestCreated
          : copy.decisionSaved;
      if (decision === "schedule") {
        // The request text the patient re-reads is written in the cabinet's language.
        await requestRecommendationAppointment(recommendationId, { language: portalLang });
      } else {
        await decidePortalRecommendation(recommendationId, { decision });
      }
      clearApiCache("/me/recommendations");
      clearApiCache("/me/next-actions");
      dispatchRecommendationsState((current) => ({
        busyId: null,
        notice: successNotice,
        version: current.version + 1,
      }));
    } catch (err) {
      dispatchRecommendationsState({
        busyId: null,
        error: err instanceof Error ? err.message : copy.failedToSaveAction,
      });
    }
  }

  // The doctors write in German: «Перевести» shows the texts in the language
  // of the portal, machine-made and marked so (owner 2026-11-28).
  const translation = useScreenTranslation(
    recommendations.flatMap((item) => [item.title, item.description]),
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

  if (!isPatientPortalUser) {
    return <StaffRecommendationsWorkspace />;
  }

  return (
    <TabShell className="mt-0 min-h-0 space-y-3">
      <PageHeader
        title={copy.title}
        actions={
          <>
            <ScreenTranslateButton translation={translation} lang={portalLang} />

            <span className="self-center max-lg:col-span-full max-lg:justify-self-start"><CountBadge>{copy.active}: {activeCount}</CountBadge></span>
            <Button
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9 pointer-coarse:min-h-11")}
              onClick={() => {
                clearApiCache("/me/recommendations");
                clearApiCache("/me/next-actions");
                dispatchRecommendationsState((current) => ({ version: current.version + 1 }));
              }}
            >
              <RefreshCw className={cn("size-4", refreshing && "animate-spin")} />
              {copy.refresh}
            </Button>
          </>
        }
      />

      <ScreenTranslationDisclaimer translation={translation} lang={portalLang} />

      {subscriptionPaused ? (
        <Banner tone="warning" withIcon>
          <span data-testid="portal-recommendations-paused">{copy.pausedNote}</span>
        </Banner>
      ) : null}
      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}

      {recommendations.length === 0 ? (
        <PortalListItem className="space-y-1">
          <p className="text-sm font-semibold text-foreground">
            {copy.emptyTitle}
          </p>
        </PortalListItem>
      ) : (
        <section className="grid items-start gap-3 xl:grid-cols-2">
          {recommendations.map((item) => {
            const recommendationId = item.recommendation_id || item.id;
            const disabled = busyId?.startsWith(`${recommendationId}:`) ?? false;
            const isClosed = ["completed", "declined", "cancelled", "superseded"].includes(item.status);
            const periodParts = recommendationPeriodParts(item, formatPortalDate, portalLang);
            // The patient's own decline can be taken back: asking for a
            // consultation puts the recommendation back to "active".
            const declinedByPatient = item.status === "declined" && item.patient_decision === "declined";
            const confirmingDecline = confirmDeclineId === recommendationId;

            return (
              <PortalListItem key={recommendationId} className="space-y-2">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0 flex-1 basis-56">
                    <div className="flex flex-wrap gap-1.5">
                      <StatusBadge status={item.status} className={recommendationStatusTone(item.status)}>
                        {portalStatusLabel(item.status)}
                      </StatusBadge>
                      <CountBadge>
                        {recommendationTypeLabel(item.recommendation_type)}
                      </CountBadge>
                    </div>
                    <h2 className="mt-2 text-base font-semibold text-foreground">{tr(item.title)}</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                      {[portalRecommendationDoctor(item), item.source_appointment_title, item.source_document_name, item.source_order_number]
                        .filter(Boolean)
                        .join(" / ") || copy.careTeam}
                    </p>
                  </div>
                  {item.due_at ? (
                    <PortalDateChip>{copy.due} {formatPortalDate(item.due_at)}</PortalDateChip>
                  ) : null}
                </div>

                {periodParts.length > 0 ? (
                  <p className="text-xs text-muted-foreground" data-testid="portal-recommendation-period">
                    {periodParts.join(" · ")}
                  </p>
                ) : null}

                {item.description ? (
                  <div className="border-l-2 border-border pl-3 text-sm leading-5 text-foreground whitespace-pre-wrap">
                    {tr(item.description)}
                  </div>
                ) : null}

                {item.patient_decision ? (
                  <PortalInfoRow
                    label={copy.yourDecision}
                    // The status after the decision is the visit request's, and says so: «Нужна
                    // консультация / Отменено» read as if the decision was cancelled.
                    value={`${recommendationDecisionLabel(item.patient_decision)}${item.appointment_request_status ? ` · ${copy.appointmentRequestLabel}: ${portalStatusLabel(item.appointment_request_status)}` : ""}`}
                  />
                ) : null}

                {!isClosed ? (
                  <div className="grid grid-cols-2 gap-2 border-t border-border/60 pt-2.5 sm:flex sm:flex-wrap sm:gap-1.5">
                    <ActionButton
                      variant="default"
                      className="col-span-2 sm:col-span-1"
                      busy={busyId === `${recommendationId}:schedule`}
                      disabled={disabled || subscriptionPaused || appointmentRequestStands(item)}
                      icon={<CalendarPlus className="size-4 shrink-0" />}
                      label={appointmentRequestStands(item) ? copy.requestCreated : copy.schedule}
                      onClick={() => void handleDecision(recommendationId, "schedule")}
                    />
                    <ActionButton
                      variant="outline"
                      busy={busyId === `${recommendationId}:already_done`}
                      disabled={disabled}
                      icon={<CheckCircle2 className="size-4 shrink-0" />}
                      label={copy.alreadyDone}
                      onClick={() => void handleDecision(recommendationId, "already_done")}
                    />
                    <ActionButton
                      variant="outline"
                      busy={busyId === `${recommendationId}:need_consultation`}
                      disabled={disabled}
                      icon={<MessageCircle className="size-4 shrink-0" />}
                      label={copy.needConsultation}
                      onClick={() => void handleDecision(recommendationId, "need_consultation")}
                    />
                    <ActionButton
                      variant="ghost"
                      className="col-span-2 sm:col-span-1"
                      busy={busyId === `${recommendationId}:declined`}
                      disabled={disabled || confirmingDecline}
                      icon={<XCircle className="size-4 shrink-0" />}
                      label={copy.decline}
                      onClick={() => dispatchRecommendationsState({ confirmDeclineId: recommendationId })}
                    />
                  </div>
                ) : null}

                {!isClosed && confirmingDecline ? (
                  // A decline closes the card and withdraws its visit request:
                  // it is asked for once more (global QA 2026-11-10).
                  <div
                    role="alertdialog"
                    aria-label={copy.declineConfirmTitle}
                    className="space-y-2 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2.5"
                    data-testid="portal-recommendation-decline-confirm"
                  >
                    <p className="text-sm font-semibold text-foreground">
                      {copy.declineConfirmTitle}
                    </p>
                    <p className="text-sm text-muted-foreground">
                      {copy.declineConfirmBody}
                    </p>
                    <div className="flex flex-wrap gap-2 sm:gap-1.5">
                      <Button
                        type="button"
                        variant="destructive"
                        className="min-h-11 flex-1 rounded-lg px-3 text-xs sm:h-8 sm:min-h-0 sm:flex-none"
                        disabled={disabled}
                        onClick={() => void handleDecision(recommendationId, "declined")}
                      >
                        {busyId === `${recommendationId}:declined` ? <LoaderCircle className="size-4 animate-spin" /> : <XCircle className="size-4" />}
                        {copy.declineConfirmYes}
                      </Button>
                      <Button
                        type="button"
                        variant="outline"
                        className="min-h-11 flex-1 rounded-lg px-3 text-xs sm:h-8 sm:min-h-0 sm:flex-none"
                        disabled={disabled}
                        onClick={() => dispatchRecommendationsState({ confirmDeclineId: null })}
                      >
                        {copy.declineConfirmNo}
                      </Button>
                    </div>
                  </div>
                ) : null}

                {declinedByPatient ? (
                  <div
                    className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-2"
                    data-testid="portal-recommendation-declined-note"
                  >
                    <p className="min-w-0 flex-1 basis-56 text-sm text-muted-foreground">
                      {copy.declinedNote}
                    </p>
                    <ActionButton
                      variant="outline"
                      busy={busyId === `${recommendationId}:need_consultation`}
                      disabled={disabled}
                      icon={<MessageCircle className="size-4" />}
                      label={copy.needConsultation}
                      onClick={() => void handleDecision(recommendationId, "need_consultation")}
                    />
                  </div>
                ) : null}
              </PortalListItem>
            );
          })}
        </section>
      )}
    </TabShell>
  );
}

type StaffPatientOption = {
  id: string;
  patient_id: string;
  first_name?: string | null;
  last_name?: string | null;
};

type StaffDoctorOption = {
  id: string;
  provider_id: string;
  provider_name: string;
  name: string;
  title?: string | null;
  fachbereich?: string | null;
  specializations?: SpecializationItem[];
};

type StaffOrderOption = {
  id: string;
  order_number: string;
  phase?: string | null;
  status?: string | null;
  created_at?: string | null;
};

type StaffAppointmentOption = {
  id: string;
  title: string;
  date: string;
  time_start?: string | null;
  status?: string | null;
  provider_name?: string | null;
  doctor_name?: string | null;
};

type StaffDocumentOption = {
  id: string;
  filename?: string | null;
  auto_name?: string | null;
  category?: string | null;
  status?: string | null;
  created_at?: string | null;
};

type RecommendationFormState = {
  id: string;
  title: string;
  description: string;
  recommendation_type: string;
  priority: string;
  status: string;
  due_at: string;
  portal_visible: boolean;
  source_doctor_id: string;
  source_appointment_id: string;
  source_document_id: string;
  source_order_id: string;
};

const RECOMMENDATION_TYPE_OPTIONS = [
  "follow_up",
  "consultation",
  "lab_test",
  "imaging",
  "document",
  "medication_review",
  "other",
] as const;

const RECOMMENDATION_PRIORITY_OPTIONS = ["low", "normal", "high", "urgent"] as const;
const RECOMMENDATION_STATUS_OPTIONS = [
  "active",
  "completed",
  "declined",
  "cancelled",
  "superseded",
] as const;

function emptyRecommendationForm(): RecommendationFormState {
  return {
    id: "",
    title: "",
    description: "",
    recommendation_type: "follow_up",
    priority: "normal",
    status: "active",
    due_at: "",
    portal_visible: false,
    source_doctor_id: "",
    source_appointment_id: "",
    source_document_id: "",
    source_order_id: "",
  };
}

interface StaffRecommendationsState {
  patients: StaffPatientOption[];
  doctors: StaffDoctorOption[];
  selectedPatientId: string;
  recommendations: PortalRecommendationItem[];
  orders: StaffOrderOption[];
  appointments: StaffAppointmentOption[];
  documents: StaffDocumentOption[];
  form: RecommendationFormState;
  lookupLoading: boolean;
  patientLoading: boolean;
  saving: boolean;
  busyId: string;
  error: string;
  notice: string;
  version: number;
}

type StaffRecommendationsAction =
  | Partial<StaffRecommendationsState>
  | ((current: StaffRecommendationsState) => Partial<StaffRecommendationsState>);

function createStaffRecommendationsState(): StaffRecommendationsState {
  return {
    patients: [],
    doctors: [],
    selectedPatientId: "",
    recommendations: [],
    orders: [],
    appointments: [],
    documents: [],
    form: emptyRecommendationForm(),
    lookupLoading: true,
    patientLoading: false,
    saving: false,
    busyId: "",
    error: "",
    notice: "",
    version: 0,
  };
}

function staffRecommendationsReducer(
  current: StaffRecommendationsState,
  action: StaffRecommendationsAction,
): StaffRecommendationsState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

function resolveStaffRecommendationsStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function useStaffRecommendationsWorkspaceContent() {
  const { t, lang } = useLang();
  const {
    formatPortalDate,
    portalOrderPhaseLabel,
    portalStatusLabel,
    recommendationDecisionLabel,
    recommendationPriorityLabel,
    recommendationTypeLabel,
  } = usePortalLabels(lang);
  const { formatDocumentOption } = useLanguageHelpers();
  const { user } = useAuth();
  const [staffState, dispatchStaffState] = useReducer(
    staffRecommendationsReducer,
    undefined,
    createStaffRecommendationsState,
  );
  const {
    appointments,
    busyId,
    doctors,
    documents,
    error,
    form,
    lookupLoading,
    notice,
    orders,
    patientLoading,
    patients,
    recommendations,
    saving,
    selectedPatientId,
    version,
  } = staffState;
  const setSelectedPatientId = (nextValue: SetStateAction<string>) =>
    dispatchStaffState((current) => ({ selectedPatientId: resolveStaffRecommendationsStateAction(nextValue, current.selectedPatientId) }));
  const setForm = (nextValue: SetStateAction<RecommendationFormState>) =>
    dispatchStaffState((current) => ({ form: resolveStaffRecommendationsStateAction(nextValue, current.form) }));
  const setSaving = (nextValue: SetStateAction<boolean>) =>
    dispatchStaffState((current) => ({ saving: resolveStaffRecommendationsStateAction(nextValue, current.saving) }));
  const setBusyId = (nextValue: SetStateAction<string>) =>
    dispatchStaffState((current) => ({ busyId: resolveStaffRecommendationsStateAction(nextValue, current.busyId) }));
  const setError = (nextValue: SetStateAction<string>) =>
    dispatchStaffState((current) => ({ error: resolveStaffRecommendationsStateAction(nextValue, current.error) }));
  const setNotice = (nextValue: SetStateAction<string>) =>
    dispatchStaffState((current) => ({ notice: resolveStaffRecommendationsStateAction(nextValue, current.notice) }));
  const setVersion = (nextValue: SetStateAction<number>) =>
    dispatchStaffState((current) => ({ version: resolveStaffRecommendationsStateAction(nextValue, current.version) }));
  const canEdit = user?.role === "ceo" || user?.role === "patient_manager";

  useEffect(() => {
    let cancelled = false;
    if (!canEdit) {
      dispatchStaffState({ lookupLoading: false });
      return () => {
        cancelled = true;
      };
    }
    dispatchStaffState({ lookupLoading: true, error: "" });

    Promise.all([
      apiFetch<StaffPatientOption[]>("/patients?active_only=true", { cacheTtlMs: 60_000 }),
      apiFetch<StaffDoctorOption[]>("/cases/meta/doctors", { cacheTtlMs: 60_000 }).catch(() => []),
    ])
      .then(([patientRows, doctorRows]) => {
        if (cancelled) return;
        startTransition(() => {
          dispatchStaffState((current) => ({
            patients: patientRows,
            doctors: doctorRows,
            selectedPatientId:
              patientRows.length === 1
                ? current.selectedPatientId || patientRows[0].id
                : current.selectedPatientId,
          }));
        });
      })
      .catch((err) => {
        if (cancelled) return;
        dispatchStaffState({
          error: err instanceof Error ? err.message : t.patient_recommendations_staff_lookup_failed,
        });
      })
      .finally(() => {
        if (!cancelled) dispatchStaffState({ lookupLoading: false });
      });

    return () => {
      cancelled = true;
    };
  }, [canEdit, t.patient_recommendations_staff_lookup_failed]);

  useEffect(() => {
    let cancelled = false;

    if (!selectedPatientId || !canEdit) {
      dispatchStaffState({
        recommendations: [],
        orders: [],
        appointments: [],
        documents: [],
        patientLoading: false,
      });
      return;
    }

    dispatchStaffState({ patientLoading: true, error: "" });

    Promise.all([
      apiFetch<PortalRecommendationItem[]>(`/patients/${selectedPatientId}/recommendations`, {
        forceFresh: true,
      }),
      apiFetch<StaffOrderOption[]>(`/patients/${selectedPatientId}/orders`).catch(() => []),
      apiFetch<StaffAppointmentOption[]>(`/patients/${selectedPatientId}/appointments`).catch(() => []),
      apiFetch<StaffDocumentOption[]>(`/patients/${selectedPatientId}/documents`).catch(() => []),
    ])
      .then(([recommendationRows, orderRows, appointmentRows, documentRows]) => {
        if (cancelled) return;
        startTransition(() => {
          dispatchStaffState({
            recommendations: recommendationRows,
            orders: orderRows,
            appointments: appointmentRows,
            documents: documentRows,
          });
        });
      })
      .catch((err) => {
        if (cancelled) return;
        dispatchStaffState({
          error: err instanceof Error ? err.message : t.patient_recommendations_staff_load_failed,
        });
      })
      .finally(() => {
        if (!cancelled) dispatchStaffState({ patientLoading: false });
      });

    return () => {
      cancelled = true;
    };
  }, [canEdit, selectedPatientId, t.patient_recommendations_staff_load_failed, version]);

  const selectedPatient = useMemo(
    () => patients.find((patient) => patient.id === selectedPatientId) ?? null,
    [patients, selectedPatientId],
  );
  const activeCount = useMemo(
    () => recommendations.filter((item) => item.status === "active").length,
    [recommendations],
  );
  const releasedCount = useMemo(
    () => recommendations.filter((item) => item.portal_visible).length,
    [recommendations],
  );

  function resetForm() {
    setForm(emptyRecommendationForm());
  }

  function clearRecommendationCaches(patientId: string) {
    clearApiCache(`/patients/${patientId}/recommendations`);
    clearApiCache("/me/recommendations");
    clearApiCache("/me/next-actions");
  }

  async function handleSubmitRecommendation(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selectedPatientId || !canEdit) return;
    if (!form.title.trim()) {
      setError(t.patient_recommendations_staff_title_required);
      return;
    }

    setSaving(true);
    setError("");
    setNotice("");

    const payload: Record<string, unknown> = {
      title: form.title.trim(),
      description: form.description.trim() || null,
      recommendation_type: form.recommendation_type,
      priority: form.priority,
      due_at: form.due_at || null,
      portal_visible: form.portal_visible,
      source_doctor_id: form.source_doctor_id || null,
      source_appointment_id: form.source_appointment_id || null,
      source_document_id: form.source_document_id || null,
      source_order_id: form.source_order_id || null,
    };
    if (form.id) {
      payload.status = form.status;
    }

    try {
      await apiFetch<PortalRecommendationItem>(
        form.id
          ? `/patients/${selectedPatientId}/recommendations/${form.id}/update`
          : `/patients/${selectedPatientId}/recommendations`,
        {
          method: "POST",
          body: JSON.stringify(payload),
        },
      );
      clearRecommendationCaches(selectedPatientId);
      resetForm();
      setNotice(form.id ? t.patient_recommendations_staff_updated : t.patient_recommendations_staff_created);
      setVersion((current) => current + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : t.patient_recommendations_staff_save_failed);
    } finally {
      setSaving(false);
    }
  }

  function handleEditRecommendation(item: PortalRecommendationItem) {
    setForm({
      id: item.id || item.recommendation_id,
      title: item.title ?? "",
      description: item.description ?? "",
      recommendation_type: item.recommendation_type || "follow_up",
      priority: item.priority || "normal",
      status: item.status || "active",
      due_at: formatDateInput(item.due_at),
      portal_visible: Boolean(item.portal_visible),
      source_doctor_id: item.source_doctor_id ?? "",
      source_appointment_id: item.source_appointment_id ?? "",
      source_document_id: item.source_document_id ?? "",
      source_order_id: item.source_order_id ?? "",
    });
  }

  async function handleTogglePortalVisibility(item: PortalRecommendationItem) {
    if (!selectedPatientId || !canEdit) return;
    const recommendationId = item.id || item.recommendation_id;
    setBusyId(`${recommendationId}:visibility`);
    setError("");
    setNotice("");

    try {
      await apiFetch<PortalRecommendationItem>(
        `/patients/${selectedPatientId}/recommendations/${recommendationId}/update`,
        {
          method: "POST",
          body: JSON.stringify({ portal_visible: !item.portal_visible }),
        },
      );
      clearRecommendationCaches(selectedPatientId);
      setNotice(
        item.portal_visible
          ? t.patient_recommendations_staff_hidden
          : t.patient_recommendations_staff_released,
      );
      setVersion((current) => current + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : t.patient_recommendations_staff_visibility_failed);
    } finally {
      setBusyId("");
    }
  }

  if (!canEdit) {
    return (
      <TabShell className="mt-0 min-h-0">
        <PageHeader
          title={t.patient_recommendations_staff_title}
          description={t.patient_recommendations_staff_forbidden_description}
        />
        <EmptyCell>{t.patient_recommendations_staff_forbidden_empty}</EmptyCell>
      </TabShell>
    );
  }

  if (lookupLoading) {
    return (
      <Section icon={ClipboardPenLine} title={t.patient_recommendations_staff_title}>
        <TabLoader />
      </Section>
    );
  }

  return (
    <TabShell className="mt-0 min-h-0">
      <PageHeader
        title={t.patient_recommendations_staff_title}
        description={t.patient_recommendations_staff_description}
        actions={
          <Button
            type="button"
            variant="outline"
            className="rounded-lg"
            disabled={!selectedPatientId || patientLoading}
            onClick={() => setVersion((current) => current + 1)}
          >
            <RefreshCw className={cn("size-4", patientLoading && "animate-spin")} />
            {t.patient_recommendations_staff_refresh}
          </Button>
        }
      />

      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}

      <Section
        title={t.patient_recommendations_staff_patient_context}
        accessory={
          <div className="flex flex-wrap gap-2">
            <CountBadge>{t.patient_recommendations_staff_active_suffix}: {activeCount}</CountBadge>
            <CountBadge>{t.patient_recommendations_staff_released_suffix}: {releasedCount}</CountBadge>
          </div>
        }
      >
        <Field label={t.patient_recommendations_staff_patient}>
          <NativeComboboxSelect
            value={selectedPatientId}
            onChange={(event) => {
              setSelectedPatientId(event.target.value);
              resetForm();
            }}
          >
            <option value="">{t.patient_recommendations_staff_select_patient}</option>
            {patients.map((patient) => (
              <option key={patient.id} value={patient.id}>
                {formatPatientOption(patient)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        {selectedPatient ? (
          <p className="text-xs text-muted-foreground">
            {t.patient_recommendations_staff_editing_for} {formatPatientOption(selectedPatient)}.
          </p>
        ) : null}
      </Section>

      {selectedPatientId ? (
        <form onSubmit={handleSubmitRecommendation}>
          <Section
            title={form.id ? t.patient_recommendations_staff_edit : t.patient_recommendations_staff_create}
            accessory={
              form.id
                ? <CountBadge>{t.patient_recommendations_staff_editing_badge}</CountBadge>
                : <CountBadge>{t.patient_recommendations_staff_draft_badge}</CountBadge>
            }
          >
            <div className="grid gap-3 md:grid-cols-2">
              <Field
                label={
                  <FieldLabelWithAudience
                    audience={form.portal_visible ? "patient" : "internal"}
                    lang={lang}
                  >
                    {t.patient_recommendations_staff_field_title}
                  </FieldLabelWithAudience>
                }
              >
                <input
                  value={form.title}
                  onChange={(event) => setForm((current) => ({ ...current, title: event.target.value }))}
                  className={cn(
                    inputClass,
                    "w-full border border-input px-3 text-sm",
                    fieldAudienceInputClass(form.portal_visible ? "patient" : "internal"),
                  )}
                  placeholder={t.patient_recommendations_staff_title_placeholder}
                />
              </Field>
              <Field label={t.patient_recommendations_staff_field_due_date}>
                <Input
                  type="date"
                  value={form.due_at}
                  onChange={(event) => setForm((current) => ({ ...current, due_at: event.target.value }))}
                  className={cn(inputClass, "w-full border border-input px-3 text-sm")}
                />
              </Field>
              <Field label={t.patient_recommendations_staff_field_type}>
                <NativeComboboxSelect
                  value={form.recommendation_type}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, recommendation_type: event.target.value }))
                  }
                >
                  {RECOMMENDATION_TYPE_OPTIONS.map((value) => (
                    <option key={value} value={value}>
                      {recommendationTypeLabel(value)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.patient_recommendations_staff_field_priority}>
                <NativeComboboxSelect
                  value={form.priority}
                  onChange={(event) => setForm((current) => ({ ...current, priority: event.target.value }))}
                >
                  {RECOMMENDATION_PRIORITY_OPTIONS.map((value) => (
                    <option key={value} value={value}>
                      {recommendationPriorityLabel(value)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              {form.id ? (
                <Field label={t.patient_recommendations_staff_field_status}>
                  <NativeComboboxSelect
                    value={form.status}
                    onChange={(event) => setForm((current) => ({ ...current, status: event.target.value }))}
                  >
                    {RECOMMENDATION_STATUS_OPTIONS.map((value) => (
                      <option key={value} value={value}>
                        {portalStatusLabel(value)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              ) : null}
              <Field label={t.patient_recommendations_staff_field_source_doctor}>
                <NativeComboboxSelect
                  value={form.source_doctor_id}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, source_doctor_id: event.target.value }))
                  }
                >
                  <option value="">{t.patient_recommendations_staff_no_doctor_link}</option>
                  {doctors.map((doctor) => (
                    <option key={doctor.id} value={doctor.id}>
                      {formatDoctorOption(doctor, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.patient_recommendations_staff_field_source_order}>
                <NativeComboboxSelect
                  value={form.source_order_id}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, source_order_id: event.target.value }))
                  }
                >
                  <option value="">{t.patient_recommendations_staff_no_order_link}</option>
                  {orders.map((order) => (
                    <option key={order.id} value={order.id}>
                      {order.order_number} {order.phase ? `/ ${portalOrderPhaseLabel(order.phase)}` : ""}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.patient_recommendations_staff_field_source_appointment}>
                <NativeComboboxSelect
                  value={form.source_appointment_id}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, source_appointment_id: event.target.value }))
                  }
                >
                  <option value="">{t.patient_recommendations_staff_no_appointment_link}</option>
                  {appointments.map((appointment) => (
                    <option key={appointment.id} value={appointment.id}>
                      {formatAppointmentOption(appointment)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.patient_recommendations_staff_field_source_document}>
                <NativeComboboxSelect
                  value={form.source_document_id}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, source_document_id: event.target.value }))
                  }
                >
                  <option value="">{t.patient_recommendations_staff_no_document_link}</option>
                  {documents.map((document) => (
                    <option key={document.id} value={document.id}>
                      {formatDocumentOption(document)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            </div>
            <Field
              label={
                <FieldLabelWithAudience
                  audience={form.portal_visible ? "patient" : "internal"}
                  lang={lang}
                >
                  {t.patient_recommendations_staff_field_description}
                </FieldLabelWithAudience>
              }
            >
              <textarea
                value={form.description}
                onChange={(event) => setForm((current) => ({ ...current, description: event.target.value }))}
                className={cn(
                  textareaClass,
                  fieldAudienceInputClass(form.portal_visible ? "patient" : "internal"),
                )}
                placeholder={t.patient_recommendations_staff_description_placeholder}
              />
            </Field>
            <label className="flex flex-wrap items-center gap-3 rounded-xl border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
              <input
                type="checkbox"
                checked={form.portal_visible}
                onChange={(event) =>
                  setForm((current) => ({ ...current, portal_visible: event.target.checked }))
                }
                className={checkboxClass}
              />
              <span>{t.patient_recommendations_staff_release_to_portal}</span>
              <FieldAudienceBadge audience={form.portal_visible ? "patient" : "internal"} lang={lang} />
            </label>
            <div className="flex flex-wrap gap-2">
              <Button type="submit" className="rounded-lg" disabled={saving || patientLoading}>
                {saving ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {form.id
                  ? t.patient_recommendations_staff_save_recommendation
                  : t.patient_recommendations_staff_create_recommendation}
              </Button>
              {form.id ? (
                <Button type="button" variant="outline" className="rounded-lg" onClick={resetForm}>
                  {t.patient_recommendations_staff_cancel_edit}
                </Button>
              ) : null}
            </div>
          </Section>
        </form>
      ) : null}

      <Section icon={ListChecks} title={t.patient_recommendations_staff_patient_recommendations} accessory={<CountBadge>{recommendations.length}</CountBadge>}>
        {!selectedPatientId ? (
          <EmptyCell>{t.patient_recommendations_staff_select_patient_empty}</EmptyCell>
        ) : patientLoading ? (
          <TabLoader />
        ) : recommendations.length === 0 ? (
          <EmptyCell>{t.patient_recommendations_staff_no_recommendations}</EmptyCell>
        ) : (
          <div className="grid gap-3 xl:grid-cols-2">
            {recommendations.map((item) => {
              const recommendationId = item.id || item.recommendation_id;
              return (
                <ListItem key={recommendationId}>
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-0">
                      <div className="flex flex-wrap gap-2">
                        <StatusBadge status={item.status} className={recommendationStatusTone(item.status)}>
                          {portalStatusLabel(item.status)}
                        </StatusBadge>
                        <CountBadge>{recommendationPriorityLabel(item.priority || "normal")}</CountBadge>
                        {item.portal_visible ? (
                          <StatusBadge tone="success">{t.patient_recommendations_staff_portal_badge}</StatusBadge>
                        ) : (
                          <StatusBadge tone="neutral">{t.patient_recommendations_staff_staff_only_badge}</StatusBadge>
                        )}
                      </div>
                      <p className="mt-2 text-sm font-semibold text-foreground">{item.title}</p>
                      <p className="mt-1 text-xs text-muted-foreground">
                        {[
                          portalRecommendationDoctor(item),
                          item.source_order_number,
                          item.source_appointment_title,
                          item.source_document_name,
                        ]
                          .filter(Boolean)
                          .join(" / ") || t.patient_recommendations_staff_no_linked_source}
                      </p>
                      {item.patient_decision ? (
                        <p className="mt-2 text-xs text-sky-700">
                          {t.patient_recommendations_staff_patient_decision}: {recommendationDecisionLabel(item.patient_decision)}
                          {item.appointment_request_status
                            ? ` / ${portalStatusLabel(item.appointment_request_status)}`
                            : ""}
                        </p>
                      ) : null}
                      {item.due_at ? (
                        <p className="mt-1 text-xs text-muted-foreground">
                          {t.patient_recommendations_staff_due} {formatPortalDate(item.due_at)}
                        </p>
                      ) : null}
                    </div>
                    <div className="flex shrink-0 flex-wrap gap-2">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-8 rounded-lg"
                        onClick={() => handleEditRecommendation(item)}
                      >
                        {t.patient_recommendations_staff_edit_action}
                      </Button>
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-8 rounded-lg"
                        disabled={busyId === `${recommendationId}:visibility`}
                        onClick={() => void handleTogglePortalVisibility(item)}
                      >
                        {busyId === `${recommendationId}:visibility` ? (
                          <LoaderCircle className="size-3.5 animate-spin" />
                        ) : null}
                        {item.portal_visible
                          ? t.patient_recommendations_staff_hide_action
                          : t.patient_recommendations_staff_release_action}
                      </Button>
                    </div>
                  </div>
                </ListItem>
              );
            })}
          </div>
        )}
      </Section>
    </TabShell>
  );
}

function StaffRecommendationsWorkspace(...args: Parameters<typeof useStaffRecommendationsWorkspaceContent>) {
  return useStaffRecommendationsWorkspaceContent(...args);
}

function formatPatientOption(patient: StaffPatientOption) {
  const name = [patient.first_name, patient.last_name].filter(Boolean).join(" ");
  return [patient.patient_id, name].filter(Boolean).join(" / ") || patient.id;
}

function formatDoctorOption(doctor: StaffDoctorOption, lang: SpecializationLabelLang) {
  return [doctorNameWithTitle(doctor.title, doctor.name), doctor.provider_name, doctorSpecialtyLabel(doctor, lang)]
    .filter(Boolean)
    .join(" / ");
}

function formatAppointmentOption(appointment: StaffAppointmentOption) {
  return [
    appointment.title,
    formatStaffDate(appointment.date),
    appointment.time_start,
    appointment.doctor_name,
    appointment.provider_name,
  ]
    .filter(Boolean)
    .join(" / ");
}

function formatDocumentOption(document: StaffDocumentOption) {
  return [
    document.auto_name || document.filename || document.id,
    document.category ? documentCategoryLabel(document.category) : "",
    formatStaffDate(document.created_at),
  ]
    .filter(Boolean)
    .join(" / ");
}

function formatDateInput(value?: string | null) {
  // A due date saved from the date input is stored at 12:00 UTC; any other
  // timestamp is shown on its Berlin calendar day.
  return appDateKeyOf(value);
}

function formatStaffDate(value?: string | null) {
  if (!value) return "";
  return formatAppDate(value) || value;
}

function ActionButton({
  busy,
  className,
  disabled,
  icon,
  label,
  onClick,
  variant = "outline",
}: {
  busy: boolean;
  className?: string;
  disabled: boolean;
  icon: ReactNode;
  label: string;
  onClick: () => void;
  variant?: "default" | "outline" | "ghost";
}) {
  return (
    <Button
      type="button"
      variant={variant}
      className={cn(
        tokens.control.primaryButton,
        "h-auto min-h-11 w-full max-w-full justify-center whitespace-normal py-2 text-center sm:min-h-8 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left",
        className,
      )}
      disabled={disabled}
      onClick={onClick}
    >
      {busy ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : icon}
      {label}
    </Button>
  );
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  formatDocumentOption,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
