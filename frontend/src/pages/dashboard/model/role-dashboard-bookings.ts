import { addDaysToDateKey, appDateKey } from "@/lib/app-time-zone";

export type DashboardBookingKind =
  | "answer_booking"
  | "replace_interpreter"
  | "clarification_open"
  | "accepted_booking";

const KIND_ORDER: Record<DashboardBookingKind, number> = {
  answer_booking: 0,
  replace_interpreter: 0,
  clarification_open: 1,
  accepted_booking: 2,
};

export type DashboardBookingItem = {
  id: string;
  kind: DashboardBookingKind;
  title: string;
  date: string;
  timeStart: string | null;
  patientName: string;
  interpreterName: string | null;
};

export type DashboardAppointmentRow = {
  id: string;
  title: string;
  date: string;
  time_start: string | null;
  status: string;
  patient_name: string;
  interpreter_id: string | null;
  interpreter_name: string | null;
  interpreter_response: string | null;
  is_blocked?: boolean;
  can_assign_interpreter?: boolean;
};

const BOOKING_ROLES = new Set(["interpreter", "teamlead_interpreter"]);

const BOOKING_WINDOW_DAYS = 60;

export function roleHasDashboardBookings(role: string | null | undefined): boolean {
  return Boolean(role && BOOKING_ROLES.has(role));
}

export function dashboardBookingsPath(now: Date = new Date()): string {
  const from = appDateKey(now);
  const to = addDaysToDateKey(from, BOOKING_WINDOW_DAYS);
  return `/appointments?date_from=${from}&date_to=${to}`;
}

function isOpen(row: DashboardAppointmentRow): boolean {
  return !row.is_blocked && row.status !== "completed" && row.status !== "cancelled";
}

export function roleDashboardBookingItems(
  rows: readonly DashboardAppointmentRow[],
  userId: string | null | undefined,
  role: string | null | undefined,
  limit = 4,
): DashboardBookingItem[] {
  if (!userId || !roleHasDashboardBookings(role)) return [];
  const items: DashboardBookingItem[] = [];
  for (const row of rows) {
    if (!isOpen(row) || !row.interpreter_id) continue;
    const response = row.interpreter_response ?? "pending";
    let kind: DashboardBookingKind | null = null;
    if (row.interpreter_id === userId && response === "pending") {
      kind = "answer_booking";
    } else if (row.interpreter_id === userId && response === "discussion_requested") {
      kind = "clarification_open";
    } else if (row.interpreter_id === userId && response === "accepted") {
      kind = "accepted_booking";
    } else if (
      role === "teamlead_interpreter" &&
      response === "declined" &&
      row.can_assign_interpreter === true
    ) {
      kind = "replace_interpreter";
    }
    if (!kind) continue;
    items.push({
      id: row.id,
      kind,
      title: row.title,
      date: row.date,
      timeStart: row.time_start,
      patientName: row.patient_name,
      interpreterName: row.interpreter_name,
    });
  }
  return items
    .sort(
      (left, right) =>
        KIND_ORDER[left.kind] - KIND_ORDER[right.kind]
        || `${left.date}${left.timeStart ?? ""}`.localeCompare(`${right.date}${right.timeStart ?? ""}`),
    )
    .slice(0, Math.max(0, limit));
}
