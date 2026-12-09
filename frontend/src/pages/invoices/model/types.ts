import type { ReceivedPaymentForm, ServicePeriodForm } from "./document-terms";
import type { InvoiceCreditTransfer, InvoiceCreditTransferTarget } from "./overpayment";

export type InvoiceType = "advance" | "interim" | "final";
export type InvoiceScope = "patient" | "counterparty";
/** The languages a new invoice document is written in; no Ukrainian (owner 2026-12-09, QA T9-15). */
export type InvoiceDocumentLanguage = "de" | "en" | "ru";
export type RecipientEntityType =
  | "provider"
  | "provider_doctor"
  | "provider_staff"
  | "lead"
  | "interpreter"
  | "insurance_provider"
  | "patient"
  | "custom";

export type RecipientDirectoryItem = {
  entity_type: RecipientEntityType | string;
  entity_id: string;
  display_name: string;
  subtitle?: string | null;
  is_organisation: boolean;
  email?: string | null;
  phone?: string | null;
  address_supplement?: string | null;
  address_street?: string | null;
  address_zip?: string | null;
  address_city?: string | null;
  address_country?: string | null;
  vat_id?: string | null;
  tax_number?: string | null;
  provider_id?: string | null;
  provider_doctor_id?: string | null;
  payer_patient_id?: string | null;
  patient_pid?: string | null;
};

export type TaxProfileOption = {
  id: string;
  profile_key: string;
  name: string;
  vat_rate: string | number;
  vat_category: string;
  is_active?: boolean;
};

export type InvoiceStatus =
  | "draft"
  | "sent"
  | "partially_paid"
  | "paid"
  | "overdue"
  | "cancelled";

/**
 * Status shown to users: the stored status, or `credited` (RU "Закрыт кредит-нотой",
 * DE "Gutgeschrieben") for an issued invoice fully covered by credit notes.
 */
export type InvoiceDisplayStatus = InvoiceStatus | "credited" | "advance_covered" | "advance_set_off";

/** Cancellation document (Stornorechnung) of a released, cancelled invoice. */
export type InvoiceStornoDocument = {
  id: string;
  document_number: string;
  issued_on: string;
  reason: string;
  original_invoice_number: string;
  original_invoice_date: string;
  currency: string;
  amount_net: string;
  amount_vat: string;
  amount_gross: string;
  vat_breakdown: { vat_rate: string; net: string; vat: string; gross: string }[];
  stored_document?: { file_name: string; generated_at: string | null } | null;
};

export type InvoiceDunningBlockEntry = {
  id: string;
  reason: string;
  blocked_at: string | null;
  blocked_by_name: string | null;
  cleared_at: string | null;
  cleared_by_name: string | null;
  clear_reason: string | null;
};

/** Dunning block (Mahnsperre): the active block and its history. */
export type InvoiceDunningBlockState = {
  active: InvoiceDunningBlockEntry | null;
  history: InvoiceDunningBlockEntry[];
};

export type InvoiceLineItem = {
  description: string;
  /** The day the position was rendered (`YYYY-MM-DD`), when it has one. */
  service_date?: string | null;
  quantity: string;
  unit_price: string;
  vat_rate: string;
  /** Discount in percent and its net amount (owner 2026-11-18); absent: none. */
  discount_percent?: string | null;
  discount_amount?: string | null;
  vat_source?: string | null;
  vat_source_explanation?: string | null;
  tax_profile_id?: string | null;
  tax_profile_key?: string | null;
  tax_profile_name?: string | null;
  tax_profile_vat_rate?: string | null;
  is_cost_passthrough: boolean;
  line_net: string;
  line_vat: string;
  line_gross: string;
  external_document_id?: string | null;
  /** Internal service description from the quote; never printed on the invoice. */
  notes?: string | null;
  /** Remark printed under the position on the invoice, e.g. the billed quarter. */
  comment?: string | null;
  source_order_leistung_id?: string | null;
  /** The supplier invoice this line re-bills. */
  source_external_invoice_id?: string | null;
  quote_line_index?: number;
  quoted_quantity?: string;
  invoiced_quantity?: string;
  /** What the invoices of the quote bill of the line (net, gross). */
  invoiced_net?: string;
  invoiced_gross?: string;
  remaining_quantity?: string;
  fully_invoiced?: boolean;
  /** Unit of the quote line, e.g. "hour". */
  unit?: string | null;
  /** Quote API: the order records the delivery of the line, or not («по смете»). */
  delivery_basis?: "actual" | "estimate";
  /** Quote API: what a final invoice proposes for the line itself. */
  final_quantity?: string;
  /** Quote API: the linked order service was cancelled and cannot be invoiced (T1-26). */
  service_cancelled?: boolean;
  /** Quote API: an interim cannot bill the line (cancelled service, estimated outlays, a pass-through cost not incurred yet; QA3 C S1-1, T1-26). */
  interim_blocked?: "estimated_outlays" | "pass_through_not_incurred" | "service_cancelled" | null;
  /** Quote API: the service changed its terms after the estimate; a new KV/EA version comes first (QA3 D S2-2). */
  terms_outdated?: boolean;
  /** Quote API: what a final credits back of a quantity billed before and never delivered (QA3 C S1-1). */
  not_delivered_credit_quantity?: string;
  not_delivered_credit_net?: string;
  not_delivered_credit_gross?: string;
};

