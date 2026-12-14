import type { SetStateAction } from "react";

import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import type { UserDeactivationResult } from "@/pages/admin/data/admin-api";

export interface AdminUser {
  id: string;
  email: string;
  name: string;
  role: string;
  is_active: boolean;
  failed_login_attempts: number;
  locked_until: string | null;
  login_paused_until?: string | null;
  password_changed_at: string | null;
  password_reset_required: boolean;
  totp_enrolled: boolean;
  active_sessions: number;
  last_login_at: string | null;
  created_at: string;
  one_time_password?: string;
}

export type ResetPasswordResult = {
  password_reset_required: boolean;
  sessions_revoked: boolean;
  one_time_password?: string;
};

export type PasswordMode = "one_time" | "manual";

export type CreatedUserSummary = {
  name: string;
  email: string;
  oneTimePassword: string;
};

export type DeactivationReport = {
  name: string;
  result: UserDeactivationResult;
};

export const ROLE_COLORS: Record<string, string> = {
  ceo: "bg-purple-100 text-purple-700",
  ceo_assistant: "bg-purple-100 text-purple-700",
  patient_manager: "bg-blue-100 text-blue-700",
  teamlead_interpreter: "bg-cyan-100 text-cyan-700",
  interpreter: "bg-cyan-100 text-cyan-700",
  concierge: "bg-teal-100 text-teal-700",
  billing: "bg-amber-100 text-amber-700",
  sales: "bg-amber-100 text-amber-700",
  it_admin: "bg-slate-100 text-slate-700",
  patient: "bg-emerald-100 text-emerald-700",
};

export const ADMIN_USER_REALTIME_EVENTS = [
  "user.created",
  "user.updated",
  "user.deactivated",
  "user.activated",
  "user.password_reset",
  "user.unlocked",
  "user.force_password_reset",
  "user.mfa_toggled",
  "session.revoked",
] as const;

export function initials(name: string): string {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? "")
    .join("");
}

export function formatUserDate(value: string): string {
  return formatAppDate(value) || value.split("T")[0];
}

export function formatUserDateTime(value: string): string {
  return formatAppDateTime(value) || value.replace("T", " ").slice(0, 16);
}

export type AdminUsersState = {
  users: AdminUser[];
  loading: boolean;
  error: string | null;
  search: string;
  showCreate: boolean;
  creating: boolean;
  createError: string | null;
  newName: string;
  newEmail: string;
  newPasswordMode: PasswordMode;
  newPassword: string;
  newPasswordConfirm: string;
  newPasswordVisible: boolean;
  newRole: string;
  createdUser: CreatedUserSummary | null;
  editUser: AdminUser | null;
  editError: string | null;
  editNotice: string | null;
  euName: string;
  euEmail: string;
  euRole: string;
  euPassword: string;
  euPasswordConfirm: string;
  euPasswordVisible: boolean;
  passwordResetSuccess: boolean;
  generatedResetPassword: string | null;
  confirmPasswordReset: boolean;
  confirmGenerateReset: boolean;
  confirmTotpReset: boolean;
  confirmRevokeSessions: AdminUser | null;
  unlockingUserId: string | null;
  revokingUserId: string | null;
  euSaving: boolean;
};

export type AdminUsersPatch =
  | Partial<AdminUsersState>
  | ((current: AdminUsersState) => Partial<AdminUsersState>);

export function adminUsersReducer(state: AdminUsersState, patch: AdminUsersPatch): AdminUsersState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function createAdminUsersFieldPatch<K extends keyof AdminUsersState>(
  field: K,
  value: SetStateAction<AdminUsersState[K]>,
): AdminUsersPatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: AdminUsersState[K]) => AdminUsersState[K])(current[field])
        : value;
    return { [field]: nextValue } as Partial<AdminUsersState>;
  };
}

export const INITIAL_CREATE_FIELDS = {
  showCreate: false,
  creating: false,
  createError: null,
  newName: "",
  newEmail: "",
  newPasswordMode: "one_time" as PasswordMode,
  newPassword: "",
  newPasswordConfirm: "",
  newPasswordVisible: false,
  newRole: "",
  createdUser: null,
} satisfies Partial<AdminUsersState>;

export const INITIAL_EDIT_FIELDS = {
  editUser: null,
  editError: null,
  editNotice: null,
  euName: "",
  euEmail: "",
  euRole: "",
  euPassword: "",
  euPasswordConfirm: "",
  euPasswordVisible: false,
  passwordResetSuccess: false,
  generatedResetPassword: null,
  confirmPasswordReset: false,
  confirmGenerateReset: false,
  confirmTotpReset: false,
} satisfies Partial<AdminUsersState>;

export function createInitialAdminUsersState(): AdminUsersState {
  return {
    users: [],
    loading: true,
    error: null,
    search: "",
    ...INITIAL_CREATE_FIELDS,
    ...INITIAL_EDIT_FIELDS,
    confirmRevokeSessions: null,
    unlockingUserId: null,
    revokingUserId: null,
    euSaving: false,
  };
}

export function filterAdminUsers(
  users: AdminUser[],
  search: string,
  roleLabel: (role: string) => string,
): AdminUser[] {
  if (!search.trim()) return users;
  const q = search.toLowerCase();
  return users.filter(
    (u) =>
      u.name.toLowerCase().includes(q) ||
      u.email.toLowerCase().includes(q) ||
      roleLabel(u.role).toLowerCase().includes(q),
  );
}
