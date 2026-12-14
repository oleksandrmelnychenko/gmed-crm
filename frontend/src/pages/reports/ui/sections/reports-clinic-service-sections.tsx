import { memo, useCallback, useMemo } from "react";
import { Hospital, Layers3 } from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { formatUnknownValue, type Lang, type Translations } from "@/lib/i18n";
import {
  REPORTS_TABLE_MOBILE_DETAIL_COLUMNS,
  formatMoney,
  formatPercent,
  formatRating,
  serviceTypeLabel,
} from "../../model/report-model";
import {
  REPORT_PANEL_CLASS,
  reportLocation,
  reportProviderTypeLabel,
  reportTaxonomyLabel,
  type ClinicReportRow,
  type ReportDetailState,
  type ReportExportSection,
  type RevenueReportsText,
  type ServiceTypeReportRow,
} from "../../model/reports-page-helpers";
import {
  ReportExportButton,
  ReportTableEmpty,
  ReportTaxonomyBadge,
} from "./reports-primitives";

const clinicRowId = (row: ClinicReportRow) => row.provider_id;
const serviceTypeRowId = (row: ServiceTypeReportRow) => row.service_type;

export const ReportsClinicServiceSections = memo(function ReportsClinicServiceSections({
  clinics,
  serviceTypes,
  showClinics,
  showServiceTypes,
  selectedClinicId,
  activeClinicId,
  exportingSection,
  lang,
  locale,
  t,
  text,
  taxonomyFilterLabel,
  onToggleClinicDrillDown,
  onSelectDetail,
  onExport,
}: {
  clinics: ClinicReportRow[];
  serviceTypes: ServiceTypeReportRow[];
  showClinics: boolean;
  showServiceTypes: boolean;
  selectedClinicId: string;
  activeClinicId: string | null;
  exportingSection: string;
  lang: Lang;
  locale: string;
  t: Translations;
  text: RevenueReportsText;
  taxonomyFilterLabel: string;
  onToggleClinicDrillDown: (providerId: string) => void;
  onSelectDetail: (detail: ReportDetailState) => void;
  onExport: (section: ReportExportSection) => void;
}) {
  const handleSelectClinicRow = useCallback(
    (row: ClinicReportRow) => onSelectDetail({ kind: "clinic", row }),
    [onSelectDetail],
  );
  const clinicColumns = useMemo<ColumnDef<ClinicReportRow>[]>(
    () => [
      {
        id: "clinic",
        label: text.clinicReport.title,
        accessor: (row) => row.name,
        width: 240,
        pinned: "left",
        sortable: true,
        render: (row) => <span className="text-xs text-foreground">{row.name}</span>,
      },
      {
        id: "location",
        label: text.common.location,
        accessor: (row) => `${row.address_city ?? ""} ${row.address_country ?? ""}`,
        width: 220,
        render: (row) => (
          <span className="text-xs text-foreground">
            {reportLocation(row.address_city, row.address_country, lang) || text.locationNotSet}
          </span>
        ),
      },
      {
        id: "provider_type",
        label: text.common.services,
        accessor: (row) => row.provider_type,
        width: 160,
        render: (row) => (
          <span className="text-xs text-foreground">
            {reportProviderTypeLabel(row.provider_type, t)}
          </span>
        ),
      },
      {
        id: "taxonomy",
        label: taxonomyFilterLabel,
        accessor: (row) => reportTaxonomyLabel(row, text.unknown, lang),
        width: 320,
        sortable: true,
        render: (row) => <ReportTaxonomyBadge label={reportTaxonomyLabel(row, text.unknown, lang)} />,
      },
      {
        id: "patients",
        label: text.common.patients90d,
        accessor: (row) => row.active_patients_90d,
        width: 140,
        sortable: true,
      },
      {
        id: "appointments",
        label: text.common.appointments90d,
        accessor: (row) => row.appointments_90d,
        width: 150,
        sortable: true,
      },
      {
        id: "delivered",
        label: text.common.deliveredItems,
        accessor: (row) => row.delivered_items,
        width: 160,
        sortable: true,
      },
      {
        id: "feedback",
        label: text.common.feedback,
        accessor: (row) => row.avg_feedback_score ?? -1,
        width: 140,
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatRating(row.avg_feedback_score, text.notRated)}
          </span>
        ),
      },
      {
        id: "followup",
        label: text.common.followupCompletion,
        accessor: (row) => row.followup_completion_rate ?? -1,
        width: 180,
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatPercent(row.followup_completion_rate, text.noBaseline)}
          </span>
        ),
      },
      {
        id: "gross",
        label: text.summary.deliveredServiceVolume,
        accessor: (row) => row.gross_service_volume ?? "",
        width: 180,
        render: (row) => (
          <span className="money text-xs text-foreground">
            {row.gross_service_volume ? formatMoney(row.gross_service_volume, locale) : text.countsOnly}
          </span>
        ),
      },
    ],
    [lang, locale, t, taxonomyFilterLabel, text],
  );

  const serviceTypeColumns = useMemo<ColumnDef<ServiceTypeReportRow>[]>(
    () => [
      {
        id: "service_type",
        label: text.serviceTypeReport.title,
        accessor: (row) => row.service_type,
        width: 260,
        pinned: "left",
        render: (row) => (
          <span className="text-xs text-foreground">
            {serviceTypeLabel(row.service_type, text.serviceTypes, formatUnknownValue(row.service_type, t))}
          </span>
        ),
      },
      {
        id: "items",
        label: text.common.deliveredItems,
        accessor: (row) => row.item_count,
        width: 130,
        sortable: true,
      },
      {
        id: "orders",
        label: text.summary.activeOrders,
        accessor: (row) => row.order_count,
        width: 130,
        sortable: true,
      },
      {
        id: "patients",
        label: text.common.patients90d,
        accessor: (row) => row.patient_count,
        width: 140,
        sortable: true,
      },
      {
        id: "gross",
        label: text.summary.deliveredServiceVolume,
        accessor: (row) => row.gross_total ?? "",
        width: 180,
        render: (row) => (
          <span className="money text-xs text-foreground">
            {row.gross_total ? formatMoney(row.gross_total, locale) : text.countsOnly}
          </span>
        ),
      },
    ],
    [locale, t, text],
  );

  return (
    <>
      {showClinics ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={Hospital}
          title={text.clinicReport.title}
          description={text.clinicReport.description}
          count={clinics.length}
          accessory={
            <ReportExportButton
              section="clinics"
              exportingSection={exportingSection}
              label={text.exportCsv}
              onExport={onExport}
            />
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={clinics}
              columns={clinicColumns}
              rowId={clinicRowId}
              mobilePrimaryColumnId="clinic"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.clinics}
              activeRowId={activeClinicId}
              onRowClick={handleSelectClinicRow}
              rowActions={(row) => (
                <div className="flex flex-wrap items-center justify-end gap-2">
                  <Button
                    variant={selectedClinicId === row.provider_id ? "default" : "outline"}
                    size="sm"
                    className="h-auto min-h-7 whitespace-normal py-1 pointer-coarse:min-h-10"
                    onClick={() => onToggleClinicDrillDown(row.provider_id)}
                  >
                    {selectedClinicId === row.provider_id ? text.clearDrillDown : text.drillIntoDoctors}
                  </Button>
                  <StaffLink to={`/providers/${row.provider_id}?return_to=/reports`}>
                    <Button variant="outline" size="sm" className="pointer-coarse:min-h-10">
                      {text.openProvider}
                    </Button>
                  </StaffLink>
                </div>
              )}
              rowActionsWidth={320}
              emptyState={<ReportTableEmpty message={text.clinicReport.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}

      {showServiceTypes ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={Layers3}
          title={text.serviceTypeReport.title}
          description={text.serviceTypeReport.description}
          count={serviceTypes.length}
          accessory={
            <ReportExportButton
              section="service_types"
              exportingSection={exportingSection}
              label={text.exportCsv}
              onExport={onExport}
            />
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={serviceTypes}
              columns={serviceTypeColumns}
              rowId={serviceTypeRowId}
              mobilePrimaryColumnId="service_type"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.serviceTypes}
              emptyState={<ReportTableEmpty message={text.serviceTypeReport.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}
    </>
  );
});