/** A delivered, unbilled order service no quote line links (final invoice). */
export type DeliveredOrderService = {
  order_leistung_id: string;
  /** The day the service was rendered (`YYYY-MM-DD`). */
  service_date?: string | null;
  description: string;
  name: string;
  unit?: string | null;
  quantity: string;
  unit_price: string;
  discount_percent?: string | null;
  vat_rate: string;
  is_cost_passthrough: boolean;
  /** The quote line of the same catalogue service, if any. */
  quote_line_index: number | null;
  /** Last day of a service rendered over a period (order basket). */
  service_date_to?: string | null;
  /** The basket item's remark for its invoice position. */
  invoice_note?: string | null;
};

export type InvoicePrepaymentOption = {
  invoice_id: string;
  invoice_number: string;
  total_gross: unknown;
  paid_amount: unknown;
  allocated_amount: unknown;
  available_amount: unknown;
  /** Recipient (debtor) of the advance invoice. */
  recipient_name?: string | null;
  /**
   * Billed to the same recipient person as this invoice (or confirmed by
   * number at its release). Since 2026-11-12 the server offers only these;
   * another person's advance is never credited.
   */
  same_recipient?: boolean;
};

/**
 * An advance invoice settled by a released final invoice: where further
 * payments go and what rest a credit note still closes.
 */
export type InvoiceAdvanceSettlement = {
  final_invoice_id: string;
  final_invoice_number: string;
  final_balance_due: unknown;
  /** Credited from the advance into this final invoice. */
  applied_amount: unknown;
  /** Credited from the advance into other invoices (an interim one). */
  other_applied_amount?: unknown;
  /** Not credited into a settlement invoice (unpaid or paid but unused). */
  open_rest: unknown;
  /** Part of `open_rest` the patient never paid. */
  unpaid_rest: unknown;
};

/** A payment proof the patient uploaded in the portal for this invoice. */
export type InvoicePaymentProof = {
  id: string;
  auto_name: string;
  original_filename?: string | null;
  notes?: string | null;
  financial_status?: string | null;
  uploaded_at: string;
};

export type InvoicePrepaymentAllocation = {
  id: string;
  advance_invoice_id: string;
  advance_invoice_number: string;
  amount_gross: unknown;
  created_at: string;
};

export type InvoicePaymentTransaction = {
  id: string;
  invoice_id: string;
  transaction_type: "payment" | "reversal";
  reverses_transaction_id: string | null;
  corrects_transaction_id?: string | null;
  corrected_by_transaction_id?: string | null;
  reversed_by_transaction_id: string | null;
  is_reversed: boolean;
  amount_gross: unknown;
  effective_amount_gross: unknown;
  payment_method: string;
  payment_reference: string | null;
  received_on: string;
  note?: string | null;
  /** Remitter when not the invoice recipient (staff view). */
  payer_name?: string | null;
  created_by?: string;
  created_by_name?: string;
  created_by_role?: string;
  created_at: string;
  /** VAT split set by hand on a payment of an advance (staff view). */
  category_split?: { kind: string; vat_rate: string; amount_gross: string }[] | null;
};

export type InvoicePaymentHistoryResponse = {
  items: InvoicePaymentTransaction[];
};

