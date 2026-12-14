import type { Translations } from "@/lib/i18n";

import {
  BILLING_HANDOFF_PREFIX,
  DOCTOR_FOLLOW_UP_PREFIX,
  EXTERNAL_HANDOFF_PREFIX,
  FINDINGS_CHECKLIST_PREFIX,
  FINDINGS_FOLLOW_UP_PREFIX,
  INCOMING_DATA_CHECKLIST_PREFIX,
  INCOMING_DATA_PREFIX,
  PACKAGE_END_FOLLOW_UP_PREFIX,
} from "./constants";
import { canRemindAboutAppointment } from "./staff-roles";
import type {
  AppointmentCommunicationEntry,
  AppointmentDetail,
  ChecklistItem,
  ConciergeServiceEntry,
  HandoffStakeholder,
  PatientAssignment,
  ReminderEntry,
  ReportSummary,
  StaffOption,
  TaskEntry,
} from "./types";

export type AppointmentDetailDerivedState = {
  handoffStakeholders: HandoffStakeholder[];
  openChecklistCount: number;
  openTaskCount: number;
  pendingReminderCount: number;
  doctorDirectedReminders: ReminderEntry[];
  doctorDirectedTasks: TaskEntry[];
  packageEndReminders: ReminderEntry[];
  packageEndTasks: TaskEntry[];
  externalCommunicationEntries: AppointmentCommunicationEntry[];
  externalHandoffReminders: ReminderEntry[];
  externalHandoffTasks: TaskEntry[];
  billingHandoffReminders: ReminderEntry[];
  billingHandoffTasks: TaskEntry[];
  canShowBillingHandoffSection: boolean;
  findingsChecklist: ChecklistItem[];
  findingsReminders: ReminderEntry[];
  findingsTasks: TaskEntry[];
  incomingDataChecklist: ChecklistItem[];
  incomingDataReminders: ReminderEntry[];
  incomingDataTasks: TaskEntry[];
  doctorFollowUpAssignees: StaffOption[];
  interpreterReportReady: boolean;
  readyConciergeServices: ConciergeServiceEntry[];
  settledConciergeServices: ConciergeServiceEntry[];
  openBillingHandoffTasks: TaskEntry[];
  billingReadinessWarnings: string[];
  completionWarnings: string[];
};

export const EMPTY_DETAIL_DERIVED_STATE: AppointmentDetailDerivedState = {
  handoffStakeholders: [],
  openChecklistCount: 0,
  openTaskCount: 0,
  pendingReminderCount: 0,
  doctorDirectedReminders: [],
  doctorDirectedTasks: [],
  packageEndReminders: [],
  packageEndTasks: [],
  externalCommunicationEntries: [],
  externalHandoffReminders: [],
  externalHandoffTasks: [],
  billingHandoffReminders: [],
  billingHandoffTasks: [],
  canShowBillingHandoffSection: false,
  findingsChecklist: [],
  findingsReminders: [],
  findingsTasks: [],
  incomingDataChecklist: [],
  incomingDataReminders: [],
  incomingDataTasks: [],
  doctorFollowUpAssignees: [],
  interpreterReportReady: true,
  readyConciergeServices: [],
  settledConciergeServices: [],
  openBillingHandoffTasks: [],
  billingReadinessWarnings: [],
  completionWarnings: [],
};

export function buildAppointmentTimelineLabels(t: Translations) {
  return {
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
  };
}

type DeriveAppointmentDetailStateParams = {
  detail: AppointmentDetail | null;
  detailAssignments: PatientAssignment[];
  detailChecklist: ChecklistItem[];
  detailReminders: ReminderEntry[];
  detailTasks: TaskEntry[];
  detailCommunications: AppointmentCommunicationEntry[];
  detailServices: ConciergeServiceEntry[];
  detailReport: ReportSummary | null;
  taskAssignableStaff: StaffOption[];
  patientAssigneeIds: ReadonlySet<string>;
  billingStaffCount: number;
  canManageConciergeBilling: boolean;
  currentUserRole?: string;
  buildHandoffStakeholders: (
    detail: AppointmentDetail,
    assignments: PatientAssignment[],
    labels: {
      patients_title: string;
      patients_assign_owner: string;
      role_interpreter: string;
    },
  ) => HandoffStakeholder[];
  handoffLabels: {
    patients_title: string;
    patients_assign_owner: string;
    role_interpreter: string;
  };
  billingSyncMissingOrderLabel: string;
  billingSyncMissingCatalogLabel: string;
  appointmentText: (key: string) => string;
  appointmentPluralText: (key: string, count: number) => string;
};

export function deriveAppointmentDetailState({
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
  billingStaffCount,
  canManageConciergeBilling,
  currentUserRole,
  buildHandoffStakeholders,
  handoffLabels,
  billingSyncMissingOrderLabel,
  billingSyncMissingCatalogLabel,
  appointmentText,
  appointmentPluralText,
}: DeriveAppointmentDetailStateParams): AppointmentDetailDerivedState {
  const handoffStakeholders =
    detail && !detail.is_blocked
      ? buildHandoffStakeholders(detail, detailAssignments, handoffLabels)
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

  const doctorFollowUpAssigneeMap = new Map<
    string,
    { id: string; name: string; role: string }
  >();
  for (const item of handoffStakeholders) {
    if (!item.canReceiveReminder) continue;
    if (item.role === "ceo" && currentUserRole !== "ceo") continue;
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

  const interpreterReportReady =
    !detail?.interpreter_id || detail.interpreter_response === "declined"
      ? true
      : detailReport?.approval_status === "approved";
  const canShowBillingHandoffSection =
    canManageConciergeBilling ||
    billingHandoffTasks.length > 0 ||
    billingHandoffReminders.length > 0;

  const billingReadinessWarnings = [
    detail?.interpreter_id && !interpreterReportReady
      ? appointmentText(
          "appointments_billing_is_waiting_for_an_approved_interpreter_report",
        )
      : "",
    detailReport?.approval_status === "approved" &&
    detailReport.billing_sync_status === "missing_order"
      ? billingSyncMissingOrderLabel
      : "",
    detailReport?.approval_status === "approved" &&
    detailReport.billing_sync_status === "missing_catalog"
      ? billingSyncMissingCatalogLabel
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
      ? appointmentText(
          "appointments_concierge_services_are_not_assigned_to_a_billing_status",
        )
      : "",
    billingStaffCount === 0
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
      ? appointmentText(
          "appointments_interpreter_report_or_approval_is_still_pending",
        )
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
}
