import { getAccessTokenSubject } from "@/lib/api";
import { ACCESS_TOKEN_KEY } from "@/lib/auth-storage";

/**
 * What another tab did to the session this tab shows: nothing (a token
 * refresh of the same account), a sign-out, or a sign-in of another account.
 */
export type CrossTabSessionChange = "same" | "signed-out" | "switched";

export function crossTabSessionChange(currentUserId: string, storedAccessToken: string | null): CrossTabSessionChange {
  if (!storedAccessToken) return "signed-out";
  return getAccessTokenSubject(storedAccessToken) === currentUserId ? "same" : "switched";
}

/**
 * Watches the shared access token (`storage` events fire only for changes
 * made by other tabs) and reports a sign-out or an account switch there, so
 * this tab drops the data of `currentUserId` at once (F-038).
 */
export function subscribeCrossTabSession(
  currentUserId: string,
  readAccessToken: () => string | null,
  onChange: (change: Exclude<CrossTabSessionChange, "same">) => void,
): () => void {
  if (typeof window === "undefined") return () => undefined;
  let reported = false;
  const handleStorage = (event: StorageEvent) => {
    // `key === null`: another tab cleared the whole storage.
    if (reported || (event.key !== null && event.key !== ACCESS_TOKEN_KEY)) return;
    const change = crossTabSessionChange(currentUserId, readAccessToken());
    if (change === "same") return;
    reported = true;
    onChange(change);
  };
  window.addEventListener("storage", handleStorage);
  return () => window.removeEventListener("storage", handleStorage);
}
