import { appDateTimeFormat, dateOrInstant, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { getLang, t as translateCatalog, useLanguageBound } from "@/lib/i18n";
import { formatMoneyAmount, formatMoneyLabel } from "@/lib/money";

import {
  appointmentContinuationLabel,
  isMultiDayAppointment,
  multiDayAppointmentLabel,
} from "./appointment-span";

function appointmentRuntimeTranslations() {
  return translateCatalog(getLang());
}

export function appointmentRuntimeLocale() {
  return getLang() === "ru" ? "ru-RU" : "de-DE";
}

/** The weekday and "DD.MM.YYYY" of an appointment day ("Mo., 13.04.2026"). */
export function formatAppointmentDateLabel(date: string) {
  const day = formatAppDate(date);
  if (!day) return date;
  const weekday = appDateTimeFormat(appointmentRuntimeLocale(), { weekday: "short" }).format(
    dateOrInstant(date),
  );
  return `${weekday}, ${day}`;
}

/** "DD.MM.YYYY HH:mm" in Berlin time. */
export function formatAppointmentDateTimeLabel(
  dateTime: string | null | undefined,
) {
  if (!dateTime) return appointmentRuntimeTranslations().common_not_set;
  return formatAppDateTime(dateTime) || dateTime;
}

export function formatAppointmentSlotLabel(item: {
  date: string;
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
}) {
  // A visit over several days: «Di., 01.12.2026 · 20:00 – Mi., 02.12.2026 10:00».
  if (isMultiDayAppointment(item)) {
    return multiDayAppointmentLabel(item, formatAppointmentDateLabel);
  }
  return item.time_start
    ? `${formatAppointmentDateLabel(item.date)} · ${item.time_start}${item.time_end ? ` - ${item.time_end}` : ""}`
    : formatAppointmentDateLabel(item.date);
}

/**
 * The slot of a visit as shown under one day of a day-by-day list: the whole
 * slot on its first day, on a later day of a visit over several days only
 * its end («до Mi., 02.12.2026 10:00»).
 */
export function formatAppointmentDaySlotLabel(
  item: {
    date: string;
    end_date?: string | null;
    time_start: string | null;
    time_end: string | null;
  },
  day: string,
) {
  if (!isMultiDayAppointment(item) || day <= item.date) {
    return formatAppointmentSlotLabel(item);
  }
  return appointmentContinuationLabel(
    item,
    formatAppointmentDateLabel,
    appointmentRuntimeTranslations().appointments_until,
  );
}

/** Interpreter hours with a decimal comma ("1,5 ч"), like the order lines. */
export function formatInterpreterHours(value: string | number | null | undefined) {
  const numeric =
    typeof value === "number" ? value : Number(String(value ?? "").trim().replace(",", "."));
  if (value === null || value === undefined || String(value).trim() === "" || !Number.isFinite(numeric)) {
    return String(value ?? "");
  }
  return numeric.toLocaleString("de-DE", { maximumFractionDigits: 2 });
}

export function formatAppointmentMoneyLabel(
  value: string | null,
  currency = "EUR",
) {
  if (!value) return appointmentRuntimeTranslations().common_not_set;
  const numeric = Number(value);
  if (Number.isNaN(numeric)) return `${value} ${currency}`;
  // Owner money format in every UI language: "1.234,56 €".
  try {
    return formatMoneyAmount(numeric, currency || "EUR");
  } catch {
    return formatMoneyLabel(numeric, currency);
  }
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useAppointmentFormatters()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const APPOINTMENT_FORMATTER_LANGUAGE_HELPERS = {
  appointmentRuntimeLocale,
  formatAppointmentDateLabel,
  formatAppointmentDateTimeLabel,
  formatAppointmentDaySlotLabel,
  formatAppointmentMoneyLabel,
  formatAppointmentSlotLabel,
};

export function useAppointmentFormatters() {
  return useLanguageBound(APPOINTMENT_FORMATTER_LANGUAGE_HELPERS);
}
