import {
  addDaysToDateKey,
  appDateKey,
  appDateKeyOf,
  formatAppDate,
  formatAppDateTime,
} from "@/lib/app-time-zone";
import { formatMoneyAmount, moneyLineAmounts, moneyLinePartAmounts, roundCents, toCents } from "@/lib/money";
import { hasCapability, type Actor } from "@/lib/permissions";
import { payerRelationshipKindLabel, type PayerRelationshipKind } from "@/pages/leads/model/lead-payer";
import { blankReceivedPayment } from "./document-terms";

import { createFinalInvoiceSelection, finalServiceQuantity, isFinalSelectionValid } from "./final-invoice";

import type {
  AccountingLedgerPayload,
  AdvanceBasis,
  CreateForm,
  DeliveredOrderService,
  DunningEvent,
  Filters,
  InvoiceItem,
  InvoiceLineItem,
  InvoiceRecipient,
  InvoiceStatus,
  InvoiceType,
  InvoiceDisplayStatus,
  InvoicesPermissions,
  PayerForm,
  PayerRelationOption,
  PayerRole,
  QuoteDraftInvoice,
  QuoteOption,
  StatusForm,
  VisibilityForm,
} from "./types";

/** Every invoice type: lists and filters show existing interim invoices too. */
export const INVOICE_TYPES: InvoiceType[] = ["advance", "interim", "final"];

/**
 * Types a new invoice can be started as. «Промежуточный» (interim) is offered
 * again (owner 2026-11-18, reversing 2026-11-17).
 */
export const NEW_INVOICE_TYPES: InvoiceType[] = ["advance", "interim", "final"];

export const INVOICE_STATUSES: InvoiceStatus[] = [
  "draft",
  "sent",
  "partially_paid",
  "paid",
  "overdue",
  "cancelled",
];

/** Status filter values of the invoice lists: stored statuses, `credited` and `advance_covered` (QA2 S3). */
export const INVOICE_FILTER_STATUSES: InvoiceDisplayStatus[] = [
  "draft",
  "sent",
  "partially_paid",
  "advance_covered",
  "paid",
  "credited",
  "overdue",
  "cancelled",
];

/** Status shown to users (server `display_status`, else the stored status). */
export function invoiceDisplayStatus(
  invoice: Pick<InvoiceItem, "status" | "display_status">
    & Partial<Pick<InvoiceItem, "amount_to_pay" | "prepayment_applied_amount" | "advance_credit_available" | "paid_amount">>,
): string {
  const status = invoice.display_status || invoice.status;
  // Only the advance was set off and the rest is open: not «Частично
  // оплачен» right after the issue (QA3 A S3-15).
  if (
    status === "partially_paid"
    && invoice.amount_to_pay !== undefined && invoice.amount_to_pay !== null
    && toCents(Number(invoice.amount_to_pay)) > 0
    && toCents(Number(invoice.prepayment_applied_amount ?? 0)) > 0
    && toCents(Number(invoice.paid_amount ?? 0)) <= 0
  ) {
    return "advance_set_off";
  }
  // A settlement invoice the order's advances cover in full reads paid, not
  // part paid (money QA 2026-11-15, D-03), once the advance is set off on it.
  // Covered only by advance money not yet set off, it is not paid yet (QA
  // 2026-11-19, S2-3: an interim read «Оплачен» with 0,00 paid). Part set
  // off with the rest still waiting for advance money is not paid either (QA
  // 2026-12-08, T4-01: «Оплачен» next to «К оплате 400,00 €»).
  if (
    ["partially_paid", "sent", "overdue"].includes(status)
    && invoice.amount_to_pay !== undefined && invoice.amount_to_pay !== null
    && toCents(Number(invoice.amount_to_pay)) <= 0
  ) {
    if (toCents(Number(invoice.advance_credit_available ?? 0)) > 0) return "advance_covered";
    if (toCents(Number(invoice.prepayment_applied_amount ?? 0)) > 0) return "paid";
  }
  return status;
}

/** The active dunning block of an invoice (list or detail payload). */
export function activeDunningBlock(
  invoice: Pick<InvoiceItem, "dunning_block"> | null | undefined,
): { reason: string; blocked_at: string | null } | null {
  const block = invoice?.dunning_block;
  if (!block) return null;
  if ("active" in block) return block.active;
  return block;
}

/**
 * Which reason a status change needs: cancelling a released invoice issues a
 * cancellation document (the reason is printed on it, optional), moving an
 * overdue invoice back to sent sets a dunning block (reason required).
 */
export function statusChangeReasonKind(
  invoice: Pick<InvoiceItem, "status" | "released_at">,
  nextStatus: string,
): "storno" | "dunning_block" | null {
  if (nextStatus === "cancelled" && invoice.status !== "cancelled" && isInvoiceReleased(invoice)) {
    return "storno";
  }
  if (invoice.status === "overdue" && nextStatus === "sent") return "dunning_block";
  return null;
}

/**
 * Manual status moves accepted by POST /invoices/{id}/status. `paid` and
 * `partially_paid` are derived from the payment journal and never picked by hand.
 * Sending a draft releases it (number, invoice date); a released invoice never
 * returns to draft.
 */
const INVOICE_STATUS_TRANSITIONS: Record<InvoiceStatus, InvoiceStatus[]> = {
  draft: ["sent", "cancelled"],
  sent: ["overdue", "cancelled"],
  partially_paid: ["sent", "overdue", "cancelled"],
  paid: [],
  overdue: ["sent", "cancelled"],
  cancelled: [],
};

export function canPickInvoiceStatus(current: string, next: InvoiceStatus): boolean {
  return (
    current === next ||
    (INVOICE_STATUS_TRANSITIONS[current as InvoiceStatus] ?? []).includes(next)
  );
}

/** Payment term the server applies when a draft is released without a due date. */
export const DEFAULT_INVOICE_PAYMENT_TERM_DAYS = 14;

/** Whether the invoice was issued (numbered); drafts, also cancelled ones, were not. */
export function isInvoiceReleased(invoice: Pick<InvoiceItem, "released_at" | "status">) {
  if (invoice.released_at !== undefined) return Boolean(invoice.released_at);
  return invoice.status !== "draft";
}

/**
 * Whether an issued invoice can still be cancelled by Storno: the server
 * refuses it once payments or credit notes are booked on it; then a full
 * credit note corrects it (QA 2026-11-15, A-2). A final invoice's Storno
 * releases the advances it deducted, also once they settled it in full
 * (QA 2026-11-16 S2-2); other invoices with applied prepayment are refused.
 */
export function canStornoInvoice(
  invoice: Pick<
    InvoiceItem,
    "released_at" | "status" | "paid_amount" | "credited_amount" | "prepayment_applied_amount" | "invoice_type"
  > & Partial<Pick<InvoiceItem, "release_advance_rest_gross">>,
) {
  if (!isInvoiceReleased(invoice) || invoice.status === "cancelled" || invoice.status === "draft") return false;
  // Advance money the release of a final set off as a payment goes back with
  // its Storno; only cash the patient paid on it blocks (verify2-A S2-3).
  const releaseRest = invoice.invoice_type === "final" ? Number(invoice.release_advance_rest_gross ?? 0) : 0;
  const cash = Number(invoice.paid_amount ?? 0) - releaseRest;
  if (cash > 0.004 || Number(invoice.credited_amount ?? 0) > 0) return false;
  if (Number(invoice.prepayment_applied_amount ?? 0) > 0 || releaseRest > 0) return invoice.invoice_type === "final";
  return canPickInvoiceStatus(invoice.status, "cancelled");
}

