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

export function formatAppointmentDateLabel(date: string) {
  const day = formatAppDate(date);
  if (!day) return date;
  const weekday = appDateTimeFormat(appointmentRuntimeLocale(), { weekday: "short" }).format(
    dateOrInstant(date),
  );
  return `${weekday}, ${day}`;
}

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
  if (isMultiDayAppointment(item)) {
    return multiDayAppointmentLabel(item, formatAppointmentDateLabel);
  }
  return item.time_start
    ? `${formatAppointmentDateLabel(item.date)} · ${item.time_start}${item.time_end ? ` - ${item.time_end}` : ""}`
    : formatAppointmentDateLabel(item.date);
}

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
  try {
    return formatMoneyAmount(numeric, currency || "EUR");
  } catch {
    return formatMoneyLabel(numeric, currency);
  }
}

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
