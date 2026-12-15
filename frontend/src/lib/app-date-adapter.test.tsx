import dayjs from "dayjs";
import "dayjs/locale/de";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { berlinNowDayjs, parsePickerValue, PickerCalendar } from "@/components/ui/date-time-input";

const BERLIN_27_KYIV_28 = new Date("2026-09-27T21:30:00Z");
const BERLIN_OCT_1_UTC_SEP_30 = new Date("2026-09-30T22:30:00Z");

function renderCalendar(value?: string) {
  return renderToStaticMarkup(
    <PickerCalendar value={value ? dayjs(value) : null} lang="de" />,
  );
}

function markedToday(markup: string): string | undefined {
  return /<button[^>]*aria-current="date"[^>]*>(\d+)</.exec(markup)?.[1];
}

describe("Picker Berlin date handling", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("reads 'now' as the Berlin wall clock", () => {
    vi.setSystemTime(BERLIN_27_KYIV_28);
    expect(berlinNowDayjs().format("YYYY-MM-DD HH:mm")).toBe("2026-09-27 23:30");

    vi.setSystemTime(BERLIN_OCT_1_UTC_SEP_30);
    expect(berlinNowDayjs().format("YYYY-MM-DD HH:mm")).toBe("2026-10-01 00:30");
  });

  it("keeps naive values as they are", () => {
    vi.setSystemTime(BERLIN_27_KYIV_28);
    expect(parsePickerValue("date", "2026-09-28")?.format("YYYY-MM-DD HH:mm")).toBe("2026-09-28 00:00");
    expect(parsePickerValue("datetime-local", "2026-09-27T23:45")?.format("YYYY-MM-DD HH:mm")).toBe("2026-09-27 23:45");
    expect(parsePickerValue("date", "")).toBeNull();
    expect(berlinNowDayjs().isSame(dayjs("2026-09-27"), "day")).toBe(true);
  });

  it("marks the Berlin date as today in the calendar", () => {
    vi.setSystemTime(BERLIN_27_KYIV_28);
    expect(markedToday(renderCalendar())).toBe("27");
    expect(markedToday(renderCalendar("2026-09-10"))).toBe("27");

    vi.setSystemTime(BERLIN_OCT_1_UTC_SEP_30);
    expect(markedToday(renderCalendar())).toBe("1");
    expect(markedToday(renderCalendar("2026-10-20"))).toBe("1");
  });

  it("opens an empty calendar on the Berlin month", () => {
    vi.setSystemTime(new Date("2026-09-30T21:30:00Z"));
    expect(renderCalendar()).toContain("September 2026");

    vi.setSystemTime(BERLIN_OCT_1_UTC_SEP_30);
    expect(renderCalendar()).toContain("Oktober 2026");
  });
});