/** The invoice number, or the draft label for an invoice not released yet. */
export function invoiceDisplayNumber(
  invoice: Pick<InvoiceItem, "invoice_number">,
  draftLabel: string,
) {
  return invoice.invoice_number?.trim() || draftLabel;
}

/**
 * The invoice date to show. A draft gets its number and date only when it is
 * released; until then `issued_at` is merely its creation time.
 */
export function invoiceIssuedAt(
  invoice: Pick<InvoiceItem, "issued_at" | "released_at" | "status">,
) {
  return isInvoiceReleased(invoice) ? invoice.issued_at : null;
}

/** Due date the server sets on release when none is given: today (Berlin) + payment term. */
export function defaultReleaseDueDate(today: Date, termDays = DEFAULT_INVOICE_PAYMENT_TERM_DAYS) {
  return addDaysToDateKey(appDateKey(today), termDays);
}

/**
 * The due date field of a draft (owner 2026-11-17): empty = the release sets
 * invoice date + term; a typed date stays, marked when it gives less than the
 * term counted from a release today.
 */
export function releaseDueDateState(value: string, today: Date, termDays = DEFAULT_INVOICE_PAYMENT_TERM_DAYS) {
  const defaultDate = defaultReleaseDueDate(today, termDays);
  return {
    defaultDate,
    termDays,
    empty: !value,
    shorterThanTerm: Boolean(value) && value < defaultDate,
  };
}

/**
 * Why the status form cannot be saved as it is: a draft is released with a due
 * date on or after the invoice date (today); a released invoice keeps its due
 * date; a Storno and a dunning block need a reason of 3 or more characters,
 * like the server (QA T4-14).
 */
export function invoiceStatusFormProblem(
  invoice: Pick<InvoiceItem, "status" | "released_at" | "due_date">,
  form: Pick<StatusForm, "status" | "dueDate"> & { reason?: string },
  today: Date,
): "due_date_before_invoice_date" | "due_date_locked" | "reason_required" | null {
  if (
    statusChangeReasonKind(invoice, form.status) !== null &&
    (form.reason ?? "").trim().length < 3
  ) {
    return "reason_required";
  }
  const releasing = invoice.status === "draft" && form.status === "sent";
  if (releasing && form.dueDate && form.dueDate < appDateKey(today)) {
    return "due_date_before_invoice_date";
  }
  if (
    isInvoiceReleased(invoice) &&
    invoice.due_date &&
    form.dueDate &&
    form.dueDate !== invoice.due_date
  ) {
    return "due_date_locked";
  }
  return null;
}

/**
 * Which PDF a download serves: a live draft preview, the archived document, or
 * (for invoices issued before documents were kept) the copy archived on the
 * first download.
 */
export function invoiceDocumentState(
  invoice: Pick<InvoiceItem, "status" | "released_at" | "stored_document">,
): "draft_preview" | "archived" | "archived_on_first_download" {
  if (!isInvoiceReleased(invoice)) return "draft_preview";
  return invoice.stored_document ? "archived" : "archived_on_first_download";
}

/** A released invoice keeps its due date; one issued without it may still get one. */
export function canEditInvoiceDueDate(
  invoice: Pick<InvoiceItem, "status" | "released_at" | "due_date">,
) {
  return !isInvoiceReleased(invoice) || !invoice.due_date;
}

export const DEFAULT_FILTERS: Filters = {
  search: "",
  scope: "",
  patientId: "",
  orderId: "",
  quoteId: "",
  status: "",
  invoiceType: "",
};

/**
 * The list filters of /invoices kept in the URL, so a reload or a shared link
 * keeps them (QA T4-06): `q` search, `status`, `scope`, `type`. `invoice_type`
 * is not used: it starts a new invoice of that type.
 */
export function invoiceListFiltersFromUrl(
  params: Pick<URLSearchParams, "get">,
): Pick<Filters, "search" | "status" | "scope" | "invoiceType"> {
  const status = params.get("status") ?? "";
  const scope = params.get("scope") ?? "";
  const invoiceType = params.get("type") ?? "";
  return {
    search: params.get("q") ?? "",
    status: (INVOICE_FILTER_STATUSES as string[]).includes(status) ? status : "",
    scope: scope === "patient" || scope === "counterparty" ? scope : "",
    invoiceType: (INVOICE_TYPES as string[]).includes(invoiceType) ? invoiceType : "",
  };
}

/**
 * The URL patch for a list filter value; an empty value leaves the URL. A
 * changed filter starts at the first page, like the quick filters.
 */
export function invoiceListFilterQuery(
  filters: Partial<Pick<Filters, "search" | "status" | "scope" | "invoiceType">>,
): Record<string, string | null> {
  const patch: Record<string, string | null> = { page: null };
  if (filters.search !== undefined) patch.q = filters.search.trim() || null;
  if (filters.status !== undefined) patch.status = filters.status || null;
  if (filters.scope !== undefined) patch.scope = filters.scope || null;
  if (filters.invoiceType !== undefined) patch.type = filters.invoiceType || null;
  return patch;
}

/** Whether an invoice is a standalone counterparty / clinic / B2B invoice without a patient context. */
export function isCounterpartyInvoice(
  invoice: Pick<InvoiceItem, "invoice_scope" | "patient_id"> | null | undefined,
): boolean {
  if (!invoice) return false;
  return invoice.invoice_scope === "counterparty" || invoice.patient_id === null;
}

/** Primary display subject for an invoice: patient name for patient invoices, recipient/provider name for counterparty invoices. */
export function invoiceSubjectName(
  invoice:
    | Pick<
        InvoiceItem,
        | "patient_name"
        | "recipient"
        | "recipient_provider_name"
        | "recipient_provider_doctor_name"
        | "payer"
      >
    | null
    | undefined,
  fallback = "-",
): string {
  if (!invoice) return fallback;
  return (
    invoice.patient_name?.trim() ||
    invoice.recipient?.name?.trim() ||
    invoice.recipient_provider_doctor_name?.trim() ||
    invoice.recipient_provider_name?.trim() ||
    invoice.payer?.contact_name?.trim() ||
    invoice.payer?.provider_doctor_name?.trim() ||
    invoice.payer?.provider_name?.trim() ||
    invoice.payer?.patient_name?.trim() ||
    fallback
  );
}

/** Localized badge label for a counterparty recipient's entity type. */
export function recipientEntityTypeLabel(
  entityType: string | null | undefined,
  lang: "de" | "ru",
): string | null {
  switch (entityType) {
    case "provider":
      return lang === "de" ? "Klinik / Anbieter" : "Клиника / провайдер";
    case "provider_doctor":
      return lang === "de" ? "Arzt" : "Врач";
    case "provider_staff":
      return lang === "de" ? "Klinik-Kontakt" : "Контакт клиники";
    case "lead":
      return lang === "de" ? "Lead" : "Лид";
    case "interpreter":
      return lang === "de" ? "Dolmetscher" : "Переводчик";
    case "insurance_provider":
      return lang === "de" ? "Versicherung" : "Страховая";
    case "patient":
      return lang === "de" ? "Patient" : "Пациент";
    case "custom":
      return lang === "de" ? "Empfänger" : "Контрагент";
    default:
      return null;
  }
}

