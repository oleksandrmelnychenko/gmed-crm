import { Suspense, lazy } from "react";

import type { PortalVitalsTrendsChartProps } from "./portal-vitals-trends-chart";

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

/** The chart library loads only once a chart is drawn. */
export function VitalsChart(props: Omit<PortalVitalsTrendsChartProps, "recharts">) {
  return (
    <Suspense fallback={<div className="h-full w-full rounded bg-muted/30" />}>
      <LazyPortalVitalsTrendsChart {...props} />
    </Suspense>
  );
}
