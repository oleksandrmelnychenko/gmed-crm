import { addDaysToDateKey, daysBetweenDateKeys, parseDateKey } from "@/lib/app-time-zone";

/**
 * A visit may end on a later day than it starts (an operation with an
 * overnight stay, a hospital stay). The API keeps the first day in `date` and
 * the last one in `end_date`, which is null for a visit that ends on its
 * first day. Everything that places a visit on days goes through here.
 */
export type AppointmentSpanSource = {
  date: string;
  end_date?: string | null;
  time_start?: string | null;
  time_end?: string | null;
};

const MINUTES_PER_DAY = 24 * 60;

/** The longest span the server accepts, in days after the first day. */
export const APPOINTMENT_MAX_EXTRA_DAYS = 60;

function minutesOf(value: string | null | undefined): number | null {
  const match = /^(\d{2}):(\d{2})/.exec(value ?? "");
  if (!match) return null;
  return Number(match[1]) * 60 + Number(match[2]);
}

/** The day the visit ends: its end date, else the day it starts. */
export function appointmentLastDay(item: AppointmentSpanSource): string {
  return item.end_date && item.end_date > item.date ? item.end_date : item.date;
}

export function isMultiDayAppointment(item: AppointmentSpanSource): boolean {
  return appointmentLastDay(item) !== item.date;
}

/** Every day the visit touches, first to last ("YYYY-MM-DD"). */
export function appointmentDays(item: AppointmentSpanSource): string[] {
  const last = appointmentLastDay(item);
  if (last === item.date || !parseDateKey(item.date) || !parseDateKey(last)) {
    return [item.date];
  }
  const count = Math.min(daysBetweenDateKeys(item.date, last), APPOINTMENT_MAX_EXTRA_DAYS);
  return Array.from({ length: count + 1 }, (_, index) => addDaysToDateKey(item.date, index));
}

export function appointmentCoversDay(item: AppointmentSpanSource, day: string): boolean {
  return item.date <= day && day <= appointmentLastDay(item);
}

/** Whether the visit touches any day of an inclusive window of days. */
export function appointmentTouchesRange(
  item: AppointmentSpanSource,
  dateFrom: string,
  dateTo: string,
): boolean {
  return item.date <= dateTo && appointmentLastDay(item) >= dateFrom;
}

/**
 * The part of the visit that lies on one day, in minutes of that day
 * (`[start, end)`, end up to 1440): from its start on the first day, the
 * whole day in between, up to its end on the last day. A visit without times
 * takes each of its days in full. Null when the visit does not touch the day.
 */
export function appointmentDaySegment(
  item: AppointmentSpanSource,
  day: string,
): { start: number; end: number; startsHere: boolean; endsHere: boolean } | null {
  if (!appointmentCoversDay(item, day)) return null;
  const startsHere = day === item.date;
  const endsHere = day === appointmentLastDay(item);
  const timeStart = minutesOf(item.time_start);
  const timeEnd = minutesOf(item.time_end);
  if (timeStart === null) {
    return { start: 0, end: MINUTES_PER_DAY, startsHere, endsHere };
  }
  const start = startsHere ? timeStart : 0;
  const end = endsHere ? (timeEnd ?? MINUTES_PER_DAY) : MINUTES_PER_DAY;
  if (end <= start) return null;
  return { start, end, startsHere, endsHere };
}

/**
 * The visit's length in minutes from its start to its end across days; null
 * for a visit without times.
 */
export function appointmentDurationMinutes(item: AppointmentSpanSource): number | null {
  const start = minutesOf(item.time_start);
  const end = minutesOf(item.time_end);
  if (start === null || end === null) return null;
  const extraDays = daysBetweenDateKeys(item.date, appointmentLastDay(item));
  return extraDays * MINUTES_PER_DAY + end - start;
}

/** The end day and time of a visit that starts at `start` minutes of `date` and lasts `duration`. */
export function appointmentEndFromDuration(
  date: string,
  start: number,
  duration: number,
): { endDate: string | null; timeEnd: string } {
  const total = start + duration;
  // An end at midnight sharp belongs to the next day's 00:00.
  const extraDays = Math.floor(total / MINUTES_PER_DAY);
  const rest = total % MINUTES_PER_DAY;
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    endDate: extraDays > 0 ? addDaysToDateKey(date, extraDays) : null,
    timeEnd: `${pad(Math.floor(rest / 60))}:${pad(rest % 60)}`,
  };
}

/**
 * The end date as the API stores it: null unless it is a later day than the
 * visit's first day (an end date equal to the start is the same-day visit).
 */
export function normalizeAppointmentEndDate(
  date: string | null | undefined,
  endDate: string | null | undefined,
): string | null {
  if (!date || !endDate || endDate <= date) return null;
  return endDate;
}

export type AppointmentSpanProblem = "end_before_start" | "span_too_long" | null;

