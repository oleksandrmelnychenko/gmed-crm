import { memo, useCallback, useMemo } from "react";
import { Coins, Handshake, Stethoscope } from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type { Lang, Translations } from "@/lib/i18n";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  REPORTS_TABLE_MOBILE_DETAIL_COLUMNS,
  formatChange,
  formatMoney,
  formatMoneyMetric,
  formatRating,
  formatReportDate,
} from "../../model/report-model";
import {
  REPORT_PANEL_CLASS,
  reportBackendLabel,
  reportLocation,
  reportTaxonomyLabel,
  type ClinicReportRow,
  type MedicalProviderReportRow,
  type NonMedicalProviderReportRow,
  type ProviderCostRow,
  type ReportDetailState,
  type ReportExportSection,
  type RevenueReportsText,
} from "../../model/reports-page-helpers";
import {
  ReportExportButton,
  ReportTableEmpty,
  ReportTaxonomyBadge,
} from "./reports-primitives";

const medicalProviderRowId = (row: MedicalProviderReportRow) => row.provider_id;
const providerCostRowId = (row: ProviderCostRow) => `${row.provider_id}-${row.service_label}`;
const nonMedicalProviderRowId = (row: NonMedicalProviderReportRow) => row.provider_id;

export const ReportsProvidersSection = memo(function ReportsProvidersSection({
  medicalProviders,
  providerCosts,
  nonMedicalProviders,
  showMedicalProviders,
  showProviderCosts,
  showNonMedicalProviders,
  selectedClinic,
  activeProviderCostId,
  exportingSection,
  lang,
  locale,
  t,
  text,
  taxonomyFilterLabel,
  onSelectDetail,
  onExport,
}: {
  medicalProviders: MedicalProviderReportRow[];
  providerCosts: ProviderCostRow[];
  nonMedicalProviders: NonMedicalProviderReportRow[];
  showMedicalProviders: boolean;
  showProviderCosts: boolean;
  showNonMedicalProviders: boolean;
  selectedClinic: ClinicReportRow | null;
  activeProviderCostId: string | null;
  exportingSection: string;
  lang: Lang;
  locale: string;
  t: Translations;
  text: RevenueReportsText;
  taxonomyFilterLabel: string;
  onSelectDetail: (detail: ReportDetailState) => void;
  onExport: (section: ReportExportSection) => void;
}) {
  const { serviceKindLabel } = useAppointmentLabels();
  const handleSelectProviderCostRow = useCallback(
    (row: ProviderCostRow) => onSelectDetail({ kind: "provider_cost", row }),
    [onSelectDetail],
  );

  const medicalProviderColumns = useMemo<ColumnDef<MedicalProviderReportRow>[]>(
    () => [
      {
        id: "provider",
        label: text.medicalProviders.title,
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
        id: "active_orders",
        label: text.summary.activeOrders,
        accessor: (row) => row.active_orders,
        width: 140,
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
        id: "doctors",
        label: text.common.doctors,
        accessor: (row) => row.doctor_count,
        width: 120,
        sortable: true,
      },
      {
        id: "last_activity",
        label: text.common.latest,
        accessor: (row) => row.last_activity_at ?? "",
        width: 140,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatReportDate(row.last_activity_at, locale, text.noRecentActivity)}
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
    [lang, locale, taxonomyFilterLabel, text],
  );

  const providerCostColumns = useMemo<ColumnDef<ProviderCostRow>[]>(
    () => [
      {
        id: "service",
        label: text.providerCosts.title,
        accessor: (row) => reportBackendLabel(row.service_label, text, t, serviceKindLabel),
        width: 220,
        pinned: "left",
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {reportBackendLabel(row.service_label, text, t, serviceKindLabel)}
          </span>
        ),
      },
      {
        id: "provider",
        label: text.medicalProviders.title,
        accessor: (row) => row.provider_name,
        width: 220,
        render: (row) => <span className="text-xs text-foreground">{row.provider_name}</span>,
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
        id: "samples",
        label: text.common.samples,
        accessor: (row) => row.sample_count,
        width: 110,
        sortable: true,
      },
      {
        id: "first",
        label: text.common.min,
        accessor: (row) => row.first_recorded_at ?? "",
        width: 130,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatReportDate(row.first_recorded_at, locale, text.unknown)}
          </span>
        ),
      },
      {
        id: "last",
        label: text.common.latest,
        accessor: (row) => row.last_recorded_at ?? "",
        width: 130,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatReportDate(row.last_recorded_at, locale, text.unknown)}
          </span>
        ),
      },
      {
        id: "change",
        label: text.common.latestVsFirst,
        accessor: (row) => row.change_pct ?? -999,
        width: 160,
        render: (row) => (
          <span className="text-xs text-foreground">{formatChange(row.change_pct, text.noBaseline)}</span>
        ),
      },
      {
        id: "avg",
        label: text.common.average,
        accessor: (row) => row.avg_unit_gross ?? "",
        width: 170,
        render: (row) => (
          <span className="money text-xs text-foreground">{formatMoneyMetric(row.avg_unit_gross, locale)}</span>
        ),
      },
      {
        id: "latest_value",
        label: text.common.latest,
        accessor: (row) => row.latest_unit_gross ?? "",
        width: 170,
        render: (row) => (
          <span className="money text-xs text-foreground">{formatMoneyMetric(row.latest_unit_gross, locale)}</span>
        ),
      },
    ],
    [lang, locale, serviceKindLabel, t, taxonomyFilterLabel, text],
  );

  const nonMedicalProviderColumns = useMemo<ColumnDef<NonMedicalProviderReportRow>[]>(
    () => [
      {
        id: "provider",
        label: text.nonMedicalProviders.title,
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
        id: "taxonomy",
        label: taxonomyFilterLabel,
        accessor: (row) => reportTaxonomyLabel(row, text.unknown, lang),
        width: 340,
        sortable: true,
        render: (row) => <ReportTaxonomyBadge label={reportTaxonomyLabel(row, text.unknown, lang)} />,
      },
      {
        id: "internal_rating",
        label: text.common.internalRating,
        accessor: (row) => row.internal_rating ?? -1,
        width: 150,
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatRating(row.internal_rating, text.notRated)}
          </span>
        ),
      },
      {
        id: "services",
        label: text.common.services,
        accessor: (row) => row.service_count,
        width: 110,
        sortable: true,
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
        id: "requests",
        label: text.common.conciergeRequests90d,
        accessor: (row) => row.concierge_requests_90d,
        width: 170,
        sortable: true,
      },
      {
        id: "open_requests",
        label: text.common.openRequests,
        accessor: (row) => row.open_concierge_requests,
        width: 140,
        sortable: true,
      },
      {
        id: "delivered",
        label: text.common.deliveredItems,
        accessor: (row) => row.delivered_items,
        width: 150,
        sortable: true,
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
    [lang, locale, taxonomyFilterLabel, text],
  );

  return (
    <>
      {showMedicalProviders ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={Stethoscope}
          title={text.medicalProviders.title}
          description={text.medicalProviders.description}
          count={medicalProviders.length}
          accessory={
            <ReportExportButton
              section="medical_providers"
              exportingSection={exportingSection}
              label={text.exportCsv}
              onExport={onExport}
            />
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={medicalProviders}
              columns={medicalProviderColumns}
              rowId={medicalProviderRowId}
              mobilePrimaryColumnId="provider"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.medicalProviders}
              rowActions={(row) => (
                <StaffLink to={`/providers/${row.provider_id}?return_to=/reports`}>
                  <Button variant="outline" size="sm" className="pointer-coarse:min-h-10">
                    {text.openProvider}
                  </Button>
                </StaffLink>
              )}
              rowActionsWidth={140}
              emptyState={<ReportTableEmpty message={text.medicalProviders.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}

      {showProviderCosts ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={Coins}
          title={text.providerCosts.title}
          description={text.providerCosts.description}
          count={providerCosts.length}
          accessory={
            <div className="flex max-w-full flex-wrap items-center gap-2">
              {selectedClinic ? (
                <Badge variant="outline" className="h-auto max-w-full whitespace-normal break-words text-left">
                  {selectedClinic.name}
                </Badge>
              ) : null}
              <ReportExportButton
                section="provider_costs"
                exportingSection={exportingSection}
                label={text.exportCsv}
                onExport={onExport}
              />
            </div>
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={providerCosts}
              columns={providerCostColumns}
              rowId={providerCostRowId}
              mobilePrimaryColumnId="service"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.providerCosts}
              activeRowId={activeProviderCostId}
              onRowClick={handleSelectProviderCostRow}
              rowActions={(row) => (
                <StaffLink to={`/providers/${row.provider_id}?return_to=/reports`}>
                  <Button variant="outline" size="sm" className="pointer-coarse:min-h-10">
                    {text.openProvider}
                  </Button>
                </StaffLink>
              )}
              rowActionsWidth={140}
              emptyState={<ReportTableEmpty message={text.providerCosts.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}

      {showNonMedicalProviders ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={Handshake}
          title={text.nonMedicalProviders.title}
          description={text.nonMedicalProviders.description}
          count={nonMedicalProviders.length}
          accessory={
            <ReportExportButton
              section="non_medical_providers"
              exportingSection={exportingSection}
              label={text.exportCsv}
              onExport={onExport}
            />
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={nonMedicalProviders}
              columns={nonMedicalProviderColumns}
              rowId={nonMedicalProviderRowId}
              mobilePrimaryColumnId="provider"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.nonMedicalProviders}
              rowActions={(row) => (
                <StaffLink to={`/providers/${row.provider_id}?return_to=/reports`}>
                  <Button variant="outline" size="sm" className="pointer-coarse:min-h-10">
                    {text.openProvider}
                  </Button>
                </StaffLink>
              )}
              rowActionsWidth={140}
              emptyState={<ReportTableEmpty message={text.nonMedicalProviders.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}
    </>
  );
});
