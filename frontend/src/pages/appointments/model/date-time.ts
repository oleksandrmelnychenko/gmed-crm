import {
  addDaysToDateKey,
  addMonthsToDateKey,
  appDateKey,
  daysBetweenDateKeys,
  endOfMonthKey,
  isoToBerlinLocalInput,
  parseDateKey,
  startOfIsoWeekKey,
  startOfMonthKey,
} from "@/lib/app-time-zone";

import {
  appointmentLastDay,
  normalizeAppointmentEndDate,
  type AppointmentSpanSource,
} from "./appointment-span";
import {
  CALENDAR_STORAGE_DATE_KEY,
  CALENDAR_STORAGE_VIEW_KEY,
} from "./constants";
import {
  addAppointmentDuration,
  DEFAULT_APPOINTMENT_DURATION_MINUTES,
} from "./time-autofill";
import type { CalendarView } from "./types";

/** Today's clinic date in Europe/Berlin. */
export function currentDateInput(date = new Date()): string {
  return appDateKey(date);
}

export function hasPairedAppointmentTimes(
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
): boolean {
  return Boolean(timeStart) === Boolean(timeEnd);
}

export function hasValidAppointmentTimeRange(
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
): boolean {
  if (!hasPairedAppointmentTimes(timeStart, timeEnd)) return false;
  if (!timeStart && !timeEnd) return true;
  return Boolean(timeStart && timeEnd && timeEnd > timeStart);
}

export function normalizeAppointmentTimePair(
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
) {
  if (!hasPairedAppointmentTimes(timeStart, timeEnd) || !timeStart || !timeEnd) {
    return { timeStart: null, timeEnd: null };
  }

  return { timeStart, timeEnd };
}

/**
 * The times a new visit sends: none for an all-day visit, which says so with
 * `all_day` (client list 2026-12-10); a visit with times leaves the mark out.
 * The appointment form and the order grid's batch send them alike.
 */
export function appointmentCreateTimes(
  allDay: boolean | null | undefined,
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
) {
  const times = serializeAppointmentTimes(timeStart, timeEnd);
  return {
    time_start: allDay ? null : times.timeStart,
    time_end: allDay ? null : times.timeEnd,
    ...(allDay ? { all_day: true as const } : {}),
  };
}

/**
 * The times an update sends: none for an all-day visit, which says so with
 * `all_day` (client list 2026-12-10); a visit with times sends `false`.
 */
export function appointmentUpdateTimes(
  allDay: boolean | null | undefined,
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
) {
  const times = serializeAppointmentTimes(timeStart, timeEnd);
  return {
    time_start: allDay ? null : times.timeStart,
    time_end: allDay ? null : times.timeEnd,
    all_day: Boolean(allDay),
  };
}

export function serializeAppointmentTimes(
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
) {
  return {
    timeStart: timeStart || null,
    timeEnd: timeEnd || null,
  };
}

export function readStoredCalendarView(): CalendarView {
  if (typeof window === "undefined") return "timeGridWeek";
  const stored = window.localStorage.getItem(CALENDAR_STORAGE_VIEW_KEY);
  if (
    stored === "dayGridMonth" ||
    stored === "timeGridWeek" ||
    stored === "timeGridDay" ||
    stored === "listWeek"
  ) {
    return stored;
  }
  return "timeGridWeek";
}

/**
 * The week last looked at is kept for the browser tab only: a new sign-in
 * opens the calendar on today, not on a week somebody browsed weeks ago
 * (owner 2026-11-28).
 */
export function readStoredCalendarDate(): string {
  if (typeof window === "undefined") return currentDateInput();
  try {
    return (
      window.sessionStorage.getItem(CALENDAR_STORAGE_DATE_KEY) ||
      currentDateInput()
    );
  } catch {
    return currentDateInput();
  }
}

export function storeCalendarDate(date: string): void {
  if (typeof window === "undefined") return;
  try {
    window.sessionStorage.setItem(CALENDAR_STORAGE_DATE_KEY, date);
    // The date older versions kept for good.
    window.localStorage.removeItem(CALENDAR_STORAGE_DATE_KEY);
  } catch {
    // Storage blocked: the calendar opens on today.
  }
}

/**
 * "YYYY-MM-DD" of a FullCalendar date. The calendar runs in its default
 * "local" zone with naive (offset-less) Berlin wall times, so its Date objects
 * carry the Berlin wall clock in their local fields — read them locally.
 */
export function toDateInput(date: Date): string {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(0, 10);
}

export function startOfWeekInput(anchorDate: string): string {
  return startOfIsoWeekKey(anchorDate);
}

export function endOfWeekInput(anchorDate: string): string {
  return addDaysToDateKey(startOfWeekInput(anchorDate), 6);
}

