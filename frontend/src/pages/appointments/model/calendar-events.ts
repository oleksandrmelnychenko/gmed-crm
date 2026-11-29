import type { EventInput } from "@fullcalendar/react";

import { addDaysToDateKey } from "@/lib/app-time-zone";
import {
  appointmentLastDay,
  isMultiDayAppointment,
} from "@/pages/appointments/model/appointment-span";
import { canRescheduleAppointmentItem } from "@/pages/appointments/model/selectors";
import type {
  AppointmentListItem,
  CalendarEventExtendedProps,
} from "@/pages/appointments/model/types";

function appointmentEventClass(item: AppointmentListItem) {
  if (item.is_blocked) return "fc-apt-event-blocked";
  switch (item.status) {
    case "completed":
      return "fc-apt-event-status-completed";
    case "cancelled":
      return "fc-apt-event-status-cancelled";
    case "in_progress":
      return "fc-apt-event-status-in-progress";
    case "confirmed":
      return "fc-apt-event-status-confirmed";
    default:
      return "fc-apt-event-status-planned";
  }
}

export function toCalendarEvent(
  item: AppointmentListItem,
  canEditSchedule: boolean,
): EventInput {
  const timed = Boolean(item.time_start);
  const lastDay = appointmentLastDay(item);
  // A visit over several days ends on its last day; an all-day event ends
  // exclusively, on the day after it. A timed one without an end time takes
  // its last day in full.
  let end: string | undefined;
  if (timed) {
    end = item.time_end
      ? `${lastDay}T${item.time_end}`
      : isMultiDayAppointment(item)
        ? `${addDaysToDateKey(lastDay, 1)}T00:00`
        : undefined;
  } else if (isMultiDayAppointment(item)) {
    end = addDaysToDateKey(lastDay, 1);
  }
  return {
    id: item.id,
    title: `${item.patient_pid} · ${item.title}`,
    start: timed ? `${item.date}T${item.time_start}` : item.date,
    end,
    allDay: !timed,
    editable: canRescheduleAppointmentItem(canEditSchedule, item),
    className: appointmentEventClass(item),
    extendedProps: {
      patientName: item.patient_name,
      patientPid: item.patient_pid,
      providerName: item.provider_name,
      doctorName: item.doctor_name,
      interpreterName: item.interpreter_name,
      ownerName: item.owner_name,
      location: item.location,
      appointmentType: item.type,
      appointmentStatus: item.status,
      recurrenceFrequency: item.recurrence_frequency,
      isBlocked: item.is_blocked,
    } satisfies CalendarEventExtendedProps,
  };
}
