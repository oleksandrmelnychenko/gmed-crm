import {
  appDateTimeFormat,
  berlinLocalInputToIso,
  dateOrInstant,
  formatAppDate,
} from "@/lib/app-time-zone";
import {
  formatUiText,
  getLang,
  t as translateCatalog,
  type Translations,
  useLanguageBound,
} from "@/lib/i18n";
import { actorRole, hasCapability, type Actor } from "@/lib/permissions";
import {
  appointmentListDays,
  isMultiDayAppointment,
  multiDayAppointmentLabel,
} from "@/pages/appointments/model/appointment-span";
import { isClosedAppointmentStatus } from "@/pages/appointments/model/completion-rules";
import { localizeTaskNote, localizeTaskTitle } from "@/lib/task-labels";
import {
  communicationChannelLabel,
  communicationDirectionLabel,
  responseLabel,
} from "@/pages/appointments/model/labels";
import { patientPermissions } from "@/pages/patients/model/list-model";
import type {
  AppointmentPermissions,
  AppointmentTimelineEvent,
  AppointmentTimelineKind,
  AppointmentTimelineTone,
  AppointmentWorkflowSummary,
  InterpreterMobileAgendaItem,
  InterpreterMobileAgendaSection,
  LinkedPatientPermissions,
} from "@/pages/appointments/model/types";

export type {
  AppointmentTimelineEvent,
  AppointmentTimelineKind,
  AppointmentTimelineTone,
  AppointmentWorkflowSummary,
  InterpreterMobileAgendaItem,
  InterpreterMobileAgendaSection,
} from "@/pages/appointments/model/types";
export { normalizeAppointmentWorkspaceTab } from "@/pages/appointments/model/workspace-tabs";

const LEGACY_CONCIERGE_TRANSFER_COMPLETED_SOURCES = [
  "Completed airport arrival step. Driver waited at hotel lobby and escorted patient to admission desk. Completed concierge-linked transfer.",
] as const;

/**
 * Appointment screen permissions from the capability registry. Only the two
 * assignment-side flags stay role-bound: responding to an interpreter
 * assignment and submitting the visit report are the assignee's own actions
 * (the server accepts both from the booked `interpreter`,
 * `teamlead_interpreter`, or `ceo`).
 */
export function appointmentPermissions(actor?: Actor): AppointmentPermissions {
  const role = actorRole(actor);
  const can = (capability: string) => hasCapability(actor, capability);
  const canView = can("appointments.view");
  const canEdit = can("appointments.edit");
  const coordinates = can("appointments.status");
  const approvesReports = can("appointments.report.approve");
  const submitsReports = can("appointments.report.submit");
  // The service checklist belongs to the roles that run the service workflow.
  const managesChecklist = coordinates || (canEdit && can("services.edit"));
  // The CEO assistant reads both and changes neither (QA 2026-11-01).
  const assistant = role === "ceo_assistant";
  return {
    canViewPage: canView,
    // The interpreter team lead only assigns and replaces interpreters: the
    // server refuses a visit created by this role and gives it no patient
    // list to choose from (release QA D R-04).
    canCreate: canEdit && role !== "teamlead_interpreter",
    canEditSchedule: canEdit,
    canDelete: can("appointments.delete"),
    canManageStatus: coordinates,
    canAssignInterpreter: can("appointments.assign_interpreter"),
    canManageChecklist: managesChecklist,
    canViewChecklist: managesChecklist || assistant,
    canViewReminders: canView,
    canManageReminders: coordinates,
    canRespondToAssignment:
      submitsReports &&
      (role === "interpreter" || role === "teamlead_interpreter" || role === "ceo"),
    canSubmitReport:
      submitsReports &&
      (role === "interpreter" || role === "teamlead_interpreter" || role === "ceo"),
    canViewReport: approvesReports || submitsReports || assistant,
    canApproveReport: approvesReports,
    canRejectReport: approvesReports,
    canSelfReviewOwnReport: approvesReports && role === "ceo",
    canViewNotes: canView && can("patients.medical.view"),
    canViewTasks: canView && can("tasks.use"),
    canCreateTasks: coordinates && can("tasks.use"),
    canViewConciergeServices: canView && can("services.view"),
    canManageConciergeServices: canEdit && can("services.edit"),
    canManageConciergeBilling: coordinates,
    canViewCommunications: canView,
    canManageCommunications: canEdit,
  };
}

