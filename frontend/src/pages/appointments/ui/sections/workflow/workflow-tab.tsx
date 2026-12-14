import { memo, useMemo, type ReactNode } from "react";

import { Banner } from "@/components/ui-shell";
import { useAuth } from "@/lib/auth";
import { buildAppointmentWorkflowSummary } from "@/pages/appointments/model/selectors";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import type {
  AppointmentDetail,
  AppointmentPermissions,
  ChecklistItem,
  HandoffStakeholder,
  InterpreterOption,
  ReminderEntry,
  ReportSummary,
  StaffOption,
  TaskEntry,
} from "@/pages/appointments/model/types";
import { MemoizedAppointmentChecklistSection } from "./checklist-section";
import { MemoizedAppointmentCompletionSection } from "./completion-section";
import { MemoizedAppointmentInterpreterSection } from "./interpreter-section";
import { MemoizedAppointmentRemindersSection } from "./reminders-section";
import { MemoizedAppointmentStatusSection } from "./status-section";
import { MemoizedAppointmentTasksSection } from "./tasks-section";

export type AppointmentWorkflowTabProps = {
  detail: AppointmentDetail;
  detailReport: ReportSummary | null;
  staff: StaffOption[];
  patientAssigneeIds: ReadonlySet<string>;
  interpreters: InterpreterOption[];
  currentUserId?: string;
  permissions: AppointmentPermissions;
  handoffStakeholders: HandoffStakeholder[];
  followUpAssigneeId: string;
  setFollowUpAssigneeId: (value: string) => void;
  openChecklistCount: number;
  openTaskCount: number;
  pendingReminderCount: number;
  interpreterReportReady: boolean;
  completionWarnings: string[];
  checklistItems: ChecklistItem[];
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  taskAssignableStaff: StaffOption[];
  editAppointmentSection?: ReactNode;
  onRefresh: () => void;
  onError: (message: string) => void;
  onNotice: (message: string) => void;
  statusInHeader?: boolean;
  interpreterInOverview?: boolean;
};

type AppointmentWorkflowOverviewSectionProps = {
  checklistProgressValue: string;
  completionWarnings: string[];
  interpreterGateDescription: string;
  interpreterGateValue: string;
  workflowSummary: ReturnType<typeof buildAppointmentWorkflowSummary>;
};

function AppointmentWorkflowOverviewSection({
  completionWarnings,
}: AppointmentWorkflowOverviewSectionProps) {
  const { appointmentText } = useAppointmentLabels();
  if (completionWarnings.length === 0) return null;
  return (
    <Banner tone="warning" withIcon>
      <div className="space-y-1">
        <p className="font-medium">
          {appointmentText("appointments_operational_blockers_remain_before_closure")}
        </p>
        {completionWarnings.map((warning) => (
          <p key={warning}>{warning}</p>
        ))}
      </div>
    </Banner>
  );
}

