import {
  berlinLocalInputToIso,
  formatAppDate,
  formatAppDateTime,
  isoToBerlinLocalInput,
} from "@/lib/app-time-zone";
import { ApiRequestError, isLocalizedApiError } from "@/lib/api";
import {
  formatMoneyAmount,
  moneyLineAmounts,
  roundCents,
  type MoneyLineAmounts,
} from "@/lib/money";
import { hasCapability, type Actor, type CapabilityHolder } from "@/lib/permissions";

import { blankOrderPrepaymentTerms } from "./order-prepayment";
import { blankPartnerCostAmounts } from "./partner-cost-amounts";
import type {
  CreateOrderFormState,
  ExternalInvoiceFormState,
  ExternalInvoiceStatus,
  Leistung,
  LeistungFormState,
  OrderExecutionFlow,
  OrderExecutionFormState,
  OrderFollowupFlow,
  OrderFollowupFormState,
  OrderPhase,
  OrderPlanningFormState,
  OrderPlanningPreparation,
  OrderProcessGateFormState,
  OrderProcessGates,
  OrderReadScope,
  OrdersFilters,
  OrdersPermissions,
  OrderStatus,
  PatientOption,
  WorkflowChecklistFormState,
} from "./types";
import {
  formatUnknownValue,
  getLang,
  t as translateCatalog,
  uiText,
  type Translations,
  useLanguageBound,
} from "@/lib/i18n";

type UnknownValueTranslations = Pick<
  Translations,
  "common_unknown" | "common_unknown_value"
>;

function unknownValueLabel(
  value: string,
  translations?: UnknownValueTranslations,
) {
  return formatUnknownValue(value, translations ?? translateCatalog(getLang()));
}

export const ORDER_PHASES: OrderPhase[] = [
  "discovery",
  "intake",
  "execution",
  "closure",
  "followup",
];

export const ORDER_STATUSES: OrderStatus[] = [
  "active",
  "paused",
  "completed",
  "cancelled",
];

export const EXTERNAL_INVOICE_STATUSES: ExternalInvoiceStatus[] = [
  "expected",
  "received",
  "approved",
  "paid",
  "overdue",
  "cancelled",
];

/**
 * Next statuses the order page offers. Approving and recording a payment are
 * finance decisions (CEO, billing): without them only receipt and
 * cancellation remain, as the server enforces.
 */
export function externalInvoiceStatusTransitions(
  current: ExternalInvoiceStatus,
  canDecidePayment = true,
): ExternalInvoiceStatus[] {
  const next = ((): ExternalInvoiceStatus[] => {
    switch (current) {
      case "expected":
        return ["received", "cancelled"];
      case "received":
        return ["approved", "cancelled"];
      case "approved":
      case "overdue":
        return ["paid", "cancelled"];
      case "paid":
      case "cancelled":
        return [];
    }
  })();
  return canDecidePayment ? next : next.filter((status) => !isExternalInvoicePaymentDecision(status));
}

export function isExternalInvoicePaymentDecision(status: ExternalInvoiceStatus) {
  return status === "approved" || status === "paid" || status === "overdue";
}

/**
 * Statuses a new supplier invoice may start in for this actor. Never
 * approved or overdue: approval is its own step (owner 2026-12-09, QA T5-40).
 */
export function externalInvoiceCreateStatuses(canDecidePayment: boolean): ExternalInvoiceStatus[] {
  return EXTERNAL_INVOICE_STATUSES.filter((status) => status !== "approved" && status !== "overdue"
    && (canDecidePayment || !isExternalInvoicePaymentDecision(status)));
}

export const DEFAULT_FILTERS: OrdersFilters = {
  search: "",
  phase: "",
  status: "",
  patientId: "",
  providerId: "",
  providerTaxonomyNodeId: "",
  doctorId: "",
};

export function orderPermissions(actor?: Actor): OrdersPermissions {
  const canEdit = hasCapability(actor, "orders.edit");
  return {
    canViewPage: hasCapability(actor, "orders.view"),
    canCreate: canEdit,
    canManagePhase: canEdit,
    canAddLeistung: canEdit,
    canApproveLeistung: canEdit,
    canCancelLeistung: canEdit || hasCapability(actor, "invoices.finance"),
    // Provider (external) invoices: the order owner or finance.
    canManageExternalInvoices: canEdit || hasCapability(actor, "invoices.finance"),
    canDecideExternalInvoicePayment: hasCapability(actor, "invoices.finance"),
    canManageEconomics: hasCapability(actor, "orders.economics"),
    canManagePartnerCosts:
      hasCapability(actor, "orders.economics") && hasCapability(actor, "invoices.finance"),
    readsOnlyOrderPart: readsOnlyOrderPart(actor),
  };
}

