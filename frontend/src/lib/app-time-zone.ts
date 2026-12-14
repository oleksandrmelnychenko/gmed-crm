export const APP_TIME_ZONE = "Europe/Berlin";

const DAY_MS = 86_400_000;
const DATE_KEY = /^(\d{4})-(\d{2})-(\d{2})$/;
const LOCAL_INPUT = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.\d+)?)?$/;

const dateTimeFormatters = new Map<string, Intl.DateTimeFormat>();

export function appDateTimeFormat(
  locale: string | undefined,
  options?: Intl.DateTimeFormatOptions,
): Intl.DateTimeFormat {
  const resolved: Intl.DateTimeFormatOptions = {
    ...options,
    timeZone: options?.timeZone ?? APP_TIME_ZONE,
  };
  const key = `${locale ?? ""}:${JSON.stringify(resolved)}`;
  let formatter = dateTimeFormatters.get(key);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, resolved);
    dateTimeFormatters.set(key, formatter);
  }
  return formatter;
}

const WALL_CLOCK_FORMATTER = new Intl.DateTimeFormat("en-US", {
  timeZone: APP_TIME_ZONE,
  hourCycle: "h23",
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
});

export type AppWallClock = {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
  weekday: number;
};

export function appWallClock(date: Date | number = new Date()): AppWallClock {
  const values: Record<string, number> = {};
  for (const part of WALL_CLOCK_FORMATTER.formatToParts(date)) {
    if (part.type !== "literal") values[part.type] = Number(part.value);
  }
  const { year, month, day, minute, second } = values;
  const hour = values.hour === 24 ? 0 : values.hour;
  return {
    year,
    month,
    day,
    hour,
    minute,
    second,
    weekday: new Date(Date.UTC(year, month - 1, day)).getUTCDay(),
  };
}

function pad(value: number, length = 2): string {
  return String(value).padStart(length, "0");
}

function formatKey(year: number, month: number, day: number): string {
  return `${pad(year, 4)}-${pad(month)}-${pad(day)}`;
}

export function appDateKey(date: Date | number = new Date()): string {
  const { year, month, day } = appWallClock(date);
  return formatKey(year, month, day);
}

export function appDateKeyOf(value: string | null | undefined): string {
  if (!value) return "";
  if (DATE_KEY.test(value)) return value;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? "" : appDateKey(date);
}

export function berlinNowNaive(date: Date | number = new Date()): string {
  const { year, month, day, hour, minute, second } = appWallClock(date);
  return `${formatKey(year, month, day)}T${pad(hour)}:${pad(minute)}:${pad(second)}`;
}

function appOffsetMs(epochMs: number): number {
  const wholeSeconds = Math.floor(epochMs / 1000) * 1000;
  const { year, month, day, hour, minute, second } = appWallClock(wholeSeconds);
  return Date.UTC(year, month - 1, day, hour, minute, second) - wholeSeconds;
}

export function appWallClockToInstant(
  year: number,
  month: number,
  day: number,
  hour = 0,
  minute = 0,
  second = 0,
): Date {
  const asUtc = Date.UTC(year, month - 1, day, hour, minute, second);
  const offsetBefore = appOffsetMs(asUtc - DAY_MS);
  const offsetAfter = appOffsetMs(asUtc + DAY_MS);
  const matches = [offsetBefore, offsetAfter]
    .map((offset) => asUtc - offset)
    .filter((instant) => asUtc - instant === appOffsetMs(instant));
  if (matches.length > 0) return new Date(Math.min(...matches));
  return new Date(asUtc - offsetBefore);
}

function validCalendarDate(year: number, month: number, day: number): boolean {
  const date = new Date(Date.UTC(year, month - 1, day));
  return (
    date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day
  );
}

export function parseBerlinLocalInput(value: string | null | undefined): Date | null {
  const match = value ? LOCAL_INPUT.exec(value.trim()) : null;
  if (!match) return null;
  const [year, month, day, hour, minute] = match.slice(1, 6).map(Number);
  const second = match[6] ? Number(match[6]) : 0;
  if (!validCalendarDate(year, month, day) || hour > 23 || minute > 59 || second > 59) {
    return null;
  }
  return appWallClockToInstant(year, month, day, hour, minute, second);
}

export function berlinLocalInputToIso(value: string | null | undefined): string | null {
  return parseBerlinLocalInput(value)?.toISOString() ?? null;
}

export function isoToBerlinLocalInput(value: string | number | Date | null | undefined): string {
  if (value == null || value === "") return "";
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  const { year, month, day, hour, minute } = appWallClock(date);
  return `${formatKey(year, month, day)}T${pad(hour)}:${pad(minute)}`;
}

