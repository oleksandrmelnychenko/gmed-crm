import { useMemo } from "react";
import { ListChecks } from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { useLang } from "@/lib/i18n";
import { ComplianceSection } from "@/pages/admin/ui/compliance-section";

import {
  canExecutePrivacyRequest,
  compactDt,
  dateSortKey,
  patientLabel,
  privacyNotesLabel,
  privacyRecordStatusLabel,
  privacyRequestTypeLabel,
  privacySourceLabel,
  privacyStatusTone,
  recordSummaryLabel,
  type PrivacyCounters,
  type PrivacyRequestRecord,
} from "../../model/compliance-model";

export interface PrivacyReviewQueueSectionProps {
  privacyQueue: PrivacyRequestRecord[];
  privacyQueueLoading: boolean;
  privacyCounters: PrivacyCounters;
  privacyActionBusy: string | null;
  userRole: string | null | undefined;
  onOpenReviewSheet: (record: PrivacyRequestRecord) => void;
}

export function PrivacyReviewQueueSection({
  privacyQueue,
  privacyQueueLoading,
  privacyCounters,
  privacyActionBusy,
  userRole,
  onOpenReviewSheet,
}: PrivacyReviewQueueSectionProps) {
  const { lang, t } = useLang();

  const privacyQueueColumns = useMemo<ColumnDef<PrivacyRequestRecord>[]>(
    () => [
      {
        id: "patient",
        label: t.compliance_col_patient,
        accessor: (record) => patientLabel(record.patient_pid, record.patient_name),
        required: true,
        pinned: "left",
        width: 250,
        render: (record) => (
          <span className="truncate text-foreground">
            {patientLabel(record.patient_pid, record.patient_name)}
          </span>
        ),
      },
      {
        id: "request",
        label: t.compliance_col_request,
        accessor: (record) => privacyRequestTypeLabel(record.request_type, t),
        width: 220,
        render: (record) => (
          <div className="min-w-0">
            <div className="truncate text-foreground">
              {privacyRequestTypeLabel(record.request_type, t)}
            </div>
            <div className="truncate text-xs text-muted-foreground">
              {privacySourceLabel(record.source, t, lang, record.created_via)}
            </div>
          </div>
        ),
      },
      {
        id: "status",
        label: t.compliance_col_status,
        accessor: (record) => privacyRecordStatusLabel(record, t, lang),
        width: 190,
        render: (record) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <StatusChip tone={privacyStatusTone(record.status)}>
              {privacyRecordStatusLabel(record, t, lang)}
            </StatusChip>
            {record.is_overdue &&
            (record.status === "requested" || record.status === "approved") ? (
              <span className="truncate text-xs font-medium text-red-600">
                {t.compliance_stat_overdue}
              </span>
            ) : null}
          </div>
        ),
      },
      {
        id: "due_at",
        label: t.compliance_col_due,
        accessor: (record) => dateSortKey(record.due_at),
        width: 126,
        render: (record) => (
          <span className="font-mono text-xs text-muted-foreground">
            {compactDt(record.due_at)}
          </span>
        ),
      },
      {
        id: "linked_records",
        label: t.compliance_col_linked_records,
        accessor: (record) => recordSummaryLabel(record.record_summary, t),
        width: 142,
        render: (record) => (
          <span className="truncate text-xs text-muted-foreground">
            {recordSummaryLabel(record.record_summary, t)}
          </span>
        ),
      },
      {
        id: "notes",
        label: t.compliance_col_notes,
        accessor: (record) => privacyNotesLabel(record, lang),
        width: 220,
        render: (record) => (
          <span className="truncate text-xs text-muted-foreground">
            {privacyNotesLabel(record, lang)}
          </span>
        ),
      },
      {
        id: "actions",
        label: t.compliance_col_actions,
        accessor: (record) => record.status,
        width: 160,
        render: (record) => {
          const isActionable =
            record.status === "requested" ||
            record.status === "retention_hold" ||
            (record.status === "approved" &&
              canExecutePrivacyRequest(userRole, record.request_type));

          if (isActionable) {
            return (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-8 rounded-lg"
                disabled={privacyActionBusy !== null}
                onClick={(event) => {
                  event.stopPropagation();
                  onOpenReviewSheet(record);
                }}
              >
                {t.activity_details}
              </Button>
            );
          }

          if (record.status === "completed" && record.executed_at) {
            return (
              <span className="truncate text-xs text-muted-foreground">
                {t.compliance_executed_label} {compactDt(record.executed_at)}
              </span>
            );
          }

          return <span className="text-xs text-muted-foreground">-</span>;
        },
      },
    ],
    [lang, onOpenReviewSheet, privacyActionBusy, t, userRole],
  );

  return (
    <ComplianceSection
      icon={ListChecks}
      title={t.compliance_privacy_review_queue}
      accessory={<StatusChip>{privacyQueue.length}</StatusChip>}
    >
      <div className="flex flex-wrap gap-2">
        <StatusChip tone={privacyCounters.requested ? "warning" : "neutral"}>
          {t.compliance_stat_requested}: {privacyCounters.requested}
        </StatusChip>
        <StatusChip tone={privacyCounters.retentionHold ? "warning" : "neutral"}>
          {t.compliance_stat_hold}: {privacyCounters.retentionHold}
        </StatusChip>
        <StatusChip tone={privacyCounters.approved ? "info" : "neutral"}>
          {t.compliance_stat_approved}: {privacyCounters.approved}
        </StatusChip>
        <StatusChip tone={privacyCounters.overdue ? "error" : "neutral"}>
          {t.compliance_stat_overdue}: {privacyCounters.overdue}
        </StatusChip>
      </div>
      <AdminTableCard>
        {privacyQueueLoading ? (
          <TabLoader />
        ) : privacyQueue.length === 0 ? (
          <div className="p-4">
            <EmptyCell>{t.compliance_no_privacy_scope}</EmptyCell>
          </div>
        ) : (
          <DataTableSurface
            rows={privacyQueue}
            columns={privacyQueueColumns}
            defaultDensity="compact"
            defaultSort={[{ field: "due_at", dir: "asc" }]}
            dictionary={t as unknown as Record<string, string>}
            rowId={(record) => record.id}
            tableClassName="min-h-[360px]"
          />
        )}
      </AdminTableCard>
    </ComplianceSection>
  );
}