/**
 * Whether the signed-in user may press «Завершить» on an order checklist item.
 * Mirrors `complete_order_workflow_item` (workflow_checklists.rs): the CEO and
 * the patient manager complete any item, billing only an item assigned to them;
 * every other role (the read-only CEO assistant, QA F-C10) gets a 403, so the
 * control is not offered.
 */
export function canCompleteOrderChecklistItem(
  actor: (CapabilityHolder & { id?: string }) | null | undefined,
  item: { owner_user_id: string | null },
) {
  if (!actor) return false;
  if (actor.role === "ceo" || actor.role === "patient_manager") return true;
  return (
    actor.role === "billing" &&
    Boolean(actor.id) &&
    item.owner_user_id === actor.id
  );
}

/**
 * The text shown when an order checklist change fails: a translated server
 * error stays, a refusal for the role reads `forbidden`, anything else the
 * translated `fallback` — never the raw English server message (QA F-C10).
 */
export function workflowChecklistErrorText(
  error: unknown,
  texts: { fallback: string; forbidden: string },
): string {
  if (isLocalizedApiError(error)) return error.message;
  if (error instanceof ApiRequestError && (error.status === 401 || error.status === 403)) {
    return texts.forbidden;
  }
  return texts.fallback;
}

/**
 * `orders.view` without any commercial capability: the concierge and the
 * interpreter team lead read a projection of their part of an order.
 */
export function readsOnlyOrderPart(actor?: Actor) {
  return (
    hasCapability(actor, "orders.view") &&
    !hasCapability(actor, "orders.edit") &&
    !hasCapability(actor, "orders.economics") &&
    !hasCapability(actor, "invoices.view")
  );
}

/** Whether an order payload is a partial projection (see `readsOnlyOrderPart`). */
export function isPartialOrderRead(detail: { read_scope?: OrderReadScope } | null | undefined) {
  return Boolean(detail?.read_scope && detail.read_scope !== "full");
}

export function blankCreateOrderForm(): CreateOrderFormState {
  return {
    patientId: "",
    needsDescription: "",
    date_from: "",
    date_to: "",
    prepayment: blankOrderPrepaymentTerms(),
  };
}

/**
 * The planned / estimate services of an order («Услуги и сметы»): basket
 * actuals (`basket_item === true`) are delivered billing records managed in
 * «Корзина» and must not duplicate into the estimate list or inflate its total.
 */
export function estimateServices(leistungen: readonly Leistung[] | undefined): Leistung[] {
  return (leistungen ?? []).filter((line) => !line.basket_item);
}

/**
 * The tariff the order already has for a catalogue service (owner 2026-11-18):
 * the price version, price, VAT and discount of its first line that is not
 * cancelled. A later line of the same service takes it, not the catalogue's
 * current price. `null` when the order has no line of the service.
 */
export function orderServiceTariff(
  leistungen: readonly Leistung[] | undefined,
  agencyServiceId: string,
): {
  priceVersionId: string;
  unitPrice: string;
  vatRate: string;
  discountPercent: string;
  taxProfileId: string;
} | null {
  const line = (leistungen ?? []).find((item) => (
    item.agency_service_id === agencyServiceId
    && item.status !== "cancelled"
    && item.is_cost_passthrough !== true
  ));
  if (!line) return null;
  const discount = Number(line.discount_percent ?? 0);
  return {
    priceVersionId: line.agency_service_price_version_id ?? "",
    unitPrice: String(line.unit_price_snapshot ?? line.unit_price ?? ""),
    vatRate: String(line.vat_rate_snapshot ?? line.vat_rate ?? "0"),
    discountPercent: Number.isFinite(discount) && discount > 0 ? String(discount) : "",
    taxProfileId: line.tax_profile_id ?? "",
  };
}

/**
 * The order lines a supplier invoice can be linked to («Связанная услуга»):
 * pass-through costs and a provider's line with a planned partner cost — a
 * clinic bills those. GMED's own services (also «Organisation der Behandlung»
 * or a hand-typed line with a doctor) are never on a supplier invoice
 * (QA 2026-11-19, QA3 C S3-5). The line already linked stays.
 */