export const DEFAULT_INVOICE_PAGE_SIZE = 50;

export const EMPTY_ACCOUNTING_SUMMARY: AccountingLedgerPayload["summary"] = {
  income_gross: "0.00",
  expense_gross: "0.00",
  net_surplus: "0.00",
  service_revenue_gross: "0.00",
  cost_passthrough_revenue_gross: "0.00",
  provider_expense_gross: "0.00",
};

export function invoicesPermissions(actor?: Actor): InvoicesPermissions {
  return {
    canView: hasCapability(actor, "invoices.view"),
    canCreate: hasCapability(actor, "invoices.create"),
    canManage: hasCapability(actor, "invoices.finance"),
    canAccounting: hasCapability(actor, "accounting.view"),
    canEditPayer: hasCapability(actor, "invoices.payer"),
  };
}

/** `?created_within_days=` of a dashboard link: a whole number of days, else no filter. */
export function parseCreatedWithinDays(value: string | null | undefined): number | null {
  if (!value || !/^\d{1,4}$/.test(value)) return null;
  const days = Number(value);
  return days >= 1 && days <= 3660 ? days : null;
}

export function buildInvoicesPath(
  filters: Filters,
  page: number,
  perPage = DEFAULT_INVOICE_PAGE_SIZE,
  /** The Billing home's «invoices in 30 days» counter: `?created_within_days=30`. */
  createdWithinDays: number | null = null,
  /** The Billing home's «requested advances» counter: `?open_advances=1` — open advance invoices only. */
  openAdvances = false,
) {
  const params = new URLSearchParams();
  if (createdWithinDays) params.set("created_within_days", String(createdWithinDays));
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.scope) params.set("scope", filters.scope);
  if (filters.patientId) params.set("patient_id", filters.patientId);
  if (filters.orderId) params.set("order_id", filters.orderId);
  if (filters.quoteId) params.set("quote_id", filters.quoteId);
  if (filters.status) params.set("status", filters.status);
  if (openAdvances) {
    params.set("invoice_type", "advance");
    params.set("open", "true");
  } else if (filters.invoiceType) {
    params.set("invoice_type", filters.invoiceType);
  }
  params.set("page", String(page));
  params.set("per_page", String(perPage));
  return params.size ? `/invoices?${params.toString()}` : "/invoices";
}

export function buildSearchParams(
  current: URLSearchParams,
  patch: Record<string, string | null | undefined>,
) {
  const next = new URLSearchParams(current);
  for (const [key, value] of Object.entries(patch)) {
    if (!value) next.delete(key);
    else next.set(key, value);
  }
  return next;
}

export function blankCreateForm(quoteId = ""): CreateForm {
  return {
    advanceBasis: "prepayment",
    quoteId,
    invoiceType: "final",
    dueDate: "",
    notes: "",
    internalNote: "",
    selectedLineIndexes: [],
    lineQuantities: {},
    lineComments: {},
    receivedPayment: blankReceivedPayment(),
    servicePeriod: null,
    orderServiceQuantities: {},
  };
}

/** Longest remark a position can carry; the server refuses longer ones. */
export const INVOICE_LINE_COMMENT_MAX_LENGTH = 300;

/** The selected positions as the API takes them; a remark is sent only when one was typed. */
export function invoiceLineSelectionPayload(
  form: Pick<CreateForm, "selectedLineIndexes" | "lineQuantities" | "lineComments">,
) {
  // A final invoice line at 0 is left out (not delivered).
  return form.selectedLineIndexes.flatMap((lineIndex) => {
    const comment = (form.lineComments[String(lineIndex)] ?? "").trim();
    const quantity = Number(form.lineQuantities[String(lineIndex)] || 0);
    return quantity > 0 ? [{
      line_index: lineIndex,
      quantity,
      ...(comment ? { comment } : {}),
    }] : [];
  });
}

/** Whether the linked order service was cancelled and cannot be billed (T1-26). */
export function isQuoteLineCancelled(
  line: Pick<InvoiceLineItem, "service_cancelled" | "interim_blocked">,
) {
  return Boolean(line.service_cancelled || line.interim_blocked === "service_cancelled");
}

export function invoiceLineQuantityAvailable(
  line: InvoiceLineItem,
  invoiceType: InvoiceType,
) {
  // A cancelled service cannot be billed on any invoice type (T1-26).
  if (isQuoteLineCancelled(line)) return 0;
  // An interim never bills the estimated outlays or a pass-through cost not
  // incurred yet (QA3 C S1-1); no invoice bills a line whose terms changed
  // after the estimate before a new KV/EA version (QA3 D S2-2).
  if (invoiceType === "interim" && line.interim_blocked) return 0;
  if (invoiceType !== "advance" && line.terms_outdated) return 0;
  // An advance takes the quoted quantity no invoice bills yet (QA 2026-11-01, Y2 B1).
  const quantity = invoiceType === "advance"
    ? Number(line.quantity ?? 0) - Number(line.invoiced_quantity ?? 0)
    : Number(line.remaining_quantity ?? line.quantity ?? 0);
  return Number.isFinite(quantity) ? Math.max(0, quantity) : 0;
}

export function createInvoiceLineSelection(
  lines: InvoiceLineItem[],
  invoiceType: InvoiceType,
  extras: DeliveredOrderService[] = [],
) {
  if (invoiceType === "final") return createFinalInvoiceSelection(lines, extras);
  return {
    orderServiceQuantities: invoiceType === "interim"
      ? Object.fromEntries(extras.map((extra) => [
          extra.order_leistung_id,
          Number(extra.quantity) > 0 ? String(Number(extra.quantity)) : "",
        ]))
      : {},
    selectedLineIndexes: lines.flatMap((line, index) =>
      invoiceLineQuantityAvailable(line, invoiceType) > 0 ? [index] : [],
    ),
    lineQuantities: Object.fromEntries(lines.map((line, index) => [
      String(index), String(invoiceLineQuantityAvailable(line, invoiceType)),
    ])),
  };
}

/**
 * Ticks or unticks one quote line in «Новый счёт». A ticked line without a
 * quantity gets what can still be billed, like «Выбрать все»: an empty field
 * read as an error the moment it was ticked (QA T1-24, T4-08). A quantity
 * already typed stays.
 */
export function toggleInvoiceLineSelection(
  form: Pick<CreateForm, "selectedLineIndexes" | "lineQuantities" | "invoiceType">,
  line: InvoiceLineItem,
  index: number,
  checked: boolean,
): Pick<CreateForm, "selectedLineIndexes" | "lineQuantities"> {
  if (!checked || isQuoteLineCancelled(line) || invoiceLineQuantityAvailable(line, form.invoiceType) <= 0) {
    return {
      selectedLineIndexes: form.selectedLineIndexes.filter((item) => item !== index),
      lineQuantities: form.lineQuantities,
    };
  }
  const key = String(index);
  const typed = String(form.lineQuantities[key] ?? "").trim();
  const parsed = Number(typed.replace(",", "."));
  const keepsTyped = typed !== "" && !(Number.isFinite(parsed) && parsed <= 0);
  return {
    selectedLineIndexes: [...new Set([...form.selectedLineIndexes, index])].sort((a, b) => a - b),
    lineQuantities: keepsTyped
      ? form.lineQuantities
      : { ...form.lineQuantities, [key]: String(invoiceLineQuantityAvailable(line, form.invoiceType)) },
  };
}

