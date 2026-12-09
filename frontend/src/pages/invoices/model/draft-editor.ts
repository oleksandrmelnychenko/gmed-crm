/**
 * The editor of a draft invoice (owner 2026-11-14): due date and printed
 * remark always; the lines when the draft was made from quote positions
 * (quantities within what the quote still has open, the draft's own
 * quantities included); the split of a prepayment advance over the quote's
 * VAT groups (own services first by default, or by hand). The server
 * (`PUT /invoices/{id}/draft`) checks everything again.
 */

import { moneyFinalLinePartAmounts, moneyLineAmounts, moneyLinePartAmounts, normalizeMoneyInput, parseMoneyInput, roundCents, sameCents, toCents } from "@/lib/money";
import { taxProfileLabel } from "@/lib/tax-profile-label";
import { netForGross } from "./invoice-model";
import type { TaxProfileOption } from "./types";

import {
  receivedPaymentFormFrom,
  receivedPaymentPayload,
  samePeriod,
  sameReceivedPayment,
  servicePeriodPayload,
  type ReceivedPaymentForm,
  type ReceivedPaymentPayload,
  type ServicePeriodForm,
  type ServicePeriodPayload,
} from "./document-terms";

export type DraftEditorQuoteLine = {
  line_index: number;
  description: string;
  unit: string | null;
  unit_price: string | null;
  vat_rate: string | null;
  /** Discount in percent of the quote line (owner 2026-11-18). */
  discount_percent?: string | null;
  is_cost_passthrough: boolean;
  quoted_quantity: string;
  open_quantity: string;
  /** What other invoices bill of the line already (quantity, net, gross). */
  billed_quantity?: string;
  billed_net?: string;
  billed_gross?: string;
  /** The whole quote line's net and gross. */
  line_net?: string;
  line_gross?: string;
  selected_quantity: string | null;
  comment: string | null;
  /** False on a final invoice: it bills the delivered quantity, above the quote too (owner 2026-11-17). */
  quantity_capped?: boolean;
  delivery_basis?: "actual" | "estimate";
};

export type DraftEditorAdvanceGroup = {
  is_cost_passthrough: boolean;
  vat_rate: string;
  open_gross: string;
  amount_gross: string;
};

export type DraftEditorFreeFormLine = {
  description: string;
  service_date?: string | null;
  quantity: string;
  unit?: string | null;
  unit_price: string;
  vat_rate: string;
  vat_category?: string | null;
  tax_profile_id?: string | null;
  discount_percent?: string | null;
  is_cost_passthrough?: boolean;
  comment?: string | null;
};

export type DraftFreeFormLineForm = {
  key: string;
  description: string;
  serviceDate: string;
  quantity: string;
  unit: string;
  unitPriceNet: string;
  taxProfileId: string;
  vatRate: string;
  vatCategory: string;
  discountPercent: string;
  comment: string;
};

export type DraftEditorPayload = {
  invoice_id: string;
  invoice_scope?: "patient" | "counterparty" | string;
  invoice_type: string;
  currency?: string;
  recipient_language?: string | null;
  due_date: string | null;
  notes: string | null;
  lines_mode: "quote_positions" | "advance_split" | "free_form" | "locked";
  lines_locked_reason: string | null;
  /** Days a release without a due date adds to the invoice date. */
  payment_term_days?: number;
  /** Money noted as received before the invoice. */
  payment_received?: ReceivedPaymentPayload | null;
  /** Service period set by staff; null = the default below. */
  service_period?: ServicePeriodPayload | null;
  /** The period of the lines and the order. */
  service_period_default?: { from: string; to: string } | null;
  quote_lines: DraftEditorQuoteLine[];
  free_form_lines?: DraftEditorFreeFormLine[];
  /** Final drafts: delivered services outside the quote (kept unless sent). */
  order_service_lines?: {
    order_leistung_id: string;
    selected_quantity: string | null;
    discount_percent?: string | null;
    description?: string;
    unit_price?: string;
    vat_rate?: string;
    is_cost_passthrough?: boolean;
    unit?: string | null;
    quote_line_index?: number | null;
    comment?: string | null;
  }[];
  advance: {
    amount_gross: string;
    allocation: "manual" | "own_services_first";
    default_split: string[];
    groups: DraftEditorAdvanceGroup[];
  } | null;
};

