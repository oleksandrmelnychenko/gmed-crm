const MONEY_FORMATTERS = new Map<string, Intl.NumberFormat>();

function moneyFormatter(currency: string) {
  const cached = MONEY_FORMATTERS.get(currency);
  if (cached) return cached;
  const formatter = new Intl.NumberFormat("de-DE", {
    style: "currency",
    currency,
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  MONEY_FORMATTERS.set(currency, formatter);
  return formatter;
}

export function toCents(value: number): number {
  if (!Number.isFinite(value)) return Number.NaN;
  const cents = Math.round(Number((Math.abs(value) * 100).toPrecision(15)));
  return value < 0 && cents !== 0 ? -cents : cents;
}

export function roundCents(value: number): number {
  if (!Number.isFinite(value)) return value;
  return toCents(value) / 100;
}

export function sameCents(left: number, right: number): boolean {
  return toCents(left) === toCents(right);
}

export function normalizeMoneyInput(value: string): string | null {
  const compact = value.trim().replace(/\s/gu, "");
  if (/^-?[1-9]\d{0,2}(?:\.\d{3})+(?:,\d{1,2})?$/u.test(compact)) {
    return compact.replace(/\./gu, "").replace(",", ".");
  }
  return /^-?\d+(?:[.,]\d{1,2})?$/u.test(compact) ? compact.replace(",", ".") : null;
}

export function moneyInputText(value: unknown): string {
  if (value === null || value === undefined || value === "") return "";
  const amount = Number(value);
  return Number.isFinite(amount) ? amount.toFixed(2).replace(".", ",") : String(value);
}

export function parseMoneyInput(value: string): number {
  const normalized = normalizeMoneyInput(value);
  return normalized === null ? Number.NaN : Number(normalized);
}

export type MoneyInputProblem = "unreadable" | "not_positive" | "negative";

export function moneyInputProblem(
  value: string,
  options: { allowZero?: boolean; allowNegative?: boolean } = {},
): MoneyInputProblem | null {
  if (value.trim() === "") return null;
  const amount = parseMoneyInput(value);
  if (Number.isNaN(amount)) return "unreadable";
  if (amount < 0 && !options.allowNegative) return options.allowZero ? "negative" : "not_positive";
  if (amount === 0 && !options.allowZero) return "not_positive";
  return null;
}

const MONEY_INPUT_MESSAGES: Record<"ru" | "de", Record<MoneyInputProblem, string>> = {
  ru: {
    unreadable: "Введите сумму числом, например 119,00 или 1.234,56.",
    not_positive: "Введите сумму больше нуля, например 119,00.",
    negative: "Сумма не может быть отрицательной.",
  },
  de: {
    unreadable: "Bitte den Betrag als Zahl eingeben, z. B. 119,00 oder 1.234,56.",
    not_positive: "Bitte einen Betrag größer als null eingeben, z. B. 119,00.",
    negative: "Der Betrag darf nicht negativ sein.",
  },
};

export function moneyInputMessage(problem: MoneyInputProblem, lang: string): string {
  return MONEY_INPUT_MESSAGES[lang === "de" ? "de" : "ru"][problem];
}

export function moneyInputPayload(value: string): string | null {
  if (value.trim() === "") return null;
  return normalizeMoneyInput(value);
}

export type MoneyLineAmounts = { net: number; vat: number; gross: number };

export function moneyLineDiscount(quantity: number, unitPriceNet: number, discountPercent = 0): number {
  const listNet = roundCents(quantity * unitPriceNet);
  if (!Number.isFinite(discountPercent) || discountPercent <= 0) return 0;
  if (discountPercent >= 100) return listNet;
  return roundCents((listNet * discountPercent) / 100);
}

export function moneyLineAmounts(
  quantity: number,
  unitPriceNet: number,
  vatRatePercent: number,
  discountPercent = 0,
): MoneyLineAmounts {
  const net = roundCents(roundCents(quantity * unitPriceNet) - moneyLineDiscount(quantity, unitPriceNet, discountPercent));
  const vat = roundCents((net * vatRatePercent) / 100);
  return { net, vat, gross: roundCents(net + vat) };
}

export function parseDiscountPercent(value: unknown): number | null {
  const text = String(value ?? "").trim().replace(",", ".");
  if (text === "") return 0;
  if (!/^[0-9]{1,3}([.][0-9]{1,2})?$/.test(text)) return null;
  const numeric = Number(text);
  return numeric >= 0 && numeric <= 100 ? numeric : null;
}

export function moneyLinePartAmounts(part: {
  quantity: number;
  unitPriceNet: number;
  vatRatePercent: number;
  lineQuantity: number;
  billedQuantity: number;
  lineNet: number;
  lineGross: number;
  billedNet: number;
  billedGross: number;
  discountPercent?: number;
}): MoneyLineAmounts {
  const own = moneyLineAmounts(part.quantity, part.unitPriceNet, part.vatRatePercent, part.discountPercent ?? 0);
  if (![part.lineNet, part.lineQuantity].every(Number.isFinite)) return own;
  const billedNet = Number.isFinite(part.billedNet) ? part.billedNet : 0;
  const billedQuantity = Number.isFinite(part.billedQuantity) ? part.billedQuantity : 0;
  const restNet = Math.max(roundCents(part.lineNet - billedNet), 0);
  const completes = toCents(billedQuantity + part.quantity) >= toCents(part.lineQuantity);
  const net = completes ? restNet : Math.min(own.net, restNet);
  return amountsOfNet(net, part.vatRatePercent);
}

function amountsOfNet(net: number, vatRatePercent: number): MoneyLineAmounts {
  const vat = roundCents((net * vatRatePercent) / 100);
  return { net, vat, gross: roundCents(net + vat) };
}

export function moneyFinalLinePartAmounts(part: Parameters<typeof moneyLinePartAmounts>[0]): MoneyLineAmounts {
  const billedQuantity = Number.isFinite(part.billedQuantity) ? part.billedQuantity : 0;
  const total = toCents(billedQuantity + part.quantity);
  if (!Number.isFinite(part.lineQuantity) || total <= toCents(part.lineQuantity)) return moneyLinePartAmounts(part);
  if (billedQuantity <= 0) return moneyLineAmounts(part.quantity, part.unitPriceNet, part.vatRatePercent, part.discountPercent ?? 0);
  const within = Math.max(0, roundCents(part.lineQuantity - billedQuantity));
  const billedNet = Number.isFinite(part.billedNet) ? part.billedNet : 0;
  const restNet = within > 0 && Number.isFinite(part.lineNet)
    ? Math.max(roundCents(part.lineNet - billedNet), 0)
    : within > 0
      ? moneyLineAmounts(within, part.unitPriceNet, part.vatRatePercent, part.discountPercent ?? 0).net
      : 0;
  const excessNet = moneyLineAmounts(roundCents(part.quantity - within), part.unitPriceNet, part.vatRatePercent, part.discountPercent ?? 0).net;
  return amountsOfNet(roundCents(restNet + excessNet), part.vatRatePercent);
}

function moneyNumber(value: unknown): number {
  const numeric =
    typeof value === "number"
      ? value
      : Number(String(value ?? "").trim().replace(",", "."));
  return Number.isFinite(numeric) ? numeric : 0;
}

export function formatMoneyAmount(value: unknown, currency = "EUR"): string {
  return moneyFormatter(currency).format(moneyNumber(value));
}

const MONEY_NUMBER = new Intl.NumberFormat("de-DE", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

function isEuro(currency: string | null | undefined): boolean {
  const code = (currency ?? "").trim().toUpperCase();
  return code === "" || code === "EUR";
}

export function formatMoneyLabel(value: unknown, currency?: string | null): string {
  if (isEuro(currency)) return formatMoneyAmount(value, "EUR");
  return `${MONEY_NUMBER.format(moneyNumber(value))}\u00a0${(currency ?? "").trim().toUpperCase()}`;
}

const RECOGNIZED_MONEY_NUMBER = new Intl.NumberFormat("de-DE", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 4,
});

export function formatRecognizedMoney(value: unknown, currency?: string | null): string {
  const raw = String(value ?? "").trim();
  if (!raw) return "";
  const numeric = Number(raw.replace(",", "."));
  const code = (currency ?? "").trim().toUpperCase();
  const unit = isEuro(currency) ? "€" : code;
  if (!Number.isFinite(numeric)) return code ? `${raw} ${code}` : raw;
  return `${RECOGNIZED_MONEY_NUMBER.format(numeric)}\u00a0${unit}`;
}

export function formatMoneyRange(minimum: unknown, maximum: unknown, currency?: string | null): string {
  return `${MONEY_NUMBER.format(moneyNumber(minimum))} – ${formatMoneyLabel(maximum, currency)}`;
}
