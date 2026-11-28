import type { EventDisplayInfo } from "@fullcalendar/react";
import { describe, expect, it } from "vitest";

import {
  escapeCalendarEventHtml,
  renderStaticCalendarEventContent,
} from "./calendar-event-content";

function eventContentArg(overrides: {
  title?: unknown;
  extendedProps?: Record<string, unknown>;
} = {}): EventDisplayInfo {
  return {
    timeText: "10:00",
    event: {
      title: overrides.title,
      start: new Date("2026-06-05T10:00:00"),
      end: new Date("2026-06-05T10:30:00"),
      extendedProps: overrides.extendedProps ?? {},
    },
  } as unknown as EventDisplayInfo;
}

describe("escapeCalendarEventHtml", () => {
  it("treats missing values as empty text instead of throwing", () => {
    expect(escapeCalendarEventHtml(undefined)).toBe("");
    expect(escapeCalendarEventHtml("<b>Tom & Anna</b>")).toBe(
      "&lt;b&gt;Tom &amp; Anna&lt;/b&gt;",
    );
  });
});

describe("renderStaticCalendarEventContent", () => {
  it("renders cancelled events without the removed appointments_status_cancelled key", () => {
    const rendered = renderStaticCalendarEventContent(
      eventContentArg({
        title: undefined,
        extendedProps: {
          appointmentStatus: "cancelled",
          patientPid: "P-17",
          patientName: "QA Patient",
        },
      }),
      {
        apt_type_medical: "Medical",
      },
    );

    expect(rendered.html).toContain("P-17 · QA Patient");
    expect(rendered.html).toContain("Отмен");
    expect(rendered.html).not.toContain("undefined");
  });

  it("gives a 15-minute visit the one-line tile with its time (QA 2026-11-11, B-01/B-02)", () => {
    const short = {
      ...eventContentArg({ title: "Kontrolle" }),
    } as EventDisplayInfo;
    (short.event as unknown as { end: Date }).end = new Date("2026-06-05T10:15:00");
    const rendered = renderStaticCalendarEventContent(short, {});
    expect(rendered.html).toContain("fc-apt-event-card-compact");
    expect(rendered.html).toContain('data-event-time="10:00"');

    const regular = renderStaticCalendarEventContent(eventContentArg({ title: "Kontrolle" }), {});
    expect(regular.html).not.toContain("fc-apt-event-card-compact");
    expect(regular.html).not.toContain("data-event-time");
  });

  it("draws the list view's time column itself (FullCalendar 7 replaces time and title with the content)", () => {
    const listArg = {
      ...eventContentArg({ title: "Kontrolle", extendedProps: { patientName: "QA Patient" } }),
      view: { type: "listWeek" },
    } as unknown as EventDisplayInfo;
    const list = renderStaticCalendarEventContent(listArg, {});
    expect(list.html.startsWith('<div class="fc-apt-event-list-row"><div class="fc-apt-event-list-time">10:00</div>')).toBe(true);
    // The line below the title leaves the time out, the column shows it.
    expect(list.html).toContain('<div class="fc-apt-event-row-secondary">QA Patient</div>');

    const week = renderStaticCalendarEventContent(
      { ...eventContentArg({ title: "Kontrolle", extendedProps: { patientName: "QA Patient" } }), view: { type: "timeGridWeek" } } as unknown as EventDisplayInfo,
      {},
    );
    expect(week.html).not.toContain("fc-apt-event-list-row");
    expect(week.html).toContain('<div class="fc-apt-event-row-secondary">10:00 - QA Patient</div>');
  });
});

describe("the time line of a visit over several days", () => {
  function overnightArg(isStart: boolean, viewType = "timeGridWeek"): EventDisplayInfo {
    return {
      timeText: isStart ? "20:00" : "00:00",
      isStart,
      view: { type: viewType },
      event: {
        title: "P-17 · OP",
        allDay: false,
        start: new Date("2026-12-01T20:00:00"),
        end: new Date("2026-12-02T10:00:00"),
        extendedProps: {},
      },
    } as unknown as EventDisplayInfo;
  }

  it("names the end day on the first day's tile", () => {
    const { html } = renderStaticCalendarEventContent(overnightArg(true), {});
    expect(html).toContain("20:00 – 02.12.2026 10:00");
  });

  it("shows the end instead of 00:00 on a later day's tile", () => {
    const { html } = renderStaticCalendarEventContent(overnightArg(false), {});
    expect(html).toMatch(/(до|bis) 02\.12\.2026 10:00/);
    expect(html).not.toContain("00:00");
  });

  it("puts the same text into the time column of the list view", () => {
    const { html } = renderStaticCalendarEventContent(overnightArg(false, "listWeek"), {});
    expect(html).toMatch(/fc-apt-event-list-time">(до|bis) 02\.12\.2026 10:00</);
  });

  it("leaves the calendar's own time for a visit of one day", () => {
    const { html } = renderStaticCalendarEventContent(eventContentArg({ title: "P-17 · EKG" }), {});
    expect(html).toContain("10:00");
    expect(html).not.toContain("05.06.2026");
  });
});
