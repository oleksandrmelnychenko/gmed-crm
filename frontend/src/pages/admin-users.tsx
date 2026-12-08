import { SectionHeading } from "@/components/ui/section-heading";
import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  UserRoundPen,
  Check,
  ContactRound,
  Copy,
  Eye,
  EyeOff,
  Fingerprint,
  KeyRound,
  LogOut,
  Mail,
  Monitor,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Unlock,
  UserRoundCheck,
  UserRoundPlus,
  UserRoundX,
  UsersRound,
} from "lucide-react";

import { AdminGuideButton, GuideSection } from "@/components/admin-guide";
import {
  SheetActionsFooter,
  SheetFormFooter,
  AdminTableCard,
} from "@/components/admin-page-patterns";
import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { DEFAULT_DATA_TABLE_PAGE_SIZE } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import {
  Banner,
  PageHeader,
  TabLoader,
} from "@/components/ui-shell";
import { useSheetDirtyGuard } from "@/hooks/use-sheet-dirty-guard";
import { clearApiCache } from "@/lib/api";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { EmailDomainWarning, knownNoMailEmailError } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useAuth } from "@/lib/auth";
import { formatUnknownValue, uiText, useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import {
  createAdminUser,
  fetchAdminUsers,
  resetAdminUserPassword,
  resetUserTotp,
  revokeAdminUserSessions,
  setAdminUserActive,
  unlockAdminUser,
  updateAdminUser,
  type UserDeactivationResult,
} from "@/pages/admin/data/admin-api";
import {
  ADMIN_USER_ROLE_KEYS,
  canSaveAdminUserEdit,
  describeAdminUserError,
  getAdminUserActions,
  getAssignableAdminUserRoles,
  getOptionalAdminPasswordError,
  getRequiredAdminPasswordError,
  generateAdminPassword,
  isAdminUserLocked,
  isAdminUserLoginPaused,
  isPasswordConfirmationMismatch,
} from "@/pages/admin-users.helpers";
import { knownTwoFactorError } from "@/pages/two-factor-errors";

interface User {
  id: string;
  email: string;
  name: string;
  role: string;
  is_active: boolean;
  failed_login_attempts: number;
  locked_until: string | null;
  /** End of a running sign-in pause at one address; the account is not locked. */
  login_paused_until?: string | null;
  password_changed_at: string | null;
  password_reset_required: boolean;
  totp_enrolled: boolean;
  active_sessions: number;
  last_login_at: string | null;
  created_at: string;
  /** Present only in the response that generated it. */
  one_time_password?: string;
}

type ResetPasswordResult = {
  password_reset_required: boolean;
  sessions_revoked: boolean;
  one_time_password?: string;
};

const ROLE_COLORS: Record<string, string> = {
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

const ADMIN_USER_REALTIME_EVENTS = [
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

type PasswordMode = "one_time" | "manual";

function initials(name: string) {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? "")
    .join("");
}

function formatDate(value: string) {
  return formatAppDate(value) || value.split("T")[0];
}

function formatDateTime(value: string) {
  return formatAppDateTime(value) || value.replace("T", " ").slice(0, 16);
}

/**
 * The one-time password, shown exactly once with a copy button. The value
 * lives only in component state and disappears when the sheet closes.
 */
function OneTimePasswordReveal({
  password,
  title,
  hint,
  copyLabel,
  copiedLabel,
}: {
  password: string;
  title: string;
  hint: string;
  copyLabel: string;
  copiedLabel: string;
}) {
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(timer);
  }, [copied]);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(password);
      setCopied(true);
    } catch {
      // Clipboard access can be denied (insecure context, permissions); the
      // password stays visible so it can still be copied by hand.
      setCopied(false);
    }
  };

  return (
    <section
      className="space-y-3 rounded-xl border border-amber-200 bg-amber-50 p-3.5"
      role="status"
      data-testid="one-time-password-panel"
    >
      <h3><SectionHeading icon={KeyRound}>{title}</SectionHeading></h3>
      <div className="flex flex-wrap items-center gap-2">
        <code
          className="select-all rounded-lg border border-amber-200 bg-card px-3 py-2 font-mono text-base tracking-wide text-foreground"
          data-testid="one-time-password"
        >
          {password}
        </code>
        <Button
          type="button"
          variant="outline"
          className="min-h-10 gap-1.5 rounded-lg bg-card px-3.5 pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
          onClick={() => void copy()}
        >
          {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
          {copied ? copiedLabel : copyLabel}
        </Button>
      </div>
      <p className="text-xs text-amber-900/80">{hint}</p>
    </section>
  );
}

type AdminUsersState = {
  users: User[];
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
  /** Filled after a successful creation with a generated password. */
  createdUser: { name: string; email: string; oneTimePassword: string } | null;
  editUser: User | null;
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
  confirmRevokeSessions: User | null;
  unlockingUserId: string | null;
  revokingUserId: string | null;
  euSaving: boolean;
};

type AdminUsersPatch =
  | Partial<AdminUsersState>
  | ((current: AdminUsersState) => Partial<AdminUsersState>);

