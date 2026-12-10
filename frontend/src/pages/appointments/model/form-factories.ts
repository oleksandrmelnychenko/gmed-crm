import { isMultiDayAppointment } from "./appointment-span";
import { FOLLOW_UP_PRESETS, appointmentTypeOptionsForRole } from "./constants";
import { currentDateInput, shiftLocalDateTime } from "./date-time";
import { activePatientAssigneeIds, canRemindAboutAppointment } from "./staff-roles";
import {
  DEFAULT_APPOINTMENT_DURATION_MINUTES,
  addAppointmentDuration,
} from "./time-autofill";
import type {
  AppointmentAdditionalDoctor,
  AppointmentDetail,
  AppointmentFormState,
  AppointmentKind,
  AppointmentRecurringActionScope,
  AppointmentStatus,
  BillingHandoffFormState,
  BillingHandoffKind,
  ChecklistFormState,
  ConciergeServiceFormState,
  DoctorFollowUpFormState,
  ExternalHandoffFormState,
  FindingsFollowUpArtifact,
  FindingsFollowUpFormState,
  FollowUpVisitFormState,
  IncomingDataFormState,
  IncomingDataSource,
  PackageEndFollowUpFormState,
  PatientAssignment,
  ReminderFormState,
  ReportFormState,
  TaskFormState,
} from "./types";

export function blankAppointmentForm(): AppointmentFormState {
  const today = currentDateInput();
  return {
    patientId: "",
    providerId: "",
    providerTaxonomyNodeId: "",
    doctorId: "",
    additionalDoctors: [],
    ownerUserId: "",
    interpreterId: "",
    orderId: "",
    appointmentType: "medical",
    carePathKind: "regular",
    status: "planned",
    checklistPhase: "preparation",
    title: "",
    date: today,
    endDate: "",
    timeStart: "",
    timeEnd: "",
    allDay: false,
    location: "",
    category: "",
    notes: "",
    skipMedicalProviderBinding: false,
    repeatEnabled: false,
    repeatFrequency: "weekly",
    repeatInterval: "1",
    repeatEndMode: "count",
    repeatCount: "4",
    repeatUntil: "",
  };
}

export function defaultAppointmentOwnerUserId(
  currentUserId?: string,
  currentUserRole?: string,
) {
  if (!currentUserId || currentUserRole === "interpreter") {
    return "";
  }

  return currentUserId;
}

export function blankAppointmentFormForCurrentUser(
  currentUserId?: string,
  currentUserRole?: string,
): AppointmentFormState {
  const blank = blankAppointmentForm();
  return {
    ...blank,
    appointmentType: appointmentTypeOptionsForRole(currentUserRole)[0] ?? blank.appointmentType,
    ownerUserId: defaultAppointmentOwnerUserId(currentUserId, currentUserRole),
  };
}

/**
 * Where a new appointment is started from: the calendar opened for a patient
 * (`?patient=`) or from an order workspace (`?order=&patient=`), optionally
 * preselecting type (`?type=non_medical`) and slot (`?date=&time=`).
 */
export type AppointmentCreateContext = {
  patientId?: string | null;
  orderId?: string | null;
  appointmentType?: AppointmentKind | null;
  date?: string | null;
  timeStart?: string | null;
};

function parseAppointmentKindParam(raw: string | null): AppointmentKind | undefined {
  const value = raw?.trim();
  if (value === "medical" || value === "non_medical" || value === "internal") {
    return value;
  }
  return undefined;
}

function parseIsoDateParam(raw: string | null): string | undefined {
  const value = raw?.trim() ?? "";
  return /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : undefined;
}

function parseTimeParam(raw: string | null): string | undefined {
  const value = raw?.trim() ?? "";
  return /^\d{2}:\d{2}$/.test(value) ? value : undefined;
}

