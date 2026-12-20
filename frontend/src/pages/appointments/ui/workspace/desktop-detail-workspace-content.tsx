import { Suspense, lazy, memo, useEffect, useState } from "react";
import { CalendarDays, LoaderCircle } from "lucide-react";

import { Banner, Section } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { appointmentSectionCardClassName } from "@/pages/appointments/appearance/surface-appearance";
import { isClosedAppointmentStatus } from "@/pages/appointments/model/completion-rules";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { setRestrictedAppointmentWorkspace } from "@/pages/appointments/model/restricted-workspace";
import type {
  AppointmentAttentionItem,
  AppointmentCommunicationEntry,
  AppointmentDetail,
  AppointmentListItem,
  AppointmentPermissions,
  AppointmentTimelineEvent,
  AppointmentWorkspaceTab,
  ChecklistItem,
  ConciergeServiceEntry,
  HandoffStakeholder,
  InterpreterOption,
  LinkedPreviewKind,
  ProviderSummary,
  ReminderEntry,
  ReportSummary,
  StaffOption,
  TaskEntry,
} from "@/pages/appointments/model/types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { MemoizedAppointmentAttentionSection } from "@/pages/appointments/ui/sections/attention-section";
import { MemoizedAppointmentLinksSection } from "@/pages/appointments/ui/sections/links-section";
import { MemoizedAppointmentOverviewSection } from "@/pages/appointments/ui/sections/overview-section";
import { MemoizedAppointmentSnapshotSection } from "@/pages/appointments/ui/sections/snapshot-section";
import { MemoizedAppointmentTimelineSection } from "@/pages/appointments/ui/sections/timeline-section";
import { MemoizedAppointmentInterpreterSection } from "@/pages/appointments/ui/sections/workflow/interpreter-section";
import { AppointmentStatusToggleControl } from "@/pages/appointments/ui/sections/workflow/status-section";
import { EmptyState } from "@/pages/appointments/ui/shared/workspace-primitives";

const loadClinicalSection = () =>
  import("@/pages/appointments/ui/sections/clinical-section");
const loadCoordinationSection = () =>
  import("@/pages/appointments/ui/sections/coordination-section");
const loadEditAppointmentSection = () =>
  import("@/pages/appointments/ui/sections/edit-appointment-section");
const loadNotesSection = () =>
  import("@/pages/appointments/ui/sections/notes-section");
const loadServicesSection = () =>
  import("@/pages/appointments/ui/sections/services-section");
const loadWorkflowTab = () =>
  import("@/pages/appointments/ui/sections/workflow/workflow-tab");
const LazyClinicalSection = lazy(async () => {
  const mod = await loadClinicalSection();
  return { default: mod.MemoizedAppointmentClinicalSection };
});

const LazyCoordinationSection = lazy(async () => {
  const mod = await loadCoordinationSection();
  return { default: mod.MemoizedAppointmentCoordinationSection };
});

const LazyEditAppointmentSection = lazy(async () => {
  const mod = await loadEditAppointmentSection();
  return { default: mod.MemoizedEditAppointmentSection };
});

const LazyNotesSection = lazy(async () => {
  const mod = await loadNotesSection();
  return { default: mod.MemoizedAppointmentNotesSection };
});

const LazyServicesSection = lazy(async () => {
  const mod = await loadServicesSection();
  return { default: mod.MemoizedAppointmentServicesSection };
});

const LazyAppointmentWorkflowTab = lazy(async () => {
  const mod = await loadWorkflowTab();
  return { default: mod.MemoizedAppointmentWorkflowTab };
});

function loadingSection(title: string, text: string) {
  return (
    <Section icon={CalendarDays} title={title}>
      <div className="flex items-center gap-2 text-sm text-muted-foreground">
        <LoaderCircle className="size-4 animate-spin" />
        {text}
      </div>
    </Section>
  );
}

