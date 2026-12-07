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
    // The recent list is capped; open quotes are fetched separately so an
    // older one can still be invoiced.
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

/**
 * The prepayment advance the server would create from the quote, built by
 * the same code as the invoice (money QA 2026-11-15): the dialog shows this
 * split instead of computing its own.
 */
export function fetchPrepaymentAdvancePreview(quoteId: string) {
  return apiFetch<PrepaymentAdvancePreview>(`/quotes/${quoteId}/advance-preview`);
}

/** The final invoice these lines make and the advance set-off of its release. */
export function fetchFinalInvoicePreview(quoteId: string, payload: JsonPayload) {
  return postJson<FinalInvoicePreview>(`/quotes/${quoteId}/final-preview`, payload);
}

export function createInvoice(quoteId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/quotes/${quoteId}/invoices`, payload);
}

/** Creates a standalone outgoing invoice to a clinic/provider, doctor, or counterparty. */
export function createCounterpartyInvoice(payload: JsonPayload) {
  return postJson<InvoiceItem>("/invoices", payload);
}

/**
 * Sets, changes or removes (`null`) the order a counterparty invoice was
 * earned on: internal, never printed; allowed in every status.
 */
export function updateInvoiceRelatedOrder(invoiceId: string, orderId: string | null) {
  return apiFetch<InvoiceItem>(`/invoices/${invoiceId}/related-order`, {
    method: "PUT",
    body: JSON.stringify({ related_order_id: orderId }),
  });
}

/** Orders of every status by number, patient name or PID. */
export function searchOrderOptions(search: string, signal?: AbortSignal) {
  const query = new URLSearchParams();
  if (search) query.set("search", search);
  const suffix = query.size > 0 ? `?${query}` : "";
  return apiFetch<OrderOption[]>(`/orders${suffix}`, { signal });
}

/** Searches clinics/providers, doctors, staff, patients, leads, interpreters, and insurers for counterparty invoicing. */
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

/** Loads active VAT/tax profiles for free-form counterparty invoice line items. */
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

/** What the draft editor offers (header, open quote lines or advance groups). */
export function fetchInvoiceDraftEditor(invoiceId: string) {
  return apiFetch<DraftEditorPayload>(`/invoices/${invoiceId}/draft`);
}

/** Saves the draft editor: header always, lines or advance split when changed. */
export function updateInvoiceDraft(invoiceId: string, payload: JsonPayload) {
  return apiFetch<InvoiceItem>(`/invoices/${invoiceId}/draft`, {
    method: "PUT",
    body: JSON.stringify(payload),
  });
}

/** Deletes a draft invoice; an issued invoice is refused by the server. */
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

/** Moves (part of) an invoice's credit balance to another open invoice. */
export function createCreditTransfer(invoiceId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/credit-transfers`, payload);
}

/** Reverses both legs of a credit transfer. */
export function reverseCreditTransfer(invoiceId: string, transferId: string, payload: JsonPayload) {
  return postJson(`/invoices/${invoiceId}/credit-transfers/${transferId}/reversal`, payload);
}

export function updateInvoiceVisibility(invoiceId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/visibility`, payload);
}

export function updateInvoicePayer(invoiceId: string, payload: JsonPayload) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/payer`, payload);
}

/**
 * Sets or clears the staff-only internal note: never printed, never shown in
 * the portal; editable in every status (not part of the issued document).
 */
export function updateInvoiceInternalNote(invoiceId: string, internalNote: string) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/internal-note`, {
    internal_note: internalNote.trim() || null,
  });
}

/** Sets or clears the remarks of positions of a draft invoice. */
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

/**
 * Closes the rest of an advance invoice that a released final invoice
 * settles with a credit note (unpaid part dropped, unused paid money
 * becomes the patient's refundable credit).
 */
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

/** Sets the dunning block (Mahnsperre) with a reason; returns the invoice. */
export function setInvoiceDunningBlock(invoiceId: string, reason: string) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/dunning-block`, { reason });
}

/** Clears the dunning block with a reason; returns the invoice. */
export function clearInvoiceDunningBlock(invoiceId: string, reason: string) {
  return postJson<InvoiceItem>(`/invoices/${invoiceId}/dunning-block/clear`, { reason });
}

/** The archived cancellation document (Stornorechnung) of a cancelled invoice. */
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

/** E-invoice XML (381 / reversal 380) of a credit note, as embedded in its stored PDF. */
export function fetchCreditNoteZugferdXmlBlob(invoiceId: string, creditNoteId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/credit-notes/${creditNoteId}/zugferd.xml`);
}

/** E-invoice XML (381) of the cancellation document (Stornorechnung). */
export function fetchStornoZugferdXmlBlob(invoiceId: string) {
  return fetchProtectedBlob(`/invoices/${invoiceId}/storno/zugferd.xml`);
}

export function fetchAccountingLedgerExportBlob(year: string, currency = "EUR") {
  return fetchProtectedBlob(`/invoices/accounting-ledger/export?year=${encodeURIComponent(year)}&currency=${encodeURIComponent(currency)}`);
}
