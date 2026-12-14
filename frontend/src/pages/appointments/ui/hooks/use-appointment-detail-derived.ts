import { useMemo } from "react";

import { formatUiText, type Translations } from "@/lib/i18n";
import {
  EMPTY_DETAIL_DERIVED_STATE,
  buildAppointmentTimelineLabels,
  deriveAppointmentDetailState,
} from "@/pages/appointments/model/detail-derived-state";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { useAppointmentFormatters } from "@/pages/appointments/model/runtime-formatters";
import {
  appointmentReportActions,
  useAppointmentSelectors,
} from "@/pages/appointments/model/selectors";
import {
  activePatientAssigneeIds,
  isAppointmentTaskAssignableRole,
} from "@/pages/appointments/model/staff-roles";
import type {
  AppointmentAttentionItem,
  AppointmentCommunicationEntry,
  AppointmentDetail,
  AppointmentPermissions,
  AppointmentWorkspaceTab,
  ChecklistItem,
  ConciergeServiceEntry,
  PatientAssignment,
  ProviderSummary,
  ReminderEntry,
  ReportSummary,
  StaffOption,
  TaskEntry,
} from "@/pages/appointments/model/types";
import { useAppointmentWorkflowHelpers } from "@/pages/appointments/model/workflow-helpers";

type UseAppointmentDetailDerivedParams = {
  detail: AppointmentDetail | null;
  detailOpen: boolean;
  detailTab: AppointmentWorkspaceTab;
  isMobile: boolean;
  detailAssignments: PatientAssignment[];
  detailChecklist: ChecklistItem[];
  detailReminders: ReminderEntry[];
  detailTasks: TaskEntry[];
  detailCommunications: AppointmentCommunicationEntry[];
  detailServices: ConciergeServiceEntry[];
  detailReport: ReportSummary | null;
  staff: StaffOption[];
  providers: ProviderSummary[];
  attentionIndex: ReadonlyMap<string, AppointmentAttentionItem>;
  permissions: AppointmentPermissions;
  currentUserId?: string;
  currentUserRole?: string;
  t: Translations;
  tr: Record<string, string>;
};

export function useAppointmentDetailDerived({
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
  currentUserId,
  currentUserRole,
  t,
  tr,
}: UseAppointmentDetailDerivedParams) {
  const { appointmentPluralText, appointmentText } = useAppointmentLabels();
  const { buildHandoffStakeholders } = useAppointmentWorkflowHelpers();
  const { formatAppointmentDateTimeLabel: formatDateTimeLabel } =
    useAppointmentFormatters();
  const { buildAppointmentTimelineEvents } = useAppointmentSelectors();

  const taskAssignableStaff = useMemo(
    () =>
      staff.filter((member) =>
        isAppointmentTaskAssignableRole(member.role, currentUserRole),
      ),
    [currentUserRole, staff],
  );
  const billingStaff = useMemo(
    () => staff.filter((member) => member.role === "billing"),
    [staff],
  );
  const patientAssigneeIds = useMemo(
    () => activePatientAssigneeIds(detailAssignments),
    [detailAssignments],
  );
  const conciergeStaff = useMemo(
    () => staff.filter((member) => member.role === "concierge"),
    [staff],
  );
  const nonMedicalProviders = useMemo(
    () =>
      providers.filter((provider) => provider.provider_type === "non_medical"),
    [providers],
  );
  const canShowConciergeSection =
    permissions.canViewConciergeServices &&
    (detail?.type === "non_medical" || detailServices.length > 0);

  const shouldBuildExtendedDetailDerivedState =
    Boolean(detail) &&
    (isMobile ||
      detailTab === "coordination" ||
      detailTab === "clinical" ||
      detailTab === "workflow" ||
      detailTab === "services");

  const derivedState = useMemo(() => {
    if (!shouldBuildExtendedDetailDerivedState) {
      return EMPTY_DETAIL_DERIVED_STATE;
    }

    return deriveAppointmentDetailState({
      detail,
      detailAssignments,
      detailChecklist,
      detailReminders,
      detailTasks,
      detailCommunications,
      detailServices,
      detailReport,
      taskAssignableStaff,
      patientAssigneeIds,
      billingStaffCount: billingStaff.length,
      canManageConciergeBilling: permissions.canManageConciergeBilling,
      currentUserRole,
      buildHandoffStakeholders,
      handoffLabels: {
        patients_title: tr.patients_title,
        patients_assign_owner: tr.patients_assign_owner,
        role_interpreter: tr.role_interpreter,
      },
      billingSyncMissingOrderLabel: t.appointments_billing_sync_missing_order,
      billingSyncMissingCatalogLabel:
        t.appointments_billing_sync_missing_catalog,
      appointmentText,
      appointmentPluralText,
    });
  }, [
    appointmentPluralText,
    appointmentText,
    billingStaff.length,
    buildHandoffStakeholders,
    currentUserRole,
    detail,
    detailAssignments,
    detailChecklist,
    detailCommunications,
    detailReminders,
    detailReport,
    detailServices,
    detailTasks,
    patientAssigneeIds,
    permissions.canManageConciergeBilling,
    shouldBuildExtendedDetailDerivedState,
    t.appointments_billing_sync_missing_catalog,
    t.appointments_billing_sync_missing_order,
    taskAssignableStaff,
    tr.patients_assign_owner,
    tr.patients_title,
    tr.role_interpreter,
  ]);

  const {
    canSubmitInterpreterReport,
    canResubmitRejectedReport,
    showReportReviewActions,
  } = appointmentReportActions({
    permissions,
    currentUserId,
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

  const timelineLabels = useMemo(() => buildAppointmentTimelineLabels(t), [t]);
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
      buildAppointmentTimelineEvents,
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

  return {
    ...derivedState,
    taskAssignableStaff,
    billingStaff,
    patientAssigneeIds,
    conciergeStaff,
    nonMedicalProviders,
    canShowConciergeSection,
    canSubmitInterpreterReport,
    canResubmitRejectedReport,
    showReportReviewActions,
    reportReviewMeta,
    timelineEvents,
    detailAttention,
  };
}
