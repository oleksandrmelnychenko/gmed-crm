import * as React from "react"
import { Popover } from "@base-ui/react/popover"
import dayjs, { type Dayjs } from "dayjs"
import "dayjs/locale/de"
import "dayjs/locale/ru"
import "dayjs/locale/en-gb"
import "dayjs/locale/uk"
import { Calendar, ChevronDown, ChevronLeft, ChevronRight, Clock } from "lucide-react"

import { berlinNowNaive } from "@/lib/app-time-zone"
import { useLang, type Lang } from "@/lib/i18n"
import { cn } from "@/lib/utils"
import { type ReadOnlyExemptProps } from "@/components/read-only-scope"
import { useOverlayDirtyField } from "@/components/ui/dismissal-guard"
import {
  applyExternalValue,
  applyPickerBlur,
  applyPickerChange,
  applyPickerCommit,
  formatPickerValue,
  parsePastedDate,
  pickerDraftFromValue,
  type PickerDraftStep,
} from "@/components/ui/picker-draft"

export { formatPickerValue }

const DATE_VALUE_FORMAT = "YYYY-MM-DD"
const DATETIME_LOCAL_VALUE_FORMAT = "YYYY-MM-DDTHH:mm"
const TIME_FORMAT = "HH:mm"
const TIME_PICKER_REFERENCE_DATE = "2000-01-01T00:00:00"
const PICKER_PAUSE_COMMIT_MS = 800
const COMPACT_PICKER_QUERY = "(max-width: 639px)"
const YEAR_GRID_MIN = 1900
const YEAR_GRID_MAX = 2100

let closeActivePicker: (() => void) | null = null

function parseDateValue(value: string | number | readonly string[] | undefined) {
  if (typeof value !== "string" || value.length === 0) {
    return null
  }
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed : null
}

export function parseTimeValue(value: string | number | readonly string[] | undefined) {
  if (typeof value !== "string" || value.length === 0) {
    return null
  }
  const match = value.match(/^(\d{1,2}):(\d{1,2})$/)
  if (!match) return null
  const hour = Number(match[1])
  const minute = Number(match[2])
  if (hour < 0 || hour > 23 || minute < 0 || minute > 59) return null
  return getTimePickerReferenceDate().hour(hour).minute(minute)
}

function subscribeCompactPickerQuery(onChange: () => void) {
  const query = typeof window === "undefined" ? undefined : window.matchMedia?.(COMPACT_PICKER_QUERY)
  query?.addEventListener?.("change", onChange)
  return () => query?.removeEventListener?.("change", onChange)
}

function getCompactPickerSnapshot() {
  return typeof window !== "undefined" && Boolean(window.matchMedia?.(COMPACT_PICKER_QUERY).matches)
}

export function getTimePickerReferenceDate() {
  return dayjs(TIME_PICKER_REFERENCE_DATE)
}

export function berlinNowDayjs(): Dayjs {
  return dayjs(berlinNowNaive())
}

function emitDateChange(
  onChange: React.ChangeEventHandler<HTMLInputElement> | undefined,
  nextValue: string,
  id: string | undefined,
  name: string | undefined,
) {
  if (!onChange) {
    return
  }

  const event = {
    target: { value: nextValue, id, name },
    currentTarget: { value: nextValue, id, name },
  } as unknown as React.ChangeEvent<HTMLInputElement>

  onChange(event)
}

export function timePickerMinutesStep(step: React.ComponentProps<"input">["step"]) {
  if (step === undefined || step === "any") {
    return 1
  }
  const seconds = typeof step === "number" ? step : Number(step)
  if (!Number.isFinite(seconds) || seconds <= 0) {
    return 1
  }
  return Math.max(1, Math.round(seconds / 60))
}

export function pickerValueFormat(type: React.ComponentProps<"input">["type"]) {
  if (type === "time") return TIME_FORMAT
  if (type === "datetime-local") return DATETIME_LOCAL_VALUE_FORMAT
  return DATE_VALUE_FORMAT
}

export function parsePickerValue(type: React.ComponentProps<"input">["type"], value: string) {
  return type === "time" ? parseTimeValue(value) : parseDateValue(value)
}

export type PickerLocaleText = {
  previousMonth: string
  nextMonth: string
  cancelButtonLabel: string
  okButtonLabel: string
  clearButtonLabel: string
  todayButtonLabel: string
  calendarWeekNumberHeaderLabel: string
  calendarWeekNumberHeaderText: string
  calendarWeekNumberAriaLabelText: (weekNumber: number) => string
  openDatePickerDialogue: (formattedDate?: string) => string
  openTimePickerDialogue: (formattedTime?: string) => string
  calendarViewSwitchingButtonAriaLabel: (view: "day" | "year") => string
  fieldYearPlaceholder: (params: { digitAmount: number }) => string
  fieldMonthPlaceholder: (params?: { contentType?: string }) => string
  fieldDayPlaceholder: (params?: unknown) => string
  fieldHoursPlaceholder: () => string
  fieldMinutesPlaceholder: () => string
  year: string
  month: string
  day: string
  hours: string
  minutes: string
  empty: string
  invalidEntry: string
  weekdaysShort: readonly [string, string, string, string, string, string, string]
}