/** One credited invoice line of a credit note. */
export type InvoiceCreditNoteLine = {
  invoice_line_index: number;
  description: string;
  quantity: string | null;
  unit_price: string | null;
  vat_rate: string;
  is_cost_passthrough: boolean;
  line_net: string;
  line_vat: string;
  line_gross: string;
};

export type InvoiceCreditNoteVatRate = {
  vat_rate: string;
  net: string;
  vat: string;
  gross: string;
};

export type InvoiceCreditNoteTransaction = {
  id: string;
  invoice_id: string;
  transaction_type: "credit_note" | "reversal";
  reverses_transaction_id: string | null;
  reversed_by_transaction_id: string | null;
  is_reversed: boolean;
  document_number: string;
  reason: string;
  amounts_visible: boolean;
  amount_net: unknown;
  amount_vat: unknown;
  amount_gross: unknown;
  effective_amount_gross: unknown;
  currency: string;
  issued_on: string;
  portal_visible: boolean;
  /** `legacy_pro_rata` credit notes predate line credits and carry no lines. */
  credit_mode?: "lines" | "vat_rate" | "legacy_pro_rata";
  line_items?: InvoiceCreditNoteLine[] | null;
  vat_breakdown?: InvoiceCreditNoteVatRate[] | null;
  pdf_available?: boolean;
  created_by_name?: string;
  created_at: string;
};

/** What an invoice line can still be credited (staff invoice detail). */
export type InvoiceCreditableLine = {
  line_index: number;
  description: string;
  quantity: string | null;
  unit_price: string | null;
  vat_rate: string;
  is_cost_passthrough: boolean;
  line_net: string;
  line_vat: string;
  line_gross: string;
  credited_gross: string;
  remaining_gross: string;
  remaining_vat?: string;
};

export type InvoiceCreditNoteHistoryResponse = {
  items: InvoiceCreditNoteTransaction[];
};

export type InvoiceRefundTransaction = {
  id: string;
  invoice_id: string;
  transaction_type: "refund" | "reversal";
  reverses_transaction_id: string | null;
  reversed_by_transaction_id: string | null;
  is_reversed: boolean;
  amount_gross: unknown;
  effective_amount_gross: unknown;
  payment_method: string;
  payment_reference: string | null;
  refunded_on: string;
  reason: string;
  note?: string | null;
  created_by?: string;
  created_by_name?: string;
  created_by_role?: string;
  created_at: string;
};

export type InvoiceRefundHistoryResponse = {
  items: InvoiceRefundTransaction[];
};

type SupportingDocument = {
  id: string;
  auto_name: string;
  original_filename?: string | null;
  art?: string | null;
  category?: string | null;
};

type InvoicePortalVisibility = {
  visible_to_patient: boolean;
  amounts_visible_to_patient: boolean;
  line_items_visible_to_patient: boolean;
  pdf_visible_to_patient: boolean;
  redaction_reason: string | null;
};

type InvoicePayer = {
  /** Another patient record pays (e.g. a parent who is a patient too). */
  patient_id?: string | null;
  patient_name?: string | null;
  patient_pid?: string | null;
  provider_id?: string | null;
  provider_name?: string | null;
  provider_doctor_id?: string | null;
  provider_doctor_name?: string | null;
  entity_type?: RecipientEntityType | string | null;
  entity_id?: string | null;
  /**
   * `contracting_party`; `cost_bearer` for a deliberately different recipient
   * (Zahler); `invoice_address` for the contracting party at another
   * address (no Kostenübernahme).
   */
  role?: PayerRole | null;
  patient_relation_id?: string | null;
  contact_name?: string | null;
  /** Who pays by the order; can differ from this recipient (detail view). */
  order_contact_name?: string | null;
  /**
   * Organisation box of the contact: the stored answer, else how the server screens the name
   * (legal form); null without a contact name.
   */
  contact_is_organisation?: boolean | null;
  contact_email?: string | null;
  contact_phone?: string | null;
  contact_relationship?: string | null;
  relation_type?: string | null;
  relation_patient_name?: string | null;
  relation_patient_pid?: string | null;
  address_supplement?: string | null;
  address_street?: string | null;
  address_zip?: string | null;
  address_city?: string | null;
  address_country?: string | null;
  vat_id?: string | null;
  tax_number?: string | null;
  buyer_reference?: string | null;
  notes?: string | null;
  updated_at?: string | null;
};

