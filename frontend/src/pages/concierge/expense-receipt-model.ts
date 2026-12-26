import type { Lang } from "@/lib/i18n";
import type { BillingSuggestion } from "./billing-suggestion";
import { normalizeMoneyInput } from "@/lib/money";

export const CONCIERGE_EXPENSE_MAX_FILE_SIZE = 25 * 1024 * 1024;

export type ConciergeExpensePaidBy = "patient" | "agency" | "unpaid";
export type ConciergeExpenseStatus = "pending_review" | "posted" | "rejected" | "reversed";

export type ConciergeExpenseActor = {
  id: string;
  display_name: string;
};

export type ConciergeExpenseReceipt = {
  document_id: string;
  original_filename: string;
  mime_type: string;
  file_size: number;
  download_url: string;
};

export type ConciergeExpenseBalanceConsequence = {
  state: "none" | "pending" | "receivable" | "reversed";
  patient_receivable_gross: string;
  provider_liability_gross: string;
  company_paid_gross: string;
};

export type ConciergeExpenseItem = {
  id: string;
  status: ConciergeExpenseStatus;
  patient_id: string;
  order_id: string | null;
  order_number: string | null;
  order_leistung_id: string | null;
  order_leistung_name: string | null;
  vendor: string;
  expense_date: string;
  amount_net: string;
  amount_vat: string;
  amount_gross: string;
  currency: string;
  paid_by: ConciergeExpensePaidBy;
  /** The concierge paid out of his own pocket; GMED reimburses him. */
  paid_by_submitter?: boolean;
  /** Paid from money GMED gave him beforehand. */
  from_advance?: boolean;
  /** The company card it was paid with. */
  paid_account_id?: string | null;
  paid_account_name?: string | null;
  /** Its author corrected it before the review. */
  corrected?: boolean;
  billing_suggestion?: BillingSuggestion | null;
  service_delivered: boolean;
  note: string | null;
  receipt: ConciergeExpenseReceipt | null;
  document_missing: boolean;
  external_invoice_id: string | null;
  external_invoice_status: string | null;
  balance_consequence: ConciergeExpenseBalanceConsequence;
  submitted_by: ConciergeExpenseActor;
  reviewed_by: ConciergeExpenseActor | null;
  submitted_at: string;
  reviewed_at: string | null;
  history?: ConciergeExpenseHistoryEvent[];
};

export type ConciergeExpenseHistoryEvent = {
  action: "submitted" | "posted" | "rejected" | "reversed";
  actor: { id: string | null; display_name: string | null } | null;
  reason: string | null;
  created_at: string | null;
};

export function postedReceiptTotals(items: Pick<ConciergeExpenseItem, "status" | "amount_net" | "amount_gross">[]) {
  let netCents = 0;
  let grossCents = 0;
  let count = 0;
  for (const item of items) {
    if (item.status !== "posted") continue;
    count += 1;
    netCents += moneyStringToMinorUnits(item.amount_net) ?? 0;
    grossCents += moneyStringToMinorUnits(item.amount_gross) ?? 0;
  }
  return { count, netCents, grossCents };
}

export function actualCostMismatch(
  actualCost: number,
  totals: { count: number; netCents: number; grossCents: number },
) {
  if (!totals.count || !Number.isFinite(actualCost)) return false;
  const actualCents = Math.round(actualCost * 100);
  return actualCents !== totals.netCents && actualCents !== totals.grossCents;
}

export function readsServiceReceipts(
  role: string | null | undefined,
  userId: string | null | undefined,
  assignedConciergeId: string | null | undefined,
) {
  if (role === "ceo" || role === "billing" || role === "ceo_assistant") return true;
  return role === "concierge" && !!userId && userId === assignedConciergeId;
}