/**
 * Approved package overage the invoice adds on top of the selected lines: the
 * server puts it on the invoice that bills the quote's last open quantities
 * (QA 2026-11-01, T3-7: the dialog showed 571,20 for a draft of 684,25).
 */
export function invoiceSelectionPackageOverage(
  quote: Pick<QuoteOption, "open_package_overage_net" | "open_package_overage_gross"> | null,
  lines: InvoiceLineItem[],
  form: Pick<CreateForm, "invoiceType" | "selectedLineIndexes" | "lineQuantities">,
) {
  const gross = Number(quote?.open_package_overage_gross ?? 0);
  const net = Number(quote?.open_package_overage_net ?? 0);
  const none = { net: 0, vat: 0, gross: 0 };
  if (form.invoiceType === "advance" || !Number.isFinite(gross) || gross <= 0) return none;
  // The final invoice settles the quote, whatever quantities it bills.
  const billsTheRest = form.invoiceType === "final" || lines.every((line, index) => {
    const available = invoiceLineQuantityAvailable(line, form.invoiceType);
    return available === 0 || (form.selectedLineIndexes.includes(index)
      && Number(form.lineQuantities[String(index)]) === available);
  });
  return billsTheRest ? { net, vat: roundCents(gross - net), gross } : none;
}

/**
 * Overage approved after every quote line was billed: an interim invoice
 * without lines bills it alone (QA 2026-11-01, X3 NEW-1).
 */
export function isOverageOnlyInvoice(
  quote: QuoteOption | null | undefined,
  form: Pick<CreateForm, "invoiceType">,
) {
  return form.invoiceType === "interim"
    && Number(quote?.open_package_overage_gross ?? 0) > 0
    && Boolean(quote?.line_items.every((line) => invoiceLineQuantityAvailable(line, "final") === 0));
}

/** Why a line of the create dialog cannot be billed by this invoice type, if a rule says so. */
export function lineBlockedText(line: InvoiceLineItem, invoiceType: InvoiceType, de: boolean): string | null {
  if (isQuoteLineCancelled(line)) {
    return de ? "Leistung storniert – nicht abrechenbar" : "Услуга отменена — не выставляется в счёт";
  }
  if (invoiceType !== "advance" && line.terms_outdated) {
    return de
      ? "Kostenvoranschlag veraltet: Konditionen der Position geändert — neue Version von KV/EA erstellen"
      : "Смета устарела: условия позиции изменены — создайте новую версию КВ/ЕА";
  }
  if (invoiceType === "interim" && line.interim_blocked === "estimated_outlays") {
    return de
      ? "Voraussichtliche Auslagen kommen nicht auf eine Zwischenrechnung"
      : "Ожидаемые расходы не выставляются промежуточным счётом";
  }
  if (invoiceType === "interim" && line.interim_blocked === "pass_through_not_incurred") {
    return de ? "Durchlaufender Posten noch nicht angefallen" : "Транзитный расход ещё не возник";
  }
  return null;
}

/**
 * An interim bills a service outside the estimate from 0 up to what was
 * delivered; a Kostenübernahme only whole (it is never split).
 */
export function isInterimServiceQuantityValid(extra: DeliveredOrderService, quantity: number) {
  if (!Number.isFinite(quantity) || quantity < 0) return false;
  const delivered = Number(extra.quantity);
  if (extra.is_cost_passthrough) return quantity === 0 || quantity === delivered;
  return Math.round(quantity * 100) <= Math.round(delivered * 100);
}

/** What stays of the service when the interim bills `quantity` of it; 0 for none. */
export function interimServiceRest(extra: DeliveredOrderService, quantity: number) {
  if (extra.is_cost_passthrough || !(quantity > 0) || !isInterimServiceQuantityValid(extra, quantity)) return 0;
  const rest = (Math.round(Number(extra.quantity) * 10000) - Math.round(quantity * 10000)) / 10000;
  return rest > 0 ? rest : 0;
}

/**
 * The basket splits an interim makes before it is created: the item keeps the
 * billed part, the rest becomes an item of its own (open by default).
 */
export function interimServiceSplits(form: CreateForm, extras: DeliveredOrderService[] = []) {
  if (form.invoiceType !== "interim") return [];
  return extras.flatMap((extra) => {
    const quantity = finalServiceQuantity(form, extra.order_leistung_id);
    if (!(interimServiceRest(extra, quantity) > 0)) return [];
    return [{
      orderLeistungId: extra.order_leistung_id,
      quantity: String(quantity),
      remainder: form.orderServiceRemainders?.[extra.order_leistung_id] ?? "open",
    }];
  });
}

export function isInvoiceSelectionValid(lines: InvoiceLineItem[], form: CreateForm, extras: DeliveredOrderService[] = []) {
  if (form.invoiceType === "final") return isFinalSelectionValid(lines, form, extras);
  const selected = new Set(form.selectedLineIndexes);
  // An interim may bill delivered services outside the estimate too (QA3 C S3-13).
  const extraQuantities = form.invoiceType === "interim"
    ? extras.map((extra) => ({ extra, quantity: finalServiceQuantity(form, extra.order_leistung_id) }))
    : [];
  // A part splits the item first, so its rest stays in the basket (owner 2026-12-03).
  if (extraQuantities.some(({ extra, quantity }) => !isInterimServiceQuantityValid(extra, quantity))) return false;
  const billsExtras = extraQuantities.some(({ quantity }) => quantity > 0);
  if ((!selected.size && !billsExtras) || selected.size !== form.selectedLineIndexes.length) return false;
  for (const index of selected) {
    const line = lines[index];
    const quantity = Number(form.lineQuantities[String(index)]);
    if (!line || !Number.isFinite(quantity) || quantity <= 0 ||
      quantity > invoiceLineQuantityAvailable(line, form.invoiceType)) return false;
  }
  return true;
}

// Nothing can be invoiced from these quotes any more. A quote is superseded when
// a newer quote of the same order was created; its issued invoices stay valid.
const CLOSED_QUOTE_STATUSES = new Set(["rejected", "expired", "superseded"]);

export function isQuoteClosedForInvoicing(status: string | null | undefined) {
  return CLOSED_QUOTE_STATUSES.has(status ?? "");
}

// Paid advances still need a settlement invoice. Availability is determined by
// the unbilled scope and active invoice types, not the quote's payment total.
/**
 * Interim invoices billed every estimate line and nothing outside it waits:
 * a final invoice without positions closes the order with one line at
 * 0,00 € naming the interim invoices (QA2 D S2-2).
 */
