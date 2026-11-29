import { apiFetch, downloadApiFile } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";

import type {
  PortalAccountStatement,
  PortalAppointmentItem,
  PortalAppointmentRequestItem,
  PortalConciergeServiceItem,
  PortalDocumentAlertsSummary,
  PortalDocumentItem,
  PortalDunningLetterResponse,
  PortalFeedbackItem,
  PortalFollowupMilestoneItem,
  PortalInvoiceCreditNoteHistoryResponse,
  PortalInvoiceItem,
  PortalInvoicePaymentHistoryResponse,
  PortalInvoiceRefundHistoryResponse,
  PortalNextActionItem,
  PortalNextActionsResponse,
  PortalPrivacyRequest,
  PortalRecommendationItem,
  PortalSubscriptionsResponse,
  PortalTranslationRequestItem,
  PortalUploadedDocumentItem,
} from "@/pages/patients/model/portal-shared";

type JsonPayload = Record<string, unknown>;

const PORTAL_CACHE_TTL_MS = 15_000;

function normalizeNextActions(response: PortalNextActionsResponse | PortalNextActionItem[] | null | undefined) {
  if (Array.isArray(response)) return response;
  return Array.isArray(response?.items) ? response.items : [];
}

function postJson<T = unknown>(path: string, payload?: JsonPayload) {
  const init: RequestInit = { method: "POST" };
  if (payload !== undefined) {
    init.body = JSON.stringify(payload);
  }
  return apiFetch<T>(path, init);
}

