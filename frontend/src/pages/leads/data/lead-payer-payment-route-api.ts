import { apiFetch } from "@/lib/api";

import { normalizePayerDeclarationResponse } from "../model/lead-payer";

export async function saveLeadPayerPaymentRoute(leadId: string, patch: Record<string, string | boolean | null>) {
  return normalizePayerDeclarationResponse(
    await apiFetch<unknown>(`/leads/${leadId}/payer-declaration/payment-route`, {
      method: "POST",
      body: JSON.stringify(patch),
    }),
  );
}
