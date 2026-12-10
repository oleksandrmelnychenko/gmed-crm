import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import type {
  CalendarRef,
  DateSelectInfo,
  EventClickInfo,
  EventDisplayInfo,
} from "@fullcalendar/react";
import { AppointmentQuickCreate } from "./ui/scheduler/appointment-quick-create";
import { appointmentCoversDay, appointmentTouchesRange } from "./model/appointment-span";
import { calendarRangeSlot, toTimeInput } from "./model/date-time";
import {
  LoaderCircle,
} from "lucide-react";
import {
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useIsMobile } from "@/hooks/use-mobile";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { AppointmentBillingReversalDialog } from "@/pages/appointments/ui/shared/appointment-billing-reversal-dialog";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { formatUiText, useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import {
  appointmentReportActions,
  normalizeAppointmentWorkspaceTab,
  useAppointmentSelectors,
} from "@/pages/appointments/model/selectors";
import {
  appointmentPermissions,
  appointmentRecordPermissions,
  appointmentsReadOnlyScope,
  linkedPatientPermissions,
} from "@/pages/appointments/model/selectors";
import {
  currentDateInput,
  endOfWeekInput,
  initialCalendarVisibleRange,
  readStoredCalendarDate,
  storeCalendarDate,
  readStoredCalendarView,
  startOfWeekInput,
} from "@/pages/appointments/model/date-time";
import {
  useAppointmentFormatters,
} from "@/pages/appointments/model/runtime-formatters";

const ACTIVE_APPOINTMENT_STATUSES = new Set(["planned", "confirmed", "in_progress"]);
import {
  appointmentCreateContextFromSearch,
  appointmentReturnPath,
  applyAppointmentCreateContext,
  blankAppointmentForm,
  blankAppointmentFormForCurrentUser,
} from "@/pages/appointments/model/form-factories";
import {
  buildAppointmentsQuery,
} from "@/pages/appointments/model/query-builders";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import {
  activePatientAssigneeIds,
  canRemindAboutAppointment,
  isAppointmentTaskAssignableRole,
} from "@/pages/appointments/model/staff-roles";
import { toCalendarEvent } from "@/pages/appointments/model/calendar-events";
import {
  CALENDAR_EVENT_MENU_BUTTON_ATTRIBUTE,
  useCalendarEventContent,
} from "@/pages/appointments/model/calendar-event-content";
import { useAppointmentDetail } from "@/pages/appointments/data/use-appointment-detail";
import { useAppointmentLinkedPatientAssignment } from "@/pages/appointments/data/use-appointment-linked-patient-assignment";
import { useAppointmentLinkedRecords } from "@/pages/appointments/data/use-appointment-linked-records";
import { useAppointmentLinkedPatient } from "@/pages/appointments/data/use-appointment-linked-patient";
import { useAppointmentsMetadata } from "@/pages/appointments/data/use-appointments-metadata";
import {
  appointmentCancellationConfirmation,
  useAppointmentSchedulerActions,
} from "@/pages/appointments/data/use-appointment-scheduler-actions";
import { useAppointmentRequestsQueue } from "@/pages/appointments/data/use-appointment-requests-queue";
import { useAppointmentsSchedulerData } from "@/pages/appointments/data/use-appointments-scheduler-data";
import { useProviderDoctorOptions } from "@/pages/appointments/data/use-provider-doctor-options";
import {
  convertAppointmentRequest,
  deleteAppointment,
  cancelAppointmentRequest,
  reviewAppointmentRequest,
  type ConvertAppointmentRequestInput,
} from "@/pages/appointments/data/appointment-mutations";
import {
  matchesOperationalScope,
  useOperationalScopeLabels,
} from "@/pages/appointments/model/operational-scopes";
import {
  appointmentFilterControlClassName,
  appointmentSectionCardClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import {
  patientName,
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import {
  useAppointmentWorkflowHelpers,
} from "@/pages/appointments/model/workflow-helpers";
import {
  useAppointmentQueryActions,
  useAppointmentRouteHydration,
} from "@/pages/appointments/ui/hooks/use-appointment-route-sync";
import { useAppointmentCalendarQuickActions } from "@/pages/appointments/ui/hooks/use-appointment-calendar-quick-actions";
import { useAppointmentLinkedSheetState } from "@/pages/appointments/ui/hooks/use-appointment-linked-sheet-state";
import { useAppointmentOverlayState } from "@/pages/appointments/ui/hooks/use-appointment-overlay-state";
import { useAppointmentSchedulerControls } from "@/pages/appointments/ui/hooks/use-appointment-scheduler-controls";
import { useAppointmentWorkspaceSession } from "@/pages/appointments/ui/hooks/use-appointment-workspace-session";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { AppointmentsPageChrome } from "@/pages/appointments/ui/scheduler/appointments-page-chrome";
import {
  AppointmentsSchedulerSurface,
  preloadSchedulerQueueSheet,
  preloadSchedulerSearchSheet,
} from "@/pages/appointments/ui/scheduler/appointments-scheduler-surface";
import type { QueueScheduleDraft } from "@/pages/appointments/ui/sheets/queue-sheet";
import { CreateSheetLayer, preloadCreateSheetLayer } from "@/pages/appointments/ui/sheets/create-sheet-layer";
import { OwnInterpreterBookingsPanel } from "@/pages/appointments/ui/sections/own-bookings-panel";
import { OwnInterpreterReportsPanel } from "@/pages/appointments/ui/sections/own-reports-panel";
import {
  LinkedDocumentsSheetLayer,
  LinkedPatientSheetLayer,
  LinkedProviderSheetLayer,
  LinkedRecordsSheetLayer,
  preloadLinkedDocumentsSheet,
  preloadLinkedPatientSheet,
  preloadLinkedProviderSheet,
  preloadLinkedRecordsSheet,
} from "@/pages/appointments/ui/sheets/linked-sheet-layers";
import { MobileDetailSheet, preloadMobileDetailSheet } from "@/pages/appointments/ui/sheets/mobile-detail-sheet";
import type {
  AppointmentCommunicationEntry,
  AppointmentFormState,
  AppointmentWorkspaceTab,
  AppointmentListItem,
  CalendarEventExtendedProps,
  CalendarView,
  ChecklistItem,
  ConciergeServiceEntry,
  FiltersState,
  HandoffStakeholder,
  OperationalScope,
  ReminderEntry,
  SchedulerQuickScope,
  StaffOption,
  TaskEntry,
} from "@/pages/appointments/model/types";
import {
  BILLING_HANDOFF_PREFIX,
  CALENDAR_STORAGE_VIEW_KEY,
  DOCTOR_FOLLOW_UP_PREFIX,
  EXTERNAL_HANDOFF_PREFIX,
  FINDINGS_CHECKLIST_PREFIX,
  FINDINGS_FOLLOW_UP_PREFIX,
  INCOMING_DATA_CHECKLIST_PREFIX,
  INCOMING_DATA_PREFIX,
  PACKAGE_END_FOLLOW_UP_PREFIX,
} from "@/pages/appointments/model/constants";
import {
  type PatientsDictionary,
} from "@/pages/patients";

const DEFAULT_FILTERS: FiltersState = {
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
const EMPTY_DETAIL_DERIVED_STATE = {
  handoffStakeholders: [] as HandoffStakeholder[],
  openChecklistCount: 0,
  openTaskCount: 0,
  pendingReminderCount: 0,
  doctorDirectedReminders: [] as ReminderEntry[],
  doctorDirectedTasks: [] as TaskEntry[],
  packageEndReminders: [] as ReminderEntry[],
  packageEndTasks: [] as TaskEntry[],
  externalCommunicationEntries: [] as AppointmentCommunicationEntry[],
  externalHandoffReminders: [] as ReminderEntry[],
  externalHandoffTasks: [] as TaskEntry[],
  billingHandoffReminders: [] as ReminderEntry[],
  billingHandoffTasks: [] as TaskEntry[],
  canShowBillingHandoffSection: false,
  findingsChecklist: [] as ChecklistItem[],
  findingsReminders: [] as ReminderEntry[],
  findingsTasks: [] as TaskEntry[],
  incomingDataChecklist: [] as ChecklistItem[],
  incomingDataReminders: [] as ReminderEntry[],
  incomingDataTasks: [] as TaskEntry[],
  doctorFollowUpAssignees: [] as StaffOption[],
  interpreterReportReady: true,
  readyConciergeServices: [] as ConciergeServiceEntry[],
  settledConciergeServices: [] as ConciergeServiceEntry[],
  openBillingHandoffTasks: [] as TaskEntry[],
  billingReadinessWarnings: [] as string[],
  completionWarnings: [] as string[],
};
const APPOINTMENT_REALTIME_EVENTS = [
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
] as const;

const loadDesktopDetailWorkspaceContent = () =>
  import("@/pages/appointments/ui/workspace/desktop-detail-workspace-content");
const loadPatientAppointmentsPage = () =>
  import("@/pages/patients/portal-appointments-page");

const LazyDesktopDetailWorkspaceContent = lazy(async () => {
  const mod = await loadDesktopDetailWorkspaceContent();
  return { default: mod.MemoizedAppointmentDesktopDetailWorkspaceContent };
});

const LazyPatientAppointmentsPage = lazy(async () => {
  const mod = await loadPatientAppointmentsPage();
  return { default: mod.PatientAppointmentsPage };
});

const createSheetInputClassName = appointmentFilterControlClassName;

type StaffAppointmentsPageState = {
  calendarView: CalendarView;
  calendarDate: string;
  filters: FiltersState;
  operationalScope: OperationalScope;
  requestActionBusy: string;
  visibleDateFrom: string;
  visibleDateTo: string;
};

type StaffAppointmentsPagePatch =
  | Partial<StaffAppointmentsPageState>
  | ((current: StaffAppointmentsPageState) => Partial<StaffAppointmentsPageState>);

function staffAppointmentsPageReducer(
  state: StaffAppointmentsPageState,
  patch: StaffAppointmentsPagePatch,
): StaffAppointmentsPageState {
  const nextPatch = typeof patch === "function" ? patch(state) : patch;
  const changed = (
    Object.keys(nextPatch) as Array<keyof StaffAppointmentsPageState>
  ).some((key) => !Object.is(state[key], nextPatch[key]));

  return changed ? { ...state, ...nextPatch } : state;
}

function createStaffAppointmentsPageFieldPatch<K extends keyof StaffAppointmentsPageState>(
  field: K,
  value: SetStateAction<StaffAppointmentsPageState[K]>,
): StaffAppointmentsPagePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: StaffAppointmentsPageState[K]) => StaffAppointmentsPageState[K])(current[field])
        : value;
    return { [field]: nextValue } as Partial<StaffAppointmentsPageState>;
  };
}

