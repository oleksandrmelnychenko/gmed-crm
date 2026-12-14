import { apiFetch } from "@/lib/api";

import type {
  CreateResponse,
  InsuranceProviderItem,
  LinkedPatient,
  ProviderDetail,
  ProviderStaffRoleItem,
  ProviderSummary,
  ProviderTaxonomyNode,
  ProviderTaxonomyResponse,
  ProviderType,
  SpecializationItem,
} from "../model/types";

type JsonPayload = Record<string, unknown>;

const PROVIDER_LOOKUP_CACHE_TTL_MS = 60_000;
const PROVIDER_STATIC_META_CACHE_TTL_MS = 300_000;

function arrayOrEmpty<T>(value: unknown): T[] {
  return Array.isArray(value) ? (value as T[]) : [];
}

function recordOrEmpty(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function normalizeSpecializationItem<T extends SpecializationItem>(item: T): T {
  return {
    ...item,
    is_active: item.is_active ?? true,
    sort_order: item.sort_order ?? 1000,
    work_type_count: Number.isFinite(Number(item.work_type_count))
      ? Number(item.work_type_count)
      : 0,
  };
}

function normalizeInsuranceProviderItem(item: InsuranceProviderItem): InsuranceProviderItem {
  return {
    ...item,
    name: item.name ?? "",
    is_active: item.is_active ?? true,
  };
}

function normalizeTaxonomyNode<T extends ProviderTaxonomyNode>(node: T): T {
  return {
    ...node,
    parent_id: node.parent_id ?? null,
    level: node.level ?? "type",
    provider_kind: node.provider_kind ?? "medical",
    name_de: node.name_de ?? null,
    name_ru: node.name_ru ?? null,
    description: node.description ?? null,
    filter_keys: arrayOrEmpty<string>(node.filter_keys),
    is_leaf: node.is_leaf ?? node.level === "type",
    is_assignable: node.is_assignable ?? node.level === "type",
    is_active: node.is_active ?? true,
    sort_order: node.sort_order ?? 1000,
  };
}

function normalizeNullableTaxonomyNode(value: unknown) {
  return value && typeof value === "object"
    ? normalizeTaxonomyNode(value as ProviderTaxonomyNode)
    : null;
}

function normalizeProviderDetail(raw: ProviderDetail): ProviderDetail {
  return {
    ...raw,
    organization_level: raw.organization_level || "organization",
    parent_provider_id: raw.parent_provider_id ?? null,
    parent_provider_name: raw.parent_provider_name ?? null,
    opening_hours: raw.opening_hours ?? null,
    taxonomy_node_id: raw.taxonomy_node_id ?? raw.taxonomy_node?.id ?? null,
    taxonomy_node_ids: arrayOrEmpty<string>(raw.taxonomy_node_ids),
    taxonomy_filter_ids: arrayOrEmpty<string>(raw.taxonomy_filter_ids),
    taxonomy_node: normalizeNullableTaxonomyNode(raw.taxonomy_node),
    taxonomy_path: arrayOrEmpty<ProviderTaxonomyNode>(raw.taxonomy_path).map(normalizeTaxonomyNode),
    taxonomy_attributes: recordOrEmpty(raw.taxonomy_attributes),
    internal_rating: raw.internal_rating ?? null,
    internal_rating_note: raw.internal_rating_note ?? null,
    specializations: arrayOrEmpty<ProviderDetail["specializations"][number]>(raw.specializations).map(normalizeSpecializationItem),
    insurance_providers: arrayOrEmpty<ProviderDetail["insurance_providers"][number]>(raw.insurance_providers).map(normalizeInsuranceProviderItem),
    contacts: arrayOrEmpty<ProviderDetail["contacts"][number]>(raw.contacts),
    doctors: arrayOrEmpty<ProviderDetail["doctors"][number]>(raw.doctors).map((doctor) => ({
      ...doctor,
      first_name: doctor.first_name ?? null,
      last_name: doctor.last_name ?? null,
      display_name: doctor.display_name ?? doctor.name ?? null,
      role_code: doctor.role_code ?? null,
      role_label: doctor.role_label ?? null,
      subrole: doctor.subrole ?? null,
      gender: doctor.gender === "male" || doctor.gender === "female" ? doctor.gender : "unknown",
      opening_hours: doctor.opening_hours ?? null,
      specializations: arrayOrEmpty<ProviderDetail["doctors"][number]["specializations"][number]>(doctor.specializations).map(normalizeSpecializationItem),
      insurance_providers: arrayOrEmpty<ProviderDetail["doctors"][number]["insurance_providers"][number]>(doctor.insurance_providers).map(normalizeInsuranceProviderItem),
      contacts: arrayOrEmpty<ProviderDetail["doctors"][number]["contacts"][number]>(doctor.contacts),
      relationships: arrayOrEmpty<ProviderDetail["doctors"][number]["relationships"][number]>(doctor.relationships),
      linked_patients: arrayOrEmpty<LinkedPatient>(doctor.linked_patients),
    })),
    services: arrayOrEmpty<ProviderDetail["services"][number]>(raw.services).map((service) => ({
      ...service,
      taxonomy_node_id: service.taxonomy_node_id ?? service.taxonomy_node?.id ?? null,
      taxonomy_node: normalizeNullableTaxonomyNode(service.taxonomy_node),
      taxonomy_attributes: recordOrEmpty(service.taxonomy_attributes),
      price: String(service.price ?? ""),
      price_type: service.price_type || "fixed",
      price_from: service.price_from === null || service.price_from === undefined ? null : String(service.price_from),
      price_to: service.price_to === null || service.price_to === undefined ? null : String(service.price_to),
      currency: service.currency || "EUR",
    })),
    staff: arrayOrEmpty<ProviderDetail["staff"][number]>(raw.staff).map((staff) => ({
      ...staff,
      first_name: staff.first_name ?? null,
      last_name: staff.last_name ?? null,
      department: staff.department ?? null,
      gender: staff.gender === "male" || staff.gender === "female" ? staff.gender : "unknown",
      opening_hours: staff.opening_hours ?? null,
      contacts: arrayOrEmpty<ProviderDetail["staff"][number]["contacts"][number]>(staff.contacts),
    })),
    children: arrayOrEmpty<ProviderDetail["children"][number]>(raw.children),
    linked_patients: arrayOrEmpty<ProviderDetail["linked_patients"][number]>(raw.linked_patients),
    interactions: arrayOrEmpty<ProviderDetail["interactions"][number]>(raw.interactions),
  };
}

function postJson<T>(path: string, payload: JsonPayload) {
  return apiFetch<T>(path, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

function post(path: string) {
  return apiFetch<void>(path, { method: "POST" });
}

export function fetchProviders(path: string, signal?: AbortSignal) {
  return apiFetch<unknown>(path, {
    cacheTtlMs: PROVIDER_LOOKUP_CACHE_TTL_MS,
    signal,
  }).then((rows) => {
    if (!Array.isArray(rows)) {
      throw new Error("Invalid providers response");
    }
    return (rows as ProviderSummary[]).map((provider) => ({
      ...provider,
      organization_level: provider.organization_level || "organization",
      parent_provider_id: provider.parent_provider_id ?? null,
      parent_provider_name: provider.parent_provider_name ?? null,
      opening_hours: provider.opening_hours ?? null,
      taxonomy_node_id: provider.taxonomy_node_id ?? provider.taxonomy_node?.id ?? null,
      taxonomy_node_ids: arrayOrEmpty<string>(provider.taxonomy_node_ids),
      taxonomy_filter_ids: arrayOrEmpty<string>(provider.taxonomy_filter_ids),
      taxonomy_node: normalizeNullableTaxonomyNode(provider.taxonomy_node),
      taxonomy_path: arrayOrEmpty<ProviderTaxonomyNode>(provider.taxonomy_path).map(normalizeTaxonomyNode),
      taxonomy_attributes: recordOrEmpty(provider.taxonomy_attributes),
      internal_rating: provider.internal_rating ?? null,
      internal_rating_note: provider.internal_rating_note ?? null,
      staff_count: Number.isFinite(provider.staff_count) ? provider.staff_count : undefined,
      specializations: arrayOrEmpty<ProviderSummary["specializations"][number]>(provider.specializations).map(normalizeSpecializationItem),
      insurance_providers: arrayOrEmpty<ProviderSummary["insurance_providers"][number]>(provider.insurance_providers).map(normalizeInsuranceProviderItem),
      doctor_insurance_providers: arrayOrEmpty<InsuranceProviderItem>(provider.doctor_insurance_providers).map(normalizeInsuranceProviderItem),
    }));
  });
}

export function fetchSpecializations(includeInactive = false, forceFresh = false) {
  const path = includeInactive
    ? "/providers/specializations?include_inactive=true"
    : "/providers/specializations";
  return apiFetch<SpecializationItem[]>(path, {
    cacheTtlMs: PROVIDER_STATIC_META_CACHE_TTL_MS,
    forceFresh,
  }).then((items) =>
    items.map(normalizeSpecializationItem),
  );
}

export function fetchSpecializationsForAdmin() {
  return fetchSpecializations(true, true);
}

export function fetchInsuranceProviders(includeInactive = false) {
  const path = includeInactive
    ? "/providers/insurance-providers?include_inactive=true"
    : "/providers/insurance-providers";
  return apiFetch<InsuranceProviderItem[]>(path).then((items) =>
    items.map(normalizeInsuranceProviderItem),
  );
}

export function fetchProviderTaxonomy(providerType?: ProviderType, signal?: AbortSignal) {
  const query = providerType ? `?provider_type=${providerType}` : "";
  return apiFetch<unknown>(`/providers/taxonomy${query}`, { signal }).then((raw): ProviderTaxonomyResponse => {
    if (Array.isArray(raw)) {
      const leaves = raw.map((item) => normalizeTaxonomyNode(item as ProviderTaxonomyNode));
      return { nodes: leaves, leaves };
    }
    const payload = recordOrEmpty(raw);
    const nodes = arrayOrEmpty<ProviderTaxonomyNode>(payload.nodes).map(normalizeTaxonomyNode);
    const leaves = arrayOrEmpty<ProviderTaxonomyNode>(payload.leaves).map(normalizeTaxonomyNode);
    return {
      nodes: nodes.length ? nodes : leaves,
      leaves: leaves.length ? leaves : nodes.filter((node) => node.level === "type"),
    };
  });
}

export function createSpecialization(payload: JsonPayload) {
  return postJson<CreateResponse>("/providers/specializations", payload);
}

export function updateSpecialization(specializationId: string, payload: JsonPayload) {
  return postJson<void>(`/providers/specializations/${specializationId}/update`, payload);
}

export function setSpecializationActive(specializationId: string, active: boolean) {
  return post(`/providers/specializations/${specializationId}/${active ? "activate" : "deactivate"}`);
}

export function deleteSpecialization(specializationId: string) {
  return post(`/providers/specializations/${specializationId}/delete`);
}

export function fetchProviderStaffRoles(includeInactive = false) {
  const path = includeInactive
    ? "/providers/staff-roles?include_inactive=true"
    : "/providers/staff-roles";
  return apiFetch<ProviderStaffRoleItem[]>(path);
}

export function fetchProviderDetail(id: string, signal?: AbortSignal) {
  return apiFetch<ProviderDetail>(`/providers/${id}`, { signal }).then(normalizeProviderDetail);
}

export function createProvider(payload: JsonPayload) {
  return postJson<CreateResponse>("/providers", payload);
}

export function updateProvider(id: string, payload: JsonPayload) {
  return postJson<void>(`/providers/${id}/update`, payload);
}

export function setProviderActive(id: string, active: boolean) {
  return post(`/providers/${id}/${active ? "activate" : "deactivate"}`);
}

export function deleteProvider(id: string) {
  return post(`/providers/${id}/delete`);
}

export function saveProviderDoctor(
  providerId: string,
  doctorId: string,
  payload: JsonPayload,
) {
  const path = doctorId
    ? `/providers/${providerId}/doctors/${doctorId}/update`
    : `/providers/${providerId}/doctors`;
  return postJson<void>(path, payload);
}

export function deleteProviderDoctor(providerId: string, doctorId: string) {
  return post(`/providers/${providerId}/doctors/${doctorId}/delete`);
}

export function saveProviderDoctorRelationship(
  providerId: string,
  doctorId: string,
  relationshipId: string,
  payload: JsonPayload,
) {
  const path = relationshipId
    ? `/providers/${providerId}/doctors/${doctorId}/relationships/${relationshipId}/update`
    : `/providers/${providerId}/doctors/${doctorId}/relationships`;
  return postJson<CreateResponse | void>(path, payload);
}

export function deleteProviderDoctorRelationship(
  providerId: string,
  doctorId: string,
  relationshipId: string,
) {
  return post(`/providers/${providerId}/doctors/${doctorId}/relationships/${relationshipId}/delete`);
}

export function saveProviderStaff(
  providerId: string,
  staffId: string,
  payload: JsonPayload,
) {
  const path = staffId
    ? `/providers/${providerId}/staff/${staffId}/update`
    : `/providers/${providerId}/staff`;
  return postJson<void>(path, payload);
}

export function deleteProviderStaff(providerId: string, staffId: string) {
  return post(`/providers/${providerId}/staff/${staffId}/delete`);
}

export function createProviderStaffRole(payload: JsonPayload) {
  return postJson<CreateResponse>("/providers/staff-roles", payload);
}

export function updateProviderStaffRole(roleId: string, payload: JsonPayload) {
  return postJson<void>(`/providers/staff-roles/${roleId}/update`, payload);
}

export function setProviderStaffRoleActive(roleId: string, active: boolean) {
  return post(`/providers/staff-roles/${roleId}/${active ? "activate" : "deactivate"}`);
}

export function saveProviderService(
  providerId: string,
  serviceId: string,
  payload: JsonPayload,
) {
  const path = serviceId
    ? `/providers/${providerId}/services/${serviceId}/update`
    : `/providers/${providerId}/services`;
  return postJson<void>(path, payload);
}

export function deleteProviderService(providerId: string, serviceId: string) {
  return post(`/providers/${providerId}/services/${serviceId}/delete`);
}
