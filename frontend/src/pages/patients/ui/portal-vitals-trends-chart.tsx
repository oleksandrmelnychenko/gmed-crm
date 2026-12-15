import type * as Recharts from "@/lib/chart-components";

export type PortalVitalsChartSeries = { key: string; label: string; dashed?: boolean };
export type PortalVitalsChartRow = {
  xKey: string;
  date: string;
  compactDate: string;
  tooltipLabel: string;
  weight_kg: number | null;
  bmi: number | null;
  bp_systolic: number | null;
  bp_diastolic: number | null;
  heart_rate: number | null;
};

export type PortalVitalsTrendsChartProps = {
  recharts: typeof Recharts;
  data: PortalVitalsChartRow[];
  series: PortalVitalsChartSeries[];
  unit: string;
  rowByKey: ReadonlyMap<string, PortalVitalsChartRow>;
  formatValue: (value: number) => string;
};

export function PortalVitalsTrendsChart({
  recharts,
  data,
  series,
  unit,
  rowByKey,
  formatValue,
}: PortalVitalsTrendsChartProps) {
  const { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } = recharts;
  return (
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
          labelFormatter={(key) => rowByKey.get(String(key))?.tooltipLabel ?? String(key)}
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