export function isClosingFinalPossible(
  quote: QuoteOption | null | undefined,
  form: Pick<CreateForm, "invoiceType">,
) {
  return form.invoiceType === "final"
    && Boolean(quote?.patient_id)
    && !isQuoteClosedForInvoicing(quote?.status)
    && !quote?.active_invoice_types?.includes("final")
    && Boolean(quote?.active_invoice_types?.includes("interim"))
    // A draft interim bills nothing yet: the server closes the order only
    // after released interim invoices (`closing_final::closing_interims`).
    && !quote?.draft_invoices?.length
    && Boolean(quote?.line_items.length)
    && Boolean(quote?.line_items.every((line) => invoiceLineQuantityAvailable(line, "final") === 0))
    && !quote?.delivered_services_outside_quote?.length;
}

/**
 * Why a quote cannot take this invoice type although it is still open, for a
 * disabled option in the select (QA2 D S2-4): a second positions advance.
 */
export function quoteUnavailableReason(
  quote: QuoteOption,
  invoiceType: InvoiceType,
  lang: "de" | "ru",
): string | null {
  if (isQuoteAvailableForInvoice(quote, invoiceType)) return null;
  if (!quote.patient_id || isQuoteClosedForInvoicing(quote.status)) return null;
  if (invoiceType === "advance" && quote.active_invoice_types?.includes("advance")
    && !quote.active_invoice_types?.includes("final")
    && quote.line_items.some((line) => invoiceLineQuantityAvailable(line, "final") > 0)) {
    return lang === "de"
      ? "Abschlag bereits gestellt – Rest per Zwischen- oder Schlussrechnung"
      : "аванс уже выставлен – остаток промежуточным или финальным счётом";
  }
  if (quoteHeldByDraft(quote, invoiceType)) {
    return lang === "de"
      ? "Rechnungsentwurf nicht ausgestellt"
      : "черновик счёта не выставлен";
  }
  return null;
}

/**
 * The unreleased draft that keeps `invoiceType` from billing this open
 * quote: it reserves the quantities until it is released or deleted (owner
 * 2026-11-28: under «Промежуточный» the quote vanished without a reason,
 * although its interim invoice only waited in a draft). Null when the type
 * can bill the quote, or something else than a draft stands in the way.
 */
export function quoteHeldByDraft(
  quote: QuoteOption | null | undefined,
  invoiceType: InvoiceType,
): QuoteDraftInvoice | null {
  const draft = quote?.draft_invoices?.[0];
  if (!quote || !draft || !quote.patient_id || isQuoteClosedForInvoicing(quote.status)) return null;
  if (invoiceType === "final") return isQuoteAvailableForInvoice(quote, invoiceType) ? null : draft;
  // An interim still bills approved overage or delivered services outside the estimate.
  if (isOverageOnlyInvoice(quote, { invoiceType })) return null;
  if (invoiceType === "interim" && quote.delivered_services_outside_quote?.length) return null;
  return quote.line_items.some((line) => invoiceLineQuantityAvailable(line, invoiceType) > 0) ? null : draft;
}

/** Whether an unreleased draft of the quote bills this line. */
export function isQuoteLineInDraft(quote: QuoteOption | null | undefined, lineIndex: number) {
  return Boolean(quote?.draft_invoices?.some((draft) => draft.line_indexes?.includes(lineIndex)));
}

export function isQuoteAvailableForInvoice(quote: QuoteOption, invoiceType: InvoiceType) {
  if (!quote.patient_id || isQuoteClosedForInvoicing(quote.status)) return false;
  if (isOverageOnlyInvoice(quote, { invoiceType })) return true;
  if (isClosingFinalPossible(quote, { invoiceType })) return true;
  // Beside an active final invoice only an interim invoice is possible, for
  // the quantity of a line credited in full (QA 2026-11-01, R3 BUG-2).
  if (quote.active_invoice_types?.includes("final")) {
    return invoiceType === "interim"
      && quote.line_items.some(
        (line) =>
          !isQuoteLineCancelled(line) &&
          !line.interim_blocked &&
          !line.terms_outdated &&
          Number(line.remaining_quantity ?? 0) > 0,
      );
  }
  // Beside issued prepayment advances a raised prepayment is billed as the
  // difference (money QA 2026-11-15, S2-2).
  if (invoiceType === "advance" && quote.active_invoice_types?.includes("advance")) {
    return supplementaryAdvancePossible(quote);
  }
  return quote.line_items.some((line) => invoiceLineQuantityAvailable(line, "final") > 0)
    // An interim bills the order basket's delivered services also once every
    // estimate line is billed or waits in a draft (owner 2026-12-03).
    || (invoiceType === "interim" && Boolean(quote.delivered_services_outside_quote?.length))
    // A final invoice bills what was delivered, also beyond the estimate.
    || (invoiceType === "final" && (
      quote.line_items.some((line) => !isQuoteLineCancelled(line) && Number(line.final_quantity ?? 0) > 0)
      || Boolean(quote.delivered_services_outside_quote?.length)
    ));
}

/**
 * Net, VAT and gross of one quote line billed with `quantity` on a new
 * invoice: the server's per-line rounding (half away from zero), the part
 * completing the line bills its exact rest (QA 2026-11-15, A-1). `null` when
 * nothing can be billed.
 */
export function invoiceSelectionLineAmounts(line: InvoiceLineItem, quantity: number) {
  const unitPrice = Number(line.unit_price ?? 0);
  const vatRate = Number(line.vat_rate ?? 0);
  if (
    !Number.isFinite(quantity) ||
    !Number.isFinite(unitPrice) ||
    !Number.isFinite(vatRate) ||
    quantity <= 0 ||
    unitPrice < 0 ||
    vatRate < 0
  ) {
    return null;
  }
  const billedKnown = line.invoiced_net !== undefined && line.invoiced_gross !== undefined;
  return moneyLinePartAmounts({
    quantity,
    unitPriceNet: unitPrice,
    vatRatePercent: vatRate,
    discountPercent: Number(line.discount_percent ?? 0),
    lineQuantity: Number(line.quantity),
    billedQuantity: Number(line.invoiced_quantity ?? 0),
    lineNet: billedKnown ? Number(line.line_net) : Number.NaN,
    lineGross: billedKnown ? Number(line.line_gross) : Number.NaN,
    billedNet: Number(line.invoiced_net ?? 0),
    billedGross: Number(line.invoiced_gross ?? 0),
  });
}

export function calculateInvoiceSelectionTotals(
  lines: InvoiceLineItem[],
  selectedLineIndexes: number[],
  lineQuantities: Record<string, string>,
) {
  const selected = new Set(selectedLineIndexes);
  return lines.reduce(
    (totals, line, lineIndex) => {
      if (!selected.has(lineIndex)) return totals;
      const amounts = invoiceSelectionLineAmounts(line, Number(lineQuantities[String(lineIndex)] ?? 0));
      if (!amounts) return totals;
      return {
        net: roundCents(totals.net + amounts.net),
        vat: roundCents(totals.vat + amounts.vat),
        gross: roundCents(totals.gross + amounts.gross),
        lineGrossByIndex: {
          ...totals.lineGrossByIndex,
          [lineIndex]: amounts.gross,
        },
      };
    },
    {
      net: 0,
      vat: 0,
      gross: 0,
      lineGrossByIndex: {} as Record<number, number>,
    },
  );
}

/**
 * The prepayment an advance invoice still has to bill: the order's required
 * prepayment less what its advances already bill (money QA 2026-11-15,
 * S1-1/S2-2), if anything is left.
 */
