import type { Lang } from "@/lib/i18n";
import { moneyLineAmounts } from "@/lib/money";

export const MAX_DELIVERY_ROWS = 50;
export const MAX_DELIVERY_QUANTITY = 1_000_000;
export const MAX_DELIVERY_NET_TOTAL = 9_999_999_999.99;
const QUANTITY_SCALE = 10_000;

export type DeliveryRowDraft = {
  id: string;
  serviceDate: string;
  quantity: string;
  /** True while `GuardedDateInput` shows a typed date it refused (future / incomplete). */
  dateRefused: boolean;
};

export type DeliveryRowQuantityProblem =
  | "empty"
  | "invalid"
  | "too_many_decimals"
  | "not_positive"
  | "exceeds_max";

export type DeliveryRowDateProblem = "empty" | "future" | "refused" | "invalid";

export type DeliveryRowEvaluation = {
  id: string;
  parsedQuantity: number | null;
  quantityProblem: DeliveryRowQuantityProblem | null;
  dateProblem: DeliveryRowDateProblem | null;
  valid: boolean;
};

export type DeliveryPlanKind = "exact" | "partial" | "excess";

export type DeliveryPlanEvaluation = {
  rows: DeliveryRowEvaluation[];
  totalQuantity: number;
  totalUnits: number;
  plannedUnits: number;
  remainingQuantity: number;
  excessQuantity: number;
  kind: DeliveryPlanKind;
  totalExceedsMax: boolean;
  totalAmountExceedsMax: boolean;
  valid: boolean;
};

/** Converts a quantity into integer 1/10,000 units so sums and comparisons stay exact. */
export function toQuantityUnits(value: number): number {
  return Math.round(Number((value * QUANTITY_SCALE).toPrecision(15)));
}

/** Converts integer 1/10,000 units back to a finite number rounded to 4 decimals. */
export function fromQuantityUnits(units: number): number {
  return units / QUANTITY_SCALE;
}

/** Parses a server/stored quantity (`"9.00"`, `9`, `"1,5"`) into a finite positive number. */
export function parseStoredQuantity(value: unknown): number | null {
  if (typeof value === "number") {
    return Number.isFinite(value) && value > 0 ? fromQuantityUnits(toQuantityUnits(value)) : null;
  }
  if (typeof value !== "string") return null;
  const parsed = parseDeliveryQuantityInput(value);
  return parsed.value !== null && parsed.value > 0 ? parsed.value : null;
}

/**
 * Own-service gross an over-delivery adds to the order's plan (QA T3-13): the
 * excess at the line's price, discount and VAT, per line like the order
 * header. 0 for a pass-through line (never counted against the contract) or
 * when price or VAT is not known.
 */
export function excessOwnServicesGross(line: {
  excessQuantity: number;
  unitPrice: number | null;
  vatRate?: unknown;
  discountPercent?: unknown;
  isCostPassthrough?: boolean;
}): number {
  if (line.isCostPassthrough || line.unitPrice === null || line.excessQuantity <= 0) return 0;
  const vatRate = parseOptionalUnitPrice(line.vatRate);
  if (vatRate === null) return 0;
  const discount = parseOptionalUnitPrice(line.discountPercent) ?? 0;
  return moneyLineAmounts(line.excessQuantity, line.unitPrice, vatRate, Math.min(discount, 100)).gross;
}

/** Parses a server/stored unit price into a finite non-negative number, or `null` when hidden/unset. */
export function parseOptionalUnitPrice(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const normalized =
    typeof value === "number"
      ? value
      : Number(String(value).trim().replace(/\s/g, "").replace(",", "."));
  return Number.isFinite(normalized) && normalized >= 0 ? normalized : null;
}

/**
 * Parses a typed delivery quantity (supports `.` or `,` decimal mark and German
 * thousands dots like `1.250,5`, up to 4 decimals) and names why it failed.
 */