/** Rechnungsempfänger printed on the invoice: the payer when set, else the patient. */
export type InvoiceRecipient = {
  name: string;
  address_supplement?: string | null;
  street?: string | null;
  zip?: string | null;
  city?: string | null;
  country?: string | null;
  is_payer: boolean;
  has_postal_address: boolean;
  /** Street, postcode, city and a country the e-invoice can encode. */
  has_complete_address?: boolean;
  missing_address_parts?: string[];
  email?: string | null;
  kind?: "patient" | "relation" | "payer_patient" | "provider" | "provider_doctor" | "contact" | string;
  /** Frozen at release (§ 14 UStG, GoBD): later documents use this recipient. */
  frozen?: boolean;
  /** Leistungsempfänger printed when the invoice goes to someone else. */
  service_recipient_name?: string | null;
  /**
   * USt-IdNr. and Steuernummer of the recipient from the patient's payer
   * declaration or counterparty fields (printed and in the e-invoice); frozen at release.
   */
  vat_id?: string | null;
  tax_number?: string | null;
  /** Leitweg-ID / Bestellreferenz (EN 16931 BT-10). */
  buyer_reference?: string | null;
  provider_id?: string | null;
  provider_doctor_id?: string | null;
  entity_type?: RecipientEntityType | string | null;
  entity_id?: string | null;
};

export type PayerRole = "contracting_party" | "cost_bearer" | "invoice_address";

/** A warning the release of a draft will raise about its recipient. */
export type InvoiceReleaseWarning = {
  code:
    | "recipient_address_incomplete"
    | "minor_patient_recipient"
    | "recipient_not_contracting"
    | "payer_not_identified"
    | "recipient_not_contracting_party"
    | "advance_recipient_mismatch"
    | "services_not_delivered"
    | string;
  missing?: string[];
  advance_invoice_numbers?: (string | null)[];
  /** The advances of another recipient this final invoice settles (QA D2-03). */
  advances?: InvoiceMismatchedAdvance[];
  /** `services_not_delivered`: `all` services are still ahead, or only `some`. */
  scope?: "all" | "some" | string;
  /** `payer_not_identified`: an "invoice address" under another name than the contracting party. */
  invoice_address_not_party?: boolean;
  contracting_party_name?: string | null;
};

/** An open advance of another recipient that a final invoice will settle. */
export type InvoiceMismatchedAdvance = {
  invoice_number: string | null;
  recipient_name: string | null;
  total_gross: string;
  paid_gross: string;
  open_gross: string;
};

export type InvoiceReleaseChecks = {
  warnings: InvoiceReleaseWarning[];
  contracting_party?: {
    kind: string;
    debtor_name: string;
    patient_is_minor: boolean;
  } | null;
  recipient_is_contracting_party?: boolean;
};

/** The archived PDF of an issued invoice (GoBD): rendered once, served unchanged. */
export type InvoiceStoredDocument = {
  file_name: string;
  sha256: string;
  /** `release`, or `first_download` for invoices issued before documents were kept. */
  generation_trigger: "release" | "first_download" | string;
  generated_at: string;
};

/** A relative of the patient that can be chosen as the invoice payer. */
export type PayerRelationOption = {
  id: string;
  related_name: string;
  relation_type: string;
  related_patient_pid?: string | null;
  related_patient_name?: string | null;
  has_address: boolean;
  /** Receives the patient's invoices unless an order names another payer. */
  is_default_payer?: boolean;
};

export type InvoiceMollieIssue = {
  id: string;
  mollie_id: string;
  status: string;
  amount_gross: string;
  currency: string;
  booking_problem: string | null;
  amount_refunded: string;
  amount_charged_back: string;
  updated_at: string;
};

