import {
  useEffect,
  useReducer,
  useState,
  useRef,
  type FormEvent,
  type SetStateAction,
} from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router-dom";
import {
  AlertCircle,
  ArrowRight,
  ArrowUpLeft,
  CheckCircle2,
  Clock,
  Eye,
  EyeOff,
  Globe,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { AuthLoginError, useAuth, PendingLoginError, requestPortalAccess, TotpRequiredError, type User } from "@/lib/auth";
import { clearSignOutNotice, readSignOutNotice, resolveLoginRedirect, signOutReasonOf } from "@/lib/login-redirect";
import { useLang } from "@/lib/i18n";
import { getBuildLoginDefaults } from "@/pages/login-defaults";
import { resolveRequestedLoginLanguage } from "@/pages/login-language";
import "./login.css";

type LoginFieldErrors = {
  email?: string;
  password?: string;
};

type PendingLoginState = {
  id: string;
  status: "pending" | "rejected";
} | null;

type LoginState = {
  email: string;
  password: string;
  error: string;
  loading: boolean;
  fieldErrors: LoginFieldErrors;
  pendingLogin: PendingLoginState;
  totpChallenge: string | null;
  totpCode: string;
  showPassword: boolean;
};

/** The «Passwort vergessen?» panel over the sign-in form. */
type ForgotState = {
  email: string;
  busy: boolean;
  sent: boolean;
  error: string;
};

type LoginStatePatch =
  | Partial<LoginState>
  | ((current: LoginState) => Partial<LoginState>);

function createLoginState(): LoginState {
  const defaults = getBuildLoginDefaults();

  return {
    email: defaults.email,
    password: defaults.password,
    error: "",
    loading: false,
    fieldErrors: {},
    pendingLogin: null,
    totpChallenge: null,
    totpCode: "",
    showPassword: false,
  };
}

function loginReducer(state: LoginState, patch: LoginStatePatch): LoginState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function LoginPage() {
  const { user, login, completeTotp, checkPending } = useAuth();
  const navigate = useNavigate();
  const location = useLocation();
  const [loginState, dispatchLoginState] = useReducer(
    loginReducer,
    undefined,
    createLoginState,
  );
  const {
    email,
    password,
    error,
    loading,
    fieldErrors,
    pendingLogin,
    totpChallenge,
    totpCode,
    showPassword,
  } = loginState;
  const { lang, setLang: switchLang, t: tr } = useLang();
  const [forgot, setForgot] = useState<ForgotState | null>(null);
  const appliedLanguageParam = useRef<string | null>(null);

  const setPendingLogin = (nextValue: SetStateAction<PendingLoginState>) => {
    dispatchLoginState((current) => ({
      pendingLogin:
        typeof nextValue === "function"
          ? nextValue(current.pendingLogin)
          : nextValue,
    }));
  };

  // The page to open after sign-in: the gate pages first, then the page the
  // session was on — only for the same account (QA E-24).
  const destinationFor = (me: Pick<User, "id" | "password_change_required" | "totp_enrolment_required">) =>
    me.password_change_required
      ? "/account/password-required"
      : me.totp_enrolment_required
        ? "/account/two-factor-required"
        : resolveLoginRedirect(location.state, me.id);
  const endedSession = signOutReasonOf(location.state);
  // The thank-you after the lead cabinet's «Abschließen und abmelden»: shown once, then forgotten.
  const [signOutNotice] = useState(() => (endedSession === "explicit" ? readSignOutNotice() : null));
  useEffect(() => clearSignOutNotice(), []);

  const requestedLanguage = new URLSearchParams(location.search).get("lang");

  useEffect(() => {
    if (appliedLanguageParam.current === requestedLanguage) return;

    appliedLanguageParam.current = requestedLanguage;
    const nextLanguage = resolveRequestedLoginLanguage(requestedLanguage);
    if (!nextLanguage) return;

    if (nextLanguage !== lang) {
      switchLang(nextLanguage);
    }
  }, [lang, requestedLanguage, switchLang]);

  const toggleLang = () => {
    switchLang(lang === "de" ? "ru" : "de");
  };

  const validate = (): boolean => {
    const errors: LoginFieldErrors = {};
    const trimmed = email.trim();

    if (!trimmed) {
      errors.email = tr.login_error_email_required;
    } else if (
      trimmed.length > 320 ||
      !trimmed.includes("@") ||
      !trimmed.includes(".")
    ) {
      errors.email = tr.login_error_email_invalid;
    }

    if (!password) {
      errors.password = tr.login_error_password_required;
    } else if (password.length < 8) {
      errors.password = tr.login_error_password_short;
    } else if (password.length > 256) {
      errors.password = tr.login_error_password_long;
    }

    dispatchLoginState({ fieldErrors: errors });
    return Object.keys(errors).length === 0;
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    dispatchLoginState({
      error: "",
      pendingLogin: null,
    });

    if (!validate()) return;

    dispatchLoginState({ loading: true });
    try {
      const me = await login(email.trim(), password);
      navigate(destinationFor(me), { replace: true });
    } catch (err) {
      if (err instanceof TotpRequiredError) {
        dispatchLoginState({ totpChallenge: err.challengeId, totpCode: "" });
      } else       if (err instanceof PendingLoginError) {
        dispatchLoginState({
          pendingLogin: { id: err.pendingId, status: "pending" },
        });
      } else {
        const loginError =
          err instanceof AuthLoginError && err.code === "account_locked"
            ? tr.login_error_account_locked
            : err instanceof AuthLoginError && err.code === "maintenance_mode"
              ? tr.login_error_maintenance
              : err instanceof AuthLoginError && err.code === "unauthorized"
              ? tr.login_error_invalid_or_held
              : err instanceof AuthLoginError &&
                  err.code === "forbidden" &&
                  err.message === "Account is deactivated"
                ? tr.login_error_account_inactive
                : err instanceof Error
                  ? err.message
                  : tr.login_error_unknown;
        dispatchLoginState({
          error: loginError,
        });
        // Back to the password, which the alert now describes (QA 2026-11-12, B S3-10).
        window.requestAnimationFrame(() => {
          const field = document.getElementById("password");
          if (field instanceof HTMLInputElement) field.select();
        });
      }
    } finally {
      dispatchLoginState({ loading: false });
    }
  };

  const handleTotpSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!totpChallenge) return;
    dispatchLoginState({ loading: true, error: "" });
    try {
      const me = await completeTotp(totpChallenge, totpCode);
      navigate(destinationFor(me), { replace: true });
    } catch (err) {
      // The code was right; the account also needs admin approval.
      if (err instanceof PendingLoginError) {
        dispatchLoginState({
          totpChallenge: null,
          totpCode: "",
          pendingLogin: { id: err.pendingId, status: "pending" },
        });
        return;
      }
      // An expired or exhausted challenge sends the person back to the password.
      // /auth/totp answers with the HTTP reason ("Unauthorized"), /auth/login with "unauthorized".
      if (
        err instanceof AuthLoginError &&
        err.code?.toLowerCase() === "unauthorized" &&
        err.message !== "The code does not match"
      ) {
        dispatchLoginState({ totpChallenge: null, totpCode: "", error: tr.login_totp_error });
      } else {
        // A wrong code is cleared for the next try (QA 2026-11-12, B S3-10).
        dispatchLoginState({ error: tr.login_totp_error, totpCode: "" });
      }
    } finally {
      dispatchLoginState({ loading: false });
    }
  };

  // Poll pending login status
  useEffect(() => {
    if (!pendingLogin || pendingLogin.status !== "pending") return;

    let cancelled = false;

    const pollPendingLogin = async () => {
      if (cancelled) return;
      const status = await checkPending(pendingLogin.id);
      if (!cancelled) {
        if (status === "approved") {
          // The signed-in user is now in the auth state; the redirect below
          // picks the destination for that account.
          dispatchLoginState({ pendingLogin: null });
        } else if (status === "rejected") {
          dispatchLoginState((current) => ({
            pendingLogin: current.pendingLogin
              ? { ...current.pendingLogin, status: "rejected" }
              : current.pendingLogin,
          }));
        } else if (status === "error") {
          dispatchLoginState({
            pendingLogin: null,
            error: tr.login_error_unknown,
          });
        }
      }
    };

    void pollPendingLogin();
    const interval = setInterval(() => {
      void pollPendingLogin();
    }, 6000);

    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [pendingLogin, checkPending, tr.login_error_unknown]);

  if (user) {
    return <Navigate to={destinationFor(user)} replace />;
  }

  const mfaOverlayActive = Boolean(totpChallenge || pendingLogin || forgot);

  const handleForgotSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!forgot || forgot.busy) return;
    const trimmed = forgot.email.trim();
    if (!trimmed) {
      setForgot({ ...forgot, error: tr.login_error_email_required });
      return;
    }
    if (trimmed.length > 320 || !trimmed.includes("@") || !trimmed.includes(".")) {
      setForgot({ ...forgot, error: tr.login_error_email_invalid });
      return;
    }
    setForgot({ ...forgot, busy: true, error: "" });
    try {
      await requestPortalAccess(trimmed);
      setForgot((current) => current && { ...current, busy: false, sent: true });
    } catch {
      setForgot((current) => current && { ...current, busy: false, error: tr.login_forgot_error });
    }
  };

  return (
    <main className="gmed-login-page">
      <section className="gmed-login-shell">
        <a className="gmed-login-brand" href="https://gmed-health.com/" aria-label={tr.login_back_home}>
          <img src="/gmed-logo.png" alt={`GMED ${tr.login_brand_tagline}`} />
        </a>
        <p className="gmed-login-tagline">{tr.login_brand_tagline}</p>

        <div className="gmed-login-card">
          <form
            onSubmit={handleSubmit}
            className="gmed-login-form"
            noValidate
            inert={mfaOverlayActive}
            aria-hidden={mfaOverlayActive || undefined}
          >
            <div className="gmed-login-heading">
              <h1>{tr.login_title}</h1>
              <p>{tr.login_sign_in_subtitle}</p>
            </div>

            <div className="gmed-login-field">
              <label className="gmed-login-sr-only" htmlFor="email">{tr.login_email}</label>
              <input
                id="email"
                type="email"
                autoComplete="email"
                autoCapitalize="none"
                spellCheck={false}
                placeholder={tr.login_email}
                value={email}
                aria-invalid={Boolean(fieldErrors.email)}
                aria-describedby={fieldErrors.email ? "login-email-error" : undefined}
                onChange={(event) =>
                  dispatchLoginState((current) => ({
                    email: event.target.value,
                    fieldErrors: { ...current.fieldErrors, email: undefined },
                  }))
                }
                className={fieldErrors.email ? "gmed-login-input is-error" : "gmed-login-input"}
              />
              <FieldError id="login-email-error" message={fieldErrors.email} />
            </div>

            <div className="gmed-login-field">
              <label className="gmed-login-sr-only" htmlFor="password">{tr.login_password}</label>
              <div className="gmed-login-password">
                <input
                  id="password"
                  type={showPassword ? "text" : "password"}
                  autoComplete="current-password"
                  placeholder={tr.login_password}
                  value={password}
                  aria-invalid={Boolean(fieldErrors.password) || Boolean(error && !totpChallenge)}
                  aria-describedby={fieldErrors.password ? "login-password-error" : error && !totpChallenge ? "login-error" : undefined}
                  onChange={(event) =>
                    dispatchLoginState((current) => ({
                      password: event.target.value,
                      fieldErrors: { ...current.fieldErrors, password: undefined },
                    }))
                  }
                  className={fieldErrors.password ? "gmed-login-input is-error" : "gmed-login-input"}
                />
                <button
                  type="button"
                  className="gmed-login-password-toggle"
                  aria-label={showPassword ? tr.login_hide_password : tr.login_show_password}
                  onClick={() => dispatchLoginState((current) => ({ showPassword: !current.showPassword }))}
                >
                  {showPassword ? <EyeOff aria-hidden="true" /> : <Eye aria-hidden="true" />}
                </button>
              </div>
              <FieldError id="login-password-error" message={fieldErrors.password} />
              <button
                type="button"
                className="gmed-login-forgot"
                data-testid="login-forgot-open"
                onClick={() => setForgot({ email: email.trim(), busy: false, sent: false, error: "" })}
              >
                {tr.login_forgot_link}
              </button>
            </div>

            {!error && signOutNotice ? (
              <div className="gmed-login-notice" role="status" data-testid="login-sign-out-notice">
                <CheckCircle2 aria-hidden="true" />
                <span>{signOutNotice}</span>
              </div>
            ) : null}

            {!error && (endedSession === "expired" || endedSession === "idle") ? (
              <div className="gmed-login-notice" role="status" data-testid="login-session-ended">
                <Clock aria-hidden="true" />
                <span>
                  {endedSession === "idle" ? tr.login_session_idle : tr.login_session_expired}
                </span>
              </div>
            ) : null}

            {error ? (
              <div className="gmed-login-error" role="alert" id="login-error">
                <AlertCircle aria-hidden="true" />
                <span>{error}</span>
              </div>
            ) : null}

            <button
              className="gmed-login-submit"
              type="submit"
              disabled={loading}
              aria-label={loading ? tr.login_loading : tr.login_submit}
            >
              <span>{loading ? tr.login_loading : tr.login_submit}</span>
              <ArrowRight aria-hidden="true" />
            </button>
          </form>
          <div inert={mfaOverlayActive} aria-hidden={mfaOverlayActive || undefined}>
            <p className="gmed-login-legal">
              <Link to="/legal">{tr.nav_legal_notice}</Link>
            </p>

            <a className="gmed-login-home" href="https://gmed-health.com/">
              <ArrowUpLeft aria-hidden="true" />
              <span>{tr.login_back_home}</span>
            </a>
            <p className="gmed-login-security">{tr.login_confidentiality_notice}</p>

            <button type="button" onClick={toggleLang} className="gmed-login-language">
              <Globe aria-hidden="true" />
              {tr.common_lang_native}
            </button>
          </div>

          {totpChallenge && (
            <div className="gmed-login-mfa" data-testid="login-totp">
              <form onSubmit={handleTotpSubmit} className="gmed-login-form gmed-login-totp" noValidate>
                <div className="gmed-login-heading">
                  <h1>{tr.login_totp_title}</h1>
                  <p>{tr.login_totp_hint}</p>
                </div>
                <div className="gmed-login-field">
                  <label className="gmed-login-sr-only" htmlFor="totp-code">{tr.login_totp_code}</label>
                  <input
                    id="totp-code"
                    inputMode="numeric"
                    autoComplete="one-time-code"
                    autoFocus
                    maxLength={7}
                    placeholder="123 456"
                    aria-invalid={Boolean(error)}
                    aria-describedby={error ? "totp-code-error" : undefined}
                    className={`gmed-login-input gmed-login-code${error ? " is-error" : ""}`}
                    value={totpCode}
                    onChange={(event) => dispatchLoginState({ totpCode: event.target.value, error: "" })}
                  />
                  <FieldError id="totp-code-error" message={error} />
                </div>
                <button
                  className="gmed-login-submit"
                  type="submit"
                  disabled={loading || totpCode.replace(/\s/g, "").length < 6}
                >
                  <span>{loading ? tr.login_loading : tr.login_totp_submit}</span>
                  <ArrowRight aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="gmed-login-home gmed-login-totp-cancel"
                  onClick={() => dispatchLoginState({ totpChallenge: null, totpCode: "", error: "" })}
                >
                  <ArrowUpLeft aria-hidden="true" />
                  <span>{tr.common_cancel}</span>
                </button>
              </form>
            </div>
          )}

          {forgot && (
            <div className="gmed-login-mfa" data-testid="login-forgot">
              <form onSubmit={handleForgotSubmit} className="gmed-login-form gmed-login-totp" noValidate>
                <div className="gmed-login-heading">
                  <h1>{tr.login_forgot_title}</h1>
                  <p>{forgot.sent ? tr.login_forgot_sent : tr.login_forgot_hint}</p>
                </div>
                {forgot.sent ? null : (
                  <>
                    <div className="gmed-login-field">
                      <label className="gmed-login-sr-only" htmlFor="forgot-email">{tr.login_email}</label>
                      <input
                        id="forgot-email"
                        type="email"
                        autoComplete="email"
                        autoCapitalize="none"
                        spellCheck={false}
                        autoFocus
                        placeholder={tr.login_email}
                        aria-invalid={Boolean(forgot.error)}
                        aria-describedby={forgot.error ? "forgot-email-error" : undefined}
                        className={forgot.error ? "gmed-login-input is-error" : "gmed-login-input"}
                        value={forgot.email}
                        onChange={(event) => setForgot({ ...forgot, email: event.target.value, error: "" })}
                      />
                      <FieldError id="forgot-email-error" message={forgot.error} />
                    </div>
                    <button className="gmed-login-submit" type="submit" disabled={forgot.busy} data-testid="login-forgot-submit">
                      <span>{forgot.busy ? tr.login_loading : tr.login_forgot_submit}</span>
                      <ArrowRight aria-hidden="true" />
                    </button>
                  </>
                )}
                <button
                  type="button"
                  className="gmed-login-home gmed-login-totp-cancel"
                  onClick={() => setForgot(null)}
                >
                  <ArrowUpLeft aria-hidden="true" />
                  <span>{forgot.sent ? tr.common_back : tr.common_cancel}</span>
                </button>
              </form>
            </div>
          )}

          {pendingLogin && (
            <div className="gmed-login-mfa">
              {pendingLogin.status === "rejected" ? (
                <div className="flex flex-col items-center gap-4 px-4 text-center sm:px-8">
                  <div className="flex size-16 items-center justify-center rounded-2xl bg-red-50">
                    <AlertCircle className="size-8 text-red-500" />
                  </div>
                  <h3 className="text-lg font-semibold text-slate-950">{tr.login_mfa_rejected_title}</h3>
                  <p className="max-w-xs text-sm text-slate-500">{tr.login_mfa_rejected_msg}</p>
                  <Button variant="outline" className="mt-2 min-h-11 rounded-xl lg:min-h-9 pointer-coarse:min-h-11" onClick={() => setPendingLogin(null)}>
                    {tr.common_back}
                  </Button>
                </div>
              ) : (
                <div className="flex flex-col items-center gap-4 px-4 text-center sm:px-8">
                  <div className="flex size-16 items-center justify-center rounded-2xl bg-sky-50">
                    <Clock className="size-8 animate-pulse text-sky-500" />
                  </div>
                  <h3 className="text-lg font-semibold text-slate-950">{tr.mfa_pending}</h3>
                  <p className="max-w-xs text-sm text-slate-500">{tr.login_mfa_pending_msg}</p>
                  <div className="mt-2 flex items-center gap-2">
                    <div className="size-2 animate-pulse rounded-full bg-sky-400" />
                    <span className="text-xs text-slate-400">{tr.login_mfa_checking}</span>
                  </div>
                  <Button variant="ghost" size="sm" className="mt-2 min-h-11 text-slate-400 lg:min-h-8 pointer-coarse:min-h-11" onClick={() => setPendingLogin(null)}>
                    {tr.common_cancel}
                  </Button>
                </div>
              )}
            </div>
          )}
        </div>
      </section>
    </main>
  );
}

function FieldError({ id, message }: { id: string; message?: string }) {
  if (!message) return null;
  return (
    <span id={id} className="gmed-login-field-error">{message}</span>
  );
}
