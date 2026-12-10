import type { SpecializationItem } from "@/pages/providers/model/types";

export type AppointmentWorkspaceTab =
  | "overview"
  | "timeline"
  | "coordination"
  | "clinical"
  | "workflow"
  | "services"
  | "notes";

export type AppointmentTimelineKind =
  | "workflow"
  | "interpreter"
  | "clinical"
  | "followup"
  | "concierge"
  | "communication";

export type AppointmentTimelineTone =
  | "neutral"
  | "info"
  | "success"
  | "warning"
  | "danger";

export type AppointmentTimelineEvent = {
  id: string;
  occurredAt: string;
  title: string;
  detail: string;
  kind: AppointmentTimelineKind;
  tone: AppointmentTimelineTone;
};

export type AppointmentWorkflowSummary = {
  visibleSurfaceCount: number;
  transitionSurfaceCount: number;
  logisticsSurfaceCount: number;
  backlogSurfaceCount: number;
  openIssueCount: number;
  checklistCompletedCount: number;
  followUpQueueCount: number;
  interpreterGate: "not_required" | "ready" | "pending";
};

export type InterpreterMobileAgendaItem = {
  id: string;
  date: string;
  /** The visit's last day when it ends on a later day than `date`. */
  end_date?: string | null;
  time_start: string | null;
  time_end?: string | null;
  status: string;
  interpreter_response?: string | null;
};

export type InterpreterMobileAgendaSection<
  T extends InterpreterMobileAgendaItem,
> = {
  date: string;
  label: string;
  itemCount: number;
  pendingResponseCount: number;
  items: T[];
};

export type AppointmentKind = "medical" | "non_medical" | "internal";

export type AppointmentCarePathKind =
  | "regular"
  | "preventive"
  | "control"
  | "followup";

export type AppointmentStatus =
  | "planned"
  | "confirmed"
  | "in_progress"
  | "completed"
  | "cancelled";

export type InterpreterResponse =
  | "pending"
  | "accepted"
  | "declined"
  | "discussion_requested";

export type AppointmentRecurrenceFrequency = "daily" | "weekly" | "monthly";

export type AppointmentRecurrenceEndMode = "count" | "until";

export type AppointmentRecurringActionScope =
  | "single"
  | "following"
  | "series";

export type AppointmentAdditionalDoctor = {
  provider_id: string;
  provider_name: string;
  doctor_id: string;
  doctor_name: string;
};

export type AppointmentListItem = {
  id: string;
  title: string;
  date: string;
  /**
   * The visit's last day ("YYYY-MM-DD") when it ends on a later day than
   * `date`; null or absent for a visit that ends on its first day.
   */
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  /** Takes its days as a whole (a hospital stay); no times (client list 2026-12-10). */
  all_day?: boolean;
  type: AppointmentKind;
  care_path_kind: AppointmentCarePathKind | null;
  status: AppointmentStatus;
  location: string | null;
  interpreter_response: InterpreterResponse | null;
  checklist_phase: string;
  patient_id: string;
  patient_name: string;
  patient_pid: string;
  provider_id: string | null;
  provider_name: string | null;
  doctor_id: string | null;
  primary_doctor_name?: string | null;
  doctor_name: string | null;
  additional_doctors?: AppointmentAdditionalDoctor[];
  owner_user_id: string | null;
  owner_name: string | null;
  owner_role: string | null;
  interpreter_id: string | null;
  interpreter_name: string | null;
  /**
   * The visit needs an interpreter: its own mark, else the planning of its
   * order. Absent from an older server.
   */
  interpreter_needed?: boolean;
  recurrence_series_id: string | null;
  recurrence_frequency: AppointmentRecurrenceFrequency | null;
  recurrence_interval: number | null;
  recurrence_end_mode?: AppointmentRecurrenceEndMode | null;
  recurrence_count: number | null;
  recurrence_until: string | null;
  recurrence_index: number;
  recurrence_series_size: number;
  is_blocked: boolean;
  /**
   * Whether the caller may change this appointment (edit, reschedule, status,
   * interpreter, checklist, reminders, communication), decided by the server
   * with the same rule it enforces. An interpreter team lead sees the team's
   * appointments but changes only those of assigned patients, own ones or
   * the ones it is booked on. Absent in older payloads: the role decides.
   */
  can_edit?: boolean;
  /**
   * Whether the caller may book or replace the interpreter: everybody who may
   * change the appointment, and the interpreter team lead for every
   * appointment of the team, where `can_edit` is false (owner decision
   * 2026-11-10). Absent in older payloads: `can_edit` decides.
   */
  can_assign_interpreter?: boolean;
  /**
   * Whether the patient card will open for the caller. The interpreter team
   * lead sees the team's visits without being assigned to their patients, so
   * no link to the card is offered there. Absent in older payloads: offered.
   */
  can_open_patient?: boolean;
};

