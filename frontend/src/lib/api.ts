import { uiText } from "@/lib/i18n";
import { BILLING_API_ERROR_KEYS } from "@/lib/billing-api-errors";
import { ORDER_API_ERROR_KEYS } from "@/lib/order-api-errors";
import { CARE_API_ERROR_KEYS } from "@/lib/care-api-errors";
import { getPortalPatientId } from "@/lib/portal-patient-context";

import {
  clearPersistedAuthTokens,
  getStoredAccessToken,
  getStoredRefreshToken,
  hasStoredAuthTokens,
  persistAuthTokens,
  usesCookieRefreshTransport,
} from "@/lib/auth-storage";

const CLIENT_API_ORIGIN =
  (import.meta.env?.VITE_API_BASE_URL as string | undefined)?.replace(/\/+$/, "") ?? "";
const API_PREFIX = "/api/v1";
const AUTH_REFRESH_LOCK_NAME = "gmed-auth-refresh";
export const AUTH_SESSION_EXPIRED_EVENT = "gmed:auth-session-expired";
// Raised when the API answers 403 `password_change_required`: the session is
// valid but confined to the password-change endpoints (see auth middleware).
export const AUTH_PASSWORD_CHANGE_REQUIRED_EVENT = "gmed:auth-password-change-required";
// Raised when the API answers 403 `totp_enrolment_required`: the role must use
// a second factor and the session reaches only the two-factor setup.
export const AUTH_TOTP_ENROLMENT_REQUIRED_EVENT = "gmed:auth-totp-enrolment-required";
export const DEFAULT_API_TIMEOUT_MS = 20_000;

type ApiErrorBody = {
  error?: string;
  message?: string;
  [key: string]: unknown;
};

type ApiFetchInit = RequestInit & {
  cacheTtlMs?: number;
  forceFresh?: boolean;
  skipDedupe?: boolean;
  timeoutMs?: number;
};

type ApiFileFetchInit = RequestInit & {
  timeoutMs?: number;
};

type ApiRequestErrorOptions = {
  status?: number;
  code?: string;
  body?: ApiErrorBody | null;
  cause?: unknown;
};

type BrowserLockManager = {
  request<T>(
    name: string,
    options: { mode?: "exclusive" | "shared" },
    callback: () => T | Promise<T>,
  ): Promise<T>;
};

export class ApiRequestError extends Error {
  status?: number;
  code?: string;
  body?: ApiErrorBody | null;
  cause?: unknown;

  constructor(message: string, options: ApiRequestErrorOptions = {}) {
    super(message);
    this.name = "ApiRequestError";
    this.status = options.status;
    this.code = options.code;
    this.body = options.body;
    this.cause = options.cause;
  }
}

export function getAccessToken() {
  return getStoredAccessToken();
}

/**
 * Reads that only a signed-in session makes (the portal's and the topbar's
 * polling: `/me/*`, notices, messages, announcements). After the session
 * ended in this tab they are refused here instead of answering 401 one by
 * one (QA 2026-11-16 verify-D F3: 13 × 401 after «Выход»).
 */
const SESSION_ONLY_PATH = /^\/(?:me|notifications|messages|announcements)(?:[/?]|$)/;
let apiSessionEnded = false;

let apiSessionUserId: string | null = null;

/** The session ended (sign-out) or started again (sign-in, refreshed tokens). */
export function markApiSessionEnded(ended: boolean) {
  apiSessionEnded = ended;
}

/**
 * The signed-in user the app shows (null when signed out): a new user (a
 * stored session, a sign-in in another tab) lifts the stop; the same user
 * re-rendering while the sign-out runs does not.
 */
export function noteApiSessionUser(userId: string | null) {
  if (userId && userId !== apiSessionUserId) apiSessionEnded = false;
  apiSessionUserId = userId;
}

function sessionEndedError() {
  return new ApiRequestError(uiText("api_request_cancelled"), { status: 401, code: "session_ended" });
}

function getRefreshToken() {
  return getStoredRefreshToken();
}

function getBrowserLockManager() {
  if (typeof navigator === "undefined") return null;
  return (navigator as Navigator & { locks?: BrowserLockManager }).locks ?? null;
}

