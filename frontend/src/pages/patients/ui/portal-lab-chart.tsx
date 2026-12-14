import {
  CartesianGrid,
  Line,
  LineChart,
  ReferenceArea,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";

import { portalLocale, portalText, type PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  computeLabYAxisGeometry,
  isAbnormalLabFlag,
  type PortalLabAnalyteSeries,
  type PortalLabChartPoint,
} from "../model/portal-lab-results-model";

type PortalLabChartProps = {
  series: PortalLabAnalyteSeries;
  lang: PortalLang;
  compact?: boolean;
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

export function PortalLabChart({ series, lang, compact = false }: PortalLabChartProps) {
  const geometry = computeLabYAxisGeometry(series);
  const locale = portalLocale(lang);
  const numberFormatter = new Intl.NumberFormat(locale, { maximumFractionDigits: 2 });
  const fmt = (value: number) => numberFormatter.format(value);

  const labels = portalText(lang, {
    ru: {
      level: "Уровень",
      time: "Время",
      reference: "Референс",
      measurements: (n: number) => `${n} изм.`,
      value: "Результат",
      normalZone: "Норма (референс)",
    },
    de: {
      level: "Wert",
      time: "Zeit",
      reference: "Referenz",
      measurements: (n: number) => `${n} Mess.`,
      value: "Ergebnis",
      normalZone: "Referenzbereich",
    },
    en: {
      level: "Level",
      time: "Time",
      reference: "Reference",
      measurements: (n: number) => `${n} pts`,
      value: "Result",
      normalZone: "Reference range",
    },
    es: {
      level: "Nivel",
      time: "Tiempo",
      reference: "Referencia",
      measurements: (n: number) => `${n} med.`,
      value: "Resultado",
      normalZone: "Rango de referencia",
    },
  });

  const pointByKey = new Map(series.points.map((pt) => [pt.xKey, pt]));
  const latestAbnormal = isAbnormalLabFlag(series.latestPoint.abnormalFlag);
  const latestNormal = series.latestPoint.abnormalFlag === "normal";
  const hasRefBand = geometry.refBandLow !== null && geometry.refBandHigh !== null;

  return (
    <figure
      data-testid="portal-lab-xy-chart"
      className={cn(
        "min-w-0 rounded-xl border border-border/60 bg-background",
        compact ? "p-2.5" : "p-3 sm:p-3.5",
      )}
    >
      <figcaption className="flex flex-wrap items-center justify-between gap-2 border-b border-border/40 pb-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
            <span className="text-sm font-semibold text-foreground [overflow-wrap:anywhere]">
              {series.analyteName}
            </span>
            <span className="rounded-full border border-border/70 bg-muted/40 px-2 py-0.5 text-[11px] font-medium text-muted-foreground">
              {series.categoryLabel}
            </span>
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
            {series.referenceText ? (
              <span className="inline-flex items-center gap-1.5">
                <span
                  aria-hidden="true"
                  className="inline-block h-2.5 w-3.5 rounded-xs border border-emerald-500/60 bg-emerald-500/20"
                />
                <span>
                  {labels.reference}: <span className="font-mono font-medium text-emerald-700 dark:text-emerald-400">{series.referenceText}{series.unit && !series.referenceText.includes(series.unit) ? ` ${series.unit}` : ""}</span>
                </span>
              </span>
            ) : null}
            <span>{labels.measurements(series.points.length)}</span>
          </div>
        </div>
        <div className="shrink-0 text-right">
          <p
            className={cn(
              "font-mono text-base font-bold tabular-nums",
              latestNormal
                ? "text-emerald-700 dark:text-emerald-400"
                : latestAbnormal
                  ? "text-rose-700 dark:text-rose-400"
                  : "text-foreground",
            )}
          >
            {series.latestPoint.displayValue}
          </p>
          <p className="text-[11px] tabular-nums text-muted-foreground">
            {series.latestPoint.dateLabel}
          </p>
        </div>
      </figcaption>

      <div className={cn("mt-2 min-w-0 touch-pan-y", compact ? "h-44" : "h-52 sm:h-56")}>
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
              tickFormatter={(val: number) => fmt(val)}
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
      </div>
    </figure>
  );
}
