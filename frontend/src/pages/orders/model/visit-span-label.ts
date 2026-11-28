import {
  appointmentLastDay,
  isMultiDayAppointment,
  type AppointmentSpanSource,
} from "@/pages/appointments/model/appointment-span";

/** «01.12»: a day inside a span label. */
export function shortDayLabel(key: string): string {
  return `${key.slice(8, 10)}.${key.slice(5, 7)}`;
}

/**
 * «01.12 20:00 – 02.12 10:00» for a visit that ends on a later day than it
 * starts («01.12 – 03.12» without times); null for a visit of one day, whose
 * label stays the plain time range.
 */
export function multiDaySpanLabel(item: AppointmentSpanSource): string | null {
  if (!isMultiDayAppointment(item)) return null;
  const start = item.time_start?.slice(0, 5) ?? "";
  const end = start ? (item.time_end?.slice(0, 5) ?? "") : "";
  const from = [shortDayLabel(item.date), start].filter(Boolean).join(" ");
  const to = [shortDayLabel(appointmentLastDay(item)), end].filter(Boolean).join(" ");
  return `${from} – ${to}`;
}