export function appointmentCreateContextFromSearch(
  searchParams: URLSearchParams,
): {
  patientId: string;
  orderId: string;
  appointmentType?: AppointmentKind;
  date?: string;
  timeStart?: string;
} {
  return {
    patientId: searchParams.get("patient")?.trim() ?? "",
    orderId: searchParams.get("order")?.trim() ?? "",
    appointmentType: parseAppointmentKindParam(searchParams.get("type")),
    date: parseIsoDateParam(searchParams.get("date")),
    timeStart: parseTimeParam(searchParams.get("time")),
  };
}

/**
 * The order workspace a calendar opened from an order returns to
 * (`?return_to=`). Only a path inside the console counts.
 */
export function appointmentReturnPath(searchParams: URLSearchParams): string {
  const path = searchParams.get("return_to")?.trim() ?? "";
  return path.startsWith("/") && !/^\/[/\\]/.test(path) ? path : "";
}

/**
 * The form for the next appointment of an order after one was saved: the
 * doctor, place and day stay, what belongs to the saved visit is cleared. The
 * interpreter is cleared too: booking one notifies them, and interpreters are
 * sorted onto the plan once it is agreed.
 */
export function nextAppointmentForm(
  form: AppointmentFormState,
): AppointmentFormState {
  const blank = blankAppointmentForm();
  return {
    ...form,
    additionalDoctors: [],
    interpreterId: blank.interpreterId,
    title: blank.title,
    endDate: blank.endDate,
    timeStart: blank.timeStart,
    timeEnd: blank.timeEnd,
    allDay: blank.allDay,
    category: blank.category,
    notes: blank.notes,
    repeatEnabled: blank.repeatEnabled,
    repeatFrequency: blank.repeatFrequency,
    repeatInterval: blank.repeatInterval,
    repeatEndMode: blank.repeatEndMode,
    repeatCount: blank.repeatCount,
    repeatUntil: blank.repeatUntil,
  };
}

/**
 * Preselects the patient and order of the calling context. An order is only
 * taken over together with its patient: the order select lists the orders of
 * the chosen patient, and an appointment always belongs to a patient.
 */
export function applyAppointmentCreateContext(
  form: AppointmentFormState,
  context: AppointmentCreateContext,
): AppointmentFormState {
  const patientId = context.patientId?.trim() ?? "";
  const orderId = context.orderId?.trim() ?? "";
  const appointmentType = context.appointmentType ?? undefined;
  const date = context.date?.trim() ?? "";
  const timeStart = context.timeStart?.trim() ?? "";
  const timeEnd = timeStart
    ? (addAppointmentDuration(timeStart, DEFAULT_APPOINTMENT_DURATION_MINUTES)?.timeEnd ?? "")
    : "";

  let next = form;
  if (patientId) {
    next = {
      ...next,
      patientId,
      orderId: orderId || (next.patientId === patientId ? next.orderId : ""),
    };
  }
  if (appointmentType && appointmentType !== next.appointmentType) {
    next = {
      ...next,
      appointmentType,
      carePathKind: "regular",
      providerTaxonomyNodeId: "",
      providerId: "",
      doctorId: "",
      additionalDoctors: [],
      skipMedicalProviderBinding: false,
      interpreterNeeded: appointmentType === "medical" ? next.interpreterNeeded : false,
    };
  }
  if (date) {
    next = { ...next, date };
  }
  if (timeStart) {
    next = { ...next, timeStart, timeEnd: timeEnd || next.timeEnd };
  }
  return next;
}

const APPOINTMENT_FORM_DIRTY_FIELDS: Array<keyof AppointmentFormState> = [
  "patientId",
  "providerId",
  "doctorId",
  "ownerUserId",
  "interpreterId",
  "interpreterNeeded",
  "orderId",
  "appointmentType",
  "carePathKind",
  "status",
  "checklistPhase",
  "title",
  "date",
  "endDate",
  "timeStart",
  "timeEnd",
  "allDay",
  "location",
  "category",
  "notes",
  "patientPlanText",
  "patientPreparationNote",
  "skipMedicalProviderBinding",
  "repeatEnabled",
  "repeatFrequency",
  "repeatInterval",
  "repeatEndMode",
  "repeatCount",
  "repeatUntil",
];

