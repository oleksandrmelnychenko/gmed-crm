import { STATUS_TONE } from "@/components/record-workspace/primitives/status-tones";
import { apiFetchFile } from "@/lib/api";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { formatMoneyAmount } from "@/lib/money";
import {
  formatEnumLabelFromKeys,
  getLang,
  t as translateCatalog,
  type TranslationKey,
  uiText,
  useLanguageBound,
} from "@/lib/i18n";
import { knownDocumentCodeLabel } from "@/lib/required-document-labels";
import {
  createPreviewObjectUrlFromFile,
  type DocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";

export type PortalDocumentItem = {
  id: string;
  patient_id: string | null;
  order_id: string | null;
  appointment_id: string | null;
  auto_name: string;
  original_filename: string | null;
  art: string;
  category: string | null;
  status: string;
  visibility: string;
  is_medical: boolean;
  mime_type: string | null;
  file_size: number | null;
  klinik: string | null;
  ursprung: string | null;
  // No processing notes and no staff name: the portal receives only what was
  // released to the patient.
  share_id: string;
  channel: string | null;
  requires_confirmation: boolean;
  confirmed: boolean;
  confirmed_at: string | null;
  shared_at: string;
  created_at: string;
  updated_at: string;
  /**
   * An estimate the order no longer matches (its quote was replaced, or the
   * order's terms changed since): shown as no longer current, not as active.
   */
  outdated?: boolean;
};

export type PortalUploadedDocumentItem = {
  id: string;
  patient_id: string | null;
  order_id: string | null;
  appointment_id: string | null;
  order_number?: string | null;
  appointment_title?: string | null;
  auto_name: string;
  original_filename: string | null;
  art: string;
  category: string | null;
  status: string;
  visibility: string;
  is_medical: boolean;
  mime_type: string | null;
  file_size: number | null;
  klinik: string | null;
  ursprung: string | null;
  created_at: string;
  updated_at: string;
};

type PortalRequiredDocumentRuleItem = {
  key: string;
  label: string;
  fulfilled: boolean;
  matching_documents: Array<{
    id: string;
    filename: string;
    art: string;
    category: string | null;
    status: string;
  }>;
};

type PortalMissingRequiredDocumentItem = {
  key: string;
  label: string;
};

export type PortalDocumentAlertsSummary = {
  configured_rule_count: number;
  document_pack_complete: boolean;
  stored_document_pack_complete: boolean;
  out_of_sync: boolean;
  required_documents: PortalRequiredDocumentRuleItem[];
  missing_documents: PortalMissingRequiredDocumentItem[];
  missing_count: number;
};

export type PortalInvoiceLineItem = {
  description: string;
  quantity: string;
  unit_price: string;
  vat_rate: string;
  is_cost_passthrough: boolean;
  line_net: string;
  line_vat: string;
  line_gross: string;
  /** Line discount in percent; the unit price above is the list price. */
  discount_percent?: string | number | null;
  /** Net amount of that discount, as printed «Rabatt 10 %: −48,00 € netto». */
  discount_amount?: string | number | null;
  notes?: string | null;
  /** Remark printed under the position on the invoice. */
  comment?: string | null;
};

/**
 * The figures under a portal invoice line: quantity, list unit price, the
 * discount (as on the PDF, QA E-2 2026-11-30) and the VAT rate, so
 * quantity × price − discount + VAT gives the line total shown. Only the
 * figures the line has: an older line may carry just its total (QA D-51).
 */
export function portalInvoiceLineFigures(
  line: Pick<PortalInvoiceLineItem, "quantity" | "unit_price" | "vat_rate" | "discount_percent" | "discount_amount">,
  labels: { quantity: string; unitPrice: string; discount: string; net: string; vat: string },
  formatCurrency: (value: string) => string,
): string[] {
  const present = (value: unknown) => value !== null && value !== undefined && String(value).trim() !== "";
  const numeric = (value: unknown) => Number(String(value).trim());
  const decimal = (value: unknown) => {
    const parsed = numeric(value);
    return Number.isFinite(parsed) ? String(parsed).replace(".", ",") : String(value).trim();
  };
  const discountPercent = present(line.discount_percent) ? numeric(line.discount_percent) : 0;
  const discountAmount = present(line.discount_amount) ? numeric(line.discount_amount) : 0;
  const discount =
    Number.isFinite(discountPercent) && discountPercent > 0
      ? Number.isFinite(discountAmount) && discountAmount > 0
        ? `${labels.discount} ${decimal(discountPercent)} %: −${formatCurrency(String(line.discount_amount).trim())} ${labels.net}`
        : `${labels.discount} ${decimal(discountPercent)} %`
      : null;
  return [
    present(line.quantity) ? `${labels.quantity} ${decimal(line.quantity)}` : null,
    present(line.unit_price) ? `${labels.unitPrice} ${formatCurrency(String(line.unit_price))}` : null,
    discount,
    present(line.vat_rate) ? `${labels.vat} ${decimal(line.vat_rate)} %` : null,
  ].filter((figure): figure is string => figure !== null);
}

type InvoicePortalVisibility = {
  visible_to_patient: boolean;
  amounts_visible_to_patient: boolean;
  line_items_visible_to_patient: boolean;
  pdf_visible_to_patient: boolean;
  redaction_reason: string | null;
};

export type PortalInvoiceItem = {
  currency?: string;
  id: string;
  quote_id: string | null;
  quote_number: string | null;
  order_id: string | null;
  order_number: string;
  patient_id: string;
  invoice_number: string;
  invoice_type: string;
  status: string;
  /** `credited` for an invoice fully covered by credit notes. */
  display_status?: string;
  /** A released invoice cancelled later has its cancellation document. */
  has_storno_document?: boolean;
  /** Detail payload: cancellation document object, or `null` when none exists. */
  storno_document?: Record<string, unknown> | null;
  issued_at: string;
  due_date: string | null;
  total_net: unknown;
  total_vat: unknown;
  total_gross: unknown;
  credited_amount?: unknown;
  adjusted_total_gross?: unknown;
  paid_amount: unknown;
  prepayment_applied_amount?: unknown;
  balance_due: unknown;
  /** Paid advance of the order not applied yet that covers this invoice. */
  advance_credit_available?: unknown;
  /** Balance due net of the covering advance: what is still to transfer. */
  amount_to_pay?: unknown;
  credit_balance?: unknown;
  refundable_cash_amount?: unknown;
  paid_at: string | null;
  notes: string | null;
  created_at: string;
  updated_at: string;
  payment_proof_count?: number;
  last_payment_proof_at?: string | null;
  /** Mollie is connected, the invoice is the viewer's own debt and money is
   *  left to pay: the «pay online» button shows (owner 2026-11-28). */
  online_payment_available?: boolean;
  line_items?: PortalInvoiceLineItem[];
  portal_visibility?: InvoicePortalVisibility;
  /** A third party (Kostenübernehmer) receives and pays the invoice: not the patient's own debt. */
  third_party_payer?: boolean;
  /** Name of that third party, as on the invoice. */
  third_party_payer_name?: string | null;
  /**
   * A minor's invoice to the other legal representative (the contracting
   * parent), seen by a parent who does not pay it (owner decision
   * 2026-11-13): also `third_party_payer`, shown without an amount due.
   */
  payer_is_representative?: boolean;
};

export type PortalInvoicePaymentTransaction = {
  id: string;
  invoice_id: string;
  transaction_type: "payment" | "reversal";
  reverses_transaction_id: string | null;
  reversed_by_transaction_id: string | null;
  is_reversed: boolean;
  amount_gross: unknown;
  effective_amount_gross: unknown;
  payment_method: string;
  payment_reference: string | null;
  received_on: string;
  created_at: string;
};

export type PortalInvoicePaymentHistoryResponse = {
  items: PortalInvoicePaymentTransaction[];
};

export type PortalInvoiceCreditNoteTransaction = {
  id: string;
  transaction_type: "credit_note" | "reversal";
  document_number: string;
  reason: string;
  is_reversed: boolean;
  amounts_visible: boolean;
  amount_gross: unknown;
  amount_vat?: unknown;
  issued_on: string;
  created_at: string;
  line_items?: { description: string; vat_rate: string; line_gross: string }[] | null;
  /** The correction document can be downloaded. */
  pdf_available?: boolean;
};

export type PortalInvoiceCreditNoteHistoryResponse = {
  items: PortalInvoiceCreditNoteTransaction[];
};

export type PortalInvoiceRefundTransaction = {
  id: string;
  transaction_type: "refund" | "reversal";
  is_reversed: boolean;
  amount_gross: unknown;
  effective_amount_gross: unknown;
  payment_method: string;
  payment_reference: string | null;
  refunded_on: string;
  reason: string;
  created_at: string;
};

export type PortalInvoiceRefundHistoryResponse = {
  items: PortalInvoiceRefundTransaction[];
};

/** A payment reminder or dunning notice sent for an invoice, with its letter. */
export type PortalDunningLetter = {
  id: string;
  level: "first" | "second" | "collections" | string;
  sent_at: string;
  payment_due_date: string | null;
  balance_due: unknown;
  title: string;
  file_name: string;
};

export type PortalDunningLetterResponse = {
  items: PortalDunningLetter[];
};

export type PortalAccountStatementItem = {
  id: string;
  kind: "invoice" | "prepayment" | "credit_note" | "credit_note_reversal";
  /** Who pays the invoice: `third_party` for a Kostenübernehmer (kept out of the patient's totals). */
  paid_by?: "patient" | "third_party";
  /** With `third_party`: the other legal representative pays it (owner decision 2026-11-13). */
  paid_by_representative?: boolean;
  /** Recipient of the invoice as printed. */
  recipient_name?: string | null;
  /** For a credit note row: the invoice it corrects. */
  invoice_id?: string | null;
  entry_date: string;
  order_number?: string | null;
  document_number?: string | null;
  description: string;
  status: string;
  payment_state:
    | "paid"
    | "partially_paid"
    | "unpaid"
    | "amount_hidden"
    | "invoice_adjustment"
    | "credited";
  amounts_visible: boolean;
  amount_gross?: string | null;
  /** Credit notes on this invoice. */
  credited_amount?: string | null;
  /** The invoice total after its credit notes: what the invoice asks for at most. */
  adjusted_amount_gross?: string | null;
  cash_paid?: string | null;
  prepayment_applied?: string | null;
  prepayment_allocated?: string | null;
  prepayment_available?: string | null;
  /**
   * Open amount net of credit Billing has not applied yet (server netting).
   * Not shown in the portal: there the invoice's own open amount counts.
   */
  amount_due?: string | null;
  /** What the document itself still asks for — the open amount Billing and the invoice list show. */
  invoice_balance_due?: string | null;
  /** Paid advance not applied yet that is set against this row. */
  advance_credit?: string | null;
  /** No longer sent: credit on other invoices is never netted (owner decision 2026-11-12). */
  credit_applied?: string | null;
  due_date?: string | null;
};

/**
 * The "open / available" figure of a statement row: what the document still
 * asks for, or for a paid advance its money not used yet. An unpaid advance
 * invoice asks for its amount (QA D-50: it showed 0,00 while the summary
 * asked for 1.000,00).
 *
 * One invoice has one open amount (QA 2026-11-10, D-03): the row shows the
 * document's own open amount, the same figure as the invoice list, the
 * invoice sheet and Billing.
 *
 * Credit that Billing has not applied yet — a paid advance, an overpayment on
 * another invoice — is never shown as already taken off an invoice (QA
 * 2026-11-11 L4: «nach Abzug von Guthaben 30,00 €: 270,00 € zu zahlen» before
 * Billing moved the credit; paying 270 € would have left the invoice short).
 * The statement shows such credit once, as available credit.
 */
export function portalStatementOpenAmount(item: PortalAccountStatementItem): {
  kind: "due" | "available";
  amount: string;
} {
  const open = item.invoice_balance_due ?? item.amount_due ?? "0";
  if (item.kind === "prepayment" && !(Number(open) > 0)) {
    return { kind: "available", amount: item.prepayment_available ?? "0" };
  }
  return { kind: "due", amount: open };
}

const CENT = 0.004;

function roundedAmount(value: number) {
  return Math.round(value * 100) / 100;
}

/**
 * What was booked to an invoice ("Bezahlt / verrechnet": cash plus applied
 * advance) never exceeds what the invoice asks for; the part above it is an
 * overpayment, shown as credit (QA 2026-11-11 L4: 1.491,70 € "paid" on a
 * 1.461,70 € invoice).
 */
export function portalStatementSettled(item: PortalAccountStatementItem): {
  settled: number;
  overpayment: number;
} {
  const booked = Number(item.cash_paid ?? 0) + Number(item.prepayment_applied ?? 0);
  const payable = item.adjusted_amount_gross != null
    ? Number(item.adjusted_amount_gross)
    : Number(item.amount_gross ?? 0) - Number(item.credited_amount ?? 0);
  if (!(payable >= 0) || !Number.isFinite(booked)) {
    return { settled: roundedAmount(booked || 0), overpayment: 0 };
  }
  const overpayment = booked - payable > CENT ? booked - payable : 0;
  return { settled: roundedAmount(booked - overpayment), overpayment: roundedAmount(overpayment) };
}

/**
 * The money GMED holds for the patient and has not applied yet: unused paid
 * advances and overpayments. One figure, named as available, never netted
 * into the open total (QA 2026-11-11 L4: three different open totals).
 */
/**
 * Owner decision 2026-11-12: an invoice a third party (Kostenübernehmer) pays
 * is not the patient's own debt. The portal lists it on its own, «bezahlt von
 * …», and leaves it out of the patient's open total; staff totals keep it.
 */
export function portalInvoiceIsThirdParty(invoice: Pick<PortalInvoiceItem, "third_party_payer">): boolean {
  return invoice.third_party_payer === true;
}

/**
 * Owner decision 2026-11-13: a parent who does not pay sees the contracting
 * parent's invoice as «оплачивает <имя>» / «zahlt <Name>», with no amount due
 * and no payment proof; only the paying parent sees the open amount.
 */
export function portalInvoicePaidByRepresentative(
  invoice: Pick<PortalInvoiceItem, "third_party_payer" | "payer_is_representative">,
): boolean {
  return portalInvoiceIsThirdParty(invoice) && invoice.payer_is_representative === true;
}

/**
 * Whether the portal asks the patient for a payment proof of this invoice:
 * open, without a proof yet, and the patient's own invoice. A third party's
 * invoice is never the patient's to prove (owner 2026-11-12 #7, QA F-x6).
 */
export function portalInvoiceNeedsPaymentProof(
  invoice: Pick<PortalInvoiceItem, "status" | "last_payment_proof_at" | "third_party_payer">
    & Partial<Pick<PortalInvoiceItem, "amount_to_pay" | "balance_due">>,
): boolean {
  return (
    !["paid", "cancelled"].includes(invoice.status) &&
    !invoice.last_payment_proof_at &&
    !portalInvoiceIsThirdParty(invoice) &&
    !portalInvoiceNothingToPay(invoice)
  );
}

/**
 * A cancelled invoice only has a downloadable Storno PDF when the detail payload
 * carries a non-null `storno_document` (or the list payload sets `has_storno_document: true`).
 */
export function portalInvoiceHasStornoDocument(
  invoice: Pick<PortalInvoiceItem, "status" | "storno_document" | "has_storno_document">,
): boolean {
  if (invoice.status !== "cancelled") return false;
  if (invoice.storno_document !== undefined) return Boolean(invoice.storno_document);
  return invoice.has_storno_document === true;
}

/**
 * A paid, cancelled, fully credited, third-party, or zero-due / advance-covered
 * invoice asks for no payment proof: the portal shows none instead of «Не загружено»
 * (QA 2026-11-15, A-7).
 */
export function portalInvoiceNeedsNoPaymentProof(
  invoice: Pick<PortalInvoiceItem, "status" | "display_status">
    & Partial<Pick<PortalInvoiceItem, "amount_to_pay" | "balance_due" | "third_party_payer">>,
): boolean {
  return ["paid", "cancelled", "credited"].includes(invoice.display_status ?? invoice.status)
    || ["paid", "cancelled"].includes(invoice.status)
    || portalInvoiceIsThirdParty(invoice)
    || portalInvoiceNothingToPay(invoice);
}

/**
 * The status shown: a settlement invoice the advances cover in full reads
 * paid, not part paid (money QA 2026-11-15, D-03).
 */
export function portalInvoiceShownStatus(
  invoice: { status: string; display_status?: string; amount_to_pay?: unknown; balance_due?: unknown },
): string {
  const status = invoice.display_status ?? invoice.status;
  return ["partially_paid", "sent", "overdue"].includes(status) && portalInvoiceNothingToPay(invoice)
    ? "paid"
    : status;
}

/**
 * Nothing left to pay (settled by advances or credit): no payment receipt is
 * asked for (money QA 2026-11-15). Unknown amounts count as open.
 */
export function portalInvoiceNothingToPay(
  invoice: { status: string; amount_to_pay?: unknown; balance_due?: unknown },
): boolean {
  if (invoice.status === "draft") return false;
  const raw = invoice.amount_to_pay ?? invoice.balance_due;
  if (raw === undefined || raw === null || raw === "") return false;
  const due = Number(raw);
  return Number.isFinite(due) && Math.round(due * 100) <= 0;
}

/**
 * Who pays a third party's invoice: «zahlt <Zahler>» while it is open,
 * «bezahlt von <Zahler>» only once it is settled (QA F-x6).
 */
export function portalThirdPartyPayerLabel(
  payer: string | null | undefined,
  settled: boolean,
  lang: string,
): string {
  const name = payer?.trim();
  if (lang === "de") {
    if (settled) return `Bezahlt von ${name || "einem Dritten"}`;
    return `Zahlt ${name || "ein Dritter"}`;
  }
  if (settled) return `Оплачено: ${name || "третье лицо"}`;
  return `Оплачивает ${name || "третье лицо"}`;
}

/** The patient's own open balance per currency: visible, not cancelled, not paid by a third party. */
export function portalOwnOpenBalances(
  invoices: readonly (Pick<PortalInvoiceItem, "currency" | "status" | "balance_due" | "third_party_payer" | "portal_visibility">
    & Partial<Pick<PortalInvoiceItem, "amount_to_pay">>)[],
): Map<string, number> {
  const totals = new Map<string, number>();
  for (const invoice of invoices) {
    if (invoice.portal_visibility?.amounts_visible_to_patient === false) continue;
    if (invoice.status === "cancelled" || portalInvoiceIsThirdParty(invoice)) continue;
    const currency = invoice.currency ?? "EUR";
    const due = Math.max(0, Number(invoice.amount_to_pay ?? invoice.balance_due ?? 0));
    totals.set(currency, roundedAmount((totals.get(currency) ?? 0) + due));
  }
  return totals;
}

/**
 * The statement rows of the patient's own invoices, and those a third party
 * pays (with their credit notes), grouped by that payer.
 */
export type PortalStatementPayerGroup = {
  payer: string;
  items: PortalAccountStatementItem[];
  due: number;
  /** The other legal representative pays these (owner decision 2026-11-13): no amount due is shown. */
  representative: boolean;
};

export function portalStatementSplit(items: readonly PortalAccountStatementItem[]): {
  own: PortalAccountStatementItem[];
  thirdParty: PortalStatementPayerGroup[];
} {
  const thirdPartyInvoices = new Map<string, string>();
  const representativeInvoices = new Set<string>();
  for (const item of items) {
    if (item.paid_by === "third_party") thirdPartyInvoices.set(item.id, item.recipient_name?.trim() ?? "");
    if (item.paid_by === "third_party" && item.paid_by_representative === true) representativeInvoices.add(item.id);
  }
  const own: PortalAccountStatementItem[] = [];
  const groups = new Map<string, PortalStatementPayerGroup>();
  for (const item of items) {
    const invoiceId = item.paid_by === "third_party" ? item.id : item.invoice_id ?? undefined;
    const payer = invoiceId ? thirdPartyInvoices.get(invoiceId) : undefined;
    if (payer === undefined || !invoiceId) {
      own.push(item);
      continue;
    }
    const representative = representativeInvoices.has(invoiceId);
    // A representative and a Kostenübernehmer of the same name stay apart.
    const key = `${representative ? "representative" : "payer"}:${payer}`;
    const group = groups.get(key) ?? { payer, items: [], due: 0, representative };
    group.items.push(item);
    if (item.paid_by === "third_party" && item.amounts_visible) {
      group.due = roundedAmount(group.due + Math.max(0, Number(portalStatementOpenAmount(item).amount) || 0));
    }
    groups.set(key, group);
  }
  return { own, thirdParty: [...groups.values()] };
}

export function portalStatementAvailableCredit(summary: Pick<PortalAccountStatement["summary"], "available_prepayment" | "credit_balance">): {
  advance: number;
  overpayment: number;
} {
  return {
    advance: roundedAmount(Math.max(0, Number(summary.available_prepayment ?? 0))),
    overpayment: roundedAmount(Math.max(0, Number(summary.credit_balance ?? 0))),
  };
}

export type PortalAccountMovement = {
  id: string;
  kind:
    | "invoice"
    | "payment"
    | "payment_reversal"
    | "refund"
    | "refund_reversal"
    | "credit_transfer_out"
    | "credit_transfer_in"
    | "credit_transfer_out_reversal"
    | "credit_transfer_in_reversal"
    | "balance_adjustment"
    | "balance_adjustment_reversal";
  direction: "debit" | "credit";
  entry_date: string;
  occurred_at: string;
  order_id?: string | null;
  order_number?: string | null;
  document_number?: string | null;
  description: string;
  debit: string;
  credit: string;
  balance_after: string;
  currency: string;
};

export type PortalAccountStatement = {
  patient_id: string;
  currency: string;
  available_currencies: string[];
  scope: "patient_portal";
  amounts_complete: boolean;
  summary: {
    invoiced_gross: string;
    cash_paid: string;
    prepayment_applied: string;
    available_prepayment: string;
    /** Cash beyond what invoices ask for (overpayments, credit notes after payment). */
    credit_balance?: string;
    invoice_due: string;
    /** Open invoices net of unapplied paid advances of their order (credit is never netted, 2026-11-12). */
    amount_to_pay?: string;
    /** Invoices a third party pays: kept out of the totals above (2026-11-12). */
    third_party_invoiced_gross?: string | null;
    third_party_due?: string | null;
    external_receivable: null;
    total_due: string | null;
    reconciliation_required: boolean;
    opening_balance: string;
    debit_total: string;
    credit_total: string;
    calculated_balance: string;
    closing_balance: string | null;
    balance_side: "debit" | "credit" | "settled" | "reconciliation_required";
    unreconciled_external_debit: string;
  };
  redaction: {
    hidden_invoice_amount_count: number;
    external_expense_count: number;
    services_hidden: true;
  };
  movements: PortalAccountMovement[];
  items: PortalAccountStatementItem[];
};

export type PortalSubscriptionService = {
  id: string;
  service_key: string | null;
  name: string;
  description: string | null;
  included_quantity: string;
  used_quantity: string;
  remaining_quantity: string;
  overage_quantity: string;
  pending_overage_quantity: string;
  declined_overage_quantity?: string;
  unit_label: string;
  requires_patient_approval: boolean;
};

export type PortalSubscriptionFinancial = {
  scope: "linked_order";
  status: "not_invoiced" | "open" | "partially_paid" | "paid" | "overdue" | "amount_hidden";
  visible_invoice_count: number;
  linked_subscription_count: number;
  amounts_visible: boolean;
  balance_disclosure: "visible" | "hidden_by_invoice" | "shared_order";
  balance_due: string | null;
};

export type PortalSubscriptionItem = {
  id: string;
  package_id: string;
  package_name: string;
  description: string | null;
  status: "active" | "paused" | "completed";
  lifecycle: "active" | "upcoming" | "completed";
  starts_on: string | null;
  ends_on: string | null;
  assigned_at: string;
  order_id: string | null;
  order_number: string | null;
  currency: string;
  portal_visible: true;
  financial: PortalSubscriptionFinancial;
  services: PortalSubscriptionService[];
};

export type PortalSubscriptionsResponse = {
  items: PortalSubscriptionItem[];
  total: number;
};

export type PortalRecommendationItem = {
  recommendation_id: string;
  id: string;
  patient_id: string;
  title: string;
  description: string | null;
  recommendation_type: string;
  source_doctor_id: string | null;
  source_doctor_name: string | null;
  source_appointment_id: string | null;
  source_appointment_title: string | null;
  source_document_id: string | null;
  source_document_name: string | null;
  source_order_id: string | null;
  source_order_number: string | null;
  due_at: string | null;
  /** The day the recommendation was given and how long it holds ("YYYY-MM-DD"). */
  recommended_on?: string | null;
  valid_from?: string | null;
  valid_to?: string | null;
  priority: string;
  status: string;
  portal_visible: boolean;
  patient_decision: string | null;
  decision_note: string | null;
  decided_at: string | null;
  appointment_request_id: string | null;
  appointment_request_status: string | null;
  created_at: string;
  updated_at: string;
};

/** A withdrawn or refused request leaves the visit open to be asked for again (QA 2026-11-01, Y3 BUG-7). */
export function appointmentRequestStands(item: Pick<PortalRecommendationItem, "appointment_request_id" | "appointment_request_status">) {
  return Boolean(item.appointment_request_id) && !["cancelled", "rejected"].includes(item.appointment_request_status ?? "");
}

export type PortalNextActionItem = {
  id: string;
  kind: string;
  entity_type: string;
  entity_id: string;
  title: string;
  description: string | null;
  status: string;
  priority: string;
  due_at: string | null;
  action_label: string;
  action_url: string;
  amount?: string | null;
  currency?: string | null;
  metadata?: Record<string, unknown>;
};

export type PortalNextActionsResponse = {
  items: PortalNextActionItem[];
  total: number;
};

export type PortalTranslationRequestItem = {
  id: string;
  document_id: string;
  patient_id: string | null;
  requested_language: string;
  status: string;
  source_language: string | null;
  request_source: string;
  requested_by: string;
  requested_by_name: string | null;
  requested_at: string;
  completed_at: string | null;
  translated_at: string | null;
  updated_at: string;
  document_name: string | null;
  original_filename: string | null;
  document_art: string | null;
  document_category: string | null;
};

export type PortalAppointmentItem = {
  id: string;
  title: string;
  date: string;
  /** The visit's last day when it ends on a later day than `date`. */
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  appointment_type: string;
  care_path_kind: string;
  status: string;
  location: string | null;
  category: string | null;
  provider_name: string | null;
  doctor_name: string | null;
  /** An interpreter was booked for the visit (the survey asks about one only then). */
  has_interpreter?: boolean;
  created_at: string;
};

export type PortalAppointmentRequestItem = {
  id: string;
  patient_id: string;
  patient_pid?: string | null;
  patient_name?: string | null;
  order_id: string | null;
  order_number?: string | null;
  appointment_type: string;
  care_path_kind: string;
  preferred_date_from: string | null;
  preferred_date_to: string | null;
  preferred_time_of_day: string | null;
  requested_provider_id: string | null;
  requested_provider_name: string | null;
  requested_doctor_id: string | null;
  requested_doctor_name: string | null;
  specialty: string | null;
  location: string | null;
  reason: string | null;
  notes: string | null;
  status: string;
  review_note: string | null;
  reviewed_at: string | null;
  requested_at: string;
  cancelled_at?: string | null;
  cancellation_reason?: string | null;
  cancelled_by_patient?: boolean;
  converted_appointment_id: string | null;
  converted_appointment_title: string | null;
  converted_appointment_date: string | null;
};

export type PortalFollowupMilestoneItem = {
  order_id: string;
  order_number: string;
  phase: string;
  status: string;
  followup_ready: boolean;
  doctor_followup_status: string;
  followup_1w_status: string;
  followup_1m_status: string;
  followup_6m_status: string;
  package_end_date: string | null;
  suggested_package_end_date: string | null;
  package_end_status: string;
  results_handoff_status: string;
  followup_summary: string | null;
  closure_anchor_at: string | null;
  recommended_followup_1w_at: string | null;
  recommended_followup_1m_at: string | null;
  recommended_followup_6m_at: string | null;
  recommended_package_end_followup_at: string | null;
  followup_appointments_total: number;
  package_end_reminders: number;
  package_end_tasks: number;
  results_portal_shares: number;
};

export type PortalConciergeServiceItem = {
  id: string;
  appointment_id: string | null;
  appointment_title: string | null;
  provider_id: string | null;
  provider_name: string | null;
  assigned_concierge_name: string | null;
  service_kind: string;
  taxonomy_node_id: string | null;
  taxonomy_node_code: string | null;
  taxonomy_node_name_de: string | null;
  taxonomy_node_name_ru: string | null;
  title: string;
  status: string;
  booking_reference: string | null;
  vendor_name: string | null;
  service_address?: string | null;
  starts_at: string | null;
  ends_at: string | null;
  currency: string;
  /** The patient's own note from the request. */
  patient_note: string | null;
  /** The patient's own budget from the request (decimal string); never the internal estimate. */
  patient_budget?: string | null;
  /** The note staff wrote for the patient; the internal staff note never reaches the portal. */
  patient_visible_note: string | null;
  /** The kind with own fields (restaurant, transfer, tickets); null for the generic form. */
  details_kind?: string | null;
  /** The own fields of that kind: persons, time, pickup place, event — never a staff note. */
  details?: Partial<Record<string, string | number>> | null;
  request_source: string;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
  can_cancel: boolean;
};

/**
 * A request the patient sent in the portal that nobody has booked yet: the
 * «Открытые запросы» counter. Services the team planned or booked are not
 * the patient's requests (concierge QA 2026-11-12 D-8).
 */
export function isOpenOwnServiceRequest(
  item: Pick<PortalConciergeServiceItem, "request_source" | "status">,
): boolean {
  return item.request_source === "patient_portal" && item.status === "planned";
}

/**
 * The status a patient reads for a service: an own request nobody has
 * booked yet is «Запрошено», not «Запланировано» — nobody planned it
 * (QA 2026-11-12 S3-14). Other statuses as stored.
 */
export function portalServiceStatus(
  item: Pick<PortalConciergeServiceItem, "request_source" | "status">,
): string {
  return isOpenOwnServiceRequest(item) ? "requested" : item.status;
}

/**
 * The services of the dashboard tile: open ones soonest first (no time
 * last), then the closed ones in the order the server sent them (D-9).
 */
export function portalUpcomingServices<
  T extends Pick<PortalConciergeServiceItem, "status" | "starts_at">,
>(services: T[], limit = 4): T[] {
  const closed = (item: T) => item.status === "completed" || item.status === "cancelled";
  const time = (item: T) =>
    item.starts_at ? new Date(item.starts_at).getTime() : Number.POSITIVE_INFINITY;
  const open = services
    .filter((item) => !closed(item))
    .toSorted((left, right) => (time(left) === time(right) ? 0 : time(left) < time(right) ? -1 : 1));
  return [...open, ...services.filter(closed)].slice(0, Math.max(0, limit));
}

export type PortalPrivacyRequest = {
  id: string;
  request_type: string;
  source: string;
  status: string;
  reason: string | null;
  due_at: string | null;
  retention_until?: string | null;
  requested_at: string;
  reviewed_at: string | null;
  executed_at: string | null;
  /** Why the request was refused or put on hold (Art. 12 Abs. 4 DSGVO). */
  decision_reason?: string | null;
  /** A hold that waits for running orders, not a retention period. */
  hold_reason?: string | null;
};

export type PortalFeedbackItem = {
  id: string;
  patient_id: string;
  patient_pid?: string | null;
  patient_name?: string | null;
  appointment_id?: string | null;
  appointment_title?: string | null;
  appointment_date?: string | null;
  provider_id?: string | null;
  provider_name?: string | null;
  doctor_id?: string | null;
  doctor_name?: string | null;
  patient_manager_id?: string | null;
  patient_manager_name?: string | null;
  interpreter_id?: string | null;
  interpreter_name?: string | null;
  concierge_id?: string | null;
  concierge_name?: string | null;
  source: string;
  status: string;
  overall_score: number;
  patient_manager_score?: number | null;
  interpreter_score?: number | null;
  concierge_score?: number | null;
  treatment_score?: number | null;
  doctor_score?: number | null;
  organization_score?: number | null;
  service_score?: number | null;
  infrastructure_score?: number | null;
  price_value_score?: number | null;
  treatment_success?: string | null;
  complication_reported?: boolean;
  nps_score: number;
  comments?: string | null;
  improvement_notes?: string | null;
  internal_note?: string | null;
  review_note?: string | null;
  submitted_by_name?: string | null;
  reviewed_by_name?: string | null;
  submitted_at: string;
  reviewed_at?: string | null;
};

type PortalFeedbackAverageScores = {
  overall?: number | null;
  patient_manager?: number | null;
  interpreter?: number | null;
  concierge?: number | null;
  treatment?: number | null;
  doctor?: number | null;
  organization?: number | null;
  service?: number | null;
  infrastructure?: number | null;
  price_value?: number | null;
};

type PortalFeedbackPromoter = {
  patient_id: string;
  patient_pid?: string | null;
  patient_name: string;
  average_nps: number;
  feedback_count: number;
  last_submitted_at?: string | null;
};

type PortalFeedbackRanking = {
  user_id?: string;
  provider_id?: string;
  name: string;
  average_score: number;
  feedback_count: number;
};

export type PortalFeedbackSummary = {
  total_feedback: number;
  reviewed_feedback: number;
  patient_portal_count: number;
  staff_capture_count: number;
  nps_score: number;
  promoters: number;
  passives: number;
  detractors: number;
  average_scores: PortalFeedbackAverageScores;
  treatment_success_yes_rate?: number | null;
  treatment_success_partial_rate?: number | null;
  complication_rate?: number | null;
  top_promoters: PortalFeedbackPromoter[];
  interpreter_ranking: PortalFeedbackRanking[];
  clinic_ranking: PortalFeedbackRanking[];
};

function portalText(key: string) {
  return translateCatalog(getLang()).uiText[key] ?? key;
}

function portalTranslations() {
  return translateCatalog(getLang());
}

function portalEnumLabel(
  value: string | null | undefined,
  labelKeys: Partial<Record<string, TranslationKey>>,
) {
  return formatEnumLabelFromKeys(value, labelKeys, portalTranslations());
}

const PORTAL_STATUS_LABEL_KEYS = {
  active: "portal_status_active",
  approved: "portal_status_approved",
  archived: "portal_status_archived",
  booked: "portal_status_booked",
  cancelled: "portal_status_cancelled",
  closed: "portal_status_closed",
  completed: "portal_status_completed",
  confirmed: "portal_status_confirmed",
  converted: "portal_status_converted",
  declined: "portal_status_declined",
  draft: "portal_status_draft",
  executed: "portal_status_executed",
  expired: "portal_status_expired",
  in_progress: "portal_status_in_progress",
  in_service: "portal_status_in_service",
  not_required: "portal_status_not_required",
  not_started: "portal_status_not_started",
  open: "portal_status_open",
  overdue: "portal_status_overdue",
  paid: "portal_status_paid",
  partially_paid: "portal_status_partially_paid",
  credited: "portal_status_credited",
  pending: "portal_status_pending",
  planned: "portal_status_planned",
  ready: "portal_status_ready",
  rejected: "portal_status_rejected",
  released: "portal_status_released",
  requested: "portal_status_requested",
  retention_hold: "portal_status_retention_hold",
  reviewed: "portal_status_reviewed",
  scheduled: "portal_status_scheduled",
  sent: "portal_status_sent",
  signed: "portal_status_signed",
  superseded: "portal_status_superseded",
  terminated: "portal_status_terminated",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_DOCUMENT_VALUE_LABEL_KEYS = {
  administrative: "portal_document_label_administrative",
  analyses: "portal_document_label_analyses",
  analysis: "portal_document_label_analyses",
  blood_results: "portal_document_label_analyses",
  clinical: "portal_document_label_clinical",
  clinic_correspondence: "portal_document_label_correspondence",
  clinic_letter: "portal_document_label_correspondence",
  conclusions: "portal_document_label_conclusions",
  contract: "portal_document_label_contract",
  correspondence: "portal_document_label_correspondence",
  discharge_report: "portal_document_label_discharge_report",
  general: "portal_document_label_general",
  identity: "portal_document_label_identity",
  imaging: "portal_document_label_imaging",
  insurance: "portal_document_label_insurance_document",
  insurance_document: "portal_document_label_insurance_document",
  invoice: "portal_document_label_invoice",
  invoice_pdf: "portal_document_label_invoice",
  invoices: "portal_document_label_invoice",
  lab: "portal_document_label_lab",
  medical: "portal_document_label_medical",
  medical_report: "portal_document_label_medical_report",
  payment_proof: "portal_document_label_payment_proof",
  // Preparation sheets generated from a provider template on confirmation.
  provider_template: "portal_document_label_provider_instructions",
  provider_template_instruction: "portal_document_label_provider_instructions",
  report: "portal_document_label_medical_report",
  translated_letter: "portal_document_label_translation",
  translations: "portal_document_label_translation",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_DOCUMENT_SOURCE_LABEL_KEYS = {
  clinical_document_import: "documents_source_clinical_import",
  patient_portal: "portal_document_source_patient_portal",
  portal_release: "portal_document_source_portal_release",
  provider: "portal_document_source_provider",
  staff_workspace: "portal_document_source_staff_workspace",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_INVOICE_TYPE_LABEL_KEYS = {
  advance: "portal_invoice_type_advance",
  final: "portal_invoice_type_final",
  interim: "portal_invoice_type_interim",
} satisfies Partial<Record<string, TranslationKey>>;

// All seven request types the server accepts (admin_compliance.rs
// normalize_privacy_request_type).
const PORTAL_PRIVACY_REQUEST_LABEL_KEYS = {
  erasure: "portal_privacy_request_erasure",
  restriction: "portal_privacy_request_restriction",
  third_party_revoke: "portal_privacy_request_third_party_revoke",
  access: "portal_privacy_request_access",
  rectification: "portal_privacy_request_rectification",
  portability: "portal_privacy_request_portability",
  objection: "portal_privacy_request_objection",
} satisfies Partial<Record<string, TranslationKey>>;

// The server stores patient_request, admin_intake or legal_hold.
const PORTAL_PRIVACY_SOURCE_LABEL_KEYS = {
  patient_request: "compliance_privacy_source_patient_request",
  admin_intake: "portal_privacy_source_staff_workspace",
  legal_hold: "compliance_privacy_source_legal_hold",
  patient_portal: "portal_privacy_source_patient_portal",
  staff_workspace: "portal_privacy_source_staff_workspace",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_RECOMMENDATION_TYPE_LABEL_KEYS = {
  consultation: "portal_recommendation_type_consultation",
  document: "portal_recommendation_type_document",
  follow_up: "portal_recommendation_type_follow_up",
  imaging: "portal_recommendation_type_imaging",
  lab_test: "portal_recommendation_type_lab_test",
  medication_review: "portal_recommendation_type_medication_review",
  other: "portal_recommendation_type_other",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_RECOMMENDATION_PRIORITY_LABEL_KEYS = {
  high: "portal_recommendation_priority_high",
  low: "portal_recommendation_priority_low",
  normal: "portal_recommendation_priority_normal",
  urgent: "portal_recommendation_priority_urgent",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_RECOMMENDATION_DECISION_LABEL_KEYS = {
  already_done: "portal_recommendation_decision_already_done",
  declined: "portal_recommendation_decision_declined",
  need_consultation: "portal_recommendation_decision_need_consultation",
  schedule: "portal_recommendation_decision_schedule",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_APPOINTMENT_TYPE_LABEL_KEYS = {
  internal: "portal_appointment_type_internal",
  medical: "portal_appointment_type_medical",
  non_medical: "portal_appointment_type_non_medical",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_CARE_PATH_LABEL_KEYS = {
  control: "portal_care_path_control",
  followup: "portal_care_path_followup",
  preventive: "portal_care_path_preventive",
  regular: "portal_care_path_regular",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_TIME_OF_DAY_LABEL_KEYS = {
  afternoon: "portal_time_of_day_afternoon",
  evening: "portal_time_of_day_evening",
  flexible: "portal_time_of_day_flexible",
  midday: "portal_time_of_day_midday",
  morning: "portal_time_of_day_morning",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_ORDER_PHASE_LABEL_KEYS = {
  closure: "portal_order_phase_closure",
  discovery: "portal_order_phase_discovery",
  execution: "portal_order_phase_execution",
  followup: "portal_order_phase_followup",
  intake: "portal_order_phase_intake",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_CONCIERGE_KIND_LABEL_KEYS = {
  chauffeur: "portal_concierge_kind_chauffeur",
  flight: "portal_concierge_kind_flight",
  hotel: "portal_concierge_kind_hotel",
  other: "portal_concierge_kind_other",
  transfer: "portal_concierge_kind_transfer",
  translation_support: "portal_concierge_kind_translation_support",
  vip_terminal: "portal_concierge_kind_vip_terminal",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_CONCIERGE_SOURCE_LABEL_KEYS = {
  appointment_bootstrap: "portal_concierge_source_appointment_bootstrap",
  patient_portal: "portal_concierge_source_patient_portal",
  // A service created in the staff workspace is stored as `staff`
  // (release QA B S3-2: it showed «Неизвестное значение»).
  staff: "portal_concierge_source_staff",
  staff_capture: "portal_concierge_source_staff",
  staff_workspace: "portal_concierge_source_staff",
} satisfies Partial<Record<string, TranslationKey>>;

const PATIENT_INVOICE_SERVICE_TYPE_LABEL_KEYS = {
  cost_passthrough: "patient_invoice_service_type_cost_passthrough",
  medical: "patient_invoice_service_type_medical",
  non_medical: "patient_invoice_service_type_non_medical",
  other: "patient_invoice_service_type_other",
} satisfies Partial<Record<string, TranslationKey>>;

const PATIENT_INVOICE_LEDGER_DIRECTION_LABEL_KEYS = {
  expense: "patient_invoice_ledger_direction_expense",
  income: "patient_invoice_ledger_direction_income",
  revenue: "patient_invoice_ledger_direction_revenue",
} satisfies Partial<Record<string, TranslationKey>>;

const PATIENT_INVOICE_LEDGER_CATEGORY_LABEL_KEYS = {
  cost_passthrough_revenue: "patient_invoice_ledger_category_cost_passthrough_revenue",
  patient_credit: "finance_accounting_category_patient_credit",
  provider_expense: "patient_invoice_ledger_category_provider_expense",
  service_revenue: "patient_invoice_ledger_category_service_revenue",
} satisfies Partial<Record<string, TranslationKey>>;

export function portalNotSetLabel() {
  return portalTranslations().common_not_set;
}

export function portalStatusLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_STATUS_LABEL_KEYS);
}

export function documentCategoryLabel(value?: string | null) {
  return portalDocumentValueLabel(value);
}

export function invoiceTypeLabel(value: string) {
  return portalEnumLabel(value, PORTAL_INVOICE_TYPE_LABEL_KEYS);
}

/** A document type or category: the portal wording, else the staff document label. */
export function portalDocumentValueLabel(value?: string | null) {
  if (value && !(value in PORTAL_DOCUMENT_VALUE_LABEL_KEYS)) {
    const lang = getLang();
    const known = knownDocumentCodeLabel(value, (key) => uiText(key, lang));
    if (known) return known;
  }
  return portalEnumLabel(value, PORTAL_DOCUMENT_VALUE_LABEL_KEYS);
}

export function portalDocumentSourceLabel(
  source?: string | null,
  clinic?: string | null,
) {
  // Staff-side origins (a paper or electronic signature, a template, an
  // upload by the team) are internal: the patient reads the release by the
  // team, never "unknown value" (QA 2026-10-11 B-13).
  if (!source || !(source in PORTAL_DOCUMENT_SOURCE_LABEL_KEYS)) {
    return clinic || portalTranslations().portal_document_source_portal_release;
  }
  return portalEnumLabel(source, PORTAL_DOCUMENT_SOURCE_LABEL_KEYS);
}

export function portalOrderPhaseLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_ORDER_PHASE_LABEL_KEYS);
}

export function privacyRequestSourceLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_PRIVACY_SOURCE_LABEL_KEYS);
}

export function patientInvoiceServiceTypeLabel(value?: string | null) {
  return portalEnumLabel(value, PATIENT_INVOICE_SERVICE_TYPE_LABEL_KEYS);
}

export function patientInvoiceLedgerDirectionLabel(value?: string | null) {
  return portalEnumLabel(value, PATIENT_INVOICE_LEDGER_DIRECTION_LABEL_KEYS);
}

export function patientInvoiceLedgerCategoryLabel(value?: string | null) {
  return portalEnumLabel(value, PATIENT_INVOICE_LEDGER_CATEGORY_LABEL_KEYS);
}

/**
 * "DD.MM.YYYY HH:mm" in Berlin time. A calendar date (an invoice due date)
 * has no time and shows as "DD.MM.YYYY", never as UTC midnight.
 */
export function formatPortalDateTime(value?: string | null) {
  if (!value) return portalNotSetLabel();
  return formatAppDateTime(value) || value;
}

/** "DD.MM.YYYY" in every language. */
export function formatPortalDate(value?: string | null) {
  if (!value) return portalNotSetLabel();
  return formatAppDate(value) || value;
}

/**
 * The preferred dates of an appointment request: both ends as
 * "DD.MM.YYYY – DD.MM.YYYY" (QA 2026-10-11: the history showed only the
 * start), otherwise the one end that is set. `kind` picks the label; an
 * empty `value` means no date (the caller shows its "not set" text).
 */
export function portalPreferredDateRange(
  from?: string | null,
  to?: string | null,
): { kind: "period" | "from" | "to"; value: string } {
  const start = from ? formatAppDate(from) || from : "";
  const end = to ? formatAppDate(to) || to : "";
  if (start && end) {
    return { kind: "period", value: start === end ? start : `${start} – ${end}` };
  }
  if (end) return { kind: "to", value: end };
  return { kind: "from", value: start };
}

export type PortalRequestDateProblem = "inverted" | "past";

/**
 * Why the preferred dates of an appointment request cannot be sent: the end
 * lies before the start, or a date lies before `today` ("YYYY-MM-DD", the
 * German calendar day). The server refuses the same
 * (`appointment_request_dates_inverted`, `appointment_request_date_in_past`).
 */
export function portalRequestDateProblem(
  from: string | null | undefined,
  to: string | null | undefined,
  today: string,
): PortalRequestDateProblem | null {
  if (from && to && to < from) return "inverted";
  if ((from && from < today) || (to && to < today)) return "past";
  return null;
}

/** The `uiText` keys of the messages (the texts of the server codes). */
export const PORTAL_REQUEST_DATE_PROBLEM_KEYS: Record<PortalRequestDateProblem, string> = {
  inverted: "api_appointment_request_dates_inverted",
  past: "api_appointment_request_date_in_past",
};

/**
 * Neither a preferred date nor a reason: the server refuses the request
 * (`appointment_request_date_or_reason_required`, blank text counts as none).
 */
export function portalRequestNeedsDateOrReason(
  from: string | null | undefined,
  to: string | null | undefined,
  reason: string | null | undefined,
): boolean {
  return !from?.trim() && !to?.trim() && !reason?.trim();
}

export const PORTAL_REQUEST_DATE_OR_REASON_KEY = "api_appointment_request_date_or_reason_required";

export function formatPortalFileSize(value?: number | null) {
  if (!value || value <= 0) return portalNotSetLabel();
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatPortalCurrency(value: unknown, currency?: string | null) {
  if (value === null || value === undefined) return portalNotSetLabel();
  return formatMoneyAmount(value, currency || "EUR");
}

export function privacyRequestLabel(value: string) {
  return portalEnumLabel(value, PORTAL_PRIVACY_REQUEST_LABEL_KEYS);
}

export function privacyStatusTone(status: string) {
  if (status === "executed" || status === "completed") return STATUS_TONE.success;
  if (status === "approved") return STATUS_TONE.info;
  if (status === "rejected") return STATUS_TONE.error;
  if (status === "retention_hold") return STATUS_TONE.warning;
  return STATUS_TONE.neutral;
}

// Feedback has its own states (patient_feedback_forms.status).
const PORTAL_FEEDBACK_STATUS_LABEL_KEYS = {
  submitted: "feedback_status_submitted",
  reviewed: "feedback_status_reviewed",
  archived: "feedback_status_archived",
} satisfies Partial<Record<string, TranslationKey>>;

export function feedbackStatusLabel(status?: string | null) {
  return portalEnumLabel(status, PORTAL_FEEDBACK_STATUS_LABEL_KEYS);
}

/**
 * The type and the category of a document as the portal names them, each
 * name once: a medical report filed under "report" reads "Medizinischer
 * Bericht", not "Medizinischer Bericht / Medizinischer Bericht".
 */
export function portalDocumentTypeLabels(
  art?: string | null,
  category?: string | null,
): string[] {
  const labels: string[] = [];
  for (const value of [art, category]) {
    if (!value?.trim()) continue;
    const label = portalDocumentValueLabel(value);
    if (!labels.some((existing) => existing.toLowerCase() === label.toLowerCase())) {
      labels.push(label);
    }
  }
  return labels;
}

/**
 * Where an appointment takes place, the same way everywhere in the portal:
 * clinic and doctor, else the free-text location.
 */
export function portalAppointmentPlaceLabel(
  item: Pick<PortalAppointmentItem, "provider_name" | "doctor_name" | "location">,
) {
  const place = [item.provider_name, item.doctor_name]
    .map((value) => value?.trim())
    .filter(Boolean)
    .join(" / ");
  return place || item.location?.trim() || "";
}

export function feedbackStatusTone(status: string) {
  if (status === "reviewed") return STATUS_TONE.success;
  if (status === "archived") return STATUS_TONE.neutral;
  return STATUS_TONE.warning;
}

/** One decimal with a decimal comma ("4,5"), as on the staff feedback page. */
export function formatPortalAverage(value?: number | null) {
  if (typeof value !== "number" || Number.isNaN(value)) return portalNotSetLabel();
  return value.toFixed(1).replace(".", ",");
}

export function npsBandLabel(value: number) {
  const translations = portalTranslations();
  if (value >= 9) return translations.portal_nps_band_promoter;
  if (value >= 7) return translations.portal_nps_band_passive;
  return translations.portal_nps_band_detractor;
}

export function documentTone(item: PortalDocumentItem) {
  if (item.confirmed) return STATUS_TONE.success;
  if (item.requires_confirmation) return STATUS_TONE.warning;
  return STATUS_TONE.info;
}

export function uploadedDocumentTone(item: PortalUploadedDocumentItem) {
  if (item.art === "payment_proof") return STATUS_TONE.success;
  if (item.is_medical) return STATUS_TONE.error;
  return STATUS_TONE.neutral;
}

export function invoiceStatusTone(status: string) {
  if (status === "paid") return STATUS_TONE.success;
  if (status === "partially_paid") return STATUS_TONE.warning;
  if (status === "sent") return STATUS_TONE.info;
  if (status === "overdue" || status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.neutral;
}

export function recommendationStatusTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "declined" || status === "cancelled") return STATUS_TONE.error;
  if (status === "superseded") return STATUS_TONE.neutral;
  return STATUS_TONE.info;
}

export function recommendationTypeLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_RECOMMENDATION_TYPE_LABEL_KEYS);
}

export function recommendationPriorityLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_RECOMMENDATION_PRIORITY_LABEL_KEYS);
}

export function recommendationDecisionLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_RECOMMENDATION_DECISION_LABEL_KEYS);
}

export function nextActionTone(kind: string, priority?: string | null) {
  if (priority === "urgent" || priority === "high") return STATUS_TONE.error;
  if (kind === "invoice_payment" || kind === "package_approval") return STATUS_TONE.warning;
  if (kind === "document_confirmation") return STATUS_TONE.info;
  return STATUS_TONE.success;
}

export function translationRequestTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "cancelled") return STATUS_TONE.error;
  if (status === "in_progress") return STATUS_TONE.info;
  return STATUS_TONE.warning;
}

