import { apiFetch, clearApiCache } from "@/lib/api";
import { reorderAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";

import type {
  AgencyServiceRemovalResult,
  CatalogRemovalResult,
  CatalogTaxProfile,
  PriceVersionKind,
  ServicePackage,
  TaxProfile,
} from "../model/types";

export { reorderAgencyServices };

export async function fetchFinanceCatalogData(): Promise<{
  taxProfiles: TaxProfile[];
  catalogRows: CatalogTaxProfile[];
  servicePackages: ServicePackage[];
  agencyServices: AgencyServiceItem[];
}> {
  const [taxProfiles, catalogRows, servicePackages, agencyServices] =
    await Promise.all([
      apiFetch<TaxProfile[]>("/tax-profiles"),
      apiFetch<CatalogTaxProfile[]>("/tax-profiles/catalog"),
      apiFetch<ServicePackage[]>("/service-packages"),
      apiFetch<AgencyServiceItem[]>("/agency-services"),
    ]);
  return { taxProfiles, catalogRows, servicePackages, agencyServices };
}

export async function fetchAgencyServicesFresh(): Promise<AgencyServiceItem[]> {
  return apiFetch<AgencyServiceItem[]>("/agency-services", { forceFresh: true });
}

export async function saveTaxProfile(
  profileId: string | null,
  payload: Record<string, unknown>,
): Promise<void> {
  await apiFetch(profileId ? `/tax-profiles/${profileId}` : "/tax-profiles", {
    method: "POST",
    body: JSON.stringify(payload),
  });
  clearApiCache("/tax-profiles");
}

export async function removeTaxProfile(
  profileId: string,
): Promise<CatalogRemovalResult> {
  const result = await apiFetch<CatalogRemovalResult>(
    `/tax-profiles/${profileId}`,
    {
      method: "DELETE",
    },
  );
  clearApiCache("/tax-profiles");
  return result;
}

export async function saveServicePackage(
  packageId: string | null,
  payload: Record<string, unknown>,
): Promise<void> {
  await apiFetch(
    packageId ? `/service-packages/${packageId}` : "/service-packages",
    {
      method: "POST",
      body: JSON.stringify(payload),
    },
  );
  clearApiCache("/service-packages");
}

export async function removeServicePackage(
  packageId: string,
): Promise<CatalogRemovalResult> {
  const result = await apiFetch<CatalogRemovalResult>(
    `/service-packages/${packageId}`,
    {
      method: "DELETE",
    },
  );
  clearApiCache("/service-packages");
  return result;
}

export async function saveAgencyService(
  serviceId: string | null,
  payload: Record<string, unknown>,
): Promise<void> {
  await apiFetch(
    serviceId ? `/agency-services/${serviceId}/update` : "/agency-services",
    {
      method: "POST",
      body: JSON.stringify(payload),
    },
  );
  clearApiCache("/agency-services");
}

export async function removeAgencyService(
  serviceId: string,
): Promise<AgencyServiceRemovalResult> {
  const result = await apiFetch<AgencyServiceRemovalResult>(
    `/agency-services/${serviceId}`,
    {
      method: "DELETE",
    },
  );
  clearApiCache("/agency-services");
  return result;
}

export async function savePriceVersion(
  kind: PriceVersionKind,
  parentId: string,
  versionId: string | null,
  payload: Record<string, unknown>,
): Promise<void> {
  const basePath =
    kind === "agency-service"
      ? `/agency-services/${parentId}/price-versions`
      : `/service-packages/${parentId}/price-versions`;
  await apiFetch(versionId ? `${basePath}/${versionId}` : basePath, {
    method: "POST",
    body: JSON.stringify(payload),
  });
  clearApiCache("/agency-services");
  clearApiCache("/service-packages");
}

export async function removePriceVersion(
  kind: PriceVersionKind,
  parentId: string,
  versionId: string,
): Promise<void> {
  const basePath =
    kind === "agency-service"
      ? `/agency-services/${parentId}/price-versions`
      : `/service-packages/${parentId}/price-versions`;
  await apiFetch(`${basePath}/${versionId}`, { method: "DELETE" });
  clearApiCache("/agency-services");
  clearApiCache("/service-packages");
}