function sameAdditionalDoctors(
  left: readonly AppointmentAdditionalDoctor[] | undefined,
  right: readonly AppointmentAdditionalDoctor[] | undefined,
): boolean {
  const a = left ?? [];
  const b = right ?? [];
  if (a.length !== b.length) return false;
  return a.every(
    (item, index) =>
      item.provider_id === b[index]?.provider_id &&
      item.doctor_id === b[index]?.doctor_id,
  );
}

export function hasAppointmentFormChanges(
  current: AppointmentFormState,
  initial: AppointmentFormState,
): boolean {
  return (
    APPOINTMENT_FORM_DIRTY_FIELDS.some(
      (field) => !Object.is(current[field], initial[field]),
    ) || !sameAdditionalDoctors(current.additionalDoctors, initial.additionalDoctors)
  );
}

export function buildEditAppointmentForm(
  detail: AppointmentDetail,
): AppointmentFormState {
  const repeatEndMode = detail.recurrence_end_mode ?? "count";
  return {
    patientId: detail.patient_id,
    providerId: detail.provider_id ?? "",
    providerTaxonomyNodeId: "",
    doctorId: detail.doctor_id ?? "",
    additionalDoctors: (detail.additional_doctors ?? []).map((item) => ({ ...item })),
    ownerUserId: detail.owner_user_id ?? "",
    interpreterId: detail.interpreter_id ?? "",
    orderId: detail.order_id ?? "",
    appointmentType: detail.type,
    carePathKind: detail.care_path_kind ?? "regular",
    status: detail.status,
    checklistPhase: detail.checklist_phase || "preparation",
    title: detail.title,
    date: detail.date,
    endDate: detail.end_date && detail.end_date > detail.date ? detail.end_date : "",
    timeStart: detail.time_start ?? "",
    timeEnd: detail.time_end ?? "",
    allDay: Boolean(detail.all_day),
    location: detail.location ?? "",
    category: detail.category ?? "",
    notes: detail.notes ?? "",
    patientPlanText: detail.patient_plan_text ?? "",
    patientPreparationNote: detail.patient_preparation_note ?? "",
    skipMedicalProviderBinding: detail.type === "medical" && !detail.provider_id,
    repeatEnabled: Boolean(detail.recurrence_frequency),
    repeatFrequency: detail.recurrence_frequency ?? "weekly",
    repeatInterval: String(detail.recurrence_interval ?? 1),
    repeatEndMode,
    repeatCount: detail.recurrence_series_size || detail.recurrence_count
      ? String(detail.recurrence_series_size || detail.recurrence_count)
      : "",
    repeatUntil:
      repeatEndMode === "until" ? detail.recurrence_until ?? "" : "",
  };
}

export function restoreEditAppointmentRecurrenceFields(
  form: AppointmentFormState,
  detail: AppointmentDetail,
): AppointmentFormState {
  const saved = buildEditAppointmentForm(detail);
  return {
    ...form,
    repeatEnabled: saved.repeatEnabled,
    repeatFrequency: saved.repeatFrequency,
    repeatInterval: saved.repeatInterval,
    repeatEndMode: saved.repeatEndMode,
    repeatCount: saved.repeatCount,
    repeatUntil: saved.repeatUntil,
  };
}

/**
 * The slot a follow-up visit is derived from. A follow-up is a visit of one
 * day: after a visit that ran over several days it takes the start time and
 * the usual length, not the end of the last day.
 */
export function followUpSourceSlot(
  detail: Pick<AppointmentDetail, "date" | "end_date" | "time_start" | "time_end">,
): { date: string; timeStart: string | null; timeEnd: string | null } {
  if (!isMultiDayAppointment(detail)) {
    return { date: detail.date, timeStart: detail.time_start, timeEnd: detail.time_end };
  }
  return {
    date: detail.date,
    timeStart: detail.time_start,
    timeEnd: detail.time_start
      ? (addAppointmentDuration(detail.time_start, DEFAULT_APPOINTMENT_DURATION_MINUTES)
          ?.timeEnd ?? null)
      : null,
  };
}

