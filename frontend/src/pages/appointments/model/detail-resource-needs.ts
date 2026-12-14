import type {
  AppointmentPermissions,
  AppointmentWorkspaceTab,
} from "./types";

export type AppointmentDetailResourceGroup =
  | "checklist"
  | "reminders"
  | "report"
  | "tasks"
  | "services"
  | "communications";

export const APPOINTMENT_DETAIL_RESOURCE_GROUPS: AppointmentDetailResourceGroup[] =
  [
    "checklist",
    "reminders",
    "report",
    "tasks",
    "services",
    "communications",
  ];

type AppointmentDetailResourcePermissions = Pick<
  AppointmentPermissions,
  | "canViewChecklist"
  | "canViewCommunications"
  | "canViewConciergeServices"
  | "canViewReminders"
  | "canViewReport"
  | "canViewTasks"
>;

const DESKTOP_TAB_RESOURCE_GROUPS: Record<
  AppointmentWorkspaceTab,
  AppointmentDetailResourceGroup[]
> = {
  overview: ["checklist"],
  timeline: ["checklist"],
  coordination: ["checklist", "reminders", "tasks", "communications"],
  clinical: ["checklist", "reminders", "tasks", "report"],
  workflow: ["checklist", "reminders", "tasks", "report"],
  services: ["checklist", "reminders", "report", "tasks", "services"],
  notes: ["checklist"],
};

const DETAIL_RESOURCE_GROUP_PERMISSIONS: Record<
  AppointmentDetailResourceGroup,
  (permissions: AppointmentDetailResourcePermissions) => boolean
> = {
  checklist: (permissions) => permissions.canViewChecklist,
  reminders: (permissions) => permissions.canViewReminders,
  report: (permissions) => permissions.canViewReport,
  tasks: (permissions) => permissions.canViewTasks,
  services: (permissions) => permissions.canViewConciergeServices,
  communications: (permissions) => permissions.canViewCommunications,
};

const BLOCKED_SLOT_HIDDEN_GROUPS = new Set<AppointmentDetailResourceGroup>([
  "checklist",
  "communications",
]);

export function getRequiredAppointmentDetailResourceGroups(
  detailTab: AppointmentWorkspaceTab,
  isMobile: boolean,
  permissions: AppointmentDetailResourcePermissions,
  isBlockedSlot = false,
) {
  const groups = isMobile
    ? APPOINTMENT_DETAIL_RESOURCE_GROUPS
    : DESKTOP_TAB_RESOURCE_GROUPS[detailTab];

  return groups.filter(
    (group) =>
      DETAIL_RESOURCE_GROUP_PERMISSIONS[group](permissions) &&
      !(isBlockedSlot && BLOCKED_SLOT_HIDDEN_GROUPS.has(group)),
  );
}