export function supplierInvoiceServiceOptions(
  leistungen: readonly Leistung[] | undefined,
  linkedId?: string | null,
): Leistung[] {
  return (leistungen ?? []).filter((line) => (
    line.id === linkedId
    || (line.status !== "cancelled"
      && (line.is_cost_passthrough
        || (Boolean(line.provider_id) && Number(line.planned_partner_cost_gross ?? 0) > 0)))
  ));
}

/**
 * A supplier invoice of an order with pass-through lines names the order
 * service it pays (owner 2026-11-30); the server refuses it without one
 * (422 `external_invoice_service_required`).
 */
export function supplierInvoiceServiceRequired(leistungen: readonly Leistung[] | undefined): boolean {
  return (leistungen ?? []).some((line) => line.is_cost_passthrough && line.status !== "cancelled");
}

/**
 * The text of a supplier invoice change the server refused because the
 * order service would be removed or stay missing (owner 2026-11-30);
 * `null` for any other error.
 */
export function supplierInvoiceServiceRequiredText(error: unknown, lang: string): string | null {
  if (!(error instanceof ApiRequestError) || error.code !== "external_invoice_service_required") return null;
  return lang === "de"
    ? "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt."
    : "Выберите услугу заказа, которую оплачивает этот счёт.";
}

/** A tax profile an order position can carry (`GET /tax-profiles`). */
export type PositionTaxProfile = {
  id: string;
  profile_key: string;
  name: string;
  vat_rate: string | number;
  vat_category: string;
  is_active: boolean;
};

/**
 * The service form after «транзит» is ticked or cleared (owner 2026-11-19):
 * a pass-through cost carries «Durchlaufender Posten 0 %», billed at 0 %;
 * clearing it leaves the profile to staff or the server's default.
 */
export function withCostPassthrough(
  form: LeistungFormState,
  checked: boolean,
  profiles: readonly PositionTaxProfile[],
): LeistungFormState {
  const passThrough = profiles.find((profile) => profile.vat_category === "pass_through" && profile.is_active);
  if (checked) {
    return { ...form, isCostPassthrough: true, discountPercent: "", taxProfileId: passThrough?.id ?? "", vatRate: "0" };
  }
  const keepProfile = form.taxProfileId !== "" && form.taxProfileId !== passThrough?.id;
  return { ...form, isCostPassthrough: false, externalDocumentId: "", taxProfileId: keepProfile ? form.taxProfileId : "" };
}

/** The form with a tax profile picked: its rate is the position's VAT. */
export function withTaxProfile(
  form: LeistungFormState,
  profileId: string,
  profiles: readonly PositionTaxProfile[],
): LeistungFormState {
  const profile = profiles.find((item) => item.id === profileId);
  if (!profile) return { ...form, taxProfileId: "" };
  return { ...form, taxProfileId: profile.id, vatRate: String(Number(profile.vat_rate)) };
}

export function blankLeistungForm(): LeistungFormState {
  return {
    agencyServiceId: "",
    agencyServicePriceVersionId: "",
    description: "",
    quantity: "1",
    unitPrice: "",
    currency: "EUR",
    vatRate: "19",
    discountPercent: "",
    plannedPartnerCost: blankPartnerCostAmounts(),
    providerId: "",
    doctorId: "",
    externalDocumentId: "",
    notes: "",
    isCostPassthrough: false,
    taxProfileId: "",
  };
}

export function blankExternalInvoiceForm(): ExternalInvoiceFormState {
  return {
    providerId: "",
    orderLeistungId: "",
    externalInvoiceNumber: "",
    invoiceDate: "",
    dueDate: "",
    amountNet: "",
    amountVat: "",
    amountGross: "",
    currency: "EUR",
    status: "expected",
    paidBy: "unpaid",
    serviceDelivered: false,
    notes: "",
  };
}

export function blankWorkflowChecklistForm(): WorkflowChecklistFormState {
  return {
    itemText: "",
    ownerUserId: "",
    priority: "normal",
    dueDate: "",
  };
}

export function blankOrderProcessGateForm(): OrderProcessGateFormState {
  return {
    debtStatus: "review_required",
    debtNote: "",
    debtOwnerUserId: "",
    debtNextReviewAt: "",
    debtLastContactAt: "",
    debtResolutionNote: "",
    packageCoverageStatus: "unknown",
    packageCoverageNote: "",
  };
}

export function blankOrderPlanningForm(): OrderPlanningFormState {
  return {
    treatmentPlanStatus: "draft",
    treatmentPlanNote: "",
    medicalRequired: true,
    nonMedicalRequired: false,
    interpreterRequired: false,
    preparationDocumentsStatus: "pending",
    interpreterBriefingStatus: "not_needed",
  };
}

