import { addDaysToDateKey, daysBetweenDateKeys, parseDateKey } from "@/lib/app-time-zone";

export type AppointmentSpanSource = {
  date: string;
  end_date?: string | null;
  time_start?: string | null;
  time_end?: string | null;
};

const MINUTES_PER_DAY = 24 * 60;

export const APPOINTMENT_MAX_EXTRA_DAYS = 60;

function minutesOf(value: string | null | undefined): number | null {
  const match = /^(\d{2}):(\d{2})/.exec(value ?? "");
  if (!match) return null;
  return Number(match[1]) * 60 + Number(match[2]);
}

export function appointmentLastDay(item: AppointmentSpanSource): string {
  return item.end_date && item.end_date > item.date ? item.end_date : item.date;
}

export function isMultiDayAppointment(item: AppointmentSpanSource): boolean {
  return appointmentLastDay(item) !== item.date;
}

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

export function appointmentTouchesRange(
  item: AppointmentSpanSource,
  dateFrom: string,
  dateTo: string,
): boolean {
  return item.date <= dateTo && appointmentLastDay(item) >= dateFrom;
}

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

export function appointmentDurationMinutes(item: AppointmentSpanSource): number | null {
  const start = minutesOf(item.time_start);
  const end = minutesOf(item.time_end);
  if (start === null || end === null) return null;
  const extraDays = daysBetweenDateKeys(item.date, appointmentLastDay(item));
  return extraDays * MINUTES_PER_DAY + end - start;
}

export function appointmentEndFromDuration(
  date: string,
  start: number,
  duration: number,
): { endDate: string | null; timeEnd: string } {
  const total = start + duration;
  const extraDays = Math.floor(total / MINUTES_PER_DAY);
  const rest = total % MINUTES_PER_DAY;
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    endDate: extraDays > 0 ? addDaysToDateKey(date, extraDays) : null,
    timeEnd: `${pad(Math.floor(rest / 60))}:${pad(rest % 60)}`,
  };
}

export function normalizeAppointmentEndDate(
  date: string | null | undefined,
  endDate: string | null | undefined,
): string | null {
  if (!date || !endDate || endDate <= date) return null;
  return endDate;
}

export type AppointmentSpanProblem = "end_before_start" | "span_too_long" | null;

export function appointmentEndDateProblem(
  date: string | null | undefined,
  endDate: string | null | undefined,
): AppointmentSpanProblem {
  if (!date || !endDate || !parseDateKey(date) || !parseDateKey(endDate)) return null;
  if (endDate < date) return "end_before_start";
  if (daysBetweenDateKeys(date, endDate) > APPOINTMENT_MAX_EXTRA_DAYS) return "span_too_long";
  return null;
}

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

export function appointmentContinuationLabel(
  item: AppointmentSpanSource,
  formatDay: (day: string) => string,
  untilWord: string,
): string {
  const end = item.time_start ? clockOf(item.time_end) : "";
  return `${untilWord} ${formatDay(appointmentLastDay(item))}${end ? ` ${end}` : ""}`;
}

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

export function appointmentEndPoint(item: AppointmentSpanSource): { day: string; time: string } {
  const day = appointmentLastDay(item);
  const end = clockOf(item.time_end);
  if (end) return { day, time: end };
  return { day, time: day === item.date ? clockOf(item.time_start) : "" };
}

export function appointmentEndDateBounds(
  date: string | null | undefined,
): { min?: string; max?: string } {
  if (!date || !parseDateKey(date)) return {};
  return { min: date, max: addDaysToDateKey(date, APPOINTMENT_MAX_EXTRA_DAYS) };
}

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
