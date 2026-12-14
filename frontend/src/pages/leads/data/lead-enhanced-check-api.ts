import { apiFetch } from "@/lib/api";

import { normalizeLeadEnhancedCheck } from "../model/enhanced-check";

export async function fetchLeadEnhancedCheck(leadId: string) {
  return normalizeLeadEnhancedCheck(
    await apiFetch<unknown>(`/leads/${encodeURIComponent(leadId)}/enhanced-check`, { forceFresh: true }),
  );
}