export function appointmentStatusTone(status: string) {
  if (status === "confirmed" || status === "completed") return STATUS_TONE.success;
  if (status === "planned" || status === "in_progress") return STATUS_TONE.info;
  if (status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.neutral;
}

export function appointmentRequestStatusTone(status: string) {
  if (status === "converted") return STATUS_TONE.success;
  if (status === "approved") return STATUS_TONE.info;
  if (status === "rejected" || status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.warning;
}

export function followupStatusTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "scheduled") return STATUS_TONE.info;
  if (status === "pending") return STATUS_TONE.warning;
  return STATUS_TONE.neutral;
}

export function appointmentTypeLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_APPOINTMENT_TYPE_LABEL_KEYS);
}

export function appointmentCarePathKindLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_CARE_PATH_LABEL_KEYS);
}

export function appointmentTimeOfDayLabel(value?: string | null) {
  return portalEnumLabel(value || "flexible", PORTAL_TIME_OF_DAY_LABEL_KEYS);
}

export function conciergeServiceKindLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_CONCIERGE_KIND_LABEL_KEYS);
}

export function conciergeServiceStatusTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "booked" || status === "confirmed" || status === "in_service") {
    return STATUS_TONE.info;
  }
  if (status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.warning;
}

export function conciergeServiceSourceLabel(value?: string | null) {
  return portalEnumLabel(value, PORTAL_CONCIERGE_SOURCE_LABEL_KEYS);
}

