import {
  appointmentLastDay,
  isMultiDayAppointment,
  type AppointmentSpanSource,
} from "@/pages/appointments/model/appointment-span";

export function shortDayLabel(key: string): string {
  return `${key.slice(8, 10)}.${key.slice(5, 7)}`;
}

export function multiDaySpanLabel(item: AppointmentSpanSource): string | null {
  if (!isMultiDayAppointment(item)) return null;
  const start = item.time_start?.slice(0, 5) ?? "";
  const end = start ? (item.time_end?.slice(0, 5) ?? "") : "";
  const from = [shortDayLabel(item.date), start].filter(Boolean).join(" ");
  const to = [shortDayLabel(appointmentLastDay(item)), end].filter(Boolean).join(" ");
  return `${from} – ${to}`;
}