function parseJwtPayload(token: string): Record<string, unknown> | null {
  const [, payload] = token.split(".");
  if (!payload || typeof globalThis.atob !== "function") return null;

  try {
    const normalized = payload.replace(/-/g, "+").replace(/_/g, "/");
    const padded = normalized.padEnd(
      normalized.length + ((4 - (normalized.length % 4)) % 4),
      "=",
    );
    const binary = globalThis.atob(padded);
    const bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0));
    const json = new TextDecoder().decode(bytes);
    const parsed = JSON.parse(json) as unknown;
    return parsed && typeof parsed === "object"
      ? parsed as Record<string, unknown>
      : null;
  } catch {
    return null;
  }
}

/** The account (`sub`) an access token belongs to, without verifying it. */
export function getAccessTokenSubject(token = getAccessToken()): string | null {
  if (!token) return null;
  const sub = parseJwtPayload(token)?.sub;
  return typeof sub === "string" && sub ? sub : null;
}

export function getAccessTokenExpiresAtMs(token = getAccessToken()) {
  if (!token) return null;
  const exp = parseJwtPayload(token)?.exp;
  if (typeof exp !== "number" || !Number.isFinite(exp) || exp <= 0) {
    return null;
  }
  return exp * 1000;
}

function dispatchPasswordChangeRequired() {
  if (typeof window === "undefined" || typeof window.dispatchEvent !== "function") {
    return;
  }
  window.dispatchEvent(new Event(AUTH_PASSWORD_CHANGE_REQUIRED_EVENT));
}

function dispatchTotpEnrolmentRequired() {
  if (typeof window === "undefined" || typeof window.dispatchEvent !== "function") {
    return;
  }
  window.dispatchEvent(new Event(AUTH_TOTP_ENROLMENT_REQUIRED_EVENT));
}

function dispatchAuthSessionExpired() {
  if (typeof window === "undefined" || typeof window.dispatchEvent !== "function") {
    return;
  }
  window.dispatchEvent(new Event(AUTH_SESSION_EXPIRED_EVENT));
}

async function clearAuthTokens(forceSessionExpiredEvent = false) {
  const hadTokens = hasStoredAuthTokens();
  markApiSessionEnded(true);
  try {
    await clearPersistedAuthTokens();
  } finally {
    if (hadTokens || forceSessionExpiredEvent) {
      dispatchAuthSessionExpired();
    }
  }
}

let refreshInFlight: Promise<string | null> | null = null;

async function tryRefreshAccessToken(timeoutMs = DEFAULT_API_TIMEOUT_MS): Promise<string | null> {
  if (refreshInFlight) return refreshInFlight;

  const cookieTransport = usesCookieRefreshTransport();
  const initialAccessToken = getAccessToken();
  const initialRefreshToken = getRefreshToken();
  if (!cookieTransport && !initialRefreshToken) {
    await clearAuthTokens();
    jsonCache.clear();
    return null;
  }
  if (cookieTransport && !initialAccessToken && !initialRefreshToken) {
    await clearAuthTokens();
    jsonCache.clear();
    return null;
  }

  const refreshWithCurrentToken = async () => {
    try {
      const currentAccessToken = getAccessToken();
      const refreshToken = getRefreshToken();

      if (!cookieTransport) {
        if (!refreshToken) {
          await clearAuthTokens();
          jsonCache.clear();
          return null;
        }
        if (refreshToken !== initialRefreshToken) {
          return getAccessToken();
        }
      } else {
        if (!currentAccessToken && !refreshToken) {
          await clearAuthTokens();
          jsonCache.clear();
          return null;
        }
        // Another tab finished refreshing while we waited for the exclusive Web Lock.
        if (currentAccessToken && currentAccessToken !== initialAccessToken) {
          return currentAccessToken;
        }
      }

      const refreshHeaders: Record<string, string> = {
        "Content-Type": "application/json",
      };
      if (cookieTransport) {
        refreshHeaders["X-Auth-Transport"] = "cookie";
      }

      const res = await fetchWithApiTimeout(buildApiUrl("/auth/refresh"), {
        method: "POST",
        credentials: cookieTransport ? "include" : "same-origin",
        headers: refreshHeaders,
        body: JSON.stringify(refreshToken ? { refresh_token: refreshToken } : {}),
      }, timeoutMs);
      if (!res.ok) {
        await clearAuthTokens();
        jsonCache.clear();
        return null;
      }
      const tokens = (await res.json()) as { access_token?: string; refresh_token?: string };
      if (!tokens.access_token || (!cookieTransport && !tokens.refresh_token)) {
        await clearAuthTokens();
        jsonCache.clear();
        return null;
      }
      if (
        (!cookieTransport && getRefreshToken() !== refreshToken) ||
        (cookieTransport &&
          (getAccessToken() !== currentAccessToken || getRefreshToken() !== refreshToken))
      ) {
        jsonCache.clear();
        return getAccessToken();
      }
      await persistAuthTokens(tokens.access_token, tokens.refresh_token ?? null);
      markApiSessionEnded(false);
      jsonCache.clear();
      return tokens.access_token;
    } catch {
      return null;
    }
  };

  const lockManager = getBrowserLockManager();
  refreshInFlight = (lockManager
    ? lockManager.request(AUTH_REFRESH_LOCK_NAME, { mode: "exclusive" }, refreshWithCurrentToken)
    : refreshWithCurrentToken()
  ).finally(() => {
    refreshInFlight = null;
  });

  return refreshInFlight;
}

