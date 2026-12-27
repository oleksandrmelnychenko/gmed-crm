import { useState, type MouseEvent } from "react";
import { Activity, Plus, Settings2 } from "lucide-react";

import { appDateKeyOf, formatAppDateTime } from "@/lib/app-time-zone";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { portalText, usePortalLang } from "@/lib/portal-i18n";
import { PortalSection as Section } from "./portal-page-layout";
import { VitalsChart } from "./portal-vitals-lazy-chart";
import { VitalPeriods } from "./portal-vitals-periods";
import { VitalDetailDialog, VitalWidgetsDialog } from "./portal-vitals-dialogs";
import { OWN_SERIES, glucoseIn, glucoseUnitLabel, periodStart, saveGlucoseUnit, savedGlucoseUnit, vitalMetrics, type GlucoseUnit, type OwnMeasurements, type VitalHistoryRow, type VitalPeriod, type VitalMetricId } from "./portal-vitals-model";
import type { PortalVitalsChartRow } from "./portal-vitals-trends-chart";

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
  glucose_mmol?: number | null;
  steps?: number | null;
  sleep_hours?: number | null;
  waist_cm?: number | null;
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
export function PortalVitalsTrends({ points, own = null, onOwnChanged, staff }: {
  points: PortalVitalPoint[];
  own?: OwnMeasurements | null;
  onOwnChanged?: () => Promise<void>;
  /** Staff read what the patient entered at home; nothing is changed here. */
  staff?: { lang: "de" | "ru" };
}) {
  const portal = usePortalLang();
  const portalLang = staff?.lang ?? portal.portalLang;
  const [entriesOf, setEntriesOf] = useState<VitalMetricId | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [period, setPeriod] = useState<VitalPeriod>("all");
  const [openedAt] = useState(() => Date.now());
  const [glucoseUnit, setGlucoseUnit] = useState<GlucoseUnit>(() => savedGlucoseUnit(portalLang));
  if (points.length === 0 && !own) return null;
  const de = portalLang === "de";
  const copy = portalText(portalLang, {
    de: { title: "Verlauf der Messwerte", choose: "Messwerte", add: "Wert hinzufügen", empty: "Noch keine Werte", none: "Keine Werte im Zeitraum", since: "seit" },
    ru: { title: "Динамика показателей", choose: "Показатели", add: "Добавить значение", empty: "Значений пока нет", none: "Нет значений за период", since: "с" },
    en: { title: "Measurements over time", choose: "Measurements", add: "Add a value", empty: "No values yet", none: "No values in this period", since: "since" },
    es: { title: "Evolución de las mediciones", choose: "Mediciones", add: "Añadir un valor", empty: "Aún no hay valores", none: "Sin valores en el período", since: "desde" },
  });
  const allMetrics = vitalMetrics(portalLang, glucoseUnit);
  const sugar = (mmol: number | null) => mmol === null ? null : glucoseIn(glucoseUnit, mmol);
  const measured = [
    ...points.map((point) => ({
      own: null as OwnMeasurements["entries"][number] | null,
      measured_at: point.measured_at,
      values: {
        weight_kg: num(point.weight_kg),
        bmi: num(point.bmi),
        bp_systolic: num(point.bp_systolic),
        bp_diastolic: num(point.bp_diastolic),
        heart_rate: num(point.heart_rate),
        temperature_c: num(point.temperature_c),
        oxygen_saturation: num(point.oxygen_saturation),
        glucose: sugar(num(point.glucose_mmol)),
        steps: num(point.steps),
        sleep: num(point.sleep_hours),
        waist: num(point.waist_cm),
      } as Record<string, number | null>,
    })),
    ...(own?.entries ?? []).map((entry) => {
      const [main, second] = OWN_SERIES[entry.metric];
      return {
        own: entry,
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
  const rows: PortalVitalsChartRow[] = measured.map((point) => {
    const date = day(point.measured_at);
    const hasDuplicateDay = (dayCounts.get(date) ?? 0) > 1;
    return {
      ...point.values,
      t: Date.parse(point.measured_at),
      date,
      tooltipLabel: hasDuplicateDay ? formatAppDateTime(point.measured_at) || date : date,
    };
  });
  const shown = own
    ? own.widgets.flatMap((id) => allMetrics.find((metric) => metric.id === id) ?? [])
    : allMetrics;
  const from = periodStart(period, openedAt);
  const rowsOf = (metric: (typeof allMetrics)[number]) => rows.filter((row) => metric.series.some((series) => typeof row[series.key] === "number"));
  const charts = shown
    .map((metric) => {
      const all = rowsOf(metric);
      return { metric, all, data: all.filter((row) => row.t >= from) };
    })
    .filter((chart) => own !== null || chart.all.length > 0);
  if (charts.length === 0 && !own) return null;
  const formatter = de ? DE_NUMBER_FORMAT : RU_NUMBER_FORMAT;
  const format = (value: number) => formatter.format(value);
  const lastGlucose = [
    ...points.map((point) => ({ at: point.measured_at, value: num(point.glucose_mmol) })),
    ...(own?.entries ?? []).filter((entry) => entry.metric === "glucose").map((entry) => ({ at: entry.measured_at, value: entry.value })),
  ]
    .filter((item): item is { at: string; value: number } => item.value !== null)
    .sort((left, right) => Date.parse(right.at) - Date.parse(left.at))[0] ?? null;
  const otherUnit: GlucoseUnit = glucoseUnit === "mmol" ? "mgdl" : "mmol";
  const formatDay = (time: number) => shortDay(new Date(time).toISOString());
  const valueText = (metric: (typeof allMetrics)[number], row: PortalVitalsChartRow) => metric.series
    .map((series) => row[series.key])
    .filter((value): value is number => typeof value === "number")
    .map(format)
    .join("/");
  const signed = (value: number) => `${value > 0 ? "+" : value < 0 ? "−" : "±"}${format(Math.abs(value))}`;
  const history = (metric: (typeof allMetrics)[number]): VitalHistoryRow[] => measured
    .map((point, index) => ({ point, row: rows[index] }))
    .filter(({ row }) => metric.series.some((series) => typeof row[series.key] === "number"))
    .map(({ point, row }, index) => ({ key: point.own?.id ?? `clinic-${index}-${row.t}`, t: row.t, measuredAt: point.measured_at, text: valueText(metric, row), own: point.own }))
    .reverse();
  const openMetric = allMetrics.find((metric) => metric.id === entriesOf) ?? null;

  return (
    <>
    <Section
      icon={Activity}
      title={staff ? portalLang === "de" ? "Messwerte des Patienten" : "Измерения пациента" : copy.title}
      data-testid="portal-vitals-trends"
      accessory={(
        <div className="flex flex-wrap items-center justify-end gap-2">
        {staff ? <Badge variant="outline" className="rounded-full border-amber-300 bg-amber-50 text-amber-800">{portalLang === "de" ? "Vom Patienten angegeben" : "Со слов пациента"}</Badge> : null}
        <VitalPeriods lang={portalLang} value={period} onChange={setPeriod} />
        {own && !staff ? (
        <Button type="button" variant="outline" size="sm" className="min-h-10 sm:min-h-8 pointer-coarse:min-h-11" onClick={() => setChoosing(true)}>
          <Settings2 />{copy.choose}
        </Button>
        ) : null}
        </div>
      )}
    >
      <div className="grid gap-2.5 sm:grid-cols-2 sm:gap-3 xl:grid-cols-4">
        {charts.map(({ metric, data, all }) => {
          const last = data.at(-1) ?? all.at(-1) ?? null;
          const first = data[0];
          const change = data.length > 1 && last
            ? metric.series.map((series) => [last[series.key], first[series.key]]).filter((pair): pair is [number, number] => pair.every((value) => typeof value === "number")).map(([now, before]) => signed(now - before)).join("/")
            : "";
          const latest = last ? valueText(metric, last) : "";
          return (
            <figure key={metric.id} data-testid={`portal-vitals-${metric.id}`} className="min-w-0 cursor-pointer rounded-lg border border-border/50 bg-background px-3 py-2 transition-colors hover:border-border" onClick={(event: MouseEvent<HTMLElement>) => { if (!(event.target as HTMLElement).closest("button")) setEntriesOf(metric.id); }}>
              <figcaption className="flex flex-wrap items-baseline justify-between gap-x-3">
                <button type="button" className="text-left text-xs font-medium text-muted-foreground hover:text-foreground" onClick={() => setEntriesOf(metric.id)}>{metric.title}</button>
                <span className="text-xs text-muted-foreground">{last?.date}</span>
              </figcaption>
              <div className="flex items-start justify-between gap-2">
              <p className="mt-0.5 text-base font-semibold tracking-normal text-foreground [font-variant-numeric:normal] [word-spacing:normal] sm:text-lg">
                {last ? latest : <span className="text-sm font-normal text-muted-foreground">{copy.empty}</span>}
                {last && metric.unit ? <span className="ml-1 text-xs font-normal text-muted-foreground">{metric.unit}</span> : null}
                {metric.id === "glucose" && lastGlucose ? (
                  <span className="block text-xs font-normal text-muted-foreground">{format(glucoseIn(otherUnit, lastGlucose.value))} {glucoseUnitLabel(otherUnit, portalLang)}</span>
                ) : null}
                {change ? <span className="block text-xs font-normal text-muted-foreground">{change} {copy.since} {first.date}</span> : null}
              </p>
              {own && !staff && !metric.readOnly ? (
                <Button type="button" className="mt-1 size-8 shrink-0 p-0 pointer-coarse:size-11" aria-label={`${copy.add}: ${metric.title}`} title={copy.add} onClick={() => setEntriesOf(metric.id)}><Plus /></Button>
              ) : null}
              </div>
              {data.length > 0 ? (
                <div className="mt-1 h-32 min-w-0 touch-pan-y sm:h-28">
                  <VitalsChart data={data} series={metric.series} unit={metric.unit} formatDay={formatDay} formatValue={format} />
                </div>
              ) : last ? <p className="mt-1 text-xs text-muted-foreground">{copy.none}</p> : null}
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
    {openMetric ? (
      <VitalDetailDialog
        key={openMetric.id}
        metric={openMetric}
        history={history(openMetric).filter((row) => row.t >= from)}
        chart={(
          <VitalsChart data={rowsOf(openMetric).filter((row) => row.t >= from)} series={openMetric.series} unit={openMetric.unit} formatDay={formatDay} formatValue={format} />
        )}
        periods={<VitalPeriods lang={portalLang} value={period} onChange={setPeriod} />}
        canAdd={own !== null && !staff && !openMetric.readOnly}
        ownLabel={staff ? portalLang === "de" ? "Patient" : "Пациент" : undefined}
        lang={portalLang}
        glucoseUnit={glucoseUnit}
        onGlucoseUnitChange={(unit) => {
          setGlucoseUnit(unit);
          saveGlucoseUnit(unit);
        }}
        format={format}
        onClose={() => setEntriesOf(null)}
        onChanged={onOwnChanged ?? (async () => undefined)}
      />
    ) : null}
    {own && choosing && onOwnChanged ? (
      <VitalWidgetsDialog metrics={allMetrics} chosen={own.widgets} lang={portalLang} onClose={() => setChoosing(false)} onChanged={onOwnChanged} />
    ) : null}
    </>
  );
}