export type InvoiceItem = {
  /** Staff-only Mollie payments needing billing review (unbooked, chargeback, external refund). */
  mollie_issues?: InvoiceMollieIssue[];
  /** Days a release without a due date adds to the invoice date. */
  payment_term_days?: number;
  /** Money noted on the draft as received before the invoice. */
  payment_received?: { received_on: string; amount_gross: string | null; payment_method: string | null } | null;
  /** Service period set by staff (only `to`: «bis MM.YYYY»). */
  service_period?: { from: string | null; to: string } | null;
  currency?: string;
  id: string;
  invoice_scope?: InvoiceScope | string;
  quote_id: string | null;
  quote_number: string | null;
  order_id: string | null;
  order_number: string | null;
  /**
   * Counterparty invoices only: the order the invoice was earned on.
   * Internal (never printed, staff only); `order_id` stays empty.
   */
  related_order_id?: string | null;
  related_order_number?: string | null;
  related_order_patient_id?: string | null;
  related_order_patient_pid?: string | null;
  contract_id: string | null;
  patient_id: string | null;
  patient_name: string | null;
  patient_pid: string | null;
  recipient_provider_id?: string | null;
  recipient_provider_name?: string | null;
  recipient_provider_doctor_id?: string | null;
  recipient_provider_doctor_name?: string | null;
  recipient_entity_type?: RecipientEntityType | string | null;
  recipient_entity_id?: string | null;
  payer_vat_id?: string | null;
  payer_tax_number?: string | null;
  payer_buyer_reference?: string | null;
  recipient_language?: InvoiceDocumentLanguage | string | null;
  /** Assigned when the invoice is released; drafts have none. */
  invoice_number: string | null;
  invoice_type: InvoiceType | string;
  status: InvoiceStatus | string;
  display_status?: InvoiceDisplayStatus | string;
  /** List view: the active dunning block; detail: block state with history. */
  dunning_block?: InvoiceDunningBlockState | { reason: string; blocked_at: string | null } | null;
  storno_document?: InvoiceStornoDocument | null;
  issued_at: string;
  /** Set once the invoice was issued; drafts (also cancelled ones) have none. */
  released_at?: string | null;
  due_date: string | null;
  total_net: unknown;
  total_vat: unknown;
  total_gross: unknown;
  credited_amount?: unknown;
  adjusted_total_gross?: unknown;
  paid_amount: unknown;
  prepayment_applied_amount?: unknown;
  balance_due: unknown;
  /** Paid advance of the order not applied yet that would cover this invoice. */
  advance_credit_available?: unknown;
  /** Balance due net of `advance_credit_available`. */
  amount_to_pay?: unknown;
  /** The own open amount net of an unapplied paid advance of the order: what a reminder demands (credit on other invoices is not netted, 2026-11-12). */
  reminder_amount?: unknown;
  /** Credit balances on the recipient's other invoices: named next to a reminder, applied only by a credit transfer. */
  recipient_credit_available?: unknown;
  credit_balance?: unknown;
  refundable_cash_amount?: unknown;
  credit_transfers?: InvoiceCreditTransfer[];
  credit_transfer_targets?: InvoiceCreditTransferTarget[];
  paid_at: string | null;
  /** Customer remark printed on the invoice ("Hinweise"). */
  notes: string | null;
  /** Staff-only note (detail): never printed, never in the portal. */
  internal_note?: string | null;
  portal_visible?: boolean;
  hide_amounts_from_patient?: boolean;
  line_items_visible_to_patient?: boolean;
  pdf_visible_to_patient?: boolean;
  portal_visibility?: InvoicePortalVisibility;
  visibility_note?: string | null;
  payer?: InvoicePayer;
  recipient?: InvoiceRecipient | null;
  /** Drafts: what the release will check about the recipient. */
  release_checks?: InvoiceReleaseChecks | null;
  stored_document?: InvoiceStoredDocument | null;
  payer_relation_options?: PayerRelationOption[];
  created_at: string;
  updated_at: string;
  line_items?: InvoiceLineItem[];
  supporting_documents?: SupportingDocument[];
  available_prepayments?: InvoicePrepaymentOption[];
  prepayment_allocations?: InvoicePrepaymentAllocation[];
  creditable_lines?: InvoiceCreditableLine[];
  /**
   * The most a credit note may still take (QA D2-01): an advance not below
   * what was credited from it into a final invoice. Empty `creditable_lines`
   * with a positive limit: the invoice takes credits by amount (old line
   * snapshots without amounts).
   */
  credit_note_limit_gross?: unknown;
  /** Advance invoices: the released final invoice that settles it. */
  advance_settlement?: InvoiceAdvanceSettlement | null;
  payment_proofs?: InvoicePaymentProof[];
  /** Re-billed supplier costs this invoice bills (unbilled by a credit note below them). */
  supplier_cost_allocated_gross?: unknown;
  /** Issued advances: VAT categories with paid/open, and whether a payment split can still be set. */
  advance_categories?: { split_frozen: boolean; categories: AdvanceCategory[] } | null;
  /** Final-invoice drafts: the advance money the release will deduct, rests set off as payments included. */
  expected_prepayment_gross?: string | null;
  /** Released finals: paid advance rest the release set off as a payment (given back by the Storno). */
  release_advance_rest_gross?: string | null;
};

