import {
  ContactRound,
  Eye,
  EyeOff,
  Fingerprint,
  KeyRound,
  LogOut,
  Monitor,
  Unlock,
  UserRoundPen,
} from "lucide-react";

import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Banner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  isAdminUserLocked,
  isAdminUserLoginPaused,
  type AdminUserRoleKey,
} from "@/pages/admin-users.helpers";

import { formatUserDateTime, type AdminUser } from "../../model/users-model";
import type { AdminUserActions } from "../sections/users-table-section";
import { OneTimePasswordReveal } from "../shared/one-time-password-reveal";

const FIELD_LABEL_CLASS = "text-[11.5px] font-medium text-muted-foreground leading-tight";

export interface EditUserDialogProps {
  open: boolean;
  dirty: boolean;
  editUser: AdminUser;
  editActions: AdminUserActions;
  editError: string | null;
  editNotice: string | null;
  passwordResetSuccess: boolean;
  generatedResetPassword: string | null;
  euName: string;
  euEmail: string;
  euRole: string;
  euPassword: string;
  euPasswordConfirm: string;
  euPasswordVisible: boolean;
  euPasswordError: string | null;
  euPasswordMismatch: boolean;
  euPasswordConfirmed: boolean;
  euSaving: boolean;
  editCanSave: boolean;
  unlockingUserId: string | null;
  revokingUserId: string | null;
  editAssignableRoles: AdminUserRoleKey[];
  roleLabel: (role: string) => string;
  onOpenChange: (open: boolean) => void;
  onClose: () => void;
  onSave: () => void;
  onEuNameChange: (value: string) => void;
  onEuEmailChange: (value: string) => void;
  onEuRoleChange: (value: string) => void;
  onEuPasswordChange: (value: string) => void;
  onEuPasswordConfirmChange: (value: string) => void;
  onToggleEuPasswordVisible: () => void;
  onUnlockUser: (user: AdminUser) => void;
  onRequestRevokeSessions: (user: AdminUser) => void;
  onRequestTotpReset: () => void;
  onRequestGenerateReset: () => void;
  onGeneratePassword: () => void;
  onRequestPasswordReset: () => void;
}