function useStaffAppointmentsPageContent() {
  const { operationalScopeOptions } = useOperationalScopeLabels();
  const { appointmentPluralText, appointmentText, appointmentTypeLabel } = useAppointmentLabels();
  const { buildHandoffStakeholders } = useAppointmentWorkflowHelpers();
  const { formatAppointmentDateTimeLabel: formatDateTimeLabel } = useAppointmentFormatters();
  const {
    buildAppointmentTimelineEvents,
    buildInterpreterMobileAgendaSections,
  } = useAppointmentSelectors();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { formatScheduleConflictError } = useScheduleWarnings();
  const { renderStaticCalendarEventContent } = useCalendarEventContent();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const tr = t as unknown as Record<string, string>;
  const [searchParams, setSearchParams] = useSearchParams();
  const detailTab = normalizeAppointmentWorkspaceTab(
    searchParams.get("detailTab"),
  );
  // A new appointment started from a patient or an order workspace keeps
  // that patient and order preselected.
  const {
    patientId: createContextPatientId,
    orderId: createContextOrderId,
  } = appointmentCreateContextFromSearch(searchParams);
  const returnToOrder = appointmentReturnPath(searchParams);
  // Set while closing the create sheet should lead back to the order: it was
  // opened from the order, or appointments were planned in a row.
  const leaveCreateSheetToOrderRef = useRef(false);
  const permissions = appointmentPermissions(user);
  const canSubmitOwnReports = hasCapability(user, "interpreters.hours.submit");
  const reportsFocusActive =
    canSubmitOwnReports && searchParams.get("focus") === "reports";
  const canOpenServicesTab =
    permissions.canViewConciergeServices || permissions.canManageConciergeBilling;
  const patientSheetPermissions = linkedPatientPermissions(user);
  const canReviewAppointmentRequests = permissions.canManageStatus;
  const isMobile = useIsMobile();
  const calendarRef = useRef<CalendarRef | null>(null);
  const [pageState, dispatchPageState] = useReducer(
    staffAppointmentsPageReducer,
    undefined,
    (): StaffAppointmentsPageState => {
      const calendarView = readStoredCalendarView();
      const calendarDate = readStoredCalendarDate();
      const visibleRange = initialCalendarVisibleRange(
        calendarView,
        calendarDate,
      );
      return {
        calendarView,
        calendarDate,
        filters: DEFAULT_FILTERS,
        operationalScope: "all",
        requestActionBusy: "",
        visibleDateFrom: visibleRange.dateFrom,
        visibleDateTo: visibleRange.dateTo,
      };
    },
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
  const setPageField = <K extends keyof StaffAppointmentsPageState>(
    field: K,
    value: SetStateAction<StaffAppointmentsPageState[K]>,
  ) => dispatchPageState(createStaffAppointmentsPageFieldPatch(field, value));
  const setCalendarView = (value: SetStateAction<CalendarView>) =>
    setPageField("calendarView", value);
  const setCalendarDate = (value: SetStateAction<string>) =>
    setPageField("calendarDate", value);
  const setFilters = useCallback((value: SetStateAction<FiltersState>) => {
    dispatchPageState(createStaffAppointmentsPageFieldPatch("filters", value));
  }, []);
  const setOperationalScope = (value: SetStateAction<OperationalScope>) =>
    setPageField("operationalScope", value);
  const setRequestActionBusy = (value: SetStateAction<string>) =>
    setPageField("requestActionBusy", value);
  const setVisibleDateRange = useCallback(
    (range: { dateFrom: string; dateTo: string }) => {
      dispatchPageState({
        visibleDateFrom: range.dateFrom,
        visibleDateTo: range.dateTo,
      });
    },
    [],
  );
  const [queueScheduleDraft, setQueueScheduleDraft] =
    useState<QueueScheduleDraft | null>(null);
  const deferredSearch = useDeferredValue(filters.search);
  const {
    appointmentsNotice,
    appointmentsVersion,
    detailOpen,
    setDetailOpen,
    selectedId,
    setSelectedId,
    detailVersion,
    followUpAssigneeId,
    setFollowUpAssigneeId,
    bumpAppointmentsVersion,
    bumpDetailVersion,
    reportAppointmentsNotice,
  } = useAppointmentWorkspaceSession();
  const {
    patients,
    providers,
    taxonomyNodes,
    interpreters,
    staff,
    metadataLoading,
    metadataError,
    providersError,
  } = useAppointmentsMetadata({
    failedLoadMessage: tr.common_failed_load,
  });
  const filterDoctors = useProviderDoctorOptions(filters.providerId);
  const {
    filtersModalOpen,
    searchModalOpen,
    queueModalOpen,
    createOpen,
    createSeed,
    createDraft,
    handleFiltersModalOpenChange,
    openFiltersModal,
    handleSearchModalOpenChange,
    openSearchModal,
    handleQueueModalOpenChange,
    openQueueModal,
    handleCreateOpenChange,
    handleCreateDraftChange,
    clearCreateDraft,
    openCreateSeedSheet,
  } = useAppointmentOverlayState({
    createBlankAppointmentForm: blankAppointmentForm,
    preloadCreateSheet: preloadCreateSheetLayer,
    preloadSearchSheet: preloadSchedulerSearchSheet,
    preloadQueueSheet: preloadSchedulerQueueSheet,
  });
  const {
    detailLoading,
    detailError,
    setDetailError,
    detail,
    detailAssignments,
    detailChecklist,
    detailReminders,
    detailReport,
    detailTasks,
    detailServices,
    detailCommunications,
    detailExtendedLoading,
    detailExtendedResourcesReady,
    detailDefaultAssigneeId,
    resetAppointmentDetailState,
  } = useAppointmentDetail({
    detailOpen,
    selectedId,
    detailVersion,
    detailTab,
    isMobile,
    permissions,
  });
  const requiresExtendedDetailResources =
    detailOpen && isMobile && Boolean(selectedId);
  const detailPermissions = appointmentRecordPermissions(permissions, detail);
  const {
    linkedPreviewOpen,
    linkedPreviewKind,
    linkedPreviewLabel,
    linkedPatientOpen,
    linkedPatientId,
    linkedPatientVersion,
    linkedProviderOpen,
    linkedProviderId,
    linkedDocumentsOpen,
    refreshLinkedPatient,
    resetLinkedSheetState,
    openLinkedPreview,
    handleLinkedPreviewOpenChange,
    handleLinkedPatientOpenChange,
    handleLinkedProviderOpenChange,
    handleLinkedDocumentsOpenChange,
  } = useAppointmentLinkedSheetState({
    detailId: detail?.id ?? null,
    detailPatientId: detail?.patient_id ?? null,
    detailOrderId: detail?.order_id ?? null,
    detailProviderId: detail?.provider_id ?? null,
    staffGo,
    preloadPatientSheet: preloadLinkedPatientSheet,
    preloadProviderSheet: preloadLinkedProviderSheet,
    preloadDocumentsSheet: preloadLinkedDocumentsSheet,
    preloadLinkedRecordsSheet,
  });
  const {
    linkedPatientDetailLoading,
    linkedPatientDetailError,
    linkedPatientDetail,
    linkedPatientAssignments,
    linkedPatientAssignableStaff,
  } = useAppointmentLinkedPatient({
    linkedPatientOpen,
    linkedPatientId,
    linkedPatientVersion,
    canViewAssignments: patientSheetPermissions.canViewAssignments,
    canManageAssignments: patientSheetPermissions.canManageAssignments,
    failedLoadMessage: t.common_failed_load,
  });
  const {
    linkedPatientSelectedAssignee,
    setLinkedPatientSelectedAssignee,
    linkedPatientAssignmentBusy,
    linkedPatientAssignmentError,
    handleAssignLinkedPatient,
  } = useAppointmentLinkedPatientAssignment({
    linkedPatientDetailId: linkedPatientDetail?.id ?? null,
    failedAssignMessage: t.common_failed_assign,
    onAssigned: refreshLinkedPatient,
  });
  const {
    linkedPreviewLoading,
    linkedPreviewError,
    linkedPreviewPayload,
    linkedProviderDetailLoading,
    linkedProviderDetailError,
    linkedProviderDetail,
    linkedDocumentsLoading,
    linkedDocumentsError,
    linkedDocumentsItems,
  } = useAppointmentLinkedRecords({
    detail,
    linkedPreviewOpen,
    linkedPreviewKind,
    linkedProviderOpen,
    linkedProviderId,
    linkedDocumentsOpen,
    failedLoadMessage: t.common_failed_load,
  });

  const todayDate = currentDateInput();
  const weekStart = startOfWeekInput(todayDate);
  const weekEnd = endOfWeekInput(todayDate);
  const appointmentsQuery = useMemo(
    () => {
      const hasExplicitDateFilter = Boolean(
        filters.dateFrom || filters.dateTo,
      );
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
    },
    [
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
    ],
  );
  const attentionQuery = useMemo(
    () =>
      appointmentsQuery.includes("?")
        ? appointmentsQuery.replace(
            "/appointments?",
            "/appointments/meta/attention?",
          )
        : `${appointmentsQuery}/meta/attention`,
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
  const mineFilterActive = user
    ? user.role === "interpreter"
      ? filters.interpreterId === user.id
      : filters.ownerUserId === user.id
    : false;
  const schedulerQuickScopeValue: SchedulerQuickScope =
    filters.dateFrom === todayDate && filters.dateTo === todayDate
      ? "today"
      : filters.dateFrom === weekStart && filters.dateTo === weekEnd
        ? "week"
        : mineFilterActive
          ? "mine"
          : filters.appointmentType === "medical"
            ? "medical"
            : filters.appointmentType === "non_medical"
              ? "non_medical"
              : filters.appointmentType === "internal"
                ? "internal"
                : "all";
  const taskAssignableStaff = useMemo(
    () =>
      staff.filter((member) =>
        isAppointmentTaskAssignableRole(member.role, user?.role),
      ),
    [staff, user?.role],
  );
  const billingStaff = useMemo(
    () => staff.filter((member) => member.role === "billing"),
    [staff],
  );
  // Reminder pickers offer only people who can work on the appointment.
  const patientAssigneeIds = useMemo(
    () => activePatientAssigneeIds(detailAssignments),
    [detailAssignments],
  );
  const conciergeStaff = useMemo(
    () => staff.filter((member) => member.role === "concierge"),
    [staff],
  );
  const nonMedicalProviders = useMemo(
    () => providers.filter((provider) => provider.provider_type === "non_medical"),
    [providers],
  );
  const canShowConciergeSection =
    permissions.canViewConciergeServices &&
    (detail?.type === "non_medical" || detailServices.length > 0);
  const scopeOptions = operationalScopeOptions(user?.role, tr);
  const activeOperationalScope = scopeOptions.some(
    (option) => option.id === operationalScope,
  )
    ? operationalScope
    : "all";
  const selectedOperationalScopeLabel =
    scopeOptions.find((option) => option.id === activeOperationalScope)?.label ??
    t.providers_all;
  const schedulerQuickScopeOptions: Array<{
    id: SchedulerQuickScope;
    label: string;
  }> = [
    {
      id: "all",
      label: t.providers_all,
    },
    {
      id: "today",
      label:
        tr.appointments_today ??
        appointmentText("appointments_today"),
    },
    {
      id: "week",
      label:
        tr.dash_this_week ??
        appointmentText("appointments_this_week"),
    },
    ...(user?.id
      ? [
          {
            id: "mine" as const,
            label: appointmentText("appointments_mine"),
          },
        ]
      : []),
    {
      id: "medical",
      label: appointmentTypeLabel("medical", tr),
    },
    {
      id: "non_medical",
      label: appointmentTypeLabel("non_medical", tr),
    },
    {
      id: "internal",
      label: appointmentTypeLabel("internal", tr),
    },
  ];
  const selectedSchedulerQuickScopeLabel =
    schedulerQuickScopeOptions.find(
      (option) => option.id === schedulerQuickScopeValue,
    )?.label ?? t.providers_all;
  const shouldBuildExtendedDetailDerivedState =
    Boolean(detail) &&
    (isMobile ||
      detailTab === "coordination" ||
      detailTab === "clinical" ||
      detailTab === "workflow" ||
      detailTab === "services");
  const {
    handoffStakeholders,
    openChecklistCount,
    openTaskCount,
    pendingReminderCount,
    doctorDirectedReminders,
    doctorDirectedTasks,
    packageEndReminders,
    packageEndTasks,
    externalCommunicationEntries,
    externalHandoffReminders,
    externalHandoffTasks,
    billingHandoffReminders,
    billingHandoffTasks,
    canShowBillingHandoffSection,
    findingsChecklist,
    findingsReminders,
    findingsTasks,
    incomingDataChecklist,
    incomingDataReminders,
    incomingDataTasks,
    doctorFollowUpAssignees,
    interpreterReportReady,
    readyConciergeServices,
    settledConciergeServices,
    openBillingHandoffTasks,
    billingReadinessWarnings,
    completionWarnings,
  } = useMemo(() => {
    if (!shouldBuildExtendedDetailDerivedState) {
      return EMPTY_DETAIL_DERIVED_STATE;
    }

    const handoffStakeholders =
      detail && !detail.is_blocked
          ? buildHandoffStakeholders(detail, detailAssignments, {
            patients_title: tr.patients_title,
            patients_assign_owner: tr.patients_assign_owner,
            role_interpreter: tr.role_interpreter,
          })
        : [];

    let openChecklistCount = 0;
    let openTaskCount = 0;
    let pendingReminderCount = 0;
    let serviceInFlightCount = 0;
    let openIncomingDataChecklistCount = 0;

    const findingsChecklist: ChecklistItem[] = [];
    const incomingDataChecklist: ChecklistItem[] = [];
    const doctorDirectedReminders: ReminderEntry[] = [];
    const packageEndReminders: ReminderEntry[] = [];
    const externalHandoffReminders: ReminderEntry[] = [];
    const billingHandoffReminders: ReminderEntry[] = [];
    const findingsReminders: ReminderEntry[] = [];
    const incomingDataReminders: ReminderEntry[] = [];
    const doctorDirectedTasks: TaskEntry[] = [];
    const packageEndTasks: TaskEntry[] = [];
    const externalHandoffTasks: TaskEntry[] = [];
    const billingHandoffTasks: TaskEntry[] = [];
    const openBillingHandoffTasks: TaskEntry[] = [];
    const findingsTasks: TaskEntry[] = [];
    const incomingDataTasks: TaskEntry[] = [];
    const externalCommunicationEntries: AppointmentCommunicationEntry[] = [];
    const readyConciergeServices: ConciergeServiceEntry[] = [];
    const settledConciergeServices: ConciergeServiceEntry[] = [];

    for (const item of detailChecklist) {
      if (!item.is_completed) {
        openChecklistCount += 1;
      }
      if (item.item_text.startsWith(FINDINGS_CHECKLIST_PREFIX)) {
        findingsChecklist.push(item);
      }
      if (item.item_text.startsWith(INCOMING_DATA_CHECKLIST_PREFIX)) {
        incomingDataChecklist.push(item);
        if (!item.is_completed) {
          openIncomingDataChecklistCount += 1;
        }
      }
    }

    for (const item of detailReminders) {
      const { title } = item;
      if (!item.is_completed) {
        pendingReminderCount += 1;
      }
      if (title.startsWith(DOCTOR_FOLLOW_UP_PREFIX)) {
        doctorDirectedReminders.push(item);
      }
      if (title.startsWith(PACKAGE_END_FOLLOW_UP_PREFIX)) {
        packageEndReminders.push(item);
      }
      if (title.startsWith(EXTERNAL_HANDOFF_PREFIX)) {
        externalHandoffReminders.push(item);
      }
      if (title.startsWith(BILLING_HANDOFF_PREFIX)) {
        billingHandoffReminders.push(item);
      }
      if (title.startsWith(FINDINGS_FOLLOW_UP_PREFIX)) {
        findingsReminders.push(item);
      }
      if (title.startsWith(INCOMING_DATA_PREFIX)) {
        incomingDataReminders.push(item);
      }
    }

    for (const item of detailTasks) {
      const { title } = item;
      const isOpenTask =
        item.status !== "completed" && item.status !== "cancelled";
      if (isOpenTask) {
        openTaskCount += 1;
      }
      if (title.startsWith(DOCTOR_FOLLOW_UP_PREFIX)) {
        doctorDirectedTasks.push(item);
      }
      if (title.startsWith(PACKAGE_END_FOLLOW_UP_PREFIX)) {
        packageEndTasks.push(item);
      }
      if (title.startsWith(EXTERNAL_HANDOFF_PREFIX)) {
        externalHandoffTasks.push(item);
      }
      if (title.startsWith(BILLING_HANDOFF_PREFIX)) {
        billingHandoffTasks.push(item);
        if (isOpenTask) {
          openBillingHandoffTasks.push(item);
        }
      }
      if (title.startsWith(FINDINGS_FOLLOW_UP_PREFIX)) {
        findingsTasks.push(item);
      }
      if (title.startsWith(INCOMING_DATA_PREFIX)) {
        incomingDataTasks.push(item);
      }
    }

    for (const item of detailCommunications) {
      if (
        item.target_type === "clinic" ||
        item.target_type === "doctor" ||
        item.target_type === "service_provider"
      ) {
        externalCommunicationEntries.push(item);
      }
    }

    for (const item of detailServices) {
      if (item.status !== "completed" && item.status !== "cancelled") {
        serviceInFlightCount += 1;
      }
      if (item.billing_status === "ready") {
        readyConciergeServices.push(item);
      }
      if (
        item.billing_status === "billed" ||
        item.billing_status === "settled"
      ) {
        settledConciergeServices.push(item);
      }
    }

    // The follow-up flows always remind the chosen person, so they offer only
    // people the server accepts a reminder about this appointment for.
    const doctorFollowUpAssigneeMap = new Map<
      string,
      { id: string; name: string; role: string }
    >();
    for (const item of handoffStakeholders) {
      if (!item.canReceiveReminder) continue;
      if (item.role === "ceo" && user?.role !== "ceo") continue;
      doctorFollowUpAssigneeMap.set(item.id, {
        id: item.id,
        name: item.name,
        role: item.role,
      });
    }
    for (const item of taskAssignableStaff) {
      if (
        detail &&
        !doctorFollowUpAssigneeMap.has(item.id) &&
        canRemindAboutAppointment(item, detail, patientAssigneeIds)
      ) {
        doctorFollowUpAssigneeMap.set(item.id, {
          id: item.id,
          name: item.name,
          role: item.role,
        });
      }
    }
    const doctorFollowUpAssignees = Array.from(
      doctorFollowUpAssigneeMap.values(),
    ).sort((left, right) =>
      `${left.role}:${left.name}`.localeCompare(`${right.role}:${right.name}`),
    );
    // A declined booking expects no report: nobody is booked any more.
    const interpreterReportReady =
      !detail?.interpreter_id || detail.interpreter_response === "declined"
      ? true
      : detailReport?.approval_status === "approved";
    const canShowBillingHandoffSection =
      permissions.canManageConciergeBilling ||
      billingHandoffTasks.length > 0 ||
      billingHandoffReminders.length > 0;
    const billingReadinessWarnings = [
      detail?.interpreter_id && !interpreterReportReady
        ? appointmentText("appointments_billing_is_waiting_for_an_approved_interpreter_report")
        : "",
      detailReport?.approval_status === "approved" &&
      detailReport.billing_sync_status === "missing_order"
        ? t.appointments_billing_sync_missing_order
        : "",
      detailReport?.approval_status === "approved" &&
      detailReport.billing_sync_status === "missing_catalog"
        ? t.appointments_billing_sync_missing_catalog
        : "",
      detail?.type === "non_medical" && serviceInFlightCount > 0
        ? appointmentPluralText(
            "appointments_concierge_services_operational_open",
            serviceInFlightCount,
          )
        : "",
      detail?.type === "non_medical" &&
      detailServices.length > 0 &&
      readyConciergeServices.length === 0 &&
      settledConciergeServices.length === 0
        ? appointmentText("appointments_concierge_services_are_not_assigned_to_a_billing_status")
        : "",
      billingStaff.length === 0
        ? appointmentText("appointments_no_billing_team_is_available_for_handoff")
        : "",
    ].filter(Boolean);
    const completionWarnings = [
      openChecklistCount > 0
        ? appointmentPluralText(
            "appointments_open_checklist_count_warning",
            openChecklistCount,
          )
        : "",
      openIncomingDataChecklistCount > 0
        ? appointmentPluralText(
            "appointments_open_incoming_data_count_warning",
            openIncomingDataChecklistCount,
          )
        : "",
      !interpreterReportReady && detail?.interpreter_id
        ? appointmentText("appointments_interpreter_report_or_approval_is_still_pending")
        : "",
      detail?.type === "non_medical" && serviceInFlightCount > 0
        ? appointmentPluralText(
            "appointments_concierge_services_in_progress_warning",
            serviceInFlightCount,
          )
        : "",
    ].filter(Boolean);

    return {
      handoffStakeholders,
      openChecklistCount,
      openTaskCount,
      pendingReminderCount,
      doctorDirectedReminders,
      doctorDirectedTasks,
      packageEndReminders,
      packageEndTasks,
      externalCommunicationEntries,
      externalHandoffReminders,
      externalHandoffTasks,
      billingHandoffReminders,
      billingHandoffTasks,
      canShowBillingHandoffSection,
      findingsChecklist,
      findingsReminders,
      findingsTasks,
      incomingDataChecklist,
      incomingDataReminders,
      incomingDataTasks,
      doctorFollowUpAssignees,
      interpreterReportReady,
      readyConciergeServices,
      settledConciergeServices,
      openBillingHandoffTasks,
      billingReadinessWarnings,
      completionWarnings,
    };
  }, [
      billingStaff.length,
      detail,
      detailAssignments,
      detailChecklist,
      detailCommunications,
    detailReminders,
    detailReport?.approval_status,
    detailReport?.billing_sync_status,
    detailServices,
    detailTasks,
    patientAssigneeIds,
    permissions.canManageConciergeBilling,
      taskAssignableStaff,
      tr.patients_title,
      tr.patients_assign_owner,
      tr.role_interpreter,
      shouldBuildExtendedDetailDerivedState,
      t.appointments_billing_sync_missing_catalog,
      t.appointments_billing_sync_missing_order,
      user?.role,
    ]);
  const {
    canSubmitInterpreterReport,
    canResubmitRejectedReport,
    showReportReviewActions,
  } = appointmentReportActions({
    permissions,
    currentUserId: user?.id,
    interpreterId: detail?.interpreter_id,
    interpreterResponse: detail?.interpreter_response,
    report: detailReport,
  });
  const reportReviewMeta = !detailReport
    ? ""
    : detailReport.approval_status === "approved"
      ? formatUiText(t.appointments_report_approved_at, {
          date: formatDateTimeLabel(detailReport.approved_at),
        })
      : detailReport.approval_status === "rejected"
        ? formatUiText(t.appointments_report_returned_at, {
            date: formatDateTimeLabel(detailReport.approved_at),
          })
        : appointmentText("appointments_report_submitted_pending_review");
  const timelineLabels = useMemo(
    () => ({
      appointments_timeline_appointment_created:
        t.appointments_timeline_appointment_created,
      appointments_timeline_scheduled_slot:
        t.appointments_timeline_scheduled_slot,
      appointments_timeline_interpreter_pending:
        t.appointments_timeline_interpreter_pending,
      appointments_timeline_interpreter_assigned:
        t.appointments_timeline_interpreter_assigned,
      appointments_timeline_interpreter_accepted:
        t.appointments_timeline_interpreter_accepted,
      appointments_timeline_interpreter_declined:
        t.appointments_timeline_interpreter_declined,
      appointments_timeline_interpreter_discussion:
        t.appointments_timeline_interpreter_discussion,
      appointments_timeline_checklist_completed:
        t.appointments_timeline_checklist_completed,
      appointments_timeline_checklist_pending:
        t.appointments_timeline_checklist_pending,
      appointments_timeline_external_response_logged:
        t.appointments_timeline_external_response_logged,
      appointments_timeline_external_communication_cancelled:
        t.appointments_timeline_external_communication_cancelled,
      appointments_timeline_external_communication_closed:
        t.appointments_timeline_external_communication_closed,
      appointments_timeline_interpreter_report_submitted:
        t.appointments_timeline_interpreter_report_submitted,
      appointments_timeline_interpreter_report_approved:
        t.appointments_timeline_interpreter_report_approved,
      appointments_timeline_interpreter_report_rejected:
        t.appointments_timeline_interpreter_report_rejected,
      appointments_timeline_concierge_transfer_completed:
        t.appointments_timeline_concierge_transfer_completed,
    }),
    [
      t.appointments_timeline_appointment_created,
      t.appointments_timeline_scheduled_slot,
      t.appointments_timeline_interpreter_pending,
      t.appointments_timeline_interpreter_assigned,
      t.appointments_timeline_interpreter_accepted,
      t.appointments_timeline_interpreter_declined,
      t.appointments_timeline_interpreter_discussion,
      t.appointments_timeline_checklist_completed,
      t.appointments_timeline_checklist_pending,
      t.appointments_timeline_external_response_logged,
      t.appointments_timeline_external_communication_cancelled,
      t.appointments_timeline_external_communication_closed,
      t.appointments_timeline_interpreter_report_submitted,
      t.appointments_timeline_interpreter_report_approved,
      t.appointments_timeline_interpreter_report_rejected,
      t.appointments_timeline_concierge_transfer_completed,
    ],
  );
  const shouldBuildTimelineEvents =
    detailOpen && (isMobile || detailTab === "timeline");
  const timelineEvents = useMemo(
    () =>
      shouldBuildTimelineEvents
        ? buildAppointmentTimelineEvents({
            detail,
            checklist: detailChecklist,
            reminders: detailReminders,
            tasks: detailTasks,
            services: detailServices,
            report: detailReport,
            communications: detailCommunications,
            labels: timelineLabels,
          })
        : [],
    [
      detail,
      detailChecklist,
      detailCommunications,
      detailReminders,
      detailReport,
      detailServices,
      detailTasks,
      shouldBuildTimelineEvents,
      timelineLabels,
    ],
  );
  const detailAttention = detail
    ? (attentionIndex.get(detail.id) ?? null)
    : null;
  const {
    calendarQuickActionMenu,
    calendarQuickActionMenuRef,
    activeCalendarQuickActionItem,
    activeCalendarQuickActionScope,
    dismissCalendarQuickActionMenu,
    handleCalendarQuickActionScopeChange,
    openCalendarQuickActionLayer,
    openCalendarQuickActionLayerAt,
  } = useAppointmentCalendarQuickActions({
    appointmentsIndex,
  });
  const resolvedFollowUpAssigneeId =
    followUpAssigneeId || detailDefaultAssigneeId;
  const {
    syncQuery,
    resetSearchFilters,
    handleSearchPatientChange,
    handleSearchProviderChange,
    handleSearchDoctorChange,
  } = useAppointmentQueryActions({
    searchParams,
    setSearchParams,
    defaultFilters: DEFAULT_FILTERS,
    setFilters,
    setOperationalScope,
  });

  const defaultDetailTabForAppointment = useCallback(
    (appointmentId: string): AppointmentWorkspaceTab => {
      const appointment = appointmentsIndex.get(appointmentId);
      return appointment?.type === "non_medical" && canOpenServicesTab
        ? "services"
        : "overview";
    },
    [appointmentsIndex, canOpenServicesTab],
  );

  // `?queue=requests` (the bell, the «Новый запрос» chip; owner 2026-12-10):
  // the queue with the patients' appointment requests opens once.
  const queueParam = searchParams.get("queue");
  useEffect(() => {
    if (queueParam !== "requests") return;
    syncQuery({ queue: null });
    openQueueModal();
  }, [openQueueModal, queueParam, syncQuery]);

  useEffect(() => {
    const appointmentParam = searchParams.get("appointment");
    if (!appointmentParam || searchParams.get("detailTab")) return;
    if (defaultDetailTabForAppointment(appointmentParam) !== "services") return;
    syncQuery({ detailTab: "services" });
  }, [defaultDetailTabForAppointment, searchParams, syncQuery]);

  const closeDetailWorkspace = useCallback(
    (clearQuery = true) => {
      setDetailOpen(false);
      setSelectedId("");
      resetAppointmentDetailState();
      setFollowUpAssigneeId("");
      resetLinkedSheetState();
      if (clearQuery) {
        syncQuery({
          appointment: null,
          detailTab: null,
        });
      }
    },
    [
      resetAppointmentDetailState,
      resetLinkedSheetState,
      setDetailOpen,
      setFollowUpAssigneeId,
      setSelectedId,
      syncQuery,
    ],
  );

  const openDetailWorkspaceFromRoute = useCallback(
    (appointmentId: string) => {
      startTransition(() => {
        setSelectedId(appointmentId);
        setDetailOpen(true);
      });
    },
    [setDetailOpen, setSelectedId],
  );

  useEffect(() => {
    if (typeof window === "undefined") return;
    window.localStorage.setItem(CALENDAR_STORAGE_VIEW_KEY, calendarView);
    storeCalendarDate(calendarDate);
  }, [calendarDate, calendarView]);

  const handleCreateSheetOpenChange = useCallback(
    (open: boolean) => {
      handleCreateOpenChange(open);
      if (!open && leaveCreateSheetToOrderRef.current) {
        leaveCreateSheetToOrderRef.current = false;
        staffGo(returnToOrder);
      }
    },
    [handleCreateOpenChange, returnToOrder, staffGo],
  );

  useAppointmentRouteHydration({
    searchParams,
    setSearchParams,
    selectedId,
    detailOpen,
    canCreate: permissions.canCreate,
    closeDetailWorkspace,
    setFilters,
    openDetailWorkspace: openDetailWorkspaceFromRoute,
    onOpenCreateFromRoute: (context) => {
      leaveCreateSheetToOrderRef.current = Boolean(returnToOrder);
      openCreateSeedSheet(
        applyAppointmentCreateContext(
          blankAppointmentFormForCurrentUser(user?.id, user?.role),
          context,
        ),
      );
    },
  });

  // Quick create (owner 2026-11-14): a click or a dragged range in the
  // calendar opens a small popover next to it instead of the full sheet.
  const [quickCreate, setQuickCreate] = useState<{
    seed: AppointmentFormState;
    anchor: { x: number; y: number };
  } | null>(null);
  const handleCalendarSelect = useCallback(
    (info: DateSelectInfo) => {
      calendarRef.current?.getApi().unselect();
      if (!permissions.canCreate) return;
      const base = applyAppointmentCreateContext(
        blankAppointmentFormForCurrentUser(user?.id, user?.role),
        { patientId: createContextPatientId, orderId: createContextOrderId },
      );
      // A plain click selects one half-hour slot: it starts with an hour, as
      // the full sheet does; a dragged range keeps its length.
      const span = info.end ? info.end.getTime() - info.start.getTime() : 0;
      const dragged = span > 30 * 60 * 1000;
      const slot =
        info.allDay || dragged
          ? calendarRangeSlot({ start: info.start, end: info.end, allDay: info.allDay })
          : {
              ...calendarRangeSlot({ start: info.start, end: null, allDay: false }),
              timeEnd: toTimeInput(new Date(info.start.getTime() + 60 * 60 * 1000)),
            };
      const seed: AppointmentFormState = { ...base, ...slot };
      // A range over several days goes to the full form with its end date:
      // the popover plans a visit of one day by its length.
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
      createContextOrderId,
      createContextPatientId,
      openCreateSeedSheet,
      permissions.canCreate,
      user?.id,
      user?.role,
    ],
  );

  const scopedAppointments = useMemo(
    () =>
      appointments.filter((item) =>
        matchesOperationalScope(
          item,
          activeOperationalScope,
          user?.id,
          user?.role,
          attentionIds,
        ),
      ),
    [activeOperationalScope, appointments, attentionIds, user?.id, user?.role],
  );
  const {
    todayAppointments,
    queueAppointments,
    mobileAgendaPendingCount,
    mobileAgendaWeekCount,
  } = useMemo(() => {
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
  }, [activeOperationalScope, scopedAppointments, todayDate, weekEnd, weekStart]);
  const useMobileAgenda = isMobile;
  const mobileAgendaSections = useMemo(
    () =>
      useMobileAgenda
        ? buildInterpreterMobileAgendaSections(
            scopedAppointments,
            todayDate,
            t.appointments_today,
            // A visit that began before the chosen period stands under the
            // days of the period only.
            { dateFrom: filters.dateFrom, dateTo: filters.dateTo },
          )
        : [],
    [
      filters.dateFrom,
      filters.dateTo,
      scopedAppointments,
      t.appointments_today,
      todayDate,
      useMobileAgenda,
    ],
  );
  const calendarEvents = useMemo(
    () =>
      scopedAppointments.map((item) =>
        toCalendarEvent(item, permissions.canEditSchedule),
      ),
    [permissions.canEditSchedule, scopedAppointments],
  );
  const shouldRenderFiltersDialog = filtersModalOpen;
  const shouldRenderSearchSheet = searchModalOpen;
  const shouldRenderQueueSheet = queueModalOpen || queueScheduleDraft !== null;
  const shouldRenderDetailSheetContent =
    detailOpen || detailLoading || Boolean(detailError) || Boolean(detail);
  const showInlineDetailWorkspace = detailOpen && !isMobile;

  const refreshAppointments = useCallback(() => {
    dismissCalendarQuickActionMenu();
    bumpAppointmentsVersion();
  }, [bumpAppointmentsVersion, dismissCalendarQuickActionMenu]);

  const refreshDetail = useCallback(() => {
    dismissCalendarQuickActionMenu();
    bumpDetailVersion();
  }, [bumpDetailVersion, dismissCalendarQuickActionMenu]);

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
      try {
        await cancelAppointmentRequest(requestId, reason);
        clearApiCache("/appointments/requests");
        reportAppointmentsNotice(appointmentText("appointments_request_cancelled_notice"));
        refreshAppointments();
      } catch (error) {
        setAppointmentRequestsError(
          appointmentActionErrorMessage(error, tr.common_failed_save),
        );
      } finally {
        setRequestActionBusy((current) => (current === busyKey ? "" : current));
      }
    },
    [
      refreshAppointments,
      reportAppointmentsNotice,
      setAppointmentRequestsError,
      tr.common_failed_save,
    ],
  );

  const handleReviewAppointmentRequest = useCallback(
    async (requestId: string, status: "approved" | "rejected") => {
      const busyKey = `${requestId}:${status}`;
      setRequestActionBusy(busyKey);
      setAppointmentRequestsError("");

      try {
        await reviewAppointmentRequest(requestId, status);
        clearApiCache("/appointments/requests");
        reportAppointmentsNotice(
          status === "approved"
            ? appointmentText("appointments_portal_request_approved")
            : appointmentText("appointments_portal_request_rejected"),
        );
        refreshAppointments();
      } catch (error) {
        setAppointmentRequestsError(
          appointmentActionErrorMessage(error, tr.common_failed_save),
        );
      } finally {
        setRequestActionBusy((current) => (current === busyKey ? "" : current));
      }
    },
    [
      refreshAppointments,
      reportAppointmentsNotice,
      setAppointmentRequestsError,
      tr.common_failed_save,
    ],
  );
  const {
    handleDatesSet,
    applyTodayScope,
    applyWeekScope,
    applyMineScope,
    applyOperationalScope,
    applySchedulerQuickScope,
    resetQuickScopes,
    openCreateSheetFromDate,
  } = useAppointmentSchedulerControls({
    calendarRef,
    canCreate: permissions.canCreate,
    currentUserId: user?.id,
    currentUserRole: user?.role,
    todayDate,
    weekStart,
    weekEnd,
    defaultFilters: DEFAULT_FILTERS,
    setFilters,
    setOperationalScope,
    setCalendarView,
    setCalendarDate,
    onVisibleDateRangeChange: setVisibleDateRange,
    syncQuery,
    onRefreshAppointments: refreshAppointments,
    createContextPatientId,
    createContextOrderId,
    onOpenCreateSeed: openCreateSeedSheet,
    onDismissQuickActionMenu: dismissCalendarQuickActionMenu,
  });

  const reportDetailError = useCallback((message: string) => {
    setDetailError(message);
  }, [setDetailError]);
  const {
    actionBusy,
    resetAppointmentSchedulerActionState,
    handleInlineReschedule,
    requestStatusChange,
    pendingCancellation,
    dismissPendingCancellation,
    confirmPendingCancellation,
  } = useAppointmentSchedulerActions({
    appointments,
    appointmentsIndex,
    canEditSchedule: permissions.canEditSchedule,
    selectedId,
    dictionary: tr,
    onNotice: reportAppointmentsNotice,
    onAppointmentsError: setAppointmentsError,
    onDetailError: setDetailError,
    onRefreshAppointments: refreshAppointments,
    onRefreshDetail: refreshDetail,
    onDismissQuickActionMenu: dismissCalendarQuickActionMenu,
  });

  const cancellationConfirmation = appointmentCancellationConfirmation(
    pendingCancellation ?? { recurrenceScope: "single", title: "" },
    appointmentText,
  );

  useEffect(() => {
    if (detailOpen) return;
    resetAppointmentSchedulerActionState();
  }, [detailOpen, resetAppointmentSchedulerActionState]);

  const handleEditSaved = useCallback((notice: string) => {
    reportAppointmentsNotice(notice);
    refreshAppointments();
    refreshDetail();
  }, [refreshAppointments, refreshDetail, reportAppointmentsNotice]);

  const openDetailSheet = useCallback((id: string, detailTabOverride?: AppointmentWorkspaceTab) => {
    const nextDetailTab = detailTabOverride ?? defaultDetailTabForAppointment(id);
    void (isMobile
      ? preloadMobileDetailSheet()
      : loadDesktopDetailWorkspaceContent());
    dismissCalendarQuickActionMenu();
    startTransition(() => {
      setSelectedId(id);
      setDetailOpen(true);
    });
    syncQuery({
      appointment: id,
      detailTab: nextDetailTab,
    }, { replace: false });
  }, [
    defaultDetailTabForAppointment,
    dismissCalendarQuickActionMenu,
    isMobile,
    setDetailOpen,
    setSelectedId,
    syncQuery,
  ]);

  const handleConvertAppointmentRequest = useCallback(
    async (requestId: string, input: ConvertAppointmentRequestInput) => {
      const busyKey = `${requestId}:convert`;
      setRequestActionBusy(busyKey);
      setAppointmentRequestsError("");

      try {
        const result = await convertAppointmentRequest(requestId, input);
        clearApiCache("/appointments");
        clearApiCache("/appointments/requests");
        reportAppointmentsNotice(
          appointmentText("appointments_portal_request_scheduled_as_appointment"),
        );
        setQueueScheduleDraft(null);
        refreshAppointments();
        openDetailSheet(result.appointment_id);
      } catch (error) {
        setAppointmentRequestsError(
          formatScheduleConflictError(error, tr.common_failed_save),
        );
        throw error;
      } finally {
        setRequestActionBusy((current) => (current === busyKey ? "" : current));
      }
    },
    [
      openDetailSheet,
      refreshAppointments,
      reportAppointmentsNotice,
      setAppointmentRequestsError,
      tr.common_failed_save,
    ],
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

  useDebouncedRealtimeSubscription(APPOINTMENT_REALTIME_EVENTS, (_event, events) => {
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
  }, 250);

  function handleEventClick(info: EventClickInfo) {
    // The tile's «⋯» button opens the quick-action menu, not the appointment.
    const menuButton =
      info.jsEvent.target instanceof Element
        ? info.jsEvent.target.closest<HTMLElement>(
            `[${CALENDAR_EVENT_MENU_BUTTON_ATTRIBUTE}]`,
          )
        : null;
    if (menuButton) {
      info.jsEvent.preventDefault();
      if (permissions.canManageStatus) {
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
  }

  // The «⋯» button only for roles that may change a status, as the right click.
  const calendarQuickActionsLabel = permissions.canManageStatus
    ? tr.appointments_quick_actions
    : undefined;
  const renderCalendarEventContent = useCallback(
    (arg: EventDisplayInfo) =>
      renderStaticCalendarEventContent(arg, tr, {
        quickActionsLabel: calendarQuickActionsLabel,
      }),
    [calendarQuickActionsLabel, renderStaticCalendarEventContent, tr],
  );

  if (!permissions.canViewPage) {
    return (
      <div className={appointmentSectionCardClassName("p-8 text-sm text-muted-foreground")}>
        {appointmentText("appointments_your_current_role_does_not_have_access_to_appointments")}
      </div>
    );
  }

  return (
    <>
      {showInlineDetailWorkspace ? (
        <Suspense
          fallback={
            <div className="flex min-h-[320px] items-center justify-center text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {appointmentText("appointments_loading_workspace")}
            </div>
          }
        >
          <LazyDesktopDetailWorkspaceContent
            detailLoading={detailLoading}
            detailError={detailError}
            detail={detail}
            detailVersion={detailVersion}
            detailTab={detailTab}
            extendedResourcesReady={detailExtendedResourcesReady}
            appointmentsNotice={appointmentsNotice}
            detailAttention={detailAttention}
            timelineEvents={timelineEvents}
            appointments={appointments}
            providers={providers}
            providersError={providersError}
            taxonomyNodes={taxonomyNodes}
            staff={staff}
            patientAssigneeIds={patientAssigneeIds}
            interpreters={interpreters}
            permissions={detailPermissions}
            currentUserId={user?.id}
            currentUserRole={user?.role}
            detailDefaultAssigneeId={detailDefaultAssigneeId}
            doctorFollowUpAssignees={doctorFollowUpAssignees}
            handoffStakeholders={handoffStakeholders}
            followUpAssigneeId={resolvedFollowUpAssigneeId}
            setFollowUpAssigneeId={setFollowUpAssigneeId}
            detailChecklist={detailChecklist}
            detailReminders={detailReminders}
            detailTasks={detailTasks}
            taskAssignableStaff={taskAssignableStaff}
            detailServices={detailServices}
            detailReport={detailReport}
            doctorDirectedReminders={doctorDirectedReminders}
            doctorDirectedTasks={doctorDirectedTasks}
            incomingDataChecklist={incomingDataChecklist}
            incomingDataReminders={incomingDataReminders}
            incomingDataTasks={incomingDataTasks}
            packageEndReminders={packageEndReminders}
            packageEndTasks={packageEndTasks}
            externalCommunicationEntries={externalCommunicationEntries}
            externalHandoffReminders={externalHandoffReminders}
            externalHandoffTasks={externalHandoffTasks}
            findingsChecklist={findingsChecklist}
            findingsReminders={findingsReminders}
            findingsTasks={findingsTasks}
            openChecklistCount={openChecklistCount}
            openTaskCount={openTaskCount}
            pendingReminderCount={pendingReminderCount}
            interpreterReportReady={interpreterReportReady}
            completionWarnings={completionWarnings}
            reportReviewMeta={reportReviewMeta}
            detailDisplay={{
              canSubmitInterpreterReport,
              canResubmitRejectedReport,
              showReportReviewActions,
              canShowConciergeSection,
              canShowBillingHandoffSection,
            }}
            nonMedicalProviders={nonMedicalProviders}
            conciergeStaff={conciergeStaff}
            billingStaff={billingStaff}
            billingHandoffReminders={billingHandoffReminders}
            billingHandoffTasks={billingHandoffTasks}
            openBillingHandoffTasks={openBillingHandoffTasks}
            readyConciergeServices={readyConciergeServices}
            settledConciergeServices={settledConciergeServices}
            billingReadinessWarnings={billingReadinessWarnings}
            onOpenDetail={openDetailSheet}
            onOpenPreview={openLinkedPreview}
            onRefresh={refreshDetail}
            onError={reportDetailError}
            onNotice={reportAppointmentsNotice}
            onEditSaved={handleEditSaved}
            onDeleteAppointment={handleDeleteAppointment}
            onFollowUpVisitCreated={handleFollowUpVisitCreated}
          />
        </Suspense>
      ) : (
      <div className="space-y-4">
        <AppointmentsPageChrome
          title={t.appointments_title}
          createLabel={t.appointments_new}
          refreshTitle={appointmentText("appointments_refresh")}
          canCreate={permissions.canCreate}
          reportsToggleLabel={
            canSubmitOwnReports
              ? reportsFocusActive
                ? lang === "de"
                  ? "Zum Kalender"
                  : "К календарю"
                : lang === "de"
                  ? "Meine Berichte"
                  : "Мои отчёты"
              : undefined
          }
          reportsToggleActive={reportsFocusActive}
          onToggleReports={
            canSubmitOwnReports
              ? () => syncQuery({ focus: reportsFocusActive ? null : "reports" })
              : undefined
          }
          backTo={returnToOrder}
          backLabel={t.appointments_back_to_order}
          onCreate={() => openCreateSheetFromDate()}
          onRefresh={refreshAppointments}
          appointmentsError={appointmentsError}
          appointmentsNotice={appointmentsNotice}
          appointmentsAuxiliaryError={appointmentsAuxiliaryError}
          metadataError={metadataError}
        />

        {filters.orderId ? (
          <div
            data-testid="appointments-order-filter-banner"
            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900 dark:border-sky-900/60 dark:bg-sky-950/30 dark:text-sky-200"
          >
            <span>
              {lang === "de"
                ? "Gefiltert nach dem ausgewählten Auftrag."
                : "Показаны приёмы только выбранного заказа."}
            </span>
            <button
              type="button"
              onClick={() => {
                setFilters((current) => ({ ...current, orderId: "" }));
                syncQuery({ order: null });
              }}
              className="font-semibold underline underline-offset-2 hover:text-sky-950"
            >
              {lang === "de" ? "Alle Termine anzeigen" : "Показать все приёмы"}
            </button>
          </div>
        ) : null}

        {/* The interpreter's bookings of the next weeks with the answer to
            each: the calendar below shows one week only. */}
        <OwnInterpreterBookingsPanel
          onOpenAppointment={openDetailSheet}
          onChanged={refreshAppointments}
          reloadToken={appointments}
        />

        {/* "Hours and reports" (cabinet link `?focus=reports`): the interpreter's
            own reports, also those on visits it was taken off (read-only). */}
        {reportsFocusActive ? (
          <OwnInterpreterReportsPanel
            reloadToken={`${appointmentsVersion}:${detailVersion}`}
            onOpenAppointment={(appointmentId) =>
              openDetailSheet(appointmentId, "clinical")
            }
          />
        ) : null}

        <AppointmentsSchedulerSurface
          useMobileAgenda={useMobileAgenda}
          mobileAgenda={{
            todayLabel: lang === "de" ? "Termine heute" : "Приёмы сегодня",
            pendingLabel: lang === "de" ? "Antwort offen" : "Ждут ответа",
            weekLabel: t.dash_this_week,
            searchLabel: t.common_search,
            searchPlaceholder: tr.common_search,
            resetLabel: t.common_reset,
            todayScopeLabel: t.appointments_today,
            weekScopeLabel: t.dash_this_week,
            mineScopeLabel: t.uiText.appointments_scope_mine,
            showMineScope: user?.role !== "interpreter",
            todayAppointments,
            mobileAgendaPendingCount,
            mobileAgendaWeekCount,
            searchValue: filters.search,
            onSearchChange: (value) =>
              setFilters((current) => ({
                ...current,
                search: value,
              })),
            todayScopeActive:
              filters.dateFrom === todayDate && filters.dateTo === todayDate,
            weekScopeActive:
              filters.dateFrom === weekStart && filters.dateTo === weekEnd,
            mineScopeActive: mineFilterActive,
            onApplyTodayScope: applyTodayScope,
            onApplyWeekScope: applyWeekScope,
            onApplyMineScope: applyMineScope,
            scopeOptions,
            activeOperationalScope,
            onApplyOperationalScope: applyOperationalScope,
            onResetQuickScopes: resetQuickScopes,
            filtersLabel: appointmentText("appointments_filters"),
            activeFilterCount:
              [
                filters.status,
                filters.appointmentType,
                filters.carePathKind,
                filters.patientId,
                filters.providerId,
                filters.providerTaxonomyNodeId,
                filters.doctorId,
                filters.ownerUserId,
                filters.interpreterId,
              ].filter(Boolean).length +
              (Boolean(filters.dateFrom || filters.dateTo) &&
              !(filters.dateFrom === todayDate && filters.dateTo === todayDate) &&
              !(filters.dateFrom === weekStart && filters.dateTo === weekEnd)
                ? 1
                : 0),
            onOpenFilters: openSearchModal,
            queueLabel: canReviewAppointmentRequests
              ? appointmentRequests.length > 0
                ? `${appointmentText("appointments_queue")} (${appointmentRequests.length})`
                : appointmentText("appointments_queue")
              : undefined,
            onOpenQueue: canReviewAppointmentRequests
              ? openQueueModal
              : undefined,
            sections: mobileAgendaSections,
            emptyText: appointmentText("appointments_no_appointments_in_the_current_mobile_scope"),
            onOpenDetail: openDetailSheet,
          }}
          filtersDialog={{
            open: filtersModalOpen && shouldRenderFiltersDialog,
            onOpenChange: handleFiltersModalOpenChange,
            title: appointmentText("appointments_filters"),
            operationalScopeLabel: appointmentText("appointments_operational_scope"),
            quickScopeLabel: appointmentText("appointments_quick_scope"),
            activeOperationalScope,
            onApplyOperationalScope: applyOperationalScope,
            selectedOperationalScopeLabel,
            schedulerQuickScopeValue,
            onApplySchedulerQuickScope: applySchedulerQuickScope,
            selectedSchedulerQuickScopeLabel,
            scopeOptions,
            schedulerQuickScopeOptions,
            controlClassName: createSheetInputClassName,
          }}
          searchSheet={{
            shouldRender: shouldRenderSearchSheet,
            loadingTitle: t.common_search,
            loadingLabel: appointmentText("appointments_loading_search_filters"),
            open: searchModalOpen,
            onOpenChange: handleSearchModalOpenChange,
            filters,
            setFilters,
            patients,
            providers,
            taxonomyNodes,
            filterDoctors,
            staff,
            interpreters,
            onReset: resetSearchFilters,
            onPatientChange: handleSearchPatientChange,
            onProviderChange: handleSearchProviderChange,
            onDoctorChange: handleSearchDoctorChange,
          }}
          queueSheet={{
            shouldRender: shouldRenderQueueSheet,
            loadingTitle: t.appointments_title,
            loadingLabel: appointmentText("appointments_loading_appointment_queue"),
            open: queueModalOpen,
            onOpenChange: handleQueueModalOpenChange,
            appointmentsLoading,
            metadataLoading,
            items: queueAppointments,
            appointmentRequests,
            appointmentRequestsLoading,
            appointmentRequestsError,
            currentUserId: user?.id,
            staff,
            interpreters,
            providers,
            taxonomyNodes,
            providersError,
            openDetailSheet,
            operationalScope: activeOperationalScope,
            userRole: user?.role,
            attentionIndex,
            canManageStatus: permissions.canManageStatus,
            actionBusy,
            requestActionBusy,
            scheduleDraft: queueScheduleDraft,
            onScheduleDraftChange: setQueueScheduleDraft,
            onStatusChange: requestStatusChange,
            onReviewRequest: handleReviewAppointmentRequest,
            onConvertRequest: handleConvertAppointmentRequest,
            onCancelRequest: handleCancelAppointmentRequest,
          }}
          toolbar={{
            filtersLabel: appointmentText("appointments_filters"),
            searchPlaceholder: t.common_search.replace(/[.…]+$/u, ""),
            patientFilterLabel: t.orders_patient,
            patientFilterValue: filters.patientId,
            patientOptions: patients.map((patient) => ({
              id: patient.id,
              label: `${patient.patient_id} · ${patientName(patient)}`,
            })),
            onPatientChange: handleSearchPatientChange,
            queueLabel:
              appointmentRequests.length > 0
                ? `${appointmentText("appointments_queue")} (${appointmentRequests.length})`
                : appointmentText("appointments_queue"),
            onOpenFilters: openFiltersModal,
            onOpenSearch: openSearchModal,
            onOpenQueue: openQueueModal,
          }}
          calendarSurface={{
            calendarRef,
            lang,
            dictionary: tr,
            calendarView,
            calendarDate,
            canEditSchedule: permissions.canEditSchedule,
            dateClick: undefined,
            select: permissions.canCreate ? handleCalendarSelect : undefined,
            eventClick: handleEventClick,
            eventDrop: handleInlineReschedule,
            eventResize: handleInlineReschedule,
            eventContent: renderCalendarEventContent,
            datesSet: handleDatesSet,
            events: calendarEvents,
            calendarQuickActionMenu,
            calendarQuickActionMenuRef,
            activeCalendarQuickActionItem,
            activeCalendarQuickActionScope,
            actionBusy,
            onCalendarQuickActionScopeChange:
              handleCalendarQuickActionScopeChange,
            // Right click on an event; only for roles that may change a status.
            onOpenQuickActions: permissions.canManageStatus
              ? openCalendarQuickActionLayer
              : undefined,
            onOpenDetail: openDetailSheet,
            onStatusChange: requestStatusChange,
          }}
        />
      </div>
      )}

      <CreateSheetLayer
        open={createOpen}
        title={tr.appointments_new}
        loadingLabel={appointmentText("appointments_loading_appointment_form")}
        seed={createSeed}
        draft={createDraft}
        appointments={appointments}
        patients={patients}
        providers={providers}
        providersError={providersError}
        providersLoading={metadataLoading && providers.length === 0}
        taxonomyNodes={taxonomyNodes}
        interpreters={interpreters}
        staff={staff}
        userId={user?.id}
        userRole={user?.role}
        onOpenChange={handleCreateSheetOpenChange}
        onDraftChange={handleCreateDraftChange}
        onDraftDiscard={clearCreateDraft}
        onCreated={({ id, notice }) => {
          clearCreateDraft();
          reportAppointmentsNotice(notice);
          refreshAppointments();
          leaveCreateSheetToOrderRef.current = false;
          // Started from an order: back there, unless a warning needs reading.
          if (returnToOrder && !notice) {
            staffGo(returnToOrder);
            return;
          }
          if (id) {
            openDetailSheet(id);
          }
        }}
        onPlannedNext={() => {
          refreshAppointments();
          leaveCreateSheetToOrderRef.current = Boolean(returnToOrder);
        }}
      />

      <LinkedPatientSheetLayer
        open={linkedPatientOpen}
        onOpenChange={handleLinkedPatientOpenChange}
        detail={linkedPatientDetail}
        detailBusy={linkedPatientDetailLoading}
        detailError={linkedPatientDetailError}
        dictionary={tr as unknown as PatientsDictionary}
        detailControls={{
          canCreateEdit: false,
          canViewAssignments: patientSheetPermissions.canViewAssignments,
          canManageAssignments: false,
          hideFooterActions: true,
          hideWorkspaceActions: true,
        }}
        assignments={linkedPatientAssignments}
        assignableStaff={linkedPatientAssignableStaff}
        selectedAssignee={linkedPatientSelectedAssignee}
        assignmentBusy={linkedPatientAssignmentBusy}
        assignmentError={linkedPatientAssignmentError}
        onAssigneeChange={setLinkedPatientSelectedAssignee}
        onAssign={handleAssignLinkedPatient}
        onRefresh={refreshLinkedPatient}
        onOpenOrders={() => undefined}
        onOpenAppointments={() => undefined}
        onOpenContracts={() => undefined}
        onOpenDocuments={() => undefined}
      />

      <LinkedProviderSheetLayer
        open={linkedProviderOpen}
        onOpenChange={handleLinkedProviderOpenChange}
        detail={linkedProviderDetail}
        loading={linkedProviderDetailLoading}
        error={linkedProviderDetailError}
        fallbackTitle={t.providers_detail}
        formatDateTimeLabel={formatDateTimeLabel}
      />

      <LinkedDocumentsSheetLayer
        open={linkedDocumentsOpen}
        onOpenChange={handleLinkedDocumentsOpenChange}
        loading={linkedDocumentsLoading}
        error={linkedDocumentsError}
        items={linkedDocumentsItems}
        formatDateTime={formatDateTimeLabel}
      />

      <LinkedRecordsSheetLayer
        open={linkedPreviewOpen}
        onOpenChange={handleLinkedPreviewOpenChange}
        title={
          linkedPreviewLabel ||
          appointmentText("appointments_linked_records")
        }
        loading={linkedPreviewLoading}
        error={linkedPreviewError}
        payload={linkedPreviewPayload}
        kind={linkedPreviewKind}
      />

      {isMobile ? (
        <MobileDetailSheet
          open={detailOpen}
          onOpenChange={(open) => {
            if (open) {
              setDetailOpen(true);
              return;
            }
            closeDetailWorkspace();
          }}
          shouldRenderContent={shouldRenderDetailSheetContent}
          title={tr.appointments_title}
          loadingLabel={appointmentText("appointments_loading_detail_workspace")}
          detailLoading={
            detailLoading ||
            (requiresExtendedDetailResources && detailExtendedLoading)
          }
          detailError={detailError}
          detail={detail}
          detailVersion={detailVersion}
          detailAttention={detailAttention}
          timelineEvents={timelineEvents}
          appointments={appointments}
          providers={providers}
          providersError={providersError}
          taxonomyNodes={taxonomyNodes}
          staff={staff}
          patientAssigneeIds={patientAssigneeIds}
          interpreters={interpreters}
          permissions={detailPermissions}
          currentUserId={user?.id}
          currentUserRole={user?.role}
          detailDefaultAssigneeId={detailDefaultAssigneeId}
          doctorFollowUpAssignees={doctorFollowUpAssignees}
          handoffStakeholders={handoffStakeholders}
          followUpAssigneeId={resolvedFollowUpAssigneeId}
          setFollowUpAssigneeId={setFollowUpAssigneeId}
          detailChecklist={detailChecklist}
          detailReminders={detailReminders}
          detailTasks={detailTasks}
          detailServices={detailServices}
          detailReport={detailReport}
          doctorDirectedReminders={doctorDirectedReminders}
          doctorDirectedTasks={doctorDirectedTasks}
          incomingDataChecklist={incomingDataChecklist}
          incomingDataReminders={incomingDataReminders}
          incomingDataTasks={incomingDataTasks}
          packageEndReminders={packageEndReminders}
          packageEndTasks={packageEndTasks}
          externalCommunicationEntries={externalCommunicationEntries}
          externalHandoffReminders={externalHandoffReminders}
          externalHandoffTasks={externalHandoffTasks}
          findingsChecklist={findingsChecklist}
          findingsReminders={findingsReminders}
          findingsTasks={findingsTasks}
          openChecklistCount={openChecklistCount}
          openTaskCount={openTaskCount}
          pendingReminderCount={pendingReminderCount}
          interpreterReportReady={interpreterReportReady}
          taskAssignableStaff={taskAssignableStaff}
          reportReviewMeta={reportReviewMeta}
          detailDisplay={{
            canSubmitInterpreterReport,
            canResubmitRejectedReport,
            showReportReviewActions,
            canShowConciergeSection,
            canShowBillingHandoffSection,
          }}
          nonMedicalProviders={nonMedicalProviders}
          conciergeStaff={conciergeStaff}
          billingStaff={billingStaff}
          billingHandoffReminders={billingHandoffReminders}
          billingHandoffTasks={billingHandoffTasks}
          openBillingHandoffTasks={openBillingHandoffTasks}
          readyConciergeServices={readyConciergeServices}
          settledConciergeServices={settledConciergeServices}
          billingReadinessWarnings={billingReadinessWarnings}
          openDetailSheet={openDetailSheet}
          openLinkedPreview={openLinkedPreview}
          onRefresh={refreshDetail}
          onError={reportDetailError}
          onNotice={reportAppointmentsNotice}
          onFollowUpVisitCreated={handleFollowUpVisitCreated}
          onEditSaved={handleEditSaved}
          onDeleteAppointment={handleDeleteAppointment}
        />
      ) : null}
      {/* A cancellation started in the queue or the calendar menu asks first. */}
      <DirtyDismissConfirmDialog
        open={pendingCancellation !== null}
        title={cancellationConfirmation.title}
        message={cancellationConfirmation.message}
        cancelLabel={appointmentText("appointments_cancel_confirmation_keep")}
        confirmLabel={appointmentText("appointments_cancel_confirmation_action")}
        destructive
        confirmDisabled={Boolean(actionBusy)}
        onCancel={dismissPendingCancellation}
        onConfirm={confirmPendingCancellation}
      />
      {quickCreate ? (
        <AppointmentQuickCreate
          key={`${quickCreate.seed.date}-${quickCreate.seed.timeStart}`}
          seed={quickCreate.seed}
          anchor={quickCreate.anchor}
          patients={patients}
          lang={lang}
          onClose={() => setQuickCreate(null)}
          onCreated={(notice) => {
            setQuickCreate(null);
            if (notice) reportAppointmentsNotice(notice);
            refreshAppointments();
          }}
          onMore={(form) => {
            setQuickCreate(null);
            openCreateSeedSheet(form);
          }}
        />
      ) : null}
    </>
  );
}

function StaffAppointmentsPage(...args: Parameters<typeof useStaffAppointmentsPageContent>) {
  const { user } = useAuth();
  const content = useStaffAppointmentsPageContent(...args);
  const readOnly = appointmentsReadOnlyScope(user);
  return (
    <ReadOnlyScope active={readOnly.active} banner={readOnly.banner}>
      {content}
      <AppointmentBillingReversalDialog />
    </ReadOnlyScope>
  );
}

export function AppointmentsPage() {
  const { appointmentText } = useAppointmentLabels();
  const { user } = useAuth();

  if (user?.role === "patient") {
    return (
      <Suspense
        fallback={
          <div className="flex min-h-[320px] items-center justify-center text-muted-foreground">
            <LoaderCircle className="mr-2 size-4 animate-spin" />
            {appointmentText("appointments_loading_appointments")}
          </div>
        }
      >
        <LazyPatientAppointmentsPage />
      </Suspense>
    );
  }

  return <StaffAppointmentsPage />;
}