const EXPENSE_SUBMIT_ERRORS: Record<string, Record<Lang, string>> = {
  concierge_expense_already_reviewed: {
    de: "Der Beleg wurde bereits geprüft und kann nicht mehr geändert werden.",
    ru: "Чек уже проверен, изменить его нельзя.",
  },
  own_money_not_accepted: {
    de: "Ausgaben werden nur mit Geld von GMED bezahlt. Bitte eine andere Zahlungsart wählen.",
    ru: "Расходы оплачиваются только деньгами GMED. Выберите другой способ оплаты.",
  },
  company_card_not_yours: {
    de: "Diese Karte ist Ihnen nicht mehr zugeordnet. Bitte eine andere Zahlungsart wählen.",
    ru: "Эта карта за вами больше не закреплена. Выберите другой способ оплаты.",
  },
  advance_exceeded: {
    de: "Der Betrag ist höher als das GMED-Geld in Ihrer Hand.",
    ru: "Сумма больше, чем у вас на руках от GMED.",
  },
  concierge_expense_duplicate_receipt: {
    de: "Dieser Beleg wurde für diese Aufgabe oder Concierge-Leistung bereits eingereicht.",
    ru: "Этот чек уже отправлен по этой задаче или услуге Concierge.",
  },
};

/** The id belongs to a receipt with other data, so that receipt is saved. */
export function isExpenseRequestIdReused(error: unknown) {
  return error instanceof Error && error.message === "request_id was already used with different data";
}

export function conciergeExpenseSubmitErrorMessage(error: unknown, lang: Lang, fallback: string) {
  const code = error && typeof error === "object" ? (error as { code?: unknown }).code : undefined;
  const translated = typeof code === "string" ? EXPENSE_SUBMIT_ERRORS[code]?.[lang] : undefined;
  if (translated) return translated;
  if (isExpenseRequestIdReused(error)) {
    return lang === "de"
      ? "Der erste Beleg wurde bereits gespeichert. Die geänderten Angaben wurden nicht übernommen."
      : "Первый чек уже сохранён. Изменённые данные не отправлены.";
  }
  return error instanceof Error && error.message ? error.message : fallback;
}

/**
 * «19 %» of a stored receipt. Only net and VAT are stored, so a sum that fits no
 * whole rate (two rates on one receipt) has none and is named by its amount.
 */
export function expenseVatRate(item: Pick<ConciergeExpenseItem, "amount_net" | "amount_vat">): number | null {
  const net = moneyStringToMinorUnits(item.amount_net);
  const vat = moneyStringToMinorUnits(item.amount_vat);
  if (net === null || vat === null || net <= 0) return null;
  const miss = (rate: number) => Math.abs((net * rate) / 100 - vat);
  // On a small sum a cent of rounding is a whole per cent: the usual rates go first.
  const usual = [19, 7, 0].filter((rate) => miss(rate) <= 1).sort((left, right) => miss(left) - miss(right))[0];
  if (usual !== undefined) return usual;
  const rate = Math.round((vat / net) * 100);
  return miss(rate) <= 1 ? rate : null;
}

/**
 * What a receipt is called in a list: the place it was paid at. Older receipts
 * name the person who filed them there, which says nothing about the purchase.
 */
export function expenseHeading(
  item: Pick<ConciergeExpenseItem, "vendor" | "note"> & { submitted_by: Pick<ConciergeExpenseActor, "display_name"> },
  boughtItems?: string | null,
): { title: string; detail: string | null } {
  const note = item.note?.trim().split("\n")[0] || null;
  if (item.vendor.trim() !== item.submitted_by.display_name?.trim()) return { title: item.vendor, detail: note };
  const title = note ?? boughtItems?.trim();
  return { title: title || item.vendor, detail: null };
}

/** Who paid: the books keep an own-pocket receipt as paid by GMED. */
export function expensePayerOf(item: Pick<ConciergeExpenseItem, "paid_by" | "paid_by_submitter" | "from_advance" | "paid_account_id">): ConciergeExpensePayer {
  if (item.from_advance) return "advance";
  if (item.paid_account_id) return `card:${item.paid_account_id}`;
  return item.paid_by_submitter ? "submitter" : item.paid_by;
}

export function expenseDecisionReason(item: Pick<ConciergeExpenseItem, "status" | "history">) {
  if (item.status !== "rejected" && item.status !== "reversed") return null;
  const event = [...(item.history ?? [])].reverse().find((entry) => entry.action === item.status);
  const reason = event?.reason?.trim();
  return reason ? reason : null;
}

export type ConciergeExpenseListResponse = {
  items: ConciergeExpenseItem[];
};