export function refreshAuthSession(timeoutMs = DEFAULT_API_TIMEOUT_MS) {
  return tryRefreshAccessToken(timeoutMs);
}

function shouldRefreshAccessTokenBeforeRequest(leewayMs: number) {
  const expiresAtMs = getAccessTokenExpiresAtMs();
  return expiresAtMs !== null && expiresAtMs - Date.now() <= leewayMs;
}

function isAuthEndpoint(path: string) {
  return path.startsWith("/auth/") || path === "/auth";
}

function normalizeApiPath(path: string) {
  return `${API_PREFIX}${path.startsWith("/") ? path : `/${path}`}`;
}

function resolveApiBaseOrigin() {
  if (CLIENT_API_ORIGIN) {
    return CLIENT_API_ORIGIN;
  }
  if (typeof window !== "undefined" && window.location?.origin) {
    return window.location.origin;
  }
  return "http://localhost";
}

function applySearchParams(
  url: URL,
  params?: Record<string, string | number | boolean | null | undefined>,
) {
  if (!params) return;
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null) continue;
    url.searchParams.set(key, String(value));
  }
}

export function buildApiUrl(
  path: string,
  params?: Record<string, string | number | boolean | null | undefined>,
) {
  const url = new URL(normalizeApiPath(path), resolveApiBaseOrigin());
  applySearchParams(url, params);
  if (CLIENT_API_ORIGIN) {
    return url.toString();
  }
  return `${url.pathname}${url.search}${url.hash}`;
}

function buildApiHeaders(init: RequestInit = {}) {
  const token = getAccessToken();
  const headers = new Headers(init.headers);
  if (token) headers.set("Authorization", `Bearer ${token}`);
  const patientId = getPortalPatientId(getAccessTokenSubject(token));
  if (patientId) headers.set("X-Patient-Id", patientId);
  if (!headers.has("Content-Type") && init.body && !(init.body instanceof FormData)) {
    headers.set("Content-Type", "application/json");
  }
  return headers;
}

const RATE_LIMIT_MAX_RETRIES = 3;
const RATE_LIMIT_DEFAULT_BACKOFF_MS = 1000;
const RATE_LIMIT_MAX_BACKOFF_MS = 10_000;

function cancelledRequestError() {
  return new ApiRequestError(uiText("api_request_cancelled"), { code: "aborted" });
}

function isAbortError(error: unknown) {
  return error instanceof Error && error.name === "AbortError";
}

function timeoutError(timeoutMs: number) {
  const seconds = Math.max(1, Math.round(timeoutMs / 1000));
  return new ApiRequestError(uiText("api_request_timeout", undefined, { seconds }), {
    code: "timeout",
  });
}

export async function fetchWithApiTimeout(
  url: string,
  init: RequestInit = {},
  timeoutMs = DEFAULT_API_TIMEOUT_MS,
): Promise<Response> {
  const callerSignal = init.signal;
  if (callerSignal?.aborted) {
    throw cancelledRequestError();
  }

  if (timeoutMs <= 0) {
    try {
      return await fetch(url, init);
    } catch (error) {
      if (isAbortError(error)) {
        throw cancelledRequestError();
      }
      throw new ApiRequestError(uiText("api_network_error"), {
        code: "network",
        cause: error,
      });
    }
  }

  const controller = new AbortController();
  let timedOut = false;
  const timeoutId = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, timeoutMs);

  const abortFromCaller = () => {
    controller.abort();
  };
  callerSignal?.addEventListener("abort", abortFromCaller, { once: true });

  try {
    return await fetch(url, { ...init, signal: controller.signal });
  } catch (error) {
    if (timedOut) {
      throw timeoutError(timeoutMs);
    }
    if (callerSignal?.aborted || isAbortError(error)) {
      throw cancelledRequestError();
    }
    throw new ApiRequestError(uiText("api_network_error"), {
      code: "network",
      cause: error,
    });
  } finally {
    clearTimeout(timeoutId);
    callerSignal?.removeEventListener("abort", abortFromCaller);
  }
}

