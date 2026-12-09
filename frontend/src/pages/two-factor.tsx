import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { CheckCircle2, Clock3, ShieldCheck } from "lucide-react";

import { QrCodeImage } from "@/components/qr-code-image";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { Banner, PageHeader, Section } from "@/components/ui-shell";
import { apiFetch, clearApiCache, refreshAuthSession } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { twoFactorErrorMessage } from "@/pages/two-factor-errors";

type TotpStatus = { enrolled: boolean; required: boolean };
type Enrolment = { secret: string; otpauth_uri: string; issuer: string; account: string };

export function fetchTotpStatus() {
  return apiFetch<TotpStatus>("/me/totp", { cache: "no-store" });
}

function TwoFactorContent({ embedded, title, children }: { embedded: boolean; title: string; children: ReactNode }) {
  return embedded ? <div className="space-y-3">{children}</div> : <Section icon={ShieldCheck} title={title}>{children}</Section>;
}

/**
 * Standalone page kept as an alias of the "Two-factor" section on /account.
 */
export function TwoFactorPage() {
  const { t } = useLang();
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t]);
  return (
    <div className="space-y-4">
      <PageHeader title={l("twofactor_title")} description={l("twofactor_subtitle")} />
      <TwoFactorSection />
    </div>
  );
}

/**
 * Self-service enrolment of an authenticator app: a QR code drawn in the
 * browser (the otpauth URI carries the secret and is never sent elsewhere),
 * the otpauth link for the app on the same device and the manual key.
 * After a change the session is refreshed, so a role that must use a second
 * factor leaves (or enters) the enrolment-only session at once.
 */