export async function fetchPatientPortalWorkspace() {
  const settled = await Promise.allSettled([
    apiFetch<PortalAppointmentItem[]>("/me/appointments", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalConciergeServiceItem[]>("/me/concierge-services", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalDocumentItem[]>("/me/documents", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalInvoiceItem[]>("/me/invoices", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalRecommendationItem[]>("/me/recommendations", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalNextActionsResponse>("/me/next-actions", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalPrivacyRequest[]>("/me/privacy-requests", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalFeedbackItem[]>("/me/feedback", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalDocumentAlertsSummary>("/me/document-alerts", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
  ]);

  const [
    appointmentsRes,
    servicesRes,
    documentsRes,
    invoicesRes,
    recommendationsRes,
    nextActionsRes,
    privacyRequestsRes,
    feedbackRes,
    documentAlertsRes,
  ] = settled;

  const coreResults = settled.slice(0, 8);
  const failedCore = coreResults.filter(
    (result): result is PromiseRejectedResult => result.status === "rejected",
  );
  if (failedCore.length === coreResults.length) {
    const reason = failedCore[0]?.reason;
    throw reason instanceof Error
      ? reason
      : new Error(String(reason ?? "Failed to load portal workspace"));
  }

  const failedCount = settled.filter((result) => result.status === "rejected").length;

  return {
    appointments: appointmentsRes.status === "fulfilled" ? appointmentsRes.value : [],
    services: servicesRes.status === "fulfilled" ? servicesRes.value : [],
    documents: documentsRes.status === "fulfilled" ? documentsRes.value : [],
    invoices: invoicesRes.status === "fulfilled" ? invoicesRes.value : [],
    recommendations: recommendationsRes.status === "fulfilled" ? recommendationsRes.value : [],
    nextActions: normalizeNextActions(
      nextActionsRes.status === "fulfilled" ? nextActionsRes.value : null,
    ),
    privacyRequests: privacyRequestsRes.status === "fulfilled" ? privacyRequestsRes.value : [],
    feedback: feedbackRes.status === "fulfilled" ? feedbackRes.value : [],
    documentAlerts: documentAlertsRes.status === "fulfilled" ? documentAlertsRes.value : null,
    failedCount,
    nextActionsFailed: nextActionsRes.status === "rejected",
  };
}

export function downloadPatientPortalExport() {
  return downloadApiFile(
    "/me/export?format=zip",
    `patient-export-${appDateKey()}.zip`,
  );
}

export async function fetchPortalAppointmentsWorkspace() {
  const [appointments, requests, followupMilestones] = await Promise.all([
    apiFetch<PortalAppointmentItem[]>("/me/appointments", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalAppointmentRequestItem[]>("/me/appointment-requests", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }),
    apiFetch<PortalFollowupMilestoneItem[]>("/me/followup-milestones", {
      cacheTtlMs: PORTAL_CACHE_TTL_MS,
    }).catch(
      () => [],
    ),
  ]);

  return { appointments, requests, followupMilestones };
}

export function createPortalAppointmentRequest(payload: JsonPayload) {
  return postJson("/me/appointment-requests", payload);
}

/** The patient withdraws its own open (requested or approved) request. */
export function withdrawPortalAppointmentRequest(requestId: string) {
  return postJson(`/me/appointment-requests/${requestId}/withdraw`, {});
}

/**
 * The documents page data. `forceFresh` skips the client cache and any
 * request still in flight, e.g. right after an upload, so the new file and
 * the updated required-document state show at once.
 */
export async function fetchPortalDocumentsWorkspace({ forceFresh = false }: { forceFresh?: boolean } = {}) {
  const init = { cacheTtlMs: PORTAL_CACHE_TTL_MS, forceFresh };
  const [releasedDocuments, uploadedDocuments, documentAlerts, translationRequests] = await Promise.all([
    apiFetch<PortalDocumentItem[]>("/me/documents", init),
    apiFetch<PortalUploadedDocumentItem[]>("/me/documents/uploads", init),
    apiFetch<PortalDocumentAlertsSummary>("/me/document-alerts", init).catch(
      () => null,
    ),
    apiFetch<PortalTranslationRequestItem[]>("/me/translation-requests", init).catch(() => []),
  ]);

  return { releasedDocuments, uploadedDocuments, documentAlerts, translationRequests };
}

export function uploadPortalDocument(formData: FormData) {
  return apiFetch("/me/documents/upload", {
    method: "POST",
    body: formData,
  });
}

export function confirmPortalDocument(documentId: string) {
  return postJson(`/me/documents/${documentId}/confirm`);
}

export function requestPortalDocumentTranslation(documentId: string, payload: JsonPayload) {
  return postJson<PortalTranslationRequestItem>(
    `/me/documents/${documentId}/translation-requests`,
    payload,
  );
}

export function fetchPortalRecommendations() {
  return apiFetch<PortalRecommendationItem[]>("/me/recommendations", {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function decidePortalRecommendation(recommendationId: string, payload: JsonPayload) {
  return postJson<PortalRecommendationItem>(
    `/me/recommendations/${recommendationId}/decision`,
    payload,
  );
}

export function requestRecommendationAppointment(
  recommendationId: string,
  payload?: JsonPayload,
) {
  return postJson<PortalRecommendationItem>(
    `/me/recommendations/${recommendationId}/appointment-request`,
    payload,
  );
}

export function fetchPortalServices() {
  return apiFetch<PortalConciergeServiceItem[]>("/me/concierge-services", {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function createPortalServiceRequest(payload: JsonPayload) {
  return postJson("/me/concierge-services", payload);
}

export function cancelPortalService(serviceId: string) {
  return postJson(`/me/concierge-services/${serviceId}/cancel`);
}

export function fetchPortalInvoices() {
  return apiFetch<PortalInvoiceItem[]>("/me/invoices", {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function fetchPortalAccountStatement(currency?: string) {
  const query = currency ? `?currency=${encodeURIComponent(currency)}` : "";
  return apiFetch<PortalAccountStatement>(`/me/account-statement${query}`, {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function fetchPortalSubscriptions() {
  return apiFetch<PortalSubscriptionsResponse>("/me/subscriptions", {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function fetchPortalInvoiceDetail(invoiceId: string) {
  return apiFetch<PortalInvoiceItem>(`/me/invoices/${invoiceId}`);
}

/** Starts (or reuses) the Mollie checkout of the amount to pay. */
export function startPortalMolliePayment(invoiceId: string) {
  return apiFetch<{ payment_id: string; checkout_url: string }>(`/me/invoices/${invoiceId}/mollie-payment`, {
    method: "POST",
    timeoutMs: 30_000,
  });
}

/** The payment's status after the return from Mollie (books a paid one). */
export function fetchPortalMolliePaymentStatus(invoiceId: string, paymentId: string) {
  return apiFetch<{ status: string; booking_problem?: string | null }>(
    `/me/invoices/${invoiceId}/mollie-payment/${paymentId}`,
    {
      forceFresh: true,
      timeoutMs: 30_000,
    },
  );
}

export function fetchPortalInvoicePayments(invoiceId: string) {
  return apiFetch<PortalInvoicePaymentHistoryResponse>(
    `/me/invoices/${invoiceId}/payments`,
  );
}

export function fetchPortalInvoiceCreditNotes(invoiceId: string) {
  return apiFetch<PortalInvoiceCreditNoteHistoryResponse>(
    `/me/invoices/${invoiceId}/credit-notes`,
  );
}

export function fetchPortalInvoiceRefunds(invoiceId: string) {
  return apiFetch<PortalInvoiceRefundHistoryResponse>(
    `/me/invoices/${invoiceId}/refunds`,
  );
}

export function fetchPortalInvoiceDunningLetters(invoiceId: string) {
  return apiFetch<PortalDunningLetterResponse>(`/me/invoices/${invoiceId}/dunning`);
}

export function uploadPortalPaymentProof(formData: FormData) {
  return uploadPortalDocument(formData);
}

export function fetchPortalPrivacyRequests() {
  return apiFetch<PortalPrivacyRequest[]>("/me/privacy-requests", {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function createPortalPrivacyRequest(payload: JsonPayload) {
  return postJson("/me/privacy-requests", payload);
}