export function blankOrderExecutionForm(): OrderExecutionFormState {
  return {
    arrivalStatus: "pending",
    medicalExecutionStatus: "pending",
    nonMedicalExecutionStatus: "not_required",
    interpreterServiceStatus: "not_required",
    issueStatus: "not_required",
    deviationNote: "",
    executionSummary: "",
  };
}

export function blankOrderFollowupForm(): OrderFollowupFormState {
  return {
    doctorFollowupStatus: "not_required",
    followup1wStatus: "pending",
    followup1mStatus: "pending",
    followup6mStatus: "pending",
    followup1wDate: "",
    followup1mDate: "",
    followup6mDate: "",
    packageEndDate: "",
    packageEndStatus: "not_required",
    resultsHandoffStatus: "pending",
    followupSummary: "",
  };
}

export function orderProcessGatesToForm(
  processGates?: OrderProcessGates | null,
): OrderProcessGateFormState {
  if (!processGates) return blankOrderProcessGateForm();
  return {
    debtStatus: processGates.debt_management?.status ?? "review_required",
    debtNote: processGates.debt_management?.note ?? "",
    debtOwnerUserId: processGates.debt_management?.owner_user_id ?? "",
    debtNextReviewAt: toDateTimeInputValue(
      processGates.debt_management?.next_review_at,
    ),
    debtLastContactAt: toDateTimeInputValue(
      processGates.debt_management?.last_contact_at,
    ),
    debtResolutionNote: processGates.debt_management?.resolution_note ?? "",
    packageCoverageStatus: processGates.package_coverage_status,
    packageCoverageNote: processGates.package_coverage_note ?? "",
  };
}

export function orderPlanningToForm(
  planning?: OrderPlanningPreparation | null,
): OrderPlanningFormState {
  if (!planning) return blankOrderPlanningForm();
  return {
    treatmentPlanStatus: planning.treatment_plan_status,
    treatmentPlanNote: planning.treatment_plan_note ?? "",
    medicalRequired: planning.medical_required ?? true,
    nonMedicalRequired: planning.non_medical_required,
    interpreterRequired: planning.interpreter_required,
    preparationDocumentsStatus: planning.preparation_documents_status,
    interpreterBriefingStatus: planning.interpreter_briefing_status,
  };
}

export function orderExecutionToForm(
  execution?: OrderExecutionFlow | null,
): OrderExecutionFormState {
  if (!execution) return blankOrderExecutionForm();
  return {
    arrivalStatus: execution.arrival_status,
    medicalExecutionStatus: execution.medical_execution_status,
    nonMedicalExecutionStatus: execution.non_medical_execution_status,
    interpreterServiceStatus: execution.interpreter_service_status,
    issueStatus: execution.issue_status,
    deviationNote: execution.deviation_note ?? "",
    executionSummary: execution.execution_summary ?? "",
  };
}

export function orderFollowupToForm(
  followup?: OrderFollowupFlow | null,
): OrderFollowupFormState {
  if (!followup) return blankOrderFollowupForm();
  return {
    doctorFollowupStatus: followup.doctor_followup_status,
    followup1wStatus: followup.followup_1w_status,
    followup1mStatus: followup.followup_1m_status,
    followup6mStatus: followup.followup_6m_status,
    followup1wDate: followup.followup_1w_date ?? "",
    followup1mDate: followup.followup_1m_date ?? "",
    followup6mDate: followup.followup_6m_date ?? "",
    packageEndDate:
      followup.package_end_date ?? followup.suggested_package_end_date ?? "",
    packageEndStatus: followup.package_end_status,
    resultsHandoffStatus: followup.results_handoff_status,
    followupSummary: followup.followup_summary ?? "",
  };
}

export function workflowChecklistLabel(
  key: string,
  labels?: Partial<Record<OrderPhase | "custom", string>>,
  translations?: UnknownValueTranslations,
) {
  switch (key) {
    case "order_discovery":
      return labels?.discovery ?? uiText("orders_phase_discovery");
    case "order_intake":
      return labels?.intake ?? uiText("orders_phase_intake");
    case "order_execution":
      return labels?.execution ?? uiText("orders_phase_execution");
    case "order_closure":
      return labels?.closure ?? uiText("orders_phase_closure");
    case "order_followup":
      return labels?.followup ?? uiText("orders_phase_followup");
    case "order_custom":
      return labels?.custom ?? uiText("orders_phase_custom");
    default:
      return unknownValueLabel(key, translations);
  }
}