async function fetchPortalBlob(path: string) {
  const { blob } = await apiFetchFile(path);
  return blob;
}

const BLOB_REVOKE_DELAY_MS = 60_000;

function isStandalonePwa(): boolean {
  return (
    (typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(display-mode: standalone)").matches) ||
    Boolean(
      typeof window !== "undefined" &&
        (window.navigator as Navigator & { standalone?: boolean }).standalone,
    )
  );
}

function downloadBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename || "document";
  link.rel = "noopener noreferrer";
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), BLOB_REVOKE_DELAY_MS);
}

function openBlobPreview(blob: Blob, previewWindow?: Window | null) {
  // The tab only ever receives a PDF: the type is forced, never sniffed.
  const pdfBlob = new Blob([blob], { type: "application/pdf" });
  const targetWindow =
    previewWindow !== undefined ? previewWindow : window.open("", "_blank");
  if (!targetWindow || targetWindow.closed) {
    throw new Error(portalText("patients_portal_allow_pop_ups_to_preview_the_pdf"));
  }
  try {
    targetWindow.opener = null;
  } catch {
    // Detached or sandboxed handles may reject mutating opener.
  }
  const url = URL.createObjectURL(pdfBlob);
  targetWindow.location.href = url;
  window.setTimeout(() => URL.revokeObjectURL(url), BLOB_REVOKE_DELAY_MS);
}