export type ConciergeExpenseMutationResponse = {
  item: ConciergeExpenseItem;
  idempotent_replay: boolean;
};

export type ConciergeExpenseMappedService = {
  id: string;
  name: string;
  description: string | null;
  provider_id: string | null;
};

export type ConciergeExpenseMappedOrder = {
  id: string;
  order_number: string;
  currency: string;
  status: string;
  mapped_leistung: ConciergeExpenseMappedService | null;
};

/** A company card the concierge carries. */
export type CompanyCard = { id: string; name: string; currency: string };

/** Who paid, as the form offers it: "advance" is GMED's money in his hands, "card:…" his company card. */
export type ConciergeExpensePayerChoice = ConciergeExpensePaidBy | "advance" | `card:${string}`;

/** The account of a card, or null for every other payer. */
export function payerCardId(payer: ConciergeExpensePayerChoice): string | null {
  return payer.startsWith("card:") ? payer.slice(5) : null;
}
/** Older receipts also name the person who paid with his own money. */
export type ConciergeExpensePayer = ConciergeExpensePayerChoice | "submitter";

export type ConciergeExpenseContext = {
  patient: {
    id: string;
    display_name: string;
    pid: string;
  } | null;
  service: {
    id: string;
    title: string;
    currency: string;
    provider_id: string | null;
  } | null;
  task?: {
    id: string;
    title: string;
    currency: string;
    provider_id: string | null;
    assigned_to: string;
    assigned_by: string;
  } | null;
  partners?: Array<{ id: string; name: string }>;
  mapped_order: ConciergeExpenseMappedOrder | null;
  /** The purchase limit of the task and the receipts already on it. */
  purchase?: { limit: string; receipts_total: string | null } | null;
  /** What the reader himself still holds of the money GMED gave him. */
  own_advance?: { balance: string; pending: string | null } | null;
  /** The company cards the reader carries. */
  own_cards?: CompanyCard[];
};

/** The task's receipts with this one, when together they pass the limit. */
export function purchaseLimitExceededTotal(
  purchase: ConciergeExpenseContext["purchase"],
  gross: string,
): string | null {
  const limit = moneyStringToMinorUnits(purchase?.limit ?? "");
  const amount = moneyStringToMinorUnits(gross);
  if (limit === null || !amount) return null;
  const total = (moneyStringToMinorUnits(purchase?.receipts_total ?? "") ?? 0) + amount;
  return total > limit ? minorUnitsToMoneyString(total) : null;
}

export type ConciergeExpenseSubmitInput = {
  requestId: string;
  orderId: string | null;
  orderLeistungId: string | null;
  vendor: string;
  expenseDate: string;
  amountNet: string;
  amountVat: string;
  amountGross: string;
  currency: string;
  paidBy: ConciergeExpensePayerChoice;
  /** Who should bear the cost in the author's view; Billing decides. */
  billingSuggestion?: BillingSuggestion | null;
  serviceDelivered: boolean;
  note: string | null;
  documentMissing: boolean;
  file: File | null;
};

export type ReceiptFileValidationError = "required" | "too_large" | "unsupported_type";

type ReceiptFileLike = Pick<File, "name" | "size" | "type">;

const RECEIPT_MIME_TYPES = new Set([
  "application/pdf",
  "image/jpeg",
  "image/png",
  "image/webp",
]);

const RECEIPT_EXTENSIONS = new Set(["pdf", "jpg", "jpeg", "png", "webp"]);

export function validateConciergeExpenseReceiptFile(
  file: ReceiptFileLike | null,
): ReceiptFileValidationError | null {
  if (!file) return "required";
  if (file.size <= 0 || file.size > CONCIERGE_EXPENSE_MAX_FILE_SIZE) return "too_large";
  const mime = file.type.trim().toLocaleLowerCase();
  const extension = file.name.split(".").at(-1)?.toLocaleLowerCase() ?? "";
  if (RECEIPT_MIME_TYPES.has(mime)) return null;
  if ((!mime || mime === "application/octet-stream") && RECEIPT_EXTENSIONS.has(extension)) {
    return null;
  }
  return "unsupported_type";
}