/** What is wrong with an entered end date (before the start, or too far away). */
export function appointmentEndDateProblem(
  date: string | null | undefined,
  endDate: string | null | undefined,
): AppointmentSpanProblem {
  if (!date || !endDate || !parseDateKey(date) || !parseDateKey(endDate)) return null;
  if (endDate < date) return "end_before_start";
  if (daysBetweenDateKeys(date, endDate) > APPOINTMENT_MAX_EXTRA_DAYS) return "span_too_long";
  return null;
}

/**
 * Whether start and end make a valid pair: both or none; on one day the end
 * comes after the start, on a later day any end time is fine.
 */
export function hasValidAppointmentSpanTimes(
  date: string | null | undefined,
  endDate: string | null | undefined,
  timeStart: string | null | undefined,
  timeEnd: string | null | undefined,
): boolean {
  if (Boolean(timeStart) !== Boolean(timeEnd)) return false;
  if (!timeStart || !timeEnd) return true;
  if (normalizeAppointmentEndDate(date, endDate)) return true;
  return timeEnd > timeStart;
}

/** Whether two visits overlap in time, across days (`[start, end)` ranges). */
export function appointmentSpansOverlap(
  left: AppointmentSpanSource,
  right: AppointmentSpanSource,
): boolean {
  const bounds = (item: AppointmentSpanSource): [string, string] => {
    const last = appointmentLastDay(item);
    if (!item.time_start) {
      return [`${item.date}T00:00`, `${addDaysToDateKey(last, 1)}T00:00`];
    }
    return [
      `${item.date}T${item.time_start.slice(0, 5)}`,
      item.time_end ? `${last}T${item.time_end.slice(0, 5)}` : `${addDaysToDateKey(last, 1)}T00:00`,
    ];
  };
  const [leftStart, leftEnd] = bounds(left);
  const [rightStart, rightEnd] = bounds(right);
  return leftStart < rightEnd && rightStart < leftEnd;
}

function clockOf(value: string | null | undefined): string {
  return (value ?? "").slice(0, 5);
}

/**
 * How a visit over several days reads: «01.12.2026 · 20:00 – 02.12.2026
 * 10:00», without times «01.12.2026 – 03.12.2026». `formatDay` prints one
 * day. Only for a visit that ends on a later day; a visit of one day keeps
 * the wording of the place that shows it.
 */
export function multiDayAppointmentLabel(
  item: AppointmentSpanSource,
  formatDay: (day: string) => string,
): string {
  const first = formatDay(item.date);
  const last = formatDay(appointmentLastDay(item));
  const start = clockOf(item.time_start);
  const end = clockOf(item.time_end);
  if (!start) return `${first} – ${last}`;
  return `${first} · ${start} – ${last}${end ? ` ${end}` : ""}`;
}

/**
 * The end of a visit over several days as shown on one of its later days:
 * «до 02.12.2026 10:00». `untilWord` is the word «до» / «bis».
 */
export function appointmentContinuationLabel(
  item: AppointmentSpanSource,
  formatDay: (day: string) => string,
  untilWord: string,
): string {
  const end = item.time_start ? clockOf(item.time_end) : "";
  return `${untilWord} ${formatDay(appointmentLastDay(item))}${end ? ` ${end}` : ""}`;
}

/**
 * The days a day-by-day list shows the visit under: each day it takes time
 * on (a visit that ends at 00:00 does not count for that last day), inside
 * an optional inclusive window of days.
 */
export function appointmentListDays(
  item: AppointmentSpanSource,
  range?: { dateFrom?: string | null; dateTo?: string | null },
): string[] {
  if (!isMultiDayAppointment(item)) return [item.date];
  return appointmentDays(item).filter(
    (day) =>
      (day === item.date || appointmentDaySegment(item, day) !== null) &&
      (!range?.dateFrom || day >= range.dateFrom) &&
      (!range?.dateTo || day <= range.dateTo),
  );
}

/**
 * When the visit is over: its last day and the time on that day ("HH:mm",
 * "" when the day counts in full). A visit of one day without an end counts
 * from its start; a visit over several days without an end time takes its
 * last day in full.
 */
export function appointmentEndPoint(item: AppointmentSpanSource): { day: string; time: string } {
  const day = appointmentLastDay(item);
  const end = clockOf(item.time_end);
  if (end) return { day, time: end };
  return { day, time: day === item.date ? clockOf(item.time_start) : "" };
}

/** The days an end date may be picked from, for the date field of a form. */
export function appointmentEndDateBounds(
  date: string | null | undefined,
): { min?: string; max?: string } {
  if (!date || !parseDateKey(date)) return {};
  return { min: date, max: addDaysToDateKey(date, APPOINTMENT_MAX_EXTRA_DAYS) };
}

/**
 * The form's day and end date after the day was changed: an end date the
 * day reached or passed is dropped (the visit ends on its new day).
 */
export function moveAppointmentFormDate<T extends { date: string; endDate: string }>(
  form: T,
  date: string,
): T {
  return {
    ...form,
    date,
    endDate: date && form.endDate && form.endDate <= date ? "" : form.endDate,
  };
}
