import { Database, Files, ShieldCheck, type LucideIcon } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { AiMark } from "@/components/ui/ai-mark";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";

import {
  aiEventTimestamp,
  aiQueueAge,
  aiReasonLabel,
  aiStatusLabel,
  type AiHealthCopy,
  type HealthData,
  type HealthDetailPanel,
} from "../../model/health-model";

export type AdminHealthDetailMeta = {
  icon: LucideIcon;
  title: string;
  description: string;
};

export interface AdminHealthDetailSheetProps {
  data: HealthData | null;
  detailMeta: AdminHealthDetailMeta | null;
  detailPanel: HealthDetailPanel | null;
  t: Record<string, string>;
  aiCopy: AiHealthCopy;
  lang: "ru" | "de";
  onDetailPanelChange: (value: HealthDetailPanel | null) => void;
}

export function AdminHealthDetailSheet({
  data,
  detailMeta,
  detailPanel,
  t,
  aiCopy,
  lang,
  onDetailPanelChange,
}: AdminHealthDetailSheetProps) {
  return (
    <Dialog
      open={Boolean(detailPanel && data)}
      onOpenChange={(open) => !open && onDetailPanelChange(null)}
    >
      {data && detailPanel && detailMeta ? (
        <AdminDialogScaffold
          icon={detailMeta.icon}
          title={detailMeta.title}
          description={detailMeta.description}
          maxWidthClassName="sm:w-[calc(100vw-2rem)] sm:max-w-[800px]"
          footer={
            <div className="flex justify-end px-3 py-2.5">
              <Button
                variant="outline"
                className="h-8 text-xs"
                onClick={() => onDetailPanelChange(null)}
              >
                {t.common_close}
              </Button>
            </div>
          }
        >
          {detailPanel === "database" ? (
            <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3">
              <AdminSectionTitle icon={Database}>{t.health_section_database}</AdminSectionTitle>
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="font-mono text-[10.5px] text-muted-foreground">
                    {t.health_db_size}
                  </div>
                  <div className="mt-1 text-base font-semibold">{data.database.size}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="font-mono text-[10.5px] text-muted-foreground">
                    {t.health_connections}
                  </div>
                  <div className="mt-1 text-base font-semibold">
                    {data.database.active_connections}
                  </div>
                </div>
              </div>
              <div className="space-y-2">
                {data.database.tables.map((table) => (
                  <div
                    key={table.table}
                    className="flex items-center justify-between rounded-lg border border-border/50 bg-background px-3 py-2"
                  >
                    <span className="text-sm font-medium text-foreground">{table.table}</span>
                    <span className="font-mono text-xs text-muted-foreground">{table.size}</span>
                  </div>
                ))}
              </div>
            </section>
          ) : null}

          {detailPanel === "access" ? (
            <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3">
              <AdminSectionTitle icon={ShieldCheck}>{t.health_section_access}</AdminSectionTitle>
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="font-mono text-[10.5px] text-muted-foreground">
                    {t.health_users_total}
                  </div>
                  <div className="mt-1 text-base font-semibold">{data.users.total}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="font-mono text-[10.5px] text-muted-foreground">
                    {t.health_users_active}
                  </div>
                  <div className="mt-1 text-base font-semibold">{data.users.active}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="font-mono text-[10.5px] text-muted-foreground">
                    {t.health_users_locked}
                  </div>
                  <div className="mt-1 text-base font-semibold">{data.users.locked}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="font-mono text-[10.5px] text-muted-foreground">
                    {t.health_sessions_active}
                  </div>
                  <div className="mt-1 text-base font-semibold">{data.sessions.active}</div>
                </div>
              </div>
              <div className="flex flex-wrap gap-2">
                <StatusChip tone={data.sessions.pending_mfa > 0 ? "warning" : "neutral"}>
                  {t.health_mfa_pending}: {data.sessions.pending_mfa}
                </StatusChip>
                <StatusChip tone={data.users.locked > 0 ? "error" : "neutral"}>
                  {t.health_users_locked}: {data.users.locked}
                </StatusChip>
              </div>
            </section>
          ) : null}

          {detailPanel === "data" ? (
            <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3">
              <AdminSectionTitle icon={Files}>{t.health_section_data}</AdminSectionTitle>
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{t.patients_title}</div>
                  <div className="mt-1 text-base font-semibold">{data.data.patients}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{t.nav_crm}</div>
                  <div className="mt-1 text-base font-semibold">{data.data.leads}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{t.orders_title}</div>
                  <div className="mt-1 text-base font-semibold">{data.data.orders}</div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{t.activity_title}</div>
                  <div className="mt-1 text-base font-semibold">{data.data.audit_entries}</div>
                </div>
              </div>
            </section>
          ) : null}

          {detailPanel === "ai" ? (
            <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3">
              <div className="flex items-center gap-2">
                <AdminSectionTitle icon={AiMark}>{aiCopy.section}</AdminSectionTitle>
              </div>
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.provider}</div>
                  <div className="mt-1 text-base font-semibold">
                    {aiStatusLabel(data.medication_ai.provider.status, aiCopy)}
                  </div>
                  <div className="mt-1 text-xs text-muted-foreground">
                    {aiCopy.reason}: {aiReasonLabel(data.medication_ai.provider.reason_code, aiCopy)}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.operational}</div>
                  <div className="mt-1 text-base font-semibold">
                    {aiStatusLabel(data.medication_ai.operational_status, aiCopy)}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.model}</div>
                  <div className="mt-1 truncate font-mono text-sm font-semibold">
                    {data.medication_ai.provider.model ?? aiCopy.noModel}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.externalCalls}</div>
                  <div className="mt-1 text-base font-semibold">
                    {data.medication_ai.provider.external_calls_enabled
                      ? aiCopy.enabled
                      : aiCopy.disabled}
                  </div>
                </div>
              </div>
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.requested}</div>
                  <div className="mt-1 font-mono text-lg font-semibold">
                    {data.medication_ai.queue.requested}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.processing}</div>
                  <div className="mt-1 font-mono text-lg font-semibold">
                    {data.medication_ai.queue.processing}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.stale}</div>
                  <div className="mt-1 font-mono text-lg font-semibold">
                    {data.medication_ai.queue.stale_processing}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.leaseRecovered24h}</div>
                  <div className="mt-1 font-mono text-lg font-semibold">
                    {data.medication_ai.queue.lease_recovered_last_24h}
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 bg-background px-3 py-2">
                  <div className="text-xs text-muted-foreground">{aiCopy.leaseExhausted24h}</div>
                  <div className="mt-1 font-mono text-lg font-semibold">
                    {data.medication_ai.queue.lease_exhausted_last_24h}
                  </div>
                </div>
              </div>
              <div className="space-y-2 rounded-lg border border-border/60 bg-background p-3 text-sm">
                <div className="flex items-center justify-between gap-4">
                  <span className="text-muted-foreground">{aiCopy.oldest}</span>
                  <span className="font-mono text-xs">
                    {aiQueueAge(data.medication_ai.queue.oldest_requested_seconds, lang)}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-4">
                  <span className="text-muted-foreground">{aiCopy.lastReady}</span>
                  <span className="text-right text-xs">
                    {aiEventTimestamp(data.medication_ai.queue.last_ready_at, lang, aiCopy)}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-4">
                  <span className="text-muted-foreground">{aiCopy.lastFailed}</span>
                  <span className="text-right text-xs">
                    {aiEventTimestamp(data.medication_ai.queue.last_failed_at, lang, aiCopy)}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-4">
                  <span className="text-muted-foreground">{aiCopy.lastLeaseRecovery}</span>
                  <span className="text-right text-xs">
                    {aiEventTimestamp(
                      data.medication_ai.queue.last_lease_recovery_at,
                      lang,
                      aiCopy,
                    )}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-4">
                  <span className="text-muted-foreground">{aiCopy.lastLeaseExhausted}</span>
                  <span className="text-right text-xs">
                    {aiEventTimestamp(
                      data.medication_ai.queue.last_lease_exhausted_at,
                      lang,
                      aiCopy,
                    )}
                  </span>
                </div>
              </div>
            </section>
          ) : null}
        </AdminDialogScaffold>
      ) : null}
    </Dialog>
  );
}
