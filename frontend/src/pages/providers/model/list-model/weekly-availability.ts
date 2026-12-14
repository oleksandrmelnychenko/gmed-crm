import type { Lang } from "@/lib/i18n";

export type WeeklyAvailabilityDayCode =
  | "mon"
  | "tue"
  | "wed"
  | "thu"
  | "fri"
  | "sat"
  | "sun";

export type WeeklyAvailabilityInterval = {
  start: string;
  end: string;
  comment?: string;
};

export type WeeklyAvailabilityDay = {
  day: WeeklyAvailabilityDayCode;
  enabled: boolean;
  intervals: WeeklyAvailabilityInterval[];
};

export type WeeklyAvailabilityDisplayItem = {
  day?: WeeklyAvailabilityDayCode;
  label: string;
  closed: boolean;
  freeText?: boolean;
};

const WEEKLY_AVAILABILITY_DAYS: readonly WeeklyAvailabilityDayCode[] = [
  "mon",
  "tue",
  "wed",
  "thu",
  "fri",
  "sat",
  "sun",
] as const;

const WEEKLY_DAY_INDEX = new Map(
  WEEKLY_AVAILABILITY_DAYS.map((day, index) => [day, index]),
);

const WEEKLY_DAY_CANONICAL_LABELS: Record<WeeklyAvailabilityDayCode, string> = {
  mon: "Mon",
  tue: "Tue",
  wed: "Wed",
  thu: "Thu",
  fri: "Fri",
  sat: "Sat",
  sun: "Sun",
};

const WEEKLY_DAY_LABELS: Record<Lang, Record<WeeklyAvailabilityDayCode, string>> = {
  de: {
    mon: "Mo",
    tue: "Di",
    wed: "Mi",
    thu: "Do",
    fri: "Fr",
    sat: "Sa",
    sun: "So",
  },
  ru: {
    mon: "Пн",
    tue: "Вт",
    wed: "Ср",
    thu: "Чт",
    fri: "Пт",
    sat: "Сб",
    sun: "Вс",
  },
};

const WEEKLY_DAY_ALIASES = new Map<string, WeeklyAvailabilityDayCode>([
  ["mon", "mon"],
  ["monday", "mon"],
  ["mo", "mon"],
  ["montag", "mon"],
  ["пн", "mon"],
  ["понедельник", "mon"],
  ["tue", "tue"],
  ["tues", "tue"],
  ["tuesday", "tue"],
  ["di", "tue"],
  ["dienstag", "tue"],
  ["вт", "tue"],
  ["вторник", "tue"],
  ["wed", "wed"],
  ["wednesday", "wed"],
  ["mi", "wed"],
  ["mittwoch", "wed"],
  ["ср", "wed"],
  ["среда", "wed"],
  ["thu", "thu"],
  ["thur", "thu"],
  ["thurs", "thu"],
  ["thursday", "thu"],
  ["do", "thu"],
  ["donnerstag", "thu"],
  ["чт", "thu"],
  ["четверг", "thu"],
  ["fri", "fri"],
  ["friday", "fri"],
  ["fr", "fri"],
  ["freitag", "fri"],
  ["пт", "fri"],
  ["пятница", "fri"],
  ["sat", "sat"],
  ["saturday", "sat"],
  ["sa", "sat"],
  ["samstag", "sat"],
  ["сб", "sat"],
  ["суббота", "sat"],
  ["sun", "sun"],
  ["sunday", "sun"],
  ["so", "sun"],
  ["sonntag", "sun"],
  ["вс", "sun"],
  ["воскресенье", "sun"],
]);

export function weeklyAvailabilityDayLabel(day: WeeklyAvailabilityDayCode, lang: Lang) {
  return WEEKLY_DAY_LABELS[lang][day];
}

function blankWeeklyAvailability(): WeeklyAvailabilityDay[] {
  return WEEKLY_AVAILABILITY_DAYS.map((day) => ({
    day,
    enabled: false,
    intervals: [],
  }));
}

function normalizeWeeklyDayToken(value: string) {
  return value.trim().replace(/\./g, "").toLocaleLowerCase();
}

function weeklyDayFromToken(value: string) {
  return WEEKLY_DAY_ALIASES.get(normalizeWeeklyDayToken(value));
}

