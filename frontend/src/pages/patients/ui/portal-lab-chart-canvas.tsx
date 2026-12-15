import type * as Recharts from "@/lib/chart-components";

import {
  isAbnormalLabFlag,
  type LabYAxisGeometry,
  type PortalLabAnalyteSeries,
  type PortalLabChartPoint,
} from "../model/portal-lab-results-model";

export type PortalLabChartCanvasLabels = {
  level: string;
  time: string;
  reference: string;
  value: string;
};

export type PortalLabChartCanvasProps = {
  recharts: typeof Recharts;
  series: PortalLabAnalyteSeries;
  geometry: LabYAxisGeometry;
  pointByKey: ReadonlyMap<string, PortalLabChartPoint>;
  hasRefBand: boolean;
  formatValue: (value: number) => string;
  labels: PortalLabChartCanvasLabels;
};

function pointDotColor(flag: string): string {
  if (flag === "normal") return "#059669";
  if (isAbnormalLabFlag(flag)) return "#e11d48";
  return "#64748b";
}

function LabStatusDot(props: {
  cx?: number;
  cy?: number;
  payload?: PortalLabChartPoint;
  active?: boolean;
}) {
  const { cx, cy, payload, active } = props;
  if (typeof cx !== "number" || typeof cy !== "number" || !payload) return null;
  const fill = pointDotColor(payload.abnormalFlag);
  return (
    <circle
      cx={cx}
      cy={cy}
      r={active ? 6 : 4.5}
      fill={fill}
      stroke="var(--card)"
      strokeWidth={2}
    />
  );
}

export function PortalLabChartCanvas({
  recharts,
  series,
  geometry,
  pointByKey,
  hasRefBand,
  formatValue,
  labels,
}: PortalLabChartCanvasProps) {
  const {
    CartesianGrid,
    Line,
    LineChart,
    ReferenceArea,
    ReferenceLine,
    ResponsiveContainer,
    Tooltip,
    XAxis,
    YAxis,
  } = recharts;
  return (
    <ResponsiveContainer width="100%" height="100%">
      <LineChart
        data={series.points}
        margin={{ top: 10, right: 16, bottom: 18, left: 6 }}
        accessibilityLayer
      >
        <CartesianGrid stroke="var(--border)" strokeOpacity={0.55} vertical={false} />
        {hasRefBand ? (
          <ReferenceArea
            y1={geometry.refBandLow!}
            y2={geometry.refBandHigh!}
            fill="#10b981"
            fillOpacity={0.16}
            stroke="#10b981"
            strokeOpacity={0.38}
            strokeDasharray="3 3"
            ifOverflow="extendDomain"
          />
        ) : null}
        {series.referenceLow !== null ? (
          <ReferenceLine
            y={series.referenceLow}
            stroke="#10b981"
            strokeWidth={1.25}
            strokeDasharray="4 3"
            ifOverflow="extendDomain"
          />
        ) : null}
        {series.referenceHigh !== null ? (
          <ReferenceLine
            y={series.referenceHigh}
            stroke="#10b981"
            strokeWidth={1.25}
            strokeDasharray="4 3"
            ifOverflow="extendDomain"
          />
        ) : null}
        <XAxis
          dataKey="xKey"
          tickFormatter={(key: string) => pointByKey.get(key)?.shortDateLabel ?? key}
          tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
          tickLine={false}
          axisLine={{ stroke: "var(--border)" }}
          padding={{ left: 20, right: 20 }}
          minTickGap={28}
          label={{
            value: labels.time,
            position: "insideBottom",
            offset: -10,
            fontSize: 10,
            fill: "var(--muted-foreground)",
          }}
        />
        <YAxis
          width={48}
          domain={[geometry.domainMin, geometry.domainMax]}
          tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
          tickLine={false}
          axisLine={{ stroke: "var(--border)" }}
          tickFormatter={(val: number) => formatValue(val)}
          label={{
            value: series.unit ? `${labels.level} (${series.unit})` : labels.level,
            angle: -90,
            position: "insideLeft",
            offset: 6,
            style: { textAnchor: "middle", fontSize: 10, fill: "var(--muted-foreground)" },
          }}
        />
        <Tooltip
          allowEscapeViewBox={{ x: false, y: false }}
          wrapperStyle={{ pointerEvents: "none", zIndex: 20 }}
          labelFormatter={(key) => {
            const pt = pointByKey.get(String(key));
            if (!pt) return String(key);
            return pt.laboratoryName ? `${pt.dateLabel} · ${pt.laboratoryName}` : pt.dateLabel;
          }}
          formatter={(_val, _name, item) => {
            const pt = item?.payload as PortalLabChartPoint | undefined;
            if (!pt) return ["", labels.value];
            const refSuffix = pt.referenceText ? ` (${labels.reference}: ${pt.referenceText})` : "";
            return [`${pt.displayValue}${refSuffix}`, labels.value];
          }}
          contentStyle={{
            fontSize: 12,
            padding: "6px 10px",
            borderRadius: 8,
            background: "var(--card)",
            borderColor: "var(--border)",
            color: "var(--foreground)",
          }}
        />
        <Line
          type="monotone"
          dataKey="value"
          name={labels.value}
          stroke="var(--foreground)"
          strokeWidth={2}
          dot={<LabStatusDot />}
          activeDot={<LabStatusDot active />}
          isAnimationActive={false}
        />
      </LineChart>
    </ResponsiveContainer>
  );
}
