import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  type SetStateAction,
} from "react";
import { LoaderCircle, RefreshCw } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Banner as ShellBanner, PageHeader, selectClass as shellSelectClassName } from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { getRevenueReportsText } from "@/lib/i18n/catalogs/revenue";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import { fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import { ProviderTaxonomyCascadeSelect } from "@/pages/providers/ui/provider-taxonomy-cascade-select";
import { fetchReportsExport, fetchReportsWorkspace } from "./data/reports-api";
import { roleCanOpenReports, triggerBlobDownload } from "./model/report-model";
import {
  REPORTS_PAGE_INITIAL_STATE,
  REPORTS_REALTIME_EVENTS,
  createReportsFieldAction,
  filterClinicScopedRows,
  reportTaxonomyLoadError,
  reportsPageReducer,
  type ForecastingPayload,
  type ReportDetailState,
  type ReportExportSection,
  type ReportsWorkspacePayload,
} from "./model/reports-page-helpers";
import { ReportsClinicServiceSections } from "./ui/sections/reports-clinic-service-sections";

const LazyReportsKpiSections = lazy(async () => {
  const mod = await import("./ui/sections/reports-kpi-sections");
  return { default: mod.ReportsKpiSections };
});

const LazyReportsForecastSection = lazy(async () => {
  const mod = await import("./ui/sections/reports-forecast-section");
  return { default: mod.ReportsForecastSection };
});

const LazyReportsProvidersSection = lazy(async () => {
  const mod = await import("./ui/sections/reports-providers-section");
  return { default: mod.ReportsProvidersSection };
});

const LazyReportsGeographyDoctorsSection = lazy(async () => {
  const mod = await import("./ui/sections/reports-geography-doctors-section");
  return { default: mod.ReportsGeographyDoctorsSection };
});

const LazyReportsDetailSheet = lazy(async () => {
  const mod = await import("./ui/sections/reports-detail-sheet");
  return { default: mod.ReportsDetailSheet };
});

function clearReportsStatsCache() {
  clearApiCache("/stats");
}

function useReportsPageContent() {
  const { user } = useAuth();
  const { lang, t } = useLang();
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const text = useMemo(() => getRevenueReportsText(lang), [lang]);

  const [
    {
      data,
      forecasting,
      loading,
      refreshing,
      error,
      version,
      selectedClinicId,
      selectedTaxonomyNodeId,
      taxonomyNodes,
      taxonomyLoading,
      taxonomyError,
      exportingSection,
      detail,
    },
    dispatchReportsState,
  ] = useReducer(reportsPageReducer, REPORTS_PAGE_INITIAL_STATE);

  const setSelectedClinicId = useCallback(
    (value: SetStateAction<string>) =>
      dispatchReportsState(createReportsFieldAction("selectedClinicId", value)),
    [],
  );
  const toggleClinicDrillDown = useCallback(
    (providerId: string) =>
      setSelectedClinicId((current) => (current === providerId ? "" : providerId)),
    [setSelectedClinicId],
  );
  const setDetail = useCallback(
    (value: SetStateAction<ReportDetailState>) =>
      dispatchReportsState(createReportsFieldAction("detail", value)),
    [],
  );
  const setSelectedTaxonomyNodeId = useCallback(
    (value: string) =>
      dispatchReportsState({ type: "set-taxonomy-filter", value }),
    [],
  );

  useDebouncedRealtimeSubscription(REPORTS_REALTIME_EVENTS, () => {
    if (!roleCanOpenReports(user)) return;
    clearReportsStatsCache();
    dispatchReportsState({ type: "bump-version" });
  }, 300);

  useEffect(() => {
    if (!roleCanOpenReports(user)) {
      dispatchReportsState({ type: "restricted" });
      return;
    }

    let cancelled = false;

    async function load() {
      dispatchReportsState({ type: "load-start" });

      try {
        const { payload, forecastPayload } =
          await fetchReportsWorkspace<ReportsWorkspacePayload, ForecastingPayload>(
            selectedTaxonomyNodeId,
          );
        if (!cancelled) {
          dispatchReportsState({
            type: "load-success",
            payload,
            forecastPayload,
          });
        }
      } catch (err) {
        if (!cancelled) {
          dispatchReportsState({
            type: "load-error",
            message: err instanceof Error ? err.message : text.loadError,
          });
        }
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [selectedTaxonomyNodeId, text.loadError, user?.role, version]);

  useEffect(() => {
    if (!roleCanOpenReports(user)) return;

    let cancelled = false;
    dispatchReportsState({ type: "taxonomy-load-start" });

    fetchProviderTaxonomy()
      .then((taxonomy) => {
        if (!cancelled) {
          dispatchReportsState({
            type: "taxonomy-load-success",
            nodes: taxonomy.nodes,
          });
        }
      })
      .catch((err) => {
        if (!cancelled) {
          dispatchReportsState({
            type: "taxonomy-load-error",
            message: err instanceof Error ? err.message : reportTaxonomyLoadError(lang),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [lang, user?.role]);

  const allowedSections = useMemo(
    () => new Set(data?.allowed_sections ?? []),
    [data?.allowed_sections],
  );
  const forecastSections = useMemo(
    () => new Set(forecasting?.allowed_sections ?? []),
    [forecasting?.allowed_sections],
  );
  const visibleDoctors = useMemo(
    () => filterClinicScopedRows(data?.doctors, selectedClinicId),
    [data?.doctors, selectedClinicId],
  );
  const selectedClinic = useMemo(
    () => data?.clinics.find((item) => item.provider_id === selectedClinicId) ?? null,
    [data?.clinics, selectedClinicId],
  );
  const visibleProviderCosts = useMemo(
    () => filterClinicScopedRows(data?.provider_costs, selectedClinicId),
    [data?.provider_costs, selectedClinicId],
  );

  const exportSection = useCallback(
    async (section: ReportExportSection) => {
      dispatchReportsState({
        type: "patch",
        value: { exportingSection: section, error: "" },
      });

      try {
        const { blob, filename } = await fetchReportsExport(
          section,
          selectedClinicId,
          text.exportError,
          selectedTaxonomyNodeId,
        );
        triggerBlobDownload(blob, filename);
      } catch (err) {
        dispatchReportsState({
          type: "patch",
          value: { error: err instanceof Error ? err.message : text.exportError },
        });
      } finally {
        dispatchReportsState({ type: "patch", value: { exportingSection: "" } });
      }
    },
    [selectedClinicId, selectedTaxonomyNodeId, text.exportError],
  );

  if (!roleCanOpenReports(user)) {
    return <ShellBanner tone="warning">{text.accessDescription}</ShellBanner>;
  }

  if (loading) {
    return (
      <div className="flex min-h-[60vh] items-center justify-center">
        <div className="flex items-center gap-3 px-3 py-2 text-sm text-muted-foreground">
          <LoaderCircle className="size-4 animate-spin" />
          {text.loadingWorkspace}
        </div>
      </div>
    );
  }

  const taxonomyFilterLabel = t.providers_category;
  const taxonomyAllLabel = t.providers_all;
  const showBillingKpis = allowedSections.has("billing_kpis") && Boolean(data?.billing_kpis);
  const showSalesKpis = allowedSections.has("sales_kpis") && Boolean(data?.sales_kpis);
  const showMedicalProviders = allowedSections.has("medical_providers");
  const showProviderCosts = allowedSections.has("provider_costs");
  const showNonMedicalProviders = allowedSections.has("non_medical_providers");
  const showAnyProvidersSection =
    showMedicalProviders || showProviderCosts || showNonMedicalProviders;

  return (
    <div className="space-y-4">
      <PageHeader
        title={text.workspaceTitle}
        actions={
          <>
            <ProviderTaxonomyCascadeSelect
              value={selectedTaxonomyNodeId}
              nodes={taxonomyNodes}
              mode="any"
              placeholder={taxonomyFilterLabel}
              allLabel={taxonomyAllLabel}
              aria-label={taxonomyFilterLabel}
              disabled={taxonomyLoading || taxonomyNodes.length === 0}
              containerClassName="w-full min-w-0 max-sm:col-span-full lg:w-auto lg:max-w-[calc(100vw-2rem)]"
              selectClassName={cn(
                shellSelectClassName,
                "h-11 w-full min-w-0 bg-card text-base lg:h-9 lg:w-auto lg:min-w-[200px] lg:text-[13px] pointer-coarse:h-11 pointer-coarse:text-base",
              )}
              onChange={setSelectedTaxonomyNodeId}
            />
            <Button
              variant="outline"
              className="h-11 rounded-lg max-sm:col-span-full lg:h-9 pointer-coarse:min-h-11"
              onClick={() => dispatchReportsState({ type: "bump-version" })}
            >
              {refreshing ? <LoaderCircle className="size-4 animate-spin" /> : <RefreshCw className="size-4" />}
              {text.refresh}
            </Button>
          </>
        }
      />

      {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
      {taxonomyError ? <ShellBanner tone="warning">{taxonomyError}</ShellBanner> : null}

      {data ? (
        <>
          {showBillingKpis || showSalesKpis ? (
            <Suspense fallback={null}>
              <LazyReportsKpiSections
                billingKpis={data.billing_kpis}
                salesKpis={data.sales_kpis}
                showBilling={showBillingKpis}
                showSales={showSalesKpis}
                lang={lang}
                locale={locale}
                text={text}
              />
            </Suspense>
          ) : null}

          {forecasting ? (
            <Suspense fallback={null}>
              <LazyReportsForecastSection
                forecasting={forecasting}
                forecastSections={forecastSections}
                locale={locale}
                t={t}
                text={text}
              />
            </Suspense>
          ) : null}

          <section className="space-y-3">
            <ReportsClinicServiceSections
              clinics={data.clinics}
              serviceTypes={data.service_types}
              showClinics={allowedSections.has("clinics")}
              showServiceTypes={allowedSections.has("service_types")}
              selectedClinicId={selectedClinicId}
              detail={detail}
              exportingSection={exportingSection}
              lang={lang}
              locale={locale}
              t={t}
              text={text}
              taxonomyFilterLabel={taxonomyFilterLabel}
              onToggleClinicDrillDown={toggleClinicDrillDown}
              onSelectDetail={setDetail}
              onExport={(section) => void exportSection(section)}
            />

            {showAnyProvidersSection ? (
              <Suspense fallback={null}>
                <LazyReportsProvidersSection
                  medicalProviders={data.medical_providers}
                  providerCosts={visibleProviderCosts}
                  nonMedicalProviders={data.non_medical_providers}
                  showMedicalProviders={showMedicalProviders}
                  showProviderCosts={showProviderCosts}
                  showNonMedicalProviders={showNonMedicalProviders}
                  selectedClinic={selectedClinic}
                  detail={detail}
                  exportingSection={exportingSection}
                  lang={lang}
                  locale={locale}
                  t={t}
                  text={text}
                  taxonomyFilterLabel={taxonomyFilterLabel}
                  onSelectDetail={setDetail}
                  onExport={(section) => void exportSection(section)}
                />
              </Suspense>
            ) : null}

            <Suspense fallback={null}>
              <LazyReportsGeographyDoctorsSection
                countries={data.countries}
                doctors={visibleDoctors}
                showCountries={allowedSections.has("countries")}
                showDoctors={allowedSections.has("doctors")}
                allowedSectionsList={data.allowed_sections}
                financialMetricsVisible={data.financial_metrics_visible}
                selectedClinic={selectedClinic}
                detail={detail}
                exportingSection={exportingSection}
                lang={lang}
                locale={locale}
                t={t}
                text={text}
                taxonomyFilterLabel={taxonomyFilterLabel}
                onSelectDetail={setDetail}
                onExport={(section) => void exportSection(section)}
              />
            </Suspense>
          </section>

          {detail ? (
            <Suspense fallback={null}>
              <LazyReportsDetailSheet
                detail={detail}
                selectedClinicId={selectedClinicId}
                lang={lang}
                locale={locale}
                t={t}
                text={text}
                onClose={() => setDetail(null)}
                onToggleClinicDrillDown={toggleClinicDrillDown}
              />
            </Suspense>
          ) : null}
        </>
      ) : null}
    </div>
  );
}

export function ReportsPage(...args: Parameters<typeof useReportsPageContent>) {
  return useReportsPageContent(...args);
}
