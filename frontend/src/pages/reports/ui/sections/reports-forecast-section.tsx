import { memo, useMemo } from "react";
import { CalendarCheck, CalendarRange, Funnel, Wallet } from "lucide-react";

import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { tokens } from "@/components/ui-shell";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  REPORTS_TABLE_MOBILE_DETAIL_COLUMNS,
  formatMoney,
} from "../../model/report-model";
import {
  REPORT_PANEL_CLASS,
  reportQuoteStatusLabel,
  type ForecastClinicCapacityRow,
  type ForecastQuotePipelineRow,
  type ForecastingPayload,
  type RevenueReportsText,
} from "../../model/reports-page-helpers";
import {
  ReportCapsuleMetric,
  ReportLineMetric,
  ReportTableEmpty,
} from "./reports-primitives";

const quoteStatusRowId = (row: ForecastQuotePipelineRow) => row.status;
const clinicCapacityRowId = (row: ForecastClinicCapacityRow) => row.provider_id;

export const ReportsForecastSection = memo(function ReportsForecastSection({
  forecasting,
  forecastSections,
  locale,
  t,
  text,
}: {
  forecasting: ForecastingPayload;
  forecastSections: ReadonlySet<string>;
  locale: string;
  t: Translations;
  text: RevenueReportsText;
}) {
  const forecastQuotePipelineColumns = useMemo<ColumnDef<ForecastQuotePipelineRow>[]>(
    () => [
      {
        id: "status",
        label: text.forecast.pipelineTitle,
        accessor: (row) => row.status,
        width: 240,
        pinned: "left",
        sortable: true,
        render: (row) => (
          <span className="text-xs text-foreground">
            {reportQuoteStatusLabel(row.status, text, t)}
          </span>
        ),
      },
      {
        id: "quotes",
        label: text.forecast.openQuotes,
        accessor: (row) => row.quote_count,
        width: 130,
        sortable: true,
      },
      {
        id: "expiring",
        label: text.forecast.expiring14d,
        accessor: (row) => row.expiring_next_14d,
        width: 150,
        sortable: true,
      },
      {
        id: "gross",
        label: text.forecast.grossPipeline,
        accessor: (row) => row.gross_total ?? "",
        width: 180,
        render: (row) => (
          <span className="money text-xs text-foreground">
            {row.gross_total ? formatMoney(row.gross_total, locale) : text.countsOnly}
          </span>
        ),
      },
      {
        id: "weighted",
        label: text.forecast.weighted,
        accessor: (row) => row.weighted_gross ?? "",
        width: 180,
        render: (row) => (
          <span className="money text-xs text-foreground">
            {row.weighted_gross ? formatMoney(row.weighted_gross, locale) : text.weightedHidden}
          </span>
        ),
      },
    ],
    [locale, t, text],
  );

  const forecastClinicCapacityColumns = useMemo<ColumnDef<ForecastClinicCapacityRow>[]>(
    () => [
      {
        id: "clinic",
        label: text.forecast.clinicCapacityTitle,
        accessor: (row) => row.name,
        width: 220,
        pinned: "left",
        sortable: true,
        render: (row) => <span className="text-xs text-foreground">{row.name}</span>,
      },
      {
        id: "location",
        label: text.common.location,
        accessor: (row) => row.address_city ?? "",
        width: 200,
        render: (row) => (
          <span className="text-xs text-foreground">{row.address_city || text.locationNotSet}</span>
        ),
      },
      {
        id: "doctors",
        label: text.common.doctors,
        accessor: (row) => row.doctor_count,
        width: 120,
        sortable: true,
      },
      {
        id: "appointments",
        label: text.forecast.appointments30d,
        accessor: (row) => row.appointments_next_30d,
        width: 170,
        sortable: true,
      },
      {
        id: "followup",
        label: text.forecast.followup30d,
        accessor: (row) => row.followup_appointments_next_30d,
        width: 170,
        sortable: true,
      },
      {
        id: "patients",
        label: text.forecast.patients30d,
        accessor: (row) => row.patients_next_30d,
        width: 150,
        sortable: true,
      },
      {
        id: "orders",
        label: text.forecast.orders30d,
        accessor: (row) => row.active_orders_next_30d,
        width: 150,
        sortable: true,
      },
    ],
    [text],
  );

  return (
    <>
      {forecastSections.has("quote_pipeline") && forecasting.quote_pipeline ? (
        <section className={REPORT_PANEL_CLASS}>
          <div className="flex flex-wrap items-start justify-between gap-2 sm:gap-4">
            <div className="min-w-0">
              <h2 className={tokens.text.sectionTitle}>
                <SectionHeading icon={Funnel}>{text.forecast.pipelineTitle}</SectionHeading>
              </h2>
            </div>
            <Badge variant="secondary" className="h-auto max-w-full whitespace-normal text-left">
              {text.forecast.quotes(forecasting.quote_pipeline.open_quotes)}
            </Badge>
          </div>
          <div className="mt-3 grid gap-1.5 md:grid-cols-3">
            <ReportCapsuleMetric
              label={text.forecast.expiring14d}
              value={forecasting.quote_pipeline.expiring_next_14d}
            />
            <ReportCapsuleMetric
              label={text.forecast.grossPipeline}
              value={
                forecasting.quote_pipeline.gross_total ? (
                  <span className="money">{formatMoney(forecasting.quote_pipeline.gross_total, locale)}</span>
                ) : (
                  text.countsOnly
                )
              }
            />
            <ReportCapsuleMetric
              label={text.forecast.weighted}
              value={
                forecasting.quote_pipeline.weighted_gross ? (
                  <span className="money">{formatMoney(forecasting.quote_pipeline.weighted_gross, locale)}</span>
                ) : (
                  text.countsOnly
                )
              }
            />
            <div className="md:col-span-3">
              <ReportCapsuleMetric
                label={text.forecast.readModel}
                value={text.forecast.readModelLegend}
              />
            </div>
          </div>
          <div className="mt-3">
            <DataTable
              rows={forecasting.quote_pipeline.by_status}
              columns={forecastQuotePipelineColumns}
              rowId={quoteStatusRowId}
              mobilePrimaryColumnId="status"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.forecastQuotePipeline}
              emptyState={<ReportTableEmpty message={text.countsOnly} />}
            />
          </div>
        </section>
      ) : null}

      <div className="grid gap-3 empty:hidden xl:grid-cols-[repeat(auto-fit,minmax(min(100%,350px),1fr))]">
        {forecastSections.has("collections") && forecasting.collections ? (
          <section className={REPORT_PANEL_CLASS}>
            <h2 className={tokens.text.sectionTitle}>
              <SectionHeading icon={Wallet}>{text.forecast.collectionsTitle}</SectionHeading>
            </h2>
            <p className={cn("mt-1", tokens.text.muted)}>
              {text.forecast.collectionsDescription}
            </p>
            <div className="mt-3 grid gap-1.5 rounded-xl bg-card p-3">
              <ReportLineMetric
                label={text.forecast.due14d}
                value={
                  <>
                    {forecasting.collections.due_next_14d_count} /{" "}
                    {forecasting.collections.due_next_14d_total ? (
                      <span className="money">{formatMoney(forecasting.collections.due_next_14d_total, locale)}</span>
                    ) : (
                      text.countsOnly
                    )}
                  </>
                }
              />
              <ReportLineMetric
                label={text.forecast.overdue}
                value={
                  <>
                    {forecasting.collections.overdue_invoice_count} /{" "}
                    {forecasting.collections.overdue_open_total ? (
                      <span className="money">{formatMoney(forecasting.collections.overdue_open_total, locale)}</span>
                    ) : (
                      text.countsOnly
                    )}
                  </>
                }
              />
              <ReportLineMetric
                label={text.forecast.debtWorkflows}
                value={text.forecast.workflowOpenReview(
                  forecasting.collections.workflow_open_count,
                  forecasting.collections.reviews_due_7d,
                )}
              />
              <ReportLineMetric
                label={text.forecast.escalationSplit}
                value={text.forecast.escalationSplitValue(
                  forecasting.collections.payment_plan_count,
                  forecasting.collections.escalated_count,
                )}
              />
            </div>
          </section>
        ) : null}

        {forecastSections.has("followup") && forecasting.followup ? (
          <section className={REPORT_PANEL_CLASS}>
            <h2 className={tokens.text.sectionTitle}>
              <SectionHeading icon={CalendarCheck}>{text.forecast.followupTitle}</SectionHeading>
            </h2>
            <p className={cn("mt-1", tokens.text.muted)}>
              {text.forecast.followupDescription}
            </p>
            <div className="mt-3 grid gap-1.5 rounded-xl bg-card p-3">
              <ReportLineMetric
                label={text.forecast.activeFollowupOrders}
                value={forecasting.followup.active_orders}
              />
              <ReportLineMetric
                label={text.forecast.milestones30d}
                value={forecasting.followup.milestones_due_next_30d}
              />
              <ReportLineMetric
                label={text.forecast.oneWeekOneMonthSixMonth}
                value={`${forecasting.followup.followup_1w_due_next_30d} / ${forecasting.followup.followup_1m_due_next_30d} / ${forecasting.followup.followup_6m_due_next_30d}`}
              />
              <ReportLineMetric
                label={text.forecast.doctorPackageResults}
                value={`${forecasting.followup.doctor_followup_open} / ${forecasting.followup.package_end_due_next_30d} / ${forecasting.followup.results_handoff_pending}`}
              />
            </div>
          </section>
        ) : null}
      </div>

      {forecastSections.has("clinic_capacity") && forecasting.clinic_capacity ? (
        <section className={REPORT_PANEL_CLASS}>
          <div className="flex flex-wrap items-start justify-between gap-2 sm:gap-4">
            <div className="min-w-0">
              <h2 className={tokens.text.sectionTitle}>
                <SectionHeading icon={CalendarRange}>{text.forecast.clinicCapacityTitle}</SectionHeading>
              </h2>
              <p className={cn("mt-1", tokens.text.muted)}>
                {text.forecast.clinicCapacityDescription}
              </p>
            </div>
            <Badge variant="secondary" className="h-auto max-w-full whitespace-normal text-left">
              {text.forecast.clinicCapacityBadge(
                forecasting.clinic_capacity.active_clinics,
                forecasting.clinic_capacity.appointments_next_30d_total,
              )}
            </Badge>
          </div>
          <div className="mt-3">
            <DataTable
              rows={forecasting.clinic_capacity.clinics}
              columns={forecastClinicCapacityColumns}
              rowId={clinicCapacityRowId}
              mobilePrimaryColumnId="clinic"
              mobileDetailColumnIds={REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.forecastClinicCapacity}
              emptyState={<ReportTableEmpty message={text.countsOnly} />}
            />
          </div>
        </section>
      ) : null}
    </>
  );
});
