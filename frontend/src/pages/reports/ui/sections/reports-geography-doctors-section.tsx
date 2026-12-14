import { memo, useCallback, useMemo } from "react";
import { ContactRound, Eye, Globe2 } from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { StatusBadge } from "@/components/ui-shell";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import type { Lang, Translations } from "@/lib/i18n";
import {
  REPORTS_TABLE_MOBILE_DETAIL_COLUMNS,
  formatHours,
  formatMoney,
  formatPercent,
  formatRating,
} from "../../model/report-model";
import {
  REPORT_PANEL_CLASS,
  reportCountry,
  reportDoctorSpecialtyLabel,
  reportLocation,
  reportSectionLabel,
  reportTaxonomyLabel,
  type ClinicReportRow,
  type CountryReportRow,
  type DoctorReportRow,
  type ReportDetailState,
  type ReportExportSection,
  type RevenueReportsText,
} from "../../model/reports-page-helpers";
import {
  ReportExportButton,
  ReportTableEmpty,
  ReportTaxonomyBadge,
} from "./reports-primitives";

const countryRowId = (row: CountryReportRow) => row.country;
const doctorRowId = (row: DoctorReportRow) => row.doctor_id;

export const ReportsGeographyDoctorsSection = memo(function ReportsGeographyDoctorsSection({
  countries,
  doctors,
  showCountries,
  showDoctors,
  allowedSectionsList,
  financialMetricsVisible,
  selectedClinic,
  activeDoctorId,
  exportingSection,
  lang,
  locale,
  t,
  text,
  taxonomyFilterLabel,
  onSelectDetail,
  onExport,
}: {
  countries: CountryReportRow[];
  doctors: DoctorReportRow[];
  showCountries: boolean;
  showDoctors: boolean;
  allowedSectionsList: string[];
  financialMetricsVisible: boolean;
  selectedClinic: ClinicReportRow | null;
  activeDoctorId: string | null;
  exportingSection: string;
  lang: Lang;
  locale: string;
  t: Translations;
  text: RevenueReportsText;
  taxonomyFilterLabel: string;
  onSelectDetail: (detail: ReportDetailState) => void;
  onExport: (section: ReportExportSection) => void;
}) {
  const handleSelectDoctorRow = useCallback(
    (row: DoctorReportRow) => onSelectDetail({ kind: "doctor", row }),
    [onSelectDetail],
  );
  const countryColumns = useMemo<ColumnDef<CountryReportRow>[]>(
    () => [
      {
        id: "country",
        label: text.countries.title,
        accessor: (row) => reportCountry(row.country, lang, text.unknown),
        width: 220,
        pinned: "left",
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
        id: "orders",
        label: text.summary.activeOrders,
        accessor: (row) => row.active_orders,
        width: 140,
        sortable: true,
      },
      {
        id: "gross",
        label: text.summary.deliveredServiceVolume,
        accessor: (row) => row.gross_invoiced ?? "",
        width: 180,
        render: (row) => (
          <span className="money text-xs text-foreground">
            {row.gross_invoiced ? formatMoney(row.gross_invoiced, locale) : text.countsOnly}
          </span>
        ),
      },
    ],
    [lang, locale, text],
  );

  const doctorColumns = useMemo<ColumnDef<DoctorReportRow>[]>(
    () => [
      {
        id: "doctor",
        label: text.doctors.title,
        accessor: (row) => row.name,
        width: 220,
        pinned: "left",
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {doctorNameWithTitle(row.title, row.name)}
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
        id: "specialty",
        label: text.common.specialties,
        accessor: (row) => reportDoctorSpecialtyLabel(row, lang, ""),
        width: 160,
        render: (row) => (
          <span className="text-xs text-foreground">
            {reportDoctorSpecialtyLabel(row, lang, text.unknown)}
          </span>
        ),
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
        width: 150,
        sortable: true,
      },
      {
        id: "feedback_count",
        label: text.common.feedbackCount,
        accessor: (row) => row.feedback_count,
        width: 150,
        sortable: true,
      },
      {
        id: "treatment",
        label: text.common.treatmentScore,
        accessor: (row) => row.avg_treatment_score ?? -1,
        width: 140,
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatRating(row.avg_treatment_score, text.notRated)}
          </span>
        ),
      },
      {
        id: "response",
        label: text.common.doctorResponseTime,
        accessor: (row) => row.avg_response_hours ?? -1,
        width: 170,
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatHours(row.avg_response_hours, text.noResponses, lang)}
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
    [lang, locale, taxonomyFilterLabel, text],
  );

  return (
    <>
      {showCountries ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={Globe2}
          title={text.countries.title}
          description={text.countries.description}
          count={countries.length}
          accessory={
            <ReportExportButton
              section="countries"
              exportingSection={exportingSection}
              label={text.exportCsv}
              onExport={onExport}
            />
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={countries}
              columns={countryColumns}
              rowId={countryRowId}
              mobilePrimaryColumnId="country"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.countries}
              emptyState={<ReportTableEmpty message={text.countries.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}

      {showDoctors ? (
        <AdminTableCard
          className={REPORT_PANEL_CLASS}
          icon={ContactRound}
          title={text.doctors.title}
          description={text.doctors.description}
          count={doctors.length}
          accessory={
            <div className="flex max-w-full flex-wrap items-center gap-2">
              {selectedClinic ? (
                <Badge variant="outline" className="h-auto max-w-full whitespace-normal break-words text-left">
                  {selectedClinic.name}
                </Badge>
              ) : null}
              <ReportExportButton
                section="doctors"
                exportingSection={exportingSection}
                label={text.exportCsv}
                onExport={onExport}
              />
            </div>
          }
        >
          <div className="px-0 py-1 sm:p-3">
            <DataTable
              rows={doctors}
              columns={doctorColumns}
              rowId={doctorRowId}
              mobilePrimaryColumnId="doctor"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.doctors}
              activeRowId={activeDoctorId}
              onRowClick={handleSelectDoctorRow}
              rowActions={(row) => (
                <StaffLink to={`/providers/${row.provider_id}?return_to=/reports`}>
                  <Button variant="outline" size="sm" className="pointer-coarse:min-h-10">
                    {text.openProvider}
                  </Button>
                </StaffLink>
              )}
              rowActionsWidth={140}
              emptyState={<ReportTableEmpty message={text.doctors.empty} />}
            />
          </div>
        </AdminTableCard>
      ) : null}

      <AdminTableCard
        className={REPORT_PANEL_CLASS}
        icon={Eye}
        title={text.visibility.title}
        description={text.visibility.description}
      >
        <div className="flex flex-wrap gap-2 p-3">
          {allowedSectionsList.map((item) => (
            <Badge key={item} variant="secondary" className="h-auto max-w-full whitespace-normal text-left">
              {reportSectionLabel(item, text, t)}
            </Badge>
          ))}
          <StatusBadge tone={financialMetricsVisible ? "success" : "warning"}>
            {financialMetricsVisible ? text.financialMetricsVisible : text.countsOnlyMode}
          </StatusBadge>
        </div>
      </AdminTableCard>
    </>
  );
});
