import { Globe, ShieldCheck, ShieldX, Waypoints, Wrench } from "lucide-react";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { useLang } from "@/lib/i18n";

import { SecurityMetric, SecuritySection } from "../shared/security-primitives";

export interface SecurityOverviewSectionProps {
  maintEnabled: boolean;
  maintMsg: string;
  ipCount: number;
  suspiciousCount: number;
  geoCount: number;
  onOpenMaintenanceSheet: () => void;
}

export function SecurityOverviewSection({
  maintEnabled,
  maintMsg,
  ipCount,
  suspiciousCount,
  geoCount,
  onOpenMaintenanceSheet,
}: SecurityOverviewSectionProps) {
  const { t } = useLang();

  return (
    <>
      <div
        className="grid min-w-0 grid-cols-1 gap-3 min-[360px]:grid-cols-2 xl:grid-cols-4"
        data-testid="security-metrics"
      >
        <SecurityMetric
          icon={ShieldCheck}
          tone={maintEnabled ? "warning" : "success"}
          label={t.security_maintenance}
          value={maintEnabled ? t.common_active : t.common_inactive}
        />
        <SecurityMetric
          icon={Waypoints}
          label={t.security_ip_whitelist}
          value={ipCount}
          description={t.common_registry}
        />
        <SecurityMetric
          icon={ShieldX}
          tone={suspiciousCount > 0 ? "warning" : "neutral"}
          label={t.security_audit_recent}
          value={suspiciousCount}
          description={t.security_audit_recent_scope}
        />
        <SecurityMetric
          icon={Globe}
          label={t.security_login_history}
          value={geoCount}
          description={t.security_login_history_scope}
        />
      </div>

      <SecuritySection
        icon={Wrench}
        title={t.security_maintenance}
        actions={
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg bg-card text-xs"
            onClick={onOpenMaintenanceSheet}
          >
            {t.common_edit}
          </Button>
        }
      >
        <div className="flex flex-wrap items-start gap-3">
          <StatusChip tone={maintEnabled ? "warning" : "success"}>
            <ShieldCheck aria-hidden />
            {maintEnabled ? t.common_active : t.common_inactive}
          </StatusChip>
          <div className="min-w-0 flex-1 space-y-1">
            <p className="font-mono text-[10.5px] text-muted-foreground">
              {t.security_maintenance_msg}
            </p>
            <p className="break-words text-xs leading-5 text-foreground">
              {maintMsg || t.security_maintenance_default_msg}
            </p>
          </div>
        </div>
      </SecuritySection>
    </>
  );
}