export type AppointmentRequestStatus =
  | "requested"
  | "approved"
  | "rejected"
  | "converted"
  | "cancelled";

export type AppointmentRequestItem = {
  id: string;
  patient_id: string;
  patient_pid: string | null;
  patient_name: string | null;
  order_id: string | null;
  order_number: string | null;
  appointment_type: AppointmentKind;
  care_path_kind: AppointmentCarePathKind | null;
  preferred_date_from: string | null;
  preferred_date_to: string | null;
  preferred_time_of_day: string | null;
  requested_provider_id: string | null;
  requested_provider_name: string | null;
  requested_doctor_id: string | null;
  requested_doctor_name: string | null;
  specialty: string | null;
  location: string | null;
  reason: string | null;
  notes: string | null;
  status: AppointmentRequestStatus;
  review_note: string | null;
  reviewed_by: string | null;
  reviewed_by_name: string | null;
  reviewed_at: string | null;
  requested_at: string;
  converted_appointment_id: string | null;
  converted_appointment_title: string | null;
  converted_appointment_date: string | null;
};

type RecurringScopePreviewItem = {
  id: string;
  date: string;
  status: AppointmentStatus;
  recurrence_index: number;
  open_checklist_count: number;
};

export type RecurringLineageHistoryItem = {
  series_id: string;
  parent_series_id: string | null;
  split_from_appointment_id: string | null;
  split_from_index: number | null;
  first_date: string;
  last_date: string;
  total_occurrences: number;
  active_occurrences: number;
  completed_occurrences: number;
  cancelled_occurrences: number;
  relation: "ancestor" | "current" | "descendant" | string;
  depth: number;
};

export type AppointmentDetail = AppointmentListItem & {
  /** The interpreter's note to a "needs clarification" or declined answer. */
  interpreter_response_comment?: string | null;
  /**
   * When the interpreter was booked or answered last (from the audit trail);
   * absent for a booking made with the appointment itself.
   */
  interpreter_state_at?: string | null;
  category: string | null;
  preparation_notes: string | null;
  followup_notes: string | null;
  notes: string | null;
  /** The visit's own line in the patient's treatment plan (owner 2026-11-14). */
  patient_plan_text?: string | null;
  /** Printed under the visit's day in the treatment plan («Bitte nüchtern …»). */
  patient_preparation_note?: string | null;
  order_id: string | null;
  order_number: string | null;
  recurrence_parent_series_id: string | null;
  recurrence_split_from_appointment_id: string | null;
  recurrence_split_from_index: number | null;
  recurring_scope_preview: RecurringScopePreviewItem[];
  recurring_lineage_history: RecurringLineageHistoryItem[];
  created_at: string;
};

export type AppointmentAttentionReason = {
  key: string;
  fallback?: string | null;
  values?: Record<string, string | number | boolean | null | undefined> | null;
};

export type AppointmentAttentionItem = AppointmentListItem & {
  attention_score: number;
  reasons: string[];
  reason_details?: AppointmentAttentionReason[];
  next_due_at: string | null;
};

