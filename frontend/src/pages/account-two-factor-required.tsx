import { useEffect } from "react";
import { Globe } from "lucide-react";

import { Button } from "@/components/ui/button";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { TwoFactorSection } from "@/pages/two-factor";

/**
 * Gate shown when the role must use a second factor (CEO, IT Admin, Patient
 * Manager) and none is enrolled: the server answers every other call with
 * 403 `totp_enrolment_required` (owner decision 2026-10-11, QA E-17). Rendered
 * outside the app shell: only the setup, the language switch and the sign-out
 * (QA E2-07: the shell's switch is not reachable from here).
 */
export function AccountTwoFactorRequiredPage() {
  const { user, loading, logout } = useAuth();
  const { t, lang, setLang } = useLang();
  const { staffGo } = useStaffNavigate();

  // Nothing to gate (enrolled, other role, signed out): back to the shell,
  // which sends anonymous visitors to /login and open gates to their page.
  const gateOpen =
    !loading && (!user || user.password_change_required || !user.totp_enrolment_required);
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

  return (
    <div className="h-dvh overflow-x-clip overflow-y-auto overscroll-y-contain bg-background [-webkit-overflow-scrolling:touch]">
      <div className="flex min-h-full items-start justify-center pt-[max(1.5rem,var(--safe-area-top))] pb-[max(2rem,var(--safe-area-bottom))] pl-[max(1rem,var(--safe-area-left))] pr-[max(1rem,var(--safe-area-right))] sm:items-center sm:pt-[max(2.5rem,var(--safe-area-top))] sm:pb-[max(2.5rem,var(--safe-area-bottom))] sm:pl-[max(1.5rem,var(--safe-area-left))] sm:pr-[max(1.5rem,var(--safe-area-right))]">
        <div
          className="w-full max-w-2xl space-y-5 rounded-2xl border border-border bg-card p-4 shadow-sm sm:space-y-6 sm:p-6"
          data-testid="two-factor-required-page"
        >
          <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
            <div className="min-w-0 space-y-1">
              <h1 className="text-lg font-semibold text-foreground">{t.twofactor_gate_title}</h1>
              <p className="text-sm leading-6 text-muted-foreground">{t.twofactor_gate_body}</p>
              <p className="break-all text-xs text-muted-foreground">{user.email}</p>
            </div>
            <Button
              type="button"
              variant="outline"
              className="min-h-11 w-fit shrink-0 gap-1.5 rounded-lg px-3 lg:h-9 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11"
              title={t.topbar_language_toggle}
              aria-label={t.topbar_language_toggle}
              data-testid="two-factor-language-toggle"
              onClick={() => setLang(lang === "de" ? "ru" : "de")}
            >
              <Globe className="size-3.5" aria-hidden="true" />
              {t.common_lang_native}
            </Button>
          </div>
          <TwoFactorSection hideRequiredBanner onEnrolled={() => staffGo("/", { replace: true })} />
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