export function quoteRequiredPrepayment(quote: QuoteOption | null | undefined): number | null {
  const amount = Number(quote?.order_prepayment_amount ?? "");
  if (!Number.isFinite(amount) || amount <= 0) return null;
  const billed = Number(quote?.order_advances_billed ?? 0);
  const open = roundCents(amount - (Number.isFinite(billed) ? Math.max(0, billed) : 0));
  return open > 0 ? open : null;
}

/** A further prepayment advance beside the issued ones on this quote. */
export function supplementaryAdvancePossible(quote: QuoteOption | null | undefined) {
  return Boolean(quote) && quote?.supplementary_advance_blocked === false
    && quoteRequiredPrepayment(quote) != null;
}

/**
 * What the advance invoice bills: the required prepayment when the order has
 * one (and the form did not switch to positions), otherwise the positions.
 * Beside an issued advance only the prepayment difference.
 */
export function effectiveAdvanceBasis(
  form: Pick<CreateForm, "invoiceType" | "advanceBasis">,
  quote: QuoteOption | null | undefined,
): AdvanceBasis | null {
  if (form.invoiceType !== "advance") return null;
  if (quote?.active_invoice_types?.includes("advance")) return "prepayment";
  return form.advanceBasis === "prepayment" && quoteRequiredPrepayment(quote) != null
    && !prepaymentExceedsUnbilledQuote(quote)
    ? "prepayment"
    : "positions";
}

/**
 * The due date an advance for the required prepayment starts from: the
 * deadline the order already names, so one payment does not carry two dates
 * (QA 2026-11-01, W1 B2: due 15.11. beside a deadline of 20.11.). A deadline
 * that has passed cannot be released, the billing term applies then.
 */
export function advancePrepaymentDueDate(
  form: Pick<CreateForm, "invoiceType" | "advanceBasis">,
  quote: QuoteOption | null | undefined,
  prepaymentDueAt: string | null | undefined,
  today: string,
) {
  if (effectiveAdvanceBasis(form, quote) !== "prepayment") return "";
  const due = appDateKeyOf(prepaymentDueAt);
  return due && due >= today ? due : "";
}

/**
 * A required prepayment above what the quote has left to bill cannot succeed:
 * the dialog starts from the open positions instead (QA 2026-11-01, Z1 N5).
 */
export function prepaymentExceedsUnbilledQuote(quote: QuoteOption | null | undefined) {
  const required = quoteRequiredPrepayment(quote);
  return required != null && prepaymentAdvanceSplit(quote?.line_items ?? [], required).exceedsQuote;
}

/**
 * What an interim invoice may bill beside unpaid advances: they consume no
 * quantity, so the quote has to keep what they ask for (QA 2026-11-01, Z1 N1).
 * Null when nothing limits the selection.
 */
export function interimLimitBesideOpenAdvance(
  quote: Pick<QuoteOption, "open_advance_rest"> | null | undefined,
  lines: InvoiceLineItem[],
  form: Pick<CreateForm, "invoiceType">,
) {
  const openAdvance = Number(quote?.open_advance_rest ?? 0);
  if (form.invoiceType !== "interim" || !Number.isFinite(openAdvance) || openAdvance <= 0) return null;
  const unbilled = roundCents(lines.reduce((sum, line) => {
    if (isQuoteLineCancelled(line)) return sum;
    const quoted = Number(line.quantity ?? 0);
    const billed = Number(line.invoiced_quantity ?? 0);
    const share = billed > 0 && quoted > 0 ? Math.max(0, quoted - billed) / quoted : 1;
    return sum + roundCents(Number(line.line_gross ?? 0) * share);
  }, 0));
  return { openAdvance, maxGross: Math.max(0, roundCents(unbilled - openAdvance)) };
}

/** Net (in cents) of a single-unit line whose gross is `gross`; mirrors the server. */
export function netForGross(gross: number, vatRate: number): number {
  const target = toCents(gross);
  const estimate = toCents(gross / (1 + vatRate / 100));
  for (const offset of [0, -1, 1, -2, 2]) {
    const net = (estimate + offset) / 100;
    if (toCents(moneyLineAmounts(1, net, vatRate).gross) === target) return net;
  }
  return estimate / 100;
}

export type PrepaymentAdvanceLine = {
  vatRate: number;
  isCostPassthrough: boolean;
  net: number;
  vat: number;
  gross: number;
};

/**
 * The "Anzahlung" lines of a prepayment advance invoice, like the server
 * builds them: the amount is split over the quote's VAT groups in proportion
 * to their gross (the last group takes the rounding remainder), so the
 * advance is taxed like the services it pays for. Of a part-billed line only
 * the gross no invoice bills yet counts.
 */
export function prepaymentAdvanceSplit(lines: InvoiceLineItem[], amount: number) {
  const groups = new Map<string, { vatRate: number; isCostPassthrough: boolean; gross: number }>();
  for (const line of lines) {
    if (isQuoteLineCancelled(line)) continue;
    const quoted = Number(line.quantity ?? 0);
    const billed = Number(line.invoiced_quantity ?? 0);
    const share = billed > 0 && quoted > 0 ? Math.max(0, quoted - billed) / quoted : 1;
    const gross = roundCents(Number(line.line_gross ?? 0) * share);
    if (!Number.isFinite(gross) || gross <= 0) continue;
    const isCostPassthrough = Boolean(line.is_cost_passthrough);
    const vatRate = isCostPassthrough ? 0 : roundCents(Number(line.vat_rate ?? 0));
    if (!Number.isFinite(vatRate) || vatRate < 0) continue;
    const key = `${isCostPassthrough ? 1 : 0}:${vatRate}`;
    const group = groups.get(key) ?? { vatRate, isCostPassthrough, gross: 0 };
    group.gross = roundCents(group.gross + gross);
    groups.set(key, group);
  }
  const ordered = [...groups.values()].sort((left, right) =>
    Number(left.isCostPassthrough) - Number(right.isCostPassthrough) || left.vatRate - right.vatRate,
  );
  const quoteGross = roundCents(ordered.reduce((sum, group) => sum + group.gross, 0));
  const target = roundCents(amount);
  const result: PrepaymentAdvanceLine[] = [];
  if (quoteGross <= 0 || !Number.isFinite(target) || target <= 0) {
    return { lines: result, net: 0, vat: 0, gross: 0, quoteGross, exceedsQuote: false };
  }
  let remaining = target;
  ordered.forEach((group, index) => {
    const share = index === ordered.length - 1
      ? roundCents(remaining)
      : roundCents((target * group.gross) / quoteGross);
    remaining = roundCents(remaining - share);
    if (share <= 0) return;
    // As the server's `line_amounts_for_gross`: the share is the amount asked
    // for, the VAT the rest of it (QA 2026-11-01, W1 B1).
    const net = netForGross(share, group.vatRate);
    result.push({
      vatRate: group.vatRate,
      isCostPassthrough: group.isCostPassthrough,
      net,
      vat: roundCents(share - net),
      gross: share,
    });
  });
  return {
    lines: result,
    net: roundCents(result.reduce((sum, line) => sum + line.net, 0)),
    vat: roundCents(result.reduce((sum, line) => sum + line.vat, 0)),
    gross: roundCents(result.reduce((sum, line) => sum + line.gross, 0)),
    quoteGross,
    exceedsQuote: target > quoteGross,
  };
}