export type DraftLineForm = { selected: boolean; quantity: string; comment: string };

export type DraftForm = {
  dueDate: string;
  notes: string;
  recipientLanguage: string;
  lines: Record<number, DraftLineForm>;
  /** Counterparty drafts: editable free-form lines. */
  freeFormLines: DraftFreeFormLineForm[];
  /** Gross per advance group, as typed ("119,00"), in the order of `advance.groups`. */
  split: string[];
  receivedPayment: ReceivedPaymentForm;
  servicePeriod: ServicePeriodForm;
  /** Final drafts: remarks of the kept services outside the estimate, by order service id. */
  serviceComments?: Record<string, string>;
};

function storedPeriod(payload: DraftEditorPayload): ServicePeriodForm {
  return { from: payload.service_period?.from ?? "", to: payload.service_period?.to ?? "" };
}

/** The period the release prints without one set by staff. */
export function draftPeriodDefault(payload: DraftEditorPayload): ServicePeriodForm {
  return { from: payload.service_period_default?.from ?? "", to: payload.service_period_default?.to ?? "" };
}

/** The period shown: the one set by staff, else the default. */
function shownPeriod(payload: DraftEditorPayload): ServicePeriodForm {
  return payload.service_period ? storedPeriod(payload) : draftPeriodDefault(payload);
}

function quantityText(value: string | null | undefined): string {
  if (value === null || value === undefined || value === "") return "";
  const amount = Number(value);
  return Number.isFinite(amount) ? String(amount).replace(".", ",") : value;
}

function amountText(value: string | null | undefined): string {
  const amount = Number(value ?? "");
  return Number.isFinite(amount) ? amount.toFixed(2).replace(".", ",") : "";
}

export function blankFreeFormLine(key: string): DraftFreeFormLineForm {
  return {
    key,
    description: "",
    serviceDate: "",
    quantity: "1",
    unit: "",
    unitPriceNet: "",
    taxProfileId: "",
    vatRate: "19",
    vatCategory: "standard",
    discountPercent: "",
    comment: "",
  };
}

/** A new free-form line, on the standard 19 % profile when there is one (as the create dialog does). */
export function blankFreeFormLineFor(key: string, profiles: readonly TaxProfileOption[]): DraftFreeFormLineForm {
  const line = blankFreeFormLine(key);
  const standard = profiles.find(
    (profile) => profile.is_active !== false && Number(profile.vat_rate) === 19 && profile.vat_category === "standard",
  );
  return standard ? { ...line, ...freeFormVatPatch(standard) } : line;
}

/** A VAT choice of a free-form (counterparty) line: a tax profile or a plain rate. */
export type FreeFormVatChoice = {
  value: string;
  label: string;
  patch: Pick<DraftFreeFormLineForm, "taxProfileId" | "vatRate" | "vatCategory">;
};

/** The rates a free-form line offers without a profile, when no profile carries them. */
const PLAIN_VAT_RATES: ReadonlyArray<{ rate: number; category: string }> = [
  { rate: 19, category: "standard" },
  { rate: 7, category: "reduced" },
  { rate: 0, category: "exempt" },
];

function vatRateText(rate: number): string {
  return String(rate).replace(".", ",");
}

function freeFormVatPatch(profile: TaxProfileOption): FreeFormVatChoice["patch"] {
  return {
    taxProfileId: profile.id,
    vatRate: vatRateText(Number(profile.vat_rate)),
    vatCategory: profile.vat_category,
  };
}

/** The select value of a line: its tax profile, else its plain rate. */
export function freeFormVatValue(line: Pick<DraftFreeFormLineForm, "taxProfileId" | "vatRate">): string {
  if (line.taxProfileId) return line.taxProfileId;
  const rate = line.vatRate.trim() === "" ? 0 : parseMoneyInput(line.vatRate);
  return `rate:${Number.isFinite(rate) ? rate : line.vatRate.trim()}`;
}

