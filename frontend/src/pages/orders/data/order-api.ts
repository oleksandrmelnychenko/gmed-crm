import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import type { BillingReversalPreview, IssuedCreditNote } from "@/lib/billing-reversal";
import { fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

import type {
  CreateResponse,
  DoctorOption,
  ExternalInvoiceAllocationWorkspace,
  OrderDebtQueueItem,
  OrderDetail,
  OrderEconomics,
  OrderSummary,
  PassportComplianceStatus,
  PatientAssignmentOption,
  PatientOption,
  PatientOrderRecheck,
  ProviderDetailResponse,
  ProviderOption,
  SupportingDocumentOption,
  WorkflowChecklistResponse,
} from "../model/types";

type JsonPayload = Record<string, unknown>;

const ORDER_LOOKUPS_CACHE_TTL_MS = 60_000;

export type OrderDirectory = {
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
};

export type OrderWorkspacePayload = {
  detail: OrderDetail;
  documents: SupportingDocumentOption[];
  workflow: WorkflowChecklistResponse | null;
  assignments: PatientAssignmentOption[];
};

function postJson<T>(path: string, payload: JsonPayload) {
  return apiFetch<T>(path, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

function post(path: string) {
  return apiFetch<void>(path, { method: "POST" });
}

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : {};
}

function stringValue(value: unknown, fallback = "") {
  return typeof value === "string" ? value : fallback;
}

function nullableStringValue(value: unknown): string | null {
  return typeof value === "string" ? value : null;
}

function booleanValue(value: unknown, fallback = false) {
  return typeof value === "boolean" ? value : fallback;
}

function numberValue(value: unknown, fallback = 0) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function stringArray(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string")
    : [];
}

function passportStatusValue(value: unknown): PassportComplianceStatus {
  return value === "valid" || value === "expiring" || value === "expired"
    ? value
    : "unknown";
}

export function normalizePatientOrderRecheck(value: unknown): PatientOrderRecheck {
  const payload = asRecord(value);
  const documentAlerts = asRecord(payload.document_alerts);
  const debtManagement = asRecord(payload.debt_management);
  const latestWorkflow = asRecord(debtManagement.latest_workflow);
  const checks = Array.isArray(payload.checks)
    ? payload.checks.map((item) => {
        const check = asRecord(item);
        return {
          key: stringValue(check.key, "unknown"),
          label: stringValue(check.label),
          passed: booleanValue(check.passed),
          blocking_for: stringValue(check.blocking_for),
          status: passportStatusValue(check.status),
          expiry: nullableStringValue(check.expiry),
          days_until_expiry:
            typeof check.days_until_expiry === "number" ? check.days_until_expiry : null,
        };
      })
    : [];
  const missingDocuments = Array.isArray(documentAlerts.missing_documents)
    ? documentAlerts.missing_documents.map((item) => {
        const document = asRecord(item);
        return {
          key: stringValue(document.key, "unknown"),
          label: stringValue(document.label),
        };
      })
    : [];

  return {
    requires_recheck: booleanValue(payload.requires_recheck),
    can_create_order: booleanValue(payload.can_create_order),
    reason: nullableStringValue(payload.reason),
    base_data_ready: booleanValue(payload.base_data_ready),
    compliance_ready: booleanValue(payload.compliance_ready),
    confidentiality_release_ready: booleanValue(payload.confidentiality_release_ready),
    identity_ready: booleanValue(payload.identity_ready),
    document_pack_ready: booleanValue(payload.document_pack_ready),
    contract_ready: booleanValue(payload.contract_ready),
    debt_hold: booleanValue(payload.debt_hold),
    passport_status: passportStatusValue(payload.passport_status),
    passport_expired: booleanValue(payload.passport_expired),
    passport_expiring: booleanValue(payload.passport_expiring),
    passport_expiry: nullableStringValue(payload.passport_expiry),
    passport_days_until_expiry:
      typeof payload.passport_days_until_expiry === "number"
        ? payload.passport_days_until_expiry
        : null,
    overdue_invoice_count: numberValue(payload.overdue_invoice_count),
    outstanding_balance: nullableStringValue(payload.outstanding_balance),
    debt_management:
      payload.debt_management && typeof payload.debt_management === "object"
        ? {
            blocking: booleanValue(debtManagement.blocking),
            blocking_reason: nullableStringValue(debtManagement.blocking_reason),
            overdue_invoice_count: numberValue(debtManagement.overdue_invoice_count),
            outstanding_balance: stringValue(debtManagement.outstanding_balance, "0"),
            latest_workflow:
              debtManagement.latest_workflow && typeof debtManagement.latest_workflow === "object"
                ? {
                    order_id: stringValue(latestWorkflow.order_id),
                    order_number: stringValue(latestWorkflow.order_number),
                    status: stringValue(latestWorkflow.status),
                    effective_status: stringValue(latestWorkflow.effective_status),
                    blocking: booleanValue(latestWorkflow.blocking),
                    note: nullableStringValue(latestWorkflow.note),
                    owner_user_id: nullableStringValue(latestWorkflow.owner_user_id),
                    owner_name: nullableStringValue(latestWorkflow.owner_name),
                    next_review_at: nullableStringValue(latestWorkflow.next_review_at),
                    last_contact_at: nullableStringValue(latestWorkflow.last_contact_at),
                    resolution_note: nullableStringValue(latestWorkflow.resolution_note),
                    resolved_at: nullableStringValue(latestWorkflow.resolved_at),
                    resolved_by: nullableStringValue(latestWorkflow.resolved_by),
                    resolved_by_name: nullableStringValue(latestWorkflow.resolved_by_name),
                    updated_at: nullableStringValue(latestWorkflow.updated_at),
                    overdue_invoice_count: numberValue(latestWorkflow.overdue_invoice_count),
                    outstanding_balance: stringValue(latestWorkflow.outstanding_balance, "0"),
                  }
                : null,
          }
        : null,
    base_data_missing_fields: stringArray(payload.base_data_missing_fields),
    blocking_reasons: stringArray(payload.blocking_reasons),
    checks,
    document_alerts: {
      missing_documents: missingDocuments,
      missing_count: numberValue(documentAlerts.missing_count, missingDocuments.length),
      out_of_sync: booleanValue(documentAlerts.out_of_sync),
      stored_document_pack_complete:
        typeof documentAlerts.stored_document_pack_complete === "boolean"
          ? documentAlerts.stored_document_pack_complete
          : undefined,
    },
    latest_framework_contract:
      payload.latest_framework_contract && typeof payload.latest_framework_contract === "object"
        ? {
            id: stringValue(asRecord(payload.latest_framework_contract).id),
            contract_number: stringValue(asRecord(payload.latest_framework_contract).contract_number),
            status: stringValue(asRecord(payload.latest_framework_contract).status),
            signed_at: nullableStringValue(asRecord(payload.latest_framework_contract).signed_at),
            valid_from: nullableStringValue(asRecord(payload.latest_framework_contract).valid_from),
            valid_to: nullableStringValue(asRecord(payload.latest_framework_contract).valid_to),
          }
        : null,
  };
}

export async function fetchProviderDoctors(
  providerId: string,
  signal?: AbortSignal,
): Promise<DoctorOption[]> {
  const detail = await apiFetch<ProviderDetailResponse>(`/providers/${providerId}`, {
    cacheTtlMs: ORDER_LOOKUPS_CACHE_TTL_MS,
    ...(signal ? { signal } : {}),
  });
  return detail.doctors ?? [];
}

export async function fetchOrderDirectory(signal?: AbortSignal): Promise<OrderDirectory> {
  const [patients, providers, taxonomy] = await Promise.all([
    apiFetch<PatientOption[]>("/patients", {
      cacheTtlMs: ORDER_LOOKUPS_CACHE_TTL_MS,
      ...(signal ? { signal } : {}),
    }),
    apiFetch<ProviderOption[]>("/providers", {
      cacheTtlMs: ORDER_LOOKUPS_CACHE_TTL_MS,
      ...(signal ? { signal } : {}),
    }),
    fetchProviderTaxonomy(),
  ]);
  return { patients, providers, taxonomyNodes: taxonomy.nodes };
}

export async function fetchPatientOrderRecheck(patientId: string, options: { forceFresh?: boolean } = {}) {
  const payload = await apiFetch<unknown>(`/patients/${patientId}/recheck`, options);
  return normalizePatientOrderRecheck(payload);
}

export function fetchOrders(
  path: string,
  options: { signal?: AbortSignal; forceFresh?: boolean } = {},
) {
  return apiFetch<OrderSummary[]>(path, options);
}

export function fetchOrder(orderId: string) {
  return apiFetch<OrderDetail>(`/orders/${orderId}`);
}

export function fetchOrderDebtQueue(providerTaxonomyNodeId = "", signal?: AbortSignal) {
  const params = new URLSearchParams();
  const trimmedTaxonomyNodeId = providerTaxonomyNodeId.trim();
  if (trimmedTaxonomyNodeId) {
    params.set("provider_taxonomy_node_id", trimmedTaxonomyNodeId);
  }
  const query = params.toString();
  const path = `/orders/debt-management${query ? `?${query}` : ""}`;
  return signal
    ? apiFetch<OrderDebtQueueItem[]>(path, { signal })
    : apiFetch<OrderDebtQueueItem[]>(path);
}

export function fetchOrderWorkflowChecklist(orderId: string, signal?: AbortSignal) {
  const path = `/orders/${orderId}/workflow-checklist`;
  return signal
    ? apiFetch<WorkflowChecklistResponse>(path, { signal })
    : apiFetch<WorkflowChecklistResponse>(path);
}

export function fetchPatientAssignments(patientId: string, signal?: AbortSignal) {
  const path = `/patients/${patientId}/assignments`;
  return signal
    ? apiFetch<PatientAssignmentOption[]>(path, { signal })
    : apiFetch<PatientAssignmentOption[]>(path);
}

export async function fetchOrderWorkspace(
  orderId: string,
  options: {
    readsOnlyOrderPart?: boolean;
    includeWorkflow?: boolean;
    includeAssignments?: boolean;
    knownPatientId?: string | null;
    signal?: AbortSignal;
  } = {},
): Promise<OrderWorkspacePayload> {
  const withWorkflow = options.includeWorkflow ?? !options.readsOnlyOrderPart;
  const withAssignments = options.includeAssignments ?? !options.readsOnlyOrderPart;
  const knownPatientId = options.knownPatientId?.trim() || null;
  const signal = options.signal;

  const detailPromise = signal
    ? apiFetch<OrderDetail>(`/orders/${orderId}`, { signal })
    : apiFetch<OrderDetail>(`/orders/${orderId}`);
  const documentsPromise = (
    signal
      ? apiFetch<SupportingDocumentOption[]>(`/documents?order_id=${orderId}`, { signal })
      : apiFetch<SupportingDocumentOption[]>(`/documents?order_id=${orderId}`)
  ).catch(() => []);
  const workflowPromise = withWorkflow
    ? fetchOrderWorkflowChecklist(orderId, signal).catch(() => null)
    : Promise.resolve(null);
  const speculativeAssignmentsPromise =
    withAssignments && knownPatientId
      ? fetchPatientAssignments(knownPatientId, signal).catch(() => [])
      : null;

  const [detail, documents, workflow, speculativeAssignments] = await Promise.all([
    detailPromise,
    documentsPromise,
    workflowPromise,
    speculativeAssignmentsPromise ?? Promise.resolve(null),
  ]);

  let assignments: PatientAssignmentOption[] = [];
  if (withAssignments && detail.patient_id) {
    if (knownPatientId && detail.patient_id === knownPatientId && speculativeAssignments) {
      assignments = speculativeAssignments;
    } else {
      assignments = await fetchPatientAssignments(detail.patient_id, signal).catch(() => []);
    }
  }

  return { detail, documents, workflow, assignments };
}

export function createOrder(payload: JsonPayload) {
  return postJson<CreateResponse>("/orders", payload);
}

export function updateOrderPhase(orderId: string, phase: string) {
  return postJson<void>(`/orders/${orderId}/phase`, { phase });
}

const CLOSED_TASK_STATUSES = new Set(["completed", "cancelled"]);

export async function fetchOrderOpenTaskTitles(
  orderId: string,
  signal?: AbortSignal,
): Promise<string[]> {
  const path = `/tasks?order_id=${encodeURIComponent(orderId)}`;
  const rows = await (signal
    ? apiFetch<{ title?: string | null; status?: string | null }[]>(path, { signal })
    : apiFetch<{ title?: string | null; status?: string | null }[]>(path));
  return rows
    .filter((row) => !CLOSED_TASK_STATUSES.has(row.status ?? ""))
    .map((row) => row.title?.trim() ?? "")
    .filter(Boolean);
}

const CLOSED_SERVICE_STATUSES = new Set(["completed", "cancelled"]);

export async function fetchOrderOpenConciergeServices(
  orderId: string,
  signal?: AbortSignal,
): Promise<string[]> {
  const path = `/concierge-services?order_id=${encodeURIComponent(orderId)}`;
  const rows = await (signal
    ? apiFetch<{ title?: string | null; status?: string | null; starts_at?: string | null }[]>(
        path,
        { signal },
      )
    : apiFetch<{ title?: string | null; status?: string | null; starts_at?: string | null }[]>(
        path,
      ));
  return rows
    .filter((row) => !CLOSED_SERVICE_STATUSES.has(row.status ?? ""))
    .map((row) => {
      const title = row.title?.trim() ?? "";
      const date = row.starts_at ? formatAppDate(row.starts_at) : "";
      return title && date ? `${title} (${date})` : title;
    })
    .filter(Boolean);
}

export function updateOrderStatus(orderId: string, status: string, note?: string) {
  return postJson<void>(`/orders/${orderId}/status`, { status, note });
}

export function updateOrderDebtManagement(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/debt-management`, payload);
}

export function updateOrderProcessGates(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/process-gates`, payload);
}

export function updateOrderPlanningPreparation(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/planning-preparation`, payload);
}

export function updateOrderExecutionFlow(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/execution-flow`, payload);
}