/**
 * A concierge sees a medical appointment only as a blocked slot. The server
 * refuses to reschedule it, to manage its checklist or communications and to
 * assign an interpreter there, so the detail view offers none of that.
 */
export function blockedSlotPermissions(
  permissions: AppointmentPermissions,
): AppointmentPermissions {
  return {
    ...permissions,
    canEditSchedule: false,
    canDelete: false,
    canManageStatus: false,
    canAssignInterpreter: false,
    canManageChecklist: false,
    canViewChecklist: false,
    canManageReminders: false,
    canViewNotes: false,
    canViewCommunications: false,
    canManageCommunications: false,
  };
}

/**
 * The permissions for one appointment. A concierge sees a medical appointment
 * only as a blocked slot, and the server reports per appointment whether the
 * caller may change it (`can_edit`): the team lead reviews reports of the
 * team's appointments but changes only those of its own patients, so every
 * change action is withheld there while report review stays — and booking
 * another interpreter, which the server reports apart
 * (`can_assign_interpreter`, owner decision 2026-11-10).
 */
export function appointmentRecordPermissions(
  permissions: AppointmentPermissions,
  record:
    | {
        is_blocked?: boolean;
        can_edit?: boolean;
        can_assign_interpreter?: boolean;
        status?: string | null;
      }
    | null
    | undefined,
): AppointmentPermissions {
  if (!record) return permissions;
  const blockedScoped = record.is_blocked ? blockedSlotPermissions(permissions) : permissions;
  // A cancelled appointment closed its reminders; the server takes no new ones.
  const scoped =
    record.status === "cancelled"
      ? { ...blockedScoped, canManageReminders: false }
      : blockedScoped;
  if (record.can_edit !== false) return scoped;
  return {
    ...scoped,
    canEditSchedule: false,
    canDelete: false,
    canManageStatus: false,
    canAssignInterpreter:
      scoped.canAssignInterpreter && record.can_assign_interpreter === true,
    canManageChecklist: false,
    canManageReminders: false,
    canManageCommunications: false,
  };
}

/**
 * Whether the calendar may drag or resize this appointment. The server
 * refuses to reschedule a completed or cancelled appointment.
 */
export function canRescheduleAppointmentItem(
  canEditSchedule: boolean,
  item: { is_blocked?: boolean; can_edit?: boolean; status?: string | null },
): boolean {
  return (
    canEditSchedule &&
    !item.is_blocked &&
    item.can_edit !== false &&
    !isClosedAppointmentStatus(item.status)
  );
}

/**
 * The server completes a reminder for the coordinating roles (CEO, Patient
 * Manager) or for the user it is addressed to; everyone else gets a 404, so
 * the "mark complete" action is only offered to them.
 */
export function canCompleteAppointmentReminder(
  reminder: { user_id: string; is_completed: boolean },
  canManageReminders: boolean,
  currentUserId?: string,
): boolean {
  if (reminder.is_completed) return false;
  return (
    canManageReminders ||
    (Boolean(currentUserId) && reminder.user_id === currentUserId)
  );
}

/**
 * The appointments page is read-only without `appointments.edit`, but the
 * interpreter can still respond to assignments and submit visit reports on
 * it, so a "view only" banner above those working buttons would be wrong.
 * Those assignee-owned controls open a `WritableScope` inside the page scope
 * (report sheet, assignment response); everything else stays disabled.
 */
export function appointmentsReadOnlyScope(actor?: Actor) {
  const permissions = appointmentPermissions(actor);
  return {
    active: !permissions.canEditSchedule,
    banner: !(permissions.canRespondToAssignment || permissions.canSubmitReport),
  };
}

export function linkedPatientPermissions(actor?: Actor): LinkedPatientPermissions {
  const { canCreateEdit, canViewAssignments, canManageAssignments } = patientPermissions(actor);
  return { canCreateEdit, canViewAssignments, canManageAssignments };
}

