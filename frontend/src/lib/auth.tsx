import { createContext, use, useCallback, useEffect, useReducer, type ReactNode } from "react";

import {
  AUTH_PASSWORD_CHANGE_REQUIRED_EVENT,
  AUTH_SESSION_EXPIRED_EVENT,
  AUTH_TOTP_ENROLMENT_REQUIRED_EVENT,
  buildApiUrl,
  clearApiCache,
  fetchWithApiTimeout,
  getAccessTokenExpiresAtMs,
  getAccessTokenSubject,
  markApiSessionEnded,
  noteApiSessionUser,
  refreshAuthSession,
} from "@/lib/api";
import {
  ACCESS_TOKEN_KEY,
  REFRESH_TOKEN_KEY,
  clearPersistedAuthTokens,
  getStoredAccessToken,
  persistAuthTokens,
  usesCookieRefreshTransport,
} from "@/lib/auth-storage";
import { SessionIdleWarning } from "@/components/idle-warning-dialog";
import { subscribeCrossTabSession } from "@/lib/cross-tab-session";
import {
  forgetLastActivity,
  isStoredSessionIdleExpired,
  rememberedIdleLogoutMinutes,
  resolveIdleLogoutMinutes,
  useIdleLogout,
} from "@/lib/idle-logout";
import { getLang, uiText, useLang, type Lang } from "@/lib/i18n";
import { clearSecurePersistedState } from "@/lib/secure-persist";
import { releaseSessionResources } from "@/lib/session-bound-resources";
import { reconcilePortalPatientSelection, selectPortalPatient, type PortalPatient } from "@/lib/portal-patient-context";

export interface User {
  id: string;
  email: string;
  name: string;
  role: string;
  capabilities?: string[];
  created_at: string;
  phone?: string | null;
  preferred_language?: Lang | "uk" | "en" | null;
  password_change_required?: boolean;
  password_change_reason?: "initial" | "reset" | "expired" | null;
  totp_enrolment_required?: boolean;
  has_personnel_file?: boolean;
  portal_mode?: "lead" | "patient" | null;
  lead_portal?: { requests: number } | null;
  patients?: PortalPatient[];
  idle_logout_minutes?: number | null;
  /** The server has a media server configured: video calls can be used. */
  video_calls_enabled?: boolean;
}

export type SignOutReason = "explicit" | "idle" | "expired";

export interface SignOut {
  reason: SignOutReason;
  userId: string | null;
}

interface AuthContextValue {
  user: User | null;
  loading: boolean;
  signOut?: SignOut | null;
  login: (email: string, password: string) => Promise<User>;
  logout: () => Promise<void>;
  completeTotp: (challengeId: string, code: string) => Promise<User>;
  refreshUser: () => Promise<User | null>;
  checkPending: (pendingId: string) => Promise<PendingLoginStatus>;
}

type PendingLoginStatus = "pending" | "approved" | "rejected" | "error";

interface AuthTokens {
  access_token: string;
  refresh_token?: string;
  token_type: string;
  expires_in: number;
}

interface PendingLoginResponse {
  status: "mfa_pending";
  pending_id: string;
  poll_secret?: string;
  message?: string;
}

const pendingPollSecrets = new Map<string, string>();

function rememberPendingLogin(result: PendingLoginResponse) {
  if (result.poll_secret) pendingPollSecrets.set(result.pending_id, result.poll_secret);
}

interface TotpRequiredResponse {
  status: "totp_required";
  challenge_id: string;
  message?: string;
}

export class TotpRequiredError extends Error {
  challengeId: string;
  constructor(challengeId: string, message?: string) {
    super(message ?? uiText("auth_login_requires_totp"));
    this.challengeId = challengeId;
  }
}

export class PendingLoginError extends Error {
  pendingId: string;
  constructor(pendingId: string, message?: string) {
    super(message ?? uiText("auth_login_requires_admin_approval"));
    this.pendingId = pendingId;
  }
}

export class AuthLoginError extends Error {
  code?: string;

  constructor(message: string, code?: string) {
    super(message);
    this.name = "AuthLoginError";
    this.code = code;
  }
}

interface ApiErrorBody {
  error?: string;
  message?: string;
  status?: string;
}

type AuthState = {
  user: User | null;
  loading: boolean;
  signOut: SignOut | null;
};

