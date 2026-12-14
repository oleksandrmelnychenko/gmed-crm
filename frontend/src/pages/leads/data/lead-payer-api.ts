import { apiFetch } from "@/lib/api";

import {
  normalizePayerDeclarationResponse,
  type payerDeclarationPayload,
} from "../model/lead-payer";
import type { ParentBillingRoleBody } from "../model/parent-billing-role";

export async function fetchLeadPayerDeclaration(leadId: string) {
  return normalizePayerDeclarationResponse(
    await apiFetch<unknown>(`/leads/${leadId}/payer-declaration`, { forceFresh: true }),
  );
}

export async function saveLeadPayerDeclaration(
  leadId: string,
  payload: ReturnType<typeof payerDeclarationPayload>,
) {
  return normalizePayerDeclarationResponse(
    await apiFetch<unknown>(`/leads/${leadId}/payer-declaration`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  );
}

export async function saveLeadParentBillingRole(
  leadId: string,
  representativeId: string,
  body: ParentBillingRoleBody,
): Promise<ParentBillingRoleBody> {
  return apiFetch<ParentBillingRoleBody>(`/leads/${leadId}/representatives/${representativeId}/billing-role`, {
    method: "PUT",
    body: JSON.stringify(body),
  });
}
