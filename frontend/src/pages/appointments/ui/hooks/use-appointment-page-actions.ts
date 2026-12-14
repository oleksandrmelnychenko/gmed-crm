import {
  useCallback,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import type {
  CalendarRef,
  DateSelectInfo,
  EventClickInfo,
  EventDisplayInfo,
} from "@fullcalendar/react";

import { clearApiCache } from "@/lib/api";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import {
  cancelAppointmentRequest,
  convertAppointmentRequest,
  deleteAppointment,
  reviewAppointmentRequest,
  type ConvertAppointmentRequestInput,
} from "@/pages/appointments/data/appointment-mutations";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import {
  CALENDAR_EVENT_MENU_BUTTON_ATTRIBUTE,
  useCalendarEventContent,
} from "@/pages/appointments/model/calendar-event-content";
import { calendarRangeSlot, toTimeInput } from "@/pages/appointments/model/date-time";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  applyAppointmentCreateContext,
  blankAppointmentFormForCurrentUser,
} from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import { APPOINTMENT_REALTIME_EVENTS } from "@/pages/appointments/model/scheduler-page-state";
import type {
  AppointmentFormState,
  AppointmentWorkspaceTab,
  CalendarEventExtendedProps,
} from "@/pages/appointments/model/types";
import type { QueueScheduleDraft } from "@/pages/appointments/ui/sheets/queue-sheet";

export type QuickCreateState = {
  seed: AppointmentFormState;
  anchor: { x: number; y: number };
};

type UseAppointmentPageActionsParams = {
  calendarRef: RefObject<CalendarRef | null>;
  detailOpen: boolean;
  selectedId: string;
  canCreate: boolean;
  canManageStatus: boolean;
  canOpenServicesTab: boolean;
  currentUserId?: string;
  currentUserRole?: string;
  createContextPatientId: string;
  createContextOrderId: string;
  tr: Record<string, string>;
  refreshAppointments: () => void;
  refreshDetail: () => void;
  openCalendarQuickActionLayerAt: (
    anchorEl: HTMLElement,
    appointmentId: string,
  ) => void;
  openCreateSeedSheet: (seed: AppointmentFormState) => void;
  openDetailSheet: (
    id: string,
    detailTabOverride?: AppointmentWorkspaceTab,
  ) => void;
  closeDetailWorkspace: (clearQuery?: boolean) => void;
  reportAppointmentsNotice: (message: string) => void;
  setRequestActionBusy: Dispatch<SetStateAction<string>>;
  setAppointmentRequestsError: Dispatch<SetStateAction<string>>;
  setQueueScheduleDraft: Dispatch<SetStateAction<QueueScheduleDraft | null>>;
};