function waitForRetryDelay(ms: number, signal?: AbortSignal | null) {
  if (ms <= 0) return Promise.resolve();
  if (signal?.aborted) return Promise.reject(cancelledRequestError());

  return new Promise<void>((resolve, reject) => {
    const timeoutId = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);

    function onAbort() {
      clearTimeout(timeoutId);
      signal?.removeEventListener("abort", onAbort);
      reject(cancelledRequestError());
    }

    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

function parseRetryAfterMs(header: string | null) {
  if (!header) return null;
  const seconds = Number(header);
  if (Number.isFinite(seconds) && seconds >= 0) {
    return Math.min(seconds * 1000, RATE_LIMIT_MAX_BACKOFF_MS);
  }
  const dateMs = Date.parse(header);
  if (!Number.isNaN(dateMs)) {
    return Math.min(Math.max(dateMs - Date.now(), 0), RATE_LIMIT_MAX_BACKOFF_MS);
  }
  return null;
}

function isRateLimitRetryableMethod(init: RequestInit) {
  const method = requestMethod(init);
  return method === "GET" || method === "HEAD";
}

async function fetchWithRateLimitRetry(
  url: string,
  init: RequestInit,
  timeoutMs: number,
  attempt = 0,
): Promise<Response> {
  const res = await fetchWithApiTimeout(url, init, timeoutMs);
  if (
    res.status !== 429 ||
    !isRateLimitRetryableMethod(init) ||
    attempt >= RATE_LIMIT_MAX_RETRIES
  ) {
    return res;
  }
  const retryAfterMs = parseRetryAfterMs(res.headers.get("retry-after"));
  const backoffMs = retryAfterMs ?? RATE_LIMIT_DEFAULT_BACKOFF_MS * 2 ** attempt;
  await waitForRetryDelay(backoffMs, init.signal);
  return fetchWithRateLimitRetry(url, init, timeoutMs, attempt + 1);
}

const JSON_CACHE_MAX_ENTRIES = 160;

type JsonCacheEntry = {
  expiresAt: number;
  value: unknown;
};

const jsonCache = new Map<string, JsonCacheEntry>();
type InFlightJsonGet = {
  generation: number;
  request: Promise<unknown>;
  token: symbol;
};

const inFlightJsonGets = new Map<string, InFlightJsonGet>();
let jsonCacheGeneration = 0;

function requestMethod(init: RequestInit) {
  return (init.method ?? "GET").toUpperCase();
}

function isCacheableJsonGet(init: RequestInit) {
  return (
    requestMethod(init) === "GET" &&
    !init.body &&
    init.cache !== "no-store"
  );
}

function abortErrorForSignal(signal: AbortSignal): unknown {
  if (signal.reason !== undefined) return signal.reason;
  return new DOMException("The operation was aborted.", "AbortError");
}

/**
 * Allows an individual caller to cancel waiting on a shared deduplicated GET
 * without aborting the underlying network request for other mounted callers.
 */
function raceWithAbortSignal<T>(
  promise: Promise<T>,
  signal?: AbortSignal | null,
): Promise<T> {
  if (!signal) return promise;
  if (signal.aborted) {
    // Prevent unhandled rejection if the shared promise fails later.
    promise.catch(() => {});
    return Promise.reject(abortErrorForSignal(signal));
  }
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => reject(abortErrorForSignal(signal));
    signal.addEventListener("abort", onAbort, { once: true });
    promise.then(
      (value) => {
        signal.removeEventListener("abort", onAbort);
        resolve(value);
      },
      (error) => {
        signal.removeEventListener("abort", onAbort);
        reject(error);
      },
    );
  });
}

function headersCacheKey(headers: Headers) {
  return Array.from(headers.entries())
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([key, value]) => `${key}:${value}`)
    .join("\n");
}

function jsonRequestCacheKey(url: string, headers: Headers) {
  return `${url}\n${headersCacheKey(headers)}`;
}

function cloneJsonPayload<T>(value: T): T {
  if (value == null || typeof value !== "object") return value;
  if (typeof structuredClone === "function") {
    try {
      return structuredClone(value);
    } catch {
      return value;
    }
  }
  return value;
}

