import { apiFetch, clearApiCache } from "@/lib/api";
import {
  SERVICE_LOOKUPS_CACHE_TTL_MS,
  openServiceOrders,
  type PatientOption,
  type ProviderOption,
  type ServiceOrderOption,
  type StaffConciergeService,
  type StaffOption,
} from "@/pages/concierge/service-form";
import { fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

import {
  STAFF_SERVICES_CACHE_TTL_MS,
  buildServicesPath,
} from "../model/services-page-model";
import type { ConciergeServiceUpdatePayload } from "../model/types";

export function clearStaffServicesCache() {
  clearApiCache("/concierge-services");
}

export async function fetchStaffServices(filters: {
  search: string;
  mineOnly: boolean;
  taxonomyNodeId: string;
  patientId?: string;
  orderId?: string;
}): Promise<StaffConciergeService[]> {
  return apiFetch<StaffConciergeService[]>(buildServicesPath(filters), {
    cacheTtlMs: STAFF_SERVICES_CACHE_TTL_MS,
  });
}

export async function fetchStaffServiceById(
  serviceId: string,
): Promise<StaffConciergeService> {
  return apiFetch<StaffConciergeService>(
    `/concierge-services/${encodeURIComponent(serviceId)}`,
    { forceFresh: true },
  );
}

export async function fetchStaffServiceLookups(canCreateService: boolean): Promise<{
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  conciergeStaff: StaffOption[];
}> {
  const [patientRows, providerRows, staffRows, taxonomy] = await Promise.all([
    canCreateService
      ? apiFetch<PatientOption[]>("/patients?active_only=true", {
          cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
        })
      : Promise.resolve([]),
    canCreateService
      ? apiFetch<ProviderOption[]>(
          "/providers?provider_type=non_medical&active_only=true",
          {
            cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
          },
        )
      : Promise.resolve([]),
    canCreateService
      ? apiFetch<StaffOption[]>("/appointments/meta/staff", {
          cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
        })
      : Promise.resolve([]),
    fetchProviderTaxonomy("non_medical"),
  ]);

  return {
    patients: patientRows,
    providers: providerRows.filter((provider) => provider.provider_type === "non_medical"),
    taxonomyNodes: taxonomy.nodes.filter((node) => node.is_active),
    conciergeStaff: staffRows.filter((member) => member.role === "concierge"),
  };
}

export async function fetchOpenOrdersForServicePatient(
  patientId: string,
): Promise<ServiceOrderOption[]> {
  const rows = await apiFetch<ServiceOrderOption[]>(
    `/orders?patient_id=${encodeURIComponent(patientId)}`,
  );
  return openServiceOrders(rows);
}

export async function updateStaffService(
  serviceId: string,
  payload: ConciergeServiceUpdatePayload,
): Promise<StaffConciergeService> {
  return apiFetch<StaffConciergeService>(`/concierge-services/${serviceId}/update`, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

export async function updateStaffServiceOrderLink(
  serviceId: string,
  orderId: string | null,
): Promise<StaffConciergeService> {
  return apiFetch<StaffConciergeService>(`/concierge-services/${serviceId}/order`, {
    method: "POST",
    body: JSON.stringify({ order_id: orderId }),
  });
}
