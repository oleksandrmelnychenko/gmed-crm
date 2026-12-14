import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  type FormEvent,
  type SetStateAction,
} from "react";
import { Plus, RefreshCcw, ShieldAlert } from "lucide-react";

import { AdminGuideButton } from "@/components/admin-guide";
import { Banner, PageHeader, SuccessBanner, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import {
  createIpWhitelistEntry,
  deleteIpWhitelistEntry,
  fetchAdminSecurityWorkspace,
  saveAdminMaintenance,
} from "@/pages/admin/data/admin-api";
import { normalizeAdminSettingValue } from "@/pages/admin-pages.helpers";

import {
  ADMIN_SECURITY_REALTIME_EVENTS,
  adminSecurityReducer,
  createAdminSecurityFieldPatch,
  createInitialAdminSecurityState,
  customMaintenanceMessage,
  isValidIpWhitelistEntry,
  type AdminSecurityState,
  type AuditAnalyticsPayload,
  type FlashState,
  type GeoLogin,
  type IpEntry,
} from "./model/security-model";
import { SecurityAuditAnalyticsSection } from "./ui/sections/security-audit-analytics-section";
import { SecurityNetworkSections } from "./ui/sections/security-network-sections";
import { SecurityOverviewSection } from "./ui/sections/security-overview-section";

const LazyMaintenanceDialog = lazy(async () => {
  const mod = await import("./ui/sheets/maintenance-dialog");
  return { default: mod.MaintenanceDialog };
});

const LazyIpWhitelistDialog = lazy(async () => {
  const mod = await import("./ui/sheets/ip-whitelist-dialog");
  return { default: mod.IpWhitelistDialog };
});

function useAdminSecurityPageContent() {
  const { t } = useLang();
  const [securityState, dispatchSecurityState] = useReducer(
    adminSecurityReducer,
    undefined,
    createInitialAdminSecurityState,
  );
  const {
    ips,
    geo,
    auditAnalytics,
    loading,
    error,
    flash,
    deleteBusyId,
    maintEnabled,
    maintMsg,
    maintDraftMsg,
    maintOpen,
    maintBusy,
    maintError,
    ipOpen,
    ipBusy,
    ipError,
    newCidr,
    newDesc,
  } = securityState;

  const setSecurityField = <K extends keyof AdminSecurityState>(
    field: K,
    value: SetStateAction<AdminSecurityState[K]>,
  ) => dispatchSecurityState(createAdminSecurityFieldPatch(field, value));

  const setIps = (value: SetStateAction<IpEntry[]>) => setSecurityField("ips", value);
  const setGeo = (value: SetStateAction<GeoLogin[]>) => setSecurityField("geo", value);
  const setAuditAnalytics = (value: SetStateAction<AuditAnalyticsPayload | null>) =>
    setSecurityField("auditAnalytics", value);
  const setLoading = (value: SetStateAction<boolean>) => setSecurityField("loading", value);
  const setError = (value: SetStateAction<string>) => setSecurityField("error", value);
  const setFlash = (value: SetStateAction<FlashState>) => setSecurityField("flash", value);
  const setDeleteBusyId = (value: SetStateAction<string>) =>
    setSecurityField("deleteBusyId", value);
  const setMaintEnabled = (value: SetStateAction<boolean>) =>
    setSecurityField("maintEnabled", value);
  const setMaintMsg = (value: SetStateAction<string>) => setSecurityField("maintMsg", value);
  const setMaintDraftMsg = (value: SetStateAction<string>) =>
    setSecurityField("maintDraftMsg", value);
  const setMaintOpen = (value: SetStateAction<boolean>) => setSecurityField("maintOpen", value);
  const setMaintBusy = (value: SetStateAction<boolean>) => setSecurityField("maintBusy", value);
  const setMaintError = (value: SetStateAction<string>) => setSecurityField("maintError", value);
  const setIpOpen = (value: SetStateAction<boolean>) => setSecurityField("ipOpen", value);
  const setIpBusy = (value: SetStateAction<boolean>) => setSecurityField("ipBusy", value);
  const setIpError = (value: SetStateAction<string>) => setSecurityField("ipError", value);
  const setNewCidr = (value: SetStateAction<string>) => setSecurityField("newCidr", value);
  const setNewDesc = (value: SetStateAction<string>) => setSecurityField("newDesc", value);

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const { ipList, geoList, analyticsPayload, settings } =
        await fetchAdminSecurityWorkspace<IpEntry, GeoLogin, AuditAnalyticsPayload>();

      setIps(ipList);
      setGeo(geoList);
      setAuditAnalytics(analyticsPayload);

      const maintenanceMode = settings.find((row) => row.key === "maintenance_mode");
      const maintenanceMessage = settings.find((row) => row.key === "maintenance_message");
      setMaintEnabled(normalizeAdminSettingValue(maintenanceMode?.value) === "true");
      setMaintMsg(
        customMaintenanceMessage(normalizeAdminSettingValue(maintenanceMessage?.value)),
      );
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : t.common_error);
    } finally {
      setLoading(false);
    }
  }, [t.common_error]);

  useEffect(() => {
    void load();
  }, [load]);

  useRealtimeSubscription(ADMIN_SECURITY_REALTIME_EVENTS, () => {
    clearApiCache("/admin/ip-whitelist");
    clearApiCache("/admin/login-geo");
    clearApiCache("/admin/audit-analytics");
    clearApiCache("/admin/settings");
    clearApiCache("/admin/sessions");
    clearApiCache("/admin/mfa/pending");
    void load();
  });

  const suspiciousCount = useMemo(
    () => auditAnalytics?.recent_suspicious_events.length ?? 0,
    [auditAnalytics],
  );

  function openMaintenanceSheet() {
    setMaintDraftMsg(maintMsg);
    setMaintError("");
    setMaintOpen(true);
  }

  function closeMaintenanceSheet(open: boolean) {
    setMaintOpen(open);
    if (!open) {
      setMaintDraftMsg(maintMsg);
      setMaintError("");
      setMaintBusy(false);
    }
  }

  function closeIpSheet(open: boolean) {
    setIpOpen(open);
    if (!open) {
      setNewCidr("");
      setNewDesc("");
      setIpError("");
      setIpBusy(false);
    }
  }

  async function saveMaintenance(enabled: boolean) {
    if (enabled && !maintEnabled && !window.confirm(t.security_maintenance_hint)) {
      return;
    }

    setMaintBusy(true);
    setMaintError("");
    setFlash(null);

    try {
      await saveAdminMaintenance({
        enabled,
        message: maintDraftMsg.trim(),
      });
      closeMaintenanceSheet(false);
      setFlash({ tone: "success", text: t.settings_updated });
      await load();
    } catch (submitError) {
      setMaintError(submitError instanceof Error ? submitError.message : t.common_error);
    } finally {
      setMaintBusy(false);
    }
  }

  async function addIp(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!newCidr.trim()) return;
    if (!isValidIpWhitelistEntry(newCidr)) {
      setIpError(t.uiText.api_ip_whitelist_cidr_invalid);
      return;
    }

    setIpBusy(true);
    setIpError("");
    setFlash(null);
    try {
      await createIpWhitelistEntry({
        cidr: newCidr.trim(),
        description: newDesc.trim() || null,
      });
      closeIpSheet(false);
      setFlash({ tone: "success", text: t.settings_updated });
      await load();
    } catch (submitError) {
      setIpError(submitError instanceof Error ? submitError.message : t.common_error);
    } finally {
      setIpBusy(false);
    }
  }

  const deleteIp = useCallback(
    async (id: string) => {
      setDeleteBusyId(id);
      setFlash(null);
      try {
        await deleteIpWhitelistEntry(id);
        await load();
      } catch (deleteError) {
        setFlash({
          tone: "error",
          text: deleteError instanceof Error ? deleteError.message : t.common_error,
        });
      } finally {
        setDeleteBusyId("");
      }
    },
    [load, t.common_error],
  );

  return (
    <>
      <div className="min-w-0 space-y-3" data-testid="security-workspace">
        <PageHeader
          title={t.security_title}
          actions={
            <>
              <AdminGuideButton title={t.security_title} description={t.security_subtitle} />
              <Button
                type="button"
                variant="outline"
                className="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs"
                disabled={loading}
                onClick={() => void load()}
              >
                <RefreshCcw className={cn("size-3.5", loading && "animate-spin")} />
                {t.common_refresh}
              </Button>
              <Button
                type="button"
                variant="outline"
                className="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs"
                onClick={openMaintenanceSheet}
              >
                <ShieldAlert className="size-3.5" />
                {t.security_maintenance}
              </Button>
              <Button
                type="button"
                className="h-8 gap-1.5 rounded-lg px-3 text-xs"
                onClick={() => setIpOpen(true)}
              >
                <Plus className="size-3.5" />
                {t.security_ip_add}
              </Button>
            </>
          }
        />

        {loading ? <TabLoader /> : null}
        {!loading && error ? <Banner tone="error">{error}</Banner> : null}
        {flash ? (
          flash.tone === "error" ? (
            <Banner tone="error">{flash.text}</Banner>
          ) : (
            <SuccessBanner>{flash.text}</SuccessBanner>
          )
        ) : null}

        {!loading && !error ? (
          <>
            <SecurityOverviewSection
              maintEnabled={maintEnabled}
              maintMsg={maintMsg}
              ipCount={ips.length}
              suspiciousCount={suspiciousCount}
              geoCount={geo.length}
              onOpenMaintenanceSheet={openMaintenanceSheet}
            />

            <SecurityAuditAnalyticsSection auditAnalytics={auditAnalytics} />

            <SecurityNetworkSections
              ips={ips}
              geo={geo}
              deleteBusyId={deleteBusyId}
              onOpenIpSheet={() => setIpOpen(true)}
              onDeleteIp={(id) => void deleteIp(id)}
            />
          </>
        ) : null}
      </div>

      {maintOpen ? (
        <Suspense fallback={null}>
          <LazyMaintenanceDialog
            open={maintOpen}
            maintEnabled={maintEnabled}
            maintDraftMsg={maintDraftMsg}
            maintBusy={maintBusy}
            maintError={maintError}
            onOpenChange={closeMaintenanceSheet}
            onDraftMessageChange={setMaintDraftMsg}
            onSaveMaintenance={(enabled) => void saveMaintenance(enabled)}
          />
        </Suspense>
      ) : null}

      {ipOpen ? (
        <Suspense fallback={null}>
          <LazyIpWhitelistDialog
            open={ipOpen}
            newCidr={newCidr}
            newDesc={newDesc}
            ipBusy={ipBusy}
            ipError={ipError}
            onOpenChange={closeIpSheet}
            onCidrChange={setNewCidr}
            onDescChange={setNewDesc}
            onSubmit={addIp}
          />
        </Suspense>
      ) : null}
    </>
  );
}

export function AdminSecurityPage(...args: Parameters<typeof useAdminSecurityPageContent>) {
  return useAdminSecurityPageContent(...args);
}