function rememberJsonCache(key: string, value: unknown, ttlMs?: number) {
  if (!ttlMs || ttlMs <= 0) return;
  if (jsonCache.has(key)) jsonCache.delete(key);
  jsonCache.set(key, {
    expiresAt: Date.now() + ttlMs,
    value: cloneJsonPayload(value),
  });
  if (jsonCache.size <= JSON_CACHE_MAX_ENTRIES) return;
  const oldestKey = jsonCache.keys().next().value;
  if (oldestKey) jsonCache.delete(oldestKey);
}

function readFreshJsonCache(key: string) {
  const cached = jsonCache.get(key);
  if (!cached) return undefined;
  if (cached.expiresAt <= Date.now()) {
    jsonCache.delete(key);
    return undefined;
  }
  return cloneJsonPayload(cached.value);
}

export function clearApiCache(pathPrefix?: string) {
  jsonCacheGeneration += 1;

  if (!pathPrefix) {
    jsonCache.clear();
    inFlightJsonGets.clear();
    return;
  }

  const urlPrefix = buildApiUrl(pathPrefix);
  for (const key of jsonCache.keys()) {
    if (key.startsWith(urlPrefix)) {
      jsonCache.delete(key);
    }
  }
  for (const key of inFlightJsonGets.keys()) {
    if (key.startsWith(urlPrefix)) {
      inFlightJsonGets.delete(key);
    }
  }
}

async function readApiErrorBody(res: Response): Promise<ApiErrorBody | null> {
  const raw = await res.text().catch(() => "");
  try {
    const parsed: unknown = JSON.parse(raw);
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      return parsed as ApiErrorBody;
    }
  } catch {
    // Axum's JSON extractor returns validation failures as plain text.
  }
  if (res.status === 422 && res.headers.get("content-type")?.startsWith("text/plain") && raw.trim()) {
    return { error: "invalid_request", message: raw.trim().slice(0, 1000) };
  }
  return null;
}

// Server codes that every screen shows the same way, in the user's language.
const LOCALIZED_API_ERRORS: Record<string, string> = {
  // A document out for electronic signature cannot get a new version or be archived.
  signature_pending: "api_signature_pending",
  // Sanctions and blocked-country gate (crates/server/src/sanctions/gate.rs).
  sanctions_confirmed: "api_sanctions_confirmed",
  sanctions_review_pending: "api_sanctions_review_pending",
  blocked_country: "api_blocked_country",
  // DSGVO register (crates/server/src/routes/admin_compliance.rs, me.rs).
  privacy_request_open_exists: "api_privacy_request_open_exists",
  own_privacy_request_open_exists: "api_own_privacy_request_open_exists",
  erasure_blocked_by_retention: "api_erasure_blocked_by_retention",
  erasure_blocked_by_open_business: "api_erasure_blocked_by_open_business",
  // Portal release of an archived or file-less document (documents.rs).
  document_archived_not_releasable: "api_document_archived_not_releasable",
  // A stored document whose file is gone (documents.rs, me.rs, interpreters.rs; QA T6-09, T9-10).
  document_file_missing: "api_document_file_missing",
  // Every upload: the shared file check (file_sniff.rs) and an unreadable or too large file (QA T3-08).
  upload_active_content: "api_upload_active_content",
  upload_blocked_type: "api_upload_blocked_type",
  upload_content_mismatch: "api_upload_content_mismatch",
  upload_unsafe_archive: "api_upload_unsafe_archive",
  upload_refused: "api_upload_refused",
  upload_read_failed: "api_upload_read_failed",
  upload_too_large: "api_upload_too_large",
  // The file types a supplier invoice or a concierge receipt takes (documents.rs, concierge_expenses.rs).
  invoice_file_type_not_allowed: "api_invoice_file_type_not_allowed",
  receipt_file_type_not_allowed: "api_receipt_file_type_not_allowed",
  // A new version that would print the same as the current one (documents.rs, QA 2026-11-16 S2-1).
  no_changes: "api_document_no_changes",
  // DSGVO consent and the confidentiality release follow signed documents only (patients.rs).
  legal_status_requires_signed_document: "api_patients_legal_status_requires_signed_document",
  // "Compliance completed" after a revoked consent (patients.rs).
  compliance_requires_active_consents: "api_compliance_requires_active_consents",
  // A file whose generated translation was sent or signed keeps both (documents.rs).
  document_translation_delivery_protected: "api_document_translation_delivery_protected",
  // The adult consent form is refused for a minor: the child's form is signed by the parents (documents.rs).
  minor_consent_form_required: "api_minor_consent_form_required",
  // A minor's own login while the parents have access (lead_portal_intake.rs, lead_portal_account.rs).
  lead_request_guardian_only: "api_lead_request_guardian_only",
  minor_own_login_closed: "api_minor_own_login_closed",
  // A patient cabinet staff closed (patient_portal_closure.rs, owner decision 2026-11-30).
  portal_closed: "api_portal_closed",
  // The payer declaration's phone (lead_payer.rs, field `phone`).
  payer_phone_invalid: "api_payer_phone_invalid",
  // A second open translation request into one language (patient_document_requests.rs, documents.rs).
  translation_request_active_exists: "api_translation_request_active_exists",
  // An IP allow-list entry that is no IP address or network (admin_security.rs).
  ip_whitelist_cidr_invalid: "api_ip_whitelist_cidr_invalid",
  // Trusted contacts of a lead (leads.rs, lead_representatives.rs): a guardian of a minor needs
  // the custody "guardian"; a new or changed phone number needs six digits.
  relation_guardian_needs_custody: "api_relation_guardian_needs_custody",
  relation_parent_under_guardianship: "api_relation_parent_under_guardianship",
  trusted_contact_phone_invalid: "api_trusted_contact_phone_invalid",
  // A parent or representative entered by staff is of full age, as in the cabinet.
  trusted_contact_representative_minor: "api_trusted_contact_representative_minor",
  // A minor patient without a parent or guardian (patients.rs, QA T6-09).
  minor_requires_guardian: "api_minor_requires_guardian",
  // The identity document's dates and country on the staff profile (services/identity_document.rs, QA T6-09).
  id_issued_on_future: "api_id_issued_on_future",
  id_issued_on_too_early: "api_id_issued_on_too_early",
  id_issued_on_before_birth: "api_id_issued_on_before_birth",
  id_valid_until_before_issue: "api_id_valid_until_before_issue",
  id_issuing_country_invalid: "api_id_issuing_country_invalid",
  // Orders, contracts, quotes and the service catalogues (lib/order-api-errors.ts).
  ...ORDER_API_ERROR_KEYS,
  // Internal notes and re-billing waivers (lib/billing-api-errors.ts).
  ...BILLING_API_ERROR_KEYS,
  // Appointment requests, reminders, the order signature (lib/care-api-errors.ts).
  ...CARE_API_ERROR_KEYS,
};