function weeklyDayRange(
  startDay: WeeklyAvailabilityDayCode,
  endDay: WeeklyAvailabilityDayCode,
) {
  const startIndex = WEEKLY_DAY_INDEX.get(startDay) ?? 0;
  const endIndex = WEEKLY_DAY_INDEX.get(endDay) ?? startIndex;
  if (startIndex <= endIndex) {
    return WEEKLY_AVAILABILITY_DAYS.slice(startIndex, endIndex + 1);
  }
  return [
    ...WEEKLY_AVAILABILITY_DAYS.slice(startIndex),
    ...WEEKLY_AVAILABILITY_DAYS.slice(0, endIndex + 1),
  ];
}

export function normalizeAvailabilityEditorIntervals(
  intervals: readonly WeeklyAvailabilityInterval[],
) {
  return intervals.flatMap((interval) => {
    const start = interval.start.trim();
    const end = interval.end.trim();
    if (!start || !end) return [];
    return [interval.comment ? { start, end, comment: interval.comment } : { start, end }];
  });
}

export function normalizeWeeklyAvailabilitySchedule(
  schedule: readonly WeeklyAvailabilityDay[],
) {
  return schedule.map((row) => {
    const intervals = normalizeAvailabilityEditorIntervals(row.intervals);
    return {
      ...row,
      enabled: row.enabled && intervals.length > 0,
      intervals,
    };
  });
}

export function updateWeeklyAvailabilityIntervalValue(
  value: string,
  day: WeeklyAvailabilityDayCode,
  index: number,
  field: "start" | "end",
  nextValue: string,
) {
  const nextSchedule = parseWeeklyAvailability(value).map((row) =>
    row.day === day
      ? {
          ...row,
          intervals: row.intervals.map((interval, intervalIndex) =>
            intervalIndex === index ? { ...interval, [field]: nextValue } : interval,
          ),
        }
      : row,
  );
  return formatWeeklyAvailabilityValue(
    normalizeWeeklyAvailabilitySchedule(nextSchedule),
  );
}

function normalizeAvailabilityIntervals(
  intervals: readonly WeeklyAvailabilityInterval[],
) {
  const seen = new Set<string>();
  return intervals.flatMap((interval) => {
    const start = String(interval.start ?? "").trim();
    const end = String(interval.end ?? "").trim();
    const comment = interval.comment ?? "";
    const key = `${start}-${end}-${comment}`;
    if (!start || !end || seen.has(key)) return [];
    seen.add(key);
    return [comment ? { start, end, comment } : { start, end }];
  });
}

function weeklyAvailabilityClosedLabel(lang: Lang) {
  return lang === "de" ? "Geschlossen" : "Закрыто";
}

function formatWeeklyAvailabilityIntervalList(
  intervals: readonly WeeklyAvailabilityInterval[],
  options: { displayMidnightEndAs24?: boolean } = {},
) {
  return intervals
    .map((interval) => {
      const displayEnd =
        options.displayMidnightEndAs24 && interval.end === "00:00"
          ? "24:00"
          : interval.end;
      const base = `${interval.start}-${displayEnd}`;
      const comment = interval.comment?.trim();
      return comment ? `${base} (${comment})` : base;
    })
    .join(", ");
}

const AVAILABILITY_RANGE_RE = /^([^\d\s,;:]+)\s*[-–]\s*([^\d\s,;:]+)\s+(.+)$/u;
const AVAILABILITY_SINGLE_RE = /^([^\d\s,;:]+)\s+(.+)$/u;