type ConflictItem = {
  id: string;
  title: string;
  date: string;
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  type: AppointmentKind;
  status: AppointmentStatus;
  patient_name: string;
  patient_pid: string;
  provider_name: string | null;
  doctor_name: string | null;
  interpreter_name: string | null;
  is_blocked: boolean;
};

export type ConflictSummary = {
  patient_conflict_count: number;
  interpreter_conflict_count: number;
  doctor_conflict_count?: number;
  has_conflicts: boolean;
  patient_conflicts: ConflictItem[];
  interpreter_conflicts: ConflictItem[];
  doctor_conflicts?: ConflictItem[];
};

export type PatientSummary = {
  id: string;
  patient_id: string;
  first_name?: string;
  last_name?: string;
};

export type ProviderSummary = {
  id: string;
  name: string;
  provider_type: string;
  address_city: string | null;
  fachbereich: string | null;
  taxonomy_node_id?: string | null;
  taxonomy_node_code?: string | null;
  taxonomy_node_name_de?: string | null;
  taxonomy_node_name_ru?: string | null;
  taxonomy_path?: Array<{
    id: string;
    code: string;
    name_de: string | null;
    name_ru: string | null;
  }>;
  taxonomy_node_ids?: string[];
  taxonomy_filter_ids?: string[];
};

export type DoctorOption = {
  id: string;
  name: string;
  title: string | null;
  fachbereich: string | null;
  specializations?: SpecializationItem[];
};

export type StaffOption = {
  id: string;
  name: string;
  role: string;
};

export type InterpreterOption = {
  id: string;
  name: string;
  role: string;
  /**
   * False for a blocked, terminated or (external) AVV-less interpreter: kept
   * for filters and existing bookings, not offered for new ones (server
   * `assignment_eligibility`, owner decision 2026-09-28).
   */
  assignable?: boolean;
};

/**
 * Interpreters a picker offers: the assignable ones plus the one already
 * selected, so an existing booking stays visible.
 */
export function assignableInterpreterOptions(
  interpreters: readonly InterpreterOption[],
  selectedId?: string | null,
): InterpreterOption[] {
  return interpreters.filter(
    (member) => member.assignable !== false || (!!selectedId && member.id === selectedId),
  );
}

export type ChecklistItem = {
  id: string;
  phase: string;
  item_text: string;
  is_completed: boolean;
  completed_at: string | null;
  /** Closed without completion (see model/closure.ts). */
  closed_reason?: string | null;
};

export type ReminderEntry = {
  id: string;
  user_id: string;
  user_name: string;
  remind_at: string;
  title: string;
  description: string | null;
  is_completed: boolean;
  completed_at: string | null;
  /** Closed without completion (see model/closure.ts). */
  closed_reason?: string | null;
  /** When the reminder was delivered as a notification. */
  sent_at?: string | null;
};

export type PatientAssignment = {
  user_id: string;
  user_name: string;
  user_role: string;
  user_active: boolean;
  assigned_by: string;
  assigned_by_name: string | null;
  assigned_at: string;
  revoked_at: string | null;
};

export type ReportSummary = {
  id: string;
  interpreter_id: string;
  interpreter_name: string;
  hours: string;
  report_text: string | null;
  approval_status: string;
  notes?: string | null;
  approved_by_name: string | null;
  approved_at: string | null;
  created_at: string;
  billing_leistung_id?: string | null;
  billing_sync_status?: string | null;
  billing_service_key?: string | null;
};

/**
 * One of the interpreter's own reports (`GET /appointments/my-reports`):
 * hours, the visit's date and time, the review decision with its note and
 * the report text. After the interpreter was taken off the visit the report
 * stays readable (`read_only`), the appointment itself does not.
 */
export type OwnInterpreterReport = {
  id: string;
  appointment_id: string;
  interpreter_id: string;
  hours: string;
  report_text: string | null;
  approval_status: string;
  notes: string | null;
  approved_at: string | null;
  created_at: string;
  appointment_date: string;
  appointment_end_date?: string | null;
  appointment_time_start: string | null;
  appointment_time_end: string | null;
  appointment_access: boolean;
  read_only: boolean;
};