/** The text and number fields of an error body, as placeholders of its localized message (e.g. {order_total_label}). */
function apiErrorValues(body: ApiErrorBody | null): Record<string, string | number> {
  const values: Record<string, string | number> = { countries_label: "" };
  for (const [key, value] of Object.entries(body ?? {})) {
    if (typeof value === "string" || typeof value === "number") values[key] = value;
  }
  return values;
}

function localizedApiErrorKey(body: ApiErrorBody | null | undefined) {
  const code = body?.error;
  return code && Object.hasOwn(LOCALIZED_API_ERRORS, code) ? LOCALIZED_API_ERRORS[code] : undefined;
}

/** Whether the error's message is already the translated text of its server code. */
export function isLocalizedApiError(error: unknown): error is ApiRequestError {
  return error instanceof ApiRequestError && Boolean(localizedApiErrorKey(error.body));
}

/**
 * The translated text of an error body's server code, for requests made
 * without `apiFetch` (an upload with progress); undefined for an unknown code.
 */
export function localizedApiErrorText(body: ApiErrorBody | null | undefined): string | undefined {
  const localized = localizedApiErrorKey(body);
  return localized ? uiText(localized, undefined, apiErrorValues(body ?? null)) : undefined;
}

function apiErrorMessage(body: ApiErrorBody | null, res: Response) {
  const localized = localizedApiErrorKey(body);
  if (localized) {
    return uiText(localized, undefined, apiErrorValues(body));
  }
  // The server's 423 carries no code of its own (QA 2026-11-01).
  if (res.status === 423 && /restricted/i.test(body?.message ?? "")) {
    return uiText("api_patient_processing_restricted");
  }
  return body?.message ?? body?.error ?? `${res.status} ${res.statusText}`;
}

