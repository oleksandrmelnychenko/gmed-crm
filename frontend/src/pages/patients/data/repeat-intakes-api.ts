import { apiFetch } from "@/lib/api";

export type RepeatIntakeSummary = {
  id: string;
  created_at: string;
  updated_at?: string;
  concern?: string | null;
};

export function fetchRepeatIntakes(
  patientId: string,
  options?: { signal?: AbortSignal },
) {
  return apiFetch<RepeatIntakeSummary[]>(
    `/patients/${patientId}/repeat-intakes`,
    options?.signal ? { forceFresh: true, signal: options.signal } : { forceFresh: true },
  );
}

export function discardRepeatIntake(leadId: string) {
  return apiFetch<void>(`/leads/${leadId}/failed-flow`, {
    method: "POST",
    body: JSON.stringify({
      resolution: "archive",
      reason: "draft_discarded",
    }),
  });
}

export function discardOrderDraft(orderId: string, repeatLeadId?: string | null) {
  if (repeatLeadId) return discardRepeatIntake(repeatLeadId);

  return apiFetch<void>(`/orders/${orderId}/status`, {
    method: "POST",
    body: JSON.stringify({
      status: "cancelled",
      note: "draft_discarded",
    }),
  });
}
