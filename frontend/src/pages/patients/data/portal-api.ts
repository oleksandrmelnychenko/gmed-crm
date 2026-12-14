import { apiFetch, downloadApiFile } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";

import type {
  PortalAccountStatement,
  PortalAppointmentItem,
  PortalAppointmentRequestItem,
  PortalConciergeServiceItem,
  PortalDocumentAlertsSummary,
  PortalDocumentItem,
  PortalDunningLetter,
  PortalDunningLetterResponse,
  PortalFeedbackItem,
  PortalFollowupMilestoneItem,
  PortalInvoiceCreditNoteHistoryResponse,
  PortalInvoiceCreditNoteTransaction,
  PortalInvoiceItem,
  PortalInvoicePaymentHistoryResponse,
  PortalInvoicePaymentTransaction,
  PortalInvoiceRefundHistoryResponse,
  PortalInvoiceRefundTransaction,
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

/**
 * Runs an async task and always invokes `onFinally` when it settles.
 * Kept outside React components/hooks so React Compiler does not bail out
 * on inline `try ... finally` blocks inside component bodies.
 */
export async function runWithFinally<T>(
  task: () => Promise<T>,
  onFinally: () => void,
): Promise<T> {
  try {
    return await task();
  } finally {
    onFinally();
  }
}

export function isPortalAbortError(error: unknown): boolean {
  return (
    (error instanceof DOMException && error.name === "AbortError") ||
    (error instanceof Error && error.name === "AbortError")
  );
}

type PortalRequestOptions = {
  signal?: AbortSignal;
};

type PortalApiInit = NonNullable<Parameters<typeof apiFetch>[1]>;

function withSignal<T extends PortalApiInit>(init: T, options?: PortalRequestOptions): T {
  return options?.signal ? { ...init, signal: options.signal } : init;
}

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

export function withdrawPortalAppointmentRequest(requestId: string) {
  return postJson(`/me/appointment-requests/${requestId}/withdraw`, {});
}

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

export function fetchPortalInvoices(options?: PortalRequestOptions) {
  return apiFetch<PortalInvoiceItem[]>(
    "/me/invoices",
    withSignal({ cacheTtlMs: PORTAL_CACHE_TTL_MS }, options),
  );
}

export function fetchPortalAccountStatement(currency?: string, options?: PortalRequestOptions) {
  const query = currency ? `?currency=${encodeURIComponent(currency)}` : "";
  return apiFetch<PortalAccountStatement>(
    `/me/account-statement${query}`,
    withSignal({ cacheTtlMs: PORTAL_CACHE_TTL_MS }, options),
  );
}

export function fetchPortalSubscriptions() {
  return apiFetch<PortalSubscriptionsResponse>("/me/subscriptions", {
    cacheTtlMs: PORTAL_CACHE_TTL_MS,
  });
}

export function fetchPortalInvoiceDetail(invoiceId: string, options?: PortalRequestOptions) {
  return apiFetch<PortalInvoiceItem>(
    `/me/invoices/${invoiceId}`,
    options?.signal ? { signal: options.signal } : undefined,
  );
}

export function startPortalMolliePayment(invoiceId: string) {
  return apiFetch<{ payment_id: string; checkout_url: string }>(`/me/invoices/${invoiceId}/mollie-payment`, {
    method: "POST",
    timeoutMs: 30_000,
  });
}

export function fetchPortalMolliePaymentStatus(invoiceId: string, paymentId: string) {
  return apiFetch<{ status: string; booking_problem?: string | null }>(
    `/me/invoices/${invoiceId}/mollie-payment/${paymentId}`,
    {
      forceFresh: true,
      timeoutMs: 30_000,
    },
  );
}

export function fetchPortalInvoicePayments(invoiceId: string, options?: PortalRequestOptions) {
  return apiFetch<PortalInvoicePaymentHistoryResponse>(
    `/me/invoices/${invoiceId}/payments`,
    options?.signal ? { signal: options.signal } : undefined,
  );
}

export function fetchPortalInvoiceCreditNotes(invoiceId: string, options?: PortalRequestOptions) {
  return apiFetch<PortalInvoiceCreditNoteHistoryResponse>(
    `/me/invoices/${invoiceId}/credit-notes`,
    options?.signal ? { signal: options.signal } : undefined,
  );
}

export function fetchPortalInvoiceRefunds(invoiceId: string, options?: PortalRequestOptions) {
  return apiFetch<PortalInvoiceRefundHistoryResponse>(
    `/me/invoices/${invoiceId}/refunds`,
    options?.signal ? { signal: options.signal } : undefined,
  );
}

export function fetchPortalInvoiceDunningLetters(invoiceId: string, options?: PortalRequestOptions) {
  return apiFetch<PortalDunningLetterResponse>(
    `/me/invoices/${invoiceId}/dunning`,
    options?.signal ? { signal: options.signal } : undefined,
  );
}

type SettledBox<T> = { ok: true; value: T } | { ok: false; error: unknown };

function capturePromise<T>(promise: Promise<T>): Promise<SettledBox<T>> {
  return promise.then(
    (value) => ({ ok: true as const, value }),
    (error: unknown) => ({ ok: false as const, error }),
  );
}

function unwrapSettled<T>(result: SettledBox<T>): T {
  if (result.ok) return result.value;
  throw result.error;
}

export type PortalInvoiceDetailBundle = {
  invoice: PortalInvoiceItem;
  payments: PortalInvoicePaymentTransaction[];
  creditNotes: PortalInvoiceCreditNoteTransaction[];
  refunds: PortalInvoiceRefundTransaction[];
  dunningLetters: PortalDunningLetter[];
};

export type PortalInvoiceDetailBundleLoaders = {
  fetchDetail?: typeof fetchPortalInvoiceDetail;
  fetchPayments?: typeof fetchPortalInvoicePayments;
  fetchCreditNotes?: typeof fetchPortalInvoiceCreditNotes;
  fetchRefunds?: typeof fetchPortalInvoiceRefunds;
  fetchDunningLetters?: typeof fetchPortalInvoiceDunningLetters;
};

/**
 * Loads an invoice detail and its sub-resources in parallel to avoid a 2-RTT waterfall.
 * Credit notes always start alongside the detail request; payments, refunds, and dunning
 * letters also start immediately when the already-loaded list item exposes their visibility.
 */
export async function fetchPortalInvoiceDetailBundle(
  invoiceId: string,
  options: {
    knownInvoice?: Pick<PortalInvoiceItem, "portal_visibility"> | null;
    signal?: AbortSignal;
    loaders?: PortalInvoiceDetailBundleLoaders;
  } = {},
): Promise<PortalInvoiceDetailBundle> {
  const { knownInvoice = null, signal, loaders } = options;
  const loadDetail = loaders?.fetchDetail ?? fetchPortalInvoiceDetail;
  const loadPayments = loaders?.fetchPayments ?? fetchPortalInvoicePayments;
  const loadCreditNotes = loaders?.fetchCreditNotes ?? fetchPortalInvoiceCreditNotes;
  const loadRefunds = loaders?.fetchRefunds ?? fetchPortalInvoiceRefunds;
  const loadDunningLetters = loaders?.fetchDunningLetters ?? fetchPortalInvoiceDunningLetters;
  const reqOpts = signal ? { signal } : undefined;

  const prefetchAmounts = Boolean(
    knownInvoice && (knownInvoice.portal_visibility?.amounts_visible_to_patient ?? true),
  );
  const prefetchPdf = Boolean(
    knownInvoice && (knownInvoice.portal_visibility?.pdf_visible_to_patient ?? true),
  );

  const detailBox = capturePromise(loadDetail(invoiceId, reqOpts));
  const creditNotesBox = capturePromise(
    loadCreditNotes(invoiceId, reqOpts).then((response) => response.items),
  );
  const paymentsBox = prefetchAmounts
    ? capturePromise(loadPayments(invoiceId, reqOpts).then((response) => response.items))
    : null;
  const refundsBox = prefetchAmounts
    ? capturePromise(loadRefunds(invoiceId, reqOpts).then((response) => response.items))
    : null;
  const dunningBox = prefetchPdf
    ? capturePromise(
        loadDunningLetters(invoiceId, reqOpts)
          .then((response) => (Array.isArray(response?.items) ? response.items : []))
          .catch(() => []),
      )
    : null;

  const invoice = unwrapSettled(await detailBox);
  const amountsVisible = invoice.portal_visibility?.amounts_visible_to_patient ?? true;
  const pdfVisible = invoice.portal_visibility?.pdf_visible_to_patient ?? true;

  const [payments, creditNotes, refunds, dunningLetters] = await Promise.all([
    amountsVisible
      ? paymentsBox
        ? paymentsBox.then(unwrapSettled)
        : loadPayments(invoiceId, reqOpts).then((response) => response.items)
      : Promise.resolve([]),
    creditNotesBox.then(unwrapSettled),
    amountsVisible
      ? refundsBox
        ? refundsBox.then(unwrapSettled)
        : loadRefunds(invoiceId, reqOpts).then((response) => response.items)
      : Promise.resolve([]),
    pdfVisible
      ? dunningBox
        ? dunningBox.then(unwrapSettled)
        : loadDunningLetters(invoiceId, reqOpts)
            .then((response) => (Array.isArray(response?.items) ? response.items : []))
            .catch(() => [])
      : Promise.resolve([]),
  ]);

  return { invoice, payments, creditNotes, refunds, dunningLetters };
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
