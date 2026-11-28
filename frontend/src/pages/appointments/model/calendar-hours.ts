import type { EventInput } from "@fullcalendar/react";

import { addDaysToDateKey, parseDateKey } from "@/lib/app-time-zone";

/** The hours the week and day views show when no visit lies outside them. */
export const DEFAULT_TIMEGRID_START_HOUR = 6;
export const DEFAULT_TIMEGRID_END_HOUR = 22;
/** FullCalendar draws a timed event without an end as one hour long. */
const DEFAULT_EVENT_MINUTES = 60;
/** The longest visit the server accepts, with room to spare. */
const MAX_EVENT_DAYS = 62;

export type TimeGridHours = {
  slotMinTime: string;
  slotMaxTime: string;
};

function naiveParts(value: EventInput["start"]): { date: string; minutes: number } | null {
  if (typeof value !== "string") return null;
  const match = /^(\d{4}-\d{2}-\d{2})T(\d{2}):(\d{2})/.exec(value);
  if (!match) return null;
  return { date: match[1], minutes: Number(match[2]) * 60 + Number(match[3]) };
}

function hourTime(hour: number): string {
  return `${String(hour).padStart(2, "0")}:00:00`;
}

/**
 * The visible hours of the week and day views: 06:00–22:00, widened to the
 * whole hour of the earliest start and the latest end of the timed visits in
 * the shown period, so that a night arrival or a late transfer is never
 * hidden or cut (concierge QA 2026-11-12, E F1). A visit that runs over
 * midnight counts on each of its days with the part that lies on it: up to
 * 24:00 on the day it starts, from 00:00 on the days after. Events carry naive Berlin
 * wall times (`YYYY-MM-DDTHH:MM`); `rangeStart` (inclusive) and `rangeEnd`
 * (exclusive) are `YYYY-MM-DD` dates of the shown period.
 */
export function resolveTimeGridHours(
  events: EventInput[],
  rangeStart?: string | null,
  rangeEnd?: string | null,
): TimeGridHours {
  let startHour = DEFAULT_TIMEGRID_START_HOUR;
  let endHour = DEFAULT_TIMEGRID_END_HOUR;

  for (const event of events) {
    if (event.allDay) continue;
    const start = naiveParts(event.start);
    if (!start) continue;
    const end = naiveParts(event.end);
    if (end && end.date > start.date && parseDateKey(start.date) && parseDateKey(end.date)) {
      let day = start.date;
      for (let count = 0; count <= MAX_EVENT_DAYS && day <= end.date; count += 1) {
        const from = day === start.date ? start.minutes : 0;
        const to = day === end.date ? end.minutes : 24 * 60;
        const shown =
          (!rangeStart || day >= rangeStart) && (!rangeEnd || day < rangeEnd);
        // An end at 00:00 takes nothing of its last day.
        if (shown && (to > from || day === start.date)) {
          startHour = Math.min(startHour, Math.floor(from / 60));
          endHour = Math.max(endHour, Math.min(24, Math.ceil(Math.max(to, from) / 60)));
        }
        day = addDaysToDateKey(day, 1);
      }
      continue;
    }
    if (rangeStart && start.date < rangeStart) continue;
    if (rangeEnd && start.date >= rangeEnd) continue;

    let endMinutes: number;
    if (!end) {
      endMinutes = start.minutes + DEFAULT_EVENT_MINUTES;
    } else if (end.date > start.date) {
      endMinutes = 24 * 60;
    } else {
      endMinutes = Math.max(end.minutes, start.minutes);
    }

    startHour = Math.min(startHour, Math.floor(start.minutes / 60));
    endHour = Math.max(endHour, Math.min(24, Math.ceil(endMinutes / 60)));
  }

  return { slotMinTime: hourTime(startHour), slotMaxTime: hourTime(endHour) };
}