export const PICKER_LOCALE_TEXT = {
  de: {
    previousMonth: "Letzter Monat",
    nextMonth: "Nächster Monat",
    cancelButtonLabel: "Abbrechen",
    okButtonLabel: "OK",
    clearButtonLabel: "Löschen",
    todayButtonLabel: "Heute",
    calendarWeekNumberHeaderLabel: "Kalenderwoche",
    calendarWeekNumberHeaderText: "#",
    calendarWeekNumberAriaLabelText: (weekNumber: number) => `Woche ${weekNumber}`,
    openDatePickerDialogue: (formattedDate?: string) =>
      formattedDate ? `Datum auswählen, gewähltes Datum ist ${formattedDate}` : "Datum auswählen",
    openTimePickerDialogue: (formattedTime?: string) =>
      formattedTime ? `Uhrzeit auswählen, gewählte Uhrzeit ist ${formattedTime}` : "Uhrzeit auswählen",
    calendarViewSwitchingButtonAriaLabel: (view: "day" | "year") =>
      view === "year"
        ? "Jahresansicht ist geöffnet, zur Kalenderansicht wechseln"
        : "Kalenderansicht ist geöffnet, zur Jahresansicht wechseln",
    fieldYearPlaceholder: (params: { digitAmount: number }) => "J".repeat(params.digitAmount),
    fieldMonthPlaceholder: (params?: { contentType?: string }) =>
      params?.contentType === "letter" ? "MMMM" : "MM",
    fieldDayPlaceholder: () => "TT",
    fieldHoursPlaceholder: () => "hh",
    fieldMinutesPlaceholder: () => "mm",
    year: "Jahr",
    month: "Monat",
    day: "Tag",
    hours: "Stunden",
    minutes: "Minuten",
    empty: "Leer",
    invalidEntry: "Gültiges Datum oder gültige Uhrzeit eingeben.",
    weekdaysShort: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
  },
  ru: {
    previousMonth: "Предыдущий месяц",
    nextMonth: "Следующий месяц",
    cancelButtonLabel: "Отмена",
    okButtonLabel: "Ок",
    clearButtonLabel: "Очистить",
    todayButtonLabel: "Сегодня",
    calendarWeekNumberHeaderLabel: "Номер недели",
    calendarWeekNumberHeaderText: "№",
    calendarWeekNumberAriaLabelText: (weekNumber: number) => `Неделя ${weekNumber}`,
    openDatePickerDialogue: (formattedDate?: string) =>
      formattedDate ? `Выбрать дату, выбрана дата ${formattedDate}` : "Выбрать дату",
    openTimePickerDialogue: (formattedTime?: string) =>
      formattedTime ? `Выбрать время, выбрано время ${formattedTime}` : "Выбрать время",
    calendarViewSwitchingButtonAriaLabel: (view: "day" | "year") =>
      view === "year"
        ? "открыт годовой вид, переключить на календарный вид"
        : "открыт календарный вид, переключить на годовой вид",
    fieldYearPlaceholder: (params: { digitAmount: number }) => "Г".repeat(params.digitAmount),
    fieldMonthPlaceholder: (params?: { contentType?: string }) =>
      params?.contentType === "letter" ? "ММММ" : "ММ",
    fieldDayPlaceholder: () => "ДД",
    fieldHoursPlaceholder: () => "чч",
    fieldMinutesPlaceholder: () => "мм",
    year: "Год",
    month: "Месяц",
    day: "День",
    hours: "Часы",
    minutes: "Минуты",
    empty: "Пустой",
    invalidEntry: "Введите корректную дату или время.",
    weekdaysShort: ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
  },
  uk: {
    previousMonth: "Попередній місяць",
    nextMonth: "Наступний місяць",
    cancelButtonLabel: "Відміна",
    okButtonLabel: "OK",
    clearButtonLabel: "Очистити",
    todayButtonLabel: "Сьогодні",
    calendarWeekNumberHeaderLabel: "Номер тижня",
    calendarWeekNumberHeaderText: "#",
    calendarWeekNumberAriaLabelText: (weekNumber: number) => `Тиждень ${weekNumber}`,
    openDatePickerDialogue: (formattedDate?: string) =>
      formattedDate ? `Вибрати дату, обрана дата ${formattedDate}` : "Вибрати дату",
    openTimePickerDialogue: (formattedTime?: string) =>
      formattedTime ? `Вибрати час, обраний час ${formattedTime}` : "Вибрати час",
    calendarViewSwitchingButtonAriaLabel: (view: "day" | "year") =>
      view === "year"
        ? "річний вигляд відкрито, перейти до календарного вигляду"
        : "календарний вигляд відкрито, перейти до річного вигляду",
    fieldYearPlaceholder: (params: { digitAmount: number }) => "Р".repeat(params.digitAmount),
    fieldMonthPlaceholder: (params?: { contentType?: string }) =>
      params?.contentType === "letter" ? "ММММ" : "ММ",
    fieldDayPlaceholder: () => "ДД",
    fieldHoursPlaceholder: () => "hh",
    fieldMinutesPlaceholder: () => "mm",
    year: "Рік",
    month: "Місяць",
    day: "День",
    hours: "Години",
    minutes: "Хвилини",
    empty: "Порожній",
    invalidEntry: "Введіть коректну дату або час.",
    weekdaysShort: ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Нд"],
  },
  en: {
    previousMonth: "Previous month",
    nextMonth: "Next month",
    cancelButtonLabel: "Cancel",
    okButtonLabel: "OK",
    clearButtonLabel: "Clear",
    todayButtonLabel: "Today",
    calendarWeekNumberHeaderLabel: "Week number",
    calendarWeekNumberHeaderText: "#",
    calendarWeekNumberAriaLabelText: (weekNumber: number) => `Week ${weekNumber}`,
    openDatePickerDialogue: (formattedDate?: string) =>
      formattedDate ? `Choose date, selected date is ${formattedDate}` : "Choose date",
    openTimePickerDialogue: (formattedTime?: string) =>
      formattedTime ? `Choose time, selected time is ${formattedTime}` : "Choose time",
    calendarViewSwitchingButtonAriaLabel: (view: "day" | "year") =>
      view === "year"
        ? "year view is open, switch to calendar view"
        : "calendar view is open, switch to year view",
    fieldYearPlaceholder: (params: { digitAmount: number }) => "Y".repeat(params.digitAmount),
    fieldMonthPlaceholder: (params?: { contentType?: string }) =>
      params?.contentType === "letter" ? "MMMM" : "MM",
    fieldDayPlaceholder: () => "DD",
    fieldHoursPlaceholder: () => "hh",
    fieldMinutesPlaceholder: () => "mm",
    year: "Year",
    month: "Month",
    day: "Day",
    hours: "Hours",
    minutes: "Minutes",
    empty: "Empty",
    invalidEntry: "Enter a valid date or time.",
    weekdaysShort: ["M", "T", "W", "T", "F", "S", "S"],
  },
} satisfies Record<Lang | "uk" | "en", PickerLocaleText>

export type PickerLang = keyof typeof PICKER_LOCALE_TEXT

const WEEKDAY_KEYS = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] as const

export const PICKER_ADAPTER_LOCALE = {
  de: "de",
  ru: "ru",
  uk: "uk",
  en: "en-gb",
} satisfies Record<PickerLang, string>

export function pickerVisibleLabel(anchor: HTMLElement | null, id?: string): string | undefined {
  if (!anchor) return undefined
  const byFor = id
    ? Array.from(anchor.ownerDocument.querySelectorAll("label")).find(
        (label) => label.htmlFor === id,
      )
    : undefined
  const label = anchor.closest("label") ?? byFor
  if (!label) return undefined
  const copy = label.cloneNode(true) as HTMLElement
  copy
    .querySelectorAll("[data-picker-anchor], input, select, textarea, button")
    .forEach((node) => node.remove())
  const text = copy.textContent?.replace(/\s+/g, " ").trim()
  return text || undefined
}

type SegmentKey = "day" | "month" | "year" | "hours" | "minutes"

type PickerSegments = {
  day: number | null
  month: number | null
  year: number | null
  hours: number | null
  minutes: number | null
}

const EMPTY_SEGMENTS: PickerSegments = {
  day: null,
  month: null,
  year: null,
  hours: null,
  minutes: null,
}

const SEGMENTS_BY_TYPE: Record<"date" | "datetime-local" | "time", readonly SegmentKey[]> = {
  date: ["day", "month", "year"],
  "datetime-local": ["day", "month", "year", "hours", "minutes"],
  time: ["hours", "minutes"],
}

function segmentSeparatorAfter(type: "date" | "datetime-local" | "time", seg: SegmentKey): string | null {
  if (seg === "day" || seg === "month") return "."
  if (seg === "year" && type === "datetime-local") return " "
  if (seg === "hours") return ":"
  return null
}

function segmentsFromDayjs(
  type: "date" | "datetime-local" | "time",
  value: Dayjs | null,
): PickerSegments {
  if (!value || !value.isValid()) return { ...EMPTY_SEGMENTS }
  if (type === "time") {
    return {
      day: null,
      month: null,
      year: null,
      hours: value.hour(),
      minutes: value.minute(),
    }
  }
  return {
    day: value.date(),
    month: value.month() + 1,
    year: value.year(),
    hours: type === "datetime-local" ? value.hour() : null,
    minutes: type === "datetime-local" ? value.minute() : null,
  }
}

function segmentBounds(seg: SegmentKey): { min: number; max: number; digits: number } {
  switch (seg) {
    case "day":
      return { min: 1, max: 31, digits: 2 }
    case "month":
      return { min: 1, max: 12, digits: 2 }
    case "year":
      return { min: 0, max: 9999, digits: 4 }
    case "hours":
      return { min: 0, max: 23, digits: 2 }
    case "minutes":
      return { min: 0, max: 59, digits: 2 }
  }
}

function segmentPlaceholder(seg: SegmentKey, localeText: PickerLocaleText): string {
  switch (seg) {
    case "day":
      return localeText.fieldDayPlaceholder()
    case "month":
      return localeText.fieldMonthPlaceholder()
    case "year":
      return localeText.fieldYearPlaceholder({ digitAmount: 4 })
    case "hours":
      return localeText.fieldHoursPlaceholder()
    case "minutes":
      return localeText.fieldMinutesPlaceholder()
  }
}

function segmentAriaLabel(seg: SegmentKey, localeText: PickerLocaleText): string {
  switch (seg) {
    case "day":
      return localeText.day
    case "month":
      return localeText.month
    case "year":
      return localeText.year
    case "hours":
      return localeText.hours
    case "minutes":
      return localeText.minutes
  }
}

function formatSegmentDisplay(
  seg: SegmentKey,
  value: number | null,
  localeText: PickerLocaleText,
): string {
  if (value === null) return segmentPlaceholder(seg, localeText)
  const { digits } = segmentBounds(seg)
  return String(value).padStart(digits, "0")
}

function formatSegmentsForInput(
  type: "date" | "datetime-local" | "time",
  segments: PickerSegments,
  localeText: PickerLocaleText,
): string {
  const keys = SEGMENTS_BY_TYPE[type]
  if (keys.every((k) => segments[k] === null)) return ""
  let out = ""
  for (const seg of keys) {
    out += formatSegmentDisplay(seg, segments[seg], localeText)
    const sep = segmentSeparatorAfter(type, seg)
    if (sep) out += sep
  }
  return out
}

