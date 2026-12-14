import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { useLang } from "@/lib/i18n";

import type { AdminUser } from "../../model/users-model";

export interface UserConfirmDialogsProps {
  confirmPasswordReset: boolean;
  confirmGenerateReset: boolean;
  confirmTotpReset: boolean;
  confirmRevokeSessions: AdminUser | null;
  confirmDeactivate: AdminUser | null;
  euSaving: boolean;
  revokingUserId: string | null;
  togglingActiveUserId: string | null;
  onCancelPasswordReset: () => void;
  onConfirmPasswordReset: () => void;
  onCancelGenerateReset: () => void;
  onConfirmGenerateReset: () => void;
  onCancelTotpReset: () => void;
  onConfirmTotpReset: () => void;
  onCancelRevokeSessions: () => void;
  onConfirmRevokeSessions: (user: AdminUser) => void;
  onCancelDeactivate: () => void;
  onConfirmDeactivate: (user: AdminUser) => void;
}

export function UserConfirmDialogs({
  confirmPasswordReset,
  confirmGenerateReset,
  confirmTotpReset,
  confirmRevokeSessions,
  confirmDeactivate,
  euSaving,
  revokingUserId,
  togglingActiveUserId,
  onCancelPasswordReset,
  onConfirmPasswordReset,
  onCancelGenerateReset,
  onConfirmGenerateReset,
  onCancelTotpReset,
  onConfirmTotpReset,
  onCancelRevokeSessions,
  onConfirmRevokeSessions,
  onCancelDeactivate,
  onConfirmDeactivate,
}: UserConfirmDialogsProps) {
  const { t } = useLang();

  return (
    <>
      <DirtyDismissConfirmDialog
        open={confirmPasswordReset}
        title={t.users_reset_password}
        message={t.users_password_reset_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_reset_button}
        confirmDisabled={euSaving}
        onCancel={onCancelPasswordReset}
        onConfirm={onConfirmPasswordReset}
      />
      <DirtyDismissConfirmDialog
        open={confirmGenerateReset}
        title={t.users_generate_one_time_password}
        message={t.users_generate_one_time_password_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_generate_one_time_password}
        confirmDisabled={euSaving}
        onCancel={onCancelGenerateReset}
        onConfirm={onConfirmGenerateReset}
      />
      <DirtyDismissConfirmDialog
        open={confirmTotpReset}
        title={t.uiText.twofactor_admin_reset}
        message={t.uiText.twofactor_admin_reset_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.uiText.twofactor_admin_reset}
        confirmDisabled={euSaving}
        onCancel={onCancelTotpReset}
        onConfirm={onConfirmTotpReset}
      />
      <DirtyDismissConfirmDialog
        open={confirmRevokeSessions !== null}
        title={t.users_revoke_sessions}
        message={t.users_revoke_sessions_confirm}
        cancelLabel={t.common_cancel}
        confirmLabel={t.users_revoke_sessions}
        confirmDisabled={revokingUserId !== null}
        onCancel={onCancelRevokeSessions}
        onConfirm={() => confirmRevokeSessions && onConfirmRevokeSessions(confirmRevokeSessions)}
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
        onCancel={onCancelDeactivate}
        onConfirm={() => confirmDeactivate && onConfirmDeactivate(confirmDeactivate)}
      />
    </>
  );
}
