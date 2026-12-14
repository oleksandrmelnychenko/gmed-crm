import { useCallback, useMemo } from "react";
import { ChartNoAxesCombined, History, UsersRound } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { DataTablePager, useDataTablePagination } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell } from "@/components/ui-shell";
import { formatEnumLabelFromKeys, useLang } from "@/lib/i18n";
import { actionLabel, entityTypeLabel } from "@/pages/admin/activity/model/activity-model";
import { formatAdminDateTime } from "@/pages/admin-pages.helpers";

import {
  ROLE_LABEL_KEYS,
  securityActorName,
  securityEventRoute,
  securityReasonLabel,
  type AuditAnalyticsEvent,
  type AuditAnalyticsPayload,
  type AuditAnalyticsReader,
} from "../../model/security-model";
import { SecurityMetric, SecuritySection } from "../shared/security-primitives";

export function SecurityAuditAnalyticsSection({
  auditAnalytics,
}: {
  auditAnalytics: AuditAnalyticsPayload | null;
}) {
  const { t, lang } = useLang();

  const suspiciousEvents = useMemo(
    () => auditAnalytics?.recent_suspicious_events ?? [],
    [auditAnalytics],
  );
  const suspiciousEventsPagination = useDataTablePagination(
    suspiciousEvents,
    String(suspiciousEvents.length),
  );

  const roleLabel = useCallback(
    (value: string | null | undefined) => formatEnumLabelFromKeys(value, ROLE_LABEL_KEYS, t),
    [t],
  );
  const securityActionLabel = useCallback(
    (value: string | null | undefined) => actionLabel(value ?? "", t),
    [t],
  );
  const securityEntityLabel = useCallback(
    (value: string | null | undefined) => entityTypeLabel(value ?? null, t),
    [t],
  );

  const suspiciousEventColumns = useMemo<ColumnDef<AuditAnalyticsEvent>[]>(
    () => [
      {
        id: "created_at",
        label: t.activity_time,
        accessor: (event) => event.created_at,
        sortable: true,
        width: 170,
        render: (event) => (
          <span className="font-mono text-xs text-foreground">
            {formatAdminDateTime(event.created_at, lang)}
          </span>
        ),
      },
      {
        id: "user",
        label: t.activity_user,
        accessor: (event) => `${event.user_name ?? ""} ${event.user_role ?? ""}`,
        sortable: true,
        width: 220,
        render: (event) => (
          <div className="min-w-0">
            <div className="truncate text-xs text-foreground" title={securityActorName(event, t)}>
              {securityActorName(event, t)}
            </div>
            <div className="mt-0.5 truncate text-[11px] text-muted-foreground">
              {event.user_role ? roleLabel(event.user_role) : securityActionLabel(event.action)}
            </div>
          </div>
        ),
      },
      {
        id: "reason",
        label: t.security_col_reason,
        accessor: (event) => securityReasonLabel(event, t),
        sortable: true,
        width: 260,
        render: (event) => {
          const reason = securityReasonLabel(event, t);
          const action = securityActionLabel(event.action);
          return (
            <div className="min-w-0">
              <div className="truncate text-xs text-foreground" title={reason}>
                {reason}
              </div>
              <div className="text-xs text-muted-foreground">
                {action === reason
                  ? securityEntityLabel(event.entity_type)
                  : `${securityEntityLabel(event.entity_type)} · ${action}`}
              </div>
            </div>
          );
        },
      },
      {
        id: "route",
        label: t.security_col_route,
        accessor: (event) => securityEventRoute(event),
        sortable: true,
        width: 240,
        render: (event) => (
          <span
            className="truncate font-mono text-xs text-foreground"
            title={securityEventRoute(event)}
          >
            {securityEventRoute(event)}
          </span>
        ),
      },
      {
        id: "ip",
        label: t.common_ip,
        accessor: (event) => event.ip_hash ?? "",
        sortable: true,
        width: 140,
        render: (event) => (
          <span className="font-mono text-xs text-foreground">{event.ip_hash ?? "-"}</span>
        ),
      },
    ],
    [lang, t, roleLabel, securityActionLabel, securityEntityLabel],
  );

  const readerColumns = useMemo<ColumnDef<AuditAnalyticsReader>[]>(
    () => [
      {
        id: "user",
        label: t.activity_user,
        accessor: (reader) => securityActorName(reader, t),
        sortable: true,
        width: 220,
        render: (reader) => (
          <div className="min-w-0">
            <div className="text-xs text-foreground">{securityActorName(reader, t)}</div>
            <div className="mt-0.5 text-[11px] text-muted-foreground">
              {roleLabel(reader.user_role)}
            </div>
          </div>
        ),
      },
      {
        id: "event_count",
        label: t.security_col_events,
        accessor: (reader) => reader.event_count,
        sortable: true,
        width: 120,
        render: (reader) => <span className="tabular-nums">{reader.event_count}</span>,
      },
      {
        id: "distinct_entities",
        label: t.security_col_distinct_entities,
        accessor: (reader) => reader.distinct_entities,
        sortable: true,
        width: 160,
        render: (reader) => <span className="tabular-nums">{reader.distinct_entities}</span>,
      },
    ],
    [roleLabel, t],
  );

  return (
    <div className="min-w-0 space-y-3">
      <div className="px-1">
        <AdminSectionTitle icon={ChartNoAxesCombined}>{t.security_audit_analytics}</AdminSectionTitle>
      </div>
      <div className="grid min-w-0 grid-cols-1 gap-3 min-[360px]:grid-cols-2 xl:grid-cols-5">
        <SecurityMetric
          label={t.security_audit_failed_logins}
          value={auditAnalytics?.summary.failed_logins_24h ?? 0}
          tone={(auditAnalytics?.summary.failed_logins_24h ?? 0) > 0 ? "warning" : "neutral"}
        />
        <SecurityMetric
          label={t.security_audit_blocked_logins}
          value={auditAnalytics?.summary.blocked_logins_24h ?? 0}
          tone={(auditAnalytics?.summary.blocked_logins_24h ?? 0) > 0 ? "warning" : "neutral"}
        />
        <SecurityMetric
          label={t.security_audit_token_theft}
          value={auditAnalytics?.summary.token_theft_30d ?? 0}
          tone={(auditAnalytics?.summary.token_theft_30d ?? 0) > 0 ? "error" : "neutral"}
        />
        <SecurityMetric
          label={t.security_audit_executive_access}
          value={auditAnalytics?.summary.executive_sensitive_access_7d ?? 0}
        />
        <SecurityMetric
          label={t.security_audit_off_hours}
          value={auditAnalytics?.summary.off_hours_sensitive_access_7d ?? 0}
          tone={
            (auditAnalytics?.summary.off_hours_sensitive_access_7d ?? 0) > 0 ? "warning" : "neutral"
          }
        />
      </div>

      <SecuritySection
        icon={History}
        title={t.security_audit_recent}
        count={suspiciousEvents.length}
      >
        {suspiciousEvents.length ? (
          <DataTableSurface
            rows={suspiciousEventsPagination.pagedRows}
            columns={suspiciousEventColumns}
            defaultDensity="compact"
            defaultSort={[{ field: "created_at", dir: "desc" }]}
            dictionary={t as unknown as Record<string, string>}
            rowId={(event) => String(event.id)}
            toolbarAfter={
              <DataTablePager
                pageIndex={suspiciousEventsPagination.pageIndex}
                pageSize={suspiciousEventsPagination.pageSize}
                totalPages={suspiciousEventsPagination.totalPages}
                totalRows={suspiciousEventsPagination.totalRows}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={suspiciousEventsPagination.onPageChange}
              />
            }
          />
        ) : (
          <div className="px-1 py-3">
            <EmptyCell>{t.security_no_suspicious}</EmptyCell>
          </div>
        )}
      </SecuritySection>

      <SecuritySection
        icon={UsersRound}
        title={t.security_audit_top_readers}
        count={auditAnalytics?.top_sensitive_readers.length ?? 0}
      >
        {auditAnalytics?.top_sensitive_readers.length ? (
          <DataTableSurface
            rows={auditAnalytics.top_sensitive_readers}
            columns={readerColumns}
            defaultDensity="compact"
            defaultSort={[{ field: "event_count", dir: "desc" }]}
            dictionary={t as unknown as Record<string, string>}
            rowId={(reader) => reader.user_id ?? "anonymous-" + reader.user_role}
          />
        ) : (
          <div className="px-1 py-3">
            <EmptyCell>{t.security_no_outlier_readers}</EmptyCell>
          </div>
        )}
      </SecuritySection>
    </div>
  );
}