function formatWeeklyAvailabilityRows(
  days: readonly WeeklyAvailabilityDay[],
  dayLabel: (day: WeeklyAvailabilityDayCode) => string,
  options: { displayMidnightEndAs24?: boolean } = {},
) {
  const daysByCode = new Map(days.map((item) => [item.day, item]));
  const groups: Array<{
    startDay: WeeklyAvailabilityDayCode;
    endDay: WeeklyAvailabilityDayCode;
    intervalsKey: string;
    hours: string;
  }> = [];

  for (const day of WEEKLY_AVAILABILITY_DAYS) {
    const row = daysByCode.get(day);
    const intervals = row?.enabled ? normalizeAvailabilityIntervals(row.intervals) : [];
    if (intervals.length === 0) {
      continue;
    }

    const hours = formatWeeklyAvailabilityIntervalList(intervals, options);
    const intervalsKey = hours;
    const previous = groups.at(-1);
    const previousEndIndex = previous ? WEEKLY_DAY_INDEX.get(previous.endDay) : undefined;
    const currentIndex = WEEKLY_DAY_INDEX.get(day);
    if (
      previous?.intervalsKey === intervalsKey &&
      previousEndIndex !== undefined &&
      currentIndex === previousEndIndex + 1
    ) {
      previous.endDay = day;
      continue;
    }

    groups.push({
      startDay: day,
      endDay: day,
      intervalsKey,
      hours,
    });
  }

  return groups
    .map((group) => {
      const daysLabel =
        group.startDay === group.endDay
          ? dayLabel(group.startDay)
          : `${dayLabel(group.startDay)}-${dayLabel(group.endDay)}`;
      return `${daysLabel} ${group.hours}`;
    })
    .join("; ");
}

function parseAvailabilityIntervals(value: string) {
  const intervals: WeeklyAvailabilityInterval[] = [];
  const matcher = /(\d{1,2}:\d{1,2})\s*[-–]\s*(\d{1,2}:\d{1,2})/g;
  let match = matcher.exec(value);
  while (match) {
    intervals.push({
      start: match[1] ?? "",
      end: match[2] ?? "",
    });
    match = matcher.exec(value);
  }
  return normalizeAvailabilityIntervals(intervals);
}

function applyAvailabilitySegment(
  schedule: Map<WeeklyAvailabilityDayCode, WeeklyAvailabilityDay>,
  days: readonly WeeklyAvailabilityDayCode[],
  intervals: readonly WeeklyAvailabilityInterval[],
) {
  const normalizedIntervals = normalizeAvailabilityIntervals(intervals);
  if (normalizedIntervals.length === 0) return false;
  for (const day of days) {
    schedule.set(day, {
      day,
      enabled: true,
      intervals: normalizedIntervals,
    });
  }
  return true;
}

function weeklyAvailabilityHasComment(days: readonly WeeklyAvailabilityDay[]) {
  return days.some(
    (row) => row.enabled && row.intervals.some((interval) => Boolean(interval.comment?.trim())),
  );
}

function serializeWeeklyAvailabilityJson(days: readonly WeeklyAvailabilityDay[]) {
  const payload = days
    .filter((row) => row.enabled)
    .map((row) => ({ day: row.day, intervals: normalizeAvailabilityIntervals(row.intervals) }))
    .filter((row) => row.intervals.length > 0);
  return JSON.stringify(payload);
}

function parseWeeklyAvailabilityJson(source: string): WeeklyAvailabilityDay[] | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(source);
  } catch {
    return null;
  }
  if (!Array.isArray(parsed)) return null;

  const schedule = new Map<WeeklyAvailabilityDayCode, WeeklyAvailabilityDay>(
    blankWeeklyAvailability().map((day) => [day.day, day]),
  );
  let parsedAny = false;
  for (const entry of parsed) {
    if (!entry || typeof entry !== "object") continue;
    const dayCode = (entry as { day?: unknown }).day;
    if (typeof dayCode !== "string" || !WEEKLY_DAY_INDEX.has(dayCode as WeeklyAvailabilityDayCode)) {
      continue;
    }
    const rawIntervals = (entry as { intervals?: unknown }).intervals;
    if (!Array.isArray(rawIntervals)) continue;
    const intervals = normalizeAvailabilityIntervals(
      rawIntervals.flatMap((item) => {
        if (!item || typeof item !== "object") return [];
        const start = (item as { start?: unknown }).start;
        const end = (item as { end?: unknown }).end;
        const comment = (item as { comment?: unknown }).comment;
        if (typeof start !== "string" || typeof end !== "string") return [];
        return [{ start, end, comment: typeof comment === "string" ? comment : undefined }];
      }),
    );
    if (intervals.length === 0) continue;
    schedule.set(dayCode as WeeklyAvailabilityDayCode, {
      day: dayCode as WeeklyAvailabilityDayCode,
      enabled: true,
      intervals,
    });
    parsedAny = true;
  }
  return parsedAny ? Array.from(schedule.values()) : null;
}

