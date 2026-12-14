import { memo, useState } from "react";
import { CalendarDays, LoaderCircle } from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Banner } from "@/components/ui-shell";
import {
  SheetContent,
} from "@/components/ui/sheet";
import { useLang } from "@/lib/i18n";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import type {
  AppointmentAttentionItem,
  AppointmentCommunicationEntry,
  AppointmentDetail,
  AppointmentListItem,
  AppointmentPermissions,
  AppointmentTimelineEvent,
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
import { MemoizedAppointmentBillingHandoffSection } from "@/pages/appointments/ui/sections/billing-handoff-section";
import {
  MemoizedAppointmentFindingsSection,
  MemoizedAppointmentIncomingDataSection,
} from "@/pages/appointments/ui/sections/clinical-follow-up-sections";
import { MemoizedAppointmentConciergeSection } from "@/pages/appointments/ui/sections/concierge-section";
import { MemoizedEditAppointmentSection } from "@/pages/appointments/ui/sections/edit-appointment-section";
import { MemoizedAppointmentExternalHandoffSection } from "@/pages/appointments/ui/sections/external-handoff-section";
import { MemoizedAppointmentFollowUpVisitSection } from "@/pages/appointments/ui/sections/follow-up-visit-section";
import { MemoizedAppointmentHandoffSection } from "@/pages/appointments/ui/sections/handoff-section";
import { MemoizedAppointmentLinksSection } from "@/pages/appointments/ui/sections/links-section";
import { MemoizedAppointmentNotesSection } from "@/pages/appointments/ui/sections/notes-section";
import { MemoizedAppointmentOverviewSection } from "@/pages/appointments/ui/sections/overview-section";
import { MemoizedAppointmentReportSection } from "@/pages/appointments/ui/sections/report-section";
import { MemoizedAppointmentSnapshotSection } from "@/pages/appointments/ui/sections/snapshot-section";
import { MemoizedAppointmentTimelineSection } from "@/pages/appointments/ui/sections/timeline-section";
import {
  MemoizedAppointmentDoctorFollowUpSection,
  MemoizedAppointmentPackageEndSection,
} from "@/pages/appointments/ui/sections/workflow-follow-up-sections";
import { MemoizedAppointmentChecklistSection } from "@/pages/appointments/ui/sections/workflow/checklist-section";
import { MemoizedAppointmentCompletionSection } from "@/pages/appointments/ui/sections/workflow/completion-section";
import { MemoizedAppointmentInterpreterSection } from "@/pages/appointments/ui/sections/workflow/interpreter-section";
import { MemoizedAppointmentRemindersSection } from "@/pages/appointments/ui/sections/workflow/reminders-section";
import { MemoizedAppointmentStatusSection } from "@/pages/appointments/ui/sections/workflow/status-section";
import { MemoizedAppointmentTasksSection } from "@/pages/appointments/ui/sections/workflow/tasks-section";

export type AppointmentMobileDetailSheetContentProps = {
  detailLoading: boolean;
  detailError: string;
  detail: AppointmentDetail | null;
  detailVersion: number;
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
  taskAssignableStaff: StaffOption[];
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
  openDetailSheet: (id: string) => void;
  openLinkedPreview: (kind: LinkedPreviewKind, label: string) => void;
  onRefresh: () => void;
  onError: (message: string) => void;
  onNotice: (message: string) => void;
  onFollowUpVisitCreated: (payload: { id?: string; notice: string }) => void;
  onEditSaved: (notice: string) => void;
  onDeleteAppointment: (id: string) => Promise<void>;
};

function useAppointmentMobileDetailSheetContentContent({
  detailLoading,
  detailError,
  detail,
  detailVersion,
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
  taskAssignableStaff,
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
  openDetailSheet,
  openLinkedPreview,
  onRefresh,
  onError,
  onNotice,
  onFollowUpVisitCreated,
  onEditSaved,
  onDeleteAppointment,
}: AppointmentMobileDetailSheetContentProps) {
  const { appointmentText } = useAppointmentLabels();
  const { t } = useLang();
  const [overviewEditAppointmentId, setOverviewEditAppointmentId] = useState<string | null>(null);
  const overviewEditOpen = Boolean(
    detail?.id && overviewEditAppointmentId === detail.id,
  );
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
  const isInterpreterRole =
    currentUserRole === "interpreter" || currentUserRole === "teamlead_interpreter";
  const hasAssignedInterpreter = Boolean(detail?.interpreter_id);
  const isOwnInterpreterAssignment =
    hasAssignedInterpreter && detail?.interpreter_id === currentUserId;
  const canRespondOnBehalf =
    currentUserRole === "ceo" &&
    hasAssignedInterpreter &&
    !isOwnInterpreterAssignment;
  const canShowInterpreterSection = Boolean(
    detail &&
      (permissions.canAssignInterpreter ||
        (permissions.canRespondToAssignment &&
          (isOwnInterpreterAssignment || canRespondOnBehalf))),
  );
  const hoistInterpreterSection = isInterpreterRole && canShowInterpreterSection;
  const hoistReportSection =
    isInterpreterRole &&
    permissions.canViewReport &&
    (canSubmitInterpreterReport || showReportReviewActions || Boolean(detailReport));

  return (
    <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[860px]">
      <AdminSheetScaffold
        icon={CalendarDays}
        title={t.appointments_title}
        headerClassName="px-4 py-3"
        bodyClassName="flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] space-y-4 px-4 pt-4 pb-[max(1.25rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:px-5"
      >
        {detailLoading ? (
            <div className="flex min-h-[320px] items-center justify-center text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {appointmentText("appointments_loading_appointment")}
            </div>
          ) : detailError && !detail ? (
            <div className="pt-5">
              <Banner tone="error" withIcon>{detailError}</Banner>
            </div>
          ) : detail ? (
            <div className="space-y-4 pt-4">
              {detailError ? (
                <Banner tone="error" withIcon>{detailError}</Banner>
              ) : null}
              <MemoizedAppointmentOverviewSection
                detail={detail}
                canEdit={permissions.canEditSchedule}
                canDelete={permissions.canDelete}
                canCancel={permissions.canManageStatus}
                onEdit={() => setOverviewEditAppointmentId(detail.id)}
                onDelete={() => onDeleteAppointment(detail.id)}
                onCancelled={onRefresh}
                onOpenDetail={openDetailSheet}
              />
              {permissions.canEditSchedule && overviewEditOpen ? (
                <MemoizedEditAppointmentSection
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
              ) : null}
              {hoistInterpreterSection ? (
                <MemoizedAppointmentInterpreterSection
                  detail={detail}
                  interpreters={interpreters}
                  currentUserId={currentUserId}
                  canAssign={permissions.canAssignInterpreter}
                  canRespond={permissions.canRespondToAssignment}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}
              {hoistReportSection ? (
                <MemoizedAppointmentReportSection
                  detail={detail}
                  detailReport={detailReport}
                  reportReviewMeta={reportReviewMeta}
                  reportActions={{
                    canSubmitInterpreterReport,
                    canResubmitRejectedReport,
                    showReportReviewActions,
                    canApproveReport: permissions.canApproveReport,
                    canRejectReport: permissions.canRejectReport,
                  }}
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
                onOpenPreview={openLinkedPreview}
              />
              <MemoizedAppointmentTimelineSection
                key={`${detail.id}:${detailVersion}`}
                timelineEvents={timelineEvents}
              />

              {!detail.is_blocked ? (
                <MemoizedAppointmentHandoffSection
                  detail={detail}
                  handoffStakeholders={handoffStakeholders}
                  followUpAssigneeId={followUpAssigneeId}
                  setFollowUpAssigneeId={setFollowUpAssigneeId}
                  canManageReminders={permissions.canManageReminders}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {!detail.is_blocked && detail.type === "medical" && permissions.canCreate ? (
                <MemoizedAppointmentFollowUpVisitSection
                  detail={detail}
                  appointments={appointments}
                  providers={providers}
                  taxonomyNodes={taxonomyNodes}
                  staff={staff}
                  interpreters={interpreters}
                  defaultReminderUserId={detailDefaultAssigneeId}
                  patientAssigneeIds={patientAssigneeIds}
                  currentUserId={currentUserId}
                  currentUserRole={currentUserRole}
                  onCreated={onFollowUpVisitCreated}
                />
              ) : null}

              {!detail.is_blocked && detail.type === "medical" && permissions.canViewReminders ? (
                <MemoizedAppointmentDoctorFollowUpSection
                  detail={detail}
                  reminders={doctorDirectedReminders}
                  tasks={doctorDirectedTasks}
                  assignees={doctorFollowUpAssignees}
                  defaultAssigneeId={detailDefaultAssigneeId}
                  canManageReminders={permissions.canManageReminders}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {!detail.is_blocked && detail.type === "medical" &&
              permissions.canManageChecklist &&
              permissions.canViewReminders ? (
                <MemoizedAppointmentIncomingDataSection
                  detail={detail}
                  checklist={incomingDataChecklist}
                  reminders={incomingDataReminders}
                  tasks={incomingDataTasks}
                  assignees={doctorFollowUpAssignees}
                  defaultAssigneeId={detailDefaultAssigneeId}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {!detail.is_blocked && detail.type === "medical" &&
              permissions.canViewReminders &&
              detail.order_id ? (
                <MemoizedAppointmentPackageEndSection
                  detail={detail}
                  reminders={packageEndReminders}
                  tasks={packageEndTasks}
                  assignees={doctorFollowUpAssignees}
                  defaultAssigneeId={detailDefaultAssigneeId}
                  defaultTitle={t.appointments_new ?? ""}
                  canManageReminders={permissions.canManageReminders}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {!detail.is_blocked &&
              permissions.canViewCommunications &&
              (detail.provider_id || detail.doctor_id) ? (
                <MemoizedAppointmentExternalHandoffSection
                  detail={detail}
                  communications={externalCommunicationEntries}
                  reminders={externalHandoffReminders}
                  tasks={externalHandoffTasks}
                  assignees={doctorFollowUpAssignees}
                  defaultAssigneeId={detailDefaultAssigneeId}
                  canManageCommunications={permissions.canManageCommunications}
                  canViewReminders={permissions.canViewReminders}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {!detail.is_blocked &&
              permissions.canManageChecklist &&
              permissions.canViewReminders &&
              (detail.provider_id || detail.doctor_id) ? (
                <MemoizedAppointmentFindingsSection
                  detail={detail}
                  checklist={findingsChecklist}
                  reminders={findingsReminders}
                  tasks={findingsTasks}
                  assignees={doctorFollowUpAssignees}
                  defaultAssigneeId={detailDefaultAssigneeId}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {permissions.canManageStatus ||
              permissions.canAssignInterpreter ||
              (permissions.canRespondToAssignment &&
                (isOwnInterpreterAssignment || canRespondOnBehalf)) ||
              permissions.canManageChecklist ||
              permissions.canViewReminders ? (
                <>
                  {permissions.canManageStatus ? (
                    <MemoizedAppointmentCompletionSection
                      detail={detail}
                      detailReport={detailReport}
                      handoffStakeholders={handoffStakeholders}
                      openChecklistCount={openChecklistCount}
                      openTaskCount={openTaskCount}
                      pendingReminderCount={pendingReminderCount}
                      interpreterReportReady={interpreterReportReady}
                      followUpAssigneeId={followUpAssigneeId}
                      setFollowUpAssigneeId={setFollowUpAssigneeId}
                      onRefresh={onRefresh}
                      onError={onError}
                      onNotice={onNotice}
                    />
                  ) : null}
                  {permissions.canManageStatus ? (
                    <MemoizedAppointmentStatusSection
                      detail={detail}
                      openChecklistCount={openChecklistCount}
                      onRefresh={onRefresh}
                      onError={onError}
                    />
                  ) : null}
                  {!hoistInterpreterSection && canShowInterpreterSection ? (
                    <MemoizedAppointmentInterpreterSection
                      detail={detail}
                      interpreters={interpreters}
                      currentUserId={currentUserId}
                      canAssign={permissions.canAssignInterpreter}
                      canRespond={permissions.canRespondToAssignment}
                      onRefresh={onRefresh}
                      onError={onError}
                    />
                  ) : null}
                  {permissions.canManageChecklist ? (
                    <MemoizedAppointmentChecklistSection
                      detail={detail}
                      items={detailChecklist}
                      onRefresh={onRefresh}
                      onError={onError}
                    />
                  ) : null}
                  {permissions.canViewReminders ? (
                    <MemoizedAppointmentRemindersSection
                      detail={detail}
                      reminders={detailReminders}
                      staff={staff}
                      patientAssigneeIds={patientAssigneeIds}
                      canManageReminders={permissions.canManageReminders}
                      currentUserId={currentUserId}
                      onRefresh={onRefresh}
                      onError={onError}
                    />
                  ) : null}
                </>
              ) : null}

              {permissions.canViewReport && !hoistReportSection ? (
                <MemoizedAppointmentReportSection
                  detail={detail}
                  detailReport={detailReport}
                  reportReviewMeta={reportReviewMeta}
                  reportActions={{
                    canSubmitInterpreterReport,
                    canResubmitRejectedReport,
                    showReportReviewActions,
                    canApproveReport: permissions.canApproveReport,
                    canRejectReport: permissions.canRejectReport,
                  }}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {permissions.canViewTasks ? (
                <MemoizedAppointmentTasksSection
                  detail={detail}
                  tasks={detailTasks}
                  assignableStaff={taskAssignableStaff}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {canShowConciergeSection ? (
                <MemoizedAppointmentConciergeSection
                  detail={detail}
                  services={detailServices}
                  nonMedicalProviders={nonMedicalProviders}
                  conciergeStaff={conciergeStaff}
                  canManageConciergeServices={
                    permissions.canManageConciergeServices
                  }
                  canManageConciergeBilling={permissions.canManageConciergeBilling}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              {canShowBillingHandoffSection ? (
                <MemoizedAppointmentBillingHandoffSection
                  detail={detail}
                  detailReport={detailReport}
                  reportReviewMeta={reportReviewMeta}
                  interpreterReportReady={interpreterReportReady}
                  serviceCount={detailServices.length}
                  billingStaff={billingStaff}
                  reminders={billingHandoffReminders}
                  tasks={billingHandoffTasks}
                  openTasks={openBillingHandoffTasks}
                  readyServices={readyConciergeServices}
                  settledServices={settledConciergeServices}
                  warnings={billingReadinessWarnings}
                  canManageConciergeBilling={permissions.canManageConciergeBilling}
                  canCreateTasks={permissions.canCreateTasks}
                  onRefresh={onRefresh}
                  onError={onError}
                />
              ) : null}

              <MemoizedAppointmentNotesSection
                detail={detail}
                canViewNotes={permissions.canViewNotes}
                emptyText={t.patients_notes}
                hideWhenUnavailable
              />
            </div>
        ) : (
            <div className="flex min-h-[320px] items-center justify-center text-muted-foreground">
              {appointmentText("appointments_select_an_appointment_from_the_calendar_or_list")}
            </div>
        )}
      </AdminSheetScaffold>
    </SheetContent>
  );
}

function AppointmentMobileDetailSheetContent(...args: Parameters<typeof useAppointmentMobileDetailSheetContentContent>) {
  return useAppointmentMobileDetailSheetContentContent(...args);
}

export const MemoizedAppointmentMobileDetailSheetContent = memo(
  AppointmentMobileDetailSheetContent,
);