export function invoiceToStatusForm(invoice: InvoiceItem): StatusForm {
  return {
    status: (invoice.status as InvoiceStatus) ?? "draft",
    dueDate: invoice.due_date ?? "",
    notes: invoice.notes ?? "",
    reason: "",
  };
}

/**
 * Whether the status form asks the server for a change. A reason alone
 * changes nothing (it explains a status change): the server answers such a
 * request with the invoice unchanged, which read as done (QA 2026-11-19, S2-2).
 */
export function statusFormChanges(form: StatusForm, invoice: InvoiceItem): boolean {
  const current = invoiceToStatusForm(invoice);
  return form.status !== current.status
    || form.dueDate !== current.dueDate
    // The printed remark is fixed with the release.
    || (!isInvoiceReleased(invoice) && form.notes.trim() !== current.notes.trim());
}

/**
 * Whether closing the status dialog loses input: a status preset by
 * «Выставить» or «Сторно» is no input, also after a refused attempt
 * (QA T4-13, T5-30).
 */
export function statusFormEdited(form: StatusForm, opened: StatusForm | null): boolean {
  if (!opened) return false;
  return form.status !== opened.status
    || form.dueDate !== opened.dueDate
    || form.notes !== opened.notes
    || form.reason !== opened.reason;
}

export function invoiceToVisibilityForm(invoice: InvoiceItem): VisibilityForm {
  return {
    portalVisible: invoice.portal_visible ?? true,
    hideAmountsFromPatient: invoice.hide_amounts_from_patient ?? false,
    lineItemsVisibleToPatient: invoice.line_items_visible_to_patient ?? true,
    pdfVisibleToPatient: invoice.pdf_visible_to_patient ?? true,
    visibilityNote: invoice.visibility_note ?? "",
  };
}

/** The payer roles the server knows, in the order the dialog offers them. */
export const PAYER_ROLES: readonly PayerRole[] = [
  "contracting_party",
  "cost_bearer",
  "invoice_address",
];

/** A stored payer role as the dialog's value; an unknown one reads as unset. */
export function knownPayerRole(value?: string | null): PayerRole | "" {
  return PAYER_ROLES.find((role) => role === value) ?? "";
}

/** Label of a payer role; `unset` when there is none (or an unknown one). */
export function payerRoleLabel(
  value: string | null | undefined,
  labels: Record<PayerRole, string>,
  unset: string,
) {
  const role = knownPayerRole(value);
  return role ? labels[role] : unset;
}

/**
 * The name of who pays by the order when this invoice's recipient is someone
 * else, null otherwise: a parent who only receives the invoice read
 * «Получатель счёта — сторона договора», «— плательщик» while the other parent
 * pays and contracts (QA 2026-11-01, V3).
 */
export function invoicePaidByOtherThanRecipient(payer: InvoiceItem["payer"]): string | null {
  const paying = payer?.order_contact_name?.trim();
  const recipient = (payer?.contact_name ?? payer?.patient_name ?? payer?.relation_patient_name)?.trim();
  if (!paying || !recipient) return null;
  return paying.toLocaleLowerCase() === recipient.toLocaleLowerCase() ? null : paying;
}

/** The German labels the lead's payer stores as the relationship (`relationship_label`, lead_payer.rs). */
const STORED_PAYER_RELATIONSHIPS: Readonly<Record<string, PayerRelationshipKind>> = {
  "Ehepartner/in": "spouse",
  Elternteil: "parent",
  Kind: "child",
  "Bruder/Schwester": "sibling",
  "Großmutter/Großvater": "grandparent",
  "Verwandte/r": "relative",
  Arbeitgeber: "employer",
  "Freund/in": "friend",
  "Geschäftspartner/in": "business_partner",
};

/** Relation types a contact relationship may also hold ("father"), labelled like the relation editor. */
const STORED_RELATION_TYPES: ReadonlySet<string> = new Set(["parent", "mother", "father", "relative", "sibling", "spouse", "wife", "husband"]);

/**
 * `contact_relationship` is free text: a German label of the lead's payer, a
 * relation type or what staff typed. Everything went through the enum label,
 * which read «Неизвестное значение» for "Ehepartner/in" (QA 2026-11-01, U-4).
 */
export function invoicePayerRelationshipLabel(
  contactRelationship: string | null | undefined,
  relationType: string | null | undefined,
  relationTypeLabel: (value?: string | null) => string,
  lang: "de" | "ru",
): string {
  const stored = contactRelationship?.trim();
  if (!stored) return relationType ? relationTypeLabel(relationType) : "";
  const kind = STORED_PAYER_RELATIONSHIPS[stored];
  if (kind) return payerRelationshipKindLabel(kind, (ru, de) => (lang === "de" ? de : ru));
  return STORED_RELATION_TYPES.has(stored) ? relationTypeLabel(stored) : stored;
}

export function invoiceToPayerForm(invoice: InvoiceItem): PayerForm {
  const contactName = invoice.payer?.contact_name ?? "";
  return {
    payerPatientRelationId: invoice.payer?.patient_relation_id ?? "",
    payerPatientPid: invoice.payer?.patient_pid ?? "",
    recipientProviderId: invoice.payer?.provider_id ?? invoice.recipient_provider_id ?? "",
    recipientProviderDoctorId:
      invoice.payer?.provider_doctor_id ?? invoice.recipient_provider_doctor_id ?? "",
    recipientEntityType:
      invoice.payer?.entity_type ?? invoice.recipient_entity_type ?? "",
    recipientEntityId:
      invoice.payer?.entity_id ?? invoice.recipient_entity_id ?? "",
    payerRole: knownPayerRole(invoice.payer?.role),
    contactName,
    isOrganisation: Boolean(contactName.trim()) && invoice.payer?.contact_is_organisation === true,
    // A saved contact keeps its answer; an empty one follows the name staff type.
    organisationTouched: Boolean(contactName.trim()),
    contactEmail: invoice.payer?.contact_email ?? "",
    contactPhone: invoice.payer?.contact_phone ?? "",
    contactRelationship: invoice.payer?.contact_relationship ?? "",
    addressSupplement: invoice.payer?.address_supplement ?? "",
    addressStreet: invoice.payer?.address_street ?? "",
    addressZip: invoice.payer?.address_zip ?? "",
    addressCity: invoice.payer?.address_city ?? "",
    addressCountry: invoice.payer?.address_country ?? "",
    vatId: invoice.payer?.vat_id ?? invoice.payer_vat_id ?? invoice.recipient?.vat_id ?? "",
    taxNumber:
      invoice.payer?.tax_number ?? invoice.payer_tax_number ?? invoice.recipient?.tax_number ?? "",
    buyerReference:
      invoice.payer?.buyer_reference ??
      invoice.payer_buyer_reference ??
      invoice.recipient?.buyer_reference ??
      "",
    notes: invoice.payer?.notes ?? "",
  };
}

/**
 * Body of POST /invoices/{id}/payer (and /orders/{id}/payer); blank fields
 * clear the stored value. A payer is a relative or another patient record
 * (by patient number), never both: the relative wins when both are filled.
 */