export function buildFollowUpVisitForm(
  detail: AppointmentDetail,
  defaultReminderUserId = "",
  followUpLabel = "Follow-up",
  defaultOwnerUserId = detail.owner_user_id ?? "",
): FollowUpVisitFormState {
  const source = followUpSourceSlot(detail);
  const start = source.timeStart
    ? shiftLocalDateTime(`${source.date}T${source.timeStart.slice(0, 5)}`, {
        months: 1,
      })
    : "";
  const end = source.timeEnd
    ? shiftLocalDateTime(`${source.date}T${source.timeEnd.slice(0, 5)}`, {
        months: 1,
      })
    : "";
  const reminderAt = start ? shiftLocalDateTime(start, { days: -3 }) : "";

  return {
    patientId: detail.patient_id,
    providerId: detail.provider_id ?? "",
    providerTaxonomyNodeId: "",
    doctorId: detail.doctor_id ?? "",
    ownerUserId: defaultOwnerUserId,
    interpreterId: detail.interpreter_id ?? "",
    orderId: detail.order_id ?? "",
    appointmentType: detail.type,
    carePathKind: "followup",
    status: "planned",
    checklistPhase: "preparation",
    title: detail.category
      ? `${detail.category} ${followUpLabel}`
      : `${followUpLabel}: ${detail.title}`,
    date: start ? start.slice(0, 10) : currentDateInput(),
    endDate: "",
    timeStart: start ? start.slice(11, 16) : "",
    timeEnd: end ? end.slice(11, 16) : "",
    location: detail.location ?? "",
    category: detail.category
      ? `${detail.category} ${followUpLabel}`
      : followUpLabel,
    notes: detail.followup_notes ?? detail.notes ?? "",
    skipMedicalProviderBinding: detail.type === "medical" && !detail.provider_id,
    repeatEnabled: false,
    repeatFrequency: "weekly",
    repeatInterval: "1",
    repeatEndMode: "count",
    repeatCount: "4",
    repeatUntil: "",
    linkOrder: Boolean(detail.order_id),
    followupMilestone: "",
    createReminder: true,
    reminderUserId: defaultReminderUserId,
    reminderAt,
  };
}

export function blankReminderForm(): ReminderFormState {
  return { userId: "", remindAt: "", title: "", description: "" };
}

export function blankDoctorFollowUpForm(
  defaultAssignee = "",
  defaultDueAt = "",
): DoctorFollowUpFormState {
  return {
    title: "",
    assigneeId: defaultAssignee,
    dueAt: defaultDueAt,
    notes: "",
    createTask: true,
    taskPriority: "normal",
  };
}

export function blankPackageEndFollowUpForm(
  defaultAssignee = "",
  defaultTitle = "",
): PackageEndFollowUpFormState {
  return {
    title: defaultTitle,
    assigneeId: defaultAssignee,
    packageEndDate: "",
    notes: "",
    createTask: true,
    taskPriority: "normal",
  };
}

export function blankExternalHandoffForm(
  defaultAssignee = "",
  defaultDueAt = "",
  defaultTarget: ExternalHandoffFormState["target"] = "clinic",
): ExternalHandoffFormState {
  return {
    target: defaultTarget,
    direction: "outbound",
    channel: "email",
    status: "sent",
    title: "",
    contactName: "",
    assigneeId: defaultAssignee,
    dueAt: defaultDueAt,
    notes: "",
    createTask: true,
    taskPriority: "normal",
  };
}

/**
 * The default recipient of follow-up reminders: the patient's manager, else
 * the appointment owner, else another assignee, each only if the server
 * accepts a reminder about this appointment for them.
 */
