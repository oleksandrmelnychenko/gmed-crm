import type { ReceivedPaymentForm, ServicePeriodForm } from "./document-terms";
import type { InvoiceCreditTransfer, InvoiceCreditTransferTarget } from "./overpayment";

export type InvoiceType = "advance" | "interim" | "final";
export type InvoiceScope = "patient" | "counterparty";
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

export type InvoiceDisplayStatus = InvoiceStatus | "credited" | "advance_covered" | "advance_set_off";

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

export type InvoiceDunningBlockState = {
  active: InvoiceDunningBlockEntry | null;
  history: InvoiceDunningBlockEntry[];
};

export type InvoiceLineItem = {
  description: string;
  service_date?: string | null;
  service_date_to?: string | null;
  quantity: string;
  unit_price: string;
  vat_rate: string;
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
  notes?: string | null;
  comment?: string | null;
  source_order_leistung_id?: string | null;
  source_external_invoice_id?: string | null;
  quote_line_index?: number;
  quoted_quantity?: string;
  invoiced_quantity?: string;
  invoiced_net?: string;
  invoiced_gross?: string;
  remaining_quantity?: string;
  fully_invoiced?: boolean;
  unit?: string | null;
  delivery_basis?: "actual" | "estimate";
  final_quantity?: string;
  service_cancelled?: boolean;
  interim_blocked?: "estimated_outlays" | "pass_through_not_incurred" | "service_cancelled" | null;
  terms_outdated?: boolean;
  not_delivered_credit_quantity?: string;
  not_delivered_credit_net?: string;
  not_delivered_credit_gross?: string;
};

export type DeliveredOrderService = {
  order_leistung_id: string;
  service_date?: string | null;
  description: string;
  name: string;
  unit?: string | null;
  quantity: string;
  unit_price: string;
  discount_percent?: string | null;
  vat_rate: string;
  is_cost_passthrough: boolean;
  quote_line_index: number | null;
  service_date_to?: string | null;
  invoice_note?: string | null;
};

export type InvoicePrepaymentOption = {
  invoice_id: string;
  invoice_number: string;
  total_gross: unknown;
  paid_amount: unknown;
  allocated_amount: unknown;
  available_amount: unknown;
  recipient_name?: string | null;
  same_recipient?: boolean;
};

export type InvoiceAdvanceSettlement = {
  final_invoice_id: string;
  final_invoice_number: string;
  final_balance_due: unknown;
  applied_amount: unknown;
  other_applied_amount?: unknown;
  open_rest: unknown;
  unpaid_rest: unknown;
};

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
  payer_name?: string | null;
  created_by?: string;
  created_by_name?: string;
  created_by_role?: string;
  created_at: string;
  category_split?: { kind: string; vat_rate: string; amount_gross: string }[] | null;
};

export type InvoicePaymentHistoryResponse = {
  items: InvoicePaymentTransaction[];
};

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
  credit_mode?: "lines" | "vat_rate" | "legacy_pro_rata";
  line_items?: InvoiceCreditNoteLine[] | null;
  vat_breakdown?: InvoiceCreditNoteVatRate[] | null;
  pdf_available?: boolean;
  created_by_name?: string;
  created_at: string;
};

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
  patient_id?: string | null;
  patient_name?: string | null;
  patient_pid?: string | null;
  provider_id?: string | null;
  provider_name?: string | null;
  provider_doctor_id?: string | null;
  provider_doctor_name?: string | null;
  entity_type?: RecipientEntityType | string | null;
  entity_id?: string | null;
  role?: PayerRole | null;
  patient_relation_id?: string | null;
  contact_name?: string | null;
  order_contact_name?: string | null;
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

export type InvoiceRecipient = {
  name: string;
  address_supplement?: string | null;
  street?: string | null;
  zip?: string | null;
  city?: string | null;
  country?: string | null;
  is_payer: boolean;
  has_postal_address: boolean;
  has_complete_address?: boolean;
  missing_address_parts?: string[];
  email?: string | null;
  kind?: "patient" | "relation" | "payer_patient" | "provider" | "provider_doctor" | "contact" | string;
  frozen?: boolean;
  service_recipient_name?: string | null;
  vat_id?: string | null;
  tax_number?: string | null;
  buyer_reference?: string | null;
  provider_id?: string | null;
  provider_doctor_id?: string | null;
  entity_type?: RecipientEntityType | string | null;
  entity_id?: string | null;
};

export type PayerRole = "contracting_party" | "cost_bearer" | "invoice_address";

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
  advances?: InvoiceMismatchedAdvance[];
  scope?: "all" | "some" | string;
  invoice_address_not_party?: boolean;
  contracting_party_name?: string | null;
};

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

