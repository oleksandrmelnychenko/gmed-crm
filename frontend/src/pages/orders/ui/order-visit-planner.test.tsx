import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { newDraft, type DraftVisit } from "../model/order-visit-planner";
import { OrderVisitPlanner } from "./order-visit-planner";

// The grid kept in the browser: what the planner opens with.
const stored = vi.hoisted(() => ({ drafts: [] as unknown[] }));
vi.mock("../model/order-visit-planner", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../model/order-visit-planner")>()),
  browserPlannerStore: () => null,
  currentPlannerDraftKey: () => "visit-plan",
  readStoredPlannerDrafts: () => stored.drafts,
}));

const mueller = { providerId: "p1", providerName: "Charité", doctorId: "d1", doctorName: "Dr. Müller" };

function render(drafts: DraftVisit[], lang = "ru") {
  stored.drafts = drafts;
  return renderToStaticMarkup(
    <OrderVisitPlanner orderId="o-1" lang={lang} doctors={[mueller]} onAddDoctor={() => {}} onCreated={() => {}} />,
  );
}

/** The markup of one day column. */
function dayColumn(html: string, date: string) {
  const start = html.indexOf(`data-date="${date}"`);
  const next = html.indexOf('data-testid="order-visit-planner-day"', start);
  return html.slice(start, next < 0 ? undefined : next);
}

describe("OrderVisitPlanner grid", () => {
  it("draws a visit of one day once, on its day, with its start time", () => {
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 9 * 60), duration: 90 }]);
    expect(html.match(/data-testid="order-visit-planner-draft"/g)).toHaveLength(1);
    expect(html).not.toContain("order-visit-planner-draft-part");
    expect(dayColumn(html, "2026-12-01")).toContain('data-testid="order-visit-planner-draft"');
    expect(dayColumn(html, "2026-12-02")).not.toContain("order-visit-planner-draft");
    // The plan row reads the plain time range.
    expect(html).toContain("09:00–10:30");
    expect(html).not.toContain("01.12 09:00");
  });

  it("draws an overnight visit on both days: an edge marker for the evening, a block for the morning", () => {
    // Tuesday 01.12 20:00 to Wednesday 02.12 10:00.
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 20 * 60), duration: 14 * 60 }]);
    const tuesday = dayColumn(html, "2026-12-01");
    const wednesday = dayColumn(html, "2026-12-02");
    // 20:00–24:00 lies under the last row: a marker pinned to the bottom edge.
    expect(tuesday).toContain('data-edge="bottom"');
    expect(tuesday).toContain("с 20:00");
    expect(tuesday).toContain("bottom:1px");
    // The morning up to 10:00 is a block from the first row: six half hours high.
    expect(wednesday).toContain('data-testid="order-visit-planner-draft-part"');
    expect(wednesday).not.toContain("data-edge");
    expect(wednesday).toContain("top:1px;height:166px");
    expect(wednesday).toContain("01.12 20:00 – 02.12 10:00");
    expect(dayColumn(html, "2026-12-03")).not.toContain("order-visit-planner-draft");
    // The plan row names both days.
    expect(html.match(/01\.12 20:00 – 02\.12 10:00/g)!.length).toBeGreaterThanOrEqual(3);
  });

  it("draws a stay over several days in every column, a morning end as a marker at the top", () => {
    // Tuesday 01.12 18:00 to Thursday 03.12 06:00.
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 18 * 60), duration: 36 * 60 }], "de");
    expect(html.match(/data-testid="order-visit-planner-draft"/g)).toHaveLength(1);
    expect(dayColumn(html, "2026-12-01")).toContain('data-testid="order-visit-planner-draft"');
    // The day in between takes the whole column.
    expect(dayColumn(html, "2026-12-02")).toContain("top:1px;height:726px");
    const thursday = dayColumn(html, "2026-12-03");
    expect(thursday).toContain('data-edge="top"');
    expect(thursday).toContain("bis 06:00");
    expect(dayColumn(html, "2026-12-04")).not.toContain("order-visit-planner-draft");
  });
});