export function initialCalendarVisibleRange(
  view: CalendarView,
  anchorDate: string,
) {
  if (view === "timeGridDay") {
    return { dateFrom: anchorDate, dateTo: anchorDate };
  }
  if (view === "timeGridWeek" || view === "listWeek") {
    return {
      dateFrom: startOfWeekInput(anchorDate),
      dateTo: endOfWeekInput(anchorDate),
    };
  }

  return { dateFrom: startOfMonthKey(anchorDate), dateTo: endOfMonthKey(anchorDate) };
}

/** FullCalendar's visible range (exclusive end) as an inclusive API date range. */
export function inclusiveCalendarVisibleRange(
  start: Date,
  exclusiveEnd: Date,
) {
  return {
    dateFrom: toDateInput(start),
    dateTo: addDaysToDateKey(toDateInput(exclusiveEnd), -1),
  };
}

/** A timestamp as a `datetime-local` value in Berlin time. */
export function toDateTimeLocalInput(
  dateTime: string | null | undefined,
): string {
  return isoToBerlinLocalInput(dateTime);
}

const LOCAL_DATE_TIME = /^(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2})/;

/**
 * Moves a naive Berlin "YYYY-MM-DDTHH:mm" value by whole days and months and
 * keeps its wall-clock time; a month step clamps to the month's last day.
 */
export function shiftLocalDateTime(
  localDateTime: string,
  adjustment: { days?: number; months?: number },
): string {
  const match = LOCAL_DATE_TIME.exec(localDateTime);
  if (!match || !parseDateKey(match[1])) return "";
  let date = match[1];
  if (adjustment.days) {
    date = addDaysToDateKey(date, adjustment.days);
  }
  if (adjustment.months) {
    date = addMonthsToDateKey(date, adjustment.months);
  }
  return `${date}T${match[2]}`;
}

/**
 * The same time slot moved by a calendar offset: start and end shift
 * together, so the new slot keeps the original duration.
 */
export function shiftAppointmentSlot(
  slot: { date: string; timeStart?: string | null; timeEnd?: string | null },
  adjustment: { days?: number; months?: number },
) {
  const start = shiftLocalDateTime(
    `${slot.date}T${(slot.timeStart ?? "09:00").slice(0, 5)}`,
    adjustment,
  );
  if (!start) return null;
  const end = slot.timeEnd
    ? shiftLocalDateTime(`${slot.date}T${slot.timeEnd.slice(0, 5)}`, adjustment)
    : "";
  return {
    date: start.slice(0, 10),
    timeStart: start.slice(11, 16),
    timeEnd: end ? end.slice(11, 16) : "",
    startsAt: start,
  };
}

/** "HH:mm" of a FullCalendar date (Berlin wall clock in its local fields, see `toDateInput`). */
export function toTimeInput(date: Date): string {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(11, 16);
}

export type CalendarRangeSlot = {
  date: string;
  /** The last day when the range ends on a later day; "" otherwise. */
  endDate: string;
  timeStart: string;
  timeEnd: string;
};

/**
 * The slot of a FullCalendar range (a selection, a dropped or resized event).
 * An all-day range ends exclusively, on the day after its last day; a timed
 * range that reaches into a later day ends there at its time.
 */
export function calendarRangeSlot(range: {
  start: Date;
  end: Date | null | undefined;
  allDay: boolean;
}): CalendarRangeSlot {
  const date = toDateInput(range.start);
  if (range.allDay) {
    const lastDay = range.end ? addDaysToDateKey(toDateInput(range.end), -1) : "";
    return {
      date,
      endDate: normalizeAppointmentEndDate(date, lastDay) ?? "",
      timeStart: "",
      timeEnd: "",
    };
  }
  return {
    date,
    endDate: range.end
      ? (normalizeAppointmentEndDate(date, toDateInput(range.end)) ?? "")
      : "",
    timeStart: toTimeInput(range.start),
    timeEnd: range.end ? toTimeInput(range.end) : "",
  };
}

/**
 * Where a visit lands after its calendar event was dragged or resized. An
 * event the calendar gives no end for keeps the visit's end time and its
 * length in days.
 */
export function rescheduledAppointmentSlot(
  source: AppointmentSpanSource,
  range: { start: Date; end: Date | null | undefined; allDay: boolean },
): CalendarRangeSlot {
  const slot = calendarRangeSlot(range);
  if (range.allDay || range.end) return slot;
  const extraDays = source.time_start
    ? daysBetweenDateKeys(source.date, appointmentLastDay(source))
    : 0;
  const fallbackTimeEnd =
    source.time_end ||
    (!source.time_start && slot.timeStart
      ? (addAppointmentDuration(slot.timeStart, DEFAULT_APPOINTMENT_DURATION_MINUTES)?.timeEnd ?? "")
      : "");
  return {
    ...slot,
    endDate: extraDays > 0 ? addDaysToDateKey(slot.date, extraDays) : "",
    timeEnd: fallbackTimeEnd,
  };
}