export function TwoFactorSection({
  onEnrolled,
  hideRequiredBanner = false,
  embedded = false,
}: {
  onEnrolled?: () => void;
  /** The enrolment gate says "mandatory" in its intro already (QA E2-07). */
  hideRequiredBanner?: boolean;
  /** The account card already supplies its section title and frame. */
  embedded?: boolean;
} = {}) {
  const { t } = useLang();
  const { refreshUser } = useAuth();
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t]);
  const [status, setStatus] = useState<TotpStatus | null>(null);
  const [enrolment, setEnrolment] = useState<Enrolment | null>(null);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // A refused code is said under the code field, which is marked and focused: at the top
  // of the card it stood 600 px above the field on a phone (QA 2026-12-08, T9-11).
  const [codeError, setCodeError] = useState("");
  const codeRef = useRef<HTMLInputElement | null>(null);
  const [notice, setNotice] = useState("");

  const load = useCallback(async () => {
    try {
      setStatus(await fetchTotpStatus());
    } catch (cause) {
      setError(twoFactorErrorMessage(cause, t));
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const run = async (action: () => Promise<void>, at: "card" | "code" = "card") => {
    setBusy(true);
    setError("");
    setCodeError("");
    setNotice("");
    try {
      await action();
      clearApiCache();
      await load();
    } catch (cause) {
      // Server refusals in the UI language, never "Sign in again" & co.
      const message = twoFactorErrorMessage(cause, t);
      if (at === "code" && codeRef.current) {
        setCodeError(message);
        codeRef.current.focus({ preventScroll: true });
        codeRef.current.scrollIntoView?.({ block: "center" });
      } else {
        setError(message);
      }
    } finally {
      setBusy(false);
    }
  };

  const start = () =>
    run(async () => {
      setEnrolment(await apiFetch<Enrolment>("/me/totp/setup", { method: "POST" }));
      setCode("");
    });

  const confirm = () =>
    run(async () => {
      await apiFetch("/me/totp/confirm", { method: "POST", body: JSON.stringify({ code }) });
      setEnrolment(null);
      setCode("");
      setNotice(l("twofactor_confirmed"));
      // A new access token without the enrolment-only restriction.
      await refreshAuthSession();
      await refreshUser().catch(() => null);
      onEnrolled?.();
    }, "code");

  const disable = () =>
    run(async () => {
      await apiFetch("/me/totp/disable", { method: "POST", body: JSON.stringify({ code }) });
      setCode("");
      // A role that must use a factor is sent to the setup at once.
      await refreshAuthSession();
      await refreshUser().catch(() => null);
    }, "code");

  const codeInput = (
    <Input
      ref={codeRef}
      inputMode="numeric"
      autoComplete="one-time-code"
      pattern="[0-9 ]*"
      maxLength={7}
      className="h-11 w-full rounded-lg bg-field font-mono text-base sm:w-40 lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
      placeholder="123 456"
      aria-label={l("twofactor_code")}
      aria-invalid={codeError ? true : undefined}
      aria-describedby={codeError ? "twofactor-code-error" : undefined}
      value={code}
      onChange={(event) => {
        setCode(event.target.value);
        setCodeError("");
      }}
    />
  );
  const codeErrorLine = codeError ? (
    <p id="twofactor-code-error" role="alert" className="text-sm text-destructive" data-testid="twofactor-code-error">
      {codeError}
    </p>
  ) : null;

  return (
    <div className="space-y-4" data-testid="twofactor-section">
      {error ? <Banner tone="error">{error}</Banner> : null}
      {notice ? <StatusChip tone="success"><CheckCircle2 aria-hidden="true" />{notice}</StatusChip> : null}
      {status?.required && !status.enrolled && !hideRequiredBanner ? (
        <Banner tone="warning" withIcon>{l("twofactor_required_banner")}</Banner>
      ) : null}

      <TwoFactorContent embedded={embedded} title={l("twofactor_title")}>
        {status === null ? null : status.enrolled ? (
          <div className="space-y-3" data-testid="twofactor-active">
            <StatusChip tone="success"><ShieldCheck aria-hidden="true" />{l("twofactor_status_active")}</StatusChip>
            {status.required ? (
              <p className="text-xs text-muted-foreground" data-testid="twofactor-mandatory-notice">
                {l("twofactor_mandatory_notice")}
              </p>
            ) : (
              <>
                <p className="text-xs text-muted-foreground">{l("twofactor_disable_hint")}</p>
                <div className="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center">
                  {codeInput}
                  <Button type="button" variant="outline" className="min-h-11 w-full rounded-lg text-sm sm:w-auto lg:h-8 lg:min-h-0 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy || code.trim().length < 6} onClick={() => void disable()}>
                    {l("twofactor_disable")}
                  </Button>
                </div>
                {codeErrorLine}
              </>
            )}
          </div>
        ) : enrolment ? (
          <div className="space-y-4" data-testid="twofactor-enrolment">
            <p className="text-sm">{l("twofactor_step_scan")}</p>
            <div className="flex flex-col items-center gap-3 sm:flex-row sm:flex-wrap sm:items-start sm:gap-4">
              <QrCodeImage value={enrolment.otpauth_uri} label={t.twofactor_qr_alt} />
              <p className="max-w-xs text-center text-xs text-muted-foreground sm:text-left">{t.twofactor_qr_hint}</p>
            </div>
            <a
              className="inline-flex min-h-11 w-full items-center justify-center rounded-lg border border-border bg-card px-3.5 py-2 text-sm underline sm:w-auto lg:min-h-0 pointer-coarse:min-h-11"
              href={enrolment.otpauth_uri}
            >
              {l("twofactor_open_in_app")}
            </a>
            <p className="break-words text-xs leading-5 text-muted-foreground">
              {l("twofactor_manual_key")}:{" "}
              <code className="break-all select-all rounded bg-muted px-1.5 py-0.5 font-mono text-sm tracking-wider">
                {enrolment.secret.replace(/(.{4})/g, "$1 ").trim()}
              </code>{" "}
              · {enrolment.issuer} · {enrolment.account}
            </p>
            <p className="text-sm">{l("twofactor_step_confirm")}</p>
            <div className="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center">
              {codeInput}
              <Button type="button" className="min-h-11 w-full rounded-lg text-sm sm:w-auto lg:h-8 lg:min-h-0 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy || code.trim().length < 6} onClick={() => void confirm()}>
                {l("twofactor_confirm")}
              </Button>
            </div>
            {codeErrorLine}
          </div>
        ) : (
          <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between" data-testid="twofactor-inactive">
            <StatusChip tone="warning"><Clock3 aria-hidden="true" />{l("twofactor_status_inactive")}</StatusChip>
            <Button type="button" className="min-h-11 w-full rounded-lg gap-1.5 text-sm sm:w-auto lg:h-8 lg:min-h-0 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy} onClick={() => void start()}>
              <ShieldCheck className="size-4 lg:size-3.5" aria-hidden="true" />
              {l("twofactor_start")}
            </Button>
          </div>
        )}
      </TwoFactorContent>
    </div>
  );
}