export function EditUserDialog({
  open,
  dirty,
  editUser,
  editActions,
  editError,
  editNotice,
  passwordResetSuccess,
  generatedResetPassword,
  euName,
  euEmail,
  euRole,
  euPassword,
  euPasswordConfirm,
  euPasswordVisible,
  euPasswordError,
  euPasswordMismatch,
  euPasswordConfirmed,
  euSaving,
  editCanSave,
  unlockingUserId,
  revokingUserId,
  editAssignableRoles,
  roleLabel,
  onOpenChange,
  onClose,
  onSave,
  onEuNameChange,
  onEuEmailChange,
  onEuRoleChange,
  onEuPasswordChange,
  onEuPasswordConfirmChange,
  onToggleEuPasswordVisible,
  onUnlockUser,
  onRequestRevokeSessions,
  onRequestTotpReset,
  onRequestGenerateReset,
  onGeneratePassword,
  onRequestPasswordReset,
}: EditUserDialogProps) {
  const { lang, t } = useLang();

  return (
    <Dialog open={open} onOpenChange={onOpenChange} dirty={dirty}>
      <AdminDialogScaffold
        icon={UserRoundPen}
        title={`${t.patients_edit} - ${editUser.name}`}
        description={editUser.email}
        footer={
          <SheetFormFooter
            cancelLabel={t.common_cancel}
            submitLabel={t.common_save}
            submitting={euSaving}
            submitDisabled={!editCanSave}
            onCancel={onClose}
            onSubmit={onSave}
          />
        }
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
              <Label className={FIELD_LABEL_CLASS}>{t.users_name}</Label>
              <Input
                value={euName}
                onChange={(e) => onEuNameChange(e.target.value)}
                className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
              />
            </div>
            <div className="space-y-1.5">
              <Label className={FIELD_LABEL_CLASS}>{t.users_email}</Label>
              <Input
                type="email"
                value={euEmail}
                onChange={(e) => onEuEmailChange(e.target.value)}
                className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
              />
              <EmailDomainWarning email={euEmail} lang={lang} />
            </div>
          </div>
          <div className="space-y-1.5">
            <Label className={FIELD_LABEL_CLASS}>{t.users_role}</Label>
            <NativeComboboxSelect
              value={euRole}
              aria-label={t.users_role}
              disabled={editUser.role === "patient"}
              onChange={(event) => onEuRoleChange(event.target.value ?? "")}
              className="h-9 w-full rounded-lg bg-field"
            >
              {editAssignableRoles.map((key) => (
                <option key={key} value={key}>
                  {roleLabel(key)}
                </option>
              ))}
            </NativeComboboxSelect>
          </div>
        </AdminFormSection>
        <AdminFormSection icon={Monitor} title={t.users_sessions}>
          <dl className="grid grid-cols-1 gap-x-4 gap-y-2 text-xs sm:grid-cols-2">
            <dt className="text-muted-foreground">{t.users_last_login}</dt>
            <dd className="min-w-0 break-words tabular-nums text-foreground">
              {editUser.last_login_at
                ? formatUserDateTime(editUser.last_login_at)
                : t.users_never_logged_in}
            </dd>
            <dt className="text-muted-foreground">{t.users_sessions}</dt>
            <dd className="min-w-0 tabular-nums text-foreground">{editUser.active_sessions}</dd>
            <dt className="text-muted-foreground">{t.users_totp}</dt>
            <dd className="min-w-0 text-foreground">
              {editUser.totp_enrolled ? t.users_totp_enrolled : t.users_totp_missing}
            </dd>
            {editUser.locked_until && isAdminUserLocked(editUser) ? (
              <>
                <dt className="text-muted-foreground">{t.users_locked_until}</dt>
                <dd className="tabular-nums text-red-700">
                  {formatUserDateTime(editUser.locked_until)}
                </dd>
              </>
            ) : null}
            {editUser.login_paused_until && isAdminUserLoginPaused(editUser) ? (
              <>
                <dt className="text-muted-foreground">{t.users_login_paused_until}</dt>
                <dd className="tabular-nums text-amber-800" data-testid="login-paused-until">
                  {formatUserDateTime(editUser.login_paused_until)}
                </dd>
              </>
            ) : null}
            {editUser.failed_login_attempts > 0 ? (
              <>
                <dt className="text-muted-foreground">{t.users_failed_logins}</dt>
                <dd className="tabular-nums text-foreground">{editUser.failed_login_attempts}</dd>
              </>
            ) : null}
          </dl>
          <div className="flex flex-wrap justify-end gap-2">
            {editActions.canUnlock ? (
              <Button
                type="button"
                variant="outline"
                className="h-9 gap-1.5 rounded-lg px-3.5"
                disabled={euSaving || unlockingUserId === editUser.id}
                onClick={() => onUnlockUser(editUser)}
              >
                <Unlock className="size-3.5" />
                {t.users_unlock}
              </Button>
            ) : null}
            <Button
              type="button"
              variant="outline"
              className="h-9 gap-1.5 rounded-lg px-3.5"
              disabled={euSaving || !editActions.canRevokeSessions || revokingUserId === editUser.id}
              onClick={() => onRequestRevokeSessions(editUser)}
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
            disabled={euSaving || !editActions.canResetTotp || !editUser.totp_enrolled}
            onClick={onRequestTotpReset}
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
              onClick={onRequestGenerateReset}
            >
              <KeyRound className="size-3.5" />
              {t.users_generate_one_time_password}
            </Button>
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <Label className={FIELD_LABEL_CLASS}>{t.users_password}</Label>
              <div className="relative">
                <Input
                  type={euPasswordVisible ? "text" : "password"}
                  minLength={8}
                  maxLength={256}
                  aria-describedby="edit-user-password-policy"
                  value={euPassword}
                  onChange={(e) => onEuPasswordChange(e.target.value)}
                  className={cn(
                    "h-10 rounded-lg bg-field pr-11 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:pr-9 lg:pointer-fine:text-sm",
                    euPasswordError && "border-rose-400 ring-2 ring-rose-100",
                  )}
                />
                <button
                  type="button"
                  className="absolute right-0.5 top-1/2 inline-flex size-9 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:right-1.5 lg:pointer-fine:size-7"
                  aria-label={euPasswordVisible ? t.login_hide_password : t.login_show_password}
                  onClick={onToggleEuPasswordVisible}
                >
                  {euPasswordVisible ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                </button>
              </div>
              <p id="edit-user-password-policy" className="text-xs text-muted-foreground">
                {t.users_password_policy_hint}
              </p>
              {euPasswordError ? <p className="text-xs text-rose-600">{euPasswordError}</p> : null}
            </div>
            <div className="space-y-1.5">
              <Label className={FIELD_LABEL_CLASS}>{t.users_confirm_password}</Label>
              <Input
                type={euPasswordVisible ? "text" : "password"}
                minLength={8}
                maxLength={256}
                placeholder={t.users_confirm_password}
                value={euPasswordConfirm}
                onChange={(event) => onEuPasswordConfirmChange(event.target.value)}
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
              onClick={onGeneratePassword}
            >
              {t.users_generate_password}
            </Button>
            <Button
              type="button"
              variant="outline"
              className="h-9 rounded-lg px-3.5"
              disabled={Boolean(euPasswordError) || !euPasswordConfirmed || euSaving}
              onClick={onRequestPasswordReset}
            >
              {t.users_reset_button}
            </Button>
          </div>
        </AdminFormSection>
      </AdminDialogScaffold>
    </Dialog>
  );
}