export type InvoiceStoredDocument = {
  file_name: string;
  sha256: string;
  generation_trigger: "release" | "first_download" | string;
  generated_at: string;
};

export type PayerRelationOption = {
  id: string;
  related_name: string;
  relation_type: string;
  related_patient_pid?: string | null;
  related_patient_name?: string | null;
  has_address: boolean;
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
  mollie_issues?: InvoiceMollieIssue[];
  payment_term_days?: number;
  payment_received?: { received_on: string; amount_gross: string | null; payment_method: string | null } | null;
  service_period?: { from: string | null; to: string } | null;
  currency?: string;
  id: string;
  invoice_scope?: InvoiceScope | string;
  quote_id: string | null;
  quote_number: string | null;
  order_id: string | null;
  order_number: string | null;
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
  invoice_number: string | null;
  invoice_type: InvoiceType | string;
  status: InvoiceStatus | string;
  display_status?: InvoiceDisplayStatus | string;
  dunning_block?: InvoiceDunningBlockState | { reason: string; blocked_at: string | null } | null;
  storno_document?: InvoiceStornoDocument | null;
  issued_at: string;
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
  advance_credit_available?: unknown;
  amount_to_pay?: unknown;
  reminder_amount?: unknown;
  recipient_credit_available?: unknown;
  credit_balance?: unknown;
  refundable_cash_amount?: unknown;
  credit_transfers?: InvoiceCreditTransfer[];
  credit_transfer_targets?: InvoiceCreditTransferTarget[];
  paid_at: string | null;
  notes: string | null;
  internal_note?: string | null;
  portal_visible?: boolean;
  hide_amounts_from_patient?: boolean;
  line_items_visible_to_patient?: boolean;
  pdf_visible_to_patient?: boolean;
  portal_visibility?: InvoicePortalVisibility;
  visibility_note?: string | null;
  payer?: InvoicePayer;
  recipient?: InvoiceRecipient | null;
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
  credit_note_limit_gross?: unknown;
  advance_settlement?: InvoiceAdvanceSettlement | null;
  payment_proofs?: InvoicePaymentProof[];
  supplier_cost_allocated_gross?: unknown;
  advance_categories?: { split_frozen: boolean; categories: AdvanceCategory[] } | null;
  expected_prepayment_gross?: string | null;
  release_advance_rest_gross?: string | null;
};

export type PrepaymentAdvancePreview = {
  quote_id: string;
  billed_advances_gross: string;
  total_net: string;
  total_vat: string;
  total_gross: string;
  lines: { is_cost_passthrough: boolean; vat_rate: string; net: string; vat: string; gross: string }[];
};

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
  payment_due_date?: string | null;
  letter?: { file_name: string; generated_at: string | null } | null;
  balance_due: unknown;
  sent_at: string;
  created_at: string;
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
  payment_method?: string | null;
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
  prepayment_due_at?: string | null;
};

export type QuoteDraftInvoice = {
  id: string;
  invoice_type: string;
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
  draft_invoices?: QuoteDraftInvoice[];
  final_invoice_credited?: boolean;
  services_outside_quote?: string[];
  delivered_services_outside_quote?: DeliveredOrderService[];
  open_package_overage_net?: string;
  open_package_overage_gross?: string;
  open_advance_rest?: string;
  order_prepayment_amount?: string | null;
  order_prepayment_required?: boolean;
  order_advances_billed?: string;
  supplementary_advance_blocked?: boolean;
  order_period_from?: string | null;
  order_period_to?: string | null;
  order_programme_from?: string | null;
  order_programme_to?: string | null;
  order_visits_from?: string | null;
  order_visits_to?: string | null;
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

export type AdvanceBasis = "prepayment" | "positions";

export type CreateForm = {
  advanceBasis: AdvanceBasis;
  quoteId: string;
  invoiceType: InvoiceType;
  dueDate: string;
  notes: string;
  internalNote: string;
  selectedLineIndexes: number[];
  lineQuantities: Record<string, string>;
  lineComments: Record<string, string>;
  receivedPayment: ReceivedPaymentForm;
  servicePeriod: ServicePeriodForm | null;
  orderServiceQuantities?: Record<string, string>;
  orderServiceComments?: Record<string, string>;
  orderServiceRemainders?: Record<string, InterimServiceRemainder>;
};

export type InterimServiceRemainder = "open" | "not_billable";

export type StatusForm = {
  status: InvoiceStatus;
  dueDate: string;
  notes: string;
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
  payerPatientPid: string;
  recipientProviderId?: string;
  recipientProviderDoctorId?: string;
  recipientEntityType?: string;
  recipientEntityId?: string;
  payerRole: PayerRole | "";
  contactName: string;
  isOrganisation: boolean;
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
  canEditPayer: boolean;
};