/**
 * The VAT select of a free-form (counterparty) line (QA 2026-12-08, T5-06):
 * the tax profiles under their UI names, as on patient positions, and 19, 7
 * and 0 % as plain rates where no profile carries the rate, so every rate is
 * offered once. The line's own rate stays selectable when it is neither.
 */
export function freeFormVatChoices(
  profiles: readonly TaxProfileOption[],
  line: Pick<DraftFreeFormLineForm, "taxProfileId" | "vatRate" | "vatCategory">,
  lang: string,
): FreeFormVatChoice[] {
  const offered = profiles.filter((profile) => profile.is_active !== false || profile.id === line.taxProfileId);
  const choices: Array<FreeFormVatChoice & { rate: number }> = offered.map((profile) => {
    const rate = Number(profile.vat_rate);
    const uiName = taxProfileLabel(profile, lang);
    return {
      value: profile.id,
      label: /\d\s*%/.test(uiName) ? uiName : `${uiName} · ${vatRateText(rate)} %`,
      patch: freeFormVatPatch(profile),
      rate,
    };
  });
  const profileRates = new Set(
    offered.filter((profile) => profile.vat_category !== "pass_through").map((profile) => toCents(Number(profile.vat_rate))),
  );
  for (const { rate, category } of PLAIN_VAT_RATES) {
    if (profileRates.has(toCents(rate))) continue;
    choices.push({
      value: `rate:${rate}`,
      label: `${vatRateText(rate)} %`,
      patch: { taxProfileId: "", vatRate: vatRateText(rate), vatCategory: category },
      rate,
    });
  }
  const current = freeFormVatValue(line);
  if (!choices.some((choice) => choice.value === current)) {
    const rate = line.vatRate.trim() === "" ? 0 : parseMoneyInput(line.vatRate);
    choices.push({
      value: current,
      label: `${line.vatRate.trim() || "0"} %`,
      patch: { taxProfileId: line.taxProfileId, vatRate: line.vatRate, vatCategory: line.vatCategory },
      rate: Number.isFinite(rate) ? rate : 0,
    });
  }
  return choices
    .map((choice, index) => ({ choice, index }))
    .sort((left, right) => right.choice.rate - left.choice.rate || left.index - right.index)
    .map(({ choice }) => ({ value: choice.value, label: choice.label, patch: choice.patch }));
}

function freeFormLinesFrom(payload: DraftEditorPayload): DraftFreeFormLineForm[] {
  return (payload.free_form_lines ?? []).map((line, index) => ({
    key: `line-${index}`,
    description: line.description ?? "",
    serviceDate: line.service_date ?? "",
    quantity: quantityText(line.quantity ?? "1"),
    unit: line.unit ?? "",
    unitPriceNet: amountText(line.unit_price ?? "0"),
    taxProfileId: line.tax_profile_id ?? "",
    vatRate: quantityText(line.vat_rate ?? "0"),
    vatCategory: line.vat_category ?? (line.is_cost_passthrough ? "pass_through" : Number(line.vat_rate ?? 0) > 0 ? "standard" : "exempt"),
    discountPercent: Number(line.discount_percent ?? 0) > 0 ? quantityText(line.discount_percent) : "",
    comment: line.comment ?? "",
  }));
}

/**
 * The stored document language as the select shows it: a Ukrainian one saved before counts as none
 * (owner 2026-12-09, QA T9-15), so the draft prints in German unless another language is picked.
 */
export function storedRecipientLanguage(payload: Pick<DraftEditorPayload, "recipient_language">): string {
  const stored = payload.recipient_language ?? "";
  const code = stored.trim().toLowerCase();
  return code === "uk" || code === "ua" ? "" : stored;
}

