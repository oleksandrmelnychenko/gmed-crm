import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useSearchParams } from "react-router-dom";
import type { CalendarRef } from "@fullcalendar/react";
import { LoaderCircle } from "lucide-react";

import { ReadOnlyScope } from "@/components/read-only-scope";
import { useIsMobile } from "@/hooks/use-mobile";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { appointmentSectionCardClassName } from "@/pages/appointments/appearance/surface-appearance";
import { useAppointmentDetail } from "@/pages/appointments/data/use-appointment-detail";
import {
  appointmentCancellationConfirmation,
  useAppointmentSchedulerActions,
} from "@/pages/appointments/data/use-appointment-scheduler-actions";
import { useAppointmentsMetadata } from "@/pages/appointments/data/use-appointments-metadata";
import { useProviderDoctorOptions } from "@/pages/appointments/data/use-provider-doctor-options";
import {
  appointmentCreateContextFromSearch,
  appointmentReturnPath,
  applyAppointmentCreateContext,
  blankAppointmentForm,
  blankAppointmentFormForCurrentUser,
} from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { DEFAULT_FILTERS } from "@/pages/appointments/model/scheduler-page-state";
import {
  appointmentPermissions,
  appointmentRecordPermissions,
  appointmentsReadOnlyScope,
  linkedPatientPermissions,
  normalizeAppointmentWorkspaceTab,
} from "@/pages/appointments/model/selectors";
import type { AppointmentWorkspaceTab } from "@/pages/appointments/model/types";
import { useAppointmentCalendarQuickActions } from "@/pages/appointments/ui/hooks/use-appointment-calendar-quick-actions";
import { useAppointmentDetailDerived } from "@/pages/appointments/ui/hooks/use-appointment-detail-derived";
import { useAppointmentLinkedLayers } from "@/pages/appointments/ui/hooks/use-appointment-linked-layers";
import { useAppointmentOverlayState } from "@/pages/appointments/ui/hooks/use-appointment-overlay-state";
import { useAppointmentPageActions } from "@/pages/appointments/ui/hooks/use-appointment-page-actions";
import {
  useAppointmentQueryActions,
  useAppointmentRouteHydration,
} from "@/pages/appointments/ui/hooks/use-appointment-route-sync";
import { useAppointmentSchedulerControls } from "@/pages/appointments/ui/hooks/use-appointment-scheduler-controls";
import { useAppointmentSchedulerState } from "@/pages/appointments/ui/hooks/use-appointment-scheduler-state";
import { useAppointmentWorkspaceSession } from "@/pages/appointments/ui/hooks/use-appointment-workspace-session";
import {
  preloadSchedulerQueueSheet,
  preloadSchedulerSearchSheet,
} from "@/pages/appointments/ui/scheduler/appointments-scheduler-surface";
import { AppointmentsSchedulerView } from "@/pages/appointments/ui/scheduler/appointments-scheduler-view";
import { AppointmentBillingReversalDialog } from "@/pages/appointments/ui/shared/appointment-billing-reversal-dialog";
import { preloadCreateSheetLayer } from "@/pages/appointments/ui/sheets/create-sheet-layer";
import { preloadMobileDetailSheet } from "@/pages/appointments/ui/sheets/mobile-detail-sheet";
import type { QueueScheduleDraft } from "@/pages/appointments/ui/sheets/queue-sheet";
import { AppointmentsOverlayLayers } from "@/pages/appointments/ui/workspace/appointments-overlay-layers";
import { useConciergeCalendarTasks } from "@/pages/concierge/calendar-tasks";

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

