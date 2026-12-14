import { formatPortalTimeWindow } from "@/lib/portal-datetime";
import { PortalInfoRow as InfoRow, PortalListItem as ListItem, PortalDateChip, PortalSection as Section, PortalSummary } from "./ui/portal-page-layout";
import {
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
import { Building2, ConciergeBell, LoaderCircle, LockKeyhole, Plus, RefreshCw } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import {
  Banner,
  CountBadge,
  EmptyCell,
  PageHeader,
  StatusBadge,
  SuccessBanner,
  TabLoader,
  tokens,
  type StatusTone,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { canRequestPortalService, isPortalSubscriptionPaused } from "@/lib/portal-subscription";
import { PortalSubscriptionLock } from "@/components/portal-subscription-lock";
import { uiText, useLang, type Lang } from "@/lib/i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  cancelPortalService,
  fetchPortalServices,
  runWithFinally,
} from "@/pages/patients/data/portal-api";
import {
  isOpenOwnServiceRequest,
  portalServiceStatus,
  usePortalLabels,
} from "@/pages/patients/model/portal-shared";
import type { PortalConciergeServiceItem } from "@/pages/patients/model/portal-shared";
import { fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { cn } from "@/lib/utils";
import { formatMoneyLabel } from "@/lib/money";
import { portalServiceContext } from "./model/portal-service-context";
import { portalServiceNotes } from "./model/portal-service-notes";
import { serviceDetailsRows } from "@/pages/concierge/service-details";

const LazyPortalServiceRequestDialog = lazy(() =>
  import("./ui/sections/portal-service-request-dialog").then((module) => ({
    default: module.PortalServiceRequestDialog,
  })),
);

type PatientServicesState = {
  services: PortalConciergeServiceItem[];
  taxonomyLeaves: ProviderTaxonomyNode[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  notice: string;
  cancelBusyId: string;
  version: number;
};

type PatientServicesPatch =
  | Partial<PatientServicesState>
  | ((current: PatientServicesState) => Partial<PatientServicesState>);

function patientServicesReducer(
  state: PatientServicesState,
  patch: PatientServicesPatch,
): PatientServicesState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function createPatientServicesState(): PatientServicesState {
  return {
    services: [],
    taxonomyLeaves: [],
    loading: true,
    refreshing: false,
    error: "",
    notice: "",
    cancelBusyId: "",
    version: 0,
  };
}

function serviceStatusBadgeTone(status: string): StatusTone {
  if (status === "completed") return "success";
  if (status === "booked" || status === "confirmed" || status === "in_service") {
    return "info";
  }
  if (status === "cancelled") return "error";
  return "warning";
}

function portalServiceTaxonomyLabel(item: PortalConciergeServiceItem, lang: Lang) {
  if (lang === "ru") {
    return item.taxonomy_node_name_ru || item.taxonomy_node_name_de || item.taxonomy_node_code || "";
  }
  return item.taxonomy_node_name_de || item.taxonomy_node_name_ru || item.taxonomy_node_code || "";
}

const PORTAL_SERVICE_REALTIME_EVENTS = [
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
] as const;

function CancelServiceButton({
  busy,
  onConfirm,
}: {
  busy: boolean;
  onConfirm: () => Promise<void>;
}) {
  const { lang, t } = useLang();
  const [confirming, setConfirming] = useState(false);

  useEffect(() => {
    if (!confirming) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) setConfirming(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, confirming]);

  async function confirmCancel() {
    await runWithFinally(onConfirm, () => {
      setConfirming(false);
    });
  }

  return (
    <div className="flex flex-wrap justify-end gap-2">
      {confirming ? (
        <Button
          type="button"
          size="sm"
          variant="outline"
          className={cn(tokens.control.accessoryButton, "min-h-11 flex-1 sm:h-8 sm:min-h-0 sm:flex-none")}
          disabled={busy}
          onClick={() => setConfirming(false)}
        >
          {t.common_cancel}
        </Button>
      ) : null}
      <Button
        type="button"
        size="sm"
        variant={confirming ? "destructive" : "outline"}
        className={cn(tokens.control.accessoryButton, "min-h-11 flex-1 sm:h-8 sm:min-h-0 sm:flex-none")}
        disabled={busy}
        onClick={() => (confirming ? void confirmCancel() : setConfirming(true))}
      >
        {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
        {confirming
          ? lang === "de"
            ? "Wirklich stornieren?"
            : "Точно отменить?"
          : t.services_cancel_request}
      </Button>
    </div>
  );
}

export function PatientServicesPage() {
  const [requestOpen, setRequestOpen] = useState(false);
  const {
    conciergeServiceKindLabel,
    conciergeServiceSourceLabel,
    portalStatusLabel,
  } = usePortalLabels();
  const { lang, t } = useLang();
  const { user } = useAuth();
  const portalPatientId = usePortalPatientId(user?.id);
  const subscriptionPaused = isPortalSubscriptionPaused(user ?? null, portalPatientId);
  const tariffMissing = !subscriptionPaused && !canRequestPortalService(user ?? null, portalPatientId);
  const newRequestsClosed = subscriptionPaused || tariffMissing;
  const [tariffLockOpen, setTariffLockOpen] = useState(false);
  const [pageState, dispatchPageState] = useReducer(
    patientServicesReducer,
    undefined,
    createPatientServicesState,
  );
  const {
    services,
    taxonomyLeaves,
    loading,
    refreshing,
    error,
    notice,
    cancelBusyId,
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

  useRealtimeSubscription(PORTAL_SERVICE_REALTIME_EVENTS, () => {
    clearApiCache("/me/concierge-services");
    setVersion((value) => value + 1);
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchPageState((current) => ({ refreshing: !current.loading }));

      const taxonomyPromise = newRequestsClosed
        ? Promise.resolve(null)
        : fetchProviderTaxonomy("non_medical");

      try {
        const [rows, taxonomy] = await Promise.all([
          fetchPortalServices(),
          taxonomyPromise,
        ]);
        if (cancelled) return;
        let nextTaxonomyLeaves: ProviderTaxonomyNode[] = [];
        if (taxonomy) {
          nextTaxonomyLeaves = taxonomy.nodes.filter((node) => node.is_active);
        }
        startTransition(() => {
          dispatchPageState({
            services: rows,
            taxonomyLeaves: nextTaxonomyLeaves,
            error: "",
            loading: false,
            refreshing: false,
          });
        });
      } catch (err) {
        if (cancelled) return;
        dispatchPageState({
          error: err instanceof Error ? err.message : t.services_failed_load,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [version, newRequestsClosed, t.services_failed_load]);

  const openItems = useMemo(
    () => services.filter(isOpenOwnServiceRequest),
    [services],
  );
  const bookedItems = useMemo(
    () => services.filter((item) => ["booked", "confirmed", "in_service"].includes(item.status)),
    [services],
  );
  const completedItems = useMemo(
    () => services.filter((item) => item.status === "completed"),
    [services],
  );

  async function handleCancel(serviceId: string) {
    dispatchPageState({
      cancelBusyId: serviceId,
      error: "",
      notice: "",
    });

    try {
      await cancelPortalService(serviceId);
      clearApiCache("/me/concierge-services");
      dispatchPageState((current) => ({
        notice: t.services_notice_cancelled,
        version: current.version + 1,
        cancelBusyId: "",
      }));
    } catch (err) {
      dispatchPageState({
        error: err instanceof Error ? err.message : t.services_error_cancel,
        cancelBusyId: "",
      });
    }
  }

  if (loading) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  return (
    <div className="w-full min-w-0 max-w-none space-y-3">
      <PageHeader
        pageAction={subscriptionPaused ? undefined : tariffMissing ? (
          <Button variant="outline" className="h-auto min-h-11 whitespace-normal text-center sm:min-h-9 pointer-coarse:min-h-11" data-testid="portal-services-request-locked" onClick={() => setTariffLockOpen(true)}>
            <LockKeyhole className="size-4 shrink-0" aria-hidden="true" />{t.services_request_title}
          </Button>
        ) : <Button className="h-auto min-h-11 whitespace-normal text-center sm:min-h-9 pointer-coarse:min-h-11" onClick={() => setRequestOpen(true)}><Plus className="size-4 shrink-0" />{t.services_request_title}</Button>}
        title={t.services_title}
        actions={<>
          <StaffLink to="/subscriptions" data-testid="portal-services-subscriptions-link" className="inline-flex min-h-11 items-center justify-center rounded-lg border border-border bg-card px-3 text-sm font-medium text-foreground hover:border-ring hover:bg-muted sm:h-9 sm:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11">
            {t.nav_my_subscriptions}
          </StaffLink>
          <Button
            variant="outline"
            className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9 pointer-coarse:min-h-11")}
            onClick={() => {
              clearApiCache("/me/concierge-services");
              setVersion((value) => value + 1);
            }}
          >
            {refreshing ? <LoaderCircle className="size-4 animate-spin" /> : <RefreshCw className="size-4" />}
            {t.common_refresh}
          </Button>
        </>}
      />

      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      {error ? <Banner tone="error">{error}</Banner> : null}

      {subscriptionPaused ? (
        <Banner tone="warning" withIcon>
          <span data-testid="portal-services-paused">{uiText("portal_paused_services_note", lang)}</span>
        </Banner>
      ) : null}
      {tariffMissing ? (
        <Banner tone="warning" withIcon>
          <span data-testid="portal-services-tariff-note">{uiText("portal_services_tariff_note", lang)}</span>
        </Banner>
      ) : null}
      {tariffLockOpen ? (
        <PortalSubscriptionLock label={t.services_request_title} onClose={() => setTariffLockOpen(false)} />
      ) : null}

      <PortalSummary items={[
        { label: t.services_open_requests, value: openItems.length, visible: openItems.length > 0 },
        { label: t.services_booked_or_in_service, value: bookedItems.length, visible: bookedItems.length > 0 },
        { label: t.services_completed, value: completedItems.length, visible: completedItems.length > 0 },
      ]} />

      <section className="space-y-3">
        <section className="space-y-3">
          <Section
            icon={ConciergeBell} title={t.services_history_title}
            accessory={services.length > 0 ? <CountBadge>{services.length}</CountBadge> : undefined}
          >

            {services.length === 0 ? (
              <EmptyCell>
                <p className="text-base font-semibold text-foreground">{t.services_empty_title}</p>
                <p className="mt-2 text-sm text-muted-foreground">{t.services_empty_description}</p>
              </EmptyCell>
            ) : (
              services.map((item) => {
                const contextParts = [item.vendor_name || item.provider_name, item.assigned_concierge_name, item.appointment_title]
                  .filter((value): value is string => Boolean(value?.trim()));
                const context = portalServiceContext(item, { vendorShownSeparately: true });
                const { starts_at: start, ends_at: end } = item;
                const period = formatPortalTimeWindow(start, end);
                return (
                  <ListItem key={item.id} className="portal-service-card space-y-3">
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap gap-2">
                          <StatusBadge status={portalServiceStatus(item)} tone={serviceStatusBadgeTone(item.status)}>
                            {portalStatusLabel(portalServiceStatus(item))}
                          </StatusBadge>
                          <CountBadge>
                            {conciergeServiceKindLabel(item.service_kind)}
                          </CountBadge>
                          {portalServiceTaxonomyLabel(item, lang) ? (
                            <CountBadge>
                              {portalServiceTaxonomyLabel(item, lang)}
                            </CountBadge>
                          ) : null}
                          {item.request_source && item.request_source !== "patient_portal" && <CountBadge>{conciergeServiceSourceLabel(item.request_source)}</CountBadge>}
                        </div>
                        <h2 className="mt-2 text-base font-semibold text-foreground">{item.title}</h2>
                        {context || contextParts.length === 0 ? <p className="mt-1 text-sm text-muted-foreground">
                          {context || t.services_care_team_pending}
                        </p> : null}
                      </div>
                      <Building2 className="mt-0.5 size-5 shrink-0 text-muted-foreground" />
                    </div>

                    {period && <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                      <span>{start && end ? t.portal_appointments_time_window : start ? t.services_preferred_start : t.services_preferred_end}</span>
                      <PortalDateChip>{period}</PortalDateChip>
                    </div>}
                    <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
                      {item.vendor_name && <InfoRow label={t.services_vendor} value={item.vendor_name} />}
                      {item.booking_reference && <InfoRow label={t.services_booking_reference} value={item.booking_reference} />}
                      {serviceDetailsRows(item.details_kind, item.details, lang).map((row) => (
                        <InfoRow key={row.key} label={row.label} value={row.value} />
                      ))}
                      {item.patient_budget != null && item.patient_budget !== "" ? (
                        <InfoRow label={t.services_your_budget} value={<span className="money">{formatMoneyLabel(item.patient_budget, item.currency)}</span>} />
                      ) : null}
                      <InfoRow label={t.services_created_at} value={<PortalDateChip timestamp={item.created_at} />} />
                    </div>

                    {portalServiceNotes(item).map((note) => (
                      <div key={note.kind} className={cn("rounded-lg px-3 py-2 text-sm leading-6 text-foreground", tokens.surface.mutedCard)}>
                        <p className="text-xs font-medium text-muted-foreground">
                          {note.kind === "own" ? t.services_own_note : t.services_care_team_note}
                        </p>
                        <p className="whitespace-pre-wrap">{note.text}</p>
                      </div>
                    ))}

                    {item.can_cancel ? (
                      <CancelServiceButton
                        busy={cancelBusyId === item.id}
                        onConfirm={() => handleCancel(item.id)}
                      />
                    ) : null}
                  </ListItem>
                );
              })
            )}
          </Section>
        </section>

        {requestOpen && !newRequestsClosed ? (
          <Suspense fallback={null}>
            <LazyPortalServiceRequestDialog
              open
              taxonomyLeaves={taxonomyLeaves}
              t={t as unknown as Record<string, string>}
              lang={lang}
              onOpenChange={setRequestOpen}
              onSubmitted={() => {
                setRequestOpen(false);
                dispatchPageState((current) => ({
                  notice: t.services_notice_created,
                  version: current.version + 1,
                }));
              }}
            />
          </Suspense>
        ) : null}
      </section>
    </div>
  );
}