function isValidCalendarDate(year: number, month: number, day: number): boolean {
  if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(day)) return false
  if (year < 1 || month < 1 || month > 12 || day < 1 || day > 31) return false
  const d = new Date(Date.UTC(year, month - 1, day))
  d.setUTCFullYear(year)
  return d.getUTCFullYear() === year && d.getUTCMonth() === month - 1 && d.getUTCDate() === day
}

function buildLocalDayjs(
  year: number,
  month: number,
  day: number,
  hours = 0,
  minutes = 0,
): Dayjs {
  const d = new Date(0)
  d.setFullYear(year, month - 1, day)
  d.setHours(hours, minutes, 0, 0)
  return dayjs(d)
}

function evaluateSegments(
  type: "date" | "datetime-local" | "time",
  segments: PickerSegments,
  minBound: Dayjs | null,
  maxBound: Dayjs | null,
  incompleteYear: boolean,
): { date: Dayjs | null; validationError: string | null } {
  const keys = SEGMENTS_BY_TYPE[type]
  if (keys.every((k) => segments[k] === null)) {
    return { date: null, validationError: null }
  }
  if (keys.some((k) => segments[k] === null)) {
    return { date: dayjs(Number.NaN), validationError: "invalidDate" }
  }

  if (type === "time") {
    const h = segments.hours!
    const m = segments.minutes!
    if (h < 0 || h > 23 || m < 0 || m > 59) {
      return { date: dayjs(Number.NaN), validationError: "invalidDate" }
    }
    const next = getTimePickerReferenceDate().hour(h).minute(m)
    const total = h * 60 + m
    if (minBound && total < minBound.hour() * 60 + minBound.minute()) {
      return { date: next, validationError: "minTime" }
    }
    if (maxBound && total > maxBound.hour() * 60 + maxBound.minute()) {
      return { date: next, validationError: "maxTime" }
    }
    return { date: next, validationError: null }
  }

  const day = segments.day!
  const month = segments.month!
  const year = segments.year!
  if (incompleteYear || year < 1000) {
    return { date: dayjs(Number.NaN), validationError: "invalidDate" }
  }
  if (!isValidCalendarDate(year, month, day)) {
    return { date: dayjs(Number.NaN), validationError: "invalidDate" }
  }

  if (type === "datetime-local") {
    const h = segments.hours!
    const m = segments.minutes!
    if (h < 0 || h > 23 || m < 0 || m > 59) {
      return { date: dayjs(Number.NaN), validationError: "invalidDate" }
    }
    const next = buildLocalDayjs(year, month, day, h, m)
    if (minBound && next.isBefore(minBound, "minute")) {
      return { date: next, validationError: "minDate" }
    }
    if (maxBound && next.isAfter(maxBound, "minute")) {
      return { date: next, validationError: "maxDate" }
    }
    return { date: next, validationError: null }
  }

  const next = buildLocalDayjs(year, month, day)
  if (minBound && next.isBefore(minBound, "day")) {
    return { date: next, validationError: "minDate" }
  }
  if (maxBound && next.isAfter(maxBound, "day")) {
    return { date: next, validationError: "maxDate" }
  }
  return { date: next, validationError: null }
}

function parseFlexibleInputValue(
  type: "date" | "datetime-local" | "time",
  raw: string,
): Dayjs | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  if (type === "time") {
    return parseTimeValue(trimmed)
  }
  if (type === "date") {
    const pasted = parsePastedDate(trimmed)
    if (pasted) {
      return buildLocalDayjs(pasted.year, pasted.month, pasted.day)
    }
    return null
  }
  const isoMatch = trimmed.match(/^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})/)
  if (isoMatch) {
    const year = Number(isoMatch[1])
    const month = Number(isoMatch[2])
    const day = Number(isoMatch[3])
    const hours = Number(isoMatch[4])
    const minutes = Number(isoMatch[5])
    if (isValidCalendarDate(year, month, day) && hours <= 23 && minutes <= 59) {
      return buildLocalDayjs(year, month, day, hours, minutes)
    }
    return null
  }
  const displayMatch = trimmed.match(/^(\d{1,2})\.(\d{1,2})\.(\d{4})\s+(\d{1,2}):(\d{2})$/)
  if (displayMatch) {
    const day = Number(displayMatch[1])
    const month = Number(displayMatch[2])
    const year = Number(displayMatch[3])
    const hours = Number(displayMatch[4])
    const minutes = Number(displayMatch[5])
    if (isValidCalendarDate(year, month, day) && hours <= 23 && minutes <= 59) {
      return buildLocalDayjs(year, month, day, hours, minutes)
    }
    return null
  }
  return null
}

function isoWeekNumber(year: number, month: number, day: number): number {
  const d = new Date(Date.UTC(year, month - 1, day))
  d.setUTCFullYear(year)
  const dayNum = d.getUTCDay() || 7
  d.setUTCDate(d.getUTCDate() + 4 - dayNum)
  const yearStart = new Date(Date.UTC(d.getUTCFullYear(), 0, 1))
  yearStart.setUTCFullYear(d.getUTCFullYear())
  return Math.ceil((((d.getTime() - yearStart.getTime()) / 86_400_000) + 1) / 7)
}

function formatCalendarMonthYear(monthStart: Dayjs, lang: PickerLang): string {
  const raw = monthStart.locale(PICKER_ADAPTER_LOCALE[lang]).format("MMMM YYYY")
  return raw ? raw.charAt(0).toUpperCase() + raw.slice(1) : raw
}

function buildCalendarWeeks(monthStart: Dayjs): Array<{ weekNumber: number; days: Array<Dayjs | null> }> {
  const year = monthStart.year()
  const month = monthStart.month() + 1
  const daysInMonth = monthStart.daysInMonth()
  const firstDow = (monthStart.day() + 6) % 7 // Monday = 0 .. Sunday = 6
  const cells: Array<Dayjs | null> = []
  for (let i = 0; i < firstDow; i += 1) {
    cells.push(null)
  }
  for (let d = 1; d <= daysInMonth; d += 1) {
    cells.push(buildLocalDayjs(year, month, d))
  }
  while (cells.length % 7 !== 0) {
    cells.push(null)
  }
  const weeks: Array<{ weekNumber: number; days: Array<Dayjs | null> }> = []
  for (let i = 0; i < cells.length; i += 7) {
    const slice = cells.slice(i, i + 7)
    const anchor = slice.find((cell): cell is Dayjs => cell !== null)!
    weeks.push({
      weekNumber: isoWeekNumber(anchor.year(), anchor.month() + 1, anchor.date()),
      days: slice,
    })
  }
  return weeks
}

export type PickerCalendarProps = {
  value: Dayjs | null
  lang?: PickerLang
  minDate?: Dayjs | null
  maxDate?: Dayjs | null
  displayWeekNumber?: boolean
  onSelect?: (date: Dayjs) => void
}