export function parseDeliveryQuantityInput(
  raw: string,
): { value: number | null; problem: DeliveryRowQuantityProblem | null } {
  const compact = raw.trim().replace(/[\s\u00a0]/gu, "");
  if (!compact) return { value: null, problem: "empty" };

  let normalized: string;
  if (compact.includes(",")) {
    if (!/^(?:\d+|\d{1,3}(?:\.\d{3})+),\d+$/u.test(compact)) {
      return { value: null, problem: "invalid" };
    }
    const [, fraction = ""] = compact.split(",");
    if (fraction.length > 4) return { value: null, problem: "too_many_decimals" };
    normalized = compact.replace(/\./gu, "").replace(",", ".");
  } else {
    if (!/^\d+(?:\.\d+)?$/u.test(compact)) {
      return { value: null, problem: "invalid" };
    }
    const [, fraction = ""] = compact.split(".");
    if (fraction.length > 4) return { value: null, problem: "too_many_decimals" };
    normalized = compact;
  }

  const parsed = Number(normalized);
  if (!Number.isFinite(parsed)) return { value: null, problem: "invalid" };
  const units = toQuantityUnits(parsed);
  if (units <= 0) return { value: null, problem: "not_positive" };
  if (units > MAX_DELIVERY_QUANTITY * QUANTITY_SCALE) {
    return { value: null, problem: "exceeds_max" };
  }
  return { value: fromQuantityUnits(units), problem: null };
}

/** Formats a quantity for an editable text input without trailing zeros (`9`, `1,5`). */
export function formatDeliveryQuantityInput(value: number): string {
  const rounded = fromQuantityUnits(toQuantityUnits(value));
  return rounded
    .toFixed(4)
    .replace(/\.?0+$/u, "")
    .replace(".", ",");
}

/** Formats a quantity as a canonical dot-decimal API payload string (`"9"`, `"1.5"`). */
export function formatDeliveryQuantityPayload(value: number): string {
  const rounded = fromQuantityUnits(toQuantityUnits(value));
  return rounded.toFixed(4).replace(/\.?0+$/u, "");
}

/** Formats a quantity for display in the UI locale (`9`, `1,5`, `1.250,25`). */
export function formatDeliveryQuantityDisplay(value: number, lang: Lang): string {
  const rounded = fromQuantityUnits(toQuantityUnits(value));
  return new Intl.NumberFormat(lang === "de" ? "de-DE" : "ru-RU", {
    minimumFractionDigits: 0,
    maximumFractionDigits: 4,
  }).format(rounded);
}

/**
 * Whether split / partial / excess delivery is permitted for a service line,
 * matching backend contract: `status === "planned"`, unbilled (`invoiced_quantity == 0`),
 * not part of a service group, and positive planned quantity.
 */
export function canSplitLeistungDelivery(
  line:
    | {
        status?: string | null;
        invoiced_quantity?: unknown;
        source_service_group_id?: string | null;
        quantity?: unknown;
      }
    | null
    | undefined,
): boolean {
  if (!line || line.status !== "planned") return false;
  if (line.source_service_group_id) return false;
  const invoicedQty = Number(line.invoiced_quantity ?? 0);
  if (Number.isFinite(invoicedQty) && invoicedQty > 0) return false;
  return parseStoredQuantity(line.quantity) !== null;
}

/** Initial 1-row state pre-filled with `(today, plannedQuantity)` for 1-click full delivery. */
export function initialDeliveryRows(
  today: string,
  plannedQuantity: number,
  rowId = "delivery-row-1",
): DeliveryRowDraft[] {
  return [
    {
      id: rowId,
      serviceDate: today,
      quantity: formatDeliveryQuantityInput(plannedQuantity),
      dateRefused: false,
    },
  ];
}

/**
 * Default quantity for a newly added date row: fills the remaining planned
 * quantity when partial, or leaves empty when the plan is already covered
 * (avoiding accidental over-delivery).
 */
export function nextDeliveryRowQuantity(
  rows: readonly Pick<DeliveryRowDraft, "quantity">[],
  plannedQuantity: number,
): string {
  let sumUnits = 0;
  for (const row of rows) {
    const parsed = parseDeliveryQuantityInput(row.quantity);
    if (parsed.value !== null) sumUnits += toQuantityUnits(parsed.value);
  }
  const remainingUnits = toQuantityUnits(plannedQuantity) - sumUnits;
  return remainingUnits > 0 ? formatDeliveryQuantityInput(fromQuantityUnits(remainingUnits)) : "";
}