export function updateOrderFollowupFlow(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/followup-flow`, payload);
}

export type CreatedOrderLeistung = {
  id: string;
  idempotent_replay?: boolean;
  signature_reset?: boolean;
};

export function updateOrderLeistungTerms(
  orderId: string,
  leistungId: string,
  payload: { discount_percent: number; tax_profile_id: string | null; confirm_signature_reset: boolean },
) {
  return postJson<{ id: string; signature_reset?: boolean }>(`/orders/${orderId}/leistungen/${leistungId}/terms`, payload);
}

export function createOrderLeistung(orderId: string, payload: JsonPayload) {
  return postJson<CreatedOrderLeistung>(`/orders/${orderId}/leistungen`, payload);
}

export function updateOrderLeistungPlannedCost(
  orderId: string,
  leistungId: string,
  payload: {
    request_id: string;
    amount_net: string;
    amount_vat: string;
    amount_gross: string;
    reason: string;
  },
) {
  return postJson<{
    change_id: string;
    amount_net: string;
    amount_vat: string;
    amount_gross: string;
    idempotent_replay: boolean;
  }>(`/orders/${orderId}/leistungen/${leistungId}/planned-cost`, payload);
}

export function fetchOrderEconomics(orderId: string, signal?: AbortSignal) {
  const path = `/orders/${orderId}/economics`;
  return signal
    ? apiFetch<OrderEconomics>(path, { signal })
    : apiFetch<OrderEconomics>(path);
}

export function syncLeadWizardOrderLeistungen(
  orderId: string,
  leadId: string,
  clientReferences: string[],
  confirmSignatureReset = false,
) {
  return postJson<{ ok: boolean; removed_count: number; signature_reset?: boolean }>(
    `/orders/${orderId}/leistungen/sync-lead-wizard`,
    {
      lead_id: leadId,
      client_references: clientReferences,
      confirm_signature_reset: confirmSignatureReset,
    },
  );
}

export function updateOrderCommercialBasis(
  orderId: string,
  payload: {
    total_estimated?: string;
    contract_id?: string | null;
    signed_patient?: boolean;
    signed_agency?: boolean;
    prepayment_required?: boolean;
    prepayment_due_at?: string | null;
    prepayment_amount?: string;
    needs_description?: string;
    date_from?: string;
    date_to?: string;
    confirm_signature_reset?: boolean;
  },
) {
  return postJson<{
    ok: boolean;
    order_id: string;
    patient_id: string | null;
    lead_id?: string | null;
    total_estimated: string | null;
    contract_id: string | null;
    signed_patient: boolean;
    signed_agency: boolean;
    signed_patient_at: string | null;
    signed_agency_at: string | null;
    signed_at: string | null;
    prepayment_required: boolean;
    prepayment_amount: string | null;
    prepayment_due_at: string | null;
    date_from: string | null;
    date_to: string | null;
    signature_reset?: boolean;
  }>(`/orders/${orderId}/commercial-basis`, payload);
}

export function approveOrderLeistung(orderId: string, leistungId: string) {
  return post(`/orders/${orderId}/leistungen/${leistungId}/approve`);
}

export type DeliverLeistungEntry = {
  service_date: string;
  quantity: string;
};

export type DeliverOrderLeistungPayload =
  | {
      service_date?: string;
    }
  | {
      deliveries: DeliverLeistungEntry[];
      close_remainder?: boolean;
    };

export type DeliverOrderLeistungResponse = {
  ok?: boolean;
  planned_quantity?: string;
  delivered_quantity?: string;
  remaining_quantity?: string;
  excess_quantity?: string;
  closed_remainder?: boolean;
  remaining_id?: string | null;
  delivered_ids?: string[];
};

export function deliverOrderLeistung(
  orderId: string,
  leistungId: string,
  payload?: string | DeliverOrderLeistungPayload,
) {
  const path = `/orders/${orderId}/leistungen/${leistungId}/deliver`;
  if (typeof payload === "string") {
    return postJson<DeliverOrderLeistungResponse>(path, { service_date: payload });
  }
  if (payload) {
    return postJson<DeliverOrderLeistungResponse>(path, payload);
  }
  return post(path);
}

export function setOrderLeistungServiceDate(orderId: string, leistungId: string, serviceDate: string) {
  return postJson<void>(`/orders/${orderId}/leistungen/${leistungId}/service-date`, {
    service_date: serviceDate,
  });
}

export type CancelledOrderLeistung = {
  id: string;
  order_id: string;
  status: "cancelled";
  previous_status?: string;
  cancelled_at: string;
  cancelled_by: string;
  cancellation_reason: string;
  credit_notes?: IssuedCreditNote[];
  signature_reset?: boolean;
};

export function cancelOrderLeistung(
  orderId: string,
  leistungId: string,
  reason: string,
  issueCreditNote = false,
  confirmSignatureReset = false,
) {
  return postJson<CancelledOrderLeistung>(
    `/orders/${orderId}/leistungen/${leistungId}/cancel`,
    {
      reason,
      issue_credit_note: issueCreditNote,
      ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
    },
  );
}

export function fetchLeistungCancellationPreview(orderId: string, leistungId: string) {
  return apiFetch<BillingReversalPreview>(
    `/orders/${orderId}/leistungen/${leistungId}/cancellation-preview`,
    { forceFresh: true },
  );
}

export function createExternalInvoice(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/external-invoices`, payload);
}