export function parseDateKey(
  key: string | null | undefined,
): { year: number; month: number; day: number } | null {
  const match = key ? DATE_KEY.exec(key) : null;
  if (!match) return null;
  const [year, month, day] = match.slice(1, 4).map(Number);
  return validCalendarDate(year, month, day) ? { year, month, day } : null;
}

export function dateKeyToDate(key: string | null | undefined): Date | null {
  const parts = parseDateKey(key);
  return parts ? new Date(Date.UTC(parts.year, parts.month - 1, parts.day, 12)) : null;
}

export function dateOrInstant(value: string): Date {
  if (DATE_KEY.test(value)) return dateKeyToDate(value) ?? new Date(Number.NaN);
  return new Date(value);
}

function utcDateParts(date: Date) {
  return { year: date.getUTCFullYear(), month: date.getUTCMonth() + 1, day: date.getUTCDate() };
}

function keyFromUtc(date: Date): string {
  return formatKey(date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate());
}

function utcDateOfKey(key: string): Date {
  const parts = parseDateKey(key);
  if (!parts) throw new RangeError(`Invalid date key: ${key}`);
  return new Date(Date.UTC(parts.year, parts.month - 1, parts.day));
}

export function addDaysToDateKey(key: string, days: number): string {
  const date = utcDateOfKey(key);
  date.setUTCDate(date.getUTCDate() + days);
  return keyFromUtc(date);
}

export function addMonthsToDateKey(key: string, months: number): string {
  const { year, month, day } = utcDateParts(utcDateOfKey(key));
  const target = new Date(Date.UTC(year, month - 1 + months, 1));
  const lastDay = new Date(
    Date.UTC(target.getUTCFullYear(), target.getUTCMonth() + 1, 0),
  ).getUTCDate();
  target.setUTCDate(Math.min(day, lastDay));
  return keyFromUtc(target);
}

export function daysBetweenDateKeys(from: string, to: string): number {
  return Math.round((utcDateOfKey(to).getTime() - utcDateOfKey(from).getTime()) / DAY_MS);
}

export function dateKeyWeekday(key: string): number {
  return utcDateOfKey(key).getUTCDay();
}

export function startOfIsoWeekKey(key: string): string {
  return addDaysToDateKey(key, -((dateKeyWeekday(key) + 6) % 7));
}

export function startOfMonthKey(key: string): string {
  return `${key.slice(0, 7)}-01`;
}

export function endOfMonthKey(key: string): string {
  return addDaysToDateKey(addMonthsToDateKey(startOfMonthKey(key), 1), -1);
}

export function appDayStart(key: string): Date {
  const { year, month, day } = utcDateParts(utcDateOfKey(key));
  return appWallClockToInstant(year, month, day);
}

export function appDayEnd(key: string): Date {
  return appDayStart(addDaysToDateKey(key, 1));
}

type AppDateValue = string | number | Date | null | undefined;

function appDisplayParts(
  value: AppDateValue,
): { year: number; month: number; day: number; hour?: number; minute?: number } | null {
  if (value === null || value === undefined) return null;
  let input: number | Date | string = value;
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (!trimmed) return null;
    if (DATE_KEY.test(trimmed)) return parseDateKey(trimmed);
    const naive = LOCAL_INPUT.exec(trimmed);
    if (naive) {
      const [year, month, day, hour, minute] = naive.slice(1, 6).map(Number);
      return validCalendarDate(year, month, day) && hour <= 23 && minute <= 59
        ? { year, month, day, hour, minute }
        : null;
    }
    input = trimmed;
  }
  const date = input instanceof Date ? input : new Date(input);
  if (Number.isNaN(date.getTime())) return null;
  const { year, month, day, hour, minute } = appWallClock(date);
  return { year, month, day, hour, minute };
}

export function formatAppDate(value: AppDateValue): string {
  const parts = appDisplayParts(value);
  return parts ? `${pad(parts.day)}.${pad(parts.month)}.${pad(parts.year, 4)}` : "";
}

export function formatAppDateTime(value: AppDateValue): string {
  const parts = appDisplayParts(value);
  if (!parts) return "";
  const date = `${pad(parts.day)}.${pad(parts.month)}.${pad(parts.year, 4)}`;
  return parts.hour === undefined || parts.minute === undefined
    ? date
    : `${date} ${pad(parts.hour)}:${pad(parts.minute)}`;
}

export function formatAppTime(value: AppDateValue): string {
  const parts = appDisplayParts(value);
  return parts?.hour === undefined || parts.minute === undefined
    ? ""
    : `${pad(parts.hour)}:${pad(parts.minute)}`;
}

export function formatDateKey(
  key: string | null | undefined,
  locale: string | undefined,
  options?: Intl.DateTimeFormatOptions,
): string {
  const date = dateKeyToDate(key);
  return date ? appDateTimeFormat(locale, options).format(date) : "";
}