export function parseWeeklyAvailability(value: string | null | undefined) {
  const schedule = new Map<WeeklyAvailabilityDayCode, WeeklyAvailabilityDay>(
    blankWeeklyAvailability().map((day) => [day.day, day]),
  );
  const source = (value ?? "").trim();
  if (!source) return Array.from(schedule.values());

  if (source.startsWith("[")) {
    const fromJson = parseWeeklyAvailabilityJson(source);
    if (fromJson) return fromJson;
  }

  let parsedAny = false;
  for (const segment of source.split(";")) {
    const trimmed = segment.trim();
    if (!trimmed) continue;

    const rangeMatch = trimmed.match(AVAILABILITY_RANGE_RE);
    if (rangeMatch) {
      const startDay = weeklyDayFromToken(rangeMatch[1] ?? "");
      const endDay = weeklyDayFromToken(rangeMatch[2] ?? "");
      const intervals = parseAvailabilityIntervals(rangeMatch[3] ?? "");
      if (startDay && endDay) {
        parsedAny = applyAvailabilitySegment(
          schedule,
          weeklyDayRange(startDay, endDay),
          intervals,
        ) || parsedAny;
        continue;
      }
    }

    const singleMatch = trimmed.match(AVAILABILITY_SINGLE_RE);
    if (!singleMatch) continue;
    const day = weeklyDayFromToken(singleMatch[1] ?? "");
    if (!day) continue;
    parsedAny = applyAvailabilitySegment(
      schedule,
      [day],
      parseAvailabilityIntervals(singleMatch[2] ?? ""),
    ) || parsedAny;
  }

  return parsedAny ? Array.from(schedule.values()) : blankWeeklyAvailability();
}

export function formatWeeklyAvailabilityValue(days: readonly WeeklyAvailabilityDay[]) {
  if (weeklyAvailabilityHasComment(days)) {
    return serializeWeeklyAvailabilityJson(days);
  }
  return formatWeeklyAvailabilityRows(days, (day) => WEEKLY_DAY_CANONICAL_LABELS[day]);
}

export function formatWeeklyAvailabilityDisplay(
  value: string | null | undefined,
  lang: Lang,
) {
  const source = (typeof value === "string" ? value : "").trim();
  if (!source) return "";
  const formatted = formatWeeklyAvailabilityRows(
    parseWeeklyAvailability(source),
    (day) => weeklyAvailabilityDayLabel(day, lang),
    { displayMidnightEndAs24: true },
  );
  return formatted || source;
}

export function formatWeeklyAvailabilityDisplayItems(
  value: string | null | undefined,
  lang: Lang,
): WeeklyAvailabilityDisplayItem[] {
  const source = (typeof value === "string" ? value : "").trim();
  if (!source) return [];
  try {
    const schedule = parseWeeklyAvailability(source);
    const hasStructuredHours = schedule.some((row) => {
      const intervals = row.enabled ? normalizeAvailabilityIntervals(row.intervals) : [];
      return intervals.length > 0;
    });

    if (source && !hasStructuredHours) {
      return [{ label: source, closed: false, freeText: true }];
    }

    const closedLabel = weeklyAvailabilityClosedLabel(lang);
    const scheduleByDay = new Map(schedule.map((item) => [item.day, item]));
    return WEEKLY_AVAILABILITY_DAYS.map((day) => {
      const row = scheduleByDay.get(day);
      const dayLabel = weeklyAvailabilityDayLabel(day, lang);
      const intervals = row?.enabled ? normalizeAvailabilityIntervals(row.intervals) : [];
      if (intervals.length === 0) {
        return {
          day,
          label: `${dayLabel} (${closedLabel})`,
          closed: true,
        };
      }

      return {
        day,
        label: `${dayLabel} ${formatWeeklyAvailabilityIntervalList(intervals, {
          displayMidnightEndAs24: true,
        })}`,
        closed: false,
      };
    });
  } catch {
    return source ? [{ label: source, closed: false, freeText: true }] : [];
  }
}
