import { ApiRequestError } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";

import type {
  TerminationSettlement,
  TerminationSettlementLine,
  TerminationSettlementStatus,
} from "./api";

/** Amounts below half a cent count as zero (decimal strings may carry noise). */
const EPSILON = 0.005;

export type SettlementBalanceTone = "owed" | "refund" | "even";

/** Parses a decimal string ("749.7", "-12,50") into a number; invalid → 0. */
export function toAmount(value: unknown): number {
  if (typeof value === "number") return Number.isFinite(value) ? value : 0;
  const numeric = Number(String(value ?? "").trim().replace(",", "."));
  return Number.isFinite(numeric) ? numeric : 0;
}

export function isPositiveAmount(value: unknown) {
  return toAmount(value) >= EPSILON;
}

/** Positive balance = patient owes, negative = refund due, zero = settled even. */
export function settlementBalanceTone(balance: unknown): SettlementBalanceTone {
  const amount = toAmount(balance);
  if (amount >= EPSILON) return "owed";
  if (amount <= -EPSILON) return "refund";
  return "even";
}

export function settlementBalanceLabel(balance: unknown, currency: string, lang: Lang) {
  const de = lang === "de";
  const tone = settlementBalanceTone(balance);
  const amount = formatMoneyAmount(Math.abs(toAmount(balance)), currency || "EUR");
  if (tone === "owed") return de ? `Patient schuldet ${amount}` : `Пациент должен ${amount}`;
  if (tone === "refund") return de ? `Erstattung an Patient ${amount}` : `Вернуть пациенту ${amount}`;
  return de ? `Ausgeglichen: ${amount}` : `Итог: ${amount}`;
}

export function settlementBalanceClass(balance: unknown) {
  switch (settlementBalanceTone(balance)) {
    case "owed":
      return "text-amber-700";
    case "refund":
      return "text-rose-700";
    default:
      return "text-emerald-700";
  }
}

export function settlementStatusLabel(status: TerminationSettlementStatus, lang: Lang) {
  if (status === "settled") return lang === "de" ? "Abgeschlossen" : "Закрыт";
  return lang === "de" ? "Offen" : "Открыт";
}

const INVOICE_STATUS_LABELS: Record<string, [ru: string, de: string]> = {
  draft: ["Черновик", "Entwurf"],
  sent: ["Отправлен", "Versendet"],
  partially_paid: ["Частично оплачен", "Teilweise bezahlt"],
  paid: ["Оплачен", "Bezahlt"],
  overdue: ["Просрочен", "Überfällig"],
  cancelled: ["Отменён", "Storniert"],
};

export function finalInvoiceStatusLabel(status: string, lang: Lang) {
  const labels = INVOICE_STATUS_LABELS[status];
  if (!labels) return status;
  return lang === "de" ? labels[1] : labels[0];
}

// Same wording as the order page (service lines) and the supplier invoices
// (third-party costs), so a status reads the same everywhere.
const SERVICE_LINE_STATUS_LABELS: Record<string, [ru: string, de: string]> = {
  planned: ["Запланировано", "Geplant"],
  delivered: ["Оказано", "Erbracht"],
  approved: ["Утверждено", "Freigegeben"],
  invoiced: ["Выставлен счёт", "Abgerechnet"],
  cancelled: ["Отменено", "Storniert"],
};

const SUPPLIER_INVOICE_STATUS_LABELS: Record<string, [ru: string, de: string]> = {
  expected: ["Ожидается", "Erwartet"],
  received: ["На проверке", "Zu prüfen"],
  approved: ["К оплате", "Zu zahlen"],
  overdue: ["Просрочен", "Überfällig"],
  paid: ["Оплачен", "Bezahlt"],
  cancelled: ["Отменён", "Storniert"],
};

export function settlementLineStatusLabel(
  line: Pick<TerminationSettlementLine, "status" | "due_in_full"> &
    Partial<Pick<TerminationSettlementLine, "source">>,
  lang: Lang,
) {
  if (line.due_in_full) return lang === "de" ? "Pauschale, voll fällig" : "Паушал, полностью";
  const map =
    line.source === "third_party_cost" ? SUPPLIER_INVOICE_STATUS_LABELS : SERVICE_LINE_STATUS_LABELS;
  const labels = map[line.status];
  if (!labels) return line.status;
  return lang === "de" ? labels[1] : labels[0];
}

export function countDueInFull(lines: TerminationSettlementLine[]) {
  return lines.filter((line) => line.due_in_full).length;
}

/**
 * "Create final invoice" needs an open settlement with something to bill now,
 * or its final invoice draft (the server returns the existing draft).
 */