export function updateExternalInvoice(orderId: string, invoiceId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/external-invoices/${invoiceId}/update`, payload);
}

export function markExternalInvoicePaidByPatient(invoiceId: string, paidOn: string) {
  return postJson<void>(`/external-invoices/${invoiceId}/patient-payment`, {
    request_id: crypto.randomUUID(),
    paid: true,
    paid_on: paidOn,
  });
}

export function fetchExternalInvoiceAllocations(orderId: string, externalInvoiceId: string) {
  return apiFetch<ExternalInvoiceAllocationWorkspace>(
    `/orders/${orderId}/external-invoices/${externalInvoiceId}/allocations`,
  );
}

export function createExternalInvoiceAllocation(
  orderId: string,
  externalInvoiceId: string,
  requestId: string,
  patientInvoiceId: string,
  amountGross: string,
) {
  return postJson<{ id: string }>(
    `/orders/${orderId}/external-invoices/${externalInvoiceId}/allocations`,
    {
      request_id: requestId,
      patient_invoice_id: patientInvoiceId,
      amount_gross: amountGross,
    },
  );
}

export function reverseExternalInvoiceAllocation(
  orderId: string,
  externalInvoiceId: string,
  allocationId: string,
  note: string,
) {
  return postJson<{ ok: boolean }>(
    `/orders/${orderId}/external-invoices/${externalInvoiceId}/allocations/${allocationId}/reverse`,
    { note },
  );
}

export function createWorkflowChecklistItem(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/workflow-checklist`, payload);
}

