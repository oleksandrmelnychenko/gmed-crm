import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { Tabs } from "@/components/ui/tabs";

import type { PatientTimelineItem } from "../../model/detail-model";
import { PatientTimelineTab } from "./patient-timeline-section";

const noop = () => undefined;

function renderTimeline(overrides: Partial<Parameters<typeof PatientTimelineTab>[0]> = {}) {
  const sampleItem: PatientTimelineItem = {
    entity_type: "order",
    entity_id: "ord-1",
    happened_at: "2026-04-10T09:00:00Z",
    status: "active",
    category: "medical",
    source: "system",
    title: "Cardiology intake",
    subtitle: "ORD-2026-001",
    actor_name: "Dr. Weber",
  };
  return renderToStaticMarkup(
    <Tabs value="timeline">
      <PatientTimelineTab
        l={(key) => key}
        commonSearch="Search"
        tabLoading={false}
        timeline={[sampleItem]}
        filteredTimeline={[sampleItem]}
        groupedTimeline={[{ key: "2026-04-10", label: "10.04.2026", items: [sampleItem] }]}
        timelineSummary={{ total: 1, open: 1, recent: 1, entityCounts: [{ entityType: "order", count: 1 }] }}
        timelineTotal={1}
        timelineOffset={0}
        timelineLimit={50}
        timelineHasNextPage={false}
        timelineEntityFilter="all"
        timelineCategoryFilter="all"
        timelineSourceFilter="all"
        timelineRangeFilter="all"
        timelineSearch=""
        localizedTimelineRangeOptions={[{ value: "all", label: "All" }]}
        timelineCategoryOptions={["medical"]}
        timelineSourceOptions={["system"]}
        statusColors={{}}
        statusLabel={(status) => status}
        formatDateTime={(value) => value ?? ""}
        timelineEntityDotClass={() => ""}
        timelineItemSurfaceClass={() => ""}
        timelineAccess={{
          hasTimelineFilters: false,
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: true,
          canOpenComplianceWorkspace: true,
        }}
        patientId="pat-1"
        onTimelineEntityFilterChange={noop}
        onTimelineCategoryFilterChange={noop}
        onTimelineSourceFilterChange={noop}
        onTimelineRangeFilterChange={noop}
        onTimelineSearchChange={noop}
        onTimelineOffsetChange={noop}
        onResetTimelineFilters={noop}
        onOpenRoute={noop}
        {...overrides}
      />
    </Tabs>,
  );
}

describe("PatientTimelineTab", () => {
  it("keeps the search input mounted while reloading filtered timeline queries", () => {
    const html = renderTimeline({
      tabLoading: true,
      timeline: [],
      filteredTimeline: [],
      groupedTimeline: [],
      timelineSearch: "cardio",
      timelineAccess: {
        hasTimelineFilters: true,
        canOpenDocumentsWorkspace: true,
        canViewContracts: true,
        canViewInvoices: true,
        canOpenComplianceWorkspace: true,
      },
    });
    expect(html).toContain('value="cardio"');
    expect(html).toContain('placeholder="Search"');
  });

  it("applies content-visibility optimization to rendered timeline rows", () => {
    const html = renderTimeline();
    expect(html).toContain("[content-visibility:auto]");
    expect(html).toContain("Cardiology intake");
  });
});
