import { apiFetch, apiFetchFile } from "@/lib/api";

import type {
  AccountingLedgerPayload,
  DunningEvent,
  InvoiceItem,
  InvoiceCreditNoteHistoryResponse,
  InvoiceListResponse,
  InvoicePaymentHistoryResponse,
  InvoiceRefundHistoryResponse,
  OrderOption,
  PatientOption,
  PrepaymentAdvancePreview,
  QuoteOption,
  RecipientDirectoryItem,
  TaxProfileOption,
} from "../model/types";
import type { DraftEditorPayload } from "../model/draft-editor";
import type { FinalInvoicePreview } from "../model/final-invoice";

type JsonPayload = Record<string, unknown>;

const INVOICE_LOOKUPS_CACHE_TTL_MS = 60_000;

function postJson<T>(path: string, payload: JsonPayload) {
  return apiFetch<T>(path, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

async function fetchProtectedBlob(path: string) {
  const { blob } = await apiFetchFile(path);
  return blob;
}

export async function fetchInvoiceLookups(
  canLoadOrderOptions: boolean,
  canLoadQuoteOptions: boolean,
) {
  const [patients, orders, recentQuotes, invoiceableQuotes] = await Promise.all([
    apiFetch<PatientOption[]>("/patients?active_only=false", {
      cacheTtlMs: INVOICE_LOOKUPS_CACHE_TTL_MS,
    }),
    canLoadOrderOptions
      ? apiFetch<OrderOption[]>("/orders", {
          cacheTtlMs: INVOICE_LOOKUPS_CACHE_TTL_MS,
        })
      : Promise.resolve([]),
    canLoadQuoteOptions
      ? apiFetch<QuoteOption[]>("/quotes", {
          cacheTtlMs: INVOICE_LOOKUPS_CACHE_TTL_MS,
        })
      : Promise.resolve([]),
    canLoadQuoteOptions
      ? apiFetch<QuoteOption[]>("/quotes?invoiceable=true", {
          cacheTtlMs: INVOICE_LOOKUPS_CACHE_TTL_MS,
        })
      : Promise.resolve([]),
  ]);
  return { patients, orders, quotes: mergeQuoteOptions(recentQuotes, invoiceableQuotes) };
}

export function mergeQuoteOptions(...lists: QuoteOption[][]) {
  const byId = new Map<string, QuoteOption>();
  for (const quote of lists.flat()) {
    if (!byId.has(quote.id)) byId.set(quote.id, quote);
  }
  return [...byId.values()];
}

export function fetchInvoices(path: string) {
  return apiFetch<InvoiceListResponse>(path);
}

export async function fetchInvoiceWorkspace(invoiceId: string) {
  const [invoice, dunning, payments, creditNotes, refunds] = await Promise.all([
    apiFetch<InvoiceItem>(`/invoices/${invoiceId}`),
    apiFetch<DunningEvent[]>(`/invoices/${invoiceId}/dunning`),
    apiFetch<InvoicePaymentHistoryResponse>(`/invoices/${invoiceId}/payments`),
    apiFetch<InvoiceCreditNoteHistoryResponse>(`/invoices/${invoiceId}/credit-notes`),
    apiFetch<InvoiceRefundHistoryResponse>(`/invoices/${invoiceId}/refunds`),
  ]);
  return {
    invoice,
    dunning,
    payments: payments.items,
    creditNotes: creditNotes.items,
    refunds: refunds.items,
  };
}

export function fetchAccountingLedger(year: string, currency = "EUR") {
  return apiFetch<AccountingLedgerPayload>(
    `/invoices/accounting-ledger?year=${encodeURIComponent(year)}&currency=${encodeURIComponent(currency)}`,
  );
}

export function fetchPrepaymentAdvancePreview(quoteId: string) {
  return apiFetch<PrepaymentAdvancePreview>(`/quotes/${quoteId}/advance-preview`);
}

export function fetchFinalInvoicePreview(quoteId: string, payload: JsonPayload) {
  return postJson<FinalInvoicePreview>(`/quotes/${quoteId}/final-preview`, payload);
}

export function createInvoice(quoteId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/quotes/${quoteId}/invoices`, payload);
}

export function createCounterpartyInvoice(payload: JsonPayload) {
  return postJson<InvoiceItem>("/invoices", payload);
}

export function updateInvoiceRelatedOrder(invoiceId: string, orderId: string | null) {
  return apiFetch<InvoiceItem>(`/invoices/${invoiceId}/related-order`, {
    method: "PUT",
    body: JSON.stringify({ related_order_id: orderId }),
  });
}

export function searchOrderOptions(search: string, signal?: AbortSignal) {
  const query = new URLSearchParams();
  if (search) query.set("search", search);
  const suffix = query.size > 0 ? `?${query}` : "";
  return apiFetch<OrderOption[]>(`/orders${suffix}`, { signal });
}

export async function searchInvoiceRecipientDirectory(params: {
  search?: string;
  entityType?: string;
  limit?: number;
} = {}) {
  const query = new URLSearchParams();
  if (params.search?.trim()) query.set("search", params.search.trim());
  if (params.entityType?.trim()) query.set("entity_type", params.entityType.trim());
  if (params.limit) query.set("limit", String(params.limit));
  const suffix = query.size ? `?${query.toString()}` : "";
  const response = await apiFetch<{ items: RecipientDirectoryItem[] }>(
    `/invoices/recipients/directory${suffix}`,
  );
  return response.items ?? [];
}

export async function fetchInvoiceTaxProfiles(): Promise<TaxProfileOption[]> {
  const response = await apiFetch<TaxProfileOption[] | { items?: TaxProfileOption[] }>(
    "/tax-profiles",
    { cacheTtlMs: INVOICE_LOOKUPS_CACHE_TTL_MS },
  );
  const rows = Array.isArray(response) ? response : response.items ?? [];
  return rows.filter((profile) => profile.is_active !== false);
}

export function updateInvoiceStatus(invoiceId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/status`, payload);
}

export function fetchInvoiceDraftEditor(invoiceId: string) {
  return apiFetch<DraftEditorPayload>(`/invoices/${invoiceId}/draft`);
}

export function updateInvoiceDraft(invoiceId: string, payload: JsonPayload) {
  return apiFetch<InvoiceItem>(`/invoices/${invoiceId}/draft`, {
    method: "PUT",
    body: JSON.stringify(payload),
  });
}

export function deleteInvoiceDraft(invoiceId: string) {
  return apiFetch<{ id: string; deleted: boolean }>(`/invoices/${invoiceId}`, {
    method: "DELETE",
  });
}

export function createInvoicePayment(invoiceId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/payments`, payload);
}

export function reverseInvoicePayment(
  invoiceId: string,
  paymentId: string,
  payload: JsonPayload,
) {
  return postJson(
    `/invoices/${invoiceId}/payments/${paymentId}/reversal`,
    payload,
  );
}

export function correctInvoicePayment(
  invoiceId: string,
  paymentId: string,
  payload: JsonPayload,
) {
  return postJson(
    `/invoices/${invoiceId}/payments/${paymentId}/correction`,
    payload,
  );
}

export function createInvoiceCreditNote(invoiceId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/credit-notes`, payload);
}