type TimelineDetail = {
  id: string;
  title: string;
  date: string;
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  patient_pid: string;
  patient_name: string;
  provider_name: string | null;
  doctor_name: string | null;
  interpreter_name: string | null;
  interpreter_response: string | null;
  /** The interpreter's question or the reason for declining. */
  interpreter_response_comment?: string | null;
  /** When the interpreter was booked or answered last, if the server knows. */
  interpreter_state_at?: string | null;
  created_at: string;
};

type TimelineChecklistItem = {
  id: string;
  phase: string;
  item_text: string;
  is_completed: boolean;
  completed_at: string | null;
};

type TimelineReminderEntry = {
  id: string;
  title: string;
  description: string | null;
  remind_at: string;
  is_completed: boolean;
  completed_at: string | null;
  user_name: string;
};

type TimelineTaskEntry = {
  id: string;
  title: string;
  description: string | null;
  assigned_to_name: string;
  assigned_to_role: string;
  due_date: string | null;
  status: string;
  priority: string;
  completed_at: string | null;
  created_at: string;
};

type TimelineServiceEntry = {
  id: string;
  title: string;
  status: string;
  assigned_concierge_name: string | null;
  starts_at: string | null;
  completed_at: string | null;
  created_at: string;
};

type TimelineReportSummary = {
  id: string;
  interpreter_name: string;
  hours: string;
  report_text: string | null;
  approval_status: string;
  approved_by_name: string | null;
  approved_at: string | null;
  created_at: string;
  notes?: string | null;
};

type TimelineCommunicationEntry = {
  id: string;
  target_type: "clinic" | "doctor" | "service_provider";
  direction: "outbound" | "inbound";
  channel: "phone" | "email" | "portal" | "fax" | "whatsapp" | "other";
  status: "planned" | "sent" | "answered" | "closed" | "cancelled";
  subject: string;
  message: string | null;
  contact_name: string | null;
  due_at: string | null;
  responded_at: string | null;
  closed_at: string | null;
  created_at: string;
  updated_at: string;
  created_by_name: string;
  provider_name: string | null;
  doctor_name: string | null;
};

const FINDINGS_PREFIX = "Findings:";
const INCOMING_DATA_PREFIX = "Incoming data:";
const DOCTOR_FOLLOW_UP_PREFIX = "Doctor-directed:";
const PACKAGE_END_PREFIX = "Package-end:";
const EXTERNAL_HANDOFF_PREFIX = "External handoff:";
const BILLING_HANDOFF_PREFIX = "Billing handoff:";
const FINDINGS_CHECKLIST_PREFIX = "[Findings]";
const INCOMING_DATA_CHECKLIST_PREFIX = "[Incoming data]";
function buildSlotLabel(detail: TimelineDetail) {
  if (isMultiDayAppointment(detail)) {
    return multiDayAppointmentLabel(detail, (day) => formatAppDate(day) || day);
  }
  const date = formatAppDate(detail.date) || detail.date;
  return detail.time_start
    ? `${date} ${detail.time_start}${detail.time_end ? `-${detail.time_end}` : ""}`
    : date;
}

function kindFromTitle(title: string): AppointmentTimelineKind {
  if (
    title.startsWith(FINDINGS_PREFIX) ||
    title.startsWith(DOCTOR_FOLLOW_UP_PREFIX) ||
    title.startsWith(PACKAGE_END_PREFIX)
  ) {
    return "followup";
  }
  if (
    title.startsWith(INCOMING_DATA_PREFIX) ||
    title.startsWith(INCOMING_DATA_CHECKLIST_PREFIX)
  ) {
    return "clinical";
  }
  if (
    title.startsWith(EXTERNAL_HANDOFF_PREFIX) ||
    title.startsWith(FINDINGS_CHECKLIST_PREFIX)
  ) {
    return "workflow";
  }
  if (title.startsWith(BILLING_HANDOFF_PREFIX)) {
    return "workflow";
  }
  return "workflow";
}

function toneFromTaskStatus(status: string): AppointmentTimelineTone {
  switch (status) {
    case "completed":
      return "success";
    case "cancelled":
      return "danger";
    case "blocked":
      return "warning";
    default:
      return "info";
  }
}