/** `GET /quotes/{id}/advance-preview`: the advance creation would make. */
export type PrepaymentAdvancePreview = {
  quote_id: string;
  billed_advances_gross: string;
  total_net: string;
  total_vat: string;
  total_gross: string;
  lines: { is_cost_passthrough: boolean; vat_rate: string; net: string; vat: string; gross: string }[];
};

/** One VAT category of an issued advance with what is paid and open in it. */
export type AdvanceCategory = {
  kind: "taxed" | "zero_rated" | "passthrough";
  vat_rate: string;
  gross: string;
  paid_gross: string;
  open_gross: string;
};

export type InvoiceListResponse = {
  items: InvoiceItem[];
  page: number;
  per_page: number;
  total: number;
  total_pages: number;
};

export type DunningEvent = {
  id: string;
  invoice_id: string;
  level: "first" | "second" | "collections" | string;
  note: string | null;
  due_date_snapshot: string | null;
  /** New payment deadline the letter sets. */
  payment_due_date?: string | null;
  /** The stored letter (Zahlungserinnerung, 1. or 2. Mahnung). */
  letter?: { file_name: string; generated_at: string | null } | null;
  balance_due: unknown;
  sent_at: string;
  created_at: string;
  /** Sent by the automatic run: no author, the UI words the note (QA D2-12). */
  automatic?: boolean;
  created_by_name?: string | null;
  created_by_role?: string | null;
};

export type AccountingEntry = {
  id: string;
  entry_date: string;
  direction: string;
  category: string;
  description: string;
  amount_net: string;
  amount_vat: string;
  amount_gross: string;
  currency: string;
  invoice_id?: string | null;
  external_invoice_id?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  order_id?: string | null;
  patient_id?: string | null;
  invoice_number?: string | null;
  external_invoice_number?: string | null;
  order_number?: string | null;
  patient_pid?: string | null;
  patient_name?: string | null;
  /** Payment method of the booked receipt/refund ("credit_transfer": moved credit). */
  payment_method?: string | null;
  /** False for a credit transfer between two invoices: no money moved (QA D3-05). */
  cash_effective?: boolean;
};

export type AccountingLedgerPayload = {
  currency?: string;
  available_currencies?: string[];
  year: number;
  summary: {
    income_gross: string;
    expense_gross: string;
    net_surplus: string;
    service_revenue_gross: string;
    cost_passthrough_revenue_gross: string;
    provider_expense_gross: string;
  };
  monthly: Array<{
    period: string;
    income_gross: string;
    expense_gross: string;
    net_surplus: string;
  }>;
  entries: AccountingEntry[];
};

export type AccountingMonthlyItem = AccountingLedgerPayload["monthly"][number];

export type PatientOption = {
  id: string;
  patient_id: string;
  first_name?: string;
  last_name?: string;
};

export type OrderOption = {
  id: string;
  order_number: string;
  patient_id: string;
  patient_name: string;
  patient_pid: string;
  /** The deadline of the required prepayment, set in the wizard. */
  prepayment_due_at?: string | null;
};

/**
 * A draft invoice that is not released yet: the quote lines it bills stay
 * reserved until it is released or deleted.
 */
export type QuoteDraftInvoice = {
  id: string;
  invoice_type: string;
  /** Indexes of the quote lines the draft bills. */
  line_indexes?: number[];
};

