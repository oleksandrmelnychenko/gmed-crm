import { labNameIn } from "../model/lab-names";
import { Suspense, lazy } from "react";

import { cachedNumberFormat } from "@/lib/intl-cache";
import { portalLocale, portalText, type PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  computeLabYAxisGeometry,
  isAbnormalLabFlag,
  type PortalLabAnalyteSeries,
} from "../model/portal-lab-results-model";

import type { PortalLabChartCanvasProps } from "./portal-lab-chart-canvas";

const LazyPortalLabChartCanvas = lazy(async () => {
  const [{ PortalLabChartCanvas }, recharts] = await Promise.all([
    import("./portal-lab-chart-canvas"),
    import("@/lib/chart-components"),
  ]);
  function BoundPortalLabChartCanvas(props: Omit<PortalLabChartCanvasProps, "recharts">) {
    return <PortalLabChartCanvas {...props} recharts={recharts} />;
  }
  return { default: BoundPortalLabChartCanvas };
});

const LAB_NUMBER_FORMAT_OPTIONS: Intl.NumberFormatOptions = { maximumFractionDigits: 2 };

type PortalLabChartProps = {
  series: PortalLabAnalyteSeries;
  lang: PortalLang;
  compact?: boolean;
};

export function PortalLabChart(props: PortalLabChartProps) {
  const { series, lang } = props;
  const compact = props.compact ?? false;
  const geometry = computeLabYAxisGeometry(series);
  const numberFormatter = cachedNumberFormat(portalLocale(lang), LAB_NUMBER_FORMAT_OPTIONS);
  const formatValue = (value: number) => numberFormatter.format(value);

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
              {labNameIn(series.analyteName, lang) ?? series.analyteName}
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
        <Suspense fallback={<div className="h-full w-full rounded bg-muted/30" />}>
          <LazyPortalLabChartCanvas
            series={series}
            geometry={geometry}
            pointByKey={pointByKey}
            hasRefBand={hasRefBand}
            formatValue={formatValue}
            labels={labels}
          />
        </Suspense>
      </div>
    </figure>
  );
}