export function draftFormFrom(payload: DraftEditorPayload): DraftForm {
  const lines: Record<number, DraftLineForm> = {};
  for (const line of payload.quote_lines) {
    lines[line.line_index] = {
      selected: line.selected_quantity !== null,
      quantity: quantityText(line.selected_quantity ?? line.open_quantity),
      comment: line.comment ?? "",
    };
  }
  return {
    dueDate: payload.due_date ?? "",
    notes: payload.notes ?? "",
    recipientLanguage: storedRecipientLanguage(payload),
    lines,
    freeFormLines: freeFormLinesFrom(payload),
    split: (payload.advance?.groups ?? []).map((group) => amountText(group.amount_gross)),
    receivedPayment: receivedPaymentFormFrom(payload.payment_received),
    servicePeriod: shownPeriod(payload),
    serviceComments: Object.fromEntries((payload.order_service_lines ?? []).map((service) => [service.order_leistung_id, service.comment ?? ""])),
  };
}

/** The default split (own services first) as typed amounts. */
export function defaultSplitForm(payload: DraftEditorPayload): string[] {
  return (payload.advance?.default_split ?? []).map((value) => amountText(value));
}

function readQuantity(value: string): number {
  return parseMoneyInput(value);
}

export type DraftLinesProblem = "no_line" | "quantity_invalid" | "quantity_over_open";

/** Why the chosen lines cannot be saved; null when they can. */
export function draftLinesProblem(payload: DraftEditorPayload, form: DraftForm): DraftLinesProblem | null {
  if (payload.lines_mode !== "quote_positions") return null;
  const chosen = payload.quote_lines.filter((line) => form.lines[line.line_index]?.selected);
  const keptServices = (payload.order_service_lines ?? []).some((line) => line.selected_quantity !== null);
  if (chosen.length === 0 && !keptServices) return "no_line";
  for (const line of chosen) {
    const quantity = readQuantity(form.lines[line.line_index]?.quantity ?? "");
    if (!Number.isFinite(quantity) || quantity <= 0) return "quantity_invalid";
    if (line.quantity_capped !== false && toCents(quantity) > toCents(Number(line.open_quantity))) return "quantity_over_open";
  }
  return null;
}

/** Whether the chosen lines differ from what the draft bills now. */
export function draftLinesChanged(payload: DraftEditorPayload, form: DraftForm): boolean {
  if (payload.lines_mode !== "quote_positions") return false;
  return payload.quote_lines.some((line) => {
    const entry = form.lines[line.line_index];
    const wasSelected = line.selected_quantity !== null;
    if (!entry) return false;
    if (entry.selected !== wasSelected) return true;
    if (!entry.selected) return false;
    if (!sameCents(readQuantity(entry.quantity), Number(line.selected_quantity))) return true;
    return entry.comment.trim() !== (line.comment ?? "").trim();
  });
}

export type SplitRow = { net: number; vat: number; gross: number };

/**
 * One part of a quote line the way the server bills it
 * (`money::line_part_amounts`): the part completing the line takes exactly
 * what is left of the line total; any other part is rounded on its own,
 * never above that rest (QA 2026-11-15, A-1).
 */
export function linePartAmounts(line: DraftEditorQuoteLine, quantity: number): SplitRow {
  return (line.quantity_capped === false ? moneyFinalLinePartAmounts : moneyLinePartAmounts)({
    quantity,
    unitPriceNet: Number(line.unit_price ?? 0),
    vatRatePercent: Number(line.vat_rate ?? 0),
    discountPercent: Number(line.discount_percent ?? 0),
    lineQuantity: Number(line.quoted_quantity),
    billedQuantity: Number(line.billed_quantity ?? 0),
    lineNet: Number(line.line_net ?? Number.NaN),
    lineGross: Number(line.line_gross ?? Number.NaN),
    billedNet: Number(line.billed_net ?? 0),
    billedGross: Number(line.billed_gross ?? 0),
  });
}