export function useAppointmentPageActions({
  calendarRef,
  detailOpen,
  selectedId,
  canCreate,
  canManageStatus,
  canOpenServicesTab,
  currentUserId,
  currentUserRole,
  createContextPatientId,
  createContextOrderId,
  tr,
  refreshAppointments,
  refreshDetail,
  openCalendarQuickActionLayerAt,
  openCreateSeedSheet,
  openDetailSheet,
  closeDetailWorkspace,
  reportAppointmentsNotice,
  setRequestActionBusy,
  setAppointmentRequestsError,
  setQueueScheduleDraft,
}: UseAppointmentPageActionsParams) {
  const { appointmentText } = useAppointmentLabels();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { formatScheduleConflictError } = useScheduleWarnings();
  const { renderStaticCalendarEventContent } = useCalendarEventContent();

  const [quickCreate, setQuickCreate] = useState<QuickCreateState | null>(null);

  const handleCalendarSelect = useCallback(
    (info: DateSelectInfo) => {
      calendarRef.current?.getApi().unselect();
      if (!canCreate) return;
      const base = applyAppointmentCreateContext(
        blankAppointmentFormForCurrentUser(currentUserId, currentUserRole),
        { patientId: createContextPatientId, orderId: createContextOrderId },
      );
      const span = info.end ? info.end.getTime() - info.start.getTime() : 0;
      const dragged = span > 30 * 60 * 1000;
      const slot =
        info.allDay || dragged
          ? calendarRangeSlot({
              start: info.start,
              end: info.end,
              allDay: info.allDay,
            })
          : {
              ...calendarRangeSlot({
                start: info.start,
                end: null,
                allDay: false,
              }),
              timeEnd: toTimeInput(
                new Date(info.start.getTime() + 60 * 60 * 1000),
              ),
            };
      const seed: AppointmentFormState = { ...base, ...slot };
      if (seed.endDate) {
        openCreateSeedSheet(seed);
        return;
      }
      const event = info.jsEvent;
      setQuickCreate({
        seed,
        anchor: {
          x: event?.clientX ?? window.innerWidth / 2,
          y: event?.clientY ?? 120,
        },
      });
    },
    [
      calendarRef,
      canCreate,
      createContextOrderId,
      createContextPatientId,
      currentUserId,
      currentUserRole,
      openCreateSeedSheet,
    ],
  );

  const handleDeleteAppointment = useCallback(
    async (appointmentId: string) => {
      await deleteAppointment(appointmentId);
      clearApiCache(`/appointments/${appointmentId}`);
      clearApiCache("/appointments");
      closeDetailWorkspace();
      refreshAppointments();
      reportAppointmentsNotice(
        appointmentText("appointments_deleted_notice"),
      );
    },
    [
      appointmentText,
      closeDetailWorkspace,
      refreshAppointments,
      reportAppointmentsNotice,
    ],
  );

  const handleCancelAppointmentRequest = useCallback(
    async (requestId: string, reason: string) => {
      const busyKey = `${requestId}:cancelled`;
      setRequestActionBusy(busyKey);
      setAppointmentRequestsError("");
      await runWithErrorHandling(
        async () => {
          await cancelAppointmentRequest(requestId, reason);
          clearApiCache("/appointments/requests");
          reportAppointmentsNotice(
            appointmentText("appointments_request_cancelled_notice"),
          );
          refreshAppointments();
        },
        (error) => {
          setAppointmentRequestsError(
            appointmentActionErrorMessage(error, tr.common_failed_save),
          );
        },
        () => {
          setRequestActionBusy((current) =>
            current === busyKey ? "" : current,
          );
        },
      );
    },
    [
      appointmentActionErrorMessage,
      appointmentText,
      refreshAppointments,
      reportAppointmentsNotice,
      setAppointmentRequestsError,
      setRequestActionBusy,
      tr.common_failed_save,
    ],
  );

  const handleReviewAppointmentRequest = useCallback(
    async (requestId: string, status: "approved" | "rejected") => {
      const busyKey = `${requestId}:${status}`;
      setRequestActionBusy(busyKey);
      setAppointmentRequestsError("");

      await runWithErrorHandling(
        async () => {
          await reviewAppointmentRequest(requestId, status);
          clearApiCache("/appointments/requests");
          reportAppointmentsNotice(
            status === "approved"
              ? appointmentText("appointments_portal_request_approved")
              : appointmentText("appointments_portal_request_rejected"),
          );
          refreshAppointments();
        },
        (error) => {
          setAppointmentRequestsError(
            appointmentActionErrorMessage(error, tr.common_failed_save),
          );
        },
        () => {
          setRequestActionBusy((current) =>
            current === busyKey ? "" : current,
          );
        },
      );
    },
    [
      appointmentActionErrorMessage,
      appointmentText,
      refreshAppointments,
      reportAppointmentsNotice,
      setAppointmentRequestsError,
      setRequestActionBusy,
      tr.common_failed_save,
    ],
  );

  const handleConvertAppointmentRequest = useCallback(
    async (requestId: string, input: ConvertAppointmentRequestInput) => {
      const busyKey = `${requestId}:convert`;
      setRequestActionBusy(busyKey);
      setAppointmentRequestsError("");

      await runWithErrorHandling(
        async () => {
          const result = await convertAppointmentRequest(requestId, input);
          clearApiCache("/appointments");
          clearApiCache("/appointments/requests");
          reportAppointmentsNotice(
            appointmentText(
              "appointments_portal_request_scheduled_as_appointment",
            ),
          );
          setQueueScheduleDraft(null);
          refreshAppointments();
          openDetailSheet(result.appointment_id);
        },
        (error) => {
          setAppointmentRequestsError(
            formatScheduleConflictError(error, tr.common_failed_save),
          );
          throw error;
        },
        () => {
          setRequestActionBusy((current) =>
            current === busyKey ? "" : current,
          );
        },
      );
    },
    [
      appointmentText,
      formatScheduleConflictError,
      openDetailSheet,
      refreshAppointments,
      reportAppointmentsNotice,
      setAppointmentRequestsError,
      setQueueScheduleDraft,
      setRequestActionBusy,
      tr.common_failed_save,
    ],
  );

  const handleEditSaved = useCallback(
    (notice: string) => {
      reportAppointmentsNotice(notice);
      refreshAppointments();
      refreshDetail();
    },
    [refreshAppointments, refreshDetail, reportAppointmentsNotice],
  );

  const handleFollowUpVisitCreated = useCallback(
    ({ id, notice }: { id?: string; notice: string }) => {
      reportAppointmentsNotice(notice);
      refreshAppointments();
      if (id) {
        openDetailSheet(id);
      } else {
        refreshDetail();
      }
    },
    [openDetailSheet, refreshAppointments, refreshDetail, reportAppointmentsNotice],
  );

  useDebouncedRealtimeSubscription(
    APPOINTMENT_REALTIME_EVENTS,
    (_event, events) => {
      clearApiCache("/appointments");

      let shouldRefreshAppointments = false;
      let shouldRefreshDetail = false;

      for (const event of events) {
        const eventAppointmentId =
          typeof event.payload?.appointment_id === "string"
            ? event.payload.appointment_id
            : null;

        if (
          event.type === "appointment.deleted" &&
          detailOpen &&
          selectedId &&
          event.entity_id === selectedId
        ) {
          closeDetailWorkspace();
          shouldRefreshAppointments = true;
          continue;
        }

        if (event.entity_type === "concierge_service") {
          clearApiCache("/concierge-services");
          if (detailOpen) {
            shouldRefreshDetail = true;
          }
          continue;
        }

        if (
          event.entity_type === "appointment_checklist" ||
          event.entity_type === "reminder" ||
          event.entity_type === "task"
        ) {
          clearApiCache("/tasks");
          if (eventAppointmentId) {
            clearApiCache(`/appointments/${eventAppointmentId}/checklist`);
            clearApiCache(`/appointments/${eventAppointmentId}/reminders`);
          }
          if (detailOpen && selectedId && eventAppointmentId === selectedId) {
            shouldRefreshDetail = true;
          }
          shouldRefreshAppointments = true;
          continue;
        }

        if (
          event.entity_type === "appointment" &&
          detailOpen &&
          selectedId &&
          event.entity_id === selectedId
        ) {
          shouldRefreshDetail = true;
          continue;
        }

        shouldRefreshAppointments = true;
      }

      if (shouldRefreshDetail) {
        refreshDetail();
      }
      if (shouldRefreshAppointments) {
        refreshAppointments();
      }
    },
    250,
  );

  const handleEventClick = useCallback(
    (info: EventClickInfo) => {
      const menuButton =
        info.jsEvent.target instanceof Element
          ? info.jsEvent.target.closest<HTMLElement>(
              `[${CALENDAR_EVENT_MENU_BUTTON_ATTRIBUTE}]`,
            )
          : null;
      if (menuButton) {
        info.jsEvent.preventDefault();
        if (canManageStatus) {
          openCalendarQuickActionLayerAt(menuButton, info.event.id);
        }
        return;
      }
      const props = info.event.extendedProps as CalendarEventExtendedProps;
      openDetailSheet(
        info.event.id,
        props.appointmentType === "non_medical" && canOpenServicesTab
          ? "services"
          : undefined,
      );
    },
    [
      canManageStatus,
      canOpenServicesTab,
      openCalendarQuickActionLayerAt,
      openDetailSheet,
    ],
  );

  const calendarQuickActionsLabel = canManageStatus
    ? tr.appointments_quick_actions
    : undefined;
  const renderCalendarEventContent = useCallback(
    (arg: EventDisplayInfo) =>
      renderStaticCalendarEventContent(arg, tr, {
        quickActionsLabel: calendarQuickActionsLabel,
      }),
    [calendarQuickActionsLabel, renderStaticCalendarEventContent, tr],
  );

  return {
    quickCreate,
    setQuickCreate,
    handleCalendarSelect,
    handleDeleteAppointment,
    handleCancelAppointmentRequest,
    handleReviewAppointmentRequest,
    handleConvertAppointmentRequest,
    handleEditSaved,
    handleFollowUpVisitCreated,
    handleEventClick,
    renderCalendarEventContent,
  };
}