export function PickerCalendar({
  value,
  lang = "de",
  minDate = null,
  maxDate = null,
  displayWeekNumber = false,
  onSelect,
}: PickerCalendarProps) {
  const today = berlinNowDayjs()
  const initialMonth = (value && value.isValid() ? value : today).startOf("month")
  const [viewMonth, setViewMonth] = React.useState<Dayjs>(initialMonth)
  const [viewMode, setViewMode] = React.useState<"day" | "year">("day")
  const selectedYearBtnRef = React.useRef<HTMLButtonElement | null>(null)

  const localeText = PICKER_LOCALE_TEXT[lang]
  const monthLabel = formatCalendarMonthYear(viewMonth, lang)
  const weeks = buildCalendarWeeks(viewMonth)

  React.useEffect(() => {
    if (viewMode === "year") {
      selectedYearBtnRef.current?.scrollIntoView?.({ block: "center" })
    }
  }, [viewMode])

  const years = React.useMemo(() => {
    const startYear = Math.min(
      YEAR_GRID_MIN,
      minDate?.isValid() ? minDate.year() : YEAR_GRID_MIN,
      value?.isValid() ? value.year() : YEAR_GRID_MIN,
    )
    const endYear = Math.max(
      YEAR_GRID_MAX,
      maxDate?.isValid() ? maxDate.year() : YEAR_GRID_MAX,
      value?.isValid() ? value.year() : YEAR_GRID_MAX,
    )
    const list: number[] = []
    for (let y = startYear; y <= endYear; y += 1) {
      list.push(y)
    }
    return list
  }, [minDate, maxDate, value])

  return (
    <div data-slot="picker-calendar" className="w-[310px] max-w-full p-3 select-none">
      <div
        data-slot="picker-calendar-header"
        className="mb-2 flex items-center justify-between gap-1"
      >
        <button
          type="button"
          data-slot="picker-view-switch"
          aria-label={localeText.calendarViewSwitchingButtonAriaLabel(viewMode)}
          onClick={() => setViewMode((m) => (m === "day" ? "year" : "day"))}
          className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-sm font-medium text-foreground transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <span data-slot="picker-calendar-label">{monthLabel}</span>
          <ChevronDown
            aria-hidden="true"
            className={cn("size-3.5 text-muted-foreground transition-transform", viewMode === "year" && "rotate-180")}
          />
        </button>
        {viewMode === "day" ? (
          <div className="flex items-center gap-0.5">
            <button
              type="button"
              data-slot="picker-nav-prev"
              aria-label={localeText.previousMonth}
              onClick={() => setViewMonth((m) => m.subtract(1, "month"))}
              className="inline-flex size-8 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <ChevronLeft aria-hidden="true" className="size-4" />
            </button>
            <button
              type="button"
              data-slot="picker-nav-next"
              aria-label={localeText.nextMonth}
              onClick={() => setViewMonth((m) => m.add(1, "month"))}
              className="inline-flex size-8 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <ChevronRight aria-hidden="true" className="size-4" />
            </button>
          </div>
        ) : null}
      </div>

      {viewMode === "year" ? (
        <div
          data-slot="picker-year-grid"
          className="grid max-h-[244px] grid-cols-4 gap-1 overflow-y-auto overscroll-contain pr-1"
        >
          {years.map((y) => {
            const isActiveYear = y === viewMonth.year()
            const isDisabledYear =
              Boolean(minDate && y < minDate.year()) || Boolean(maxDate && y > maxDate.year())
            return (
              <button
                key={y}
                ref={isActiveYear ? selectedYearBtnRef : undefined}
                type="button"
                data-slot="picker-year"
                data-selected={isActiveYear ? "" : undefined}
                aria-current={isActiveYear ? "true" : undefined}
                disabled={isDisabledYear}
                onClick={() => {
                  setViewMonth((m) => m.year(y))
                  setViewMode("day")
                }}
                className={cn(
                  "h-8 rounded-full text-xs font-medium tabular-nums transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  isActiveYear
                    ? "bg-primary text-primary-foreground"
                    : "text-foreground hover:bg-accent",
                  isDisabledYear && "pointer-events-none opacity-40",
                )}
              >
                {y}
              </button>
            )
          })}
        </div>
      ) : (
        <div role="grid" aria-label={monthLabel} className="space-y-1">
          <div
            role="row"
            className={cn(
              "grid items-center gap-0.5 text-center",
              displayWeekNumber ? "grid-cols-8" : "grid-cols-7",
            )}
          >
            {displayWeekNumber ? (
              <span
                role="columnheader"
                data-slot="picker-week-header"
                aria-label={localeText.calendarWeekNumberHeaderLabel}
                className="flex h-8 items-center justify-center text-[11px] font-medium text-muted-foreground"
              >
                {localeText.calendarWeekNumberHeaderText}
              </span>
            ) : null}
            {WEEKDAY_KEYS.map((weekdayKey, idx) => (
              <span
                key={weekdayKey}
                role="columnheader"
                data-slot="picker-weekday"
                className="flex h-8 items-center justify-center text-xs font-medium text-muted-foreground"
              >
                {localeText.weekdaysShort[idx]}
              </span>
            ))}
          </div>

          {weeks.map((week, rowIdx) => (
            <div
              key={rowIdx}
              role="row"
              className={cn(
                "grid items-center gap-0.5 text-center",
                displayWeekNumber ? "grid-cols-8" : "grid-cols-7",
              )}
            >
              {displayWeekNumber ? (
                <span
                  data-slot="picker-week-number"
                  aria-label={localeText.calendarWeekNumberAriaLabelText(week.weekNumber)}
                  className="flex h-8 items-center justify-center text-[11px] tabular-nums text-muted-foreground"
                >
                  {week.weekNumber}
                </span>
              ) : null}
              {week.days.map((cell, colIdx) => {
                if (!cell) {
                  return <span key={colIdx} aria-hidden="true" className="h-8 w-8" />
                }
                const isToday = cell.isSame(today, "day")
                const isSelected = Boolean(value && value.isValid() && cell.isSame(value, "day"))
                const isDisabled =
                  Boolean(minDate && cell.isBefore(minDate, "day")) ||
                  Boolean(maxDate && cell.isAfter(maxDate, "day"))
                return (
                  <button
                    key={colIdx}
                    type="button"
                    role="gridcell"
                    data-slot="picker-day"
                    data-today={isToday ? "" : undefined}
                    data-selected={isSelected ? "" : undefined}
                    aria-current={isToday ? "date" : undefined}
                    aria-selected={isSelected ? "true" : undefined}
                    disabled={isDisabled}
                    onClick={() => onSelect?.(cell)}
                    className={cn(
                      "mx-auto flex h-8 w-8 items-center justify-center rounded-full text-xs font-normal tabular-nums transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      isSelected
                        ? "bg-primary font-medium text-primary-foreground"
                        : isToday
                          ? "border border-primary text-foreground hover:bg-accent"
                          : "text-foreground hover:bg-accent",
                      isDisabled && "pointer-events-none text-muted-foreground opacity-45",
                    )}
                  >
                    {cell.date()}
                  </button>
                )
              })}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

type TimeColumnsProps = {
  hours: number | null
  minutes: number | null
  minutesStep: number
  localeText: PickerLocaleText
  isHourDisabled: (hour: number) => boolean
  isMinuteDisabled: (minute: number) => boolean
  onSelectHour: (hour: number) => void
  onSelectMinute: (minute: number) => void
}

function PickerTimeColumns({
  hours,
  minutes,
  minutesStep,
  localeText,
  isHourDisabled,
  isMinuteDisabled,
  onSelectHour,
  onSelectMinute,
}: TimeColumnsProps) {
  const selectedHourRef = React.useRef<HTMLButtonElement | null>(null)
  const selectedMinuteRef = React.useRef<HTMLButtonElement | null>(null)

  React.useEffect(() => {
    selectedHourRef.current?.scrollIntoView?.({ block: "nearest" })
    selectedMinuteRef.current?.scrollIntoView?.({ block: "nearest" })
  }, [])

  const hourValues = React.useMemo(() => Array.from({ length: 24 }, (_, i) => i), [])
  const minuteValues = React.useMemo(() => {
    const out: number[] = []
    for (let m = 0; m < 60; m += minutesStep) {
      out.push(m)
    }
    return out
  }, [minutesStep])

  return (
    <div data-slot="picker-time" className="flex max-h-[268px] divide-x divide-border">
      <div
        role="listbox"
        aria-label={localeText.hours}
        data-slot="picker-time-column"
        className="flex w-14 flex-col gap-0.5 overflow-y-auto overscroll-contain p-1.5"
      >
        {hourValues.map((h) => {
          const isSelected = hours === h
          const isDisabled = isHourDisabled(h)
          return (
            <button
              key={h}
              ref={isSelected ? selectedHourRef : undefined}
              type="button"
              role="option"
              data-slot="picker-time-option"
              data-selected={isSelected ? "" : undefined}
              aria-selected={isSelected ? "true" : "false"}
              disabled={isDisabled}
              onClick={() => onSelectHour(h)}
              className={cn(
                "flex h-8 shrink-0 items-center justify-center rounded-md text-xs font-medium tabular-nums transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                isSelected
                  ? "bg-primary text-primary-foreground"
                  : "text-foreground hover:bg-accent",
                isDisabled && "pointer-events-none text-muted-foreground opacity-45",
              )}
            >
              {String(h).padStart(2, "0")}
            </button>
          )
        })}
      </div>

      <div
        role="listbox"
        aria-label={localeText.minutes}
        data-slot="picker-time-column"
        className="flex w-14 flex-col gap-0.5 overflow-y-auto overscroll-contain p-1.5"
      >
        {minuteValues.map((m) => {
          const isSelected = minutes === m
          const isDisabled = isMinuteDisabled(m)
          return (
            <button
              key={m}
              ref={isSelected ? selectedMinuteRef : undefined}
              type="button"
              role="option"
              data-slot="picker-time-option"
              data-selected={isSelected ? "" : undefined}
              aria-selected={isSelected ? "true" : "false"}
              disabled={isDisabled}
              onClick={() => onSelectMinute(m)}
              className={cn(
                "flex h-8 shrink-0 items-center justify-center rounded-md text-xs font-medium tabular-nums transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                isSelected
                  ? "bg-primary text-primary-foreground"
                  : "text-foreground hover:bg-accent",
                isDisabled && "pointer-events-none text-muted-foreground opacity-45",
              )}
            >
              {String(m).padStart(2, "0")}
            </button>
          )
        })}
      </div>
    </div>
  )
}

export type DateTimeInputProps = Omit<React.ComponentProps<"input">, "type"> &
  ReadOnlyExemptProps & {
    type: "date" | "datetime-local" | "time"
    disabled: boolean
    pickerLang?: PickerLang
    onPickerValidation?: (error: string | null) => void
  }

export default function DateTimeInput({
  className,
  type,
  value,
  onChange,
  id,
  name,
  required,
  disabled,
  onBlur,
  min,
  max,
  step,
  pickerLang,
  onPickerValidation,
  ...props
}: DateTimeInputProps) {
  const pickerValue = typeof value === "string" ? value : ""
  const pickerFormat = pickerValueFormat(type)
  const updateOverlayField = useOverlayDirtyField(pickerValue)
  const { lang } = useLang()
  const effectiveLang: PickerLang = pickerLang ?? lang
  const localeText = PICKER_LOCALE_TEXT[effectiveLang]
  const segmentList = SEGMENTS_BY_TYPE[type]
  const minutesStep = timePickerMinutesStep(step)

  const minBound = React.useMemo(
    () => (typeof min === "string" && min ? parsePickerValue(type, min) : null),
    [min, type],
  )
  const maxBound = React.useMemo(
    () => (typeof max === "string" && max ? parsePickerValue(type, max) : null),
    [max, type],
  )

  const inputRef = React.useRef<HTMLInputElement | null>(null)
  const pickerAnchorRef = React.useRef<HTMLSpanElement | null>(null)
  const [anchorEl, setAnchorEl] = React.useState<HTMLDivElement | null>(null)
  const segmentRefs = React.useRef<Partial<Record<SegmentKey, HTMLSpanElement | null>>>({})
  const explicitAriaLabel = typeof props["aria-label"] === "string" ? props["aria-label"] : undefined
  const ariaLabelledBy =
    typeof props["aria-labelledby"] === "string" ? props["aria-labelledby"] : undefined
  const [visibleLabel, setVisibleLabel] = React.useState<string | undefined>()
  const [isFocused, setIsFocused] = React.useState(false)
  const [allSelected, setAllSelected] = React.useState(false)
  const [open, setOpen] = React.useState(false)

  const [pickerDraft, setPickerDraft] = React.useState(() =>
    pickerDraftFromValue(pickerValue, (raw) => parsePickerValue(type, raw), pickerFormat),
  )
  const [segments, setSegments] = React.useState<PickerSegments>(() =>
    segmentsFromDayjs(type, parsePickerValue(type, pickerValue)),
  )

  const pickerDraftRef = React.useRef(pickerDraft)
  const segmentsRef = React.useRef(segments)
  const pickerFocusedRef = React.useRef(false)
  const pickerKeyTypedRef = React.useRef(false)
  const entryBufferRef = React.useRef("")
  const pickerPauseTimerRef = React.useRef<number | null>(null)
  const preOpenStateRef = React.useRef<{ draft: Dayjs | null; segments: PickerSegments } | null>(null)
  const onChangeRef = React.useRef(onChange)

  const isCompactPicker = React.useSyncExternalStore(
    subscribeCompactPickerQuery,
    getCompactPickerSnapshot,
    () => false,
  )

  React.useEffect(() => {
    onChangeRef.current = onChange
  }, [onChange])

  React.useEffect(() => {
    if (explicitAriaLabel || ariaLabelledBy) return
    setVisibleLabel(pickerVisibleLabel(pickerAnchorRef.current, id))
  }, [ariaLabelledBy, explicitAriaLabel, id, lang])

  // Keep contentEditable DOM text reconciled after React commits (e.g. after Playwright .fill)
  React.useLayoutEffect(() => {
    for (const seg of segmentList) {
      const node = segmentRefs.current[seg]
      if (!node) continue
      const expected = formatSegmentDisplay(seg, segments[seg], localeText)
      if (node.textContent !== expected) {
        node.textContent = expected
      }
    }
  })

  const closeSelf = React.useCallback(() => {
    setOpen(false)
  }, [])

  React.useEffect(() => () => {
    if (pickerPauseTimerRef.current !== null) window.clearTimeout(pickerPauseTimerRef.current)
    if (closeActivePicker === closeSelf) closeActivePicker = null
  }, [closeSelf])

  const applyPickerStep = React.useCallback((stepUpdate: PickerDraftStep) => {
    if (stepUpdate.state !== pickerDraftRef.current) {
      pickerDraftRef.current = stepUpdate.state
      setPickerDraft(stepUpdate.state)
    }
    if (stepUpdate.emit !== null) {
      updateOverlayField(stepUpdate.emit)
      emitDateChange(onChangeRef.current, stepUpdate.emit, id, name)
    }
  }, [id, name, updateOverlayField])

  const syncSegments = React.useCallback((next: PickerSegments) => {
    segmentsRef.current = next
    setSegments(next)
  }, [])

  React.useEffect(() => {
    const prevDraft = pickerDraftRef.current.draft
    const stepUpdate = applyExternalValue(
      pickerDraftRef.current,
      pickerValue,
      pickerFocusedRef.current,
      (raw) => parsePickerValue(type, raw),
      pickerFormat,
    )
    applyPickerStep(stepUpdate)
    if (stepUpdate.state.draft !== prevDraft) {
      syncSegments(segmentsFromDayjs(type, stepUpdate.state.draft))
    }
  }, [applyPickerStep, pickerFormat, pickerValue, syncSegments, type])

  const commitPending = React.useCallback(() => {
    if (pickerPauseTimerRef.current !== null) {
      window.clearTimeout(pickerPauseTimerRef.current)
      pickerPauseTimerRef.current = null
    }
    if (!pickerDraftRef.current.pending) return
    applyPickerStep(applyPickerCommit(pickerDraftRef.current, (raw) => parsePickerValue(type, raw), pickerFormat))
  }, [applyPickerStep, pickerFormat, type])

  const schedulePauseCommit = React.useCallback(() => {
    if (pickerPauseTimerRef.current !== null) window.clearTimeout(pickerPauseTimerRef.current)
    pickerPauseTimerRef.current = window.setTimeout(() => {
      pickerPauseTimerRef.current = null
      const sections = pickerAnchorRef.current?.querySelectorAll('[role="spinbutton"]')
      const last = sections && sections.length > 0 ? sections[sections.length - 1] : null
      if (!last || last.ownerDocument.activeElement !== last) return
      if (pickerDraftRef.current.committable === null) return
      commitPending()
    }, PICKER_PAUSE_COMMIT_MS)
  }, [commitPending])

  const handlePickerChange = React.useCallback(
    (nextDate: Dayjs | null, context: { validationError: unknown; source?: string }) => {
      onPickerValidation?.(
        nextDate === null
          ? null
          : typeof context.validationError === "string"
            ? context.validationError
            : context.validationError || !nextDate.isValid()
              ? "invalidDate"
              : null,
      )
      const typing = pickerFocusedRef.current && pickerKeyTypedRef.current && context.source !== "view"
      applyPickerStep(applyPickerChange(pickerDraftRef.current, nextDate, context.validationError, pickerFormat, typing))
      if (typing) schedulePauseCommit()
    },
    [applyPickerStep, onPickerValidation, pickerFormat, schedulePauseCommit],
  )

  const applySegmentsUpdate = React.useCallback(
    (
      nextSegments: PickerSegments,
      options: { source?: string; incompleteYear?: boolean } = {},
    ) => {
      syncSegments(nextSegments)
      const { date, validationError } = evaluateSegments(
        type,
        nextSegments,
        minBound,
        maxBound,
        Boolean(options.incompleteYear),
      )
      handlePickerChange(date, { validationError, source: options.source })
    },
    [handlePickerChange, maxBound, minBound, syncSegments, type],
  )

  const focusSegment = React.useCallback((index: number) => {
    const key = segmentList[index]
    if (!key) return
    entryBufferRef.current = ""
    segmentRefs.current[key]?.focus()
  }, [segmentList])

  const handleRootFocus = () => {
    pickerFocusedRef.current = true
    setIsFocused(true)
  }

  const handleSectionsBlur = (event: React.FocusEvent<HTMLDivElement>) => {
    const next = event.relatedTarget
    if (next instanceof Node && event.currentTarget.contains(next)) return
    entryBufferRef.current = ""
    setAllSelected(false)
    pickerKeyTypedRef.current = false
    if (pickerPauseTimerRef.current !== null) {
      window.clearTimeout(pickerPauseTimerRef.current)
      pickerPauseTimerRef.current = null
    }
    if (pickerDraftRef.current.pending) {
      commitPending()
    }
  }

  const handleRootBlur = (event: React.FocusEvent<HTMLDivElement>) => {
    onBlur?.(event as unknown as React.FocusEvent<HTMLInputElement>)
    const next = event.relatedTarget
    if (next instanceof Node && event.currentTarget.contains(next)) return
    pickerFocusedRef.current = false
    pickerKeyTypedRef.current = false
    entryBufferRef.current = ""
    setIsFocused(false)
    setAllSelected(false)
    if (pickerPauseTimerRef.current !== null) {
      window.clearTimeout(pickerPauseTimerRef.current)
      pickerPauseTimerRef.current = null
    }
    applyPickerStep(applyPickerBlur(pickerDraftRef.current, (raw) => parsePickerValue(type, raw), pickerFormat))
  }

  const handlePickerPaste = (event: React.ClipboardEvent<HTMLElement>) => {
    if (type !== "date" || disabled || props.readOnly) return
    const pasted = parsePastedDate(event.clipboardData?.getData("text") ?? "")
    if (!pasted) return
    event.preventDefault()
    event.stopPropagation()
    entryBufferRef.current = ""
    setAllSelected(false)
    const nextSegments: PickerSegments = {
      day: pasted.day,
      month: pasted.month,
      year: pasted.year,
      hours: null,
      minutes: null,
    }
    applySegmentsUpdate(nextSegments, { source: "view" })
  }

  const handleHiddenInputChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    if (disabled || props.readOnly) return
    const raw = event.target.value
    if (raw.trim() === "") {
      applySegmentsUpdate({ ...EMPTY_SEGMENTS }, { source: "view" })
      return
    }
    const parsed = parseFlexibleInputValue(type, raw)
    if (!parsed) return
    applySegmentsUpdate(segmentsFromDayjs(type, parsed), { source: "view" })
  }

  const handleSegmentKeyDown = (
    seg: SegmentKey,
    index: number,
    event: React.KeyboardEvent<HTMLSpanElement>,
  ) => {
    if (disabled || props.readOnly) {
      if (event.key === "ArrowLeft" && index > 0) {
        event.preventDefault()
        focusSegment(index - 1)
      } else if (event.key === "ArrowRight" && index < segmentList.length - 1) {
        event.preventDefault()
        focusSegment(index + 1)
      }
      return
    }

    const { key, ctrlKey, metaKey, altKey } = event

    if (key === "Tab" || key === "Shift" || key === "Control" || key === "Alt" || key === "Meta") {
      return
    }

    if (key === "Escape") {
      if (open) {
        event.preventDefault()
        handleOpenChange(false)
      }
      return
    }

    if (key === "Enter") {
      commitPending()
      return
    }

    if ((ctrlKey || metaKey) && key.toLowerCase() === "a") {
      event.preventDefault()
      entryBufferRef.current = ""
      setAllSelected(true)
      return
    }

    if (ctrlKey || metaKey || altKey) {
      return
    }

    if (key === "ArrowLeft") {
      event.preventDefault()
      setAllSelected(false)
      if (index > 0) focusSegment(index - 1)
      return
    }

    if (key === "ArrowRight") {
      event.preventDefault()
      setAllSelected(false)
      if (index < segmentList.length - 1) focusSegment(index + 1)
      return
    }

    if (key === "." || key === "/" || key === "-" || key === ":" || key === " ") {
      event.preventDefault()
      setAllSelected(false)
      entryBufferRef.current = ""
      if (index < segmentList.length - 1) focusSegment(index + 1)
      return
    }

    if (key === "Backspace" || key === "Delete") {
      event.preventDefault()
      entryBufferRef.current = ""
      pickerKeyTypedRef.current = true
      if (allSelected) {
        setAllSelected(false)
        applySegmentsUpdate({ ...EMPTY_SEGMENTS })
        return
      }
      const next = { ...segmentsRef.current, [seg]: null }
      applySegmentsUpdate(next)
      return
    }

    if (key === "ArrowUp" || key === "ArrowDown" || key === "Home" || key === "End") {
      event.preventDefault()
      setAllSelected(false)
      entryBufferRef.current = ""
      const bounds = segmentBounds(seg)
      const current = segmentsRef.current[seg]
      const today = berlinNowDayjs()
      let nextVal: number
      if (key === "Home") {
        nextVal = seg === "year" ? 1900 : bounds.min
      } else if (key === "End") {
        nextVal = seg === "year" ? 2100 : bounds.max
      } else {
        const delta = key === "ArrowUp" ? 1 : -1
        const stepSize = seg === "minutes" ? minutesStep : 1
        if (current === null) {
          if (seg === "day") nextVal = today.date()
          else if (seg === "month") nextVal = today.month() + 1
          else if (seg === "year") nextVal = today.year()
          else nextVal = 0
        } else if (seg === "year") {
          nextVal = Math.max(1, Math.min(9999, current + delta))
        } else {
          const span = bounds.max - bounds.min + 1
          const offset = (current - bounds.min + delta * stepSize) % span
          nextVal = bounds.min + (offset < 0 ? offset + span : offset)
        }
      }
      applySegmentsUpdate({ ...segmentsRef.current, [seg]: nextVal }, { source: "view" })
      return
    }

    if (/^[0-9]$/.test(key)) {
      event.preventDefault()
      pickerKeyTypedRef.current = true
      let baseSegments = segmentsRef.current
      let targetSeg = seg
      let targetIndex = index
      if (allSelected) {
        setAllSelected(false)
        baseSegments = { ...EMPTY_SEGMENTS }
        targetSeg = segmentList[0]
        targetIndex = 0
        entryBufferRef.current = ""
        if (index !== 0) {
          segmentRefs.current[targetSeg]?.focus()
        }
      }

      const prevBuf = entryBufferRef.current
      const nextBuf = prevBuf + key
      const num = Number(nextBuf)

      if (targetSeg === "year") {
        const trimmedBuf = nextBuf.slice(-4)
        const yearNum = Number(trimmedBuf)
        const done = trimmedBuf.length >= 4
        entryBufferRef.current = done ? "" : trimmedBuf
        applySegmentsUpdate(
          { ...baseSegments, year: yearNum },
          { incompleteYear: !done },
        )
        if (done && targetIndex < segmentList.length - 1) {
          focusSegment(targetIndex + 1)
        }
        return
      }

      if (targetSeg === "day") {
        if (prevBuf.length === 0) {
          const digit = Number(key)
          if (digit >= 4) {
            entryBufferRef.current = ""
            applySegmentsUpdate({ ...baseSegments, day: digit })
            if (targetIndex < segmentList.length - 1) focusSegment(targetIndex + 1)
          } else {
            entryBufferRef.current = key
            applySegmentsUpdate({ ...baseSegments, day: digit })
          }
          return
        }
        entryBufferRef.current = ""
        applySegmentsUpdate({ ...baseSegments, day: num })
        if (targetIndex < segmentList.length - 1) focusSegment(targetIndex + 1)
        return
      }

      if (targetSeg === "month") {
        if (prevBuf.length === 0) {
          const digit = Number(key)
          if (digit >= 2) {
            entryBufferRef.current = ""
            applySegmentsUpdate({ ...baseSegments, month: digit })
            if (targetIndex < segmentList.length - 1) focusSegment(targetIndex + 1)
          } else {
            entryBufferRef.current = key
            applySegmentsUpdate({ ...baseSegments, month: digit })
          }
          return
        }
        entryBufferRef.current = ""
        applySegmentsUpdate({ ...baseSegments, month: num })
        if (targetIndex < segmentList.length - 1) focusSegment(targetIndex + 1)
        return
      }

      if (targetSeg === "hours") {
        if (prevBuf.length === 0) {
          const digit = Number(key)
          if (digit >= 3) {
            entryBufferRef.current = ""
            applySegmentsUpdate({ ...baseSegments, hours: digit })
            if (targetIndex < segmentList.length - 1) focusSegment(targetIndex + 1)
          } else {
            entryBufferRef.current = key
            applySegmentsUpdate({ ...baseSegments, hours: digit })
          }
          return
        }
        entryBufferRef.current = ""
        applySegmentsUpdate({ ...baseSegments, hours: num })
        if (targetIndex < segmentList.length - 1) focusSegment(targetIndex + 1)
        return
      }

      // minutes
      if (prevBuf.length === 0) {
        const digit = Number(key)
        if (digit >= 6) {
          entryBufferRef.current = ""
          applySegmentsUpdate({ ...baseSegments, minutes: digit })
        } else {
          entryBufferRef.current = key
          applySegmentsUpdate({ ...baseSegments, minutes: digit })
        }
        return
      }
      entryBufferRef.current = ""
      applySegmentsUpdate({ ...baseSegments, minutes: num })
      return
    }

    if (key.length === 1) {
      event.preventDefault()
    }
  }

  // Handles Playwright .fill("06") and mobile/IME input directly on contentEditable spinbuttons
  const handleSegmentInput = (seg: SegmentKey, event: React.FormEvent<HTMLSpanElement>) => {
    if (disabled || props.readOnly) return
    const node = event.currentTarget
    const raw = node.textContent ?? ""
    const digits = raw.replace(/\D/g, "")
    entryBufferRef.current = ""
    setAllSelected(false)

    if (digits.length === 0) {
      const next = { ...segmentsRef.current, [seg]: null }
      const expected = formatSegmentDisplay(seg, null, localeText)
      if (node.textContent !== expected) node.textContent = expected
      applySegmentsUpdate(next, { source: "view" })
      return
    }

    const bounds = segmentBounds(seg)
    const slice = digits.slice(-bounds.digits)
    // Preserve out-of-range digits for evaluateSegments. Clamping would silently
    // commit a different date or time from the one entered.
    const parsed = Number(slice)

    const next = { ...segmentsRef.current, [seg]: parsed }
    const expected = formatSegmentDisplay(seg, parsed, localeText)
    if (node.textContent !== expected) node.textContent = expected
    applySegmentsUpdate(next, {
      source: pickerKeyTypedRef.current ? undefined : "view",
      incompleteYear: seg === "year" && parsed < 1000,
    })
  }

  const handleOpenChange = React.useCallback(
    (nextOpen: boolean) => {
      if (nextOpen) {
        if (disabled || props.readOnly) return
        if (closeActivePicker && closeActivePicker !== closeSelf) {
          closeActivePicker()
        }
        closeActivePicker = closeSelf
        preOpenStateRef.current = {
          draft: pickerDraftRef.current.draft,
          segments: { ...segmentsRef.current },
        }
        setOpen(true)
      } else {
        if (closeActivePicker === closeSelf) {
          closeActivePicker = null
        }
        setOpen(false)
      }
    },
    [closeSelf, disabled, props.readOnly],
  )

  const handleCalendarSelect = (dayDate: Dayjs) => {
    if (type === "date") {
      applySegmentsUpdate(segmentsFromDayjs("date", dayDate), { source: "view" })
      handleOpenChange(false)
      return
    }
    // datetime-local: preserve current hours/minutes or default to 00:00
    const cur = segmentsRef.current
    const next: PickerSegments = {
      day: dayDate.date(),
      month: dayDate.month() + 1,
      year: dayDate.year(),
      hours: cur.hours ?? 0,
      minutes: cur.minutes ?? 0,
    }
    applySegmentsUpdate(next, { source: "view" })
  }

  const handleSelectHour = (hour: number) => {
    const cur = segmentsRef.current
    if (type === "time") {
      applySegmentsUpdate(
        { day: null, month: null, year: null, hours: hour, minutes: cur.minutes ?? 0 },
        { source: "view" },
      )
      return
    }
    const today = berlinNowDayjs()
    applySegmentsUpdate(
      {
        day: cur.day ?? today.date(),
        month: cur.month ?? today.month() + 1,
        year: cur.year ?? today.year(),
        hours: hour,
        minutes: cur.minutes ?? 0,
      },
      { source: "view" },
    )
  }

  const handleSelectMinute = (minute: number) => {
    const cur = segmentsRef.current
    if (type === "time") {
      applySegmentsUpdate(
        { day: null, month: null, year: null, hours: cur.hours ?? 0, minutes: minute },
        { source: "view" },
      )
      return
    }
    const today = berlinNowDayjs()
    applySegmentsUpdate(
      {
        day: cur.day ?? today.date(),
        month: cur.month ?? today.month() + 1,
        year: cur.year ?? today.year(),
        hours: cur.hours ?? 0,
        minutes: minute,
      },
      { source: "view" },
    )
  }

  const handleCancelPopover = () => {
    const snapshot = preOpenStateRef.current
    if (snapshot) {
      applySegmentsUpdate(snapshot.segments, { source: "view" })
    }
    handleOpenChange(false)
  }

  const handleAcceptPopover = () => {
    commitPending()
    handleOpenChange(false)
  }

  const handlePickerAnchorClick = (event: React.MouseEvent<HTMLElement>) => {
    const target = event.target instanceof Element ? event.target : null
    if (target && !target.closest("button, input, a, select, textarea")) {
      event.preventDefault()
      if (!disabled && !target.closest('[role="spinbutton"]')) focusSegment(0)
    }
  }

  const isHourDisabled = (hour: number): boolean => {
    if (!minBound && !maxBound) return false
    if (type === "time") {
      const minTotal = minBound ? minBound.hour() * 60 + minBound.minute() : 0
      const maxTotal = maxBound ? maxBound.hour() * 60 + maxBound.minute() : 23 * 60 + 59
      return hour * 60 + 59 < minTotal || hour * 60 > maxTotal
    }
    if (segments.day !== null && segments.month !== null && segments.year !== null && isValidCalendarDate(segments.year, segments.month, segments.day)) {
      const hourStart = buildLocalDayjs(segments.year, segments.month, segments.day, hour, 0)
      const hourEnd = buildLocalDayjs(segments.year, segments.month, segments.day, hour, 59)
      if (minBound && hourEnd.isBefore(minBound, "minute")) return true
      if (maxBound && hourStart.isAfter(maxBound, "minute")) return true
    }
    return false
  }

  const isMinuteDisabled = (minute: number): boolean => {
    if (!minBound && !maxBound) return false
    const hour = segments.hours ?? 0
    if (type === "time") {
      const total = hour * 60 + minute
      if (minBound && total < minBound.hour() * 60 + minBound.minute()) return true
      if (maxBound && total > maxBound.hour() * 60 + maxBound.minute()) return true
      return false
    }
    if (segments.day !== null && segments.month !== null && segments.year !== null && isValidCalendarDate(segments.year, segments.month, segments.day)) {
      const candidate = buildLocalDayjs(segments.year, segments.month, segments.day, hour, minute)
      if (minBound && candidate.isBefore(minBound, "minute")) return true
      if (maxBound && candidate.isAfter(maxBound, "minute")) return true
    }
    return false
  }

  const accessibleName = explicitAriaLabel ?? visibleLabel
  const entryInvalid = pickerDraft.committable === null
  const isInvalid = entryInvalid || props["aria-invalid"] === true || props["aria-invalid"] === "true"
  // The backing text field can contain placeholders or a rejected draft. A
  // nonempty string alone must not let native submit reuse a previous value.
  React.useLayoutEffect(() => {
    inputRef.current?.setCustomValidity(entryInvalid ? localeText.invalidEntry : "")
  }, [entryInvalid, localeText.invalidEntry])
  const displayInputValue = formatSegmentsForInput(type, segments, localeText)
  const triggerAriaLabel =
    type === "time"
      ? localeText.openTimePickerDialogue(displayInputValue || undefined)
      : localeText.openDatePickerDialogue(displayInputValue || undefined)

  const {
    "aria-label": _unusedAriaLabel,
    "aria-labelledby": _unusedAriaLabelledBy,
    "aria-describedby": ariaDescribedBy,
    "aria-invalid": _unusedAriaInvalid,
    readOnly,
    ...restInputProps
  } = props
  void _unusedAriaLabel
  void _unusedAriaLabelledBy
  void _unusedAriaInvalid

  const calendarValue =
    type === "time"
      ? null
      : pickerDraft.draft && pickerDraft.draft.isValid()
        ? pickerDraft.draft
        : segments.day !== null &&
            segments.month !== null &&
            segments.year !== null &&
            segments.year >= 1000 &&
            isValidCalendarDate(segments.year, segments.month, segments.day)
          ? buildLocalDayjs(segments.year, segments.month, segments.day)
          : null

  return (
    <span
      ref={pickerAnchorRef}
      data-picker-anchor=""
      className="contents"
      onPasteCapture={handlePickerPaste}
    >
      <div data-slot="picker-field" className="w-full min-w-0">
        <Popover.Root open={open} onOpenChange={handleOpenChange} modal={false}>
          <div
            ref={setAnchorEl}
            role="group"
            data-slot="picker-root"
            data-disabled={disabled ? "" : undefined}
            data-focused={isFocused ? "" : undefined}
            data-invalid={isInvalid ? "" : undefined}
            aria-disabled={disabled ? "true" : undefined}
            aria-invalid={isInvalid ? "true" : undefined}
            aria-describedby={ariaDescribedBy}
            aria-labelledby={ariaLabelledBy}
            aria-label={ariaLabelledBy ? undefined : accessibleName}
            onClick={handlePickerAnchorClick}
            onFocus={handleRootFocus}
            onBlur={handleRootBlur}
            className={cn(
              "relative flex h-8 w-full min-w-0 items-center justify-between gap-1 rounded-lg border border-input bg-field pl-2.5 pr-1 text-base text-inherit transition-colors outline-none md:text-sm",
              "data-[focused]:ring-2 data-[focused]:ring-ring/25",
              "data-[invalid]:border-destructive data-[invalid]:ring-2 data-[invalid]:ring-destructive/20 dark:data-[invalid]:border-destructive/50 dark:data-[invalid]:ring-destructive/40",
              "data-[disabled]:cursor-not-allowed data-[disabled]:bg-muted data-[disabled]:opacity-50 dark:data-[disabled]:bg-input/80",
              className,
            )}
          >
            <div
              data-slot="picker-sections"
              onBlur={handleSectionsBlur}
              className="inline-flex min-w-0 flex-1 items-center whitespace-nowrap text-[0.8125rem] leading-[1.4] tracking-tight proportional-nums caret-transparent max-md:text-base"
            >
              {segmentList.map((seg, index) => {
                const segVal = segments[seg]
                const bounds = segmentBounds(seg)
                const display = formatSegmentDisplay(seg, segVal, localeText)
                const sep = segmentSeparatorAfter(type, seg)
                return (
                  <React.Fragment key={seg}>
                    <span
                      ref={(node) => {
                        segmentRefs.current[seg] = node
                      }}
                      role="spinbutton"
                      data-slot="picker-segment"
                      data-segment={seg}
                      data-placeholder={segVal === null ? "" : undefined}
                      data-selected={allSelected ? "" : undefined}
                      tabIndex={disabled ? -1 : 0}
                      contentEditable={!disabled && !readOnly}
                      suppressContentEditableWarning
                      spellCheck={false}
                      inputMode="numeric"
                      aria-label={segmentAriaLabel(seg, localeText)}
                      aria-valuenow={segVal ?? undefined}
                      aria-valuemin={bounds.min}
                      aria-valuemax={bounds.max}
                      aria-valuetext={segVal === null ? localeText.empty : display}
                      aria-disabled={disabled ? "true" : undefined}
                      aria-readonly={readOnly ? "true" : undefined}
                      onFocus={() => {
                        entryBufferRef.current = ""
                      }}
                      onMouseDown={() => {
                        entryBufferRef.current = ""
                        setAllSelected(false)
                      }}
                      onKeyDown={(event) => handleSegmentKeyDown(seg, index, event)}
                      onInput={(event) => handleSegmentInput(seg, event)}
                      className={cn(
                        "rounded-[3px] outline-none select-none focus:bg-primary/15 focus:text-foreground",
                        segVal === null
                          ? "text-[var(--control-placeholder,var(--muted-foreground))]"
                          : "text-inherit",
                        allSelected && "bg-primary/15 text-foreground",
                      )}
                    >
                      {display}
                    </span>
                    {sep ? (
                      <span aria-hidden="true" data-slot="picker-separator" className="select-none text-inherit">
                        {sep}
                      </span>
                    ) : null}
                  </React.Fragment>
                )
              })}
            </div>

            <Popover.Trigger
              type="button"
              data-slot="picker-trigger"
              disabled={disabled || Boolean(readOnly)}
              aria-label={triggerAriaLabel}
              className="inline-flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50"
            >
              {type === "time" ? (
                <Clock aria-hidden="true" className="size-4" />
              ) : (
                <Calendar aria-hidden="true" className="size-4" />
              )}
            </Popover.Trigger>

            <input
              ref={inputRef}
              data-slot="picker-input"
              data-overlay-dirty-ignore=""
              type="text"
              tabIndex={-1}
              aria-hidden="true"
              id={id}
              name={name}
              required={required}
              disabled={disabled}
              readOnly={readOnly}
              value={displayInputValue}
              onChange={handleHiddenInputChange}
              {...restInputProps}
              className="pointer-events-none absolute inset-0 m-0 h-full w-full border-0 p-0 opacity-0"
            />
          </div>

          <Popover.Portal>
            <Popover.Positioner
              anchor={anchorEl}
              side="bottom"
              align="start"
              sideOffset={6}
              collisionPadding={8}
              data-overlay-interaction-root=""
              className="isolate z-[300]"
            >
              <Popover.Popup
                data-overlay-interaction-root=""
                data-slot="picker-popover"
                className="gmed-picker-paper rounded-xl border border-border bg-popover text-popover-foreground shadow-lg outline-none"
              >
                <div
                  data-slot="picker-layout"
                  className="flex flex-col"
                >
                  <div
                    data-slot="picker-content"
                    className={cn(
                      "flex",
                      type === "datetime-local" && isCompactPicker ? "flex-col" : "flex-row",
                    )}
                  >
                    {type !== "time" ? (
                      <PickerCalendar
                        value={calendarValue}
                        lang={effectiveLang}
                        minDate={minBound}
                        maxDate={maxBound}
                        displayWeekNumber={!isCompactPicker}
                        onSelect={handleCalendarSelect}
                      />
                    ) : null}

                    {type === "datetime-local" ? (
                      <div
                        data-slot="picker-divider"
                        className={cn(
                          "bg-border shrink-0",
                          isCompactPicker ? "h-px w-full" : "w-px self-stretch",
                        )}
                      />
                    ) : null}

                    {type !== "date" ? (
                      <PickerTimeColumns
                        hours={segments.hours}
                        minutes={segments.minutes}
                        minutesStep={minutesStep}
                        localeText={localeText}
                        isHourDisabled={isHourDisabled}
                        isMinuteDisabled={isMinuteDisabled}
                        onSelectHour={handleSelectHour}
                        onSelectMinute={handleSelectMinute}
                      />
                    ) : null}
                  </div>

                  {type !== "date" ? (
                    <div
                      data-slot="picker-actions"
                      className="flex items-center justify-end gap-1.5 border-t border-border px-2.5 py-2"
                    >
                      <button
                        type="button"
                        data-slot="picker-action"
                        onClick={handleCancelPopover}
                        className="inline-flex h-8 items-center justify-center rounded-md px-3 text-xs font-medium text-foreground transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {localeText.cancelButtonLabel}
                      </button>
                      <button
                        type="button"
                        data-slot="picker-action"
                        onClick={handleAcceptPopover}
                        className="inline-flex h-8 items-center justify-center rounded-md bg-primary px-3 text-xs font-medium text-primary-foreground transition-colors hover:opacity-90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {localeText.okButtonLabel}
                      </button>
                    </div>
                  ) : null}
                </div>
              </Popover.Popup>
            </Popover.Positioner>
          </Popover.Portal>
        </Popover.Root>
      </div>
    </span>
  )
}