function toneFromCommunicationStatus(
  status: TimelineCommunicationEntry["status"],
): AppointmentTimelineTone {
  switch (status) {
    case "answered":
    case "closed":
      return "success";
    case "cancelled":
      return "danger";
    case "planned":
      return "warning";
    default:
      return "info";
  }
}

function communicationTargetLabel(entry: TimelineCommunicationEntry) {
  const dictionary = translateCatalog(getLang());
  switch (entry.target_type) {
    case "doctor":
      return entry.doctor_name || dictionary.common_doctor;
    case "service_provider":
      return entry.provider_name || dictionary.common_provider;
    default:
      return entry.provider_name || dictionary.common_provider;
  }
}

function localizeKnownTimelineText(
  value: string | null | undefined,
  labels: {
    appointments_legacy_concierge_transfer_completed_source: string;
    appointments_timeline_concierge_transfer_completed: string;
  },
  prefixLabels: ReadonlyArray<{ source: string; label: string }> = [],
) {
  if (!value) return value ?? "";
  const normalized = value.trim();
  const conciergeTransferSources = [
    labels.appointments_legacy_concierge_transfer_completed_source,
    ...LEGACY_CONCIERGE_TRANSFER_COMPLETED_SOURCES,
  ];
  if (conciergeTransferSources.some((source) => normalized === source.trim())) {
    return labels.appointments_timeline_concierge_transfer_completed;
  }
  for (const item of prefixLabels) {
    const prefixWithSpace = `${item.source} `;
    if (normalized.startsWith(prefixWithSpace)) {
      return `${item.label}: ${normalized.slice(prefixWithSpace.length).trim()}`;
    }
    if (normalized === item.source) {
      return item.label;
    }
  }
  // Generated concierge tasks, reminders and checklist items.
  const lang = getLang();
  const title = localizeTaskTitle(value, lang);
  return title === value ? localizeTaskNote(value, lang) : title;
}

function formatInterpreterMobileAgendaDateLabel(
  date: string,
  todayDate: string,
  todayLabel = translateCatalog(getLang()).dash_patients_today,
) {
  if (date === todayDate) return todayLabel;
  const day = formatAppDate(date);
  if (!day) return date;
  // The weekday and "DD.MM.YYYY" ("Montag, 28.09.2026").
  const weekday = appDateTimeFormat(getLang() === "de" ? "de-DE" : "ru-RU", {
    weekday: "long",
  }).format(dateOrInstant(date));
  return `${weekday}, ${day}`;
}

export function shouldUseInterpreterMobileAgenda(
  role: string | undefined,
  isMobile: boolean,
) {
  return (
    isMobile && (role === "interpreter" || role === "teamlead_interpreter")
  );
}

export function buildInterpreterMobileAgendaSections<
  T extends InterpreterMobileAgendaItem,
>(
  items: T[],
  todayDate: string,
  todayLabel = translateCatalog(getLang()).dash_patients_today,
  /** The loaded window of days: a visit that began before it is not listed under earlier days. */
  range?: { dateFrom?: string | null; dateTo?: string | null },
): InterpreterMobileAgendaSection<T>[] {
  const grouped = new Map<string, T[]>();
  // A visit over several days stands under each of its days; on a later day
  // it has been running since midnight and sorts first.
  const sorted = items
    .filter((item) => item.status !== "cancelled")
    .flatMap((item) =>
      appointmentListDays(item, range).map((day) => ({
        day,
        item,
        key: `${day}T${
          day === item.date ? (item.time_start ?? "23:59") : item.time_start ? "00:00" : "23:59"
        }${item.id}`,
      })),
    )
    .toSorted((left, right) => left.key.localeCompare(right.key));

  for (const { day, item } of sorted) {
    const existing = grouped.get(day);
    if (existing) {
      existing.push(item);
    } else {
      grouped.set(day, [item]);
    }
  }

  return [...grouped.entries()].map(([date, groupItems]) => ({
    date,
    label: formatInterpreterMobileAgendaDateLabel(date, todayDate, todayLabel),
    itemCount: groupItems.length,
    pendingResponseCount: groupItems.filter(
      (item) => item.interpreter_response === "pending",
    ).length,
    items: groupItems,
  }));
}