function useStaffAppointmentsPageContent() {
  const { appointmentText } = useAppointmentLabels();
  const { user } = useAuth();
  const { t } = useLang();
  const { staffGo } = useStaffNavigate();
  const tr = t as unknown as Record<string, string>;
  const [searchParams, setSearchParams] = useSearchParams();
  const detailTab = normalizeAppointmentWorkspaceTab(
    searchParams.get("detailTab"),
  );
  const {
    patientId: createContextPatientId,
    orderId: createContextOrderId,
  } = appointmentCreateContextFromSearch(searchParams);
  const returnToOrder = appointmentReturnPath(searchParams);
  const leaveCreateSheetToOrderRef = useRef(false);
  const permissions = appointmentPermissions(user);
  const canSubmitOwnReports = hasCapability(user, "interpreters.hours.submit");
  const reportsFocusActive =
    canSubmitOwnReports && searchParams.get("focus") === "reports";
  const canOpenServicesTab =
    permissions.canViewConciergeServices ||
    permissions.canManageConciergeBilling;
  const patientSheetPermissions = linkedPatientPermissions(user);
  const canReviewAppointmentRequests = permissions.canManageStatus;
  const isMobile = useIsMobile();
  const calendarRef = useRef<CalendarRef | null>(null);
  const [queueScheduleDraft, setQueueScheduleDraft] =
    useState<QueueScheduleDraft | null>(null);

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

  const {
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
  } = useAppointmentSchedulerState({
    isMobile,
    appointmentsVersion,
    canEditSchedule: permissions.canEditSchedule,
    canReviewAppointmentRequests,
    userId: user?.id,
    userRole: user?.role,
    t,
    tr,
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
    openLinkedPreview,
    resetLinkedSheetState,
    linkedPatient,
    linkedProvider,
    linkedDocuments,
    linkedPreview,
  } = useAppointmentLinkedLayers({
    detail,
    canViewAssignments: patientSheetPermissions.canViewAssignments,
    canManageAssignments: patientSheetPermissions.canManageAssignments,
    failedLoadMessage: t.common_failed_load,
    failedAssignMessage: t.common_failed_assign,
    staffGo,
  });

  const detailDerived = useAppointmentDetailDerived({
    detail,
    detailOpen,
    detailTab,
    isMobile,
    detailAssignments,
    detailChecklist,
    detailReminders,
    detailTasks,
    detailCommunications,
    detailServices,
    detailReport,
    staff,
    providers,
    attentionIndex,
    permissions,
    currentUserId: user?.id,
    currentUserRole: user?.role,
    t,
    tr,
  });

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
    syncQuery,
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

  const openDetailSheet = useCallback(
    (id: string, detailTabOverride?: AppointmentWorkspaceTab) => {
      const nextDetailTab =
        detailTabOverride ?? defaultDetailTabForAppointment(id);
      void (isMobile
        ? preloadMobileDetailSheet()
        : loadDesktopDetailWorkspaceContent());
      dismissCalendarQuickActionMenu();
      startTransition(() => {
        setSelectedId(id);
        setDetailOpen(true);
      });
      syncQuery(
        {
          appointment: id,
          detailTab: nextDetailTab,
        },
        { replace: false },
      );
    },
    [
      defaultDetailTabForAppointment,
      dismissCalendarQuickActionMenu,
      isMobile,
      setDetailOpen,
      setSelectedId,
      syncQuery,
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

  const reportDetailError = useCallback(
    (message: string) => {
      setDetailError(message);
    },
    [setDetailError],
  );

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

  const {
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
  } = useAppointmentPageActions({
    calendarRef,
    detailOpen,
    selectedId,
    canCreate: permissions.canCreate,
    canManageStatus: permissions.canManageStatus,
    canOpenServicesTab,
    currentUserId: user?.id,
    currentUserRole: user?.role,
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
  });

  // His tasks join the phone list under the filters that show his whole day.
  const conciergeAgendaRange = useMemo(
    () => (activeOperationalScope === "all" || activeOperationalScope === "concierge_flow"
      ? { from: filters.dateFrom, to: filters.dateTo }
      : null),
    [activeOperationalScope, filters.dateFrom, filters.dateTo],
  );
  const conciergeCalendar = useConciergeCalendarTasks({
    enabled: user?.role === "concierge",
    userId: user?.id,
    patientId: filters.patientId || undefined,
    orderId: filters.orderId || undefined,
    todayDate,
    agendaSections: mobileAgendaSections,
    todayLabel: t.appointments_today,
    agendaRange: conciergeAgendaRange,
    appointmentEvents: calendarEvents,
    onAppointmentClick: handleEventClick,
    onAppointmentDrop: handleInlineReschedule,
    renderAppointment: renderCalendarEventContent,
    onError: setAppointmentsError,
  });

  const handleToggleReports = useCallback(() => {
    syncQuery({ focus: reportsFocusActive ? null : "reports" });
  }, [reportsFocusActive, syncQuery]);

  const handleCreateClick = useCallback(() => {
    openCreateSheetFromDate();
  }, [openCreateSheetFromDate]);

  const handleClearOrderFilter = useCallback(() => {
    setFilters((current) => ({ ...current, orderId: "" }));
    syncQuery({ order: null });
  }, [setFilters, syncQuery]);

  const handleCreateAppointmentCreated = useCallback(
    ({ id, notice }: { id?: string; notice: string }) => {
      clearCreateDraft();
      reportAppointmentsNotice(notice);
      refreshAppointments();
      leaveCreateSheetToOrderRef.current = false;
      if (returnToOrder && !notice) {
        staffGo(returnToOrder);
        return;
      }
      if (id) {
        openDetailSheet(id);
      }
    },
    [
      clearCreateDraft,
      openDetailSheet,
      refreshAppointments,
      reportAppointmentsNotice,
      returnToOrder,
      staffGo,
    ],
  );

  const handleCreateAppointmentPlannedNext = useCallback(() => {
    refreshAppointments();
    leaveCreateSheetToOrderRef.current = Boolean(returnToOrder);
  }, [refreshAppointments, returnToOrder]);

  const handleMobileDetailOpenChange = useCallback(
    (open: boolean) => {
      if (open) {
        setDetailOpen(true);
        return;
      }
      closeDetailWorkspace();
    },
    [closeDetailWorkspace, setDetailOpen],
  );

  const handleCloseQuickCreate = useCallback(() => {
    setQuickCreate(null);
  }, [setQuickCreate]);

  const handleQuickCreateCreated = useCallback(
    (notice?: string) => {
      setQuickCreate(null);
      if (notice) reportAppointmentsNotice(notice);
      refreshAppointments();
    },
    [refreshAppointments, reportAppointmentsNotice, setQuickCreate],
  );

  const handleQuickCreateMore = useCallback(
    (form: Parameters<typeof openCreateSeedSheet>[0]) => {
      setQuickCreate(null);
      openCreateSeedSheet(form);
    },
    [openCreateSeedSheet, setQuickCreate],
  );

  if (!permissions.canViewPage) {
    return (
      <div
        className={appointmentSectionCardClassName(
          "p-8 text-sm text-muted-foreground",
        )}
      >
        {appointmentText(
          "appointments_your_current_role_does_not_have_access_to_appointments",
        )}
      </div>
    );
  }

  const sharedDetailProps = {
    detailError,
    detail,
    detailVersion,
    detailAttention: detailDerived.detailAttention,
    timelineEvents: detailDerived.timelineEvents,
    appointments,
    providers,
    providersError,
    taxonomyNodes,
    staff,
    patientAssigneeIds: detailDerived.patientAssigneeIds,
    interpreters,
    permissions: detailPermissions,
    currentUserId: user?.id,
    currentUserRole: user?.role,
    detailDefaultAssigneeId,
    doctorFollowUpAssignees: detailDerived.doctorFollowUpAssignees,
    handoffStakeholders: detailDerived.handoffStakeholders,
    followUpAssigneeId: resolvedFollowUpAssigneeId,
    setFollowUpAssigneeId,
    detailChecklist,
    detailReminders,
    detailTasks,
    taskAssignableStaff: detailDerived.taskAssignableStaff,
    detailServices,
    detailReport,
    doctorDirectedReminders: detailDerived.doctorDirectedReminders,
    doctorDirectedTasks: detailDerived.doctorDirectedTasks,
    incomingDataChecklist: detailDerived.incomingDataChecklist,
    incomingDataReminders: detailDerived.incomingDataReminders,
    incomingDataTasks: detailDerived.incomingDataTasks,
    packageEndReminders: detailDerived.packageEndReminders,
    packageEndTasks: detailDerived.packageEndTasks,
    externalCommunicationEntries: detailDerived.externalCommunicationEntries,
    externalHandoffReminders: detailDerived.externalHandoffReminders,
    externalHandoffTasks: detailDerived.externalHandoffTasks,
    findingsChecklist: detailDerived.findingsChecklist,
    findingsReminders: detailDerived.findingsReminders,
    findingsTasks: detailDerived.findingsTasks,
    openChecklistCount: detailDerived.openChecklistCount,
    openTaskCount: detailDerived.openTaskCount,
    pendingReminderCount: detailDerived.pendingReminderCount,
    interpreterReportReady: detailDerived.interpreterReportReady,
    reportReviewMeta: detailDerived.reportReviewMeta,
    detailDisplay: {
      canSubmitInterpreterReport: detailDerived.canSubmitInterpreterReport,
      canResubmitRejectedReport: detailDerived.canResubmitRejectedReport,
      showReportReviewActions: detailDerived.showReportReviewActions,
      canShowConciergeSection: detailDerived.canShowConciergeSection,
      canShowBillingHandoffSection: detailDerived.canShowBillingHandoffSection,
    },
    nonMedicalProviders: detailDerived.nonMedicalProviders,
    conciergeStaff: detailDerived.conciergeStaff,
    billingStaff: detailDerived.billingStaff,
    billingHandoffReminders: detailDerived.billingHandoffReminders,
    billingHandoffTasks: detailDerived.billingHandoffTasks,
    openBillingHandoffTasks: detailDerived.openBillingHandoffTasks,
    readyConciergeServices: detailDerived.readyConciergeServices,
    settledConciergeServices: detailDerived.settledConciergeServices,
    billingReadinessWarnings: detailDerived.billingReadinessWarnings,
    onRefresh: refreshDetail,
    onError: reportDetailError,
    onNotice: reportAppointmentsNotice,
    onEditSaved: handleEditSaved,
    onDeleteAppointment: handleDeleteAppointment,
    onFollowUpVisitCreated: handleFollowUpVisitCreated,
  };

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
            {...sharedDetailProps}
            detailLoading={detailLoading}
            detailTab={detailTab}
            extendedResourcesReady={detailExtendedResourcesReady}
            appointmentsNotice={appointmentsNotice}
            completionWarnings={detailDerived.completionWarnings}
            onOpenDetail={openDetailSheet}
            onOpenPreview={openLinkedPreview}
          />
        </Suspense>
      ) : (
        <>
        {conciergeCalendar.addTaskButton}
        <AppointmentsSchedulerView
          canCreate={permissions.canCreate}
          canEditSchedule={permissions.canEditSchedule}
          canManageStatus={permissions.canManageStatus}
          canSubmitOwnReports={canSubmitOwnReports}
          canReviewAppointmentRequests={canReviewAppointmentRequests}
          reportsFocusActive={reportsFocusActive}
          returnToOrder={returnToOrder}
          appointmentsError={appointmentsError}
          appointmentsNotice={appointmentsNotice}
          appointmentsAuxiliaryError={appointmentsAuxiliaryError}
          metadataError={metadataError}
          providersError={providersError}
          appointmentsLoading={appointmentsLoading}
          metadataLoading={metadataLoading}
          appointmentsVersion={appointmentsVersion}
          detailVersion={detailVersion}
          appointments={appointments}
          patients={patients}
          providers={providers}
          taxonomyNodes={taxonomyNodes}
          filterDoctors={filterDoctors}
          staff={staff}
          interpreters={interpreters}
          userId={user?.id}
          userRole={user?.role}
          useMobileAgenda={isMobile}
          todayDate={todayDate}
          weekStart={weekStart}
          weekEnd={weekEnd}
          todayAppointments={todayAppointments}
          mobileAgendaPendingCount={mobileAgendaPendingCount}
          mobileAgendaWeekCount={mobileAgendaWeekCount}
          mobileAgendaSections={conciergeCalendar.agendaSections}
          filters={filters}
          setFilters={setFilters}
          mineFilterActive={mineFilterActive}
          scopeOptions={scopeOptions}
          activeOperationalScope={activeOperationalScope}
          selectedOperationalScopeLabel={selectedOperationalScopeLabel}
          schedulerQuickScopeValue={schedulerQuickScopeValue}
          schedulerQuickScopeOptions={schedulerQuickScopeOptions}
          selectedSchedulerQuickScopeLabel={selectedSchedulerQuickScopeLabel}
          filtersModalOpen={filtersModalOpen}
          searchModalOpen={searchModalOpen}
          queueModalOpen={queueModalOpen}
          queueAppointments={queueAppointments}
          appointmentRequests={appointmentRequests}
          appointmentRequestsLoading={appointmentRequestsLoading}
          appointmentRequestsError={appointmentRequestsError}
          attentionIndex={attentionIndex}
          actionBusy={actionBusy}
          requestActionBusy={requestActionBusy}
          queueScheduleDraft={queueScheduleDraft}
          calendarRef={calendarRef}
          calendarView={calendarView}
          calendarDate={calendarDate}
          calendarEvents={conciergeCalendar.events}
          calendarQuickActionMenu={calendarQuickActionMenu}
          calendarQuickActionMenuRef={calendarQuickActionMenuRef}
          activeCalendarQuickActionItem={activeCalendarQuickActionItem}
          activeCalendarQuickActionScope={activeCalendarQuickActionScope}
          onToggleReports={
            canSubmitOwnReports ? handleToggleReports : undefined
          }
          onCreate={handleCreateClick}
          onRefresh={refreshAppointments}
          onClearOrderFilter={handleClearOrderFilter}
          onOpenDetail={openDetailSheet}
          onApplyTodayScope={applyTodayScope}
          onApplyWeekScope={applyWeekScope}
          onApplyMineScope={applyMineScope}
          onApplyOperationalScope={applyOperationalScope}
          onApplySchedulerQuickScope={applySchedulerQuickScope}
          onResetQuickScopes={resetQuickScopes}
          onOpenFiltersModal={openFiltersModal}
          onFiltersModalOpenChange={handleFiltersModalOpenChange}
          onOpenSearchModal={openSearchModal}
          onSearchModalOpenChange={handleSearchModalOpenChange}
          onOpenQueueModal={openQueueModal}
          onQueueModalOpenChange={handleQueueModalOpenChange}
          onResetSearchFilters={resetSearchFilters}
          onSearchPatientChange={handleSearchPatientChange}
          onSearchProviderChange={handleSearchProviderChange}
          onSearchDoctorChange={handleSearchDoctorChange}
          onScheduleDraftChange={setQueueScheduleDraft}
          onStatusChange={requestStatusChange}
          onReviewRequest={handleReviewAppointmentRequest}
          onConvertRequest={handleConvertAppointmentRequest}
          onCancelRequest={handleCancelAppointmentRequest}
          onCalendarSelect={handleCalendarSelect}
          onCalendarEventClick={conciergeCalendar.onEventClick}
          onCalendarEventDrop={conciergeCalendar.onEventDrop}
          onCalendarDateClick={permissions.canCreate ? undefined : conciergeCalendar.onDateClick}
          onCalendarEventResize={handleInlineReschedule}
          onCalendarEventContent={conciergeCalendar.renderEvent}
          onCalendarDatesSet={handleDatesSet}
          onCalendarQuickActionScopeChange={
            handleCalendarQuickActionScopeChange
          }
          onOpenQuickActions={openCalendarQuickActionLayer}
        />
        </>
      )}

      <AppointmentsOverlayLayers
        createOpen={createOpen}
        createSeed={createSeed}
        createDraft={createDraft}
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
        onCreateOpenChange={handleCreateSheetOpenChange}
        onCreateDraftChange={handleCreateDraftChange}
        onCreateDraftDiscard={clearCreateDraft}
        onCreated={handleCreateAppointmentCreated}
        onPlannedNext={handleCreateAppointmentPlannedNext}
        linkedPatient={linkedPatient}
        linkedProvider={linkedProvider}
        linkedDocuments={linkedDocuments}
        linkedPreview={linkedPreview}
        isMobile={isMobile}
        detailOpen={detailOpen}
        shouldRenderDetailSheetContent={shouldRenderDetailSheetContent}
        onMobileDetailOpenChange={handleMobileDetailOpenChange}
        mobileDetailProps={{
          ...sharedDetailProps,
          detailLoading:
            detailLoading ||
            (requiresExtendedDetailResources && detailExtendedLoading),
          openDetailSheet,
          openLinkedPreview,
        }}
        pendingCancellationOpen={pendingCancellation !== null}
        cancellationTitle={cancellationConfirmation.title}
        cancellationMessage={cancellationConfirmation.message}
        actionBusy={actionBusy}
        onDismissPendingCancellation={dismissPendingCancellation}
        onConfirmPendingCancellation={confirmPendingCancellation}
        quickCreate={quickCreate}
        onCloseQuickCreate={handleCloseQuickCreate}
        onQuickCreateCreated={handleQuickCreateCreated}
        onQuickCreateMore={handleQuickCreateMore}
        onQuickCreateTask={conciergeCalendar.startTaskAt
          ? (form) => {
              setQuickCreate(null);
              conciergeCalendar.startTaskAt?.(form.date, form.timeStart, form.timeEnd);
            }
          : undefined}
      />
      {conciergeCalendar.taskDialog}
    </>
  );
}

function StaffAppointmentsPage(
  ...args: Parameters<typeof useStaffAppointmentsPageContent>
) {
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