export function AppointmentWorkflowTab({
  detail,
  detailReport,
  staff,
  patientAssigneeIds,
  interpreters,
  currentUserId,
  permissions,
  handoffStakeholders,
  followUpAssigneeId,
  setFollowUpAssigneeId,
  openChecklistCount,
  openTaskCount,
  pendingReminderCount,
  interpreterReportReady,
  completionWarnings,
  checklistItems,
  reminders,
  tasks,
  taskAssignableStaff,
  editAppointmentSection,
  onRefresh,
  onError,
  onNotice,
  statusInHeader: statusInHeaderProp,
  interpreterInOverview: interpreterInOverviewProp,
}: AppointmentWorkflowTabProps) {
  const statusInHeader = statusInHeaderProp ?? false;
  const interpreterInOverview = interpreterInOverviewProp ?? false;
  const { appointmentText, reportApprovalLabel } = useAppointmentLabels();
  const { user } = useAuth();
  const actorUserId = currentUserId ?? user?.id;
  const isOwnInterpreterAssignment =
    Boolean(detail.interpreter_id) && detail.interpreter_id === actorUserId;
  const isCeoOnBehalfAssignment =
    user?.role === "ceo" &&
    Boolean(detail.interpreter_id) &&
    !isOwnInterpreterAssignment;
  const showCompletionSection = permissions.canManageStatus;
  const showStatusSection = permissions.canManageStatus && !statusInHeader;
  const showScheduleSection = permissions.canEditSchedule;
  const showInterpreterSection =
    permissions.canAssignInterpreter ||
    (!interpreterInOverview &&
      permissions.canRespondToAssignment &&
      (isOwnInterpreterAssignment || isCeoOnBehalfAssignment));
  const showChecklistSection = permissions.canViewChecklist;
  const showReminderSection = permissions.canViewReminders;
  const showTaskSection = permissions.canViewTasks;

  const workflowSummary = useMemo(
    () =>
      buildAppointmentWorkflowSummary({
        showCompletionSection,
        showStatusSection,
        showScheduleSection,
        showInterpreterSection,
        showChecklistSection,
        showReminderSection,
        showTaskSection,
        checklistTotalCount: checklistItems.length,
        openChecklistCount,
        openTaskCount,
        pendingReminderCount,
        interpreterRequired: Boolean(detail.interpreter_id),
        interpreterReady: interpreterReportReady,
      }),
    [
      checklistItems.length,
      detail.interpreter_id,
      interpreterReportReady,
      openChecklistCount,
      openTaskCount,
      pendingReminderCount,
      showChecklistSection,
      showCompletionSection,
      showInterpreterSection,
      showReminderSection,
      showScheduleSection,
      showStatusSection,
      showTaskSection,
    ],
  );

  const showTransitionLane = workflowSummary.transitionSurfaceCount > 0;
  const showLogisticsLane = workflowSummary.logisticsSurfaceCount > 0;
  const showBacklogLane = workflowSummary.backlogSurfaceCount > 0;

  const checklistProgressValue = checklistItems.length
    ? `${workflowSummary.checklistCompletedCount}/${checklistItems.length}`
    : appointmentText("appointments_none");
  const interpreterGateValue =
    workflowSummary.interpreterGate === "not_required"
      ? appointmentText("appointments_not_required")
      : workflowSummary.interpreterGate === "ready"
        ? appointmentText("appointments_approved")
        : appointmentText("appointments_pending_2");
  const interpreterGateDescription =
    workflowSummary.interpreterGate === "not_required"
      ? appointmentText("appointments_no_interpreter_linked_to_this_appointment")
      : detailReport
        ? reportApprovalLabel(detailReport.approval_status)
        : appointmentText("appointments_report_or_approval_is_still_pending");

  return (
    <>
      <AppointmentWorkflowOverviewSection
        checklistProgressValue={checklistProgressValue}
        completionWarnings={completionWarnings}
        interpreterGateDescription={interpreterGateDescription}
        interpreterGateValue={interpreterGateValue}
        workflowSummary={workflowSummary}
      />
      {showTransitionLane ? (
        <div>
          <div className="grid gap-3 xl:grid-cols-2">
            {showCompletionSection ? (
              <div className="xl:col-span-2">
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
                  showStatusToggle={showStatusSection}
                  statusInHeader={statusInHeader}
                  onRefresh={onRefresh}
                  onError={onError}
                  onNotice={onNotice}
                />
              </div>
            ) : null}
            {showStatusSection && !showCompletionSection ? (
              <div className="xl:col-span-2">
                <MemoizedAppointmentStatusSection
                  detail={detail}
                  openChecklistCount={openChecklistCount}
                  onError={onError}
                />
              </div>
            ) : null}
          </div>
        </div>
      ) : null}

      {showLogisticsLane ? (
        <div>
          <div className="grid gap-3">
            {showScheduleSection ? editAppointmentSection : null}
            {showInterpreterSection ? (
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
          </div>
        </div>
      ) : null}

      {showBacklogLane ? (
        <div>
          <div className="space-y-4">
            {showChecklistSection ? (
              <MemoizedAppointmentChecklistSection
                detail={detail}
                items={checklistItems}
                readOnly={!permissions.canManageChecklist}
                onRefresh={onRefresh}
                onError={onError}
              />
            ) : null}

            {showReminderSection || showTaskSection ? (
              <div className="grid gap-3">
                {showReminderSection ? (
                  <MemoizedAppointmentRemindersSection
                    detail={detail}
                    reminders={reminders}
                    staff={staff}
                    patientAssigneeIds={patientAssigneeIds}
                    canManageReminders={permissions.canManageReminders}
                    currentUserId={currentUserId}
                    onRefresh={onRefresh}
                    onError={onError}
                  />
                ) : null}
                {showTaskSection ? (
                  <MemoizedAppointmentTasksSection
                    detail={detail}
                    tasks={tasks}
                    assignableStaff={taskAssignableStaff}
                    canCreateTasks={permissions.canCreateTasks}
                    onRefresh={onRefresh}
                    onError={onError}
                  />
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
      ) : null}
    </>
  );
}

export const MemoizedAppointmentWorkflowTab = memo(AppointmentWorkflowTab);
