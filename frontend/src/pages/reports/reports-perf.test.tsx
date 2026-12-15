import fs from "node:fs";
import path from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { runWithFinally } from "./model/async-helpers";
import {
  formatChange,
  formatDays,
  formatHours,
  formatPercent,
  formatRating,
} from "./model/report-model";
import {
  REPORTS_PAGE_INITIAL_STATE,
  reportsPageReducer,
} from "./model/reports-page-helpers";
import { BreakfastEditor } from "./hotels/breakfast-editor";
import HotelCharts from "./hotels/hotel-charts";
import { HotelTable } from "./hotels/hotel-table";
import {
  emptyBreakfast,
  groupHotels,
  hasActiveHotelDirtyRows,
  hotelBreakfastDirtyKey,
  hotelRoomDirtyKey,
  monthlyCosts,
  summarizeStays,
  type HotelStay,
} from "./hotels/model";
import { ReportsClinicServiceSections } from "./ui/sections/reports-clinic-service-sections";
import { ReportsForecastSection } from "./ui/sections/reports-forecast-section";
import { ReportsGeographyDoctorsSection } from "./ui/sections/reports-geography-doctors-section";
import { ReportsKpiSections } from "./ui/sections/reports-kpi-sections";
import { ReportsProvidersSection } from "./ui/sections/reports-providers-section";

function walkNonTestSourceFiles(rootDir: string): string[] {
  const results: string[] = [];
  for (const entry of fs.readdirSync(rootDir, { withFileTypes: true })) {
    const full = path.join(rootDir, entry.name);
    if (entry.isDirectory()) {
      results.push(...walkNonTestSourceFiles(full));
    } else if (
      (entry.name.endsWith(".ts") || entry.name.endsWith(".tsx")) &&
      !entry.name.includes(".test.") &&
      !entry.name.endsWith(".d.ts")
    ) {
      results.push(full);
    }
  }
  return results;
}

function syntheticStay(overrides: Partial<HotelStay> = {}): HotelStay {
  return {
    ...emptyBreakfast,
    id: "stay-1",
    source: "service",
    task_id: null,
    patient_id: "pat-1",
    patient_name: "Synthetic Patient",
    patient_number: "P-100",
    booking_reference: "BOOK-100",
    provider_id: "hotel-1",
    hotel_name: "Synthetic Hotel",
    city: "Berlin",
    status: "completed",
    check_in: "2026-04-10",
    check_out: "2026-04-12",
    room_count: 1,
    details_updated_at: null,
    currency: "EUR",
    actual_cost: "240.00",
    cost_estimate: "260.00",
    posted_cost: "0.00",
    posted_count: 0,
    direct_paid: "0.00",
    company_paid: "240.00",
    provider_due: "0.00",
    pending_cost: "0.00",
    pending_count: 0,
    ...overrides,
  };
}