export async function fetchBillingWorkflowOwners(): Promise<{ id: string; name: string; role: string }[]> {
  const staff = await apiFetch<{ id: string; name: string; role: string }[]>("/appointments/meta/staff");
  return staff.filter((item) => item.role === "billing");
}

export function completeWorkflowChecklistItem(orderId: string, itemId: string) {
  return post(`/orders/${orderId}/workflow-checklist/${itemId}/complete`);
}

export function markWorkflowChecklistItemNotRequired(orderId: string, itemId: string) {
  return post(`/orders/${orderId}/workflow-checklist/${itemId}/not-required`);
}

export function reopenWorkflowChecklistItem(orderId: string, itemId: string) {
  return post(`/orders/${orderId}/workflow-checklist/${itemId}/reopen`);
}

export type OrderGroupHead = {
  id: string;
  order_number: string;
  patient_id: string | null;
  order_role: string;
  status: string;
  total_estimated: string | null;
  currency: string;
  payer_patient_relation_id: string | null;
  payer_contact_name: string | null;
  payer_contact_email: string | null;
  payer_contact_phone: string | null;
  payer_contact_relationship: string | null;
  payer_notes: string | null;
  payer_patient_id: string | null;
  payer_patient_name: string | null;
  payer_patient_pid: string | null;
  payer_address_supplement?: string | null;
  payer_address_street: string | null;
  payer_address_zip: string | null;
  payer_address_city: string | null;
  payer_address_country: string | null;
  payer_role: string | null;
  payer_contact_is_organisation: boolean | null;
};