export type TaskEntry = {
  id: string;
  title: string;
  description: string | null;
  assigned_to: string;
  assigned_to_name: string;
  assigned_to_role: string;
  assigned_by: string;
  assigned_by_name: string;
  /** Creator role: decides who may review (complete) the task. */
  assigned_by_role?: string;
  patient_id: string | null;
  order_id: string | null;
  appointment_id: string | null;
  due_date: string | null;
  priority: string;
  status: string;
  completed_at: string | null;
  /** Set while the task is archived; its status is frozen until restored. */
  archived_at?: string | null;
  created_at: string;
  updated_at: string;
};

export type ConciergeServiceEntry = {
  id: string;
  /** The title is a placeholder hiding a medical appointment or provider. */
  title_redacted?: boolean;
  linked_task_id?: string | null;
  allowed_statuses?: string[];
  allowed_billing_statuses?: string[];
  financial_locked?: boolean;
  booking_decision_required_at?: string | null;
  patient_id: string;
  patient_name: string;
  patient_pid: string;
  appointment_id: string | null;
  appointment_title: string | null;
  provider_id: string | null;
  provider_name: string | null;
  taxonomy_node_id: string | null;
  taxonomy_node_code: string | null;
  taxonomy_node_name_de: string | null;
  taxonomy_node_name_ru: string | null;
  assigned_concierge_id: string | null;
  assigned_concierge_name: string | null;
  service_kind: string;
  title: string;
  status: string;
  booking_reference: string | null;
  vendor_name: string | null;
  vendor_contact: string | null;
  starts_at: string | null;
  ends_at: string | null;
  cost_estimate: string | null;
  actual_cost: string | null;
  currency: string;
  billing_status: string;
  service_notes: string | null;
  billing_notes: string | null;
  completed_at: string | null;
  billed_at: string | null;
  created_at: string;
};

export type AppointmentCommunicationTarget =
  | "clinic"
  | "doctor"
  | "service_provider";

export type AppointmentCommunicationDirection = "outbound" | "inbound";

export type AppointmentCommunicationChannel =
  | "phone"
  | "email"
  | "portal"
  | "fax"
  | "whatsapp"
  | "other";

export type AppointmentCommunicationStatus =
  | "planned"
  | "sent"
  | "answered"
  | "closed"
  | "cancelled";

export type AppointmentCommunicationEntry = {
  id: string;
  appointment_id: string;
  patient_id: string;
  provider_id: string | null;
  provider_name: string | null;
  doctor_id: string | null;
  doctor_name: string | null;
  target_type: AppointmentCommunicationTarget;
  direction: AppointmentCommunicationDirection;
  channel: AppointmentCommunicationChannel;
  status: AppointmentCommunicationStatus;
  subject: string;
  message: string | null;
  contact_name: string | null;
  due_at: string | null;
  responded_at: string | null;
  closed_at: string | null;
  created_at: string;
  updated_at: string;
  created_by_name: string;
  created_by_role: string;
};

export type CalendarEventExtendedProps = {
  patientName: string;
  patientPid: string;
  providerName: string | null;
  doctorName: string | null;
  interpreterName: string | null;
  ownerName: string | null;
  location: string | null;
  appointmentType: AppointmentKind;
  appointmentStatus: AppointmentStatus;
  recurrenceFrequency: AppointmentRecurrenceFrequency | null;
  isBlocked: boolean;
};

export type CalendarQuickActionMenuState = {
  appointmentId: string;
  top: number;
  left: number;
};

export type LocalScheduleWarningScope = "owner" | "doctor" | "clinic";

export type LocalScheduleWarning = {
  scope: LocalScheduleWarningScope;
  label: string;
  items: AppointmentListItem[];
};

export type CalendarView =
  | "dayGridMonth"
  | "timeGridWeek"
  | "timeGridDay"
  | "listWeek";

