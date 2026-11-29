import { addDaysToDateKey, appDateKey } from "@/lib/app-time-zone";

import { normalizeAppointmentEndDate } from "./appointment-span";

/**
 * The visits the signed-in interpreter is booked on, with the answer given to
 * each (owner 2026-11-28): the calendar shows one week, a booking for a later
 * week still has to be seen and answered.
 */
export type OwnBookingResponse = "pending" | "discussion_requested" | "accepted" | "declined";

export type OwnBooking = {
  id: string;
  title: string;
  date: string;
  /** The visit's last day when it ends on a later day than `date`, else null. */
  endDate: string | null;
  timeStart: string | null;
  timeEnd: string | null;
  patientName: string;
  response: OwnBookingResponse;
};

/** The fields of an appointment list row the bookings read. */
export type OwnBookingRow = {
  id: string;
  title: string;
  date: string;
  end_date?: string | null;
  time_start: string | null;
  time_end?: string | null;
  status: string;
  patient_name: string;
  interpreter_id: string | null;
  interpreter_response: string | null;
  is_blocked?: boolean;
};

/** Days ahead the list looks so far-out bookings are not silently hidden. */
const BOOKING_WINDOW_DAYS = 180;

/** Not answered first, then what waits for the coordinator, then the rest. */
const RESPONSE_ORDER: Record<OwnBookingResponse, number> = {
  pending: 0,
  discussion_requested: 1,
  accepted: 2,
  declined: 3,
};

export function ownBookingsPath(now: Date = new Date(), interpreterId?: string | null): string {
  const from = appDateKey(now);
  const to = addDaysToDateKey(from, BOOKING_WINDOW_DAYS);
  const base = `/appointments?date_from=${from}&date_to=${to}`;
  return interpreterId ? `${base}&interpreter_id=${encodeURIComponent(interpreterId)}` : base;
}

function bookingResponse(value: string | null): OwnBookingResponse {
  return value === "accepted" || value === "declined" || value === "discussion_requested"
    ? value
    : "pending";
}

export function ownInterpreterBookings(
  rows: readonly OwnBookingRow[],
  userId: string | null | undefined,
): OwnBooking[] {
  if (!userId) return [];
  return rows
    .filter(
      (row) =>
        row.interpreter_id === userId
        && !row.is_blocked
        && row.status !== "completed"
        && row.status !== "cancelled",
    )
    .map((row) => ({
      id: row.id,
      title: row.title,
      date: row.date,
      endDate: normalizeAppointmentEndDate(row.date, row.end_date),
      timeStart: row.time_start,
      timeEnd: row.time_end ?? null,
      patientName: row.patient_name,
      response: bookingResponse(row.interpreter_response),
    }))
    .sort(
      (left, right) =>
        RESPONSE_ORDER[left.response] - RESPONSE_ORDER[right.response]
        || `${left.date}${left.timeStart ?? ""}`.localeCompare(`${right.date}${right.timeStart ?? ""}`),
    );
}

export function ownBookingsWaiting(bookings: readonly OwnBooking[]): number {
  return bookings.filter((booking) => booking.response === "pending").length;
}

export function ownBookingTone(response: OwnBookingResponse) {
  if (response === "accepted") return "success" as const;
  if (response === "declined") return "error" as const;
  if (response === "discussion_requested") return "info" as const;
  return "warning" as const;
}

export function ownBookingLabel(response: OwnBookingResponse, de: boolean): string {
  if (response === "accepted") return de ? "Zugesagt" : "Принят";
  if (response === "declined") return de ? "Abgelehnt" : "Отклонён";
  if (response === "discussion_requested") return de ? "Rückfrage" : "Уточнение";
  return de ? "Antwort steht aus" : "Ждёт вашего ответа";
}
