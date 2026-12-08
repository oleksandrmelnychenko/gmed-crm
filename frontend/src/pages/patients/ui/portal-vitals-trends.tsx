import { Activity } from "lucide-react";
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";

import { appDateKeyOf, formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { PortalSection as Section } from "./portal-page-layout";

/** One measurement as `GET /me/clinical` sends it in `vitals_history` (oldest first). */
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

type Series = { key: string; label: string; dashed?: boolean };
type Metric = { id: string; title: string; unit: string; series: Series[] };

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
 * How the patient's measurements changed over time (owner 2026-11-28): one
 * small line chart per measure, each on its own scale. A measure with a single
 * value shows the value alone; one never measured is left out.
 */
export function PortalVitalsTrends({ points }: { points: PortalVitalPoint[] }) {
  const { lang } = useLang();
  const de = lang === "de";
  const metrics: Metric[] = [
    { id: "weight", title: de ? "Gewicht" : "Вес", unit: de ? "kg" : "кг", series: [{ key: "weight_kg", label: de ? "Gewicht" : "Вес" }] },
    {
      id: "bp",
      title: de ? "Blutdruck" : "Давление",
      unit: de ? "mmHg" : "мм рт. ст.",
      series: [
        { key: "bp_systolic", label: de ? "systolisch" : "систолическое" },
        { key: "bp_diastolic", label: de ? "diastolisch" : "диастолическое", dashed: true },
      ],
    },
    { id: "pulse", title: de ? "Puls" : "Пульс", unit: de ? "/min" : "уд/мин", series: [{ key: "heart_rate", label: de ? "Puls" : "Пульс" }] },
    { id: "bmi", title: de ? "BMI" : "ИМТ", unit: "", series: [{ key: "bmi", label: de ? "BMI" : "ИМТ" }] },
  ];
  const dayCounts = new Map<string, number>();
  for (const point of points) {
    const label = day(point.measured_at);
    dayCounts.set(label, (dayCounts.get(label) ?? 0) + 1);
  }
  const rows = points.map((point, index) => {
    const date = day(point.measured_at);
    const compactDate = shortDay(point.measured_at);
    const hasDuplicateDay = (dayCounts.get(date) ?? 0) > 1;
    const tooltipLabel = hasDuplicateDay ? formatAppDateTime(point.measured_at) || date : date;
    return {
      xKey: `${point.measured_at}-${index}`,
      date,
      compactDate,
      tooltipLabel,
      weight_kg: num(point.weight_kg),
      bmi: num(point.bmi),
      bp_systolic: num(point.bp_systolic),
      bp_diastolic: num(point.bp_diastolic),
      heart_rate: num(point.heart_rate),
    };
  });
  const rowByKey = new Map(rows.map((row) => [row.xKey, row]));
  const charts = metrics
    .map((metric) => ({
      metric,
      data: rows.filter((row) => metric.series.some((series) => row[series.key as keyof typeof row] !== null)),
    }))
    .filter((chart) => chart.data.length > 0);
  if (charts.length === 0) return null;
  const format = (value: number) => new Intl.NumberFormat(de ? "de-DE" : "ru-RU", { maximumFractionDigits: 1 }).format(value);

  return (
    <Section icon={Activity} title={de ? "Verlauf der Messwerte" : "Динамика показателей"} data-testid="portal-vitals-trends">
      <div className="grid gap-2.5 sm:grid-cols-2 sm:gap-3 xl:grid-cols-4">
        {charts.map(({ metric, data }) => {
          const last = data[data.length - 1];
          const latest = metric.series
            .map((series) => last[series.key as keyof typeof last])
            .filter((value): value is number => typeof value === "number")
            .map(format)
            .join("/");
          return (
            <figure key={metric.id} data-testid={`portal-vitals-${metric.id}`} className="min-w-0 rounded-lg border border-border/50 bg-background px-3 py-2">
              <figcaption className="flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="text-xs font-medium text-muted-foreground">{metric.title}</span>
                <span className="text-xs text-muted-foreground">{last.date}</span>
              </figcaption>
              <p className="mt-0.5 text-base font-semibold tracking-normal text-foreground [font-variant-numeric:normal] [word-spacing:normal] sm:text-lg">
                {latest}{metric.unit ? <span className="ml-1 text-xs font-normal text-muted-foreground">{metric.unit}</span> : null}
              </p>
              {data.length > 1 ? (
                <div className="mt-1 h-32 min-w-0 touch-pan-y sm:h-28">
                  <ResponsiveContainer width="100%" height="100%">
                    <LineChart data={data} margin={{ top: 6, right: 8, bottom: 0, left: 0 }} accessibilityLayer>
                      <CartesianGrid stroke="var(--border)" strokeOpacity={0.5} vertical={false} />
                      <XAxis
                        dataKey="xKey"
                        tickFormatter={(key: string) => rowByKey.get(key)?.compactDate ?? key}
                        tick={{ fontSize: 10, fill: "var(--muted-foreground)" }}
                        tickLine={false}
                        axisLine={false}
                        interval="preserveStartEnd"
                        padding={{ left: 8, right: 8 }}
                        minTickGap={24}
                      />
                      <YAxis width={34} domain={["auto", "auto"]} tick={{ fontSize: 10, fill: "var(--muted-foreground)" }} tickLine={false} axisLine={false} tickFormatter={(value: number) => format(value)} />
                      <Tooltip
                        allowEscapeViewBox={{ x: false, y: false }}
                        wrapperStyle={{ pointerEvents: "none", zIndex: 10 }}
                        labelFormatter={(key) => rowByKey.get(String(key))?.tooltipLabel ?? String(key)}
                        formatter={(value, name) => [`${format(Number(value))}${metric.unit ? ` ${metric.unit}` : ""}`, name]}
                        contentStyle={{ fontSize: 11, padding: "4px 8px", borderRadius: 8, background: "var(--card)", borderColor: "var(--border)", color: "var(--foreground)" }}
                      />
                      {metric.series.map((series) => (
                        <Line
                          key={series.key}
                          type="monotone"
                          dataKey={series.key}
                          name={series.label}
                          stroke="var(--foreground)"
                          strokeWidth={2}
                          strokeDasharray={series.dashed ? "5 4" : undefined}
                          dot={{ r: 3, fill: "var(--foreground)", stroke: "var(--background)", strokeWidth: 2 }}
                          activeDot={{ r: 5 }}
                          connectNulls
                          isAnimationActive={false}
                        />
                      ))}
                    </LineChart>
                  </ResponsiveContainer>
                </div>
              ) : null}
              {metric.series.length > 1 ? (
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
  );
}
