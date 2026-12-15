import { memo, use } from "react";
import { ChartBar, ChartColumnStacked } from "lucide-react";
import type * as RechartsModule from "@/lib/chart-components";

import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";
import { cachedNumberFormat } from "@/lib/intl-cache";
import { formatMoneyAmount } from "@/lib/money";
import { rankingAxisTickLabel, trendAxisTickLabel } from "./model";

const CHART_TOOLTIP_WRAPPER_STYLE = { maxWidth: "calc(100% - 16px)", zIndex: 20, pointerEvents: "none" } as const;
const CHART_TOOLTIP_CONTENT_STYLE = { fontSize: "12px", borderRadius: "8px", padding: "6px 10px" } as const;
const ACTUAL_COST_COLOR = "var(--theme-chart-1, #f97316)";
const ESTIMATED_COST_COLOR = "var(--theme-chart-4, #fed7aa)";
const COMPACT_NUMBER_OPTIONS: Intl.NumberFormatOptions = { notation: "compact" };

let rechartsPromise: Promise<typeof RechartsModule> | null = null;
function loadRecharts() {
  if (!rechartsPromise) {
    rechartsPromise = import("@/lib/chart-components");
  }
  return rechartsPromise;
}

export type HotelMonthlyChartRow = {
  month: string;
  label: string;
  actual: number | null;
  estimated: number | null;
};

export type HotelRankingChartRow = {
  key: string;
  name: string;
  nights: number;
};

type HotelChartsProps = {
  panelClass: string;
  lang: Lang;
  currency: string;
  compactChart: boolean;
  singleYearPeriod: boolean;
  hasPricedStays: boolean;
  monthly: HotelMonthlyChartRow[];
  ranking: HotelRankingChartRow[];
  labels: {
    trend: string;
    actual: string;
    estimated: string;
    noMoney: string;
    ranking: string;
    nights: string;
  };
};

const HotelCharts = memo(function HotelCharts({
  panelClass,
  lang,
  currency,
  compactChart,
  singleYearPeriod,
  hasPricedStays,
  monthly,
  ranking,
  labels,
}: HotelChartsProps) {
  const { Bar, BarChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } = use(
    loadRecharts(),
  );
  const compactNumber = cachedNumberFormat(
    lang === "ru" ? "ru-RU" : "de-DE",
    COMPACT_NUMBER_OPTIONS,
  );

  return (
    <div className="grid gap-3 xl:grid-cols-[1.3fr_1fr]">
      <section className={`${panelClass} min-w-0 p-3`}>
        <h2 className="flex items-center gap-2.5 text-sm font-semibold">
          <SectionHeading icon={ChartColumnStacked}>{labels.trend}</SectionHeading>
        </h2>
        <div className="mt-2 flex flex-wrap gap-4 text-xs text-muted-foreground">
          <span>
            <i aria-hidden="true" className="mr-1.5 inline-block size-2 rounded-sm" style={{ backgroundColor: ACTUAL_COST_COLOR }} />
            {labels.actual}
          </span>
          <span>
            <i aria-hidden="true" className="mr-1.5 inline-block size-2 rounded-sm" style={{ backgroundColor: ESTIMATED_COST_COLOR }} />
            {labels.estimated}
          </span>
          <span>{currency}</span>
        </div>
        {hasPricedStays ? (
          <div className="mt-4 h-64 min-w-0 touch-pan-y" data-testid="hotel-trend">
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={monthly} margin={{ left: 0, right: compactChart ? 6 : 8, bottom: 0 }} accessibilityLayer>
                <CartesianGrid strokeDasharray="3 3" vertical={false} />
                <XAxis
                  dataKey="label"
                  interval="preserveStartEnd"
                  minTickGap={compactChart ? 28 : 24}
                  tickMargin={6}
                  tick={{ fontSize: compactChart ? 10 : 11 }}
                  tickLine={false}
                  axisLine={false}
                  tickFormatter={(value: string) => trendAxisTickLabel(value, compactChart, singleYearPeriod)}
                />
                <YAxis
                  width={compactChart ? 46 : 58}
                  tick={{ fontSize: compactChart ? 10 : 11 }}
                  tickLine={false}
                  axisLine={false}
                  tickFormatter={(value) => compactNumber.format(Number(value))}
                />
                <Tooltip
                  allowEscapeViewBox={{ x: false, y: false }}
                  wrapperStyle={CHART_TOOLTIP_WRAPPER_STYLE}
                  contentStyle={CHART_TOOLTIP_CONTENT_STYLE}
                  formatter={(value, name) => [
                    formatMoneyAmount(Number(value), currency),
                    name === "actual" ? labels.actual : labels.estimated,
                  ]}
                />
                <Bar dataKey="actual" stackId="cost" fill={ACTUAL_COST_COLOR} maxBarSize={36} isAnimationActive={false} />
                <Bar dataKey="estimated" stackId="cost" fill={ESTIMATED_COST_COLOR} radius={[4, 4, 0, 0]} maxBarSize={36} isAnimationActive={false} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        ) : (
          <p className="flex h-64 items-center justify-center text-sm text-muted-foreground">{labels.noMoney}</p>
        )}
      </section>
      <section className={`${panelClass} min-w-0 p-3`}>
        <h2 className="flex items-center gap-2.5 text-sm font-semibold">
          <SectionHeading icon={ChartBar}>{labels.ranking}</SectionHeading>
        </h2>
        <div className="mt-4 h-64 min-w-0 touch-pan-y" data-testid="hotel-ranking">
          <ResponsiveContainer width="100%" height="100%">
            <BarChart data={ranking} layout="vertical" margin={{ left: 0, right: compactChart ? 12 : 24 }} accessibilityLayer>
              <CartesianGrid strokeDasharray="3 3" horizontal={false} />
              <XAxis type="number" allowDecimals={false} tick={{ fontSize: compactChart ? 10 : 11 }} axisLine={false} tickLine={false} />
              <YAxis
                type="category"
                dataKey="name"
                width={compactChart ? 92 : 138}
                tick={{ fontSize: compactChart ? 10 : 11 }}
                tickLine={false}
                axisLine={false}
                tickFormatter={(value: string) => rankingAxisTickLabel(value, compactChart)}
              />
              <Tooltip
                allowEscapeViewBox={{ x: false, y: false }}
                wrapperStyle={CHART_TOOLTIP_WRAPPER_STYLE}
                contentStyle={CHART_TOOLTIP_CONTENT_STYLE}
                formatter={(value) => [value, labels.nights]}
              />
              <Bar dataKey="nights" fill="var(--theme-chart-3, #fdba74)" radius={[0, 4, 4, 0]} maxBarSize={24} isAnimationActive={false} />
            </BarChart>
          </ResponsiveContainer>
        </div>
      </section>
    </div>
  );
});

export default HotelCharts;