export function moneyStringToMinorUnits(value: string): number | null {
  const normalized = normalizeMoneyInput(value) ?? "";
  if (!/^\d+(?:\.\d{1,2})?$/.test(normalized)) return null;
  const [whole, fraction = ""] = normalized.split(".");
  const cents = Number(whole) * 100 + Number(fraction.padEnd(2, "0"));
  return Number.isSafeInteger(cents) ? cents : null;
}

export function minorUnitsToMoneyString(value: number): string {
  if (!Number.isSafeInteger(value) || value < 0) return "";
  return `${Math.floor(value / 100)}.${String(value % 100).padStart(2, "0")}`;
}

function percentageStringToBasisPoints(value: string): number | null {
  const normalized = value.trim().replace(",", ".");
  if (!/^\d+(?:\.\d{1,2})?$/.test(normalized)) return null;
  const [whole, fraction = ""] = normalized.split(".");
  const basisPoints = Number(whole) * 100 + Number(fraction.padEnd(2, "0"));
  return Number.isSafeInteger(basisPoints) && basisPoints <= 10_000 ? basisPoints : null;
}

export function calculateConciergeExpenseVat(net: string, vatRate: string): string {
  const netMinor = moneyStringToMinorUnits(net);
  const vatBasisPoints = percentageStringToBasisPoints(vatRate);
  if (netMinor === null || vatBasisPoints === null) return "";
  const vatMinorBigInt = (BigInt(netMinor) * BigInt(vatBasisPoints) + 5_000n) / 10_000n;
  if (vatMinorBigInt > BigInt(Number.MAX_SAFE_INTEGER)) return "";
  return minorUnitsToMoneyString(Number(vatMinorBigInt));
}

export function calculateConciergeExpenseGross(net: string, vatRate: string): string {
  const netMinor = moneyStringToMinorUnits(net);
  const vatMinor = moneyStringToMinorUnits(calculateConciergeExpenseVat(net, vatRate));
  if (netMinor === null || vatMinor === null) return "";
  return minorUnitsToMoneyString(netMinor + vatMinor);
}

export function calculateConciergeExpenseNetFromGross(gross: string, vatRate: string): string {
  const grossMinor = moneyStringToMinorUnits(gross);
  const vatBasisPoints = percentageStringToBasisPoints(vatRate);
  if (grossMinor === null || vatBasisPoints === null) return "";
  const divisor = BigInt(10_000 + vatBasisPoints);
  const netMinorBigInt = (BigInt(grossMinor) * 10_000n + divisor / 2n) / divisor;
  if (netMinorBigInt > BigInt(Number.MAX_SAFE_INTEGER)) return "";
  return minorUnitsToMoneyString(Number(netMinorBigInt));
}

export function calculateConciergeExpenseVatFromGross(gross: string, vatRate: string): string {
  const grossMinor = moneyStringToMinorUnits(gross);
  const netMinor = moneyStringToMinorUnits(calculateConciergeExpenseNetFromGross(gross, vatRate));
  if (grossMinor === null || netMinor === null || netMinor > grossMinor) return "";
  return minorUnitsToMoneyString(grossMinor - netMinor);
}

export type ConciergeExpenseConsequencePreview = {
  patientReceivableGross: string;
  providerLiabilityGross: string;
  companyPaidGross: string;
  patientReceivableAfterDelivery?: boolean;
};

export function conciergeExpenseConsequencePreview(
  paidBy: ConciergeExpensePaidBy,
  serviceDelivered: boolean,
  gross: string,
): ConciergeExpenseConsequencePreview {
  const amount = moneyStringToMinorUnits(gross);
  const normalized = amount === null ? "0.00" : minorUnitsToMoneyString(amount);
  if (paidBy === "patient") {
    return {
      patientReceivableGross: "0.00",
      providerLiabilityGross: "0.00",
      companyPaidGross: "0.00",
    };
  }
  if (paidBy === "agency") {
    return {
      patientReceivableGross: normalized,
      providerLiabilityGross: "0.00",
      companyPaidGross: normalized,
    };
  }
  return {
    patientReceivableGross: normalized,
    providerLiabilityGross: normalized,
    companyPaidGross: "0.00",
    patientReceivableAfterDelivery: !serviceDelivered,
  };
}