export async function createPortalDocumentPreview(
  id: string,
): Promise<DocumentPreviewObjectUrl> {
  const file = await apiFetchFile(`/me/documents/${id}/download`, { cache: "no-store" });
  return createPreviewObjectUrlFromFile(file);
}

export async function createPortalUploadPreview(
  id: string,
): Promise<DocumentPreviewObjectUrl> {
  const file = await apiFetchFile(`/me/documents/uploads/${id}/download`, { cache: "no-store" });
  return createPreviewObjectUrlFromFile(file);
}

export async function downloadPortalDocument(id: string, filename: string) {
  const blob = await fetchPortalBlob(`/me/documents/${id}/download`);
  downloadBlob(blob, filename);
}

export async function downloadPortalUpload(id: string, filename: string) {
  const blob = await fetchPortalBlob(`/me/documents/uploads/${id}/download`);
  downloadBlob(blob, filename);
}

export async function downloadPortalInvoicePdf(id: string, filename: string) {
  const blob = await fetchPortalBlob(`/me/invoices/${id}/pdf`);
  downloadBlob(blob, filename || "invoice.pdf");
}

/** Cancellation document (Stornorechnung) of a cancelled invoice. */
export async function downloadPortalStornoPdf(invoiceId: string, invoiceNumber: string) {
  const blob = await fetchPortalBlob(`/me/invoices/${invoiceId}/storno/pdf`);
  downloadBlob(blob, `STORNORECHNUNG-${invoiceNumber || invoiceId}.pdf`);
}