async function readApiJsonResponse<T>(res: Response): Promise<T> {
  if (!res.ok) {
    const body = await readApiErrorBody(res);
    const message = apiErrorMessage(body, res);
    if (res.status === 403 && body?.error === "password_change_required") {
      dispatchPasswordChangeRequired();
    }
    if (res.status === 403 && body?.error === "totp_enrolment_required") {
      dispatchTotpEnrolmentRequired();
    }
    if (res.status === 429) {
      throw new ApiRequestError(
        message || uiText("api_rate_limited"),
        { status: res.status, code: body?.error || "rate_limited", body },
      );
    }
    throw new ApiRequestError(message, {
      status: res.status,
      code: body?.error ?? "http_error",
      body,
    });
  }

  if (res.status === 204) {
    return undefined as T;
  }

  return res.json() as Promise<T>;
}

function parseContentDispositionFilename(header: string | null) {
  if (!header) return null;

  const utf8Match = header.match(/filename\*=UTF-8''([^;]+)/i);
  if (utf8Match?.[1]) {
    try {
      return decodeURIComponent(utf8Match[1]);
    } catch {
      return utf8Match[1];
    }
  }

  const quotedMatch = header.match(/filename="([^"]+)"/i);
  if (quotedMatch?.[1]) {
    return quotedMatch[1];
  }

  const plainMatch = header.match(/filename=([^;]+)/i);
  return plainMatch?.[1]?.trim().replace(/^"|"$/g, "") ?? null;
}

export async function apiFetch<T>(path: string, init: ApiFetchInit = {}): Promise<T> {
  const {
    cacheTtlMs,
    forceFresh = false,
    skipDedupe = false,
    timeoutMs = DEFAULT_API_TIMEOUT_MS,
    ...requestInit
  } = init;
  if (apiSessionEnded && SESSION_ONLY_PATH.test(path)) throw sessionEndedError();
  const headers = buildApiHeaders(requestInit);
  const url = buildApiUrl(path);
  const method = requestMethod(requestInit);
  const isProtectedRequest = !isAuthEndpoint(path);
  const canRetryAuth = headers.has("Authorization") && isProtectedRequest;

  if (canRetryAuth && shouldRefreshAccessTokenBeforeRequest(30_000)) {
    const newAccessToken = await tryRefreshAccessToken(timeoutMs);
    if (newAccessToken) {
      headers.set("Authorization", `Bearer ${newAccessToken}`);
    }
  }

  const canCacheGet = isCacheableJsonGet(requestInit);
  const callerSignal = requestInit.signal;
  const cacheKey = canCacheGet ? jsonRequestCacheKey(url, headers) : "";

  if (canCacheGet && callerSignal?.aborted) {
    throw abortErrorForSignal(callerSignal);
  }

  if (canCacheGet && !forceFresh) {
    const cached = readFreshJsonCache(cacheKey);
    if (cached !== undefined) return cached as T;

    if (!skipDedupe) {
      const inFlight = inFlightJsonGets.get(cacheKey);
      if (inFlight?.generation === jsonCacheGeneration) {
        const result = await raceWithAbortSignal(inFlight.request, callerSignal);
        return cloneJsonPayload(result) as T;
      }
    }
  }

  const requestGeneration = jsonCacheGeneration;
  // Shared cacheable GETs decouple the underlying fetch from any single
  // caller's AbortSignal so one unmount never cancels another mounted caller.
  const fetchInit: RequestInit = canCacheGet
    ? { ...requestInit, signal: undefined, headers }
    : { ...requestInit, headers };
  const request = (async () => {
    let res = await fetchWithRateLimitRetry(url, fetchInit, timeoutMs);

    if (res.status === 401 && isProtectedRequest) {
      if (canRetryAuth) {
        const newAccessToken = await tryRefreshAccessToken(timeoutMs);
        if (newAccessToken) {
          const retriedHeaders = new Headers(headers);
          retriedHeaders.set("Authorization", `Bearer ${newAccessToken}`);
          res = await fetchWithRateLimitRetry(
            url,
            { ...fetchInit, headers: retriedHeaders },
            timeoutMs,
          );
        }
        if (res.status === 401 && hasStoredAuthTokens()) {
          await clearAuthTokens();
          jsonCache.clear();
        }
      } else {
        // Another browser tab can clear shared tokens while this tab still has
        // an authenticated React tree mounted. Leave the protected workspace
        // instead of showing unrelated validation errors.
        await clearAuthTokens(true);
        jsonCache.clear();
      }
    }

    const payload = await readApiJsonResponse<T>(res);
    if (canCacheGet && requestGeneration === jsonCacheGeneration) {
      rememberJsonCache(cacheKey, payload, cacheTtlMs);
    } else if (!["GET", "HEAD", "OPTIONS"].includes(method)) {
      clearApiCache();
    }
    return payload;
  })();

  if (!canCacheGet || skipDedupe) {
    return canCacheGet ? raceWithAbortSignal(request, callerSignal) : request;
  }

  const requestToken = Symbol(cacheKey);
  inFlightJsonGets.set(cacheKey, {
    generation: requestGeneration,
    request,
    token: requestToken,
  });
  const cleanup = () => {
    const current = inFlightJsonGets.get(cacheKey);
    if (current?.token === requestToken) {
      inFlightJsonGets.delete(cacheKey);
    }
  };
  void request.then(cleanup, cleanup);
  const result = await raceWithAbortSignal(request, callerSignal);
  return cloneJsonPayload(result) as T;
}