export type OperationalScope =
  | "all"
  | "owned_by_me"
  | "needs_attention"
  | "pending_interpreter"
  | "my_interpreter_queue"
  | "concierge_flow"
  | "blocked_medical";

export type SchedulerQuickScope =
  | "all"
  | "today"
  | "week"
  | "mine"
  | "medical"
  | "non_medical"
  | "internal";

export type LinkedPreviewKind =
  | "patient"
  | "order"
  | "provider"
  | "documents";

export type LinkedPreviewRecord = Record<string, unknown>;

export type LinkedPreviewPayload =
  | LinkedPreviewRecord
  | LinkedPreviewRecord[];

export type LinkedDocumentItem = {
  id: string;
  patient_id: string | null;
  order_id: string | null;
  appointment_id: string | null;
  patient_pid: string | null;
  patient_name: string | null;
  order_number: string | null;
  appointment_title: string | null;
  auto_name: string;
  original_filename: string | null;
  art: string;
  category: string | null;
  status: string;
  visibility: string;
  mime_type: string | null;
  file_size: number | null;
  notes: string | null;
  uploaded_by_name: string | null;
  version_number: number;
  version_count: number;
  created_at: string;
  updated_at: string;
  share_count: number;
};

export type FiltersState = {
  search: string;
  appointmentType: string;
  carePathKind: string;
  status: string;
  patientId: string;
  orderId?: string;
  providerId: string;
  providerTaxonomyNodeId: string;
  doctorId: string;
  ownerUserId: string;
  interpreterId: string;
  dateFrom: string;
  dateTo: string;
};

export type AppointmentFormState = {
  patientId: string;
  providerId: string;
  providerTaxonomyNodeId: string;
  doctorId: string;
  additionalDoctors?: AppointmentAdditionalDoctor[];
  ownerUserId: string;
  interpreterId: string;
  /**
   * The visit's own mark «an interpreter is needed». Left out (or null) while
   * nobody ticked or unticked it: the planning of the visit's order decides
   * then, and nothing is sent to the server.
   */
  interpreterNeeded?: boolean | null;
  orderId: string;
  appointmentType: AppointmentKind;
  carePathKind: AppointmentCarePathKind;
  status: AppointmentStatus;
  checklistPhase: string;
  title: string;
  date: string;
  /**
   * The day the visit ends when that is a later day than `date`; empty for a
   * visit that ends on its first day.
   */
  endDate: string;
  timeStart: string;
  timeEnd: string;
  /** «Весь день»: no times, the visit takes its days as a whole. */
  allDay?: boolean;
  location: string;
  category: string;
  notes: string;
  /**
   * The visit's line and preparation note in the patient's treatment plan.
   * Only the edit form carries them; left out, nothing is sent.
   */
  patientPlanText?: string;
  patientPreparationNote?: string;
  skipMedicalProviderBinding: boolean;
  repeatEnabled: boolean;
  repeatFrequency: AppointmentRecurrenceFrequency;
  repeatInterval: string;
  repeatEndMode: AppointmentRecurrenceEndMode;
  repeatCount: string;
  repeatUntil: string;
};

export type FollowUpVisitFormState = AppointmentFormState & {
  linkOrder: boolean;
  followupMilestone: string;
  createReminder: boolean;
  reminderUserId: string;
  reminderAt: string;
};

export type ReminderFormState = {
  userId: string;
  remindAt: string;
  title: string;
  description: string;
};

export type DoctorFollowUpFormState = {
  title: string;
  assigneeId: string;
  dueAt: string;
  notes: string;
  createTask: boolean;
  taskPriority: string;
};

export type PackageEndFollowUpFormState = {
  title: string;
  assigneeId: string;
  packageEndDate: string;
  notes: string;
  createTask: boolean;
  taskPriority: string;
};

export type ExternalHandoffFormState = {
  target: AppointmentCommunicationTarget;
  direction: AppointmentCommunicationDirection;
  channel: AppointmentCommunicationChannel;
  status: AppointmentCommunicationStatus;
  title: string;
  contactName: string;
  assigneeId: string;
  dueAt: string;
  notes: string;
  createTask: boolean;
  taskPriority: string;
};

