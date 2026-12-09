import { apiFetch } from "@/lib/api";

export type TotpStatus = { enrolled: boolean; required: boolean };

export function fetchTotpStatus() {
  return apiFetch<TotpStatus>("/me/totp", { cache: "no-store" });
}