export type QuoteOption = {
  currency?: string;
  id: string;
  order_id: string;
  order_number: string;
  patient_id: string;
  patient_name: string;
  patient_pid: string;
  quote_number: string;
  status?: string;
  active_invoice_types?: string[];
  /** Unreleased drafts that reserve quantities of this quote's lines. */
  draft_invoices?: QuoteDraftInvoice[];
  /** An active final invoice of the quote carries a credit note. */
  final_invoice_credited?: boolean;
  /** Delivered services of the order no line of this quote bills. */
  services_outside_quote?: string[];
  /** The same, unbilled, with their terms: a final invoice proposes them. */
  delivered_services_outside_quote?: DeliveredOrderService[];
  /** Approved package overage a settlement invoice adds to the quote lines. */
  open_package_overage_net?: string;
  open_package_overage_gross?: string;
  /** What released advances still ask for and nobody paid. */
  open_advance_rest?: string;
  /** The order's required prepayment: the default amount of an advance invoice. */
  order_prepayment_amount?: string | null;
  order_prepayment_required?: boolean;
  /** What the order's active advances already bill. */
  order_advances_billed?: string;
  /** A raised prepayment cannot be billed on this quote as a further advance. */
  supplementary_advance_blocked?: boolean;
  /** The order's planned period: first and last appointment, else its start and end. */
  order_period_from?: string | null;
  order_period_to?: string | null;
  /** The programme set on the order (start and end), not its visits. */
  order_programme_from?: string | null;
  order_programme_to?: string | null;
  /** The order's first and last visit not cancelled. */
  order_visits_from?: string | null;
  order_visits_to?: string | null;
  /** Days a release without a due date adds to the invoice date. */
  payment_term_days?: number;
  total_gross: unknown;
  line_items: InvoiceLineItem[];
};

export type Filters = {
  search: string;
  scope: "" | InvoiceScope;
  patientId: string;
  orderId: string;
  quoteId: string;
  status: string;
  invoiceType: string;
};

/** What an advance invoice bills: the order's required prepayment or selected positions. */
export type AdvanceBasis = "prepayment" | "positions";

export type CreateForm = {
  advanceBasis: AdvanceBasis;
  quoteId: string;
  invoiceType: InvoiceType;
  dueDate: string;
  /** Customer remark, printed on the invoice. */
  notes: string;
  /** Staff-only note, never printed. */
  internalNote: string;
  selectedLineIndexes: number[];
  lineQuantities: Record<string, string>;
  /** Remarks typed for selected positions, by quote line index. */
  lineComments: Record<string, string>;
  /** Money that arrived before the invoice (Billing/CEO). */
  receivedPayment: ReceivedPaymentForm;
  /** The service period typed by staff; null = the order's planned one. */
  servicePeriod: ServicePeriodForm | null;
  /** Final invoice: quantities of delivered services outside the quote, by order service id. */
  orderServiceQuantities?: Record<string, string>;
  /** Final invoice: remarks printed on the services outside the quote, by order service id. */
  orderServiceComments?: Record<string, string>;
  /** Interim: what happens to the rest of a service billed in part, by order service id (owner 2026-12-03). */
  orderServiceRemainders?: Record<string, InterimServiceRemainder>;
};

/** The rest of a service an interim bills in part: stays open, or recorded as not billed. */
export type InterimServiceRemainder = "open" | "not_billable";

export type StatusForm = {
  status: InvoiceStatus;
  dueDate: string;
  notes: string;
  /** Storno reason (cancelling a released invoice) or dunning block reason
   * (overdue back to sent). */
  reason: string;
};

export type DunningForm = {
  note: string;
};

export type VisibilityForm = {
  portalVisible: boolean;
  hideAmountsFromPatient: boolean;
  lineItemsVisibleToPatient: boolean;
  pdfVisibleToPatient: boolean;
  visibilityNote: string;
};

export type PayerForm = {
  payerPatientRelationId: string;
  /** Patient number of a payer who is another patient record. */
  payerPatientPid: string;
  recipientProviderId?: string;
  recipientProviderDoctorId?: string;
  recipientEntityType?: string;
  recipientEntityId?: string;
  payerRole: PayerRole | "";
  contactName: string;
  /** The contact is an organisation (box "Организация"; sanctions screening). */
  isOrganisation: boolean;
  /** Staff set the box themselves (or it was stored); a typed name no longer changes it. */
  organisationTouched: boolean;
  contactEmail: string;
  contactPhone: string;
  contactRelationship: string;
  addressSupplement: string;
  addressStreet: string;
  addressZip: string;
  addressCity: string;
  addressCountry: string;
  vatId?: string;
  taxNumber?: string;
  buyerReference?: string;
  notes: string;
};

export type InvoicesPermissions = {
  canView: boolean;
  canCreate: boolean;
  canManage: boolean;
  canAccounting: boolean;
  /** Set the payer of a draft invoice (`invoices.payer`). */
  canEditPayer: boolean;
};