export function canResubmitInterpreterReport(params: {
  approvalStatus?: string | null;
  currentUserId?: string | null;
  interpreterId?: string | null;
}) {
  return (
    params.approvalStatus === "rejected" &&
    Boolean(params.currentUserId) &&
    params.currentUserId === params.interpreterId
  );
}

/**
 * Report controls for one appointment. Submitting a report, updating one while
 * it is still pending review, or resubmitting a returned one belongs to the
 * interpreter assigned to the visit: the server accepts
 * `POST /appointments/{id}/report` from that user only. Reviewers see
 * approve/reject while the latest report is pending; a team lead booked as the
 * interpreter leaves the review to someone else (the server answers 403),
 * while the CEO may review their own report directly.
 */
export function appointmentReportActions(params: {
  permissions: Pick<
    AppointmentPermissions,
    "canSubmitReport" | "canApproveReport" | "canRejectReport"
  > &
    Partial<Pick<AppointmentPermissions, "canSelfReviewOwnReport">>;
  currentUserId?: string | null;
  interpreterId?: string | null;
  interpreterResponse?: string | null;
  report?: { approval_status: string; interpreter_id?: string | null } | null;
}) {
  const { permissions, currentUserId, interpreterId, interpreterResponse, report } = params;
  const isAssignedInterpreter =
    Boolean(currentUserId) && currentUserId === interpreterId;
  const isDeclined = interpreterResponse === "declined";
  const isOwnPendingReport =
    report?.approval_status === "pending" &&
    isAssignedInterpreter &&
    (!report.interpreter_id || report.interpreter_id === currentUserId);
  const canResubmitRejectedReport =
    permissions.canSubmitReport &&
    !isDeclined &&
    canResubmitInterpreterReport({
      approvalStatus: report?.approval_status,
      currentUserId,
      interpreterId: report?.interpreter_id ?? interpreterId,
    });
  return {
    canSubmitInterpreterReport:
      permissions.canSubmitReport &&
      isAssignedInterpreter &&
      !isDeclined &&
      (!report || report.approval_status === "rejected" || isOwnPendingReport),
    canResubmitRejectedReport,
    showReportReviewActions:
      (permissions.canApproveReport || permissions.canRejectReport) &&
      report?.approval_status === "pending" &&
      (Boolean(permissions.canSelfReviewOwnReport) ||
        !(Boolean(currentUserId) && report?.interpreter_id === currentUserId)),
  };
}

export function buildAppointmentWorkflowSummary(args: {
  showCompletionSection: boolean;
  showStatusSection: boolean;
  showScheduleSection: boolean;
  showInterpreterSection: boolean;
  showChecklistSection: boolean;
  showReminderSection: boolean;
  showTaskSection: boolean;
  checklistTotalCount: number;
  openChecklistCount: number;
  openTaskCount: number;
  pendingReminderCount: number;
  interpreterRequired: boolean;
  interpreterReady: boolean;
}): AppointmentWorkflowSummary {
  const transitionSurfaceCount =
    Number(args.showCompletionSection) + Number(args.showStatusSection);
  const logisticsSurfaceCount =
    Number(args.showScheduleSection) + Number(args.showInterpreterSection);
  const backlogSurfaceCount =
    Number(args.showChecklistSection) +
    Number(args.showReminderSection) +
    Number(args.showTaskSection);

  return {
    visibleSurfaceCount:
      transitionSurfaceCount + logisticsSurfaceCount + backlogSurfaceCount,
    transitionSurfaceCount,
    logisticsSurfaceCount,
    backlogSurfaceCount,
    openIssueCount:
      args.openChecklistCount + args.openTaskCount + args.pendingReminderCount,
    checklistCompletedCount: Math.max(
      args.checklistTotalCount - args.openChecklistCount,
      0,
    ),
    followUpQueueCount: args.openTaskCount + args.pendingReminderCount,
    interpreterGate: !args.interpreterRequired
      ? "not_required"
      : args.interpreterReady
        ? "ready"
        : "pending",
  };
}