export type BillingHandoffKind =
  | "interpreter_hours"
  | "concierge_settlement"
  | "patient_invoice"
  | "provider_invoice"
  | "payment_confirmation"
  | "other";

/**
 * A handoff to billing. It is a task for the billing assignee: billing cannot
 * open appointments, so it is never reminded about one.
 */
export type BillingHandoffFormState = {
  kind: BillingHandoffKind;
  title: string;
  assigneeId: string;
  dueAt: string;
  notes: string;
  taskPriority: string;
};

export type FindingsFollowUpArtifact =
  | "arztbrief"
  | "written_findings"
  | "both";

export type FindingsFollowUpFormState = {
  artifact: FindingsFollowUpArtifact;
  assigneeId: string;
  dueAt: string;
  notes: string;
  translationRequired: boolean;
  sendToPatient: boolean;
  createTask: boolean;
  taskPriority: string;
};

export type IncomingDataSource =
  | "patient"
  | "doctor"
  | "clinic"
  | "interpreter"
  | "external_lab"
  | "other";

export type IncomingDataCategory =
  | "medical_update"
  | "diagnosis"
  | "medication"
  | "symptom"
  | "lab_result"
  | "imaging"
  | "recommendation"
  | "risk_flag"
  | "other";

export type IncomingDataFormState = {
  source: IncomingDataSource;
  category: IncomingDataCategory;
  assigneeId: string;
  dueAt: string;
  notes: string;
  requiresCaseUpdate: boolean;
  requiresPatientFollowUp: boolean;
  createTask: boolean;
  taskPriority: string;
};

export type ReportFormState = {
  hours: string;
  reportText: string;
};

export type ChecklistFormState = {
  phase: string;
  itemText: string;
};

export type TaskFormState = {
  title: string;
  description: string;
  assignedTo: string;
  dueDate: string;
  priority: string;
};

export type ConciergeServiceFormState = {
  providerId: string;
  taxonomyNodeId: string;
  assignedConciergeId: string;
  serviceKind: string;
  title: string;
  vendorName: string;
  vendorContact: string;
  startsAt: string;
  endsAt: string;
  costEstimate: string;
  currency: string;
  serviceNotes: string;
};

export type ConciergeServiceDraftState = {
  providerId: string;
  taxonomyNodeId: string;
  assignedConciergeId: string;
  title: string;
  status: string;
  billingStatus: string;
  bookingReference: string;
  vendorName: string;
  vendorContact: string;
  startsAt: string;
  endsAt: string;
  actualCost: string;
  currency: string;
  serviceNotes: string;
  billingNotes: string;
};

export type AppointmentPermissions = {
  canViewPage: boolean;
  canCreate: boolean;
  canEditSchedule: boolean;
  canDelete: boolean;
  canManageStatus: boolean;
  canAssignInterpreter: boolean;
  canManageChecklist: boolean;
  canViewChecklist: boolean;
  canViewReminders: boolean;
  canManageReminders: boolean;
  canRespondToAssignment: boolean;
  canSubmitReport: boolean;
  canViewReport: boolean;
  canApproveReport: boolean;
  canRejectReport: boolean;
  canSelfReviewOwnReport: boolean;
  canViewNotes: boolean;
  canViewTasks: boolean;
  canCreateTasks: boolean;
  canViewConciergeServices: boolean;
  canManageConciergeServices: boolean;
  canManageConciergeBilling: boolean;
  canViewCommunications: boolean;
  canManageCommunications: boolean;
};

export type LinkedPatientPermissions = {
  canCreateEdit: boolean;
  canViewAssignments: boolean;
  canManageAssignments: boolean;
};

export type OperationalScopeOption = {
  id: OperationalScope;
  label: string;
};

export type HandoffStakeholder = {
  id: string;
  name: string;
  role: string;
  badges: string[];
  /** The server accepts a reminder about this appointment for the person. */
  canReceiveReminder: boolean;
};