/** Validates all delivery rows against `today`, `plannedQuantity`, and backend numeric limits. */
export function evaluateDeliveryPlan(
  rows: readonly DeliveryRowDraft[],
  options: {
    today: string;
    plannedQuantity: number;
    unitPrice?: number | null;
  },
): DeliveryPlanEvaluation {
  const plannedUnits = toQuantityUnits(options.plannedQuantity);
  let totalUnits = 0;

  const evaluatedRows: DeliveryRowEvaluation[] = rows.map((row) => {
    let dateProblem: DeliveryRowDateProblem | null = null;
    if (row.dateRefused) {
      dateProblem = "refused";
    } else if (!row.serviceDate) {
      dateProblem = "empty";
    } else if (!/^\d{4}-\d{2}-\d{2}$/u.test(row.serviceDate)) {
      dateProblem = "invalid";
    } else if (row.serviceDate > options.today) {
      dateProblem = "future";
    }

    const quantityResult = parseDeliveryQuantityInput(row.quantity);
    if (quantityResult.value !== null) {
      totalUnits += toQuantityUnits(quantityResult.value);
    }

    return {
      id: row.id,
      parsedQuantity: quantityResult.value,
      quantityProblem: quantityResult.problem,
      dateProblem,
      valid: dateProblem === null && quantityResult.problem === null,
    };
  });

  const totalQuantity = fromQuantityUnits(totalUnits);
  const diffUnits = totalUnits - plannedUnits;
  const kind: DeliveryPlanKind =
    diffUnits < 0 ? "partial" : diffUnits > 0 ? "excess" : "exact";
  const remainingQuantity = diffUnits < 0 ? fromQuantityUnits(-diffUnits) : 0;
  const excessQuantity = diffUnits > 0 ? fromQuantityUnits(diffUnits) : 0;

  const totalExceedsMax = totalUnits > MAX_DELIVERY_QUANTITY * QUANTITY_SCALE;
  const unitPrice = options.unitPrice ?? null;
  const totalAmountExceedsMax =
    unitPrice !== null &&
    Number.isFinite(unitPrice) &&
    unitPrice > 0 &&
    totalQuantity * unitPrice > MAX_DELIVERY_NET_TOTAL;

  const valid =
    rows.length >= 1 &&
    rows.length <= MAX_DELIVERY_ROWS &&
    evaluatedRows.every((row) => row.valid) &&
    totalUnits > 0 &&
    !totalExceedsMax &&
    !totalAmountExceedsMax;

  return {
    rows: evaluatedRows,
    totalQuantity,
    totalUnits,
    plannedUnits,
    remainingQuantity,
    excessQuantity,
    kind,
    totalExceedsMax,
    totalAmountExceedsMax,
    valid,
  };
}

/** Builds the request body for `POST /orders/{id}/leistungen/{lid}/deliver` in split mode. */
export function buildDeliverLeistungPayload(
  rows: readonly DeliveryRowDraft[],
  evaluation: DeliveryPlanEvaluation,
  closeRemainder: boolean,
): {
  deliveries: Array<{ service_date: string; quantity: string }>;
  close_remainder: boolean;
} {
  const deliveries = rows.map((row, index) => {
    const qty = evaluation.rows[index]?.parsedQuantity;
    if (qty === null || qty === undefined) {
      throw new Error("Cannot build delivery payload from invalid rows");
    }
    return {
      service_date: row.serviceDate,
      quantity: formatDeliveryQuantityPayload(qty),
    };
  });

  return {
    deliveries,
    close_remainder: evaluation.kind === "partial" ? closeRemainder : false,
  };
}

export function deliveryQuantityProblemMessage(
  problem: DeliveryRowQuantityProblem,
  lang: Lang,
): string {
  const de = lang === "de";
  switch (problem) {
    case "empty":
      return de ? "Menge eingeben." : "Укажите количество.";
    case "invalid":
      return de ? "Ungültige Zahl." : "Введите корректное число.";
    case "too_many_decimals":
      return de ? "Max. 4 Nachkommastellen." : "Макс. 4 знака после запятой.";
    case "not_positive":
      return de ? "Menge muss größer als 0 sein." : "Количество должно быть больше 0.";
    case "exceeds_max":
      return de ? "Höchstmenge überschritten." : "Превышено максимальное количество.";
  }
}