export function reverseInvoiceCreditNote(
  invoiceId: string,
  creditNoteId: string,
  payload: JsonPayload,
) {
  return postJson(
    `/invoices/${invoiceId}/credit-notes/${creditNoteId}/reversal`,
    payload,
  );
}

export function createInvoiceRefund(invoiceId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/refunds`, payload);
}

export function reverseInvoiceRefund(
  invoiceId: string,
  refundId: string,
  payload: JsonPayload,
) {
  return postJson(
    `/invoices/${invoiceId}/refunds/${refundId}/reversal`,
    payload,
  );
}

export function createCreditTransfer(invoiceId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/credit-transfers`, payload);
}

export function reverseCreditTransfer(invoiceId: string, transferId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/credit-transfers/${transferId}/reversal`, payload);
}

export function updateInvoiceVisibility(invoiceId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/visibility`, payload);
}

export function updateInvoicePayer(invoiceId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/payer`, payload);
}

export function updateInvoiceInternalNote(invoiceId: string, internalNote: string) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/internal-note`, {
    internal_note: internalNote.trim() || null,
  });
}

export function updateInvoiceLineComments(
  invoiceId: string,
  comments: { line_index: number; comment: string | null }[],
) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/line-comments`, { comments });
}

export function applyInvoicePrepayment(invoiceId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(
    `/invoices/${invoiceId}/prepayment-allocations`,
    payload,
  );
}

export function closeAdvanceRest(invoiceId: string) {
  return postJson<{ document_number: string; amount_gross: string; invoice: InvoiceItem }>(
    `/invoices/${invoiceId}/advance-rest`,
    {},
  );
}

export function releaseInvoicePrepayment(
  invoiceId: string,
  allocationId: string,
) {
  return apiFetch<InvoiceItem>(
    `/invoices/${invoiceId}/prepayment-allocations/${allocationId}`,
    { method: "DELETE" },
  );
}

export function createDunningEvent(invoiceId: string, payload: JsonPayload) {
  return postJson<DunningEvent>(`/invoices/${invoiceId}/dunning`, payload);
}

export function setInvoiceDunningBlock(invoiceId: string, reason: string) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/dunning-block`, { reason });
}

export function clearInvoiceDunningBlock(invoiceId: string, reason: string) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/dunning-block/clear`, { reason });
}

export function fetchStornoPdfBlob(invoiceId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/storno/pdf`);
}

export function fetchInvoicePdfBlob(invoiceId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/pdf`);
}

export function fetchCreditNotePdfBlob(invoiceId: string, creditNoteId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/credit-notes/${creditNoteId}/pdf`);
}

export function fetchDunningLetterBlob(invoiceId: string, dunningEventId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/dunning/${dunningEventId}/pdf`);
}

export function fetchInvoiceZugferdXmlBlob(invoiceId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/zugferd.xml`);
}

export function fetchCreditNoteZugferdXmlBlob(invoiceId: string, creditNoteId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/credit-notes/${creditNoteId}/zugferd.xml`);
}

export function fetchStornoZugferdXmlBlob(invoiceId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/storno/zugferd.xml`);
}

export function fetchAccountingLedgerExportBlob(year: string, currency = "EUR") {
  return fetchProtectedBlob(`/invoices/accounting-ledger/export?year=${encodeURIComponent(year)}&currency=${encodeURIComponent(currency)}`);
}
