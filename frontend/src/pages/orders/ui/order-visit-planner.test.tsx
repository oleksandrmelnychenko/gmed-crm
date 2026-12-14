import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import {
  coveredSlotStarts,
  newDraft,
  patientTakenSlotStarts,
  type BusySlot,
  type DraftVisit,
} from "../model/order-visit-planner";
import { OrderVisitPlanner } from "./order-visit-planner";
import {
  buildAllDayHeaderBuckets,
  buildDayColumnModels,
  earliestDraftDate,
} from "./visit-planner/types";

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
    expect(html).toContain("09:00–10:30");
    expect(html).not.toContain("01.12 09:00");
  });

  it("draws an overnight visit on both days: a block down to midnight, a block for the morning", () => {
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 20 * 60), duration: 14 * 60 }]);
    const tuesday = dayColumn(html, "2026-12-01");
    const wednesday = dayColumn(html, "2026-12-02");
    expect(tuesday).toContain('data-testid="order-visit-planner-draft"');
    expect(tuesday).not.toContain("data-edge");
    expect(tuesday).toContain("top:1121px;height:222px");
    expect(tuesday).not.toContain("с 20:00");
    expect(wednesday).toContain('data-testid="order-visit-planner-draft-part"');
    expect(wednesday).not.toContain("data-edge");
    expect(wednesday).toContain("top:1px;height:558px");
    expect(wednesday).toContain("01.12 20:00 – 02.12 10:00");
    expect(dayColumn(html, "2026-12-03")).not.toContain("order-visit-planner-draft");
    expect(html.match(/01\.12 20:00 – 02\.12 10:00/g)!.length).toBeGreaterThanOrEqual(3);
  });

  it("draws a stay over several days in every column, the morning of the last day as a block from midnight", () => {
    const html = render([{ ...newDraft("draft-1", mueller, "2026-12-01", 18 * 60), duration: 36 * 60 }], "de");
    expect(html.match(/data-testid="order-visit-planner-draft"/g)).toHaveLength(1);
    expect(dayColumn(html, "2026-12-01")).toContain('data-testid="order-visit-planner-draft"');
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
    expect(html.indexOf("МРТ головы")).toBeLessThan(html.indexOf("Обследование кардиолога"));
  });

  it("pre-indexes day columns identically to per-day coveredSlotStarts and patientTakenSlotStarts", () => {
    const days = ["2026-12-01", "2026-12-02", "2026-12-03"];
    const overnight: DraftVisit = {
      ...newDraft("draft-1", mueller, "2026-12-01", 20 * 60),
      duration: 14 * 60,
    };
    const sameDay: DraftVisit = {
      ...newDraft("draft-2", mueller, "2026-12-02", 11 * 60),
      duration: 90,
    };
    const busy: BusySlot[] = [
      {
        id: "appt-patient-1",
        scopes: ["patient"],
        date: "2026-12-01",
        time_start: "09:00",
        time_end: "10:30",
        doctor_id: null,
        interpreter_id: null,
        title: "MRT",
        same_order: true,
      },
      {
        id: "appt-doc-1",
        scopes: ["doctor"],
        date: "2026-12-02",
        time_start: "14:00",
        time_end: "15:00",
        doctor_id: "d1",
        interpreter_id: null,
        title: "Busy Doctor",
        same_order: false,
      },
    ];
    const drafts = [overnight, sameDay];
    const models = buildDayColumnModels(days, busy, drafts, null);

    for (const day of days) {
      const model = models.get(day);
      expect(model).toBeDefined();
      expect([...model!.covered].sort((a, b) => a - b)).toEqual(
        [...coveredSlotStarts(day, busy, drafts)].sort((a, b) => a - b),
      );
      expect([...model!.taken].sort((a, b) => a - b)).toEqual(
        [...patientTakenSlotStarts(day, busy)].sort((a, b) => a - b),
      );
    }

    expect(models.get("2026-12-01")!.draftKeys.has("draft-1")).toBe(true);
    expect(models.get("2026-12-02")!.draftKeys.has("draft-1")).toBe(true);
    expect(models.get("2026-12-02")!.draftKeys.has("draft-2")).toBe(true);
    expect(models.get("2026-12-03")!.draftKeys.size).toBe(0);
    expect(models.get("2026-12-01")!.visitIds.has("appt-patient-1")).toBe(true);
  });

  it("buckets all-day header items with deterministic non-index keys and finds earliest draft date in O(n)", () => {
    const stay: BusySlot = {
      id: "stay-1",
      scopes: ["patient"],
      date: "2026-12-01",
      end_date: "2026-12-02",
      time_start: null,
      time_end: null,
      doctor_id: null,
      interpreter_id: null,
      title: "Stationärer Aufenthalt",
      same_order: true,
      all_day: true,
    };
    const anonymousStay: BusySlot = {
      ...stay,
      id: null,
    };
    const allDayDraft: DraftVisit = {
      ...newDraft("draft-allday", mueller, "2026-12-02", 0),
      allDay: true,
      duration: 24 * 60,
    };
    const laterDraft: DraftVisit = {
      ...newDraft("draft-later", mueller, "2026-12-05", 9 * 60),
      duration: 60,
    };
    const earlierDraft: DraftVisit = {
      ...newDraft("draft-earlier", mueller, "2026-11-30", 10 * 60),
      duration: 60,
    };

    const buckets = buildAllDayHeaderBuckets(
      ["2026-12-01", "2026-12-02", "2026-12-03"],
      [stay, anonymousStay],
      [allDayDraft],
    );
    expect(buckets.get("2026-12-01")!.stays).toHaveLength(2);
    expect(buckets.get("2026-12-02")!.stays).toHaveLength(2);
    expect(buckets.get("2026-12-01")!.stays[0].key).toBe("stay-1");
    expect(buckets.get("2026-12-01")!.stays[1].key).toBe(
      "2026-12-01:2026-12-02::Stationärer Aufenthalt:",
    );
    expect(buckets.get("2026-12-02")!.drafts.map((d) => d.key)).toEqual(["draft-allday"]);
    expect(buckets.get("2026-12-03")!.stays).toHaveLength(0);

    const unsorted = [laterDraft, allDayDraft, earlierDraft];
    expect(earliestDraftDate(unsorted)).toBe("2026-11-30");
    expect(unsorted.map((d) => d.key)).toEqual(["draft-later", "draft-allday", "draft-earlier"]);
    expect(earliestDraftDate([])).toBeUndefined();
  });
});
