import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  type SetStateAction,
} from "react";

import type { Translations } from "@/lib/i18n";
import { useAppointmentRequestsQueue } from "@/pages/appointments/data/use-appointment-requests-queue";
import { useAppointmentsSchedulerData } from "@/pages/appointments/data/use-appointments-scheduler-data";
import { toCalendarEvent } from "@/pages/appointments/model/calendar-events";
import { CALENDAR_STORAGE_VIEW_KEY } from "@/pages/appointments/model/constants";
import {
  currentDateInput,
  endOfWeekInput,
  startOfWeekInput,
  storeCalendarDate,
} from "@/pages/appointments/model/date-time";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  matchesOperationalScope,
  useOperationalScopeLabels,
} from "@/pages/appointments/model/operational-scopes";
import { buildAppointmentsQuery } from "@/pages/appointments/model/query-builders";
import {
  buildAttentionQuery,
  createInitialStaffAppointmentsPageState,
  createStaffAppointmentsPageFieldPatch,
  resolveSchedulerQuickScope,
  staffAppointmentsPageReducer,
  summarizeScopedAppointments,
} from "@/pages/appointments/model/scheduler-page-state";
import { useAppointmentSelectors } from "@/pages/appointments/model/selectors";
import type {
  CalendarView,
  FiltersState,
  OperationalScope,
  SchedulerQuickScope,
} from "@/pages/appointments/model/types";

type UseAppointmentSchedulerStateParams = {
  isMobile: boolean;
  appointmentsVersion: number;
  canEditSchedule: boolean;
  canReviewAppointmentRequests: boolean;
  userId?: string;
  userRole?: string;
  t: Translations;
  tr: Record<string, string>;
};

