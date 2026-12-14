import { hasCapability, type Actor } from "@/lib/permissions";

export type ServicesPermissions = {
  canViewPage: boolean;
  canCreateService: boolean;
  canEditService: boolean;
  canEditProtectedServiceFields: boolean;
  canEditServiceCostEstimate: boolean;
};

export function servicesPermissions(actor?: Actor): ServicesPermissions {
  const canEdit = hasCapability(actor, "services.edit");
  return {
    canViewPage: hasCapability(actor, "services.view"),
    canCreateService: canEdit,
    canEditService: canEdit,
    canEditProtectedServiceFields: canEdit && hasCapability(actor, "providers.registry"),
    canEditServiceCostEstimate: canEdit,
  };
}

export function autoFilledCostEstimate(
  current: string,
  previousAuto: string,
  nextAuto: string,
): string {
  const untouched = !current.trim() || current === previousAuto;
  return untouched ? nextAuto : current;
}
