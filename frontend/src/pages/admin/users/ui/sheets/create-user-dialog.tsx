import type { FormEvent } from "react";
import { Eye, EyeOff, KeyRound, UserRoundCheck, UserRoundPlus } from "lucide-react";

import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetActionsFooter, SheetFormFooter } from "@/components/admin-page-patterns";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Banner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { AdminUserRoleKey } from "@/pages/admin-users.helpers";

import type { CreatedUserSummary, PasswordMode } from "../../model/users-model";
import { OneTimePasswordReveal } from "../shared/one-time-password-reveal";

const FIELD_LABEL_CLASS = "text-[11.5px] font-medium text-muted-foreground leading-tight";

export interface CreateUserDialogProps {
  open: boolean;
  dirty: boolean;
  creating: boolean;
  createError: string | null;
  createdUser: CreatedUserSummary | null;
  newName: string;
  newEmail: string;
  newRole: string;
  newPasswordMode: PasswordMode;
  newPassword: string;
  newPasswordConfirm: string;
  newPasswordVisible: boolean;
  newPasswordError: string | null;
  newPasswordMismatch: boolean;
  assignableRoles: AdminUserRoleKey[];
  roleLabel: (role: string) => string;
  onOpenChange: (open: boolean) => void;
  onClose: () => void;
  onSubmit: (event: FormEvent) => void;
  onNewNameChange: (value: string) => void;
  onNewEmailChange: (value: string) => void;
  onNewRoleChange: (value: string) => void;
  onNewPasswordModeChange: (mode: PasswordMode) => void;
  onNewPasswordChange: (value: string) => void;
  onNewPasswordConfirmChange: (value: string) => void;
  onToggleNewPasswordVisible: () => void;
  onGenerateNewPassword: () => void;
}

export function CreateUserDialog({
  open,
  dirty,
  creating,
  createError,
  createdUser,
  newName,
  newEmail,
  newRole,
  newPasswordMode,
  newPassword,
  newPasswordConfirm,
  newPasswordVisible,
  newPasswordError,
  newPasswordMismatch,
  assignableRoles,
  roleLabel,
  onOpenChange,
  onClose,
  onSubmit,
  onNewNameChange,
  onNewEmailChange,
  onNewRoleChange,
  onNewPasswordModeChange,
  onNewPasswordChange,
  onNewPasswordConfirmChange,
  onToggleNewPasswordVisible,
  onGenerateNewPassword,
}: CreateUserDialogProps) {
  const { lang, t } = useLang();
  const manualPassword = newPasswordMode === "manual";

  return (
    <Dialog open={open} onOpenChange={onOpenChange} dirty={dirty}>
      {createdUser ? (
        <AdminDialogScaffold
          icon={UserRoundCheck}
          title={t.users_created_title}
          description={`${createdUser.name} · ${createdUser.email}`}
          footer={
            <SheetActionsFooter>
              <Button
                type="button"
                className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                onClick={onClose}
              >
                {t.users_done}
              </Button>
            </SheetActionsFooter>
          }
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
          onSubmit={onSubmit}
          title={t.users_create_title}
          footer={
            <SheetFormFooter
              cancelLabel={t.users_cancel}
              submitLabel={t.users_create_btn}
              submittingLabel={t.users_creating}
              submitting={creating}
              submitDisabled={Boolean(newPasswordError || newPasswordMismatch)}
              onCancel={onClose}
            />
          }
        >
          {createError ? <Banner tone="error">{createError}</Banner> : null}
          <AdminFormSection icon={UserRoundPlus} title={t.users_person_section}>
            <div className="grid gap-4 sm:grid-cols-2">
              <div className="space-y-1.5">
                <Label className={FIELD_LABEL_CLASS}>{t.users_name}</Label>
                <Input
                  required
                  placeholder={t.users_name_placeholder}
                  value={newName}
                  onChange={(e) => onNewNameChange(e.target.value)}
                  className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                />
              </div>
              <div className="space-y-1.5">
                <Label className={FIELD_LABEL_CLASS}>{t.users_email}</Label>
                <Input
                  type="email"
                  required
                  placeholder={t.users_email_placeholder}
                  value={newEmail}
                  onChange={(e) => onNewEmailChange(e.target.value)}
                  className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                />
                <EmailDomainWarning email={newEmail} lang={lang} />
              </div>
            </div>
            <div className="space-y-1.5">
              <Label className={FIELD_LABEL_CLASS}>{t.users_role}</Label>
              <NativeComboboxSelect
                value={newRole}
                aria-label={t.users_role}
                hidePlaceholderOption
                aria-invalid={createError === t.users_role_required || undefined}
                onChange={(event) => onNewRoleChange(event.target.value ?? "")}
                className="h-9 w-full rounded-lg bg-field"
              >
                <option value="">{t.users_role_choose}</option>
                {assignableRoles.map((key) => (
                  <option key={key} value={key}>
                    {roleLabel(key)}
                  </option>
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
                  onClick={() => onNewPasswordModeChange(mode)}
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
                    <Label className={FIELD_LABEL_CLASS}>{t.users_password}</Label>
                    <div className="relative">
                      <Input
                        type={newPasswordVisible ? "text" : "password"}
                        required
                        minLength={8}
                        maxLength={256}
                        aria-describedby="new-user-password-policy"
                        value={newPassword}
                        onChange={(e) => onNewPasswordChange(e.target.value)}
                        className={cn(
                          "h-10 rounded-lg bg-field pr-11 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:pr-9 lg:pointer-fine:text-sm",
                          newPasswordError && "border-rose-400 ring-2 ring-rose-100",
                        )}
                      />
                      <button
                        type="button"
                        className="absolute right-0.5 top-1/2 inline-flex size-9 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:right-1.5 lg:pointer-fine:size-7"
                        aria-label={
                          newPasswordVisible ? t.login_hide_password : t.login_show_password
                        }
                        onClick={onToggleNewPasswordVisible}
                      >
                        {newPasswordVisible ? (
                          <EyeOff className="size-4" />
                        ) : (
                          <Eye className="size-4" />
                        )}
                      </button>
                    </div>
                    <p id="new-user-password-policy" className="text-xs text-muted-foreground">
                      {t.users_password_policy_hint}
                    </p>
                    {newPasswordError ? (
                      <p className="text-xs text-rose-600">{newPasswordError}</p>
                    ) : null}
                  </div>
                  <div className="space-y-1.5">
                    <Label className={FIELD_LABEL_CLASS}>{t.users_confirm_password}</Label>
                    <Input
                      type={newPasswordVisible ? "text" : "password"}
                      required
                      minLength={8}
                      maxLength={256}
                      placeholder={t.users_confirm_password}
                      value={newPasswordConfirm}
                      onChange={(e) => onNewPasswordConfirmChange(e.target.value)}
                      className={cn(
                        "h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm",
                        newPasswordMismatch && "border-rose-400 ring-2 ring-rose-100",
                      )}
                    />
                    {newPasswordMismatch ? (
                      <p className="text-xs text-rose-600">{t.users_password_mismatch}</p>
                    ) : null}
                  </div>
                </div>
                <div className="flex justify-end">
                  <Button
                    type="button"
                    variant="outline"
                    className="h-9 rounded-lg px-3.5"
                    disabled={creating}
                    onClick={onGenerateNewPassword}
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
  );
}
