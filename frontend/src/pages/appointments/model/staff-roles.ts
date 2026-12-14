import { hasCapability } from "@/lib/permissions";

const APPOINTMENT_TASK_ASSIGNABLE_ROLES = new Set([
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

export function isAppointmentTaskAssignableRole(role: string, actorRole?: string) {
  if (role === "ceo") return actorRole === "ceo";
  return APPOINTMENT_TASK_ASSIGNABLE_ROLES.has(role);
}

type StaffLike = {
  id: string;
  role: string;
};

export function isAppointmentOwnerRole(role: string) {
  return (
    hasCapability(role, "appointments.view") &&
    hasCapability(role, "appointments.edit")
  );
}

export function canSelectAppointmentOwner(
  currentUserRole: string | undefined,
  currentUserId: string | undefined,
  target: StaffLike,
) {
  if (!isAppointmentOwnerRole(target.role)) return false;
  switch (currentUserRole) {
    case "ceo":
    case "patient_manager":
      return true;
    case "teamlead_interpreter":
      return (
        target.id === currentUserId || target.role === "teamlead_interpreter"
      );
    case "concierge":
      return target.id === currentUserId && target.role === "concierge";
    default:
      return false;
  }
}

export function filterAppointmentOwnerOptions<T extends StaffLike>(
  staff: readonly T[],
  currentUserRole?: string,
  currentUserId?: string,
) {
  return staff.filter((member) =>
    canSelectAppointmentOwner(currentUserRole, currentUserId, member),
  );
}

export function isAppointmentReminderRecipient(role: string) {
  return hasCapability(role, "appointments.view");
}

export type ReminderAppointmentLike = {
  status: string;
  interpreter_id: string | null;
  interpreter_response?: string | null;
  owner_user_id: string | null;
};

export function activePatientAssigneeIds(
  assignments: readonly { user_id: string; revoked_at?: string | null }[],
): Set<string> {
  return new Set(
    assignments.filter((item) => !item.revoked_at).map((item) => item.user_id),
  );
}

export function canRemindAboutAppointment(
  member: StaffLike,
  appointment: ReminderAppointmentLike,
  patientAssigneeIds: ReadonlySet<string>,
) {
  if (!isAppointmentReminderRecipient(member.role)) return false;
  const ownerOrAssignee =
    member.id === appointment.owner_user_id || patientAssigneeIds.has(member.id);
  switch (member.role) {
    case "ceo":
      return true;
    case "interpreter":
      return (
        member.id === appointment.interpreter_id &&
        appointment.status !== "cancelled" &&
        appointment.interpreter_response !== "declined"
      );
    case "teamlead_interpreter":
      return member.id === appointment.interpreter_id || ownerOrAssignee;
    case "patient_manager":
    case "concierge":
      return ownerOrAssignee;
    default:
      return false;
  }
}
