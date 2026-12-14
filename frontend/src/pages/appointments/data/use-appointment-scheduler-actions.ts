import { useCallback, useState } from "react";
import type { EventDropInfo, EventResizeDoneInfo } from "@fullcalendar/react";

import {
  updateAppointmentSchedule,
  updateAppointmentStatus,
} from "@/pages/appointments/data/appointment-mutations";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  billingReversalRequestFromError,
  requestAppointmentBillingReversal,
} from "@/pages/appointments/model/billing-reversal-request";
import { statusActionKey } from "@/pages/appointments/model/form-factories";
import {
  useScheduleWarnings,
} from "@/pages/appointments/model/schedule-warnings";
import { rescheduledAppointmentSlot } from "@/pages/appointments/model/date-time";
import { canRescheduleAppointmentItem } from "@/pages/appointments/model/selectors";
import type {
  AppointmentListItem,
  AppointmentRecurringActionScope,
  AppointmentStatus,
} from "@/pages/appointments/model/types";

type UseAppointmentSchedulerActionsOptions = {
  appointments: AppointmentListItem[];
  appointmentsIndex: Map<string, AppointmentListItem>;
  canEditSchedule: boolean;
  selectedId: string;
  dictionary: Record<string, string>;
  onNotice: (notice: string) => void;
  onAppointmentsError: (message: string) => void;
  onDetailError: (message: string) => void;
  onRefreshAppointments: () => void;
  onRefreshDetail: () => void;
  onDismissQuickActionMenu: () => void;
};