export type PayerRelationChoice = {
  id: string;
  name: string;
  relationType: string;
  isDefaultPayer: boolean;
};

export async function fetchPayerRelationChoices(patientId: string): Promise<PayerRelationChoice[]> {
  const rows = await apiFetch<unknown[]>(`/patients/${patientId}/relations`);
  return (Array.isArray(rows) ? rows : []).map((entry) => {
    const row = asRecord(entry);
    return {
      id: stringValue(row.id),
      name: stringValue(row.related_display_name) || stringValue(row.related_name),
      relationType: stringValue(row.relation_type),
      isDefaultPayer: row.is_default_payer === true,
    };
  });
}

export type OrderGroupSub = {
  id: string;
  order_number: string;
  patient_id: string | null;
  status: string;
  total_estimated: string | null;
};

export type OrderGroup = {
  head: OrderGroupHead;
  subs: OrderGroupSub[];
  covered_patient_ids: string[];
  rollup_total_estimated: string | null;
};

export function normalizeOrderGroup(value: unknown): OrderGroup {
  const record = asRecord(value);
  const head = asRecord(record.head);
  const subs = Array.isArray(record.subs) ? record.subs : [];
  return {
    head: {
      id: stringValue(head.id),
      order_number: stringValue(head.order_number),
      patient_id: nullableStringValue(head.patient_id),
      order_role: stringValue(head.order_role, "standalone"),
      status: stringValue(head.status),
      total_estimated: nullableStringValue(head.total_estimated),
      currency: stringValue(head.currency, "EUR"),
      payer_patient_relation_id: nullableStringValue(head.payer_patient_relation_id),
      payer_contact_name: nullableStringValue(head.payer_contact_name),
      payer_contact_email: nullableStringValue(head.payer_contact_email),
      payer_contact_phone: nullableStringValue(head.payer_contact_phone),
      payer_contact_relationship: nullableStringValue(head.payer_contact_relationship),
      payer_notes: nullableStringValue(head.payer_notes),
      payer_patient_id: nullableStringValue(head.payer_patient_id),
      payer_patient_name: nullableStringValue(head.payer_patient_name),
      payer_patient_pid: nullableStringValue(head.payer_patient_pid),
      payer_address_supplement: nullableStringValue(head.payer_address_supplement),
      payer_address_street: nullableStringValue(head.payer_address_street),
      payer_address_zip: nullableStringValue(head.payer_address_zip),
      payer_address_city: nullableStringValue(head.payer_address_city),
      payer_address_country: nullableStringValue(head.payer_address_country),
      payer_role: nullableStringValue(head.payer_role),
      payer_contact_is_organisation:
        typeof head.payer_contact_is_organisation === "boolean"
          ? head.payer_contact_is_organisation
          : null,
    },
    subs: subs.map((entry) => {
      const sub = asRecord(entry);
      return {
        id: stringValue(sub.id),
        order_number: stringValue(sub.order_number),
        patient_id: nullableStringValue(sub.patient_id),
        status: stringValue(sub.status),
        total_estimated: nullableStringValue(sub.total_estimated),
      };
    }),
    covered_patient_ids: stringArray(record.covered_patient_ids),
    rollup_total_estimated: nullableStringValue(record.rollup_total_estimated),
  };
}