/** Correction document (Rechnungskorrektur) of a credit note shown in the portal. */
export async function downloadPortalCreditNotePdf(
  invoiceId: string,
  creditNoteId: string,
  documentNumber: string,
) {
  const blob = await fetchPortalBlob(`/me/invoices/${invoiceId}/credit-notes/${creditNoteId}/pdf`);
  downloadBlob(blob, `RECHNUNGSKORREKTUR-${documentNumber || creditNoteId}.pdf`);
}

export async function openPortalInvoicePdf(id: string, filename = "invoice.pdf") {
  if (isStandalonePwa()) {
    const blob = await fetchPortalBlob(`/me/invoices/${id}/pdf`);
    downloadBlob(new Blob([blob], { type: "application/pdf" }), filename);
    return;
  }
  // Open the blank tab synchronously inside the click gesture before awaiting
  // the network response so Safari / iOS WebKit does not block the preview.
  // With "noopener" `window.open` returns null even when the tab opened, so
  // detach `opener` after receiving the handle.
  const previewWindow = window.open("", "_blank");
  if (!previewWindow) {
    throw new Error(portalText("patients_portal_allow_pop_ups_to_preview_the_pdf"));
  }
  try {
    previewWindow.opener = null;
  } catch {
    // Detached or sandboxed handles may reject mutating opener.
  }
  let blob: Blob;
  try {
    blob = await fetchPortalBlob(`/me/invoices/${id}/pdf`);
  } catch (error) {
    if (!previewWindow.closed) {
      previewWindow.close();
    }
    throw error;
  }
  openBlobPreview(blob, previewWindow);
}

