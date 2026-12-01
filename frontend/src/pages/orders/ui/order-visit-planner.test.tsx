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

  it("draws an overnight visit on both days: a block down to midnight, a block for the morning", () => {
    // Tuesday 01.12 20:00 to Wednesday 02.12 10:00.
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 20 * 60), duration: 14 * 60 }]);
    const tuesday = dayColumn(html, "2026-12-01");
    const wednesday = dayColumn(html, "2026-12-02");
    // 20:00–24:00 fills the last eight rows: a block down to the grid's end, no edge marker.
    expect(tuesday).toContain('data-testid="order-visit-planner-draft"');
    expect(tuesday).not.toContain("data-edge");
    expect(tuesday).toContain("top:1121px;height:222px");
    expect(tuesday).not.toContain("с 20:00");
    // The morning up to 10:00 is a block from the first row (00:00): twenty half hours high.
    expect(wednesday).toContain('data-testid="order-visit-planner-draft-part"');
    expect(wednesday).not.toContain("data-edge");
    expect(wednesday).toContain("top:1px;height:558px");
    expect(wednesday).toContain("01.12 20:00 – 02.12 10:00");
    expect(dayColumn(html, "2026-12-03")).not.toContain("order-visit-planner-draft");
    // The plan row names both days.
    expect(html.match(/01\.12 20:00 – 02\.12 10:00/g)!.length).toBeGreaterThanOrEqual(3);
  });

  it("draws a stay over several days in every column, the morning of the last day as a block from midnight", () => {
    // Tuesday 01.12 18:00 to Thursday 03.12 06:00.
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 18 * 60), duration: 36 * 60 }], "de");
    expect(html.match(/data-testid="order-visit-planner-draft"/g)).toHaveLength(1);
    expect(dayColumn(html, "2026-12-01")).toContain('data-testid="order-visit-planner-draft"');
    // The day in between takes the whole column.
    expect(dayColumn(html, "2026-12-02")).toContain("top:1px;height:1342px");
    const thursday = dayColumn(html, "2026-12-03");
    expect(thursday).toContain('data-testid="order-visit-planner-draft-part"');
    expect(thursday).not.toContain("data-edge");
    expect(thursday).toContain("top:1px;height:334px");
    expect(dayColumn(html, "2026-12-04")).not.toContain("order-visit-planner-draft");
  });

  it("renders the high-priority estimate queue above the grid with pending items first", () => {
    stored.drafts = [];
    const html = renderToStaticMarkup(
      <OrderVisitPlanner
        orderId="o-1"
        lang="ru"
        doctors={[mueller]}
        onAddDoctor={() => {}}
        onCreated={() => {}}
        workTypes={[
          {
            id: "wt-1",
            name_de: "Kardiologische Untersuchung",
            name_ru: "Обследование кардиолога",
            duration_hours: 2,
            specialization_code: "cardiology",
            specialization_de: "Kardiologie",
            specialization_ru: "Кардиология",
          },
          {
            id: "wt-2",
            name_de: "MRT Kopf",
            name_ru: "МРТ головы",
            duration_hours: 1,
            specialization_code: "radiology",
            specialization_de: "Radiologie",
            specialization_ru: "Радиология",
          },
        ]}
        existingAppointments={[
          {
            id: "appt-1",
            title: "Kardiologische Untersuchung",
            appointment_type: "medical",
            status: "confirmed",
          },
        ]}
      />,
    );
    expect(html).toContain('data-testid="order-visit-planner-estimate"');
    expect(html).toContain("осталось 1 из 2");
    expect(html).toContain('data-estimate-state="pending"');
    expect(html).toContain('data-estimate-state="scheduled"');
    // Unscheduled high-priority item (МРТ головы) appears before the already-scheduled one.
    expect(html.indexOf("МРТ головы")).toBeLessThan(html.indexOf("Обследование кардиолога"));
  });
});
