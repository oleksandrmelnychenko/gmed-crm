import type { AppointmentVideoCallSummary } from "@/lib/video-call/api";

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
  share_id: string;
  channel: string | null;
  requires_confirmation: boolean;
  confirmed: boolean;
  confirmed_at: string | null;
  shared_at: string;
  created_at: string;
  updated_at: string;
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
  discount_percent?: string | number | null;
  discount_amount?: string | number | null;
  notes?: string | null;
  comment?: string | null;
};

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
  display_status?: string;
  has_storno_document?: boolean;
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
  advance_credit_available?: unknown;
  amount_to_pay?: unknown;
  credit_balance?: unknown;
  refundable_cash_amount?: unknown;
  paid_at: string | null;
  notes: string | null;
  created_at: string;
  updated_at: string;
  payment_proof_count?: number;
  last_payment_proof_at?: string | null;
  online_payment_available?: boolean;
  line_items?: PortalInvoiceLineItem[];
  portal_visibility?: InvoicePortalVisibility;
  third_party_payer?: boolean;
  third_party_payer_name?: string | null;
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
  paid_by?: "patient" | "third_party";
  paid_by_representative?: boolean;
  recipient_name?: string | null;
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
  credited_amount?: string | null;
  adjusted_amount_gross?: string | null;
  cash_paid?: string | null;
  prepayment_applied?: string | null;
  prepayment_allocated?: string | null;
  prepayment_available?: string | null;
  amount_due?: string | null;
  invoice_balance_due?: string | null;
  advance_credit?: string | null;
  credit_applied?: string | null;
  due_date?: string | null;
};

export type PortalStatementPayerGroup = {
  payer: string;
  items: PortalAccountStatementItem[];
  due: number;
  representative: boolean;
};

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
    credit_balance?: string;
    invoice_due: string;
    amount_to_pay?: string;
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
  source_doctor_title?: string | null;
  source_appointment_id: string | null;
  source_appointment_title: string | null;
  source_document_id: string | null;
  source_document_name: string | null;
  source_order_id: string | null;
  source_order_number: string | null;
  due_at: string | null;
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
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  all_day?: boolean;
  is_online?: boolean;
  video_call?: AppointmentVideoCallSummary | null;
  appointment_type: string;
  care_path_kind: string;
  status: string;
  location: string | null;
  category: string | null;
  provider_name: string | null;
  doctor_name: string | null;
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
  patient_note: string | null;
  patient_budget?: string | null;
  patient_visible_note: string | null;
  details_kind?: string | null;
  details?: Partial<Record<string, string | number>> | null;
  request_source: string;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
  can_cancel: boolean;
};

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
  decision_reason?: string | null;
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

export type PortalRequestDateProblem = "inverted" | "past";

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
