import { Suspense, lazy, useState } from "react";
import { Activity, Plus, Settings2 } from "lucide-react";

import { appDateKeyOf, formatAppDateTime } from "@/lib/app-time-zone";
import { Button } from "@/components/ui/button";
import { portalText, usePortalLang } from "@/lib/portal-i18n";
import { PortalSection as Section } from "./portal-page-layout";
import { VitalEntriesDialog, VitalWidgetsDialog } from "./portal-vitals-dialogs";
import { OWN_SERIES, glucoseIn, glucoseUnitLabel, saveGlucoseUnit, savedGlucoseUnit, vitalMetrics, type GlucoseUnit, type OwnMeasurements, type VitalMetricId } from "./portal-vitals-model";
import type { PortalVitalsChartRow, PortalVitalsTrendsChartProps } from "./portal-vitals-trends-chart";

const LazyPortalVitalsTrendsChart = lazy(async () => {
  const [{ PortalVitalsTrendsChart }, recharts] = await Promise.all([
    import("./portal-vitals-trends-chart"),
    import("@/lib/chart-components"),
  ]);
  function BoundPortalVitalsTrendsChart(props: Omit<PortalVitalsTrendsChartProps, "recharts">) {
    return <PortalVitalsTrendsChart {...props} recharts={recharts} />;
  }
  return { default: BoundPortalVitalsTrendsChart };
});

const DE_NUMBER_FORMAT = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 2 });
const RU_NUMBER_FORMAT = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 2 });

export type PortalVitalPoint = {
  measured_at: string;
  weight_kg: number | string | null;
  bmi: number | string | null;
  bp_systolic: number | null;
  bp_diastolic: number | null;
  heart_rate: number | null;
  temperature_c: number | string | null;
  oxygen_saturation: number | null;
};

function day(value: string): string {
  const key = appDateKeyOf(value);
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key);
  return match ? `${match[3]}.${match[2]}.${match[1]}` : value;
}

function shortDay(value: string): string {
  const key = appDateKeyOf(value);
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key);
  return match ? `${match[3]}.${match[2]}` : value;
}

function num(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : null;
}

/**
 * The measurements over time. With `own` the patient picks the widgets and adds
 * own values to them; without it (a closed cabinet) only what the clinic
 * measured is shown.
 */