export function useAppointmentSchedulerActions({
  appointments,
  appointmentsIndex,
  canEditSchedule,
  selectedId,
  dictionary,
  onNotice,
  onAppointmentsError,
  onDetailError,
  onRefreshAppointments,
  onRefreshDetail,
  onDismissQuickActionMenu,
}: UseAppointmentSchedulerActionsOptions) {
  const {
    buildLocalScheduleWarnings,
    buildScheduleNotice,
    formatScheduleConflictError,
  } = useScheduleWarnings();
  const { appointmentText } = useAppointmentLabels();
  const [actionBusy, setActionBusy] = useState("");

  const resetAppointmentSchedulerActionState = useCallback(() => {
    setActionBusy("");
  }, []);

  const handleInlineReschedule = useCallback(
    async (info: EventDropInfo | EventResizeDoneInfo) => {
      const source = appointmentsIndex.get(info.event.id);
      if (
        !source ||
        !canRescheduleAppointmentItem(canEditSchedule, source) ||
        !info.event.start
      ) {
        info.revert();
        onAppointmentsError(dictionary.common_failed_update);
        return;
      }
      const startDate = info.event.start;

      await runWithErrorHandling(
        async () => {
          const slot = rescheduledAppointmentSlot(source, {
            start: startDate,
            end: info.event.end,
            allDay: info.event.allDay,
          });
          const nextDate = slot.date;
          const nextTimeStart = slot.timeStart;
          const nextTimeEnd = slot.timeEnd;
          const nextEndDate = slot.endDate || null;
          const localWarnings = buildLocalScheduleWarnings(
            appointments,
            {
              appointmentId: source.id,
              date: nextDate,
              timeStart: nextTimeStart,
              timeEnd: nextTimeEnd,
              endDate: nextEndDate,
              ownerUserId: source.owner_user_id,
              providerId: source.provider_id,
              doctorId: source.doctor_id,
            },
            dictionary,
          );
          const result = await updateAppointmentSchedule({
            appointmentId: source.id,
            appointmentType: source.type,
            providerId: source.provider_id,
            doctorId: source.doctor_id,
            ownerUserId: source.owner_user_id,
            interpreterId: source.interpreter_id,
            title: source.title,
            date: nextDate,
            endDate: nextEndDate,
            timeStart: nextTimeStart || null,
            timeEnd: nextTimeEnd || null,
            location: source.location,
            skipMedicalProviderBinding:
              source.type === "medical" && !source.provider_id,
          });
          onNotice(buildScheduleNotice(result.conflicts, localWarnings));
          onRefreshAppointments();
          if (selectedId === source.id) onRefreshDetail();
        },
        (error) => {
          info.revert();
          onAppointmentsError(
            formatScheduleConflictError(error, dictionary.common_failed_update),
          );
        },
      );
    },
    [
      appointments,
      appointmentsIndex,
      buildLocalScheduleWarnings,
      buildScheduleNotice,
      canEditSchedule,
      dictionary,
      formatScheduleConflictError,
      onAppointmentsError,
      onNotice,
      onRefreshAppointments,
      onRefreshDetail,
      selectedId,
    ],
  );

  const performStatusChange = useCallback(
    async (
      appointmentId: string,
      status: AppointmentStatus,
      recurrenceScope: AppointmentRecurringActionScope = "single",
    ) => {
      onDismissQuickActionMenu();
      setActionBusy(statusActionKey(appointmentId, status, recurrenceScope));
      await runWithErrorHandling(
        async () => {
          await updateAppointmentStatus(appointmentId, status, recurrenceScope);
          onRefreshAppointments();
          if (selectedId === appointmentId) {
            onRefreshDetail();
          }
        },
        (error) => {
          const reversal =
            status === "cancelled"
              ? billingReversalRequestFromError(
                  error,
                  appointmentId,
                  recurrenceScope,
                  () => {
                    onRefreshAppointments();
                    if (selectedId === appointmentId) onRefreshDetail();
                  },
                )
              : null;
          if (reversal) {
            requestAppointmentBillingReversal(reversal);
            return;
          }
          const message = formatScheduleConflictError(
            error,
            appointmentText("appointments_failed_to_change_status"),
          );
          if (selectedId === appointmentId) {
            onDetailError(message);
          } else {
            onAppointmentsError(message);
          }
        },
        () => {
          setActionBusy("");
        },
      );
    },
    [
      appointmentText,
      formatScheduleConflictError,
      onAppointmentsError,
      onDetailError,
      onDismissQuickActionMenu,
      onRefreshAppointments,
      onRefreshDetail,
      selectedId,
    ],
  );

  const [pendingCancellation, setPendingCancellation] =
    useState<PendingAppointmentCancellation | null>(null);

  const requestStatusChange = useCallback(
    async (
      appointmentId: string,
      status: AppointmentStatus,
      recurrenceScope: AppointmentRecurringActionScope = "single",
    ) => {
      if (status !== "cancelled") {
        await performStatusChange(appointmentId, status, recurrenceScope);
        return;
      }
      onDismissQuickActionMenu();
      setPendingCancellation({
        appointmentId,
        recurrenceScope,
        title: appointmentsIndex.get(appointmentId)?.title ?? "",
        recurring: Boolean(appointmentsIndex.get(appointmentId)?.recurrence_frequency),
      });
    },
    [appointmentsIndex, onDismissQuickActionMenu, performStatusChange],
  );

  const dismissPendingCancellation = useCallback(() => {
    setPendingCancellation(null);
  }, []);

  const confirmPendingCancellation = useCallback(() => {
    const pending = pendingCancellation;
    setPendingCancellation(null);
    if (pending) {
      void performStatusChange(pending.appointmentId, "cancelled", pending.recurrenceScope);
    }
  }, [pendingCancellation, performStatusChange]);

  return {
    actionBusy,
    resetAppointmentSchedulerActionState,
    handleInlineReschedule,
    performStatusChange,
    requestStatusChange,
    pendingCancellation,
    dismissPendingCancellation,
    confirmPendingCancellation,
  };
}

export type PendingAppointmentCancellation = {
  appointmentId: string;
  recurrenceScope: AppointmentRecurringActionScope;
  title: string;
  recurring?: boolean;
};

export function appointmentCancellationConfirmation(
  pending: Pick<PendingAppointmentCancellation, "recurrenceScope" | "title" | "recurring">,
  text: (key: string, values?: Record<string, string | number>) => string,
): { title: string; message: string } {
  const values = { title: pending.title };
  if (pending.recurrenceScope === "following") {
    return {
      title: text("appointments_cancel_following_confirmation_title"),
      message: text("appointments_cancel_following_confirmation_message", values),
    };
  }
  if (pending.recurrenceScope === "series") {
    return {
      title: text("appointments_cancel_series_confirmation_title"),
      message: text("appointments_cancel_series_confirmation_message", values),
    };
  }
  return {
    title: text("appointments_cancel_confirmation_title"),
    message: text(
      pending.recurring
        ? "appointments_cancel_occurrence_confirmation_message"
        : "appointments_cancel_single_confirmation_message",
      values,
    ),
  };
}
