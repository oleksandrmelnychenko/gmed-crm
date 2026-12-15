import type { SetStateAction } from "react";

import {
  appointmentCoversDay,
  appointmentTouchesRange,
} from "./appointment-span";
import {
  initialCalendarVisibleRange,
  readStoredCalendarDate,
  readStoredCalendarView,
} from "./date-time";
import type {
  AppointmentListItem,
  CalendarView,
  FiltersState,
  OperationalScope,
  SchedulerQuickScope,
} from "./types";

export const ACTIVE_APPOINTMENT_STATUSES = new Set([
  "planned",
  "confirmed",
  "in_progress",
]);

export const DEFAULT_FILTERS: FiltersState = {
  search: "",
  appointmentType: "",
  carePathKind: "",
  status: "",
  patientId: "",
  orderId: "",
  providerId: "",
  providerTaxonomyNodeId: "",
  doctorId: "",
  ownerUserId: "",
  interpreterId: "",
  dateFrom: "",
  dateTo: "",
};

export const APPOINTMENT_REALTIME_EVENTS = [
  "appointment.created",
  "appointment.updated",
  "appointment.deleted",
  "appointment.status_changed",
  "appointment_checklist.created",
  "appointment_checklist.completed",
  "appointment_request.created",
  "appointment_request.reviewed",
  "appointment_request.converted",
  "appointment_request.cancelled",
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "reminder.created",
  "reminder.sent",
  "reminder.completed",
  "task.created",
  "task.status_changed",
  "concierge_operational_item.created",
  "concierge_operational_item.updated",
  "concierge_operational_item.deleted",
  "concierge_operational_item.archived",
  "concierge_operational_item.restored",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
  "workflow_checklist_item.updated",
  "video_call.ringing",
  "video_call.updated",
  "video_call.ended",
] as const;

export type StaffAppointmentsPageState = {
  calendarView: CalendarView;
  calendarDate: string;
  filters: FiltersState;
  operationalScope: OperationalScope;
  requestActionBusy: string;
  visibleDateFrom: string;
  visibleDateTo: string;
};

export type StaffAppointmentsPagePatch =
  | Partial<StaffAppointmentsPageState>
  | ((current: StaffAppointmentsPageState) => Partial<StaffAppointmentsPageState>);

export function createInitialStaffAppointmentsPageState(): StaffAppointmentsPageState {
  const calendarView = readStoredCalendarView();
  const calendarDate = readStoredCalendarDate();
  const visibleRange = initialCalendarVisibleRange(calendarView, calendarDate);
  return {
    calendarView,
    calendarDate,
    filters: DEFAULT_FILTERS,
    operationalScope: "all",
    requestActionBusy: "",
    visibleDateFrom: visibleRange.dateFrom,
    visibleDateTo: visibleRange.dateTo,
  };
}

export function staffAppointmentsPageReducer(
  state: StaffAppointmentsPageState,
  patch: StaffAppointmentsPagePatch,
): StaffAppointmentsPageState {
  const nextPatch = typeof patch === "function" ? patch(state) : patch;
  const changed = (
    Object.keys(nextPatch) as Array<keyof StaffAppointmentsPageState>
  ).some((key) => !Object.is(state[key], nextPatch[key]));

  return changed ? { ...state, ...nextPatch } : state;
}

export function createStaffAppointmentsPageFieldPatch<
  K extends keyof StaffAppointmentsPageState,
>(
  field: K,
  value: SetStateAction<StaffAppointmentsPageState[K]>,
): StaffAppointmentsPagePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (
            value as (
              previous: StaffAppointmentsPageState[K],
            ) => StaffAppointmentsPageState[K]
          )(current[field])
        : value;
    return { [field]: nextValue } as Partial<StaffAppointmentsPageState>;
  };
}

export function buildAttentionQuery(appointmentsQuery: string): string {
  return appointmentsQuery.includes("?")
    ? appointmentsQuery.replace(
        "/appointments?",
        "/appointments/meta/attention?",
      )
    : `${appointmentsQuery}/meta/attention`;
}

export function resolveSchedulerQuickScope({
  filters,
  todayDate,
  weekStart,
  weekEnd,
  mineFilterActive,
}: {
  filters: FiltersState;
  todayDate: string;
  weekStart: string;
  weekEnd: string;
  mineFilterActive: boolean;
}): SchedulerQuickScope {
  if (filters.dateFrom === todayDate && filters.dateTo === todayDate) {
    return "today";
  }
  if (filters.dateFrom === weekStart && filters.dateTo === weekEnd) {
    return "week";
  }
  if (mineFilterActive) {
    return "mine";
  }
  if (filters.appointmentType === "medical") {
    return "medical";
  }
  if (filters.appointmentType === "non_medical") {
    return "non_medical";
  }
  if (filters.appointmentType === "internal") {
    return "internal";
  }
  return "all";
}

export function countActiveMobileAgendaFilters({
  filters,
  todayDate,
  weekStart,
  weekEnd,
}: {
  filters: FiltersState;
  todayDate: string;
  weekStart: string;
  weekEnd: string;
}): number {
  const baseCount = [
    filters.status,
    filters.appointmentType,
    filters.carePathKind,
    filters.patientId,
    filters.providerId,
    filters.providerTaxonomyNodeId,
    filters.doctorId,
    filters.ownerUserId,
    filters.interpreterId,
  ].filter(Boolean).length;

  const hasCustomDateRange =
    Boolean(filters.dateFrom || filters.dateTo) &&
    !(filters.dateFrom === todayDate && filters.dateTo === todayDate) &&
    !(filters.dateFrom === weekStart && filters.dateTo === weekEnd);

  return baseCount + (hasCustomDateRange ? 1 : 0);
}

export function summarizeScopedAppointments({
  scopedAppointments,
  activeOperationalScope,
  todayDate,
  weekStart,
  weekEnd,
}: {
  scopedAppointments: AppointmentListItem[];
  activeOperationalScope: OperationalScope;
  todayDate: string;
  weekStart: string;
  weekEnd: string;
}) {
  const queueCandidates: AppointmentListItem[] = [];
  let todayCount = 0;
  let activeCount = 0;
  let pendingCount = 0;
  let mobilePendingCount = 0;
  let mobileWeekCount = 0;

  for (const item of scopedAppointments) {
    if (appointmentCoversDay(item, todayDate)) todayCount += 1;
    if (ACTIVE_APPOINTMENT_STATUSES.has(item.status)) {
      activeCount += 1;
    }
    if (item.interpreter_response === "pending") pendingCount += 1;
    if (activeOperationalScope === "all" ? item.status !== "cancelled" : true) {
      queueCandidates.push(item);
    }
    if (item.status !== "cancelled" && item.interpreter_response === "pending") {
      mobilePendingCount += 1;
    }
    if (
      item.status !== "cancelled" &&
      appointmentTouchesRange(item, weekStart, weekEnd)
    ) {
      mobileWeekCount += 1;
    }
  }

  return {
    todayAppointments: todayCount,
    activeAppointments: activeCount,
    pendingInterpreterResponses: pendingCount,
    queueAppointments: queueCandidates
      .toSorted((left, right) =>
        `${left.date}${left.time_start ?? ""}`.localeCompare(
          `${right.date}${right.time_start ?? ""}`,
        ),
      )
      .slice(0, 10),
    mobileAgendaPendingCount: mobilePendingCount,
    mobileAgendaWeekCount: mobileWeekCount,
  };
}
