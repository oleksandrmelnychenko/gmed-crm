import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";
import { KeyRound, LogOut, Plus, RefreshCw, UserRoundPlus, UserRoundX } from "lucide-react";

import { AdminGuideButton, GuideSection } from "@/components/admin-guide";
import { knownNoMailEmailError } from "@/components/email-domain-warning";
import { Banner, PageHeader, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { useSheetDirtyGuard } from "@/hooks/use-sheet-dirty-guard";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { formatUnknownValue, useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  createAdminUser,
  fetchAdminUsers,
  resetAdminUserPassword,
  resetUserTotp,
  revokeAdminUserSessions,
  setAdminUserActive,
  unlockAdminUser,
  updateAdminUser,
} from "@/pages/admin/data/admin-api";
import {
  canSaveAdminUserEdit,
  describeAdminUserError,
  generateAdminPassword,
  getAdminUserActions,
  getAssignableAdminUserRoles,
  getOptionalAdminPasswordError,
  getRequiredAdminPasswordError,
  isPasswordConfirmationMismatch,
} from "@/pages/admin-users.helpers";
import { knownTwoFactorError } from "@/pages/two-factor-errors";

import {
  ADMIN_USER_REALTIME_EVENTS,
  INITIAL_CREATE_FIELDS,
  INITIAL_EDIT_FIELDS,
  adminUsersReducer,
  createAdminUsersFieldPatch,
  createInitialAdminUsersState,
  filterAdminUsers,
  type AdminUser,
  type AdminUsersState,
  type DeactivationReport,
  type PasswordMode,
  type ResetPasswordResult,
} from "./model/users-model";
import { DeactivationReportBanner } from "./ui/sections/deactivation-report-banner";
import { UsersTableSection } from "./ui/sections/users-table-section";

const LazyCreateUserDialog = lazy(async () => {
  const mod = await import("./ui/sheets/create-user-dialog");
  return { default: mod.CreateUserDialog };
});

const LazyEditUserDialog = lazy(async () => {
  const mod = await import("./ui/sheets/edit-user-dialog");
  return { default: mod.EditUserDialog };
});

const LazyUserConfirmDialogs = lazy(async () => {
  const mod = await import("./ui/sheets/user-confirm-dialogs");
  return { default: mod.UserConfirmDialogs };
});

function useAdminUsersPageContent() {
  const { lang, t } = useLang();
  const tr = t as unknown as Record<string, string>;

  const [adminUsersState, dispatchAdminUsersState] = useReducer(
    adminUsersReducer,
    undefined,
    createInitialAdminUsersState,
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

  const setUsers = (value: SetStateAction<AdminUser[]>) => setAdminUsersField("users", value);
  const setLoading = (value: SetStateAction<boolean>) => setAdminUsersField("loading", value);
  const setError = (value: SetStateAction<string | null>) => setAdminUsersField("error", value);
  const [deactivationReport, setDeactivationReport] = useState<DeactivationReport | null>(null);
  const [confirmDeactivate, setConfirmDeactivate] = useState<AdminUser | null>(null);
  const [togglingActiveUserId, setTogglingActiveUserId] = useState<string | null>(null);
  const setSearch = (value: SetStateAction<string>) => setAdminUsersField("search", value);
  const setShowCreate = (value: SetStateAction<boolean>) => setAdminUsersField("showCreate", value);
  const setCreating = (value: SetStateAction<boolean>) => setAdminUsersField("creating", value);
  const setCreateError = (value: SetStateAction<string | null>) =>
    setAdminUsersField("createError", value);
  const setNewName = (value: SetStateAction<string>) => setAdminUsersField("newName", value);
  const setNewEmail = (value: SetStateAction<string>) => setAdminUsersField("newEmail", value);
  const setNewPasswordMode = (value: SetStateAction<PasswordMode>) =>
    setAdminUsersField("newPasswordMode", value);
  const setNewPassword = (value: SetStateAction<string>) =>
    setAdminUsersField("newPassword", value);
  const setNewPasswordConfirm = (value: SetStateAction<string>) =>
    setAdminUsersField("newPasswordConfirm", value);
  const setNewPasswordVisible = (value: SetStateAction<boolean>) =>
    setAdminUsersField("newPasswordVisible", value);
  const setNewRole = (value: SetStateAction<string>) => setAdminUsersField("newRole", value);
  const setEditError = (value: SetStateAction<string | null>) =>
    setAdminUsersField("editError", value);
  const setEditNotice = (value: SetStateAction<string | null>) =>
    setAdminUsersField("editNotice", value);
  const setEuName = (value: SetStateAction<string>) => setAdminUsersField("euName", value);
  const setEuEmail = (value: SetStateAction<string>) => setAdminUsersField("euEmail", value);
  const setEuRole = (value: SetStateAction<string>) => setAdminUsersField("euRole", value);
  const setEuPassword = (value: SetStateAction<string>) => setAdminUsersField("euPassword", value);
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
  const setConfirmRevokeSessions = (value: SetStateAction<AdminUser | null>) =>
    setAdminUsersField("confirmRevokeSessions", value);
  const setUnlockingUserId = (value: SetStateAction<string | null>) =>
    setAdminUsersField("unlockingUserId", value);
  const setRevokingUserId = (value: SetStateAction<string | null>) =>
    setAdminUsersField("revokingUserId", value);
  const setEuSaving = (value: SetStateAction<boolean>) => setAdminUsersField("euSaving", value);

  const roleLabel = useCallback(
    (role: string) => tr[`role_${role}`] ?? formatUnknownValue(role, t),
    [t, tr],
  );
  const { user: currentUser } = useAuth();
  const canManageCeo = hasCapability(currentUser, "users.manage_ceo");
  const canManagePortalAccounts =
    hasCapability(currentUser, "users.manage") && hasCapability(currentUser, "patients.edit");
  const currentUserId = currentUser?.id ?? null;
  const actionsFor = useCallback(
    (u: AdminUser) =>
      getAdminUserActions(u, { canManageCeo, canManagePortalAccounts, currentUserId }),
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
    manualPassword && newPassword ? getRequiredAdminPasswordError(newPassword, t) : null;
  const newPasswordMismatch =
    manualPassword && isPasswordConfirmationMismatch(newPassword, newPasswordConfirm);
  const euPasswordError = getOptionalAdminPasswordError(euPassword, t);
  const euPasswordMismatch = isPasswordConfirmationMismatch(euPassword, euPasswordConfirm);
  const euPasswordConfirmed = euPassword.length > 0 && euPassword === euPasswordConfirm;
  const editProfileDirty = Boolean(
    editUser &&
      (euName !== editUser.name || euEmail !== editUser.email || euRole !== editUser.role),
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
      const data = await fetchAdminUsers<AdminUser>();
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

  const filtered = useMemo(
    () => filterAdminUsers(users, search, roleLabel),
    [users, search, roleLabel],
  );
  const [tableFilteredCount, setTableFilteredCount] = useState<number | null>(null);

  const closeCreateSheet = useCallback(() => {
    dispatchAdminUsersState({ ...INITIAL_CREATE_FIELDS });
  }, []);

  const closeEditSheet = useCallback(() => {
    dispatchAdminUsersState({ ...INITIAL_EDIT_FIELDS });
  }, []);

  const onSubmitCreate = async (ev: FormEvent) => {
    ev.preventDefault();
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
      const created = await createAdminUser<AdminUser>({
        email: newEmail,
        name: newName.trim(),
        role: newRole,
        ...(manualPassword ? { password: newPassword } : {}),
      });
      clearApiCache("/users");
      if (created.one_time_password) {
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

  const openEdit = (u: AdminUser) => {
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

  const createDirty =
    createdUser === null &&
    (newName.trim().length > 0 ||
      newEmail.trim().length > 0 ||
      newPassword.length > 0 ||
      newPasswordConfirm.length > 0 ||
      newRole !== "");

  const editDirty = editProfileDirty || euPassword.length > 0 || euPasswordConfirm.length > 0;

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
    const passwordDirty = euPassword.length > 0 || euPasswordConfirm.length > 0;
    if (euEmail !== editUser.email && !isValidEmailAddress(euEmail)) {
      setEditError(t.login_error_email_invalid);
      return;
    }
    const euEmailNoMail =
      euEmail !== editUser.email ? knownNoMailEmailError(euEmail, lang) : null;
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
      const result = (await resetAdminUserPassword(editUser.id, {
        generate: true,
      })) as ResetPasswordResult;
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

  const unlockUser = async (user: AdminUser) => {
    setUnlockingUserId(user.id);
    setError(null);
    try {
      await unlockAdminUser(user.id);
      clearApiCache("/users");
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

  const revokeSessions = async (user: AdminUser) => {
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
            current.editUser?.id === user.id
              ? { ...current.editUser, active_sessions: 0 }
              : current.editUser,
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

  const toggleActive = async (user: AdminUser) => {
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

  const requestToggleActive = (user: AdminUser) => {
    if (user.is_active) {
      setConfirmDeactivate(user);
      return;
    }
    void toggleActive(user);
  };

  const resetTotp = () => {
    if (!editUser) return;
    const target = editUser;
    setEditError(null);
    setEditNotice(null);
    setAdminUsersField("euSaving", true);
    resetUserTotp(target.id)
      .then(() => {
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
        const described = describeError(e, target.role);
        const raw = e instanceof Error ? e.message : "";
        setEditError(described === raw ? (knownTwoFactorError(e, t) ?? described) : described);
      })
      .finally(() => setAdminUsersField("euSaving", false));
  };

  const anyConfirmOpen =
    confirmPasswordReset ||
    confirmGenerateReset ||
    confirmTotpReset ||
    confirmRevokeSessions !== null ||
    confirmDeactivate !== null;

  return (
    <div className="space-y-3">
      <PageHeader
        title={t.users_title}
        description={t.users_subtitle}
        actions={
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
        }
      />

      {showCreate ? (
        <Suspense fallback={null}>
          <LazyCreateUserDialog
            open={showCreate}
            dirty={createDirty}
            creating={creating}
            createError={createError}
            createdUser={createdUser}
            newName={newName}
            newEmail={newEmail}
            newRole={newRole}
            newPasswordMode={newPasswordMode}
            newPassword={newPassword}
            newPasswordConfirm={newPasswordConfirm}
            newPasswordVisible={newPasswordVisible}
            newPasswordError={newPasswordError}
            newPasswordMismatch={newPasswordMismatch}
            assignableRoles={assignableRoles}
            roleLabel={roleLabel}
            onOpenChange={handleCreateSheetOpenChange}
            onClose={closeCreateSheet}
            onSubmit={onSubmitCreate}
            onNewNameChange={setNewName}
            onNewEmailChange={setNewEmail}
            onNewRoleChange={setNewRole}
            onNewPasswordModeChange={(mode) => {
              setNewPasswordMode(mode);
              setCreateError(null);
            }}
            onNewPasswordChange={(value) => {
              setNewPassword(value);
              setCreateError(null);
            }}
            onNewPasswordConfirmChange={(value) => {
              setNewPasswordConfirm(value);
              setCreateError(null);
            }}
            onToggleNewPasswordVisible={() => setNewPasswordVisible((visible) => !visible)}
            onGenerateNewPassword={generateNewPassword}
          />
        </Suspense>
      ) : null}

      {editUser !== null && editActions !== null ? (
        <Suspense fallback={null}>
          <LazyEditUserDialog
            open={editUser !== null}
            dirty={editDirty}
            editUser={editUser}
            editActions={editActions}
            editError={editError}
            editNotice={editNotice}
            passwordResetSuccess={passwordResetSuccess}
            generatedResetPassword={generatedResetPassword}
            euName={euName}
            euEmail={euEmail}
            euRole={euRole}
            euPassword={euPassword}
            euPasswordConfirm={euPasswordConfirm}
            euPasswordVisible={euPasswordVisible}
            euPasswordError={euPasswordError}
            euPasswordMismatch={euPasswordMismatch}
            euPasswordConfirmed={euPasswordConfirmed}
            euSaving={euSaving}
            editCanSave={editCanSave}
            unlockingUserId={unlockingUserId}
            revokingUserId={revokingUserId}
            editAssignableRoles={editAssignableRoles}
            roleLabel={roleLabel}
            onOpenChange={handleEditSheetOpenChange}
            onClose={closeEditSheet}
            onSave={() => void saveUser()}
            onEuNameChange={setEuName}
            onEuEmailChange={setEuEmail}
            onEuRoleChange={setEuRole}
            onEuPasswordChange={(value) => {
              setEuPassword(value);
              setEditError(null);
              setPasswordResetSuccess(false);
            }}
            onEuPasswordConfirmChange={(value) => {
              setEuPasswordConfirm(value);
              setEditError(null);
              setPasswordResetSuccess(false);
            }}
            onToggleEuPasswordVisible={() => setEuPasswordVisible((visible) => !visible)}
            onUnlockUser={(user) => void unlockUser(user)}
            onRequestRevokeSessions={setConfirmRevokeSessions}
            onRequestTotpReset={() => setAdminUsersField("confirmTotpReset", true)}
            onRequestGenerateReset={() => setConfirmGenerateReset(true)}
            onGeneratePassword={generatePassword}
            onRequestPasswordReset={() => setConfirmPasswordReset(true)}
          />
        </Suspense>
      ) : null}

      {loading ? <TabLoader /> : null}
      {!loading && error ? <Banner tone="error">{error}</Banner> : null}
      {deactivationReport ? (
        <DeactivationReportBanner report={deactivationReport} lang={lang} />
      ) : null}

      {!loading && !error ? (
        <UsersTableSection
          filtered={filtered}
          tableFilteredCount={tableFilteredCount}
          search={search}
          editUserId={editUser?.id ?? null}
          unlockingUserId={unlockingUserId}
          revokingUserId={revokingUserId}
          togglingActiveUserId={togglingActiveUserId}
          roleLabel={roleLabel}
          actionsFor={actionsFor}
          onSearchChange={setSearch}
          onFilteredCountChange={setTableFilteredCount}
          onOpenEdit={openEdit}
          onUnlockUser={(user) => void unlockUser(user)}
          onRequestRevokeSessions={setConfirmRevokeSessions}
          onRequestToggleActive={requestToggleActive}
        />
      ) : null}

      {anyConfirmOpen ? (
        <Suspense fallback={null}>
          <LazyUserConfirmDialogs
            confirmPasswordReset={confirmPasswordReset}
            confirmGenerateReset={confirmGenerateReset}
            confirmTotpReset={confirmTotpReset}
            confirmRevokeSessions={confirmRevokeSessions}
            confirmDeactivate={confirmDeactivate}
            euSaving={euSaving}
            revokingUserId={revokingUserId}
            togglingActiveUserId={togglingActiveUserId}
            onCancelPasswordReset={() => setConfirmPasswordReset(false)}
            onConfirmPasswordReset={() => void resetPassword()}
            onCancelGenerateReset={() => setConfirmGenerateReset(false)}
            onConfirmGenerateReset={() => void generateOneTimeResetPassword()}
            onCancelTotpReset={() => setAdminUsersField("confirmTotpReset", false)}
            onConfirmTotpReset={resetTotp}
            onCancelRevokeSessions={() => setConfirmRevokeSessions(null)}
            onConfirmRevokeSessions={(user) => void revokeSessions(user)}
            onCancelDeactivate={() => setConfirmDeactivate(null)}
            onConfirmDeactivate={(user) => void toggleActive(user)}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export function AdminUsersPage(...args: Parameters<typeof useAdminUsersPageContent>) {
  return useAdminUsersPageContent(...args);
}