type AppointmentDesktopDetailWorkspaceContentProps = {
  detailLoading: boolean;
  detailError: string;
  detail: AppointmentDetail | null;
  detailVersion: number;
  detailTab: AppointmentWorkspaceTab;
  extendedResourcesReady: boolean;
  appointmentsNotice: string;
  detailAttention: AppointmentAttentionItem | null;
  timelineEvents: AppointmentTimelineEvent[];
  appointments: AppointmentListItem[];
  providers: ProviderSummary[];
  providersError?: string;
  taxonomyNodes: ProviderTaxonomyNode[];
  staff: StaffOption[];
  patientAssigneeIds: ReadonlySet<string>;
  interpreters: InterpreterOption[];
  permissions: AppointmentPermissions;
  currentUserId?: string;
  currentUserRole?: string;
  detailDefaultAssigneeId: string;
  doctorFollowUpAssignees: StaffOption[];
  handoffStakeholders: HandoffStakeholder[];
  followUpAssigneeId: string;
  setFollowUpAssigneeId: (value: string) => void;
  detailChecklist: ChecklistItem[];
  detailReminders: ReminderEntry[];
  detailTasks: TaskEntry[];
  taskAssignableStaff: StaffOption[];
  detailServices: ConciergeServiceEntry[];
  detailReport: ReportSummary | null;
  doctorDirectedReminders: ReminderEntry[];
  doctorDirectedTasks: TaskEntry[];
  incomingDataChecklist: ChecklistItem[];
  incomingDataReminders: ReminderEntry[];
  incomingDataTasks: TaskEntry[];
  packageEndReminders: ReminderEntry[];
  packageEndTasks: TaskEntry[];
  externalCommunicationEntries: AppointmentCommunicationEntry[];
  externalHandoffReminders: ReminderEntry[];
  externalHandoffTasks: TaskEntry[];
  findingsChecklist: ChecklistItem[];
  findingsReminders: ReminderEntry[];
  findingsTasks: TaskEntry[];
  openChecklistCount: number;
  openTaskCount: number;
  pendingReminderCount: number;
  interpreterReportReady: boolean;
  completionWarnings: string[];
  reportReviewMeta: string;
  detailDisplay: {
    canSubmitInterpreterReport: boolean;
    canResubmitRejectedReport: boolean;
    showReportReviewActions: boolean;
    canShowConciergeSection: boolean;
    canShowBillingHandoffSection: boolean;
  };
  nonMedicalProviders: ProviderSummary[];
  conciergeStaff: StaffOption[];
  billingStaff: StaffOption[];
  billingHandoffReminders: ReminderEntry[];
  billingHandoffTasks: TaskEntry[];
  openBillingHandoffTasks: TaskEntry[];
  readyConciergeServices: ConciergeServiceEntry[];
  settledConciergeServices: ConciergeServiceEntry[];
  billingReadinessWarnings: string[];
  onOpenDetail: (id: string) => void;
  onOpenPreview: (kind: LinkedPreviewKind, label: string) => void;
  onRefresh: () => void;
  onError: (message: string) => void;
  onNotice: (message: string) => void;
  onEditSaved: (notice: string) => void;
  onDeleteAppointment: (id: string) => Promise<void>;
  onFollowUpVisitCreated: (payload: { id?: string; notice: string }) => void;
};