/** Running net, VAT and gross of the chosen lines; null while a quantity cannot be read. */
export function draftLinesTotal(payload: DraftEditorPayload, form: DraftForm): SplitRow | null {
  if (payload.lines_mode !== "quote_positions") return null;
  let total: SplitRow = { net: 0, vat: 0, gross: 0 };
  for (const line of payload.quote_lines) {
    const entry = form.lines[line.line_index];
    if (!entry?.selected) continue;
    const quantity = readQuantity(entry.quantity);
    if (!Number.isFinite(quantity) || quantity <= 0) return null;
    const part = linePartAmounts(line, roundCents(quantity));
    total = {
      net: roundCents(total.net + part.net),
      vat: roundCents(total.vat + part.vat),
      gross: roundCents(total.gross + part.gross),
    };
  }
  // A final draft also bills the services outside the estimate it keeps
  // (verify2-A S3-2: the running total left them out).
  for (const service of draftKeptServices(payload)) {
    total = {
      net: roundCents(total.net + service.amounts.net),
      vat: roundCents(total.vat + service.amounts.vat),
      gross: roundCents(total.gross + service.amounts.gross),
    };
  }
  return total;
}

/** Final drafts: the services outside the estimate the draft bills, with their amounts (shown read-only). */
export function draftKeptServices(payload: DraftEditorPayload) {
  return (payload.order_service_lines ?? [])
    .filter((service) => service.selected_quantity !== null)
    .map((service) => ({
      ...service,
      quantity: Number(service.selected_quantity),
      amounts: moneyLineAmounts(Number(service.selected_quantity), Number(service.unit_price ?? 0), Number(service.vat_rate ?? 0), Number(service.discount_percent ?? 0)),
    }));
}

/** Own services of the draft (no pass-through costs): what the contract budget counts. */
export function draftOwnServicesTotal(payload: DraftEditorPayload, form: DraftForm): SplitRow | null {
  return draftLinesTotal({
    ...payload,
    quote_lines: payload.quote_lines.filter((line) => !line.is_cost_passthrough),
    order_service_lines: (payload.order_service_lines ?? []).filter((service) => !service.is_cost_passthrough),
  }, form);
}

/**
 * Net and VAT of a gross share, worked back like the server
 * (`line_amounts_for_gross`: the cent net whose VAT reaches the gross), so
 * the preview and the stored split agree to the cent (QA2 A S3-6).
 */
export function amountsForGross(gross: number, vatRatePercent: number): SplitRow {
  const rounded = roundCents(gross);
  const net = netForGross(rounded, vatRatePercent);
  return { net, vat: roundCents(rounded - net), gross: rounded };
}

export type SplitPreview = { rows: SplitRow[]; total: SplitRow; difference: number };

/** Net, VAT and gross of every typed share, their sum and how far it is from the advance amount. */
export function advanceSplitPreview(payload: DraftEditorPayload, split: string[]): SplitPreview {
  const groups = payload.advance?.groups ?? [];
  const rows = groups.map((group, index) => {
    const gross = parseMoneyInput(split[index] ?? "");
    const rate = group.is_cost_passthrough ? 0 : Number(group.vat_rate);
    return amountsForGross(Number.isFinite(gross) ? gross : 0, rate);
  });
  const total = rows.reduce(
    (sum, row) => ({
      net: roundCents(sum.net + row.net),
      vat: roundCents(sum.vat + row.vat),
      gross: roundCents(sum.gross + row.gross),
    }),
    { net: 0, vat: 0, gross: 0 },
  );
  const amount = Number(payload.advance?.amount_gross ?? 0);
  return { rows, total, difference: roundCents(amount - total.gross) };
}

export type AdvanceSplitProblem = "unreadable" | "negative" | "over_open" | "sum_mismatch";

export function advanceSplitProblem(payload: DraftEditorPayload, split: string[]): AdvanceSplitProblem | null {
  if (payload.lines_mode !== "advance_split" || !payload.advance) return null;
  for (const [index, group] of payload.advance.groups.entries()) {
    const typed = split[index] ?? "";
    if (typed.trim() === "") continue;
    const gross = parseMoneyInput(typed);
    if (!Number.isFinite(gross)) return "unreadable";
    if (gross < 0) return "negative";
    if (toCents(gross) > toCents(Number(group.open_gross))) return "over_open";
  }
  return advanceSplitPreview(payload, split).difference === 0 ? null : "sum_mismatch";
}

