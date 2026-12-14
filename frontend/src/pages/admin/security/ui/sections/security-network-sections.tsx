import { useMemo } from "react";
import { LoaderCircle, LogIn, Network, Plus } from "lucide-react";

import { DataTablePager, useDataTablePagination } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { useLang } from "@/lib/i18n";
import { formatAdminDateTime, shortAdminUserAgent } from "@/pages/admin-pages.helpers";

import { securitySessionStatus, type GeoLogin, type IpEntry } from "../../model/security-model";
import { SecuritySection } from "../shared/security-primitives";

export interface SecurityNetworkSectionsProps {
  ips: IpEntry[];
  geo: GeoLogin[];
  deleteBusyId: string;
  onOpenIpSheet: () => void;
  onDeleteIp: (id: string) => void;
}

export function SecurityNetworkSections({
  ips,
  geo,
  deleteBusyId,
  onOpenIpSheet,
  onDeleteIp,
}: SecurityNetworkSectionsProps) {
  const { t, lang } = useLang();

  const ipRegistryPagination = useDataTablePagination(ips, String(ips.length));
  const loginHistoryPagination = useDataTablePagination(geo, String(geo.length));

  const ipColumns = useMemo<ColumnDef<IpEntry>[]>(
    () => [
      {
        id: "cidr",
        label: t.security_col_cidr,
        accessor: (ip) => ip.cidr,
        sortable: true,
        width: 220,
        render: (ip) => <span className="font-mono text-xs text-foreground">{ip.cidr}</span>,
      },
      {
        id: "description",
        label: t.security_ip_desc,
        accessor: (ip) => ip.description ?? "",
        sortable: true,
        width: 280,
        render: (ip) => (
          <span className="truncate text-xs text-foreground">{ip.description || "-"}</span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (ip) => ip.is_active,
        sortable: true,
        width: 140,
        render: (ip) => (
          <StatusChip tone={ip.is_active ? "success" : "neutral"}>
            {ip.is_active ? t.common_active : t.common_inactive}
          </StatusChip>
        ),
      },
      {
        id: "actions",
        label: t.users_actions,
        accessor: (ip) => ip.id,
        width: 160,
        render: (ip) => {
          const busy = deleteBusyId === ip.id;
          return (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-7 rounded-lg border-destructive/20 bg-card px-2.5 text-xs text-destructive hover:bg-destructive/10"
              disabled={busy}
              onClick={(event) => {
                event.stopPropagation();
                onDeleteIp(ip.id);
              }}
            >
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {t.common_delete}
            </Button>
          );
        },
      },
    ],
    [
      deleteBusyId,
      onDeleteIp,
      t.common_active,
      t.common_delete,
      t.common_inactive,
      t.security_col_cidr,
      t.security_ip_desc,
      t.users_actions,
      t.users_status,
    ],
  );

  const geoColumns = useMemo<ColumnDef<GeoLogin>[]>(
    () => [
      {
        id: "created_at",
        label: t.activity_time,
        accessor: (entry) => entry.created_at,
        sortable: true,
        width: 170,
        render: (entry) => (
          <span className="font-mono text-xs text-foreground">
            {formatAdminDateTime(entry.created_at, lang)}
          </span>
        ),
      },
      {
        id: "user",
        label: t.activity_user,
        accessor: (entry) => `${entry.user_name} ${entry.user_email}`,
        sortable: true,
        width: 240,
        render: (entry) => (
          <div className="min-w-0">
            <div className="truncate text-xs text-foreground" title={entry.user_name}>
              {entry.user_name}
            </div>
            <div
              className="mt-0.5 truncate text-[11px] text-muted-foreground"
              title={entry.user_email}
            >
              {entry.user_email}
            </div>
          </div>
        ),
      },
      {
        id: "ip",
        label: t.common_ip,
        accessor: (entry) => entry.ip_address ?? "",
        sortable: true,
        width: 140,
        render: (entry) => (
          <span className="font-mono text-xs text-foreground">{entry.ip_address ?? "-"}</span>
        ),
      },
      {
        id: "device",
        label: t.common_device,
        accessor: (entry) => shortAdminUserAgent(entry.user_agent),
        sortable: true,
        width: 260,
        render: (entry) => (
          <span className="truncate text-xs text-foreground" title={entry.user_agent ?? ""}>
            {shortAdminUserAgent(entry.user_agent)}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (entry) => entry.is_revoked,
        sortable: true,
        width: 140,
        render: (entry) => (
          <StatusChip tone={entry.is_revoked ? "error" : "success"}>
            {securitySessionStatus(entry.is_revoked, t)}
          </StatusChip>
        ),
      },
    ],
    [lang, t],
  );

  return (
    <>
      <SecuritySection
        icon={Network}
        title={t.security_ip_whitelist}
        count={ips.length}
        actions={
          <Button
            type="button"
            size="sm"
            className="h-8 gap-1.5 rounded-lg px-3 text-xs"
            onClick={onOpenIpSheet}
          >
            <Plus className="size-3.5" />
            {t.security_ip_add}
          </Button>
        }
      >
        {ips.length ? (
          <DataTableSurface
            rows={ipRegistryPagination.pagedRows}
            columns={ipColumns}
            defaultDensity="compact"
            dictionary={t as unknown as Record<string, string>}
            rowId={(ip) => ip.id}
            toolbarAfter={
              <DataTablePager
                pageIndex={ipRegistryPagination.pageIndex}
                pageSize={ipRegistryPagination.pageSize}
                totalPages={ipRegistryPagination.totalPages}
                totalRows={ipRegistryPagination.totalRows}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={ipRegistryPagination.onPageChange}
              />
            }
          />
        ) : (
          <div className="px-1 py-3">
            <EmptyCell>{t.security_ip_none}</EmptyCell>
          </div>
        )}
      </SecuritySection>

      <SecuritySection
        icon={LogIn}
        title={t.security_login_history}
        description={t.security_login_history_scope}
        count={geo.length}
      >
        {geo.length ? (
          <DataTableSurface
            rows={loginHistoryPagination.pagedRows}
            columns={geoColumns}
            defaultDensity="compact"
            defaultSort={[{ field: "created_at", dir: "desc" }]}
            dictionary={t as unknown as Record<string, string>}
            rowId={(entry) =>
              entry.user_email + "-" + entry.created_at + "-" + (entry.ip_address ?? "")
            }
            toolbarAfter={
              <DataTablePager
                pageIndex={loginHistoryPagination.pageIndex}
                pageSize={loginHistoryPagination.pageSize}
                totalPages={loginHistoryPagination.totalPages}
                totalRows={loginHistoryPagination.totalRows}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={loginHistoryPagination.onPageChange}
              />
            }
          />
        ) : (
          <div className="px-1 py-3">
            <EmptyCell>{t.security_login_history}</EmptyCell>
          </div>
        )}
      </SecuritySection>
    </>
  );
}