export async function fetchOrderGroup(orderId: string): Promise<OrderGroup> {
  return normalizeOrderGroup(await apiFetch<unknown>(`/orders/${orderId}/group`));
}

export async function groupOrderUnderHead(
  orderId: string,
  headOrderId: string,
): Promise<OrderGroup> {
  return normalizeOrderGroup(
    await postJson<unknown>(`/orders/${orderId}/group`, { head_order_id: headOrderId }),
  );
}

export async function mergeOrdersIntoHead(
  orderId: string,
  sourceOrderIds: string[],
): Promise<OrderGroup> {
  return normalizeOrderGroup(
    await postJson<unknown>(`/orders/${orderId}/merge`, { source_order_ids: sourceOrderIds }),
  );
}

export function ungroupOrder(orderId: string) {
  return post(`/orders/${orderId}/ungroup`);
}

export function setOrderPayer(orderId: string, payload: JsonPayload) {
  return postJson<void>(`/orders/${orderId}/payer`, payload);
}

export type OrderAmendmentVatTreatment =
  | "standard_vat"
  | "termin_fee_0"
  | "vat_exempt_0"
  | "cost_passthrough";

export const ORDER_AMENDMENT_VAT_TREATMENTS: readonly OrderAmendmentVatTreatment[] = [
  "standard_vat",
  "termin_fee_0",
  "cost_passthrough",
];