export function PortalVitalsTrends({ points, own = null, onOwnChanged }: {
  points: PortalVitalPoint[];
  own?: OwnMeasurements | null;
  onOwnChanged?: () => Promise<void>;
}) {
  const { portalLang } = usePortalLang();
  const [entriesOf, setEntriesOf] = useState<VitalMetricId | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [glucoseUnit, setGlucoseUnit] = useState<GlucoseUnit>(() => savedGlucoseUnit(portalLang));
  if (points.length === 0 && !own) return null;
  const de = portalLang === "de";
  const copy = portalText(portalLang, {
    de: { title: "Verlauf der Messwerte", choose: "Messwerte", add: "Wert hinzufügen", empty: "Noch keine Werte" },
    ru: { title: "Динамика показателей", choose: "Показатели", add: "Добавить значение", empty: "Значений пока нет" },
    en: { title: "Measurements over time", choose: "Measurements", add: "Add a value", empty: "No values yet" },
    es: { title: "Evolución de las mediciones", choose: "Mediciones", add: "Añadir un valor", empty: "Aún no hay valores" },
  });
  const allMetrics = vitalMetrics(portalLang, glucoseUnit);
  const measured = [
    ...points.map((point) => ({
      measured_at: point.measured_at,
      values: {
        weight_kg: num(point.weight_kg),
        bmi: num(point.bmi),
        bp_systolic: num(point.bp_systolic),
        bp_diastolic: num(point.bp_diastolic),
        heart_rate: num(point.heart_rate),
        temperature_c: num(point.temperature_c),
        oxygen_saturation: num(point.oxygen_saturation),
      } as Record<string, number | null>,
    })),
    ...(own?.entries ?? []).map((entry) => {
      const [main, second] = OWN_SERIES[entry.metric];
      return {
        measured_at: entry.measured_at,
        values: { [main]: entry.metric === "glucose" ? glucoseIn(glucoseUnit, entry.value) : entry.value, ...(second ? { [second]: entry.value_secondary } : {}) } as Record<string, number | null>,
      };
    }),
  ].sort((left, right) => Date.parse(left.measured_at) - Date.parse(right.measured_at));
  const dayCounts = new Map<string, number>();
  for (const point of measured) {
    const label = day(point.measured_at);
    dayCounts.set(label, (dayCounts.get(label) ?? 0) + 1);
  }
  const rows: PortalVitalsChartRow[] = measured.map((point, index) => {
    const date = day(point.measured_at);
    const hasDuplicateDay = (dayCounts.get(date) ?? 0) > 1;
    return {
      ...point.values,
      xKey: `${point.measured_at}-${index}`,
      date,
      compactDate: shortDay(point.measured_at),
      tooltipLabel: hasDuplicateDay ? formatAppDateTime(point.measured_at) || date : date,
    };
  });
  const rowByKey = new Map(rows.map((row) => [row.xKey, row]));
  const shown = own
    ? own.widgets.flatMap((id) => allMetrics.find((metric) => metric.id === id) ?? [])
    : allMetrics;
  const charts = shown
    .map((metric) => ({
      metric,
      data: rows.filter((row) => metric.series.some((series) => typeof row[series.key] === "number")),
    }))
    .filter((chart) => own !== null || chart.data.length > 0);
  if (charts.length === 0 && !own) return null;
  const formatter = de ? DE_NUMBER_FORMAT : RU_NUMBER_FORMAT;
  const format = (value: number) => formatter.format(value);
  const lastGlucose = own?.entries.find((entry) => entry.metric === "glucose") ?? null;
  const otherUnit: GlucoseUnit = glucoseUnit === "mmol" ? "mgdl" : "mmol";
  const openMetric = allMetrics.find((metric) => metric.id === entriesOf) ?? null;

  return (
    <>
    <Section
      icon={Activity}
      title={copy.title}
      data-testid="portal-vitals-trends"
      accessory={own ? (
        <Button type="button" variant="outline" size="sm" className="min-h-10 sm:min-h-8 pointer-coarse:min-h-11" onClick={() => setChoosing(true)}>
          <Settings2 />{copy.choose}
        </Button>
      ) : undefined}
    >
      <div className="grid gap-2.5 sm:grid-cols-2 sm:gap-3 xl:grid-cols-4">
        {charts.map(({ metric, data }) => {
          const last = data.at(-1) ?? null;
          const latest = metric.series
            .map((series) => last?.[series.key])
            .filter((value): value is number => typeof value === "number")
            .map(format)
            .join("/");
          return (
            <figure key={metric.id} data-testid={`portal-vitals-${metric.id}`} className="min-w-0 rounded-lg border border-border/50 bg-background px-3 py-2">
              <figcaption className="flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="text-xs font-medium text-muted-foreground">{metric.title}</span>
                <span className="text-xs text-muted-foreground">{last?.date}</span>
              </figcaption>
              <div className="flex items-start justify-between gap-2">
              <p className="mt-0.5 text-base font-semibold tracking-normal text-foreground [font-variant-numeric:normal] [word-spacing:normal] sm:text-lg">
                {last ? latest : <span className="text-sm font-normal text-muted-foreground">{copy.empty}</span>}
                {last && metric.unit ? <span className="ml-1 text-xs font-normal text-muted-foreground">{metric.unit}</span> : null}
                {metric.id === "glucose" && lastGlucose ? (
                  <span className="block text-xs font-normal text-muted-foreground">{format(glucoseIn(otherUnit, lastGlucose.value))} {glucoseUnitLabel(otherUnit, portalLang)}</span>
                ) : null}
              </p>
              {own && !metric.readOnly ? (
                <Button type="button" className="mt-1 size-8 shrink-0 p-0 pointer-coarse:size-11" aria-label={`${copy.add}: ${metric.title}`} title={copy.add} onClick={() => setEntriesOf(metric.id)}><Plus /></Button>
              ) : null}
              </div>
              {data.length > 1 ? (
                <div className="mt-1 h-32 min-w-0 touch-pan-y sm:h-28">
                  <Suspense fallback={<div className="h-full w-full rounded bg-muted/30" />}>
                    <LazyPortalVitalsTrendsChart
                      data={data}
                      series={metric.series}
                      unit={metric.unit}
                      rowByKey={rowByKey}
                      formatValue={format}
                    />
                  </Suspense>
                </div>
              ) : null}
              {last && metric.series.length > 1 ? (
                <p className="mt-1 flex flex-wrap gap-x-3 text-[11px] text-muted-foreground">
                  {metric.series.map((series) => (
                    <span key={series.key} className="inline-flex items-center gap-1.5">
                      <svg aria-hidden="true" width="18" height="6"><line x1="0" y1="3" x2="18" y2="3" stroke="currentColor" strokeWidth="2" strokeDasharray={series.dashed ? "5 4" : undefined} /></svg>
                      {series.label}
                    </span>
                  ))}
                </p>
              ) : null}
            </figure>
          );
        })}
      </div>
    </Section>
    {own && openMetric && onOwnChanged ? (
      <VitalEntriesDialog
        key={openMetric.id}
        metric={openMetric}
        entries={own.entries.filter((entry) => entry.metric === openMetric.id)}
        lang={portalLang}
        glucoseUnit={glucoseUnit}
        onGlucoseUnitChange={(unit) => {
          setGlucoseUnit(unit);
          saveGlucoseUnit(unit);
        }}
        format={format}
        onClose={() => setEntriesOf(null)}
        onChanged={onOwnChanged}
      />
    ) : null}
    {own && choosing && onOwnChanged ? (
      <VitalWidgetsDialog metrics={allMetrics} chosen={own.widgets} lang={portalLang} onClose={() => setChoosing(false)} onChanged={onOwnChanged} />
    ) : null}
    </>
  );
}
