export const LINK_STORAGE_KEY = "gmed-payer-link";
export const SESSION_STORAGE_KEY = "gmed-payer-session";

export type StorageLike = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export function browserSessionStorage(): StorageLike | null {
  try {
    return typeof window === "undefined" ? null : window.sessionStorage;
  } catch {
    return null;
  }
}

export class PayerSecrets {
  private readonly memory = new Map<string, string | null>();
  private readonly storage: StorageLike | null;

  constructor(storage: StorageLike | null) {
    this.storage = storage;
  }

  get(key: string): string | null {
    if (this.memory.has(key)) return this.memory.get(key) ?? null;
    try {
      return this.storage?.getItem(key) || null;
    } catch {
      return null;
    }
  }

  set(key: string, value: string | null): void {
    this.memory.set(key, value || null);
    try {
      if (value) this.storage?.setItem(key, value);
      else this.storage?.removeItem(key);
    } catch {
      void 0;
    }
  }
}

const LINK_TOKEN = /^[0-9a-f]{32,256}$/i;

export function linkTokenFromHash(hash: string): string | null {
  const raw = hash.replace(/^#/, "").trim();
  return LINK_TOKEN.test(raw) ? raw : null;
}

export function captureLinkToken(hash: string, secrets: PayerSecrets): string | null {
  const raw = hash.replace(/^#/, "").trim();
  if (!raw) return secrets.get(LINK_STORAGE_KEY);
  const token = linkTokenFromHash(raw);
  if (!token) return null;
  if (secrets.get(LINK_STORAGE_KEY) !== token) secrets.set(SESSION_STORAGE_KEY, null);
  secrets.set(LINK_STORAGE_KEY, token);
  return token;
}

export const LANG_STORAGE_KEY = "gmed-payer-link-lang";

export type PayerPageLang = "de" | "en" | "uk" | "ru";

const PAGE_LANGS: readonly PayerPageLang[] = ["de", "en", "ru"];

export function browserLocalStorage(): StorageLike | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

export function readPayerPageLang(storage: StorageLike | null): PayerPageLang | null {
  try {
    const stored = storage?.getItem(LANG_STORAGE_KEY);
    return (PAGE_LANGS as readonly string[]).includes(stored ?? "") ? (stored as PayerPageLang) : null;
  } catch {
    return null;
  }
}

export function storePayerPageLang(storage: StorageLike | null, lang: PayerPageLang): void {
  try {
    storage?.setItem(LANG_STORAGE_KEY, lang);
  } catch {
    void 0;
  }
}

export function fatalPageLang(chosen: PayerPageLang | null, linkLang: PayerPageLang | null): PayerPageLang {
  return chosen ?? linkLang ?? "de";
}

export type PayerErrorKind =
  | "link_incomplete"
  | "link_invalid"
  | "link_revoked"
  | "link_expired"
  | "link_locked"
  | "session"
  | "consent_required"
  | "submitted"
  | "rate_limited"
  | "mail_failed"
  | "network"
  | "other";

export function payerErrorKind(status: number, code: string): PayerErrorKind {
  switch (code) {
    case "link_missing":
      return "link_incomplete";
    case "link_invalid":
    case "link_revoked":
    case "link_expired":
    case "link_locked":
      return code;
    case "session_required":
    case "session_expired":
      return "session";
    case "payer_consent_required":
      return "consent_required";
    case "payer_submitted":
      return "submitted";
    case "code_rate_limited":
      return "rate_limited";
  }
  if (code.startsWith("mail_")) return "mail_failed";
  if (status === 0) return "network";
  if (status === 423) return "link_locked";
  if (status === 410) return "link_revoked";
  if (status === 401) return "link_invalid";
  if (status === 429) return "rate_limited";
  return "other";
}

export type FatalKind = "link_incomplete" | "link_invalid" | "link_revoked" | "link_expired" | "link_locked";

const FATAL_KINDS: ReadonlySet<PayerErrorKind> = new Set([
  "link_incomplete",
  "link_invalid",
  "link_revoked",
  "link_expired",
  "link_locked",
]);

export function isFatalKind(kind: PayerErrorKind): kind is FatalKind {
  return FATAL_KINDS.has(kind);
}

type ErrorTexts = {
  linkIncomplete: string;
  linkInvalid: string;
  linkRevoked: string;
  linkExpired: string;
  linkLocked: string;
  sessionExpired: string;
  privacyFirst: string;
  alreadySubmitted: string;
  tooManyRequests: string;
  mailFailed: string;
  networkError: string;
  unexpectedError: string;
};

export function payerErrorMessage(kind: PayerErrorKind, text: ErrorTexts): string {
  switch (kind) {
    case "link_incomplete":
      return text.linkIncomplete;
    case "link_invalid":
      return text.linkInvalid;
    case "link_revoked":
      return text.linkRevoked;
    case "link_expired":
      return text.linkExpired;
    case "link_locked":
      return text.linkLocked;
    case "session":
      return text.sessionExpired;
    case "consent_required":
      return text.privacyFirst;
    case "submitted":
      return text.alreadySubmitted;
    case "rate_limited":
      return text.tooManyRequests;
    case "mail_failed":
      return text.mailFailed;
    case "network":
      return text.networkError;
    default:
      return text.unexpectedError;
  }
}

type CodeTexts = ErrorTexts & {
  codeFormat: string;
  codeInvalid: (attemptsLeft: number | null) => string;
  codeExpired: string;
  codeTooManyAttempts: string;
  codeRateLimited: (seconds: number | null) => string;
};

function numberOf(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? Math.max(0, Math.round(value)) : null;
}

export function codeErrorMessage(status: number, code: string, body: Record<string, unknown>, text: CodeTexts): string {
  if (code === "code_invalid") return text.codeInvalid(numberOf(body.attempts_left));
  if (code === "code_expired") return body.reason === "too_many_attempts" ? text.codeTooManyAttempts : text.codeExpired;
  if (code === "code_rate_limited") return text.codeRateLimited(numberOf(body.retry_after_seconds));
  return payerErrorMessage(payerErrorKind(status, code), text);
}

export type CodeProblem =
  | { kind: "format" }
  | { kind: "refused"; status: number; code: string; body: Record<string, unknown> };

export function codeProblemMessage(problem: CodeProblem, text: CodeTexts): string {
  return problem.kind === "format" ? text.codeFormat : codeErrorMessage(problem.status, problem.code, problem.body, text);
}

export function codeWaiting(info: { code_pending?: boolean | null; code_sent_at: string | null }): boolean {
  return info.code_pending ?? Boolean(info.code_sent_at);
}

export function secondsLeft(untilMs: number | null, nowMs: number): number {
  if (untilMs === null) return 0;
  return Math.max(0, Math.ceil((untilMs - nowMs) / 1000));
}

export function resendAllowedAt(sentAt: string | null, resendAfterSeconds: number | null, nowMs: number): number | null {
  const wait = (resendAfterSeconds ?? 60) * 1000;
  if (!sentAt) return nowMs + wait;
  const sent = Date.parse(sentAt);
  return Number.isFinite(sent) ? Math.min(sent + wait, nowMs + wait) : nowMs + wait;
}

export function codeDigits(value: string): string {
  return value.replace(/\D/g, "").slice(0, 6);
}

export const CODE_POLL_INTERVAL_MS = 5_000;
export const CODE_POLL_LIMIT_MS = 15 * 60_000;

export type CodePollOptions = {
  ask: () => Promise<{ code_pending?: boolean | null; code_sent_at?: string | null }>;
  onPending: (sentAt: string | null) => void;
  onFatal: (kind: FatalKind) => void;
  isHidden: () => boolean;
  onVisibilityChange: (listener: () => void) => () => void;
  intervalMs?: number;
  limitMs?: number;
};

export function startCodeStatusPoll(options: CodePollOptions): () => void {
  const interval = options.intervalMs ?? CODE_POLL_INTERVAL_MS;
  const deadline = Date.now() + (options.limitMs ?? CODE_POLL_LIMIT_MS);
  let stopped = false;
  let asking = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const clear = () => {
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
  };
  const idle = () => stopped || options.isHidden() || Date.now() >= deadline;
  const schedule = () => {
    clear();
    if (!idle()) timer = setTimeout(() => void ask(), interval);
  };
  async function ask() {
    timer = undefined;
    if (idle()) return;
    asking = true;
    try {
      const status = await options.ask();
      if (stopped) return;
      if (status.code_pending) {
        stop();
        options.onPending(status.code_sent_at ?? null);
        return;
      }
    } catch (cause) {
      if (stopped) return;
      const failure = cause && typeof cause === "object" ? (cause as { status?: unknown; code?: unknown }) : null;
      if (failure && typeof failure.status === "number") {
        const kind = payerErrorKind(failure.status, typeof failure.code === "string" ? failure.code : "");
        if (isFatalKind(kind)) {
          stop();
          options.onFatal(kind);
          return;
        }
        if (failure.status === 404) {
          stop();
          return;
        }
      }
    } finally {
      asking = false;
    }
    schedule();
  }
  const visibilityChanged = () => {
    if (stopped) return;
    if (options.isHidden()) clear();
    else if (!asking && timer === undefined) void ask();
  };
  const unsubscribe = options.onVisibilityChange(visibilityChanged);
  function stop() {
    if (stopped) return;
    stopped = true;
    clear();
    unsubscribe();
  }
  schedule();
  return stop;
}