export function advanceSplitChanged(payload: DraftEditorPayload, split: string[]): boolean {
  if (payload.lines_mode !== "advance_split" || !payload.advance) return false;
  return payload.advance.groups.some((group, index) => {
    const typed = parseMoneyInput(split[index] ?? "");
    return !sameCents(Number.isFinite(typed) ? typed : 0, Number(group.amount_gross));
  });
}

export type DraftFreeFormProblem =
  | "free_form_empty"
  | "free_form_description"
  | "free_form_quantity"
  | "free_form_price"
  | "free_form_vat"
  | "free_form_discount";

export function draftFreeFormProblem(
  payload: DraftEditorPayload,
  lines: DraftFreeFormLineForm[],
): DraftFreeFormProblem | null {
  if (payload.lines_mode !== "free_form") return null;
  if (lines.length === 0) return "free_form_empty";
  for (const line of lines) {
    if (!line.description.trim()) return "free_form_description";
    const qty = parseMoneyInput(line.quantity);
    if (!Number.isFinite(qty) || qty <= 0) return "free_form_quantity";
    const price = parseMoneyInput(line.unitPriceNet);
    if (!Number.isFinite(price) || price < 0) return "free_form_price";
    if (!line.taxProfileId) {
      const vat = line.vatRate.trim() === "" ? 0 : parseMoneyInput(line.vatRate);
      if (!Number.isFinite(vat) || vat < 0 || vat > 100) return "free_form_vat";
    }
    if (line.discountPercent.trim() !== "") {
      const discount = parseMoneyInput(line.discountPercent);
      if (!Number.isFinite(discount) || discount < 0 || discount > 100) return "free_form_discount";
    }
  }
  return null;
}

export function draftFreeFormTotals(lines: DraftFreeFormLineForm[]): SplitRow | null {
  let total: SplitRow = { net: 0, vat: 0, gross: 0 };
  for (const line of lines) {
    const qty = parseMoneyInput(line.quantity);
    const price = parseMoneyInput(line.unitPriceNet);
    const vatRate =
      line.vatCategory === "pass_through" || line.vatCategory === "exempt" || line.vatCategory === "reverse_charge"
        ? 0
        : line.vatRate.trim() === ""
          ? 0
          : parseMoneyInput(line.vatRate);
    const discount = line.discountPercent.trim() === "" ? 0 : parseMoneyInput(line.discountPercent);
    if (!Number.isFinite(qty) || qty <= 0 || !Number.isFinite(price) || price < 0 || !Number.isFinite(vatRate) || !Number.isFinite(discount)) {
      return null;
    }
    const amounts = moneyLineAmounts(qty, price, vatRate, discount);
    total = {
      net: roundCents(total.net + amounts.net),
      vat: roundCents(total.vat + amounts.vat),
      gross: roundCents(total.gross + amounts.gross),
    };
  }
  return total;
}

/**
 * The totals shown while typing: a position that cannot be read yet (a new
 * empty one) is left out instead of turning every total into 0,00 (QA
 * 2026-12-08 T5-16). Saving still needs every position readable.
 */
export function draftFreeFormRunningTotals(lines: DraftFreeFormLineForm[]): SplitRow {
  return lines.reduce<SplitRow>((total, line) => {
    const amounts = draftFreeFormTotals([line]);
    if (!amounts) return total;
    return {
      net: roundCents(total.net + amounts.net),
      vat: roundCents(total.vat + amounts.vat),
      gross: roundCents(total.gross + amounts.gross),
    };
  }, { net: 0, vat: 0, gross: 0 });
}

