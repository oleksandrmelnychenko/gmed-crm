import type { Lang } from "@/lib/i18n";

export type CalendarTitleDay = { year: number; month: number; day: number };

const RU_MONTHS = [
  "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь",
  "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
];
const RU_MONTHS_GENITIVE = [
  "января", "февраля", "марта", "апреля", "мая", "июня",
  "июля", "августа", "сентября", "октября", "ноября", "декабря",
];
const DE_MONTHS = [
  "Januar", "Februar", "März", "April", "Mai", "Juni",
  "Juli", "August", "September", "Oktober", "November", "Dezember",
];

export function calendarMonthTitle(date: CalendarTitleDay, lang: Lang): string {
  return `${(lang === "ru" ? RU_MONTHS : DE_MONTHS)[date.month]} ${date.year}`;
}

function dayAndMonth(date: CalendarTitleDay, lang: Lang) {
  return lang === "ru"
    ? `${date.day} ${RU_MONTHS_GENITIVE[date.month]}`
    : `${date.day}. ${DE_MONTHS[date.month]}`;
}

export function calendarDayTitle(date: CalendarTitleDay, lang: Lang): string {
  return `${dayAndMonth(date, lang)} ${date.year}`;
}

export function calendarRangeTitle(
  start: CalendarTitleDay,
  end: CalendarTitleDay,
  lang: Lang,
): string {
  const sameYear = start.year === end.year;
  const sameMonth = sameYear && start.month === end.month;
  if (sameMonth && start.day === end.day) return calendarDayTitle(start, lang);
  if (sameMonth) {
    return lang === "ru"
      ? `${start.day}–${end.day} ${RU_MONTHS_GENITIVE[end.month]} ${end.year}`
      : `${start.day}.–${end.day}. ${DE_MONTHS[end.month]} ${end.year}`;
  }
  if (sameYear) {
    return `${dayAndMonth(start, lang)} – ${dayAndMonth(end, lang)} ${end.year}`;
  }
  return `${calendarDayTitle(start, lang)} – ${calendarDayTitle(end, lang)}`;
}

type TitleFormatterArg = { start: CalendarTitleDay; end?: CalendarTitleDay | null };

export function appointmentCalendarTitleViews(lang: Lang) {
  const range = (arg: TitleFormatterArg) => calendarRangeTitle(arg.start, arg.end ?? arg.start, lang);
  return {
    dayGridMonth: { titleFormat: (arg: TitleFormatterArg) => calendarMonthTitle(arg.start, lang) },
    timeGridWeek: { titleFormat: range },
    listWeek: { titleFormat: range },
    timeGridDay: { titleFormat: (arg: TitleFormatterArg) => calendarDayTitle(arg.start, lang) },
  };
}
