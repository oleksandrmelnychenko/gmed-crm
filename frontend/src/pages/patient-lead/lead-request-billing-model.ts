import type {
  BillingExtrasPatch,
  BillingPatch,
  InvoiceTo,
  LeadRequest,
  LeadRequestBilling,
  PaymentMethod,
  PaymentRouteBy,
} from "./lead-request-api";

export const INVOICE_TARGETS = ["self", "payer", "other"] as const satisfies readonly InvoiceTo[];

export const PAYMENT_METHODS = ["bank_transfer", "card", "cash"] as const satisfies readonly PaymentMethod[];

export const REMOVED_PAYMENT_METHODS = ["crypto", "other"] as const satisfies readonly PaymentMethod[];

const REMOVED_PAYMENT_METHOD_SET: ReadonlySet<string> = new Set(REMOVED_PAYMENT_METHODS);

export function isRemovedPaymentMethod(method: string): method is (typeof REMOVED_PAYMENT_METHODS)[number] {
  return REMOVED_PAYMENT_METHOD_SET.has(method);
}

export type BillingDraft = {
  invoice_to: string;
  invoice_name: string;
  invoice_address_supplement: string;
  invoice_street: string;
  invoice_zip: string;
  invoice_city: string;
  invoice_country: string;
  invoice_email: string;
  payment_method: string;
  payment_method_details: string;
  account_country: string;
  account_holder: string;
  bank_name: string;
  via_third_party: string;
  via_third_party_details: string;
};

export type BillingField = keyof BillingDraft;

export const BILLING_FIELDS: BillingField[] = [
  "invoice_to",
  "invoice_name",
  "invoice_address_supplement",
  "invoice_street",
  "invoice_zip",
  "invoice_city",
  "invoice_country",
  "invoice_email",
  "payment_method",
  "payment_method_details",
  "account_country",
  "account_holder",
  "bank_name",
  "via_third_party",
  "via_third_party_details",
];

const BILLING_FIELD_SET: ReadonlySet<string> = new Set(BILLING_FIELDS);

export const INVOICE_FIELDS: readonly BillingField[] = BILLING_FIELDS.slice(0, 8);

export const PAYMENT_ROUTE_FIELDS: readonly BillingField[] = BILLING_FIELDS.slice(8);
const PAYMENT_ROUTE_FIELD_SET: ReadonlySet<BillingField> = new Set(PAYMENT_ROUTE_FIELDS);

const INVOICE_ADDRESS_FIELDS: readonly BillingField[] = ["invoice_name", "invoice_address_supplement", "invoice_street", "invoice_zip", "invoice_city", "invoice_country"];
const INVOICE_ADDRESS_FIELD_SET: ReadonlySet<BillingField> = new Set(INVOICE_ADDRESS_FIELDS);

const ACCOUNT_FIELDS: readonly BillingField[] = ["account_country", "account_holder", "bank_name"];
const ACCOUNT_FIELD_SET: ReadonlySet<BillingField> = new Set(ACCOUNT_FIELDS);

const MULTILINE_FIELDS: ReadonlySet<BillingField> = new Set(["via_third_party_details"]);

export function asksPaymentRoute(routeBy: PaymentRouteBy): boolean {
  return routeBy !== "payer";
}

export function asksAccount(method: string): boolean {
  return method === "bank_transfer" || method === "card";
}

export function draftFromBilling(billing: LeadRequestBilling | null | undefined): BillingDraft {
  return {
    invoice_to: billing?.invoice_to ?? "",
    invoice_name: billing?.invoice_name ?? "",
    invoice_address_supplement: billing?.invoice_address_supplement ?? "",
    invoice_street: billing?.invoice_street ?? "",
    invoice_zip: billing?.invoice_zip ?? "",
    invoice_city: billing?.invoice_city ?? "",
    invoice_country: billing?.invoice_country ?? "",
    invoice_email: billing?.invoice_email ?? "",
    payment_method: billing?.payment_method ?? "",
    payment_method_details: billing?.payment_method_details ?? "",
    account_country: billing?.account_country ?? "",
    account_holder: billing?.account_holder ?? "",
    bank_name: billing?.bank_name ?? "",
    via_third_party: billing?.via_third_party == null ? "" : billing.via_third_party ? "yes" : "no",
    via_third_party_details: billing?.via_third_party_details ?? "",
  };
}

export type BillingContext = {
  routeBy: PaymentRouteBy;
  payerDeclared: boolean;
};

