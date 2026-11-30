import type { ContractItem } from "@/pages/contracts/model/types";

/**
 * Whether the wizard may change the framework contract's start date
 * («Начало действия договора», owner 2026-11-30): before a contract exists the
 * date is part of the draft; an existing contract keeps it editable while it
 * is not signed yet (draft or sent), because a signed contract never changes.
 */
export function contractStartEditable(contract: Pick<ContractItem, "status"> | null | undefined): boolean {
  if (!contract) return true;
  return contract.status === "draft" || contract.status === "sent";
}