export type OrderAmendment = {
  id: string;
  order_id: string;
  delta_amount: string;
  currency: string;
  agreed_note: string;
  status: string;
  requested_by: string;
  decided_by: string | null;
  decided_at: string | null;
  decision_note: string | null;
  created_at: string | null;
  vat_treatment: OrderAmendmentVatTreatment | null;
  vat_rate: string | null;
  is_cost_passthrough: boolean;
  order_leistung_id: string | null;
  order_leistung_status: string | null;
  billable: boolean;
};

function amendmentVatTreatment(value: unknown): OrderAmendmentVatTreatment | null {
  return value === "standard_vat" ||
    value === "termin_fee_0" ||
    value === "vat_exempt_0" ||
    value === "cost_passthrough"
    ? value
    : null;
}

export function normalizeOrderAmendment(value: unknown): OrderAmendment {
  const record = asRecord(value);
  return {
    id: stringValue(record.id),
    order_id: stringValue(record.order_id),
    delta_amount: stringValue(record.delta_amount, "0"),
    currency: stringValue(record.currency, "EUR"),
    agreed_note: stringValue(record.agreed_note),
    status: stringValue(record.status, "pending"),
    requested_by: stringValue(record.requested_by),
    decided_by: nullableStringValue(record.decided_by),
    decided_at: nullableStringValue(record.decided_at),
    decision_note: nullableStringValue(record.decision_note),
    created_at: nullableStringValue(record.created_at),
    vat_treatment: amendmentVatTreatment(record.vat_treatment),
    vat_rate: nullableStringValue(record.vat_rate),
    is_cost_passthrough: booleanValue(record.is_cost_passthrough),
    order_leistung_id: nullableStringValue(record.order_leistung_id),
    order_leistung_status: nullableStringValue(record.order_leistung_status),
    billable: booleanValue(record.billable),
  };
}