function adminUsersReducer(state: AdminUsersState, patch: AdminUsersPatch): AdminUsersState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function createAdminUsersFieldPatch<K extends keyof AdminUsersState>(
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

const INITIAL_CREATE_FIELDS = {
  showCreate: false,
  creating: false,
  createError: null,
  newName: "",
  newEmail: "",
  newPasswordMode: "one_time" as PasswordMode,
  newPassword: "",
  newPasswordConfirm: "",
  newPasswordVisible: false,
  // No role is preselected: a forgotten choice must not grant patient data (QA 2026-11-12 D-6).
  newRole: "",
  createdUser: null,
} satisfies Partial<AdminUsersState>;

const INITIAL_EDIT_FIELDS = {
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

function useAdminUsersPageContent() {
  const { lang, t } = useLang();
  const tr = t as unknown as Record<string, string>;

  const [adminUsersState, dispatchAdminUsersState] = useReducer(
    adminUsersReducer,
    undefined,
    (): AdminUsersState => ({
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
    }),
  );
  const {
    users,
    loading,
    error,
    search,
    showCreate,
    creating,
    createError,
    newName,
    newEmail,
    newPasswordMode,
    newPassword,
    newPasswordConfirm,
    newPasswordVisible,
    newRole,
    createdUser,
    editUser,
    editError,
    editNotice,
    euName,
    euEmail,
    euRole,
    euPassword,
    euPasswordConfirm,
    euPasswordVisible,
    passwordResetSuccess,
    generatedResetPassword,
    confirmPasswordReset,
    confirmGenerateReset,
    confirmTotpReset,
    confirmRevokeSessions,
    unlockingUserId,
    revokingUserId,
    euSaving,
  } = adminUsersState;
  const setAdminUsersField = <K extends keyof AdminUsersState>(
    field: K,
    value: SetStateAction<AdminUsersState[K]>,
  ) => dispatchAdminUsersState(createAdminUsersFieldPatch(field, value));
  const setUsers = (value: SetStateAction<User[]>) =>
    setAdminUsersField("users", value);
  const setLoading = (value: SetStateAction<boolean>) =>
    setAdminUsersField("loading", value);
  const setError = (value: SetStateAction<string | null>) =>
    setAdminUsersField("error", value);
  // Shown after a deactivation: revoked patient links and the open work the
  // account still holds (nothing is reassigned automatically).
  const [deactivationReport, setDeactivationReport] = useState<{
    name: string;
    result: UserDeactivationResult;
  } | null>(null);
  const [confirmDeactivate, setConfirmDeactivate] = useState<User | null>(null);
  const [togglingActiveUserId, setTogglingActiveUserId] = useState<string | null>(null);
  const setSearch = (value: SetStateAction<string>) =>
    setAdminUsersField("search", value);
  const setShowCreate = (value: SetStateAction<boolean>) =>
    setAdminUsersField("showCreate", value);
  const setCreating = (value: SetStateAction<boolean>) =>
    setAdminUsersField("creating", value);
  const setCreateError = (value: SetStateAction<string | null>) =>
    setAdminUsersField("createError", value);
  const setNewName = (value: SetStateAction<string>) =>
    setAdminUsersField("newName", value);
  const setNewEmail = (value: SetStateAction<string>) =>
    setAdminUsersField("newEmail", value);
  const setNewPasswordMode = (value: SetStateAction<PasswordMode>) =>
    setAdminUsersField("newPasswordMode", value);
  const setNewPassword = (value: SetStateAction<string>) =>
    setAdminUsersField("newPassword", value);
  const setNewPasswordConfirm = (value: SetStateAction<string>) =>
    setAdminUsersField("newPasswordConfirm", value);
  const setNewPasswordVisible = (value: SetStateAction<boolean>) =>
    setAdminUsersField("newPasswordVisible", value);
  const setNewRole = (value: SetStateAction<string>) =>
    setAdminUsersField("newRole", value);
  const setEditError = (value: SetStateAction<string | null>) =>
    setAdminUsersField("editError", value);
  const setEditNotice = (value: SetStateAction<string | null>) =>
    setAdminUsersField("editNotice", value);
  const setEuName = (value: SetStateAction<string>) =>
    setAdminUsersField("euName", value);
  const setEuEmail = (value: SetStateAction<string>) =>
    setAdminUsersField("euEmail", value);
  const setEuRole = (value: SetStateAction<string>) =>
    setAdminUsersField("euRole", value);
  const setEuPassword = (value: SetStateAction<string>) =>
    setAdminUsersField("euPassword", value);
  const setEuPasswordConfirm = (value: SetStateAction<string>) =>
    setAdminUsersField("euPasswordConfirm", value);
  const setEuPasswordVisible = (value: SetStateAction<boolean>) =>
    setAdminUsersField("euPasswordVisible", value);
  const setPasswordResetSuccess = (value: SetStateAction<boolean>) =>
    setAdminUsersField("passwordResetSuccess", value);
  const setConfirmPasswordReset = (value: SetStateAction<boolean>) =>
    setAdminUsersField("confirmPasswordReset", value);
  const setConfirmGenerateReset = (value: SetStateAction<boolean>) =>
    setAdminUsersField("confirmGenerateReset", value);
  const setConfirmRevokeSessions = (value: SetStateAction<User | null>) =>
    setAdminUsersField("confirmRevokeSessions", value);
  const setUnlockingUserId = (value: SetStateAction<string | null>) =>
    setAdminUsersField("unlockingUserId", value);
  const setRevokingUserId = (value: SetStateAction<string | null>) =>
    setAdminUsersField("revokingUserId", value);
  const setEuSaving = (value: SetStateAction<boolean>) =>
    setAdminUsersField("euSaving", value);

  const roleLabel = useCallback(
    (role: string) => tr[`role_${role}`] ?? formatUnknownValue(role, t),
    [t, tr],
  );
  // Only the CEO (`users.manage_ceo`) may assign the CEO role or touch an
  // existing CEO account; the technical admin manages every other account.
  const { user: currentUser } = useAuth();
  const canManageCeo = hasCapability(currentUser, "users.manage_ceo");
  // Portal logins of patients and leads belong to the lead or patient record;
  // only the CEO (`users.manage` with `patients.edit`) acts on them here.
  const canManagePortalAccounts =
    hasCapability(currentUser, "users.manage") && hasCapability(currentUser, "patients.edit");
  const currentUserId = currentUser?.id ?? null;
  const actionsFor = useCallback(
    (u: User) => getAdminUserActions(u, { canManageCeo, canManagePortalAccounts, currentUserId }),
    [canManageCeo, canManagePortalAccounts, currentUserId],
  );
  const assignableRoles = useMemo(
    () => getAssignableAdminUserRoles(canManageCeo),
    [canManageCeo],
  );
  const editAssignableRoles = useMemo(
    () => getAssignableAdminUserRoles(canManageCeo, editUser?.role),
    [canManageCeo, editUser?.role],
  );
  const describeError = useCallback(
    (e: unknown, targetRole?: string) => describeAdminUserError(e, t, targetRole),
    [t],
  );
  const closeUnsavedConfirmMessage = t.common_discard_unsaved_confirm;
  const manualPassword = newPasswordMode === "manual";
  const newPasswordError =
    manualPassword && newPassword
      ? getRequiredAdminPasswordError(newPassword, t)
      : null;
  const newPasswordMismatch =
    manualPassword &&
    isPasswordConfirmationMismatch(newPassword, newPasswordConfirm);
  const euPasswordError = getOptionalAdminPasswordError(euPassword, t);
  const euPasswordMismatch = isPasswordConfirmationMismatch(
    euPassword,
    euPasswordConfirm,
  );
  const euPasswordConfirmed =
    euPassword.length > 0 && euPassword === euPasswordConfirm;
  const editProfileDirty = Boolean(
    editUser &&
      (euName !== editUser.name ||
        euEmail !== editUser.email ||
        euRole !== editUser.role),
  );
  const editCanSave = canSaveAdminUserEdit({
    profileDirty: editProfileDirty,
    password: euPassword,
    confirmation: euPasswordConfirm,
    passwordError: euPasswordError,
    saving: euSaving,
  });
  const editActions = editUser ? actionsFor(editUser) : null;

  const loadUsers = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const data = await fetchAdminUsers<User>();
      setUsers(data);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadUsers();
  }, [loadUsers]);

  useRealtimeSubscription(ADMIN_USER_REALTIME_EVENTS, () => {
    clearApiCache("/users");
    void loadUsers();
  });

  const filtered = useMemo(() => {
    if (!search.trim()) return users;
    const q = search.toLowerCase();
    return users.filter(
      (u) =>
        u.name.toLowerCase().includes(q) ||
        u.email.toLowerCase().includes(q) ||
        roleLabel(u.role).toLowerCase().includes(q),
    );
  }, [users, search, roleLabel]);
  // The table's own filters and sorting run over the whole list before it is
  // paged, so the count and the pages follow them (QA 2026-11-12 E-1: the role
  // filter and the «Создан» sort only reordered the current page of 50).
  const [tableFilteredCount, setTableFilteredCount] = useState<number | null>(null);

  const columns = useMemo<ColumnDef<User>[]>(
    () => [
      {
        id: "name",
        label: t.users_name,
        accessor: (user) => user.name,
        searchable: true,
        required: true,
        pinned: "left",
        width: 260,
        render: (user) => (
          <div className="flex min-w-0 items-center gap-3">
            <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-[11px] font-medium text-muted-foreground">
              {initials(user.name)}
            </div>
            <span className="truncate text-xs font-medium text-foreground">
              {user.name}
            </span>
          </div>
        ),
      },
      {
        id: "email",
        label: t.users_email,
        accessor: (user) => user.email,
        searchable: true,
        required: true,
        width: 280,
        render: (user) => (
          <span className="flex min-w-0 items-center gap-1.5 text-xs text-foreground">
            <Mail className="size-3.5 shrink-0 text-foreground/70" />
            <span className="truncate">{user.email}</span>
          </span>
        ),
      },
      {
        id: "role",
        label: t.users_role,
        accessor: (user) => roleLabel(user.role),
        filterType: "enum",
        filterOptions: ADMIN_USER_ROLE_KEYS.map((role) => ({
          value: roleLabel(role),
          label: roleLabel(role),
        })),
        searchable: true,
        sortable: true,
        width: 190,
        render: (user) => (
          <Badge
            className={cn(
              "font-medium",
              ROLE_COLORS[user.role] ?? ROLE_COLORS.it_admin,
            )}
          >
            {roleLabel(user.role)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (user) => user.is_active,
        filterType: "boolean",
        sortable: true,
        width: 210,
        render: (user) => {
          const locked = isAdminUserLocked(user);
          // Paused at one address after wrong passwords: the account is not
          // locked, yet the person cannot sign in there (QA 2026-11-10, E F-4).
          const paused = !locked && user.is_active && isAdminUserLoginPaused(user);
          return (
            <div className="flex flex-wrap items-center gap-1">
              <Badge
                variant="outline"
                title={
                  locked && user.locked_until
                    ? `${t.users_locked_until} ${formatDateTime(user.locked_until)}`
                    : undefined
                }
                className={cn(
                  "rounded-full",
                  locked
                    ? "border-red-300 bg-red-50 text-red-700"
                    : user.is_active
                      ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                      : "border-border/60 bg-muted/25 text-muted-foreground",
                )}
              >
                <span
                  aria-hidden
                  className={cn(
                    "size-1.5 rounded-full",
                    locked
                      ? "bg-red-600"
                      : user.is_active
                        ? "bg-emerald-500"
                        : "bg-muted-foreground/45",
                  )}
                />
                {locked
                  ? t.users_locked
                  : user.is_active
                    ? t.users_active
                    : t.users_inactive}
              </Badge>
              {paused && user.login_paused_until ? (
                <Badge
                  variant="outline"
                  title={t.users_login_paused_hint}
                  // The end time wraps onto its own line inside the cell
                  // instead of being cut off (QA C-5); the row grows with it.
                  className="h-auto max-w-full flex-wrap justify-start whitespace-normal rounded-xl border-amber-300 bg-amber-50 text-left text-amber-800"
                  data-testid="login-paused"
                >
                  <span>{t.users_login_paused_until}</span>{" "}
                  <span className="whitespace-nowrap tabular-nums">{formatDateTime(user.login_paused_until)}</span>
                </Badge>
              ) : null}
              {user.password_reset_required ? (
                <Badge
                  variant="outline"
                  className="rounded-full border-amber-300 bg-amber-50 text-amber-800"
                  data-testid="password-reset-required"
                >
                  <KeyRound className="size-3" />
                  {t.users_password_reset_required_badge}
                </Badge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "totp",
        label: t.users_totp,
        accessor: (user) => user.totp_enrolled,
        filterType: "boolean",
        sortable: true,
        width: 150,
        render: (user) => (
          <span
            className={cn(
              "text-xs",
              user.totp_enrolled ? "text-emerald-700" : "text-muted-foreground",
            )}
          >
            {user.totp_enrolled ? t.users_totp_enrolled : t.users_totp_missing}
          </span>
        ),
      },
      {
        id: "last_login_at",
        label: t.users_last_login,
        accessor: (user) => user.last_login_at ?? "",
        filterType: "date",
        sortable: true,
        width: 170,
        render: (user) => (
          <span className="text-xs tabular-nums text-foreground">
            {user.last_login_at
              ? formatDateTime(user.last_login_at)
              : <span className="text-muted-foreground">{t.users_never_logged_in}</span>}
          </span>
        ),
      },
      {
        id: "active_sessions",
        label: t.users_sessions,
        accessor: (user) => user.active_sessions,
        filterType: "number",
        sortable: true,
        width: 110,
        render: (user) => (
          <span className="text-xs tabular-nums text-foreground">
            {user.active_sessions}
          </span>
        ),
      },
      {
        id: "created_at",
        label: t.users_created,
        accessor: (user) => user.created_at,
        filterType: "date",
        sortable: true,
        width: 170,
        render: (user) => (
          <span className="text-xs tabular-nums text-foreground">
            {formatDate(user.created_at)}
          </span>
        ),
      },
    ],
    [roleLabel, t],
  );

  const onSubmitCreate = async (ev: FormEvent) => {
    ev.preventDefault();
    // The browser's `required` lets a name of only spaces through (QA 2026-11-11 V-16).
    if (!newName.trim()) {
      setCreateError(t.users_name_required);
      return;
    }
    if (!isValidEmailAddress(newEmail)) {
      setCreateError(t.login_error_email_invalid);
      return;
    }
    if (!newRole) {
      setCreateError(t.users_role_required);
      return;
    }
    const newEmailNoMail = knownNoMailEmailError(newEmail, lang);
    if (newEmailNoMail) {
      setCreateError(newEmailNoMail);
      return;
    }
    if (manualPassword) {
      const passwordError = getRequiredAdminPasswordError(newPassword, t);
      if (passwordError) {
        setCreateError(passwordError);
        return;
      }
      if (isPasswordConfirmationMismatch(newPassword, newPasswordConfirm)) {
        setCreateError(t.users_password_mismatch);
        return;
      }
    }
    setCreating(true);
    setCreateError(null);
    try {
      const created = await createAdminUser<User>({
        email: newEmail,
        name: newName.trim(),
        role: newRole,
        ...(manualPassword ? { password: newPassword } : {}),
      });
      clearApiCache("/users");
      if (created.one_time_password) {
        // Keep the sheet open: the password is shown exactly once.
        dispatchAdminUsersState({
          createError: null,
          newPassword: "",
          newPasswordConfirm: "",
          createdUser: {
            name: created.name,
            email: created.email,
            oneTimePassword: created.one_time_password,
          },
        });
      } else {
        closeCreateSheet();
      }
      void loadUsers();
    } catch (e) {
      setCreateError(describeError(e, newRole));
    } finally {
      setCreating(false);
    }
  };

  const openEdit = (u: User) => {
    if (!actionsFor(u).canEdit) {
      return;
    }
    dispatchAdminUsersState({
      ...INITIAL_EDIT_FIELDS,
      editUser: u,
      euName: u.name,
      euEmail: u.email,
      euRole: u.role,
    });
  };

  const closeCreateSheet = useCallback(() => {
    dispatchAdminUsersState({ ...INITIAL_CREATE_FIELDS });
  }, []);

  const closeEditSheet = useCallback(() => {
    dispatchAdminUsersState({ ...INITIAL_EDIT_FIELDS });
  }, []);

  const createDirty =
    createdUser === null &&
    (newName.trim().length > 0 ||
      newEmail.trim().length > 0 ||
      newPassword.length > 0 ||
      newPasswordConfirm.length > 0 ||
      newRole !== "");

  const editDirty =
    editProfileDirty ||
    euPassword.length > 0 ||
    euPasswordConfirm.length > 0;

  const handleCreateSheetOpenChange = useSheetDirtyGuard({
    isDirty: createDirty,
    onClose: closeCreateSheet,
    confirmMessage: closeUnsavedConfirmMessage,
  });

  const handleEditSheetOpenChange = useSheetDirtyGuard({
    isDirty: editDirty,
    onClose: closeEditSheet,
    confirmMessage: closeUnsavedConfirmMessage,
  });

  const saveUser = async () => {
    if (!editUser) return;
    const passwordDirty =
      euPassword.length > 0 || euPasswordConfirm.length > 0;
    // A stored legacy address stays editable; only a changed one is checked.
    if (euEmail !== editUser.email && !isValidEmailAddress(euEmail)) {
      setEditError(t.login_error_email_invalid);
      return;
    }
    const euEmailNoMail = euEmail !== editUser.email ? knownNoMailEmailError(euEmail, lang) : null;
    if (euEmailNoMail) {
      setEditError(euEmailNoMail);
      return;
    }
    if (passwordDirty) {
      const passwordError = getRequiredAdminPasswordError(euPassword, t);
      if (passwordError) {
        setEditError(passwordError);
        return;
      }
      if (!euPasswordConfirmed) {
        setEditError(t.users_password_mismatch);
        return;
      }
    }
    if (!editProfileDirty && !passwordDirty) return;
    setEuSaving(true);
    setEditError(null);
    try {
      if (editProfileDirty) {
        await updateAdminUser(editUser.id, {
          name: euName,
          email: euEmail,
          role: euRole,
        });
      }
      if (passwordDirty) {
        await resetAdminUserPassword(editUser.id, {
          new_password: euPassword,
        });
      }
      clearApiCache("/users");
      closeEditSheet();
      void loadUsers();
    } catch (e) {
      setEditError(describeError(e, editUser.role));
    } finally {
      setEuSaving(false);
    }
  };

  const resetPassword = async () => {
    if (!editUser) return;
    const passwordError = getRequiredAdminPasswordError(euPassword, t);
    if (passwordError) {
      setEditError(passwordError);
      return;
    }
    if (!euPasswordConfirmed) {
      setEditError(t.users_password_mismatch);
      return;
    }
    setEuSaving(true);
    setConfirmPasswordReset(false);
    setEditError(null);
    try {
      await resetAdminUserPassword(editUser.id, { new_password: euPassword });
      dispatchAdminUsersState({
        euPassword: "",
        euPasswordConfirm: "",
        euPasswordVisible: false,
        passwordResetSuccess: true,
        generatedResetPassword: null,
      });
      clearApiCache("/users");
      void loadUsers();
    } catch (e) {
      setEditError(describeError(e, editUser.role));
    } finally {
      setEuSaving(false);
    }
  };

  const generateOneTimeResetPassword = async () => {
    if (!editUser) return;
    setEuSaving(true);
    setConfirmGenerateReset(false);
    setEditError(null);
    try {
      const result = await resetAdminUserPassword(editUser.id, {
        generate: true,
      }) as ResetPasswordResult;
      dispatchAdminUsersState({
        euPassword: "",
        euPasswordConfirm: "",
        euPasswordVisible: false,
        passwordResetSuccess: true,
        generatedResetPassword: result.one_time_password ?? null,
      });
      clearApiCache("/users");
      void loadUsers();
    } catch (e) {
      setEditError(describeError(e, editUser.role));
    } finally {
      setEuSaving(false);
    }
  };

  const generatePassword = () => {
    const password = generateAdminPassword();
    dispatchAdminUsersState({
      euPassword: password,
      euPasswordConfirm: password,
      euPasswordVisible: true,
      passwordResetSuccess: false,
      generatedResetPassword: null,
      editError: null,
    });
  };

  const generateNewPassword = () => {
    const password = generateAdminPassword();
    setNewPassword(password);
    setNewPasswordConfirm(password);
    setNewPasswordVisible(true);
    setCreateError(null);
  };

  const unlockUser = async (user: User) => {
    setUnlockingUserId(user.id);
    setError(null);
    try {
      await unlockAdminUser(user.id);
      clearApiCache("/users");
      // The open dialog shows the lifted hold at once, like the ended sessions.
      dispatchAdminUsersState((current) => ({
        editUser:
          current.editUser?.id === user.id
            ? {
                ...current.editUser,
                locked_until: null,
                login_paused_until: null,
                failed_login_attempts: 0,
              }
            : current.editUser,
      }));
      void loadUsers();
    } catch (e) {
      const message = describeError(e, user.role);
      if (editUser?.id === user.id) {
        setEditError(message);
      } else {
        setError(message);
      }
    } finally {
      setUnlockingUserId(null);
    }
  };

  const revokeSessions = async (user: User) => {
    setRevokingUserId(user.id);
    setConfirmRevokeSessions(null);
    setError(null);
    try {
      await revokeAdminUserSessions(user.id);
      clearApiCache("/users");
      if (editUser?.id === user.id) {
        setEditNotice(t.users_sessions_revoked);
        dispatchAdminUsersState((current) => ({
          editUser:
            current.editUser?.id === user.id ? { ...current.editUser, active_sessions: 0 } : current.editUser,
        }));
      }
      void loadUsers();
    } catch (e) {
      const message = describeError(e, user.role);
      if (editUser?.id === user.id) {
        setEditError(message);
      } else {
        setError(message);
      }
    } finally {
      setRevokingUserId(null);
    }
  };

  const toggleActive = async (user: User) => {
    setError(null);
    setDeactivationReport(null);
    setTogglingActiveUserId(user.id);
    try {
      const result = await setAdminUserActive(user.id, !user.is_active);
      if (user.is_active && result && typeof result === "object") {
        setDeactivationReport({ name: user.name, result });
      }
      clearApiCache("/users");
      void loadUsers();
    } catch (e) {
      setError(describeError(e, user.role));
    } finally {
      setTogglingActiveUserId(null);
      setConfirmDeactivate(null);
    }
  };

  // Deactivation ends the person's sessions and revokes the patient
  // assignments, so it is asked first like the lesser actions of this page
  // (QA 2026-11-10, E F-12). Activation takes nothing away and stays one click.
  const requestToggleActive = (user: User) => {
    if (user.is_active) {
      setConfirmDeactivate(user);
      return;
    }
    void toggleActive(user);
  };

  // Asked first like the password reset; the open dialog shows the new state
  // ("not set up") at once (QA E2-07).
  const resetTotp = () => {
    if (!editUser) return;
    const target = editUser;
    setEditError(null);
    setEditNotice(null);
    setAdminUsersField("euSaving", true);
    resetUserTotp(target.id)
      .then(() => {
        // The reset also ends every session of the person: the open dialog
        // says so at once instead of keeping "Сессии: 1" (QA E2-07 leftover).
        dispatchAdminUsersState((current) => ({
          confirmTotpReset: false,
          editNotice: t.uiText.twofactor_admin_reset_done,
          editUser:
            current.editUser?.id === target.id
              ? { ...current.editUser, totp_enrolled: false, active_sessions: 0 }
              : current.editUser,
        }));
        clearApiCache("/users");
        void loadUsers();
      })
      .catch((e: unknown) => {
        dispatchAdminUsersState({ confirmTotpReset: false });
        // A role-specific text first (CEO rows), else the translated 2FA refusal.
        const described = describeError(e, target.role);
        const raw = e instanceof Error ? e.message : "";
        setEditError(described === raw ? (knownTwoFactorError(e, t) ?? described) : described);
      })
      .finally(() => setAdminUsersField("euSaving", false));
  };

  const fieldLabelClass = "text-[11.5px] font-medium text-muted-foreground leading-tight";

  return (
    <div className="space-y-3">
      <PageHeader
        title={t.users_title}
        description={t.users_subtitle}
        actions={(
          <>
            <AdminGuideButton title={t.users_title} description={t.users_subtitle}>
              <GuideSection icon={UserRoundPlus} title={t.admin_system_users_guide_create_title}>
                {t.admin_system_users_guide_create_body}
              </GuideSection>
              <GuideSection icon={KeyRound} title={t.admin_system_users_guide_password_title}>
                {t.admin_system_users_guide_password_body}
              </GuideSection>
              <GuideSection icon={UserRoundX} title={t.admin_system_users_guide_status_title}>
                {t.admin_system_users_guide_status_body}
              </GuideSection>
              <GuideSection icon={LogOut} title={t.admin_system_users_guide_sessions_title}>
                {t.admin_system_users_guide_sessions_body}
              </GuideSection>
            </AdminGuideButton>
            <Button
              type="button"
              variant="outline"
              className="min-h-10 rounded-lg gap-1.5 bg-card px-3.5 pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
              onClick={loadUsers}
            >
              <RefreshCw className="size-3.5" />
              {t.common_refresh}
            </Button>
            <Button
              type="button"
              className="min-h-10 rounded-lg gap-1.5 px-3.5 pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
              onClick={() => setShowCreate(true)}
            >
              <Plus className="size-3.5" />
              {t.users_new}
            </Button>
          </>
        )}
      />

      <Dialog
        open={showCreate}
        onOpenChange={handleCreateSheetOpenChange}
        dirty={createDirty}
      >
          {createdUser ? (
              <AdminDialogScaffold
                icon={UserRoundCheck}
                title={t.users_created_title}
                description={`${createdUser.name} · ${createdUser.email}`}
                footer={(
                  // One way out: nothing is left to cancel or to save here.
                  <SheetActionsFooter>
                    <Button
                      type="button"
                      className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                      onClick={closeCreateSheet}
                    >
                      {t.users_done}
                    </Button>
                  </SheetActionsFooter>
                )}
              >
                <OneTimePasswordReveal
                  password={createdUser.oneTimePassword}
                  title={t.users_one_time_password_title}
                  hint={t.users_one_time_password_shown_once}
                  copyLabel={t.users_copy_password}
                  copiedLabel={t.users_copied}
                />
              </AdminDialogScaffold>
          ) : (
              <AdminDialogScaffold
                icon={UserRoundPlus}
                onSubmit={onSubmitCreate}
                title={t.users_create_title}
                footer={(
                  <SheetFormFooter
                    cancelLabel={t.users_cancel}
                    submitLabel={t.users_create_btn}
                    submittingLabel={t.users_creating}
                    submitting={creating}
                    submitDisabled={Boolean(newPasswordError || newPasswordMismatch)}
                    onCancel={closeCreateSheet}
                  />
                )}
              >
                {createError ? <Banner tone="error">{createError}</Banner> : null}
                <AdminFormSection icon={UserRoundPlus} title={t.users_person_section}>
                  <div className="grid gap-4 sm:grid-cols-2">
                    <div className="space-y-1.5">
                      <Label className={fieldLabelClass}>{t.users_name}</Label>
                      <Input required placeholder={t.users_name_placeholder} value={newName} onChange={(e) => setNewName(e.target.value)} className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm" />
                    </div>
                    <div className="space-y-1.5">
                      <Label className={fieldLabelClass}>{t.users_email}</Label>
                      <Input type="email" required placeholder={t.users_email_placeholder} value={newEmail} onChange={(e) => setNewEmail(e.target.value)} className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm" />
                      <EmailDomainWarning email={newEmail} lang={lang} />
                    </div>
                  </div>
                  <div className="space-y-1.5">
                    <Label className={fieldLabelClass}>{t.users_role}</Label>
                    <NativeComboboxSelect
                      value={newRole}
                      aria-label={t.users_role}
                      hidePlaceholderOption
                      aria-invalid={createError === t.users_role_required || undefined}
                      onChange={(event) => setNewRole(event.target.value ?? "")}
                      className="h-9 w-full rounded-lg bg-field"
                    >
                      <option value="">{t.users_role_choose}</option>
                      {assignableRoles.map((key) => (
                        <option key={key} value={key}>{roleLabel(key)}</option>
                      ))}
                    </NativeComboboxSelect>
                  </div>
                </AdminFormSection>
                <AdminFormSection icon={KeyRound} title={t.users_password}>
                  <div
                    role="radiogroup"
                    aria-label={t.users_password}
                    className="grid gap-2 sm:grid-cols-2"
                  >
                    {(
                      [
                        ["one_time", t.users_one_time_password_mode],
                        ["manual", t.users_manual_password_mode],
                      ] as const
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        type="button"
                        role="radio"
                        aria-checked={newPasswordMode === mode}
                        onClick={() => {
                          setNewPasswordMode(mode);
                          setCreateError(null);
                        }}
                        className={cn(
                          "flex min-h-10 items-center gap-2 rounded-lg border px-3 py-2 text-left text-xs font-medium transition-colors pointer-coarse:min-h-11 lg:pointer-fine:min-h-9",
                          newPasswordMode === mode
                            ? "border-[var(--brand)] bg-[var(--brand)]/5 text-foreground"
                            : "border-border/70 bg-card text-muted-foreground hover:text-foreground",
                        )}
                      >
                        <span
                          aria-hidden
                          className={cn(
                            "size-2 rounded-full",
                            newPasswordMode === mode ? "bg-[var(--brand)]" : "bg-border",
                          )}
                        />
                        {label}
                      </button>
                    ))}
                  </div>
                  {manualPassword ? (
                    <>
                      <div className="grid gap-4 sm:grid-cols-2">
                        <div className="space-y-1.5">
                          <Label className={fieldLabelClass}>{t.users_password}</Label>
                          <div className="relative">
                            <Input
                              type={newPasswordVisible ? "text" : "password"}
                              required
                              minLength={8}
                              maxLength={256}
                              aria-describedby="new-user-password-policy"
                              value={newPassword}
                              onChange={(e) => {
                                setNewPassword(e.target.value);
                                setCreateError(null);
                              }}
                              className={cn("h-10 rounded-lg bg-field pr-11 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:pr-9 lg:pointer-fine:text-sm", newPasswordError && "border-rose-400 ring-2 ring-rose-100")}
                            />
                            <button
                              type="button"
                              className="absolute right-0.5 top-1/2 inline-flex size-9 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:right-1.5 lg:pointer-fine:size-7"
                              aria-label={newPasswordVisible ? t.login_hide_password : t.login_show_password}
                              onClick={() => setNewPasswordVisible((visible) => !visible)}
                            >
                              {newPasswordVisible ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                            </button>
                          </div>
                          {/* The rules stay readable while typing and at 375 px:
                              help text, not a cut placeholder (QA C-12). */}
                          <p id="new-user-password-policy" className="text-xs text-muted-foreground">
                            {t.users_password_policy_hint}
                          </p>
                          {newPasswordError ? (
                            <p className="text-xs text-rose-600">
                              {newPasswordError}
                            </p>
                          ) : null}
                        </div>
                        <div className="space-y-1.5">
                          <Label className={fieldLabelClass}>
                            {t.users_confirm_password}
                          </Label>
                          <Input
                            type={newPasswordVisible ? "text" : "password"}
                            required
                            minLength={8}
                            maxLength={256}
                            placeholder={t.users_confirm_password}
                            value={newPasswordConfirm}
                            onChange={(e) => {
                              setNewPasswordConfirm(e.target.value);
                              setCreateError(null);
                            }}
                            className={cn("h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm", newPasswordMismatch && "border-rose-400 ring-2 ring-rose-100")}
                          />
                          {newPasswordMismatch ? (
                            <p className="text-xs text-rose-600">
                              {t.users_password_mismatch}
                            </p>
                          ) : null}
                        </div>
                      </div>
                      <div className="flex justify-end">
                        <Button
                          type="button"
                          variant="outline"
                          className="h-9 rounded-lg px-3.5"
                          disabled={creating}
                          onClick={generateNewPassword}
                        >
                          {t.users_generate_password}
                        </Button>
                      </div>
                    </>
                  ) : null}
                </AdminFormSection>
              </AdminDialogScaffold>
          )}
      </Dialog>

      <Dialog
        open={editUser !== null}
        onOpenChange={handleEditSheetOpenChange}
        dirty={editDirty}
      >
            <AdminDialogScaffold
              icon={UserRoundPen}
              title={`${t.patients_edit} - ${editUser?.name ?? ""}`}
              description={editUser?.email}
              footer={(
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.common_save}
                  submitting={euSaving}
                  submitDisabled={!editCanSave}
                  onCancel={closeEditSheet}
                  onSubmit={() => void saveUser()}
                />
              )}
            >
              {editError ? <Banner tone="error">{editError}</Banner> : null}
              {editNotice ? (
                <div
                  className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800"
                  role="status"
                >
                  {editNotice}
                </div>
              ) : null}
              {passwordResetSuccess ? (
                <div
                  className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800"
                  role="status"
                >
                  {t.users_password_reset_success}
                </div>
              ) : null}
              {generatedResetPassword ? (
                <OneTimePasswordReveal
                  password={generatedResetPassword}
                  title={t.users_one_time_password_title}
                  hint={t.users_one_time_password_shown_once}
                  copyLabel={t.users_copy_password}
                  copiedLabel={t.users_copied}
                />
              ) : null}
              <AdminFormSection icon={ContactRound} title={t.users_title}>
                <div className="grid gap-4 sm:grid-cols-2">
                  <div className="space-y-1.5">
                    <Label className={fieldLabelClass}>{t.users_name}</Label>
                    <Input value={euName} onChange={(e) => setEuName(e.target.value)} className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm" />
                  </div>
                  <div className="space-y-1.5">
                    <Label className={fieldLabelClass}>{t.users_email}</Label>
                    <Input type="email" value={euEmail} onChange={(e) => setEuEmail(e.target.value)} className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm" />
                    <EmailDomainWarning email={euEmail} lang={lang} />
                  </div>
                </div>
                <div className="space-y-1.5">
                  <Label className={fieldLabelClass}>{t.users_role}</Label>
                  <NativeComboboxSelect
                    value={euRole}
                    aria-label={t.users_role}
                    disabled={editUser?.role === "patient"}
                    onChange={(event) => setEuRole(event.target.value ?? "")}
                    className="h-9 w-full rounded-lg bg-field"
                  >
                    {editAssignableRoles.map((key) => (
                      <option key={key} value={key}>{roleLabel(key)}</option>
                    ))}
                  </NativeComboboxSelect>
                </div>
              </AdminFormSection>
              <AdminFormSection icon={Monitor} title={t.users_sessions}>
                <dl className="grid grid-cols-1 gap-x-4 gap-y-2 text-xs sm:grid-cols-2">
                  <dt className="text-muted-foreground">{t.users_last_login}</dt>
                  <dd className="min-w-0 break-words tabular-nums text-foreground">
                    {editUser?.last_login_at
                      ? formatDateTime(editUser.last_login_at)
                      : t.users_never_logged_in}
                  </dd>
                  <dt className="text-muted-foreground">{t.users_sessions}</dt>
                  <dd className="min-w-0 tabular-nums text-foreground">{editUser?.active_sessions ?? 0}</dd>
                  <dt className="text-muted-foreground">{t.users_totp}</dt>
                  <dd className="min-w-0 text-foreground">
                    {editUser?.totp_enrolled ? t.users_totp_enrolled : t.users_totp_missing}
                  </dd>
                  {editUser?.locked_until && isAdminUserLocked(editUser) ? (
                    <>
                      <dt className="text-muted-foreground">{t.users_locked_until}</dt>
                      <dd className="tabular-nums text-red-700">{formatDateTime(editUser.locked_until)}</dd>
                    </>
                  ) : null}
                  {editUser?.login_paused_until && isAdminUserLoginPaused(editUser) ? (
                    <>
                      <dt className="text-muted-foreground">{t.users_login_paused_until}</dt>
                      <dd className="tabular-nums text-amber-800" data-testid="login-paused-until">
                        {formatDateTime(editUser.login_paused_until)}
                      </dd>
                    </>
                  ) : null}
                  {editUser && editUser.failed_login_attempts > 0 ? (
                    <>
                      <dt className="text-muted-foreground">{t.users_failed_logins}</dt>
                      <dd className="tabular-nums text-foreground">{editUser.failed_login_attempts}</dd>
                    </>
                  ) : null}
                </dl>
                <div className="flex flex-wrap justify-end gap-2">
                  {editActions?.canUnlock ? (
                    <Button
                      type="button"
                      variant="outline"
                      className="h-9 gap-1.5 rounded-lg px-3.5"
                      disabled={euSaving || unlockingUserId === editUser?.id}
                      onClick={() => editUser && void unlockUser(editUser)}
                    >
                      <Unlock className="size-3.5" />
                      {t.users_unlock}
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    variant="outline"
                    className="h-9 gap-1.5 rounded-lg px-3.5"
                    disabled={euSaving || !editActions?.canRevokeSessions || revokingUserId === editUser?.id}
                    onClick={() => setConfirmRevokeSessions(editUser)}
                  >
                    <LogOut className="size-3.5" />
                    {t.users_revoke_sessions}
                  </Button>
                </div>
              </AdminFormSection>
              <AdminFormSection icon={Fingerprint} title={t.uiText.twofactor_admin_reset}>
                <Button
                  type="button"
                  variant="outline"
                  className="h-9 rounded-lg px-3.5"
                  disabled={euSaving || !editActions?.canResetTotp || !editUser?.totp_enrolled}
                  onClick={() => setAdminUsersField("confirmTotpReset", true)}
                >
                  {t.uiText.twofactor_admin_reset}
                </Button>
              </AdminFormSection>
              <AdminFormSection icon={KeyRound} title={t.users_reset_password}>
                <div className="flex flex-wrap items-center justify-end gap-2">
                  <Button
                    type="button"
                    className="h-9 gap-1.5 rounded-lg px-3.5"
                    disabled={euSaving}
                    onClick={() => setConfirmGenerateReset(true)}
                  >
                    <KeyRound className="size-3.5" />
                    {t.users_generate_one_time_password}
                  </Button>
                </div>
                <div className="grid gap-4 sm:grid-cols-2">
                  <div className="space-y-1.5">
                  <Label className={fieldLabelClass}>
                    {t.users_password}
                  </Label>
                  <div className="relative">
                    <Input
                      type={euPasswordVisible ? "text" : "password"}
                      minLength={8}
                      maxLength={256}
                      aria-describedby="edit-user-password-policy"
                      value={euPassword}
                      onChange={(e) => {
                        setEuPassword(e.target.value);
                        setEditError(null);
                        setPasswordResetSuccess(false);
                      }}
                      className={cn("h-10 rounded-lg bg-field pr-11 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:pr-9 lg:pointer-fine:text-sm", euPasswordError && "border-rose-400 ring-2 ring-rose-100")}
                    />
                    <button
                      type="button"
                      className="absolute right-0.5 top-1/2 inline-flex size-9 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:right-1.5 lg:pointer-fine:size-7"
                      aria-label={euPasswordVisible ? t.login_hide_password : t.login_show_password}
                      onClick={() => setEuPasswordVisible((visible) => !visible)}
                    >
                      {euPasswordVisible ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                    </button>
                  </div>
                  {/* The rules stay readable while typing and at 375 px:
                      help text, not a cut placeholder (QA C-12). */}
                  <p id="edit-user-password-policy" className="text-xs text-muted-foreground">
                    {t.users_password_policy_hint}
                  </p>
                  {euPasswordError ? (
                    <p className="text-xs text-rose-600">
                      {euPasswordError}
                    </p>
                  ) : null}
                </div>
                  <div className="space-y-1.5">
                    <Label className={fieldLabelClass}>
                      {t.users_confirm_password}
                    </Label>
                    <Input
                      type={euPasswordVisible ? "text" : "password"}
                      minLength={8}
                      maxLength={256}
                      placeholder={t.users_confirm_password}
                      value={euPasswordConfirm}
                      onChange={(event) => {
                        setEuPasswordConfirm(event.target.value);
                        setEditError(null);
                        setPasswordResetSuccess(false);
                      }}
                      className={cn(
                        "h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm",
                        euPasswordMismatch && "border-rose-400 ring-2 ring-rose-100",
                      )}
                    />
                    {euPasswordMismatch ? (
                      <p className="text-xs text-rose-600">{t.users_password_mismatch}</p>
                    ) : null}
                  </div>
                </div>
                <div className="flex flex-wrap justify-end gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    className="h-9 rounded-lg px-3.5"
                    disabled={euSaving}
                    onClick={generatePassword}
                  >
                    {t.users_generate_password}
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    className="h-9 rounded-lg px-3.5"
                    disabled={Boolean(euPasswordError) || !euPasswordConfirmed || euSaving}
                    onClick={() => setConfirmPasswordReset(true)}
                  >
                    {t.users_reset_button}
                  </Button>
                </div>
              </AdminFormSection>
            </AdminDialogScaffold>
      </Dialog>

      {loading ? <TabLoader /> : null}
      {!loading && error ? <Banner tone="error">{error}</Banner> : null}
      {deactivationReport ? (
        <Banner tone="warning">
          <div className="space-y-1 text-sm" data-testid="user-deactivation-report">
            <p>
              {deactivationReport.name}:{" "}
              {uiText("users_deactivated_summary", lang, {
                count: deactivationReport.result.revoked_patient_assignments,
              })}
            </p>
            {deactivationReport.result.open_tasks.length > 0 ||
            deactivationReport.result.owned_appointments.length > 0 ? (
              <>
                <p>{uiText("users_deactivated_open_work", lang)}</p>
                {deactivationReport.result.open_tasks.length > 0 ? (
                  <div>
                    <p className="font-medium">
                      {uiText("users_deactivated_open_tasks", lang)} ({deactivationReport.result.open_tasks.length})
                    </p>
                    <ul className="list-disc pl-5">
                      {deactivationReport.result.open_tasks.map((task) => (
                        <li key={task.id}>
                          {task.title}
                          {task.due_date ? ` · ${formatAppDate(task.due_date)}` : ""}
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
                {deactivationReport.result.owned_appointments.length > 0 ? (
                  <div>
                    <p className="font-medium">
                      {uiText("users_deactivated_owned_appointments", lang)} (
                      {deactivationReport.result.owned_appointments.length})
                    </p>
                    <ul className="list-disc pl-5">
                      {deactivationReport.result.owned_appointments.map((appointment) => (
                        <li key={appointment.id}>
                          {formatAppDate(appointment.date)}
                          {appointment.time_start ? ` ${appointment.time_start}` : ""} · {appointment.title}
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
              </>
            ) : null}
          </div>
        </Banner>
      ) : null}

      {!loading && !error ? (
        <AdminTableCard
          title={t.users_title}
          icon={UsersRound}
          description={t.users_subtitle}
          count={tableFilteredCount ?? filtered.length}
          className="overflow-hidden"
        >
          <DataTableSurface
            rows={filtered}
            onFilteredCountChange={setTableFilteredCount}
            pagination={{ pageSize: DEFAULT_DATA_TABLE_PAGE_SIZE, resetKey: search }}
            columns={columns}
            mobilePrimaryColumnId="name"
            mobileDetailColumnIds={[
              "email",
              "role",
              "status",
              "totp",
              "last_login_at",
              "active_sessions",
            ]}
            toolbarStart={
              <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:min-w-[220px] sm:max-w-sm">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  placeholder={t.common_search}
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  className="h-10 w-full rounded-md bg-field pl-8 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-xs"
                />
              </div>
              </ToolbarField>
            }
            defaultDensity="compact"
            rowsGrowWithContent
            defaultFrozenColumns={["name"]}
            defaultSort={[{ field: "created_at", dir: "desc" }]}
            dictionary={tr}
            emptyState={
              <span className="text-sm text-muted-foreground">
                {search ? t.users_empty_no_results : t.users_empty_no_users}
              </span>
            }
            rowId={(user) => user.id}
            activeRowId={editUser?.id ?? null}
            onRowClick={openEdit}
            rowActions={(user) => {
              const actions = actionsFor(user);
              return (
                <>
                  {actions.isLocked || actions.isLoginPaused ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="size-10 min-h-10 min-w-10 rounded-full text-muted-foreground hover:bg-amber-50 hover:text-amber-700 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                      disabled={unlockingUserId === user.id || !actions.canUnlock}
                      onClick={() => void unlockUser(user)}
                      aria-label={t.users_unlock}
                      title={t.users_unlock}
                    >
                      <Unlock className="size-4 lg:pointer-fine:size-3.5" />
                    </Button>
                  ) : null}
                  {user.active_sessions > 0 ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="size-10 min-h-10 min-w-10 rounded-full text-muted-foreground hover:bg-amber-50 hover:text-amber-700 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                      disabled={revokingUserId === user.id || !actions.canRevokeSessions}
                      onClick={() => setConfirmRevokeSessions(user)}
                      aria-label={t.users_revoke_sessions}
                      title={t.users_revoke_sessions}
                    >
                      <LogOut className="size-4 lg:pointer-fine:size-3.5" />
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className="size-10 min-h-10 min-w-10 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                    disabled={!actions.canEdit}
                    onClick={() => openEdit(user)}
                    aria-label={t.patients_edit}
                    title={actions.canEdit ? t.patients_edit : t.users_ceo_managed_by_ceo_only}
                  >
                    <Pencil className="size-4 lg:pointer-fine:size-3.5" />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className={cn(
                      "size-10 min-h-10 min-w-10 rounded-full text-muted-foreground pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7",
                      user.is_active
                        ? "hover:bg-rose-50 hover:text-rose-600"
                        : "hover:bg-emerald-50 hover:text-emerald-700",
                    )}
                    disabled={
                      togglingActiveUserId === user.id ||
                      (user.is_active ? !actions.canDeactivate : !actions.canActivate)
                    }
                    onClick={() => requestToggleActive(user)}
                    aria-label={user.is_active ? t.users_deactivate : t.users_activate}
                    title={user.is_active ? t.users_deactivate : t.users_activate}
                  >
                    {user.is_active ? (
                      <UserRoundX className="size-4 lg:pointer-fine:size-3.5" />
                    ) : (
                      <UserRoundCheck className="size-4 lg:pointer-fine:size-3.5" />
                    )}
                  </Button>
                </>
              );
            }}
            rowActionsWidth={148}
            tableClassName="md:min-h-[420px]"
            footer={({ filteredCount, totalCount }) => (
              <span className="tabular-nums">
                {filteredCount === totalCount
                  ? `${totalCount}`
                  : `${filteredCount} / ${totalCount}`}{" "}
                {t.users_title.toLowerCase()}
              </span>
            )}
          />
        </AdminTableCard>
      ) : null}

      <DirtyDismissConfirmDialog
        open={confirmPasswordReset}
        title={t.users_reset_password}
        message={t.users_password_reset_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_reset_button}
        confirmDisabled={euSaving}
        onCancel={() => setConfirmPasswordReset(false)}
        onConfirm={() => void resetPassword()}
      />
      <DirtyDismissConfirmDialog
        open={confirmGenerateReset}
        title={t.users_generate_one_time_password}
        message={t.users_generate_one_time_password_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_generate_one_time_password}
        confirmDisabled={euSaving}
        onCancel={() => setConfirmGenerateReset(false)}
        onConfirm={() => void generateOneTimeResetPassword()}
      />
      <DirtyDismissConfirmDialog
        open={confirmTotpReset}
        title={t.uiText.twofactor_admin_reset}
        message={t.uiText.twofactor_admin_reset_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.uiText.twofactor_admin_reset}
        confirmDisabled={euSaving}
        onCancel={() => setAdminUsersField("confirmTotpReset", false)}
        onConfirm={resetTotp}
      />
      <DirtyDismissConfirmDialog
        open={confirmRevokeSessions !== null}
        title={t.users_revoke_sessions}
        message={t.users_revoke_sessions_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_revoke_sessions}
        confirmDisabled={revokingUserId !== null}
        onCancel={() => setConfirmRevokeSessions(null)}
        onConfirm={() => confirmRevokeSessions && void revokeSessions(confirmRevokeSessions)}
      />
      <DirtyDismissConfirmDialog
        open={confirmDeactivate !== null}
        title={t.users_deactivate_confirm_title}
        message={
          confirmDeactivate
            ? `${confirmDeactivate.name} · ${confirmDeactivate.email}. ${t.users_deactivate_confirm}`
            : t.users_deactivate_confirm
        }
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_deactivate}
        destructive
        confirmDisabled={togglingActiveUserId !== null}
        onCancel={() => setConfirmDeactivate(null)}
        onConfirm={() => confirmDeactivate && void toggleActive(confirmDeactivate)}
      />
    </div>
  );
}

export function AdminUsersPage(...args: Parameters<typeof useAdminUsersPageContent>) {
  return useAdminUsersPageContent(...args);
}