type AuthStatePatch =
  | Partial<AuthState>
  | ((current: AuthState) => Partial<AuthState>);

const AuthContext = createContext<AuthContextValue | null>(null);

const SESSION_REFRESH_LEEWAY_MS = 2 * 60_000;
const SESSION_REFRESH_RETRY_MS = 60_000;
const SESSION_REFRESH_FALLBACK_MS = 10 * 60_000;
const SESSION_REFRESH_ON_FOCUS_WINDOW_MS = 5 * 60_000;

export function useAuth() {
  const ctx = use(AuthContext);
  if (!ctx) {
    throw new Error("useAuth must be inside AuthProvider");
  }
  return ctx;
}

export function useOptionalAuthUser() {
  return use(AuthContext)?.user ?? null;
}

function getAccessToken() {
  return getStoredAccessToken();
}

async function saveTokens(tokens: AuthTokens) {
  await persistAuthTokens(tokens.access_token, tokens.refresh_token ?? null);
  markApiSessionEnded(false);
  clearApiCache();
}

function clearTabSessionState() {
  markApiSessionEnded(true);
  pendingPollSecrets.clear();
  selectPortalPatient("", null);
  clearApiCache();
  releaseSessionResources();
}

async function clearTokens() {
  clearTabSessionState();
  await clearPersistedAuthTokens();
  clearApiCache();
  clearSecurePersistedState();
  forgetLastActivity();
  try {
    for (let i = window.localStorage.length - 1; i >= 0; i -= 1) {
      const key = window.localStorage.key(i);
      if (
        key &&
        (key.startsWith("gmed_e2e") ||
          key.startsWith("gmed.e2e") ||
          key.startsWith("gmed_chat_e2e") ||
          key.startsWith("gmed.chat.") ||
          key.startsWith("gmed:realtime:last-seq:"))
      ) {
        window.localStorage.removeItem(key);
      }
    }
  } catch {
    void 0;
  }
  try {
    if (typeof indexedDB !== "undefined") {
      indexedDB.deleteDatabase("gmed-chat-e2e-v2");
    }
  } catch {
    void 0;
  }
}

function restoredSessionIdleLimit() {
  return rememberedIdleLogoutMinutes() ?? resolveIdleLogoutMinutes(import.meta.env.VITE_IDLE_LOGOUT_MINUTES);
}

async function revokeServerSession(accessToken: string | null) {
  try {
    const response = await fetchWithApiTimeout(buildApiUrl("/auth/logout"), {
      method: "POST",
      credentials: usesCookieRefreshTransport() ? "include" : "same-origin",
      headers: accessToken
        ? { Authorization: `Bearer ${accessToken}` }
        : undefined,
    });
    if (!response.ok && usesCookieRefreshTransport()) {
      await fetchWithApiTimeout(buildApiUrl("/auth/logout-session"), {
        method: "POST",
        credentials: "include",
      });
    }
  } catch {
    void 0;
  }
}

function isPendingLoginResponse(
  value: AuthTokens | PendingLoginResponse | TotpRequiredResponse
): value is PendingLoginResponse {
  return "status" in value && value.status === "mfa_pending";
}

function isTotpRequiredResponse(
  value: AuthTokens | PendingLoginResponse | TotpRequiredResponse
): value is TotpRequiredResponse {
  return "status" in value && value.status === "totp_required";
}

async function parseError(response: Response) {
  const body = await response.json().catch(() => null) as ApiErrorBody | null;

  const message =
    body?.message ??
    body?.error ??
    `${response.status} ${response.statusText || uiText("auth_request_failed")}`;

  throw new AuthLoginError(message, body?.error);
}

export async function requestPortalAccess(email: string): Promise<void> {
  await fetchJson<{ status: string }>("/auth/access-request", {
    method: "POST",
    body: JSON.stringify({ email }),
  });
}

async function fetchJson<T>(
  path: string,
  init: RequestInit = {},
  accessToken?: string | null
): Promise<T> {
  const headers = new Headers(init.headers);

  if (!headers.has("Content-Type") && init.body) {
    headers.set("Content-Type", "application/json");
  }

  if (accessToken) {
    headers.set("Authorization", `Bearer ${accessToken}`);
  }

  const response = await fetchWithApiTimeout(buildApiUrl(path), {
    ...init,
    headers,
  });

  if (!response.ok) {
    await parseError(response);
  }

  return (await response.json()) as T;
}