export async function fetchOrderAmendments(orderId: string): Promise<OrderAmendment[]> {
  const rows = await apiFetch<unknown>(`/orders/${orderId}/amendments`);
  return Array.isArray(rows) ? rows.map(normalizeOrderAmendment) : [];
}

export function createOrderAmendment(
  orderId: string,
  payload: {
    delta_amount: string;
    agreed_note: string;
    vat_treatment: OrderAmendmentVatTreatment;
    currency?: string;
  },
) {
  return postJson<unknown>(`/orders/${orderId}/amendments`, payload);
}

export function decideOrderAmendment(
  orderId: string,
  amendmentId: string,
  decision: "approve" | "reject",
  options: { note?: string; vatTreatment?: OrderAmendmentVatTreatment | null } = {},
) {
  return postJson<unknown>(`/orders/${orderId}/amendments/${amendmentId}/decision`, {
    decision,
    note: options.note ?? null,
    vat_treatment: options.vatTreatment ?? null,
  });
}

export function billOrderAmendment(
  orderId: string,
  amendmentId: string,
  vatTreatment: OrderAmendmentVatTreatment | null,
) {
  return postJson<unknown>(`/orders/${orderId}/amendments/${amendmentId}/billing-line`, {
    vat_treatment: vatTreatment,
  });
}

export async function searchOrders(query: string): Promise<OrderSummary[]> {
  const trimmed = query.trim();
  const path = `/orders${trimmed ? `?search=${encodeURIComponent(trimmed)}` : ""}`;
  const rows = await apiFetch<OrderSummary[]>(path);
  return Array.isArray(rows) ? rows : [];
}

export function orderGroupCandidates(
  orders: OrderSummary[],
  headId: string,
  subIds: string[],
): OrderSummary[] {
  const exclude = new Set<string>([headId, ...subIds]);
  return orders.filter((order) => !exclude.has(order.id));
}
