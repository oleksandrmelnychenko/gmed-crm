import {
  addDaysToDateKey,
  appDateKey,
  appDayStart,
  appWallClock,
  appWallClockToInstant,
  dateKeyWeekday,
  parseDateKey,
  startOfIsoWeekKey,
} from "@/lib/app-time-zone";

export const CALENDAR_FIRST_DAY = 1;

export const CALENDAR_WEEK_NUMBER_CALCULATION = "ISO" as const;

export function startOfCalendarDay(date: Date) {
  return appDayStart(appDateKey(date));
}

export function addCalendarDays(date: Date, amount: number) {
  const { hour, minute, second } = appWallClock(date);
  const target = parseDateKey(addDaysToDateKey(appDateKey(date), amount));
  if (!target) return new Date(Number.NaN);
  const next = appWallClockToInstant(target.year, target.month, target.day, hour, minute, second);
  return new Date(next.getTime() + date.getUTCMilliseconds());
}

export function startOfIsoWeek(date: Date) {
  return appDayStart(startOfIsoWeekKey(appDateKey(date)));
}

export function isoWeekNumber(date: Date) {
  const key = appDateKey(date);
  const target = new Date(`${addDaysToDateKey(key, 4 - (dateKeyWeekday(key) || 7))}T00:00:00Z`);
  const isoYearStart = Date.UTC(target.getUTCFullYear(), 0, 1);
  return Math.ceil(((target.getTime() - isoYearStart) / 86_400_000 + 1) / 7);
}
