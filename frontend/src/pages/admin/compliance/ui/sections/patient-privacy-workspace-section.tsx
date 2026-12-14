import { useMemo, type FormEvent } from "react";
import { FileLock2, History } from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Banner, EmptyCell, Field, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { uiText, useLang } from "@/lib/i18n";
import { ComplianceSection } from "@/pages/admin/ui/compliance-section";

import {
  compactDt,
  dateSortKey,
  privacyNotesLabel,
  privacyRecordStatusLabel,
  privacyRequestTypeLabel,
  privacyStatusTone,
  recordSummaryLabel,
  type PatientOption,
  type PrivacyRequestRecord,
} from "../../model/compliance-model";

export interface PatientPrivacyWorkspaceSectionProps {
  readOnly: boolean;
  activePatientId: string;
  activePatientLabel: string;
  patientInput: string;
  patientOptions: PatientOption[];
  patientError: string;
  patientLoading: boolean;
  patientReady: boolean;
  privacyCreateBusy: boolean;
  patientPrivacyRequests: PrivacyRequestRecord[];
  onSelectPatient: (value: string) => void;
  onPatientInputChange: (value: string) => void;
  onLoadPatientRegister: (event: FormEvent<HTMLFormElement>) => void;
  onOpenCreateRequest: () => void;
}

export function PatientPrivacyWorkspaceSection({
  readOnly,
  activePatientId,
  activePatientLabel,
  patientInput,
  patientOptions,
  patientError,
  patientLoading,
  patientReady,
  privacyCreateBusy,
  patientPrivacyRequests,
  onSelectPatient,
  onPatientInputChange,
  onLoadPatientRegister,
  onOpenCreateRequest,
}: PatientPrivacyWorkspaceSectionProps) {
  const { lang, t } = useLang();

  const patientPrivacyColumns = useMemo<ColumnDef<PrivacyRequestRecord>[]>(
    () => [
      {
        id: "request",
        label: t.compliance_col_request,
        accessor: (record) => privacyRequestTypeLabel(record.request_type, t),
        required: true,
        pinned: "left",
        width: 240,
        render: (record) => (
          <div className="min-w-0">
            <div className="truncate text-foreground">
              {privacyRequestTypeLabel(record.request_type, t)}
            </div>
            <div className="truncate text-xs text-muted-foreground">
              {t.compliance_created_label} {compactDt(record.requested_at)}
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
            {record.manual_override ? (
              <span className="truncate text-xs text-muted-foreground">
                {t.compliance_manual_override}
              </span>
            ) : null}
          </div>
        ),
      },
      {
        id: "requested_by",
        label: t.compliance_col_requested_by,
        accessor: (record) => record.requested_by_name,
        width: 170,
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
        id: "retention_until",
        label: t.compliance_col_retention_until,
        accessor: (record) =>
          dateSortKey(record.patient_retention_until ?? record.retention_until),
        width: 150,
        render: (record) => (
          <span className="font-mono text-xs text-muted-foreground">
            {compactDt(record.patient_retention_until ?? record.retention_until)}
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
        width: 240,
        render: (record) => (
          <span className="truncate text-xs text-muted-foreground">
            {privacyNotesLabel(record, lang)}
          </span>
        ),
      },
    ],
    [lang, t],
  );

  return (
    <ComplianceSection
      icon={FileLock2}
      title={t.compliance_privacy_requests_title}
      accessory={
        <div
          className="max-w-full break-words rounded-lg border border-border/60 bg-muted/25 px-2.5 py-1.5 text-xs font-medium text-foreground"
          data-testid="compliance-active-patient"
        >
          {activePatientLabel}
        </div>
      }
    >
      {patientOptions.length > 0 ? (
        <Field label={t.orders_patient} htmlFor="compliance-patient-id">
          <NativeComboboxSelect
            id="compliance-patient-id"
            data-readonly="exempt"
            value={patientInput}
            onChange={(event) => onSelectPatient(event.target.value)}
            className="h-9 w-full rounded-lg bg-field text-[13px]"
          >
            <option value="">{t.orders_patient}</option>
            {patientOptions.map((option) => (
              <option key={option.id} value={option.id}>
                {option.label}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      ) : (
        <form
          className="grid gap-4 md:grid-cols-[minmax(0,1fr)_auto]"
          onSubmit={onLoadPatientRegister}
        >
          <Field label={t.orders_patient} htmlFor="compliance-patient-id">
            <Input
              id="compliance-patient-id"
              data-readonly="exempt"
              placeholder={t.compliance_patient_uuid_placeholder}
              value={patientInput}
              onChange={(event) => onPatientInputChange(event.target.value)}
              className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
            />
          </Field>
          <div className="flex items-end">
            <Button
              type="submit"
              className="min-h-10 rounded-lg px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
            >
              {uiText("compliance_load_patient", lang)}
            </Button>
          </div>
        </form>
      )}

      {patientError ? <Banner tone="error">{patientError}</Banner> : null}

      {readOnly ? null : (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/70 bg-muted/20 p-3">
          <div className="space-y-1.5">
            {activePatientId && !patientReady ? (
              <p className="text-xs text-muted-foreground" data-testid="compliance-patient-not-ready">
                {uiText("compliance_patient_not_loaded", lang)}
              </p>
            ) : null}
          </div>
          <Button
            type="button"
            className="min-h-10 rounded-lg px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
            data-testid="compliance-create-request"
            disabled={privacyCreateBusy || !patientReady}
            onClick={onOpenCreateRequest}
          >
            {t.compliance_create_request}
          </Button>
        </div>
      )}

      <AdminTableCard
        icon={History}
        title={
          activePatientId
            ? uiText("privacy_history_of", lang, { patient: activePatientLabel })
            : t.compliance_privacy_history
        }
        count={patientPrivacyRequests.length}
      >
        {patientLoading ? (
          <TabLoader />
        ) : patientPrivacyRequests.length === 0 ? (
          <div className="p-4">
            <EmptyCell>
              {activePatientId
                ? t.compliance_no_privacy_requests
                : t.compliance_load_patient_privacy_hint}
            </EmptyCell>
          </div>
        ) : (
          <DataTableSurface
            rows={patientPrivacyRequests}
            columns={patientPrivacyColumns}
            defaultDensity="compact"
            defaultSort={[{ field: "due_at", dir: "asc" }]}
            dictionary={t as unknown as Record<string, string>}
            rowId={(record) => record.id}
            tableClassName="min-h-[320px]"
          />
        )}
      </AdminTableCard>
    </ComplianceSection>
  );
}