export async function downloadPortalDunningLetter(
  invoiceId: string,
  letter: Pick<PortalDunningLetter, "id" | "file_name">,
) {
  const blob = await fetchPortalBlob(`/me/invoices/${invoiceId}/dunning/${letter.id}/pdf`);
  downloadBlob(blob, letter.file_name || "mahnung.pdf");
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `usePortalLabels()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const PORTAL_LANGUAGE_HELPERS = {
  appointmentCarePathKindLabel,
  appointmentTimeOfDayLabel,
  appointmentTypeLabel,
  conciergeServiceKindLabel,
  conciergeServiceSourceLabel,
  feedbackStatusLabel,
  formatPortalAverage,
  formatPortalCurrency,
  formatPortalDate,
  formatPortalDateTime,
  formatPortalFileSize,
  invoiceTypeLabel,
  npsBandLabel,
  patientInvoiceLedgerCategoryLabel,
  patientInvoiceLedgerDirectionLabel,
  portalDocumentTypeLabels,
  portalNotSetLabel,
  portalOrderPhaseLabel,
  portalStatusLabel,
  privacyRequestLabel,
  recommendationDecisionLabel,
  recommendationPriorityLabel,
  recommendationTypeLabel,
};

export function usePortalLabels() {
  return useLanguageBound(PORTAL_LANGUAGE_HELPERS);
}

/** What Mollie reports after the return to «Мои счета». */
export type PortalMollieStatus =
  | "paid"
  | "open"
  | "pending"
  | "authorized"
  | "canceled"
  | "expired"
  | "failed"
  | "unknown"
  | "error";

/** The notice after the return from Mollie: paid, still processing, failed, or poll error. */
export function portalMollieReturnNotice(
  status: PortalMollieStatus | string,
  lang: string,
  bookingProblem?: string | null,
): { tone: "success" | "info" | "error"; text: string } {
  const de = lang === "de";
  if (bookingProblem && bookingProblem !== "authorized_capture_required") {
    return {
      tone: "error",
      text: de
        ? "Die Zahlung ist bei Mollie eingegangen, konnte dieser Rechnung jedoch nicht automatisch zugeordnet werden. Unsere Buchhaltung prüft den Vorgang."
        : "Оплата прошла в Mollie, но не могла быть автоматически зачислена на этот счёт. Бухгалтерия проверит операцию.",
    };
  }
  if (status === "paid") {
    return { tone: "success", text: de ? "Zahlung erhalten. Vielen Dank!" : "Оплата получена. Спасибо!" };
  }
  if (status === "error") {
    return {
      tone: "error",
      text: de
        ? "Der Zahlungsstatus konnte derzeit nicht abgerufen werden. Bitte aktualisieren Sie die Seite, um den Status erneut zu prüfen."
        : "Не удалось проверить статус оплаты. Нажмите «Обновить», чтобы проверить статус повторно.",
    };
  }
  if (status === "canceled" || status === "expired" || status === "failed") {
    return {
      tone: "error",
      text: de ? "Die Zahlung wurde nicht abgeschlossen." : "Оплата не завершена.",
    };
  }
  return {
    tone: "info",
    text: de
      ? "Die Zahlung wird noch bearbeitet. Der Status wird automatisch aktualisiert."
      : "Оплата ещё обрабатывается. Статус обновится автоматически.",
  };
}