export function draftFreeFormChanged(
  payload: DraftEditorPayload,
  lines: DraftFreeFormLineForm[],
): boolean {
  if (payload.lines_mode !== "free_form") return false;
  const initial = freeFormLinesFrom(payload);
  if (initial.length !== lines.length) return true;
  return initial.some((base, index) => {
    const next = lines[index];
    if (!next) return true;
    return (
      base.description.trim() !== next.description.trim() ||
      base.serviceDate !== next.serviceDate ||
      !sameCents(parseMoneyInput(base.quantity), parseMoneyInput(next.quantity)) ||
      base.unit.trim() !== next.unit.trim() ||
      !sameCents(parseMoneyInput(base.unitPriceNet), parseMoneyInput(next.unitPriceNet)) ||
      base.taxProfileId !== next.taxProfileId ||
      !sameCents(parseMoneyInput(base.vatRate || "0"), parseMoneyInput(next.vatRate || "0")) ||
      base.vatCategory !== next.vatCategory ||
      !sameCents(parseMoneyInput(base.discountPercent || "0"), parseMoneyInput(next.discountPercent || "0")) ||
      base.comment.trim() !== next.comment.trim()
    );
  });
}

/** The body of `PUT /invoices/{id}/draft`: the header always, lines or split only when changed. */
export function draftUpdatePayload(payload: DraftEditorPayload, form: DraftForm): Record<string, unknown> {
  const body: Record<string, unknown> = {
    due_date: form.dueDate || null,
    notes: form.notes.trim() || null,
  };
  if (payload.invoice_scope === "counterparty" && form.recipientLanguage !== storedRecipientLanguage(payload)) {
    body.recipient_language = form.recipientLanguage || null;
  }
  if (draftLinesChanged(payload, form)) {
    body.line_items = payload.quote_lines
      .filter((line) => form.lines[line.line_index]?.selected)
      .map((line) => {
        const entry = form.lines[line.line_index];
        return {
          line_index: line.line_index,
          quantity: normalizeMoneyInput(entry.quantity) ?? entry.quantity,
          comment: entry.comment.trim() || null,
        };
      });
  }
  if (draftFreeFormChanged(payload, form.freeFormLines)) {
    body.free_form_lines = form.freeFormLines.map((line) => ({
      description: line.description.trim(),
      service_date: line.serviceDate || null,
      quantity: normalizeMoneyInput(line.quantity) ?? line.quantity,
      unit: line.unit.trim() || null,
      unit_price_net: normalizeMoneyInput(line.unitPriceNet) ?? line.unitPriceNet,
      ...(line.taxProfileId
        ? { tax_profile_id: line.taxProfileId }
        : {
            vat_rate: normalizeMoneyInput(line.vatRate || "0") ?? "0",
            vat_category: line.vatCategory || "standard",
          }),
      discount_percent: line.discountPercent.trim()
        ? normalizeMoneyInput(line.discountPercent) ?? line.discountPercent
        : null,
      comment: line.comment.trim() || null,
    }));
  }
  if (advanceSplitChanged(payload, form.split) && payload.advance) {
    body.advance_split = payload.advance.groups.map((group, index) => ({
      is_cost_passthrough: group.is_cost_passthrough,
      vat_rate: group.vat_rate,
      amount_gross: normalizeMoneyInput(form.split[index] ?? "") ?? "0",
    }));
  }
  if (draftReceivedPaymentChanged(payload, form)) {
    body.payment_received = receivedPaymentPayload(form.receivedPayment);
  }
  if (draftServiceCommentsChanged(payload, form)) {
    // The kept services outside the estimate with their remarks (quantities unchanged).
    body.order_services = (payload.order_service_lines ?? [])
      .filter((service) => service.selected_quantity !== null)
      .map((service) => ({
        order_leistung_id: service.order_leistung_id,
        quantity: service.selected_quantity,
        comment: (form.serviceComments?.[service.order_leistung_id] ?? "").trim() || null,
      }));
  }
  if (draftPeriodChanged(payload, form)) {
    // The default again = none set by staff.
    body.service_period = servicePeriodPayload(form.servicePeriod, draftPeriodDefault(payload));
  }
  return body;
}

export function draftReceivedPaymentChanged(payload: DraftEditorPayload, form: DraftForm): boolean {
  return !sameReceivedPayment(form.receivedPayment, receivedPaymentFormFrom(payload.payment_received));
}

