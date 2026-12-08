import { useCallback, useEffect } from "react";

import { Button } from "@/components/ui/button";
import { useAuth, type User } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { ChangePasswordForm } from "@/pages/account";

/**
 * The explanation for the reason the server names (QA E2-07): a brand-new
 * account is asked to set its own password instead of being told it "was
 * reset or has expired". An older server sends no reason: the general text.
 */
export function passwordRequiredBodyKey(reason: User["password_change_reason"], portal = false): string {
  // A patient is not told about "the administrator" or "work" (QA 2026-11-12).
  const tail = portal ? "_portal" : "";
  switch (reason) {
    case "initial":
      return `account_password_required_body_initial${tail}`;
    case "reset":
      return `account_password_required_body_reset${tail}`;
    case "expired":
      return `account_password_required_body_expired${tail}`;
    default:
      return "account_password_required_body";
  }
}

/**
 * After a reset or on the first sign-in the user holds the one-time password
 * GMED issued, not an own "current" one: the first field says so.
 */
export function passwordRequiredCurrentLabelKey(reason: User["password_change_reason"]): string {
  return reason === "initial" || reason === "reset"
    ? "account_password_current_temporary"
    : "account_password_current";
}

/**
 * Minimal gate shown after sign-in when the server flags
 * `password_change_required` (admin-forced reset or expired password).
 * Rendered outside the app shell: no navigation, only the form and logout.
 */
export function AccountPasswordRequiredPage() {
  const { user, loading, logout, refreshUser } = useAuth();
  const { t } = useLang();
  const { staffGo } = useStaffNavigate();
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t]);

  // Nothing to gate: back to the shell, which itself sends anonymous
  // visitors to /login.
  const gateOpen = !loading && (!user || !user.password_change_required);
  useEffect(() => {
    if (gateOpen) staffGo("/", { replace: true });
  }, [gateOpen, staffGo]);

  if (loading || gateOpen || !user) {
    return (
      <div className="flex h-dvh items-center justify-center text-muted-foreground">
        {t.common_loading}
      </div>
    );
  }

  const onChanged = async () => {
    const me = await refreshUser().catch(() => null);
    if (me && !me.password_change_required) {
      staffGo("/", { replace: true });
    }
  };

  return (
    <div className="h-dvh overflow-x-clip overflow-y-auto overscroll-y-contain bg-background [-webkit-overflow-scrolling:touch]">
      <div className="flex min-h-full items-start justify-center pt-[max(1.5rem,var(--safe-area-top))] pb-[max(2rem,var(--safe-area-bottom))] pl-[max(1rem,var(--safe-area-left))] pr-[max(1rem,var(--safe-area-right))] sm:items-center sm:pt-[max(2.5rem,var(--safe-area-top))] sm:pb-[max(2.5rem,var(--safe-area-bottom))] sm:pl-[max(1.5rem,var(--safe-area-left))] sm:pr-[max(1.5rem,var(--safe-area-right))]">
        <div className="w-full max-w-2xl space-y-5 rounded-2xl border border-border bg-card p-4 shadow-sm sm:space-y-6 sm:p-6" data-testid="password-required-page">
          <div className="space-y-1">
            <h1 className="text-lg font-semibold text-foreground">{l("account_password_required_title")}</h1>
            <p className="text-sm leading-6 text-muted-foreground" data-testid="password-required-reason">
              {l(passwordRequiredBodyKey(user.password_change_reason, user.role === "patient"))}
            </p>
            <p className="break-all text-xs text-muted-foreground">{user.email}</p>
          </div>
          <ChangePasswordForm
            onChanged={onChanged}
            currentLabelKey={passwordRequiredCurrentLabelKey(user.password_change_reason)}
          />
          <div className="border-t border-border pt-4">
            <Button type="button" variant="ghost" className="min-h-11 w-full rounded-lg sm:w-auto lg:h-9 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11" onClick={() => void logout()}>
              {t.nav_logout}
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
