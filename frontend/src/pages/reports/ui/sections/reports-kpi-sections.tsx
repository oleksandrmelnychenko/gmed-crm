import { memo } from "react";
import {
  Activity,
  BarChart3,
  Building2,
  CalendarDays,
  Globe2,
  ReceiptText,
  Rows3,
  Wallet,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { tokens } from "@/components/ui-shell";
import type { Lang } from "@/lib/i18n";
import {
  formatDays,
  formatMoneyMetric,
  formatPercent,
  leadCountryLabel,
} from "../../model/report-model";
import {
  REPORT_PANEL_CLASS,
  type ReportsBillingKpis,
  type ReportsSalesKpis,
  type RevenueReportsText,
} from "../../model/reports-page-helpers";
import { ReportMetricCard } from "./reports-primitives";

export const ReportsKpiSections = memo(function ReportsKpiSections({
  billingKpis,
  salesKpis,
  showBilling,
  showSales,
  lang,
  locale,
  text,
}: {
  billingKpis?: ReportsBillingKpis | null;
  salesKpis?: ReportsSalesKpis | null;
  showBilling: boolean;
  showSales: boolean;
  lang: Lang;
  locale: string;
  text: RevenueReportsText;
}) {
  return (
    <>
      {showBilling && billingKpis ? (
        <section className={REPORT_PANEL_CLASS}>
          <div className="flex flex-wrap items-start justify-between gap-2 sm:gap-4">
            <div className="min-w-0">
              <h2 className={tokens.text.sectionTitle}>
                <SectionHeading icon={ReceiptText}>{text.billing.title}</SectionHeading>
              </h2>
            </div>
            <Badge variant="secondary" className="h-auto max-w-full whitespace-normal text-left">
              {text.billing.trackedInvoices(billingKpis.tracked_invoice_count)}
            </Badge>
          </div>
          <div className="mt-3 grid gap-2.5 xl:grid-cols-3">
            <div className="grid min-w-0 gap-1.5 rounded-xl bg-card p-3">
              <ReportMetricCard
                label={text.billing.invoices30d}
                value={billingKpis.invoices_30d}
                icon={Wallet}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.billing.openReceivables}
                value={<span className="money">{formatMoneyMetric(billingKpis.outstanding_receivables_total, locale)}</span>}
                icon={Wallet}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.billing.paid14d}
                value={formatPercent(billingKpis.paid_within_14d_rate_pct, text.noBaseline)}
                icon={Activity}
                borderless
                connector
                hideIcon
              />
            </div>
            <div className="grid min-w-0 gap-1.5 rounded-xl bg-card p-3">
              <ReportMetricCard
                label={text.billing.dunningShare}
                value={formatPercent(billingKpis.dunning_rate_pct, text.noBaseline)}
                icon={BarChart3}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.billing.avgServiceToInvoice}
                value={formatDays(billingKpis.avg_service_to_invoice_days, text.noBaseline, lang)}
                icon={CalendarDays}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.billing.selfPayShare}
                value={formatPercent(billingKpis.self_pay_share_pct, text.noBaseline)}
                icon={Globe2}
                borderless
                connector
                hideIcon
              />
            </div>
            <div className="grid min-w-0 gap-1.5 rounded-xl bg-card p-3">
              <ReportMetricCard
                label={text.billing.averageInvoiceGross}
                value={<span className="money">{formatMoneyMetric(billingKpis.avg_invoice_gross, locale)}</span>}
                icon={Wallet}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.billing.overdueInvoices}
                value={billingKpis.overdue_invoice_count}
                icon={CalendarDays}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.billing.costPassthroughShare}
                value={formatPercent(billingKpis.cost_passthrough_share_pct, text.noBaseline)}
                icon={BarChart3}
                borderless
                connector
                hideIcon
              />
            </div>
          </div>
        </section>
      ) : null}

      {showSales && salesKpis ? (
        <section className={REPORT_PANEL_CLASS}>
          <div className="flex flex-wrap items-start justify-between gap-2 sm:gap-4">
            <div className="min-w-0">
              <h2 className={tokens.text.sectionTitle}>
                <SectionHeading icon={BarChart3}>{text.sales.title}</SectionHeading>
              </h2>
            </div>
            <Badge variant="secondary" className="h-auto max-w-full whitespace-normal text-left">
              {text.sales.leadCountries(salesKpis.active_lead_country_count)}
            </Badge>
          </div>
          <div className="mt-3 grid items-start gap-3 xl:grid-cols-[minmax(0,1fr)_minmax(280px,0.65fr)]">
            <div className="grid min-w-0 gap-1 rounded-xl bg-card p-2.5">
              <ReportMetricCard
                label={text.sales.newLeads30d}
                value={salesKpis.new_leads_30d}
                icon={Activity}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.sales.qualified30d}
                value={salesKpis.qualified_leads_30d}
                icon={Rows3}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.sales.converted30d}
                value={salesKpis.converted_leads_30d}
                icon={Wallet}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.sales.leadToPatient}
                value={formatPercent(salesKpis.lead_to_patient_conversion_rate_pct, text.noBaseline)}
                icon={BarChart3}
                borderless
                connector
                hideIcon
              />
              <ReportMetricCard
                label={text.sales.newPartnerClinicsQuarter}
                value={salesKpis.new_partner_clinics_90d}
                icon={Building2}
                borderless
                connector
                hideIcon
              />
            </div>
            <article className="relative min-w-0 overflow-hidden rounded-xl bg-card px-3 py-2.5 sm:px-4">
              <div className="relative flex flex-wrap items-center justify-between gap-2">
                <h3 className="min-w-0">
                  <SectionHeading icon={Globe2}>{text.sales.topLeadCountries90d}</SectionHeading>
                </h3>
                <Badge variant="outline" className="shrink-0 rounded-full bg-card/70">
                  {salesKpis.top_countries.length}
                </Badge>
              </div>
              {salesKpis.top_countries.length > 0 ? (() => {
                const maxLeadCount = Math.max(
                  ...salesKpis.top_countries.map((item) => item.lead_count),
                  1,
                );

                return (
                  <div className="relative mt-2.5 space-y-2.5">
                    {salesKpis.top_countries.map((item) => {
                      const countryLabel = leadCountryLabel(item, lang, text.sales.countryNotSpecified);
                      const barWidthPct = Math.max(
                        6,
                        Math.round((item.lead_count / maxLeadCount) * 100),
                      );

                      return (
                        <div
                          key={`${item.country ?? item.label ?? "unspecified"}-${item.lead_count}`}
                          className="min-w-0 space-y-1"
                          data-testid="lead-country-bar"
                        >
                          <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                            <span
                              className="min-w-0 break-words text-xs text-muted-foreground"
                              title={countryLabel}
                            >
                              {countryLabel}
                            </span>
                            <span className="shrink-0 text-xs font-semibold tabular-nums text-foreground">
                              {item.lead_count}
                            </span>
                          </div>
                          <div className="h-2 w-full overflow-hidden rounded-full bg-muted/60">
                            <div
                              className="h-full rounded-full bg-[var(--brand)]/70"
                              style={{ width: `${barWidthPct}%` }}
                            />
                          </div>
                        </div>
                      );
                    })}
                  </div>
                );
              })() : (
                <p className="relative mt-2.5 text-sm text-muted-foreground">
                  {text.sales.noLeadGeographyYet}
                </p>
              )}
            </article>
          </div>
        </section>
      ) : null}
    </>
  );
});