function useAppointmentDesktopDetailWorkspaceContentContent({
  detailLoading,
  detailError,
  detail,
  detailVersion,
  detailTab,
  extendedResourcesReady,
  appointmentsNotice,
  detailAttention,
  timelineEvents,
  appointments,
  providers,
  providersError,
  taxonomyNodes,
  staff,
  patientAssigneeIds,
  interpreters,
  permissions,
  currentUserId,
  currentUserRole,
  detailDefaultAssigneeId,
  doctorFollowUpAssignees,
  handoffStakeholders,
  followUpAssigneeId,
  setFollowUpAssigneeId,
  detailChecklist,
  detailReminders,
  detailTasks,
  taskAssignableStaff,
  detailServices,
  detailReport,
  doctorDirectedReminders,
  doctorDirectedTasks,
  incomingDataChecklist,
  incomingDataReminders,
  incomingDataTasks,
  packageEndReminders,
  packageEndTasks,
  externalCommunicationEntries,
  externalHandoffReminders,
  externalHandoffTasks,
  findingsChecklist,
  findingsReminders,
  findingsTasks,
  openChecklistCount,
  openTaskCount,
  pendingReminderCount,
  interpreterReportReady,
  completionWarnings,
  reportReviewMeta,
  detailDisplay,
  nonMedicalProviders,
  conciergeStaff,
  billingStaff,
  billingHandoffReminders,
  billingHandoffTasks,
  openBillingHandoffTasks,
  readyConciergeServices,
  settledConciergeServices,
  billingReadinessWarnings,
  onOpenDetail,
  onOpenPreview,
  onRefresh,
  onError,
  onNotice,
  onEditSaved,
  onDeleteAppointment,
  onFollowUpVisitCreated,
}: AppointmentDesktopDetailWorkspaceContentProps) {
  const { appointmentText } = useAppointmentLabels();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const [overviewEditAppointmentId, setOverviewEditAppointmentId] = useState<string | null>(null);
  const overviewEditOpen = Boolean(
    detail?.id && overviewEditAppointmentId === detail.id,
  );
  const detailId = detail?.id ?? null;
  const restrictedRecord = detail?.is_blocked === true;
  useEffect(() => {
    if (!detailId) return;
    setRestrictedAppointmentWorkspace(detailId, restrictedRecord);
    return () => setRestrictedAppointmentWorkspace(detailId, false);
  }, [detailId, restrictedRecord]);
  const handleOverviewEditOpenChange = (open: boolean) => {
    setOverviewEditAppointmentId(open ? detail?.id ?? null : null);
  };
  const {
    canSubmitInterpreterReport,
    canResubmitRejectedReport,
    showReportReviewActions,
    canShowConciergeSection,
    canShowBillingHandoffSection,
  } = detailDisplay;

  if (detailLoading) {
    return (
      <div className="flex min-h-[320px] items-center justify-center text-muted-foreground">
        <LoaderCircle className="mr-2 size-4 animate-spin" />
        {appointmentText("appointments_loading_appointment")}
      </div>
    );
  }

  if (detailError && !detail) {
    return <Banner tone="error" withIcon>{detailError}</Banner>;
  }

  if (!detail) {
    return (
      <section className={appointmentSectionCardClassName("p-5")}>
        <EmptyState
          text={appointmentText("appointments_select_an_appointment_from_the_calendar_or_list")}
        />
      </section>
    );
  }

  const coordinationEmpty = appointmentText("appointments_no_coordination_surfaces_are_available_for_this_appointm");
  const workflowEmpty = appointmentText("appointments_no_workflow_surfaces_are_available_for_this_appointment");
  const notesEmpty = appointmentText("appointments_no_notes_are_available_for_this_appointment");

  const showOverviewDetails = detailTab === "overview";
  const showTimelineTab = detailTab === "timeline";
  const showCoordinationTab = detailTab === "coordination";
  const showClinicalTab = detailTab === "clinical";
  const showWorkflowTab = detailTab === "workflow";
  const showServicesTab = detailTab === "services";
  const showNotesTab = detailTab === "notes";

  const showWorkflowCompletionSection = permissions.canManageStatus;
  const showWorkflowStatusSection = permissions.canManageStatus;
  const showWorkflowScheduleSection = permissions.canEditSchedule;
  const hasAssignedInterpreter = Boolean(detail.interpreter_id);
  const isOwnInterpreterAssignment =
    hasAssignedInterpreter && detail.interpreter_id === currentUserId;
  const canRespondOnBehalf =
    currentUserRole === "ceo" &&
    hasAssignedInterpreter &&
    !isOwnInterpreterAssignment;
  const interpreterInOverviewOnly =
    permissions.canRespondToAssignment &&
    isOwnInterpreterAssignment &&
    !permissions.canAssignInterpreter;
  const showWorkflowInterpreterSection =
    permissions.canAssignInterpreter ||
    (permissions.canRespondToAssignment &&
      ((isOwnInterpreterAssignment && !interpreterInOverviewOnly) ||
        canRespondOnBehalf));
  const showWorkflowChecklistSection = permissions.canManageChecklist;
  const showWorkflowRemindersSection = permissions.canViewReminders;
  const showWorkflowTasksSection = permissions.canViewTasks;
  const hasWorkflowContent =
    showWorkflowCompletionSection ||
    showWorkflowStatusSection ||
    showWorkflowScheduleSection ||
    showWorkflowInterpreterSection ||
    showWorkflowChecklistSection ||
    showWorkflowRemindersSection ||
    showWorkflowTasksSection;

  return (
    <div className="space-y-4">
      {detailError ? (
        <Banner tone="error" withIcon>{detailError}</Banner>
      ) : null}
      {appointmentsNotice ? (
        <Banner tone="warning" withIcon>{appointmentsNotice}</Banner>
      ) : null}
      <MemoizedAppointmentOverviewSection
        detail={detail}
        canEdit={permissions.canEditSchedule}
        canDelete={permissions.canDelete}
        canCancel={permissions.canManageStatus}
        onEdit={() => setOverviewEditAppointmentId(detail.id)}
        onDelete={() => onDeleteAppointment(detail.id)}
        onCancelled={onRefresh}
        onOpenDetail={onOpenDetail}
        statusControl={
          permissions.canManageStatus ? (
            <AppointmentStatusToggleControl
              detail={detail}
              openChecklistCount={openChecklistCount}
              onRefresh={onRefresh}
              onError={onError}
            />
          ) : undefined
        }
      />
      {permissions.canEditSchedule && overviewEditOpen ? (
        <Suspense fallback={null}>
          <LazyEditAppointmentSection
            detail={detail}
            appointments={appointments}
            providers={providers}
            providersError={providersError}
            taxonomyNodes={taxonomyNodes}
            staff={staff}
            interpreters={interpreters}
            permissions={permissions}
            currentUserId={currentUserId}
            currentUserRole={currentUserRole}
            showSummary={false}
            open={overviewEditOpen}
            onOpenChange={handleOverviewEditOpenChange}
            onSaved={onEditSaved}
          />
        </Suspense>
      ) : null}

      {showOverviewDetails ? (
        <>
          {permissions.canRespondToAssignment &&
          (isOwnInterpreterAssignment ||
            (canRespondOnBehalf && !isClosedAppointmentStatus(detail.status))) ? (
            <MemoizedAppointmentInterpreterSection
              detail={detail}
              interpreters={interpreters}
              currentUserId={currentUserId}
              canAssign={false}
              canRespond
              onRefresh={onRefresh}
              onError={onError}
            />
          ) : null}
          <MemoizedAppointmentSnapshotSection detail={detail} />
          {detailAttention ? (
            <MemoizedAppointmentAttentionSection attention={detailAttention} />
          ) : null}
          <MemoizedAppointmentLinksSection
            detail={detail}
            onOpenPreview={onOpenPreview}
          />
        </>
      ) : null}

      {showTimelineTab ? (
        <MemoizedAppointmentTimelineSection
          key={`${detail.id}:${detailVersion}:workspace`}
          timelineEvents={timelineEvents}
        />
      ) : null}

      {showCoordinationTab ? (
        extendedResourcesReady ? (
          <Suspense
            fallback={loadingSection(
              appointmentText("appointments_coordination_surface"),
              appointmentText("appointments_loading_coordination_surface"),
            )}
          >
            <LazyCoordinationSection
              detail={detail}
              appointments={appointments}
              providers={providers}
              taxonomyNodes={taxonomyNodes}
              staff={staff}
              patientAssigneeIds={patientAssigneeIds}
              interpreters={interpreters}
              permissions={permissions}
              currentUserId={currentUserId}
              currentUserRole={currentUserRole}
              handoffStakeholders={handoffStakeholders}
              followUpAssigneeId={followUpAssigneeId}
              setFollowUpAssigneeId={setFollowUpAssigneeId}
              detailDefaultAssigneeId={detailDefaultAssigneeId}
              doctorFollowUpAssignees={doctorFollowUpAssignees}
              doctorDirectedReminders={doctorDirectedReminders}
              doctorDirectedTasks={doctorDirectedTasks}
              packageEndReminders={packageEndReminders}
              packageEndTasks={packageEndTasks}
              externalCommunicationEntries={externalCommunicationEntries}
              externalHandoffReminders={externalHandoffReminders}
              externalHandoffTasks={externalHandoffTasks}
              coordinationEmpty={coordinationEmpty}
              defaultPackageEndTitle={tr.appointments_new ?? ""}
              onRefresh={onRefresh}
              onError={onError}
              onFollowUpVisitCreated={onFollowUpVisitCreated}
            />
          </Suspense>
        ) : (
          loadingSection(
            appointmentText("appointments_coordination_surface"),
            appointmentText("appointments_loading_coordination_data"),
          )
        )
      ) : null}

      {showClinicalTab ? (
        extendedResourcesReady ? (
          <Suspense
            fallback={loadingSection(
              appointmentText("appointments_clinical_surface"),
              appointmentText("appointments_loading_clinical_surface"),
            )}
          >
            <LazyClinicalSection
              detail={detail}
              permissions={permissions}
              detailDefaultAssigneeId={detailDefaultAssigneeId}
              doctorFollowUpAssignees={doctorFollowUpAssignees}
              incomingDataChecklist={incomingDataChecklist}
              incomingDataReminders={incomingDataReminders}
              incomingDataTasks={incomingDataTasks}
              findingsChecklist={findingsChecklist}
              findingsReminders={findingsReminders}
              findingsTasks={findingsTasks}
              detailReport={detailReport}
              reportReviewMeta={reportReviewMeta}
              canSubmitInterpreterReport={canSubmitInterpreterReport}
              canResubmitRejectedReport={canResubmitRejectedReport}
              showReportReviewActions={showReportReviewActions}
              onRefresh={onRefresh}
              onError={onError}
            />
          </Suspense>
        ) : (
          loadingSection(
            appointmentText("appointments_clinical_surface"),
            appointmentText("appointments_loading_clinical_data"),
          )
        )
      ) : null}

      {showWorkflowTab ? (
        hasWorkflowContent ? (
          extendedResourcesReady ? (
            <Suspense
              fallback={loadingSection(
                appointmentText("appointments_workflow_cockpit"),
                appointmentText("appointments_loading_workflow_data"),
              )}
            >
              <LazyAppointmentWorkflowTab
                detail={detail}
                detailReport={detailReport}
                staff={staff}
                patientAssigneeIds={patientAssigneeIds}
                interpreters={interpreters}
                currentUserId={currentUserId}
                permissions={permissions}
                handoffStakeholders={handoffStakeholders}
                followUpAssigneeId={followUpAssigneeId}
                setFollowUpAssigneeId={setFollowUpAssigneeId}
                openChecklistCount={openChecklistCount}
                openTaskCount={openTaskCount}
                pendingReminderCount={pendingReminderCount}
                interpreterReportReady={interpreterReportReady}
                completionWarnings={completionWarnings}
                statusInHeader
                interpreterInOverview={interpreterInOverviewOnly}
                checklistItems={detailChecklist}
                reminders={detailReminders}
                tasks={detailTasks}
                taskAssignableStaff={taskAssignableStaff}
                editAppointmentSection={
                  showWorkflowScheduleSection ? (
                    <Suspense fallback={null}>
                      <LazyEditAppointmentSection
                        detail={detail}
                        appointments={appointments}
                        providers={providers}
                        taxonomyNodes={taxonomyNodes}
                        staff={staff}
                        interpreters={interpreters}
                        permissions={permissions}
                        currentUserId={currentUserId}
                        currentUserRole={currentUserRole}
                        onSaved={onEditSaved}
                      />
                    </Suspense>
                  ) : null
                }
                onRefresh={onRefresh}
                onError={onError}
                onNotice={onNotice}
              />
            </Suspense>
          ) : (
            loadingSection(
              appointmentText("appointments_workflow_cockpit"),
              appointmentText("appointments_loading_workflow_data"),
            )
          )
        ) : (
          <section className={appointmentSectionCardClassName("p-5")}>
            <EmptyState text={workflowEmpty} />
          </section>
        )
      ) : null}

      {showServicesTab ? (
        extendedResourcesReady ? (
          <Suspense
            fallback={loadingSection(
              appointmentText("appointments_services_and_billing"),
              appointmentText("appointments_loading_services_surface"),
            )}
          >
            <LazyServicesSection
              detail={detail}
              detailServices={detailServices}
              detailReport={detailReport}
              reportReviewMeta={reportReviewMeta}
              interpreterReportReady={interpreterReportReady}
              serviceAccess={{
                canShowConciergeSection,
                canShowBillingHandoffSection,
                canManageConciergeServices: permissions.canManageConciergeServices,
                canManageConciergeBilling: permissions.canManageConciergeBilling,
                canCreateTasks: permissions.canCreateTasks,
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
              onRefresh={onRefresh}
              onError={onError}
            />
          </Suspense>
        ) : (
          loadingSection(
            appointmentText("appointments_services_and_billing"),
            appointmentText("appointments_loading_services_data"),
          )
        )
      ) : null}

      {showNotesTab ? (
        <Suspense
          fallback={<section className={appointmentSectionCardClassName("p-5")} />}
        >
          <LazyNotesSection
            detail={detail}
            canViewNotes={permissions.canViewNotes}
            emptyText={notesEmpty}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

function AppointmentDesktopDetailWorkspaceContent(...args: Parameters<typeof useAppointmentDesktopDetailWorkspaceContentContent>) {
  return useAppointmentDesktopDetailWorkspaceContentContent(...args);
}

export const MemoizedAppointmentDesktopDetailWorkspaceContent = memo(
  AppointmentDesktopDetailWorkspaceContent,
);