export function buildAppointmentTimelineEvents(args: {
  detail: TimelineDetail | null;
  checklist: TimelineChecklistItem[];
  reminders: TimelineReminderEntry[];
  tasks: TimelineTaskEntry[];
  services: TimelineServiceEntry[];
  report: TimelineReportSummary | null;
  communications: TimelineCommunicationEntry[];
  labels?: Pick<
    Translations,
    | "appointments_timeline_appointment_created"
    | "appointments_timeline_scheduled_slot"
    | "appointments_timeline_interpreter_pending"
    | "appointments_timeline_interpreter_assigned"
    | "appointments_timeline_interpreter_accepted"
    | "appointments_timeline_interpreter_declined"
    | "appointments_timeline_interpreter_discussion"
    | "appointments_timeline_checklist_completed"
    | "appointments_timeline_checklist_pending"
    | "appointments_timeline_external_response_logged"
    | "appointments_timeline_external_communication_cancelled"
    | "appointments_timeline_external_communication_closed"
    | "appointments_timeline_interpreter_report_submitted"
    | "appointments_timeline_interpreter_report_approved"
    | "appointments_timeline_interpreter_report_rejected"
    | "appointments_timeline_concierge_transfer_completed"
  >;
}) {
  const {
    detail,
    checklist,
    reminders,
    tasks,
    services,
    report,
    communications,
  } = args;
  if (!detail) return [] as AppointmentTimelineEvent[];
  const dictionary = translateCatalog(getLang());
  const ui = (
    key: string,
    values?: Record<string, string | number | boolean | null | undefined>,
  ) => formatUiText(dictionary.uiText[key] ?? key, values);
  const labels = {
    appointments_legacy_concierge_transfer_completed_source:
      dictionary.uiText.appointments_legacy_concierge_transfer_completed_source,
    appointments_timeline_appointment_created:
      dictionary.appointments_timeline_appointment_created,
    appointments_timeline_scheduled_slot:
      dictionary.appointments_timeline_scheduled_slot,
    appointments_timeline_interpreter_pending:
      dictionary.appointments_timeline_interpreter_pending,
    appointments_timeline_interpreter_assigned:
      dictionary.appointments_timeline_interpreter_assigned,
    appointments_timeline_interpreter_accepted:
      dictionary.appointments_timeline_interpreter_accepted,
    appointments_timeline_interpreter_declined:
      dictionary.appointments_timeline_interpreter_declined,
    appointments_timeline_interpreter_discussion:
      dictionary.appointments_timeline_interpreter_discussion,
    appointments_timeline_checklist_completed:
      dictionary.appointments_timeline_checklist_completed,
    appointments_timeline_checklist_pending:
      dictionary.appointments_timeline_checklist_pending,
    appointments_timeline_external_response_logged:
      dictionary.appointments_timeline_external_response_logged,
    appointments_timeline_external_communication_cancelled:
      dictionary.appointments_timeline_external_communication_cancelled,
    appointments_timeline_external_communication_closed:
      dictionary.appointments_timeline_external_communication_closed,
    appointments_timeline_interpreter_report_submitted:
      dictionary.appointments_timeline_interpreter_report_submitted,
    appointments_timeline_interpreter_report_approved:
      dictionary.appointments_timeline_interpreter_report_approved,
    appointments_timeline_interpreter_report_rejected:
      dictionary.appointments_timeline_interpreter_report_rejected,
    appointments_timeline_concierge_transfer_completed:
      dictionary.appointments_timeline_concierge_transfer_completed,
    ...args.labels,
  };
  const timelinePrefixLabels = [
    {
      source: DOCTOR_FOLLOW_UP_PREFIX,
      label: ui("appointments_timeline_prefix_doctor_directed"),
    },
    {
      source: PACKAGE_END_PREFIX,
      label: ui("appointments_timeline_prefix_package_end"),
    },
    {
      source: EXTERNAL_HANDOFF_PREFIX,
      label: ui("appointments_timeline_prefix_external_handoff"),
    },
    {
      source: BILLING_HANDOFF_PREFIX,
      label: ui("appointments_timeline_prefix_billing_handoff"),
    },
    {
      source: FINDINGS_PREFIX,
      label: ui("appointments_timeline_prefix_findings"),
    },
    {
      source: FINDINGS_CHECKLIST_PREFIX,
      label: ui("appointments_timeline_prefix_findings"),
    },
    {
      source: INCOMING_DATA_PREFIX,
      label: ui("appointments_timeline_prefix_incoming_data"),
    },
    {
      source: INCOMING_DATA_CHECKLIST_PREFIX,
      label: ui("appointments_timeline_prefix_incoming_data"),
    },
  ];

  // The slot is a Berlin wall-clock time without an offset. As an instant it
  // is shown (and sorted) like every other entry, whatever zone the browser is in.
  const slotAt =
    berlinLocalInputToIso(`${detail.date}T${detail.time_start ?? "09:00"}`) ??
    detail.date;
  const events: AppointmentTimelineEvent[] = [
    {
      id: `created:${detail.id}`,
      occurredAt: detail.created_at,
      title: labels.appointments_timeline_appointment_created,
      detail: `${detail.patient_pid} · ${detail.title}`,
      kind: "workflow",
      tone: "info",
    },
    {
      id: `slot:${detail.id}`,
      occurredAt: slotAt,
      title: labels.appointments_timeline_scheduled_slot,
      detail: [
        buildSlotLabel(detail),
        detail.provider_name
          ? ui("appointments_description_clinic", {
              clinic: detail.provider_name,
            })
          : "",
        detail.doctor_name
          ? ui("appointments_description_doctor", {
              doctor: detail.doctor_name,
            })
          : "",
      ]
        .filter(Boolean)
        .join(" · "),
      kind: "workflow",
      tone: "neutral",
    },
  ];

  if (detail.interpreter_name || detail.interpreter_response) {
    events.push({
      id: `interpreter:${detail.id}`,
      // The booking or the answer happened when it was recorded, not at the
      // time of the visit (QA D-17); a booking made with the appointment has
      // the appointment's own creation time.
      occurredAt: detail.interpreter_state_at || detail.created_at,
      title: !detail.interpreter_name
        ? labels.appointments_timeline_interpreter_pending
        : detail.interpreter_response === "accepted"
          ? labels.appointments_timeline_interpreter_accepted
          : detail.interpreter_response === "declined"
            ? labels.appointments_timeline_interpreter_declined
            : detail.interpreter_response === "discussion_requested"
              ? labels.appointments_timeline_interpreter_discussion
              : labels.appointments_timeline_interpreter_assigned,
      detail: [
        detail.interpreter_name,
        detail.interpreter_response ? responseLabel(detail.interpreter_response) : "",
        // What the interpreter asked or why they declined (owner 2026-11-28:
        // the manager saw the answer in the timeline, not its comment).
        detail.interpreter_response_comment ? `«${detail.interpreter_response_comment}»` : "",
      ]
        .filter(Boolean)
        .join(" · "),
      kind: "interpreter",
      tone:
        detail.interpreter_response === "accepted"
          ? "success"
          : detail.interpreter_response === "declined"
            ? "danger"
            : detail.interpreter_response === "discussion_requested"
              ? "warning"
              : "info",
    });
  }

  for (const item of checklist) {
    events.push({
      id: `checklist:${item.id}`,
      occurredAt: item.completed_at ?? detail.created_at,
      title: item.is_completed
        ? labels.appointments_timeline_checklist_completed
        : labels.appointments_timeline_checklist_pending,
      detail: localizeKnownTimelineText(item.item_text, labels, timelinePrefixLabels),
      kind: kindFromTitle(item.item_text),
      tone: item.is_completed ? "success" : "warning",
    });
  }

  for (const item of reminders) {
    events.push({
      id: `reminder:${item.id}`,
      occurredAt: item.completed_at ?? item.remind_at,
      title: localizeKnownTimelineText(item.title, labels, timelinePrefixLabels),
      detail: [item.user_name, localizeKnownTimelineText(item.description, labels, timelinePrefixLabels)]
        .filter(Boolean)
        .join(" · "),
      kind: kindFromTitle(item.title),
      tone: item.is_completed ? "success" : "info",
    });
  }

  for (const task of tasks) {
    events.push({
      id: `task:${task.id}`,
      occurredAt: task.completed_at ?? task.due_date ?? task.created_at,
      title: localizeKnownTimelineText(task.title, labels, timelinePrefixLabels),
      detail: [
        task.assigned_to_name,
        task.assigned_to_role,
        localizeKnownTimelineText(task.description, labels, timelinePrefixLabels),
      ]
        .filter(Boolean)
        .join(" · "),
      kind: kindFromTitle(task.title),
      tone: toneFromTaskStatus(task.status),
    });
  }

  for (const service of services) {
    events.push({
      id: `service:${service.id}`,
      occurredAt:
        service.completed_at ?? service.starts_at ?? service.created_at,
      title: localizeKnownTimelineText(service.title, labels, timelinePrefixLabels),
      detail: [service.assigned_concierge_name, service.status]
        .filter(Boolean)
        .join(" · "),
      kind: "concierge",
      tone: service.status === "completed" ? "success" : "info",
    });
  }

  for (const item of communications) {
    events.push({
      id: `communication:${item.id}:created`,
      occurredAt: item.created_at,
      title: localizeKnownTimelineText(item.subject, labels, timelinePrefixLabels),
      detail: [
        formatUiText("{direction} {via} {channel}", {
          direction: communicationDirectionLabel(item.direction),
          via: dictionary.appointments_common_via,
          channel: communicationChannelLabel(item.channel),
        }),
        communicationTargetLabel(item),
        item.contact_name ?? "",
        localizeKnownTimelineText(item.message, labels, timelinePrefixLabels),
      ]
        .filter(Boolean)
        .join(" · "),
      kind: "communication",
      tone: toneFromCommunicationStatus(item.status),
    });

    if (item.responded_at) {
      events.push({
        id: `communication:${item.id}:answered`,
        occurredAt: item.responded_at,
        title: labels.appointments_timeline_external_response_logged,
        detail: [
          communicationTargetLabel(item),
          item.created_by_name,
          localizeKnownTimelineText(item.message, labels, timelinePrefixLabels),
        ]
          .filter(Boolean)
          .join(" · "),
        kind: "communication",
        tone: "success",
      });
    }

    if (item.closed_at) {
      events.push({
        id: `communication:${item.id}:closed`,
        occurredAt: item.closed_at,
        title:
          item.status === "cancelled"
            ? labels.appointments_timeline_external_communication_cancelled
            : labels.appointments_timeline_external_communication_closed,
        detail: [communicationTargetLabel(item), item.created_by_name]
          .filter(Boolean)
          .join(" · "),
        kind: "communication",
        tone: item.status === "cancelled" ? "danger" : "success",
      });
    }
  }

  if (report) {
    events.push({
      id: `report:${report.id}:submitted`,
      occurredAt: report.created_at,
      title: labels.appointments_timeline_interpreter_report_submitted,
      detail: `${report.interpreter_name} · ${report.hours}h`,
      kind: "interpreter",
      tone: report.approval_status === "approved" ? "success" : "info",
    });

    if (report.approval_status !== "pending") {
      events.push({
        id: `report:${report.id}:reviewed`,
        occurredAt: report.approved_at ?? report.created_at,
        title:
          report.approval_status === "approved"
            ? labels.appointments_timeline_interpreter_report_approved
            : labels.appointments_timeline_interpreter_report_rejected,
        detail: [report.approved_by_name, localizeKnownTimelineText(report.notes, labels, timelinePrefixLabels)]
          .filter(Boolean)
          .join(" · "),
        kind: "interpreter",
        tone: report.approval_status === "approved" ? "success" : "danger",
      });
    }
  }

  // Entries mix "Z" and "+00:00" offsets (and a bare date as a fallback), so
  // they are ordered by instant, not by their text.
  const instantOf = (value: string) => {
    const time = dateOrInstant(value).getTime();
    return Number.isNaN(time) ? Number.NEGATIVE_INFINITY : time;
  };
  return events
    .filter((item) => Boolean(item.occurredAt))
    .toSorted((left, right) => instantOf(right.occurredAt) - instantOf(left.occurredAt));
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useAppointmentSelectors()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const APPOINTMENT_SELECTOR_LANGUAGE_HELPERS = {
  buildAppointmentTimelineEvents,
  buildInterpreterMobileAgendaSections,
};

export function useAppointmentSelectors() {
  return useLanguageBound(APPOINTMENT_SELECTOR_LANGUAGE_HELPERS);
}