/** Whether a remark of a kept service outside the estimate was changed. */
export function draftServiceCommentsChanged(payload: DraftEditorPayload, form: DraftForm): boolean {
  return (payload.order_service_lines ?? [])
    .filter((service) => service.selected_quantity !== null)
    .some((service) => (form.serviceComments?.[service.order_leistung_id] ?? "").trim() !== (service.comment ?? "").trim());
}

export function draftPeriodChanged(payload: DraftEditorPayload, form: DraftForm): boolean {
  return !samePeriod(form.servicePeriod, shownPeriod(payload));
}

/** Whether anything in the editor differs from the stored draft. */
export function draftFormDirty(payload: DraftEditorPayload, form: DraftForm): boolean {
  return (
    form.dueDate !== (payload.due_date ?? "") ||
    form.notes.trim() !== (payload.notes ?? "").trim() ||
    (payload.invoice_scope === "counterparty" && form.recipientLanguage !== storedRecipientLanguage(payload)) ||
    draftLinesChanged(payload, form) ||
    draftFreeFormChanged(payload, form.freeFormLines) ||
    advanceSplitChanged(payload, form.split) ||
    draftReceivedPaymentChanged(payload, form) ||
    draftPeriodChanged(payload, form) ||
    draftServiceCommentsChanged(payload, form)
  );
}

/** A final invoice draft: it bills the delivered quantities (owner 2026-11-17). */
export function isFinalDraft(payload: DraftEditorPayload): boolean {
  return payload.invoice_type === "final" && payload.quote_lines.some((line) => line.quantity_capped === false);
}

/** An estimate line against what the draft bills of it: «по смете X · фактически Y» and the difference. */
export function draftFinalLineComparison(payload: DraftEditorPayload, line: DraftEditorQuoteLine, form: DraftForm) {
  const entry = form.lines[line.line_index];
  const own = entry?.selected ? readQuantity(entry.quantity) : 0;
  const estimate = Number(line.quoted_quantity);
  // The line's own part (QA 2026-11-19), and with the delivery days the draft
  // keeps on rows of their own the actual against the estimate (owner
  // 2026-12-09, QA T4-10), matching `finalLineComparison`.
  const ownActual = roundCents(Number(line.billed_quantity ?? 0) + (Number.isFinite(own) ? own : 0));
  const days = draftKeptServices(payload)
    .filter((service) => service.quote_line_index === line.line_index)
    .reduce((sum, service) => sum + (Number.isFinite(service.quantity) && service.quantity > 0 ? service.quantity : 0), 0);
  const actual = roundCents(ownActual + days);
  const difference = roundCents(actual - estimate);
  // The difference priced as one line (VAT on its net), not Math.abs(difference) × rounded unit gross.
  const differenceLineGross = moneyLineAmounts(
    Math.abs(difference),
    Number(line.unit_price ?? 0),
    line.is_cost_passthrough ? 0 : Number(line.vat_rate ?? 0),
    Number(line.discount_percent ?? 0),
  ).gross;
  const sign = difference < 0 ? -1 : 1;
  return {
    estimate,
    actual,
    ownActual,
    difference,
    differenceGross: sign * differenceLineGross,
    recorded: line.delivery_basis !== "estimate",
    notDelivered: actual <= 0,
    aboveEstimate: toCents(actual) > toCents(estimate),
  };
}

/** «по смете X € · фактически Y €» of a final draft: estimate gross against billed before + this draft. */
export function draftFinalSummary(payload: DraftEditorPayload, form: DraftForm) {
  const estimate = roundCents(payload.quote_lines.reduce((sum, line) => sum + Number(line.line_gross ?? 0), 0));
  const billedBefore = roundCents(payload.quote_lines.reduce((sum, line) => sum + Number(line.billed_gross ?? 0), 0));
  // The draft's own total carries the services outside the estimate it keeps.
  const actual = roundCents(billedBefore + (draftLinesTotal(payload, form)?.gross ?? 0));
  return { estimate, actual, difference: roundCents(actual - estimate) };
}
