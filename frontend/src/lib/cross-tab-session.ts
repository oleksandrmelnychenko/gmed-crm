import { getAccessTokenSubject } from "@/lib/api";
import { ACCESS_TOKEN_KEY } from "@/lib/auth-storage";

export type CrossTabSessionChange = "same" | "signed-out" | "switched";

export function crossTabSessionChange(currentUserId: string, storedAccessToken: string | null): CrossTabSessionChange {
  if (!storedAccessToken) return "signed-out";
  return getAccessTokenSubject(storedAccessToken) === currentUserId ? "same" : "switched";
}

export function subscribeCrossTabSession(
  currentUserId: string,
  readAccessToken: () => string | null,
  onChange: (change: Exclude<CrossTabSessionChange, "same">) => void,
): () => void {
  if (typeof window === "undefined") return () => undefined;
  let reported = false;
  const handleStorage = (event: StorageEvent) => {
    if (reported || (event.key !== null && event.key !== ACCESS_TOKEN_KEY)) return;
    const change = crossTabSessionChange(currentUserId, readAccessToken());
    if (change === "same") return;
    reported = true;
    onChange(change);
  };
  window.addEventListener("storage", handleStorage);
  return () => window.removeEventListener("storage", handleStorage);
}
