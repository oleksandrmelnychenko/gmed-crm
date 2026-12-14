import type { ContractItem } from "@/pages/contracts/model/types";

export function contractStartEditable(contract: Pick<ContractItem, "status"> | null | undefined): boolean {
  if (!contract) return true;
  return contract.status === "draft" || contract.status === "sent";
}