export function payerFormToPayload(
  form: PayerForm,
  options: { includeCounterpartyFields?: boolean } = {},
) {
  const text = (value: string | undefined) => value?.trim() || null;
  const relationId = form.payerPatientRelationId || null;
  const providerDoctorId = form.recipientProviderDoctorId?.trim() || null;
  const providerId = providerDoctorId ? null : form.recipientProviderId?.trim() || null;
  const payerPid = relationId || providerId || providerDoctorId ? null : text(form.payerPatientPid);
  const hasPayer = Boolean(
    relationId || providerId || providerDoctorId || payerPid || text(form.contactName),
  );
  const payload: Record<string, unknown> = {
    payer_patient_relation_id: relationId,
    payer_patient_pid: payerPid,
    payer_role: hasPayer ? form.payerRole || null : null,
    payer_contact_name: text(form.contactName),
    payer_contact_email: text(form.contactEmail),
    payer_contact_phone: text(form.contactPhone),
    payer_contact_relationship: text(form.contactRelationship),
    payer_address_supplement: text(form.addressSupplement),
    payer_address_street: text(form.addressStreet),
    payer_address_zip: text(form.addressZip),
    payer_address_city: text(form.addressCity),
    payer_address_country: text(form.addressCountry),
    payer_notes: text(form.notes),
    // Only a contact name carries the answer; the server stores none without one.
    payer_contact_is_organisation: text(form.contactName) ? form.isOrganisation : null,
  };
  if (
    options.includeCounterpartyFields ||
    providerId ||
    providerDoctorId ||
    text(form.recipientEntityType) ||
    text(form.recipientEntityId) ||
    text(form.vatId) ||
    text(form.taxNumber) ||
    text(form.buyerReference)
  ) {
    payload.recipient_provider_id = providerId;
    payload.recipient_provider_doctor_id = providerDoctorId;
    payload.recipient_entity_type = text(form.recipientEntityType);
    payload.recipient_entity_id = text(form.recipientEntityId);
    payload.payer_vat_id = text(form.vatId);
    payload.payer_tax_number = text(form.taxNumber);
    payload.payer_buyer_reference = text(form.buyerReference);
  }
  return payload;
}

/** Label of a relative offered as payer: name, relation and patient number. */
export function payerRelationOptionLabel(
  option: PayerRelationOption,
  relationTypeLabel: (value: string) => string,
) {
  const name = option.related_patient_name?.trim() || option.related_name;
  const details = [relationTypeLabel(option.relation_type), option.related_patient_pid]
    .filter(Boolean)
    .join(", ");
  return details ? `${name} (${details})` : name;
}

/** Address lines of the invoice recipient as printed under the name. */
export function invoiceRecipientAddressLines(recipient: InvoiceRecipient) {
  const locality = [recipient.zip, recipient.city]
    .map((value) => value?.trim())
    .filter(Boolean)
    .join(" ");
  return [recipient.address_supplement?.trim(), recipient.street?.trim(), locality, recipient.country?.trim()].filter(
    (value): value is string => Boolean(value),
  );
}

/**
 * "DD.MM.YYYY" in every language. Date-only values are calendar days;
 * timestamps such as paid_at are instants shown on their Berlin date.
 */
export function formatDate(
  value?: string | null,
  _locale = "de-DE",
  emptyLabel = "-",
) {
  void _locale;
  if (!value) return emptyLabel;
  return formatAppDate(value) || value;
}

/** "DD.MM.YYYY HH:mm" Berlin time in every language. */
export function formatDateTime(
  value?: string | null,
  _locale = "de-DE",
  emptyLabel = "-",
) {
  void _locale;
  if (!value) return emptyLabel;
  return formatAppDateTime(value) || value;
}

export function formatCurrency(value: unknown, _locale = "de-DE", currency = "EUR") {
  void _locale;
  return formatMoneyAmount(value, currency);
}

/**
 * Whether credited advances alone settled the invoice: no cash on the invoice
 * itself and nothing left to pay. A partly credited invoice is not "covered".
 */
/**
 * An advance deducted on an issued final invoice is part of that document:
 * only the Storno of the final releases it (money QA 2026-11-15, S1-2).
 */
export function prepaymentLockedByFinal(
  invoice: Pick<InvoiceItem, "invoice_type" | "status" | "released_at">,
) {
  return invoice.invoice_type === "final"
    && invoice.status !== "cancelled"
    && isInvoiceReleased(invoice);
}

export function isCoveredByPrepaymentOnly(
  invoice: Pick<InvoiceItem, "paid_amount" | "prepayment_applied_amount" | "balance_due">,
) {
  return (
    toCents(Number(invoice.paid_amount ?? 0)) === 0 &&
    toCents(Number(invoice.prepayment_applied_amount ?? 0)) > 0 &&
    toCents(Number(invoice.balance_due ?? 0)) <= 0
  );
}

/**
 * File name of a dunning letter: the stored one, else the name the server
 * gives it (Zahlungserinnerung, 1. Mahnung, 2. Mahnung).
 */
export function dunningLetterFileName(
  event: Pick<DunningEvent, "level" | "letter">,
  invoiceNumber: string | null | undefined,
) {
  if (event.letter?.file_name) return event.letter.file_name;
  const prefix =
    event.level === "first" ? "ZAHLUNGSERINNERUNG" : event.level === "second" ? "1-MAHNUNG" : "2-MAHNUNG";
  const number = (invoiceNumber ?? "").replace(/[/\\:*?"<>|]/g, "-").trim();
  return `${prefix}-${number || "RECHNUNG"}.pdf`;
}

export function nextDunningLevel(events: DunningEvent[]) {
  const levels = new Set(events.map((event) => event.level));
  if (!levels.has("first")) return "first";
  if (!levels.has("second")) return "second";
  if (!levels.has("collections")) return "collections";
  return null;
}

/**
 * Whether «По смете …» fits an invoice linked to an estimate: it does, except
 * when every line bills something outside the estimate (it names its own
 * source and no estimate line), like an interim of basket items (QA
 * 2026-12-08 T3-18). Same rule as the server's printed «Angebot».
 */
export function invoiceBillsEstimate(invoice: Pick<InvoiceItem, "invoice_type" | "line_items">): boolean {
  if (invoice.invoice_type === "advance") return true;
  const lines = invoice.line_items ?? [];
  if (lines.length === 0) return true;
  return !lines.every((line) => {
    const raw = line as unknown as Record<string, unknown>;
    const source = typeof raw.source === "string" ? raw.source.trim() : "";
    const billsEstimate =
      raw.quote_line_index != null ||
      raw.credited_quote_line_index != null ||
      raw.quote_id != null ||
      source === "final_closing" ||
      source.startsWith("advance");
    return !billsEstimate && source !== "";
  });
}

/**
 * The estimate number to display for an invoice, or `null` when it has none or
 * only bills lines outside the estimate (QA 2026-12-08 T3-18).
 */
export function invoiceDisplayQuoteNumber(
  invoice: Pick<InvoiceItem, "invoice_type" | "line_items" | "quote_number">,
): string | null {
  return invoice.quote_number && invoiceBillsEstimate(invoice) ? invoice.quote_number : null;
}