describe("reports Wave 3 React & rendering optimizations", () => {
  it("runs runWithFinally deterministically on resolve and reject", async () => {
    let cleaned = 0;
    const result = await runWithFinally(
      async () => 123,
      () => {
        cleaned += 1;
      },
    );
    expect(result).toBe(123);
    expect(cleaned).toBe(1);

    await expect(
      runWithFinally(
        async () => {
          throw new Error("export-failed");
        },
        () => {
          cleaned += 1;
        },
      ),
    ).rejects.toThrow("export-failed");
    expect(cleaned).toBe(2);
  });

  it("wraps analytics sections, hotel charts, and hotel table in React.memo", () => {
    const memoSymbol = Symbol.for("react.memo");
    for (const component of [
      ReportsKpiSections,
      ReportsForecastSection,
      ReportsClinicServiceSections,
      ReportsProvidersSection,
      ReportsGeographyDoctorsSection,
      HotelCharts,
      HotelTable,
    ]) {
      expect((component as { $$typeof?: symbol }).$$typeof).toBe(memoSymbol);
    }
  });

  it("dynamically imports recharts and keeps heavy sheets/sections lazy-loaded", () => {
    const barrelSource = fs.readFileSync(path.resolve(__dirname, "index.ts"), "utf8");
    expect(barrelSource).toContain("ReportsPage");
    expect(barrelSource).not.toMatch(/HotelCharts|CreateHotelSheet|ReportsDetailSheet/);

    const sourceFiles = walkNonTestSourceFiles(__dirname);
    for (const filePath of sourceFiles) {
      const content = fs.readFileSync(filePath, "utf8");
      const staticRechartsImport = /^import\s+(?!type\b)[^\n]*["'](?:recharts|@\/lib\/chart-components)["']/m;
      expect(
        staticRechartsImport.test(content),
        `Unexpected static value import of recharts in ${path.relative(__dirname, filePath)}`,
      ).toBe(false);

      const staticCreateHotelSheet = /^import\s+(?!type\b)[^\n]*["'][^"']*create-hotel-sheet["']/m;
      expect(
        staticCreateHotelSheet.test(content),
        `Unexpected static value import of create-hotel-sheet in ${path.relative(__dirname, filePath)}`,
      ).toBe(false);

      const newIntlNumberFormat = /\bnew\s+Intl\.NumberFormat\b/;
      expect(
        newIntlNumberFormat.test(content),
        `Expected cachedNumberFormat instead of new Intl.NumberFormat in ${path.relative(__dirname, filePath)}`,
      ).toBe(false);
    }

    const hotelChartsSource = fs.readFileSync(
      path.resolve(__dirname, "hotels/hotel-charts.tsx"),
      "utf8",
    );
    expect(hotelChartsSource).toContain('import("@/lib/chart-components")');
  });

  it("does not mount closed BreakfastEditor dialog form markup", () => {
    const html = renderToStaticMarkup(
      <BreakfastEditor
        stay={syntheticStay({ breakfast_mode: "included", breakfast_count: 2 })}
        lang="de"
        editable
        onSaved={vi.fn()}
        onDirty={vi.fn()}
      />,
    );

    expect(html).toContain("<button");
    expect(html).not.toContain("<form");
    expect(html).not.toContain("<textarea");
  });

  it("preserves localized number formatting via cachedNumberFormat", () => {
    expect(formatRating(4.65)).toBe("4,7/5");
    expect(formatPercent(87.5)).toBe("87,5 %");
    expect(formatHours(12.4, "-", "de")).toBe("12,4 Std.");
    expect(formatHours(12.4, "-", "ru")).toBe("12,4 ч");
    expect(formatDays(3.5, "-", "de")).toBe("3,5 Tage");
    expect(formatChange(5.2)).toBe("+5,2 %");
  });

  it("aggregates large multi-hotel and multi-month stays linearly and accurately", () => {
    const stays: HotelStay[] = [];
    for (let month = 1; month <= 12; month += 1) {
      const mm = String(month).padStart(2, "0");
      for (let i = 0; i < 40; i += 1) {
        const hotelIdx = i % 8;
        stays.push(
          syntheticStay({
            id: `stay-${month}-${i}`,
            provider_id: `hotel-${hotelIdx}`,
            hotel_name: `Hotel ${hotelIdx}`,
            patient_id: `pat-${i % 25}`,
            check_in: `2026-${mm}-10`,
            check_out: `2026-${mm}-12`,
            room_count: 1,
            actual_cost: "100.00",
            company_paid: "100.00",
          }),
        );
      }
    }

    const summary = summarizeStays(stays, "2026-12-31");
    const grouped = groupHotels(stays, "2026-12-31");
    const months = monthlyCosts(stays, "2026-01-01", "2026-12-31");

    expect(summary.bookings).toBe(480);
    expect(summary.patients).toBe(25);
    expect(summary.total).toBe(4800000n);
    expect(grouped).toHaveLength(8);
    expect(grouped.reduce((sum, hotel) => sum + hotel.total, 0n)).toBe(summary.total);
    expect(months).toHaveLength(12);
    expect(months.reduce((sum, row) => sum + row.actual, 0n)).toBe(summary.total);
    expect(months.every((row) => row.bookings === 40 && row.known === 40)).toBe(true);
  });

  it("tracks fallback error flags in reportsPageReducer so language switches avoid refetches", () => {
    const failedWorkspace = reportsPageReducer(REPORTS_PAGE_INITIAL_STATE, {
      type: "load-error",
      message: "",
      fallback: true,
    });
    expect(failedWorkspace.errorFallback).toBe(true);
    expect(failedWorkspace.loading).toBe(false);

    const failedTaxonomy = reportsPageReducer(failedWorkspace, {
      type: "taxonomy-load-error",
      message: "",
      fallback: true,
    });
    expect(failedTaxonomy.taxonomyErrorFallback).toBe(true);
    expect(failedTaxonomy.taxonomyLoading).toBe(false);

    const sameFilter = reportsPageReducer(failedTaxonomy, {
      type: "set-taxonomy-filter",
      value: "",
    });
    expect(sameFilter).toBe(failedTaxonomy);
  });

  it("prunes stale versioned room and breakfast dirty keys when stays update or disappear", () => {
    const stayA = syntheticStay({ id: "stay-a", room_count: 1, breakfast_mode: "unknown" });
    const stayB = syntheticStay({ id: "stay-b", room_count: 2, breakfast_mode: "included" });
    const staleRoomKey = hotelRoomDirtyKey(stayA);
    const staleBreakfastKey = hotelBreakfastDirtyKey(stayA);
    const activeRoomKey = hotelRoomDirtyKey(stayB);

    const dirtyRows = new Set([staleRoomKey, staleBreakfastKey]);
    expect(hasActiveHotelDirtyRows(dirtyRows, "hotel-1", [stayA, stayB])).toBe(true);

    // Server refresh updates stayA (remounting editors clean) -> stale keys no longer count as dirty
    const refreshedStayA = syntheticStay({
      id: "stay-a",
      room_count: 3,
      breakfast_mode: "included",
    });
    expect(hasActiveHotelDirtyRows(dirtyRows, "hotel-1", [refreshedStayA, stayB])).toBe(false);

    // Server refresh removes stayA -> stale keys no longer count as dirty
    expect(hasActiveHotelDirtyRows(dirtyRows, "hotel-1", [stayB])).toBe(false);

    // Unchanged stayB or provider-level editors remain dirty
    expect(
      hasActiveHotelDirtyRows(new Set([staleRoomKey, activeRoomKey]), "hotel-1", [
        refreshedStayA,
        stayB,
      ]),
    ).toBe(true);
    expect(
      hasActiveHotelDirtyRows(new Set(["hotel-breakfast-terms:hotel-1"]), "hotel-1", [stayB]),
    ).toBe(true);
    expect(
      hasActiveHotelDirtyRows(new Set(["documents:hotel-1"]), "hotel-1", [stayB]),
    ).toBe(true);
    expect(
      hasActiveHotelDirtyRows(new Set(["documents:hotel-other"]), "hotel-1", [stayB]),
    ).toBe(false);
  });
});