export function asksBillingField(field: BillingField, draft: BillingDraft, context: BillingContext): boolean {
  if (INVOICE_ADDRESS_FIELD_SET.has(field)) return draft.invoice_to === "other";
  if (field === "invoice_email") return draft.invoice_to === "self" || draft.invoice_to === "other";
  if (field === "invoice_to") return true;
  if (!asksPaymentRoute(context.routeBy)) return false;
  if (field === "payment_method_details") return draft.payment_method === "other";
  if (ACCOUNT_FIELD_SET.has(field)) return asksAccount(draft.payment_method);
  if (field === "via_third_party_details") return draft.via_third_party === "yes";
  return true;
}

export function requiresBillingField(field: BillingField, draft: BillingDraft, context: BillingContext): boolean {
  if (!asksBillingField(field, draft, context)) return false;
  if (field === "invoice_email" || field === "invoice_address_supplement") return false;
  if (field === "bank_name") return draft.payment_method === "bank_transfer";
  return true;
}

export function invoiceTargets(context: Pick<BillingContext, "payerDeclared">): InvoiceTo[] {
  return INVOICE_TARGETS.filter((target) => target !== "payer" || context.payerDeclared);
}

export function withInvoiceTo(draft: BillingDraft, target: string): BillingDraft {
  const next: BillingDraft = { ...draft, invoice_to: target };
  if (target !== "other") {
    for (const field of INVOICE_ADDRESS_FIELDS) next[field] = "";
  }
  if (target === "payer") next.invoice_email = "";
  return next;
}

export function withPaymentMethod(draft: BillingDraft, method: string, suggestion: string | null = null): BillingDraft {
  const next: BillingDraft = { ...draft, payment_method: method };
  if (method !== "other") next.payment_method_details = "";
  if (!asksAccount(method)) {
    for (const field of ACCOUNT_FIELDS) next[field] = "";
  } else if (!next.account_holder.trim() && suggestion?.trim()) {
    next.account_holder = suggestion.trim();
  }
  return next;
}

export function withViaThirdParty(draft: BillingDraft, answer: string): BillingDraft {
  return { ...draft, via_third_party: answer, via_third_party_details: answer === "yes" ? draft.via_third_party_details : "" };
}

export function billingValue(field: BillingField, draft: BillingDraft): string {
  const value = draft[field].trim();
  return MULTILINE_FIELDS.has(field) ? value : value.replace(/\s+/g, " ");
}

export type RejectedBilling = Partial<Record<BillingField, string>>;

export function billingPatch(
  saved: BillingDraft,
  draft: BillingDraft,
  routeBy: PaymentRouteBy,
  rejected: RejectedBilling = {},
): BillingPatch {
  const patch: BillingPatch = {};
  const includeRoute = asksPaymentRoute(routeBy);
  for (const field of BILLING_FIELDS) {
    if (!includeRoute && PAYMENT_ROUTE_FIELD_SET.has(field)) continue;
    const next = billingValue(field, draft);
    if (next === billingValue(field, saved)) continue;
    if (rejected[field] === next) continue;
    if (field === "via_third_party") patch[field] = next === "yes" ? true : next === "no" ? false : null;
    else patch[field] = next;
  }
  return patch;
}

export function withRejectedBilling(rejected: RejectedBilling, field: string, draft: BillingDraft): RejectedBilling | null {
  if (!BILLING_FIELD_SET.has(field)) return null;
  const key = field as BillingField;
  return { ...rejected, [key]: billingValue(key, draft) };
}

export function stillRejectedBilling(rejected: RejectedBilling, draft: BillingDraft): RejectedBilling {
  const next: RejectedBilling = {};
  for (const field of BILLING_FIELDS) {
    if (rejected[field] !== undefined && rejected[field] === billingValue(field, draft)) next[field] = rejected[field];
  }
  return next;
}

export function changedOnServer(saved: BillingDraft, incoming: BillingDraft): BillingField[] {
  return BILLING_FIELDS.filter((field) => incoming[field] !== saved[field]);
}

export function paymentRouteOf(draft: BillingDraft): Partial<BillingDraft> {
  const route: Partial<BillingDraft> = {};
  for (const field of PAYMENT_ROUTE_FIELDS) route[field] = draft[field];
  return route;
}

export function hasPaymentRoute(draft: BillingDraft): boolean {
  return PAYMENT_ROUTE_FIELDS.some((field) => draft[field].trim() !== "");
}