export function canCreateFinalInvoice(
  settlement: Pick<TerminationSettlement, "status" | "current"> & {
    final_invoice?: TerminationSettlement["final_invoice"];
  },
) {
  if (settlement.status !== "open") return false;
  if (settlement.final_invoice?.status === "draft") return true;
  return isPositiveAmount(settlement.current.billable_gross ?? settlement.current.uninvoiced_gross);
}

/** Amount the final invoice will bill, for the action label. */
export function finalInvoiceAmount(settlement: Pick<TerminationSettlement, "current">) {
  return toAmount(settlement.current.billable_gross ?? settlement.current.uninvoiced_gross);
}

export const FORCE_SETTLE_NOTE_MIN = 3;

export function isValidForceNote(note: string) {
  return note.trim().length >= FORCE_SETTLE_NOTE_MIN;
}

const SETTLEMENT_WARNING_LABELS: Record<string, [ru: string, de: string]> = {
  order_service_amount_invalid: [
    "Хотя бы одна услуга содержит некорректную сумму. Итоги расчёта могут быть неполными.",
    "Mindestens eine Leistung enthält einen ungültigen Betrag. Die Abrechnungssummen sind möglicherweise unvollständig.",
  ],
  order_service_currency_mismatch: [
    "Хотя бы одна услуга имеет другую валюту, чем заказ. Итоги расчёта могут быть неполными.",
    "Mindestens eine Leistung hat eine andere Währung als der Auftrag. Die Abrechnungssummen können unvollständig sein.",
  ],
  external_invoice_currency_mismatch: [
    "Хотя бы один счёт партнёра имеет другую валюту, чем заказ. Расходы третьих лиц могут быть учтены не полностью.",
    "Mindestens eine Partnerrechnung hat eine andere Währung als der Auftrag. Fremdkosten können unvollständig berücksichtigt sein.",
  ],
  unmatched_invoice_lines: [
    "Хотя бы одна строка счёта не соотносится ни с одной услугой заказа. Проверьте счета этого заказа перед закрытием расчёта.",
    "Mindestens eine Rechnungsposition lässt sich keiner Auftragsleistung zuordnen. Prüfen Sie die Rechnungen dieses Auftrags vor dem Abschluss.",
  ],
};

/** Translates backend warning codes of a termination settlement into RU/DE copy. */
export function settlementWarningLabel(warning: string, lang: Lang): string {
  const labels = SETTLEMENT_WARNING_LABELS[warning];
  if (labels) return lang === "de" ? labels[1] : labels[0];
  return lang === "de"
    ? "Abweichung bei der Berechnung erkannt. Bitte prüfen Sie Leistungen und Rechnungen dieses Auftrags."
    : "Обнаружено расхождение при расчёте. Проверьте услуги и счета этого заказа.";
}

/** User-facing message for final-invoice / settle failures. */
export function settlementActionErrorMessage(error: unknown, lang: Lang, fallback: string) {
  const de = lang === "de";
  if (error instanceof ApiRequestError) {
    const code = typeof error.body?.error === "string" ? error.body.error : error.code;
    if (code === "nothing_to_invoice") {
      return de
        ? "Es gibt keinen noch nicht berechneten Betrag."
        : "Нет невыставленной суммы для финального счёта.";
    }
    if (code === "termination_settlement_not_balanced") {
      return de
        ? "Die Abrechnung ist noch nicht ausgeglichen: Saldo und nicht berechneter Betrag müssen 0 sein."
        : "Расчёт ещё не сведён: остаток и невыставленная сумма должны быть равны 0.";
    }
    if (error.status === 409) {
      const serverMessage = (
        typeof error.body?.message === "string" ? error.body.message : error.message
      ).toLowerCase();
      if (serverMessage.includes("already closed")) {
        return de ? "Die Abrechnung ist bereits abgeschlossen." : "Расчёт уже закрыт.";
      }
      if (serverMessage.includes("third-party invoice")) {
        return de
          ? "Eine Fremdrechnung ist bereits in einem anderen Entwurf enthalten. Bitte neu laden und erneut versuchen."
          : "Входящий счёт уже включён в другой черновик. Обновите страницу и повторите.";
      }
      return de
        ? "Die Daten des Auftrags oder der Rechnungen haben sich geändert. Bitte neu laden und erneut versuchen."
        : "Данные заказа или счетов изменились. Обновите страницу и повторите.";
    }
    if (error.status === 403) {
      return de ? "Keine Berechtigung für diese Aktion." : "Нет прав на это действие.";
    }
  }
  return fallback;
}