export function useAppointmentSchedulerState({
  isMobile,
  appointmentsVersion,
  canEditSchedule,
  canReviewAppointmentRequests,
  userId,
  userRole,
  t,
  tr,
}: UseAppointmentSchedulerStateParams) {
  const { operationalScopeOptions } = useOperationalScopeLabels();
  const { appointmentText, appointmentTypeLabel } = useAppointmentLabels();
  const { buildInterpreterMobileAgendaSections } = useAppointmentSelectors();

  const [pageState, dispatchPageState] = useReducer(
    staffAppointmentsPageReducer,
    undefined,
    createInitialStaffAppointmentsPageState,
  );
  const {
    calendarView,
    calendarDate,
    filters,
    operationalScope,
    requestActionBusy,
    visibleDateFrom,
    visibleDateTo,
  } = pageState;

  const setCalendarView = useCallback((value: SetStateAction<CalendarView>) => {
    dispatchPageState(
      createStaffAppointmentsPageFieldPatch("calendarView", value),
    );
  }, []);
  const setCalendarDate = useCallback((value: SetStateAction<string>) => {
    dispatchPageState(
      createStaffAppointmentsPageFieldPatch("calendarDate", value),
    );
  }, []);
  const setFilters = useCallback((value: SetStateAction<FiltersState>) => {
    dispatchPageState(createStaffAppointmentsPageFieldPatch("filters", value));
  }, []);
  const setOperationalScope = useCallback(
    (value: SetStateAction<OperationalScope>) => {
      dispatchPageState(
        createStaffAppointmentsPageFieldPatch("operationalScope", value),
      );
    },
    [],
  );
  const setRequestActionBusy = useCallback((value: SetStateAction<string>) => {
    dispatchPageState(
      createStaffAppointmentsPageFieldPatch("requestActionBusy", value),
    );
  }, []);
  const setVisibleDateRange = useCallback(
    (range: { dateFrom: string; dateTo: string }) => {
      dispatchPageState({
        visibleDateFrom: range.dateFrom,
        visibleDateTo: range.dateTo,
      });
    },
    [],
  );

  useEffect(() => {
    if (typeof window === "undefined") return;
    window.localStorage.setItem(CALENDAR_STORAGE_VIEW_KEY, calendarView);
    storeCalendarDate(calendarDate);
  }, [calendarDate, calendarView]);

  const deferredSearch = useDeferredValue(filters.search);
  const todayDate = currentDateInput();
  const weekStart = startOfWeekInput(todayDate);
  const weekEnd = endOfWeekInput(todayDate);

  const appointmentsQuery = useMemo(() => {
    const hasExplicitDateFilter = Boolean(filters.dateFrom || filters.dateTo);
    const queryDateFrom = hasExplicitDateFilter
      ? filters.dateFrom
      : isMobile
        ? ""
        : visibleDateFrom;
    const queryDateTo = hasExplicitDateFilter
      ? filters.dateTo
      : isMobile
        ? ""
        : visibleDateTo;
    return buildAppointmentsQuery({
      search: deferredSearch,
      appointmentType: filters.appointmentType,
      carePathKind: filters.carePathKind,
      status: filters.status,
      patientId: filters.patientId,
      orderId: filters.orderId,
      providerId: filters.providerId,
      providerTaxonomyNodeId: filters.providerTaxonomyNodeId,
      doctorId: filters.doctorId,
      ownerUserId: filters.ownerUserId,
      interpreterId: filters.interpreterId,
      dateFrom: queryDateFrom,
      dateTo: queryDateTo,
    });
  }, [
    deferredSearch,
    filters.appointmentType,
    filters.carePathKind,
    filters.status,
    filters.patientId,
    filters.orderId,
    filters.providerId,
    filters.providerTaxonomyNodeId,
    filters.doctorId,
    filters.ownerUserId,
    filters.interpreterId,
    filters.dateFrom,
    filters.dateTo,
    isMobile,
    visibleDateFrom,
    visibleDateTo,
  ]);

  const attentionQuery = useMemo(
    () => buildAttentionQuery(appointmentsQuery),
    [appointmentsQuery],
  );

  const {
    appointments,
    attentionItems,
    appointmentsLoading,
    appointmentsError,
    appointmentsAuxiliaryError,
    setAppointmentsError,
  } = useAppointmentsSchedulerData({
    appointmentsQuery,
    attentionQuery,
    appointmentsVersion,
    failedLoadMessage: tr.common_failed_load,
    attentionFailedMessage: t.appointments_attention_load_error,
  });

  const {
    appointmentRequests,
    appointmentRequestsLoading,
    appointmentRequestsError,
    setAppointmentRequestsError,
  } = useAppointmentRequestsQueue({
    enabled: canReviewAppointmentRequests,
    appointmentsVersion,
    failedLoadMessage: tr.common_failed_load,
  });

  const attentionIndex = useMemo(
    () => new Map(attentionItems.map((item) => [item.id, item])),
    [attentionItems],
  );
  const attentionIds = useMemo(
    () => new Set(attentionItems.map((item) => item.id)),
    [attentionItems],
  );
  const appointmentsIndex = useMemo(
    () => new Map(appointments.map((item) => [item.id, item])),
    [appointments],
  );

  const mineFilterActive = userId
    ? userRole === "interpreter"
      ? filters.interpreterId === userId
      : filters.ownerUserId === userId
    : false;
  const schedulerQuickScopeValue = resolveSchedulerQuickScope({
    filters,
    todayDate,
    weekStart,
    weekEnd,
    mineFilterActive,
  });

  const scopeOptions = operationalScopeOptions(userRole, tr);
  const activeOperationalScope = scopeOptions.some(
    (option) => option.id === operationalScope,
  )
    ? operationalScope
    : "all";
  const selectedOperationalScopeLabel =
    scopeOptions.find((option) => option.id === activeOperationalScope)
      ?.label ?? t.providers_all;
  const schedulerQuickScopeOptions: Array<{
    id: SchedulerQuickScope;
    label: string;
  }> = [
    { id: "all", label: t.providers_all },
    {
      id: "today",
      label: tr.appointments_today ?? appointmentText("appointments_today"),
    },
    {
      id: "week",
      label: tr.dash_this_week ?? appointmentText("appointments_this_week"),
    },
    ...(userId
      ? [
          {
            id: "mine" as const,
            label: appointmentText("appointments_mine"),
          },
        ]
      : []),
    { id: "medical", label: appointmentTypeLabel("medical", tr) },
    { id: "non_medical", label: appointmentTypeLabel("non_medical", tr) },
    { id: "internal", label: appointmentTypeLabel("internal", tr) },
  ];
  const selectedSchedulerQuickScopeLabel =
    schedulerQuickScopeOptions.find(
      (option) => option.id === schedulerQuickScopeValue,
    )?.label ?? t.providers_all;

  const scopedAppointments = useMemo(
    () =>
      appointments.filter((item) =>
        matchesOperationalScope(
          item,
          activeOperationalScope,
          userId,
          userRole,
          attentionIds,
        ),
      ),
    [activeOperationalScope, appointments, attentionIds, userId, userRole],
  );

  const {
    todayAppointments,
    queueAppointments,
    mobileAgendaPendingCount,
    mobileAgendaWeekCount,
  } = useMemo(
    () =>
      summarizeScopedAppointments({
        scopedAppointments,
        activeOperationalScope,
        todayDate,
        weekStart,
        weekEnd,
      }),
    [activeOperationalScope, scopedAppointments, todayDate, weekEnd, weekStart],
  );

  const mobileAgendaSections = useMemo(
    () =>
      isMobile
        ? buildInterpreterMobileAgendaSections(
            scopedAppointments,
            todayDate,
            t.appointments_today,
            { dateFrom: filters.dateFrom, dateTo: filters.dateTo },
          )
        : [],
    [
      buildInterpreterMobileAgendaSections,
      filters.dateFrom,
      filters.dateTo,
      isMobile,
      scopedAppointments,
      t.appointments_today,
      todayDate,
    ],
  );

  const calendarEvents = useMemo(
    () =>
      scopedAppointments.map((item) => toCalendarEvent(item, canEditSchedule)),
    [canEditSchedule, scopedAppointments],
  );

  return {
    calendarView,
    calendarDate,
    filters,
    requestActionBusy,
    setCalendarView,
    setCalendarDate,
    setFilters,
    setOperationalScope,
    setRequestActionBusy,
    setVisibleDateRange,
    todayDate,
    weekStart,
    weekEnd,
    appointments,
    appointmentsLoading,
    appointmentsError,
    appointmentsAuxiliaryError,
    setAppointmentsError,
    appointmentRequests,
    appointmentRequestsLoading,
    appointmentRequestsError,
    setAppointmentRequestsError,
    attentionIndex,
    appointmentsIndex,
    mineFilterActive,
    schedulerQuickScopeValue,
    scopeOptions,
    activeOperationalScope,
    selectedOperationalScopeLabel,
    schedulerQuickScopeOptions,
    selectedSchedulerQuickScopeLabel,
    todayAppointments,
    queueAppointments,
    mobileAgendaPendingCount,
    mobileAgendaWeekCount,
    mobileAgendaSections,
    calendarEvents,
  };
}
