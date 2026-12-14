import { useMemo } from "react";
import {
  Activity,
  ChevronRight,
  Database,
  FileStack,
  Files,
  ShieldCheck,
  Table2,
  UsersRound,
} from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTablePager, useDataTablePagination } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell } from "@/components/ui-shell";
import { AiMark } from "@/components/ui/ai-mark";
import { Button } from "@/components/ui/button";
import { formatAdminDateTime } from "@/pages/admin-pages.helpers";

import {
  aiStatusLabel,
  type AiHealthCopy,
  type HealthData,
  type HealthDetailPanel,
} from "../../model/health-model";
import { HealthMetric, HealthSection } from "../shared/health-primitives";

export function AdminHealthMetrics({
  data,
  datasetVolume,
  t,
  aiCopy,
}: {
  data: HealthData;
  datasetVolume: number;
  t: Record<string, string>;
  aiCopy: AiHealthCopy;
}) {
  return (
    <div
      data-testid="health-metrics"
      className="grid min-w-0 grid-cols-1 gap-3 min-[360px]:grid-cols-2 xl:grid-cols-5"
    >
      <HealthMetric
        icon={Database}
        label={t.health_db_size}
        value={data.database.size}
        description={`${t.health_connections}: ${data.database.active_connections}`}
      />
      <HealthMetric
        icon={UsersRound}
        label={t.health_users_active}
        value={data.users.active}
        description={`${data.users.total} ${t.health_users_total}`}
      />
      <HealthMetric
        icon={Activity}
        label={t.health_sessions_active}
        value={data.sessions.active}
        description={`${data.sessions.pending_mfa} ${t.health_mfa_pending}`}
      />
      <HealthMetric
        icon={FileStack}
        label={t.health_data}
        value={datasetVolume}
        description={`${data.data.audit_entries} ${t.health_audit_suffix}`}
      />
      <HealthMetric
        icon={AiMark}
        label={aiCopy.queue}
        value={data.medication_ai.queue.requested + data.medication_ai.queue.processing}
        description={aiStatusLabel(data.medication_ai.operational_status, aiCopy)}
      />
    </div>
  );
}

export function HealthDatabaseSection({
  data,
  refreshedAt,
  lang,
  t,
  onOpenDetail,
}: {
  data: HealthData;
  refreshedAt: Date | null;
  lang: "ru" | "de";
  t: Record<string, string>;
  onOpenDetail: (panel: HealthDetailPanel) => void;
}) {
  const databaseTables = data.database.tables;
  const databaseTablesPagination = useDataTablePagination(
    databaseTables,
    String(databaseTables.length),
  );

  const databaseTableColumns = useMemo<ColumnDef<{ table: string; size: string }>[]>(
    () => [
      {
        id: "table",
        label: t.health_col_table,
        accessor: (table) => table.table,
        sortable: true,
        width: 260,
        render: (table) => <span className="text-foreground">{table.table}</span>,
      },
      {
        id: "size",
        label: t.health_col_size,
        accessor: (table) => table.size,
        sortable: true,
        width: 180,
        render: (table) => <span className="font-mono text-xs text-foreground">{table.size}</span>,
      },
    ],
    [t.health_col_size, t.health_col_table],
  );

  return (
    <HealthSection
      icon={Database}
      title={t.health_section_database}
      actions={
        <Button
          type="button"
          variant="outline"
          className="h-8 gap-1 text-xs"
          onClick={() => onOpenDetail("database")}
        >
          {t.activity_details}
          <ChevronRight className="size-3.5" />
        </Button>
      }
    >
      <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        <HealthMetric
          label={t.health_db_size}
          value={data.database.size}
          description={`${t.health_connections}: ${data.database.active_connections}`}
        />
        <HealthMetric
          label={t.health_tables}
          value={data.database.tables.length}
          description={t.common_monitoring}
        />
        <HealthMetric
          label={t.common_last_updated}
          value={refreshedAt ? formatAdminDateTime(refreshedAt, lang) : "-"}
          description={t.health_title}
        />
      </div>

      <AdminTableCard
        icon={Table2}
        title={t.health_tables}
        description={t.health_subtitle}
        count={data.database.tables.length}
      >
        {data.database.tables.length === 0 ? (
          <div className="p-4">
            <EmptyCell>{t.health_tables}</EmptyCell>
          </div>
        ) : (
          <DataTableSurface
            rows={databaseTablesPagination.pagedRows}
            columns={databaseTableColumns}
            defaultDensity="compact"
            dictionary={t}
            rowId={(table) => table.table}
            toolbarAfter={
              <DataTablePager
                pageIndex={databaseTablesPagination.pageIndex}
                pageSize={databaseTablesPagination.pageSize}
                totalPages={databaseTablesPagination.totalPages}
                totalRows={databaseTablesPagination.totalRows}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={databaseTablesPagination.onPageChange}
              />
            }
          />
        )}
      </AdminTableCard>
    </HealthSection>
  );
}

export function HealthAccessAndDataSections({
  data,
  t,
  onOpenDetail,
}: {
  data: HealthData;
  t: Record<string, string>;
  onOpenDetail: (panel: HealthDetailPanel) => void;
}) {
  return (
    <>
      <HealthSection
        icon={ShieldCheck}
        title={t.health_section_access}
        actions={
          <Button
            type="button"
            variant="outline"
            className="h-8 gap-1 text-xs"
            onClick={() => onOpenDetail("access")}
          >
            {t.activity_details}
            <ChevronRight className="size-3.5" />
          </Button>
        }
      >
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-4">
          <HealthMetric
            label={t.health_users_total}
            value={data.users.total}
            description={t.health_title}
          />
          <HealthMetric
            label={t.health_users_active}
            value={data.users.active}
            description={t.users_status}
          />
          <HealthMetric
            label={t.health_users_locked}
            value={data.users.locked}
            description={t.security_title}
          />
          <HealthMetric
            label={t.health_mfa_pending}
            value={data.sessions.pending_mfa}
            description={t.settings_active_sessions}
          />
        </div>
      </HealthSection>

      <HealthSection
        icon={Files}
        title={t.health_section_data}
        actions={
          <Button
            type="button"
            variant="outline"
            className="h-8 gap-1 text-xs"
            onClick={() => onOpenDetail("data")}
          >
            {t.activity_details}
            <ChevronRight className="size-3.5" />
          </Button>
        }
      >
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-4">
          <HealthMetric
            label={t.patients_title}
            value={data.data.patients}
            description={t.health_data}
          />
          <HealthMetric label={t.nav_crm} value={data.data.leads} description={t.health_data} />
          <HealthMetric
            label={t.orders_title}
            value={data.data.orders}
            description={t.health_data}
          />
          <HealthMetric
            label={t.activity_title}
            value={data.data.audit_entries}
            description={t.health_audit_suffix}
          />
        </div>
      </HealthSection>
    </>
  );
}
