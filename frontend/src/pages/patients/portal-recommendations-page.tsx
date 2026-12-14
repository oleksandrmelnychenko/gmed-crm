import {
  ScreenTranslateButton,
  ScreenTranslationDisclaimer,
  useScreenTranslation,
} from "@/components/screen-translation";
import { PortalInfoRow, PortalListItem, PortalDateChip } from "./ui/portal-page-layout";
import { Suspense, lazy, startTransition, useEffect, useMemo, useReducer, type ReactNode } from "react";
import { CalendarPlus, CheckCircle2, LoaderCircle, MessageCircle, RefreshCw, XCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Banner,
  CountBadge,
  PageHeader,
  StatusBadge,
  TabLoader,
  TabShell,
  SuccessBanner,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { isPortalSubscriptionPaused } from "@/lib/portal-subscription";
import { portalText, usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { appointmentRequestStands } from "@/pages/patients/model/portal-shared";
import {
  decidePortalRecommendation,
  fetchPortalRecommendations,
  requestRecommendationAppointment,
} from "@/pages/patients/data/portal-api";
import {
  recommendationStatusTone,
  usePortalLabels,
  portalRecommendationDoctor,
} from "@/pages/patients/model/portal-shared";
import type { PortalRecommendationItem } from "@/pages/patients/model/portal-shared";
import { cn } from "@/lib/utils";

const LazyStaffRecommendationsWorkspace = lazy(() =>
  import("./ui/sections/portal-staff-recommendations-workspace").then((module) => ({
    default: module.StaffRecommendationsWorkspace,
  })),
);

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

    const successNotice =
      decision === "schedule"
        ? copy.appointmentRequestCreated
        : copy.decisionSaved;

    try {
      if (decision === "schedule") {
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
    return (
      <Suspense fallback={<div className="min-h-[320px]"><TabLoader /></div>}>
        <LazyStaffRecommendationsWorkspace />
      </Suspense>
    );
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
                  // it is asked for once more (global QA 2026-11-10).
                  <div
                    role="region"
                    aria-live="polite"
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

function ActionButton(props: {
  busy: boolean;
  className?: string;
  disabled: boolean;
  icon: ReactNode;
  label: string;
  onClick: () => void;
  variant?: "default" | "outline" | "ghost";
}) {
  const { busy, className, disabled, icon, label, onClick } = props;
  const variant = props.variant ?? "outline";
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
