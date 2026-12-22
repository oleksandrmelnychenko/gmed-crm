import type * as Recharts from "@/lib/chart-components";

export type PortalVitalsChartSeries = { key: string; label: string; dashed?: boolean };
export type PortalVitalsChartRow = {
  /** The moment of the measurement: the axis is time, not one step per value. */
  t: number;
  date: string;
  tooltipLabel: string;
  /** The measured values by series key. */
  [series: string]: string | number | null | undefined;
};

export type PortalVitalsTrendsChartProps = {
  recharts: typeof Recharts;
  data: PortalVitalsChartRow[];
  series: PortalVitalsChartSeries[];
  unit: string;
  formatDay: (time: number) => string;
  formatValue: (value: number) => string;
};

const DAY_MS = 86_400_000;

/** Days that carry a value, no two closer than a fifth of the axis: their labels do not overlap. */
export function dayTicks(times: number[]): number[] {
  if (times.length <= 1) return times;
  const first = times[0];
  const last = times[times.length - 1];
  const gap = (last - first) / 5;
  const ticks = [first];
  for (const time of times) {
    if (time - ticks[ticks.length - 1] >= gap && last - time >= gap) ticks.push(time);
  }
  if (last > first) ticks.push(last);
  return ticks;
}

export function PortalVitalsTrendsChart({
  recharts,
  data,
  series,
  unit,
  formatDay,
  formatValue,
}: PortalVitalsTrendsChartProps) {
  const first = data[0]?.t ?? 0;
  const last = data.at(-1)?.t ?? first;
  const { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } = recharts;
  return (
    <ResponsiveContainer width="100%" height="100%">
      <LineChart data={data} margin={{ top: 6, right: 8, bottom: 0, left: 0 }} accessibilityLayer>
        <CartesianGrid stroke="var(--border)" strokeOpacity={0.5} vertical={false} />
        <XAxis
          dataKey="t"
          type="number"
          scale="time"
          domain={first === last ? [first - DAY_MS, last + DAY_MS] : [first, last]}
          ticks={dayTicks(data.map((row) => row.t))}
          tickFormatter={(time: number) => formatDay(time)}
          tick={{ fontSize: 10, fill: "var(--muted-foreground)" }}
          tickLine={false}
          axisLine={false}
          interval="preserveStartEnd"
          padding={{ left: 8, right: 8 }}
          minTickGap={24}
        />
        <YAxis
          width={34}
          domain={["auto", "auto"]}
          tick={{ fontSize: 10, fill: "var(--muted-foreground)" }}
          tickLine={false}
          axisLine={false}
          tickFormatter={(value: number) => formatValue(value)}
        />
        <Tooltip
          allowEscapeViewBox={{ x: false, y: false }}
          wrapperStyle={{ pointerEvents: "none", zIndex: 10 }}
          labelFormatter={(time, payload) => (payload?.[0]?.payload as PortalVitalsChartRow | undefined)?.tooltipLabel ?? formatDay(Number(time))}
          formatter={(value, name) => [`${formatValue(Number(value))}${unit ? ` ${unit}` : ""}`, name]}
          contentStyle={{
            fontSize: 11,
            padding: "4px 8px",
            borderRadius: 8,
            background: "var(--card)",
            borderColor: "var(--border)",
            color: "var(--foreground)",
          }}
        />
        {series.map((item) => (
          <Line
            key={item.key}
            type="monotone"
            dataKey={item.key}
            name={item.label}
            stroke="var(--foreground)"
            strokeWidth={2}
            strokeDasharray={item.dashed ? "5 4" : undefined}
            dot={{ r: 3, fill: "var(--foreground)", stroke: "var(--background)", strokeWidth: 2 }}
            activeDot={{ r: 5 }}
            connectNulls
            isAnimationActive={false}
          />
        ))}
      </LineChart>
    </ResponsiveContainer>
  );
}