export function clearedOwnRoute(
  previous: BillingDraft,
  previousRouteBy: PaymentRouteBy,
  incoming: BillingDraft,
): Partial<BillingDraft> | null {
  if (!asksPaymentRoute(previousRouteBy) || !hasPaymentRoute(previous) || hasPaymentRoute(incoming)) return null;
  return paymentRouteOf(previous);
}

export function ownRouteToRestore(
  kept: { routeBy: PaymentRouteBy; route: Partial<BillingDraft> } | null | undefined,
  routeBy: PaymentRouteBy,
  incoming: BillingDraft,
): Partial<BillingDraft> | null {
  if (!kept || kept.routeBy !== routeBy || hasPaymentRoute(incoming)) return null;
  return kept.route;
}

export type BillingSubmitField = Exclude<BillingField, "invoice_email" | "invoice_address_supplement">;

export const BILLING_SUBMIT_FIELDS: BillingSubmitField[] = [
  "invoice_to",
  "invoice_name",
  "invoice_street",
  "invoice_zip",
  "invoice_city",
  "invoice_country",
  "payment_method",
  "payment_method_details",
  "account_country",
  "account_holder",
  "bank_name",
  "via_third_party",
  "via_third_party_details",
];

export function isBillingField(field: string): field is BillingField {
  return BILLING_FIELD_SET.has(field);
}

export const VIA_THIRD_PARTY_KINDS = ["person", "psp"] as const;

export type BillingExtrasField = "via_third_party_kind" | "expected_total_eur";

export const BILLING_EXTRAS_FIELDS: readonly BillingExtrasField[] = ["via_third_party_kind"];

export type BillingExtrasDraft = Record<BillingExtrasField, string>;

export function draftFromBillingExtras(
  billing: Pick<LeadRequestBilling, "via_third_party_kind" | "expected_total_eur"> | null | undefined,
): BillingExtrasDraft {
  const amount = billing?.expected_total_eur;
  return {
    via_third_party_kind: billing?.via_third_party_kind ?? "",
    expected_total_eur: amount == null || amount === "" ? "" : String(amount),
  };
}

export function parseEuroAmount(value: string): number | null | undefined {
  const compact = value.replace(/[\s€]/g, "").replace(/EUR$/i, "");
  if (!compact) return null;
  let normalized = compact;
  const comma = compact.lastIndexOf(",");
  const dot = compact.lastIndexOf(".");
  if (comma >= 0 && dot >= 0) {
    normalized = comma > dot ? compact.replace(/\./g, "").replace(",", ".") : compact.replace(/,/g, "");
  } else if (comma >= 0) {
    normalized = /^\d{1,3}(,\d{3})+$/.test(compact) ? compact.replace(/,/g, "") : compact.replace(",", ".");
  } else if (dot >= 0 && /^\d{1,3}(\.\d{3})+$/.test(compact)) {
    normalized = compact.replace(/\./g, "");
  }
  if (!/^\d+(\.\d{1,2})?$/.test(normalized)) return undefined;
  const amount = Number(normalized);
  return Number.isFinite(amount) ? amount : undefined;
}

export function billingExtrasValue(field: BillingExtrasField, draft: BillingExtrasDraft): string {
  if (field === "expected_total_eur") {
    const amount = parseEuroAmount(draft.expected_total_eur);
    return amount === undefined ? `invalid:${draft.expected_total_eur.trim()}` : amount === null ? "" : String(amount);
  }
  return draft[field].trim();
}

export function billingExtrasPatch(
  saved: BillingExtrasDraft,
  draft: BillingExtrasDraft,
  rejected: Partial<Record<BillingExtrasField, string>> = {},
): BillingExtrasPatch {
  const patch: BillingExtrasPatch = {};
  for (const field of BILLING_EXTRAS_FIELDS) {
    const next = billingExtrasValue(field, draft);
    if (next === billingExtrasValue(field, saved) || rejected[field] === next) continue;
    if (field === "expected_total_eur") {
      const amount = parseEuroAmount(draft.expected_total_eur);
      if (amount === undefined) continue;
      patch.expected_total_eur = amount;
    } else {
      patch.via_third_party_kind = next || null;
    }
  }
  return patch;
}

export function knowsBilling(request: Pick<LeadRequest, "billing">): request is Pick<LeadRequest, "billing"> & { billing: LeadRequestBilling } {
  return request.billing !== undefined;
}