export function buildApiWebSocketUrl(
  path: string,
  params?: Record<string, string | number | boolean | null | undefined>,
) {
  if (params && Object.keys(params).some((key) => /^(?:access_)?token$/i.test(key))) {
    throw new Error("Bearer tokens must not be placed in WebSocket URLs");
  }
  const url = new URL(normalizeApiPath(path), resolveApiBaseOrigin());
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  applySearchParams(url, params);
  return url.toString();
}

export async function getWebSocketAccessToken() {
  if (shouldRefreshAccessTokenBeforeRequest(30_000)) {
    return refreshAuthSession();
  }
  return getAccessToken();
}

export function openAuthenticatedApiWebSocket(
  path: string,
  token: string,
  params?: Record<string, string | number | boolean | null | undefined>,
) {
  const socket = new WebSocket(buildApiWebSocketUrl(path, params));
  const patientId = getPortalPatientId(getAccessTokenSubject(token));
  socket.addEventListener(
    "open",
    () => socket.send(JSON.stringify({ type: "auth", token, ...(patientId ? { patient_id: patientId } : {}) })),
    { once: true },
  );
  return socket;
}

export async function apiFetchFile(path: string, init: ApiFileFetchInit = {}) {
  const { timeoutMs = DEFAULT_API_TIMEOUT_MS, ...requestInit } = init;
  const headers = buildApiHeaders(requestInit);
  const url = buildApiUrl(path);
  const canRetryAuth = headers.has("Authorization") && !isAuthEndpoint(path);

  if (canRetryAuth && shouldRefreshAccessTokenBeforeRequest(30_000)) {
    const newAccessToken = await tryRefreshAccessToken(timeoutMs);
    if (newAccessToken) {
      headers.set("Authorization", `Bearer ${newAccessToken}`);
    }
  }

  let res = await fetchWithRateLimitRetry(url, { ...requestInit, headers }, timeoutMs);

  if (res.status === 401 && canRetryAuth) {
    const newAccessToken = await tryRefreshAccessToken(timeoutMs);
    if (newAccessToken) {
      const retriedHeaders = new Headers(headers);
      retriedHeaders.set("Authorization", `Bearer ${newAccessToken}`);
      res = await fetchWithRateLimitRetry(
        url,
        { ...requestInit, headers: retriedHeaders },
        timeoutMs,
      );
    } else {
      await clearAuthTokens();
      jsonCache.clear();
    }
  }

  if (!res.ok) {
    const body = await res.json().catch(() => null) as ApiErrorBody | null;
    const message = apiErrorMessage(body, res);
    if (res.status === 429) {
      throw new ApiRequestError(
        message || uiText("api_rate_limited"),
        { status: res.status, code: body?.error || "rate_limited", body },
      );
    }
    throw new ApiRequestError(message, {
      status: res.status,
      code: body?.error ?? "http_error",
      body,
    });
  }

  return {
    blob: await res.blob(),
    contentType: res.headers.get("content-type") ?? "",
    filename: parseContentDispositionFilename(res.headers.get("content-disposition")),
  };
}

export function downloadBlob(blob: Blob, filename: string) {
  const objectUrl = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = objectUrl;
  anchor.download = filename || "download";
  anchor.rel = "noopener noreferrer";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  globalThis.setTimeout(() => URL.revokeObjectURL(objectUrl), 60_000);
}

export async function downloadApiFile(
  path: string,
  fallbackFilename: string,
  init: ApiFileFetchInit = {},
) {
  const { blob, filename } = await apiFetchFile(path, init);
  const resolvedFilename = filename || fallbackFilename;
  downloadBlob(blob, resolvedFilename);
  return resolvedFilename;
}
