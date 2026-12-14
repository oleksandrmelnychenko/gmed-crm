import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  type SetStateAction,
} from "react";
import { Activity, Cpu, Database, Files, RefreshCcw, ShieldCheck } from "lucide-react";

import { AdminGuideButton } from "@/components/admin-guide";
import { Banner, EmptyCell, PageHeader, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import { fetchAdminHealth } from "@/pages/admin/data/admin-api";
import { formatAdminDateTime } from "@/pages/admin-pages.helpers";

import {
  adminHealthReducer,
  aiHealthCopy,
  aiStatusLabel,
  buildOperationalAttention,
  clinicalImportHealthCopy,
  createAdminHealthFieldPatch,
  createInitialAdminHealthState,
  normalizeHealthData,
  type AdminHealthState,
  type HealthData,
  type HealthDetailPanel,
} from "./model/health-model";
import { HealthAiAndImportsSections } from "./ui/sections/health-ai-import-sections";
import {
  AdminHealthMetrics,
  HealthAccessAndDataSections,
  HealthDatabaseSection,
} from "./ui/sections/health-overview-sections";
import { HealthSection } from "./ui/shared/health-primitives";

const LazyAdminHealthDetailSheet = lazy(async () => {
  const mod = await import("./ui/sheets/health-detail-sheet");
  return { default: mod.AdminHealthDetailSheet };
});

export function AdminHealthPage() {
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const aiCopy = useMemo(() => aiHealthCopy(lang), [lang]);
  const importCopy = useMemo(() => clinicalImportHealthCopy(lang), [lang]);

  const [adminHealthState, dispatchAdminHealthState] = useReducer(
    adminHealthReducer,
    undefined,
    createInitialAdminHealthState,
  );
  const { data, loading, error, refreshedAt, detailPanel } = adminHealthState;

  const setAdminHealthField = <K extends keyof AdminHealthState>(
    field: K,
    nextValue: SetStateAction<AdminHealthState[K]>,
  ) => dispatchAdminHealthState(createAdminHealthFieldPatch(field, nextValue));

  const setData = (nextValue: SetStateAction<HealthData | null>) =>
    setAdminHealthField("data", nextValue);
  const setLoading = (nextValue: SetStateAction<boolean>) =>
    setAdminHealthField("loading", nextValue);
  const setError = (nextValue: SetStateAction<string>) => setAdminHealthField("error", nextValue);
  const setRefreshedAt = (nextValue: SetStateAction<Date | null>) =>
    setAdminHealthField("refreshedAt", nextValue);
  const setDetailPanel = (nextValue: SetStateAction<HealthDetailPanel | null>) =>
    setAdminHealthField("detailPanel", nextValue);

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const payload = await fetchAdminHealth<HealthData>();
      setData(normalizeHealthData(payload));
      setRefreshedAt(new Date());
    } catch {
      setError(t.common_error);
      setData(null);
    } finally {
      setLoading(false);
    }
  }, [t.common_error]);

  useEffect(() => {
    void load();
  }, [load]);

  const operationalAttention = useMemo(
    () =>
      buildOperationalAttention({
        data,
        aiCopy,
        importCopy,
        lang,
        lockedLabel: t.health_users_locked,
        mfaPendingLabel: t.health_mfa_pending,
      }),
    [aiCopy, data, importCopy, lang, t.health_mfa_pending, t.health_users_locked],
  );

  const datasetVolume = data ? data.data.patients + data.data.leads + data.data.orders : 0;

  const detailMeta = useMemo(() => {
    if (!data || !detailPanel) {
      return null;
    }

    if (detailPanel === "database") {
      return {
        icon: Database,
        title: t.health_section_database,
        description: `${t.health_db_size}: ${data.database.size}`,
      };
    }

    if (detailPanel === "access") {
      return {
        icon: ShieldCheck,
        title: t.health_section_access,
        description: `${t.health_sessions_active}: ${data.sessions.active}`,
      };
    }

    if (detailPanel === "ai") {
      return {
        icon: Cpu,
        title: aiCopy.section,
        description: `${aiCopy.operational}: ${aiStatusLabel(data.medication_ai.operational_status, aiCopy)}`,
      };
    }

    return {
      icon: Files,
      title: t.health_section_data,
      description: `${t.health_data}: ${datasetVolume}`,
    };
  }, [
    data,
    aiCopy,
    datasetVolume,
    detailPanel,
    t.health_data,
    t.health_db_size,
    t.health_section_access,
    t.health_section_data,
    t.health_section_database,
    t.health_sessions_active,
  ]);

  return (
    <div data-testid="health-workspace" className="min-w-0 space-y-3">
      <PageHeader
        title={t.health_title}
        description={
          refreshedAt
            ? `${t.health_subtitle} - ${t.common_last_updated}: ${formatAdminDateTime(refreshedAt, lang)}`
            : t.health_subtitle
        }
        actions={
          <>
            <AdminGuideButton title={t.health_title} description={t.health_subtitle} />
            <Button
              type="button"
              variant="outline"
              className="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs"
              disabled={loading}
              onClick={() => void load()}
            >
              <RefreshCcw className="size-3.5" />
              {t.common_refresh}
            </Button>
          </>
        }
      />

      {loading ? <TabLoader /> : null}
      {!loading && error ? <Banner tone="error">{error}</Banner> : null}

      {!loading && data ? (
        <>
          <AdminHealthMetrics
            data={data}
            datasetVolume={datasetVolume}
            t={tr}
            aiCopy={aiCopy}
          />

          {operationalAttention.length > 0 ? (
            <Banner tone="warning" withIcon>
              <div className="space-y-1">
                <div className="font-medium">{t.health_attention}</div>
                {operationalAttention.map((line) => (
                  <div key={line}>{line}</div>
                ))}
              </div>
            </Banner>
          ) : null}

          <HealthDatabaseSection
            data={data}
            refreshedAt={refreshedAt}
            lang={lang}
            t={tr}
            onOpenDetail={setDetailPanel}
          />

          <HealthAccessAndDataSections data={data} t={tr} onOpenDetail={setDetailPanel} />

          <HealthAiAndImportsSections
            data={data}
            aiCopy={aiCopy}
            importCopy={importCopy}
            lang={lang}
            detailsLabel={t.activity_details}
            onOpenDetail={setDetailPanel}
          />
        </>
      ) : null}

      {!loading && !error && !data ? (
        <HealthSection icon={Activity} title={t.health_title}>
          <EmptyCell>{t.health_subtitle}</EmptyCell>
        </HealthSection>
      ) : null}

      {detailPanel !== null && data !== null ? (
        <Suspense fallback={null}>
          <LazyAdminHealthDetailSheet
            data={data}
            detailMeta={detailMeta}
            detailPanel={detailPanel}
            t={tr}
            aiCopy={aiCopy}
            lang={lang}
            onDetailPanelChange={setDetailPanel}
          />
        </Suspense>
      ) : null}
    </div>
  );
}
