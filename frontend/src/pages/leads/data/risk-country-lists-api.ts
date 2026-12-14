import { apiFetch } from "@/lib/api";

import { normalizeRiskCountryLists } from "../model/enhanced-check";

export async function fetchRiskCountryLists() {
  return normalizeRiskCountryLists(await apiFetch<unknown>("/compliance/risk-countries", { forceFresh: true }));
}
