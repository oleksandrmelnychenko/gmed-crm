import type { SignOut, SignOutReason } from "@/lib/auth";

export type LoginRedirectState = {
  from?: string;
  fromUserId?: string | null;
  reason?: SignOutReason;
};

type LocationLike = { pathname: string; search?: string; hash?: string };

export function loginRedirectState(
  signOut: SignOut | null | undefined,
  location: LocationLike,
): LoginRedirectState {
  if (signOut?.reason === "explicit") {
    return { reason: "explicit" };
  }
  return {
    from: `${location.pathname}${location.search ?? ""}${location.hash ?? ""}`,
    fromUserId: signOut?.userId ?? null,
    reason: signOut?.reason,
  };
}

function asState(state: unknown): LoginRedirectState {
  return state && typeof state === "object" ? (state as LoginRedirectState) : {};
}

function hasControlChar(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) return true;
  }
  return false;
}

export function resolveLoginRedirect(state: unknown, userId: string | null | undefined): string {
  const { from, fromUserId } = asState(state);
  if (
    typeof from !== "string" ||
    !from.startsWith("/") ||
    from.startsWith("//") ||
    from.startsWith("/\\") ||
    hasControlChar(from)
  ) {
    return "/";
  }
  if (fromUserId && fromUserId !== userId) {
    return "/";
  }
  return from;
}

const SIGN_OUT_NOTICE_KEY = "gmed.sign-out-notice";

export function rememberSignOutNotice(text: string): void {
  try {
    window.sessionStorage.setItem(SIGN_OUT_NOTICE_KEY, text);
  } catch {
    void 0;
  }
}

export function readSignOutNotice(): string | null {
  try {
    return window.sessionStorage.getItem(SIGN_OUT_NOTICE_KEY);
  } catch {
    return null;
  }
}

export function clearSignOutNotice(): void {
  try {
    window.sessionStorage.removeItem(SIGN_OUT_NOTICE_KEY);
  } catch {
    void 0;
  }
}

export function signOutReasonOf(state: unknown): SignOutReason | null {
  const { reason } = asState(state);
  return reason === "idle" || reason === "expired" || reason === "explicit" ? reason : null;
}