export function recheckMissingFieldLabel(
  field: string,
  labels?: Partial<Record<"primary_contact" | "country" | "language", string>>,
  translations?: UnknownValueTranslations,
) {
  switch (field) {
    case "primary_contact":
      return labels?.primary_contact ?? uiText("orders_recheck_primary_contact");
    case "country":
      return labels?.country ?? uiText("orders_recheck_country");
    case "language":
      return labels?.language ?? uiText("orders_recheck_preferred_language");
    default:
      return unknownValueLabel(field, translations);
  }
}

export function optString(value: string) {
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

// Dates in the order workspace read DD.MM.YYYY in every staff language
// (docs/architecture/patient-order-wizard-plan_ua.md). A calendar date
// ("2026-09-27") is never shifted through a time zone, and a date-only value
// stored as a UTC-midnight timestamp shows no time of day ("03:00").
const CALENDAR_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;
const UTC_MIDNIGHT = /^(\d{4})-(\d{2})-(\d{2})T00:00(?::00(?:\.0+)?)?(?:Z|[+-]00:?00)$/;

function calendarDateLabel(value: string): string | null {
  const match = CALENDAR_DATE.exec(value.trim()) ?? UTC_MIDNIGHT.exec(value.trim());
  return match ? `${match[3]}.${match[2]}.${match[1]}` : null;
}

/** DD.MM.YYYY of a calendar date or of a timestamp's Berlin date. */
export function formatDate(
  value: string | null | undefined,
  _locale = "de-DE",
  emptyLabel = translateCatalog(getLang()).common_not_set,
) {
  void _locale;
  if (!value) return emptyLabel;
  return calendarDateLabel(value) ?? (formatAppDate(value) || value);
}

export function numberFromUnknown(value: unknown) {
  if (typeof value === "number") return Number.isFinite(value) ? value : null;
  if (typeof value === "string") {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
}

export function formatNumber(value: unknown, locale = "de-DE") {
  const parsed = numberFromUnknown(value);
  if (parsed == null) {
    if (typeof value === "string") return value;
    return "0";
  }
  return parsed.toLocaleString(locale, {
    maximumFractionDigits: 2,
  });
}

export function formatCurrency(value: unknown, currency = "EUR", _locale = "de-DE") {
  void _locale;
  const parsed = numberFromUnknown(value);
  // Unparseable values still render in the unified money style, never "0 EUR".
  return formatMoneyAmount(parsed ?? 0, currency);
}

export function formatOptionalCurrency(
  value: unknown,
  currency = "EUR",
  locale = "de-DE",
  unavailableLabel = "—",
) {
  return numberFromUnknown(value) == null
    ? unavailableLabel
    : formatCurrency(value, currency, locale);
}

/**
 * "DD.MM.YYYY HH:mm" of a timestamp in Berlin time; a date-only value (a
 * calendar date or a UTC-midnight timestamp) shows the date alone.
 */
export function formatDateTime(
  value: string | null | undefined,
  _locale = "de-DE",
  emptyLabel = translateCatalog(getLang()).common_not_set,
) {
  void _locale;
  if (!value) return emptyLabel;
  return calendarDateLabel(value) ?? (formatAppDateTime(value) || value);
}

/** DD.MM.YYYY; the same rules as {@link formatDate}. */
export function formatDateOnly(
  value: string | null | undefined,
  locale = "de-DE",
  emptyLabel = translateCatalog(getLang()).common_not_set,
) {
  return formatDate(value, locale, emptyLabel);
}

function toDateTimeInputValue(value: string | null | undefined) {
  return isoToBerlinLocalInput(value);
}

/** A `datetime-local` value, read as Berlin time, as an API timestamp; null when empty or invalid. */
export function inputDateTimeToApiValue(value: string) {
  return berlinLocalInputToIso(value);
}

export function patientLabel(
  patient: PatientOption,
  fallback = translateCatalog(getLang()).orders_patient_fallback,
) {
  const name = [patient.first_name, patient.last_name]
    .filter(Boolean)
    .join(" ")
    .trim();
  return `${name || fallback} (${patient.patient_id})`;
}

export function nextPhase(current: string) {
  const index = ORDER_PHASES.indexOf(current as OrderPhase);
  if (index < 0 || index >= ORDER_PHASES.length - 1) return null;
  return ORDER_PHASES[index + 1];
}

/** Net total of the order's service lines; cancelled lines no longer count. */
export function sumLeistungTotals(items: Leistung[]) {
  return items.reduce((sum, item) => {
    if (item.status === "cancelled") return sum;
    return sum + leistungLineAmounts(item).net;
  }, 0);
}

/**
 * Net, VAT and gross of one order service line, rounded like quotes and
 * invoices (pass-through costs carry no VAT). The gross is what the line adds
 * to the order total.
 */
export function leistungLineAmounts(item: Leistung): MoneyLineAmounts {
  const quantity = numberFromUnknown(item.quantity) ?? 0;
  const unitPrice =
    numberFromUnknown(item.unit_price_snapshot) ?? numberFromUnknown(item.unit_price) ?? 0;
  const vatRate = item.is_cost_passthrough
    ? 0
    : numberFromUnknown(item.vat_rate_snapshot) ?? numberFromUnknown(item.vat_rate) ?? 0;
  const discount = item.is_cost_passthrough ? 0 : numberFromUnknown(item.discount_percent) ?? 0;
  return moneyLineAmounts(quantity, unitPrice, vatRate, discount);
}

/**
 * The VAT shown for an order service: the rate it is billed with. A
 * pass-through line (e.g. a hotel bought at 7 %) is re-billed at 0 %; its
 * purchase rate is named as information only ("0 % (закупка 7 %)").
 */
export function leistungVatLabel(item: Leistung, locale = "de-DE", lang = "ru") {
  const stored = numberFromUnknown(item.vat_rate_snapshot) ?? numberFromUnknown(item.vat_rate) ?? 0;
  if (!item.is_cost_passthrough) return `${formatNumber(stored, locale)} %`;
  if (stored === 0) return "0 %";
  const purchase = `${formatNumber(stored, locale)} %`;
  return lang === "de" ? `0 % (Einkauf ${purchase})` : `0 % (закупка ${purchase})`;
}

/** Delivered: marked delivered (or approved), also when invoiced afterwards. */
function leistungDelivered(item: Leistung) {
  return item.status === "delivered" || item.status === "approved" || Boolean(item.delivered_at);
}

/** Approved: approved, also when invoiced afterwards. */
function leistungApproved(item: Leistung) {
  return item.status === "approved" || Boolean(item.approved_at);
}

/**
 * Counters of the order services. Cancelled lines are left out of the totals
 * and counted separately. The counters read the same facts as each line
 * ("Оказано" / "Утверждено"): an invoiced service counts as delivered or
 * approved only when it was (QA D3-07: a service invoiced in advance is not
 * delivered); "awaiting approval" is delivered but not yet approved.
 */
export function summarizeLeistungMetrics(items: Leistung[]) {
  const active = items.filter((item) => item.status !== "cancelled");
  return {
    total: active.length,
    cancelled: items.length - active.length,
    delivered: active.filter(leistungDelivered).length,
    awaitingApproval: active.filter((item) => leistungDelivered(item) && !leistungApproved(item)).length,
    approved: active.filter(leistungApproved).length,
    net: roundCents(active.reduce((sum, item) => sum + leistungLineAmounts(item).net, 0)),
    gross: sumLeistungGross(items),
  };
}

/**
 * Gross total of the order services that are not cancelled — the order total
 * the server reports as `total_estimated` for an order with services.
 */
export function sumLeistungGross(items: Leistung[]) {
  return roundCents(
    items.reduce(
      (sum, item) => (item.status === "cancelled" ? sum : sum + leistungLineAmounts(item).gross),
      0,
    ),
  );
}

/**
 * The delivered part of the order total (QA T2-09): the lines the server's
 * `order_service_total_gross` counts (not cancelled, billed to the patient;
 * basket items only while the order has no such estimate line) that are
 * delivered. Pass all order services.
 */
export function sumDeliveredLeistungGross(items: readonly Leistung[] | undefined) {
  const counted = (items ?? []).filter(
    (item) => item.status !== "cancelled" && item.patient_billable !== false,
  );
  const hasEstimateLine = counted.some((item) => !item.basket_item);
  return roundCents(
    counted.reduce(
      (sum, item) =>
        (!hasEstimateLine || !item.basket_item) && leistungDelivered(item)
          ? sum + leistungLineAmounts(item).gross
          : sum,
      0,
    ),
  );
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useOrderLabels()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const ORDER_LANGUAGE_HELPERS = {
  recheckMissingFieldLabel,
  workflowChecklistLabel,
};

export function useOrderLabels() {
  return useLanguageBound(ORDER_LANGUAGE_HELPERS);
}