export function resolveFollowUpDefaultAssignee(
  detail: AppointmentDetail,
  assignments: PatientAssignment[],
): string {
  const active = assignments.filter((item) => !item.revoked_at && item.user_active);
  const assigneeIds = activePatientAssigneeIds(active);
  const remindable = (id: string, role: string) =>
    canRemindAboutAppointment({ id, role }, detail, assigneeIds);
  const eligible = active.filter((item) => remindable(item.user_id, item.user_role));
  const owner =
    detail.owner_user_id && remindable(detail.owner_user_id, detail.owner_role ?? "")
      ? detail.owner_user_id
      : undefined;
  return (
    eligible.find((item) => item.user_role === "patient_manager")?.user_id ??
    owner ??
    eligible[0]?.user_id ??
    ""
  );
}

export function blankBillingHandoffForm(
  defaultAssignee = "",
  defaultDueAt = "",
  defaultKind: BillingHandoffKind = "patient_invoice",
): BillingHandoffFormState {
  return {
    kind: defaultKind,
    title: "",
    assigneeId: defaultAssignee,
    dueAt: defaultDueAt,
    notes: "",
    taskPriority: "normal",
  };
}

export function blankFindingsFollowUpForm(
  defaultAssignee = "",
  defaultDueAt = "",
  defaultArtifact: FindingsFollowUpArtifact = "arztbrief",
): FindingsFollowUpFormState {
  return {
    artifact: defaultArtifact,
    assigneeId: defaultAssignee,
    dueAt: defaultDueAt,
    notes: "",
    translationRequired: false,
    sendToPatient: true,
    createTask: true,
    taskPriority: "normal",
  };
}

export function blankIncomingDataForm(
  defaultAssignee = "",
  defaultDueAt = "",
  defaultSource: IncomingDataSource = "doctor",
): IncomingDataFormState {
  return {
    source: defaultSource,
    category: "medical_update",
    assigneeId: defaultAssignee,
    dueAt: defaultDueAt,
    notes: "",
    requiresCaseUpdate: true,
    requiresPatientFollowUp: false,
    createTask: true,
    taskPriority: "normal",
  };
}

export function blankReportForm(): ReportFormState {
  return { hours: "", reportText: "" };
}

export function blankChecklistForm(): ChecklistFormState {
  return { phase: "preparation", itemText: "" };
}

export function defaultCompletionPlan(): Record<string, boolean> {
  return Object.fromEntries(
    FOLLOW_UP_PRESETS.map((preset) => [preset.id, true]),
  ) as Record<string, boolean>;
}

export function statusActionKey(
  appointmentId: string,
  status: AppointmentStatus,
  recurrenceScope: AppointmentRecurringActionScope = "single",
): string {
  return recurrenceScope === "single"
    ? `status:${appointmentId}:${status}`
    : `status:${appointmentId}:${status}:${recurrenceScope}`;
}

export function blankTaskForm(
  defaultAssignee = "",
  defaultDueDate = "",
): TaskFormState {
  return {
    title: "",
    description: "",
    assignedTo: defaultAssignee,
    dueDate: defaultDueDate,
    priority: "normal",
  };
}

export function blankConciergeServiceForm(
  defaults?: Partial<ConciergeServiceFormState>,
): ConciergeServiceFormState {
  return {
    providerId: defaults?.providerId ?? "",
    taxonomyNodeId: defaults?.taxonomyNodeId ?? "",
    assignedConciergeId: defaults?.assignedConciergeId ?? "",
    serviceKind: defaults?.serviceKind ?? "other",
    title: defaults?.title ?? "",
    vendorName: defaults?.vendorName ?? "",
    vendorContact: defaults?.vendorContact ?? "",
    startsAt: defaults?.startsAt ?? "",
    endsAt: defaults?.endsAt ?? "",
    costEstimate: defaults?.costEstimate ?? "",
    currency: defaults?.currency ?? "EUR",
    serviceNotes: defaults?.serviceNotes ?? "",
  };
}