async function fetchMe(accessToken: string) {
  const user = await fetchJson<User>("/me", { method: "GET" }, accessToken);
  reconcilePortalPatientSelection(user);
  return user;
}

function createAuthState(): AuthState {
  return {
    user: null,
    loading: true,
    signOut: null,
  };
}

function authStateReducer(state: AuthState, patch: AuthStatePatch): AuthState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [authState, dispatchAuthState] = useReducer(
    authStateReducer,
    undefined,
    createAuthState,
  );
  const { user, loading, signOut } = authState;
  const { setLang } = useLang();
  noteApiSessionUser(user?.id ?? null);

  const applyPreferredLanguage = useCallback(
    (me: User | null) => {
      const preferred = me?.preferred_language;
      // eslint-disable-next-line gmed/no-bare-ui-text
      if ((preferred === "ru" || preferred === "de") && preferred !== getLang()) {
        setLang(preferred);
      }
    },
    [setLang],
  );

  useEffect(() => {
    let cancelled = false;

    async function bootstrap() {
      const accessToken = getAccessToken();

      if (!accessToken) {
        if (!cancelled) {
          dispatchAuthState({ loading: false });
        }
        return;
      }

      let nextUser: User | null = null;
      const storedUserId = getAccessTokenSubject(accessToken);

      if (isStoredSessionIdleExpired(restoredSessionIdleLimit())) {
        await revokeServerSession(accessToken);
        await clearTokens();
        if (!cancelled) {
          dispatchAuthState({
            user: null,
            loading: false,
            signOut: { reason: "idle", userId: storedUserId },
          });
        }
        return;
      }

      try {
        nextUser = await fetchMe(accessToken);
      } catch {
        try {
          const refreshedAccessToken = await refreshAuthSession();
          if (!refreshedAccessToken) {
            throw new Error("Missing refresh token");
          }

          nextUser = await fetchMe(refreshedAccessToken);
        } catch {
          await clearTokens();
        }
      }

      if (!cancelled) {
        applyPreferredLanguage(nextUser);
        dispatchAuthState({
          user: nextUser,
          loading: false,
          signOut: nextUser ? null : { reason: "expired", userId: storedUserId },
        });
      }
    }

    void bootstrap();

    return () => {
      cancelled = true;
    };
  }, [applyPreferredLanguage]);

  useEffect(() => {
    const handlePasswordChangeRequired = () => {
      dispatchAuthState((current) =>
        current.user && !current.user.password_change_required
          ? { user: { ...current.user, password_change_required: true } }
          : {},
      );
    };

    const handleTotpEnrolmentRequired = () => {
      dispatchAuthState((current) =>
        current.user && !current.user.totp_enrolment_required
          ? { user: { ...current.user, totp_enrolment_required: true } }
          : {},
      );
    };

    window.addEventListener(AUTH_PASSWORD_CHANGE_REQUIRED_EVENT, handlePasswordChangeRequired);
    window.addEventListener(AUTH_TOTP_ENROLMENT_REQUIRED_EVENT, handleTotpEnrolmentRequired);
    return () => {
      window.removeEventListener(AUTH_PASSWORD_CHANGE_REQUIRED_EVENT, handlePasswordChangeRequired);
      window.removeEventListener(AUTH_TOTP_ENROLMENT_REQUIRED_EVENT, handleTotpEnrolmentRequired);
    };
  }, []);

  useEffect(() => {
    const handleSessionExpired = () => {
      void clearTokens().catch(() => {
      });
      dispatchAuthState((current) => ({
        user: null,
        loading: false,
        signOut: current.user
          ? { reason: "expired", userId: current.user.id }
          : current.signOut,
      }));
    };

    window.addEventListener(AUTH_SESSION_EXPIRED_EVENT, handleSessionExpired);
    return () => {
      window.removeEventListener(AUTH_SESSION_EXPIRED_EVENT, handleSessionExpired);
    };
  }, []);

  useEffect(() => {
    if (!user || typeof window === "undefined") return;

    let cancelled = false;
    let refreshing = false;
    let refreshTimer: number | null = null;
    const idleLimit = resolveIdleLogoutMinutes(import.meta.env.VITE_IDLE_LOGOUT_MINUTES, user.idle_logout_minutes);

    const clearRefreshTimer = () => {
      if (refreshTimer !== null) {
        window.clearTimeout(refreshTimer);
        refreshTimer = null;
      }
    };

    const scheduleRefreshRetry = () => {
      clearRefreshTimer();
      if (!cancelled) {
        refreshTimer = window.setTimeout(refreshAndReschedule, SESSION_REFRESH_RETRY_MS);
      }
    };

    const scheduleNextRefresh = () => {
      clearRefreshTimer();
      if (cancelled) return;

      const expiresAtMs = getAccessTokenExpiresAtMs();
      if (!expiresAtMs) {
        refreshTimer = window.setTimeout(refreshAndReschedule, SESSION_REFRESH_FALLBACK_MS);
        return;
      }

      const delayMs = expiresAtMs - Date.now() - SESSION_REFRESH_LEEWAY_MS;
      if (delayMs <= 0) {
        void refreshAndReschedule();
        return;
      }

      refreshTimer = window.setTimeout(refreshAndReschedule, delayMs);
    };

    const refreshIfExpiringSoon = () => {
      if (cancelled) return;
      const expiresAtMs = getAccessTokenExpiresAtMs();
      if (!expiresAtMs || expiresAtMs - Date.now() <= SESSION_REFRESH_ON_FOCUS_WINDOW_MS) {
        void refreshAndReschedule();
      }
    };

    async function refreshAndReschedule() {
      if (refreshing || cancelled) return;
      if (isStoredSessionIdleExpired(idleLimit)) return;
      refreshing = true;
      const nextAccessToken = await refreshAuthSession();
      refreshing = false;

      if (cancelled) return;
      if (nextAccessToken) {
        scheduleNextRefresh();
      } else {
        scheduleRefreshRetry();
      }
    }

    const canListenForVisibility =
      typeof document !== "undefined" &&
      typeof document.addEventListener === "function";

    const handleVisibilityChange = () => {
      if (!canListenForVisibility || document.visibilityState === "visible") {
        refreshIfExpiringSoon();
      }
    };

    const handleStorageChange = (event: StorageEvent) => {
      if (event.key === ACCESS_TOKEN_KEY || event.key === REFRESH_TOKEN_KEY) {
        scheduleNextRefresh();
      }
    };

    scheduleNextRefresh();
    window.addEventListener("focus", refreshIfExpiringSoon);
    window.addEventListener("storage", handleStorageChange);
    if (canListenForVisibility) {
      document.addEventListener("visibilitychange", handleVisibilityChange);
    }

    return () => {
      cancelled = true;
      clearRefreshTimer();
      window.removeEventListener("focus", refreshIfExpiringSoon);
      window.removeEventListener("storage", handleStorageChange);
      if (canListenForVisibility) {
        document.removeEventListener("visibilitychange", handleVisibilityChange);
      }
    };
  }, [user]);

  const currentUserId = user?.id ?? null;
  useEffect(() => {
    if (!currentUserId) return undefined;
    return subscribeCrossTabSession(currentUserId, getAccessToken, () => {
      clearTabSessionState();
      dispatchAuthState({
        user: null,
        loading: false,
        signOut: { reason: "explicit", userId: currentUserId },
      });
    });
  }, [currentUserId]);

  const authRequestInit = (): RequestInit =>
    usesCookieRefreshTransport()
      ? {
          credentials: "include",
          headers: { "X-Auth-Transport": "cookie" },
        }
      : {};

  const login = async (email: string, password: string) => {
    const result = await fetchJson<AuthTokens | PendingLoginResponse | TotpRequiredResponse>("/auth/login", {
      method: "POST",
      ...authRequestInit(),
      body: JSON.stringify({ email, password }),
    });

    if (isPendingLoginResponse(result)) {
      rememberPendingLogin(result);
      throw new PendingLoginError(result.pending_id, result.message);
    }
    if (isTotpRequiredResponse(result)) {
      throw new TotpRequiredError(result.challenge_id, result.message);
    }

    await saveTokens(result);
    const me = await fetchMe(result.access_token);
    applyPreferredLanguage(me);
    dispatchAuthState({ user: me, signOut: null });
    return me;
  };

  const completeTotp = async (challengeId: string, code: string) => {
    const result = await fetchJson<AuthTokens | PendingLoginResponse>("/auth/totp", {
      method: "POST",
      ...authRequestInit(),
      body: JSON.stringify({ challenge_id: challengeId, code }),
    });
    if (isPendingLoginResponse(result)) {
      rememberPendingLogin(result);
      throw new PendingLoginError(result.pending_id, result.message);
    }
    await saveTokens(result);
    const me = await fetchMe(result.access_token);
    applyPreferredLanguage(me);
    dispatchAuthState({ user: me, signOut: null });
    return me;
  };

  const refreshUser = useCallback(async () => {
    const accessToken = getAccessToken();
    if (!accessToken) return null;
    clearApiCache("/me");
    const me = await fetchMe(accessToken);
    if (getAccessTokenSubject(getAccessToken()) !== me.id) return null;
    dispatchAuthState({ user: me });
    return me;
  }, []);

  useEffect(() => {
    if (user?.role !== "patient"
      || user.password_change_required || user.totp_enrolment_required) return;
    let pending = false;
    const refresh = () => {
      if (pending || document.visibilityState === "hidden") return;
      pending = true;
      void refreshUser().catch(() => {  })
        .finally(() => { pending = false; });
    };
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    const timer = window.setInterval(refresh, 60_000);
    return () => {
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
      window.clearInterval(timer);
    };
  }, [user?.id, user?.role, user?.portal_mode, user?.password_change_required, user?.totp_enrolment_required, refreshUser]);

  const checkPending = async (pendingId: string): Promise<PendingLoginStatus> => {
    const pollSecret = pendingPollSecrets.get(pendingId);
    if (!pollSecret) return "rejected";
    try {
      const pendingHeaders: Record<string, string> = {
        Authorization: `Bearer ${pollSecret}`,
      };
      if (usesCookieRefreshTransport()) {
        pendingHeaders["X-Auth-Transport"] = "cookie";
      }
      const response = await fetchWithApiTimeout(buildApiUrl(`/auth/pending/${pendingId}`), {
        method: "GET",
        credentials: usesCookieRefreshTransport() ? "include" : "same-origin",
        headers: pendingHeaders,
      });
      if (response.status === 429) return "pending";
      if (response.status === 401) {
        pendingPollSecrets.delete(pendingId);
        return "rejected";
      }
      if (!response.ok) return "error";
      const result = (await response.json()) as {
        status: string;
        access_token?: string;
        refresh_token?: string;
        expires_in?: number;
      };
      if (
        result.status === "approved" &&
        result.access_token &&
        (usesCookieRefreshTransport() || result.refresh_token)
      ) {
        pendingPollSecrets.delete(pendingId);
        await saveTokens({
          access_token: result.access_token,
          refresh_token: result.refresh_token,
          token_type: "Bearer",
          expires_in: typeof result.expires_in === "number" && result.expires_in > 0 ? result.expires_in : 900,
        });
        const me = await fetchMe(result.access_token);
        applyPreferredLanguage(me);
        dispatchAuthState({ user: me, signOut: null });
        return "approved";
      }
      if (result.status === "rejected") {
        pendingPollSecrets.delete(pendingId);
        return "rejected";
      }
      return "pending";
    } catch {
      return "error";
    }
  };

  const endSession = async (reason: SignOutReason) => {
    const signedOutUserId = user?.id ?? null;
    const accessToken = getAccessToken();
    markApiSessionEnded(true);

    try {
      await revokeServerSession(accessToken);
    } finally {
      try {
        await clearTokens();
      } finally {
        dispatchAuthState({ user: null, signOut: { reason, userId: signedOutUserId } });
      }
    }
  };

  const logout = () => endSession("explicit");

  const idle = useIdleLogout(
    Boolean(user),
    () => void endSession("idle"),
    resolveIdleLogoutMinutes(import.meta.env.VITE_IDLE_LOGOUT_MINUTES, user?.idle_logout_minutes),
  );

  return (
    <AuthContext.Provider value={{ user, loading, signOut, login, logout, completeTotp, checkPending, refreshUser }}>
      {children}
      {user ? (
        <SessionIdleWarning
          user={user}
          deadline={idle.warningDeadline}
          onStay={idle.stayActive}
          onSignOut={() => void logout()}
        />
      ) : null}
    </AuthContext.Provider>
  );
}
