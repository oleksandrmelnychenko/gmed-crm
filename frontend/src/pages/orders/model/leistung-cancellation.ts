import { ApiRequestError } from "@/lib/api";
import { BILLING_API_ERROR_KEYS } from "@/lib/billing-api-errors";
import {
  billingReversalBlockedMessage,
  billingReversalFinanceHint,
  type BillingReversalBlockedReason,
} from "@/lib/billing-reversal";

import type { Leistung } from "./types";

type Bilingual = (ru: string, de: string) => string;

export const LEISTUNG_CANCEL_REASON_MIN = 3;
export const LEISTUNG_CANCEL_REASON_MAX = 1000;

const LOCALIZED_TRANSPORT_CODES = new Set(["aborted", "network", "timeout", "rate_limited"]);

export function leistungCancelReasonLength(reason: string) {
  return Array.from(reason.trim()).length;
}

export function isValidLeistungCancelReason(reason: string) {
  const length = leistungCancelReasonLength(reason);
  return length >= LEISTUNG_CANCEL_REASON_MIN && length <= LEISTUNG_CANCEL_REASON_MAX;
}

export function canCancelLeistung(
  leistung: Pick<Leistung, "status">,
  canCancelOrderServices: boolean,
) {
  return (
    canCancelOrderServices &&
    ["planned", "delivered", "approved", "invoiced"].includes(leistung.status)
  );
}

export function leistungCancelReasonHint(tx: Bilingual) {
  return tx(
    `Укажите причину отмены (${LEISTUNG_CANCEL_REASON_MIN}–${LEISTUNG_CANCEL_REASON_MAX} символов).`,
    `Bitte einen Stornogrund angeben (${LEISTUNG_CANCEL_REASON_MIN}–${LEISTUNG_CANCEL_REASON_MAX} Zeichen).`,
  );
}

function billingReversalErrorMessageIfKnown(error: ApiRequestError, tx: Bilingual) {
  const code = typeof error.body?.code === "string" ? error.body.code : "";
  if (code === "order_service_cancel_requires_credit_note") {
    return tx(
      "Услуга уже в выпущенном счёте: подтвердите выставление кредит-ноты.",
      "Die Leistung ist bereits abgerechnet: Bitte die Gutschrift bestätigen.",
    );
  }
  return billingReversalBlockedMessage({ blocked_reason: code as BillingReversalBlockedReason }, tx);
}

export function isStaleLeistungCancelError(error: unknown) {
  return error instanceof ApiRequestError && (error.status === 409 || error.status === 404);
}

export function leistungCancelErrorMessage(error: unknown, tx: Bilingual) {
  if (error instanceof ApiRequestError) {
    const code = typeof error.body?.code === "string" ? error.body.code : "";
    const creditCode = typeof error.body?.error === "string" ? error.body.error : "";
    if (creditCode === "credit_note_balance_rules") {
      return tx(
        "Кредит-нота превышает сумму, которую можно скорректировать по счёту. Обновите данные и проверьте счёт.",
        "Die Gutschrift übersteigt den korrigierbaren Betrag der Rechnung. Bitte neu laden und die Rechnung prüfen.",
      );
    }
    if (creditCode === "credit_note_below_applied_advance") {
      return tx(
        "Аванс уже зачтён в финальный счёт: сначала скорректируйте финальный счёт.",
        "Die Anzahlung ist in die Schlussrechnung eingerechnet: zuerst die Schlussrechnung korrigieren.",
      );
    }
    if (creditCode && creditCode in BILLING_API_ERROR_KEYS && error.message.trim()) {
      return error.message;
    }
    switch (error.status) {
      case 409: {
        const specific = billingReversalErrorMessageIfKnown(error, tx);
        if (specific) return specific;
        return tx(
          "Услугу уже нельзя отменить в этом виде. Данные заказа обновлены.",
          "Die Leistung kann so nicht mehr storniert werden. Die Auftragsdaten wurden aktualisiert.",
        );
      }
      case 422:
        if (!creditCode || code === "order_service_cancel_reason") {
          return leistungCancelReasonHint(tx);
        }
        break;
      case 403:
        if (code === "order_service_reversal_requires_finance") {
          return billingReversalFinanceHint(tx);
        }
        return tx(
          "Недостаточно прав для отмены услуги в этом заказе.",
          "Keine Berechtigung, Leistungen in diesem Auftrag zu stornieren.",
        );
      case 404:
        return tx(
          "Услуга не найдена. Данные заказа обновлены.",
          "Die Leistung wurde nicht gefunden. Die Auftragsdaten wurden aktualisiert.",
        );
      default:
        break;
    }
    if (error.code && LOCALIZED_TRANSPORT_CODES.has(error.code) && error.message.trim()) {
      return error.message;
    }
  }
  return tx("Не удалось отменить услугу.", "Die Leistung konnte nicht storniert werden.");
}

export type LeistungCancellationNote = {
  cancelledAt: string | null;
  reason: string | null;
};

export function leistungCancellationNote(
  leistung: Pick<Leistung, "status" | "cancelled_at" | "cancellation_reason">,
): LeistungCancellationNote | null {
  if (leistung.status !== "cancelled") return null;
  return {
    cancelledAt: leistung.cancelled_at?.trim() || null,
    reason: leistung.cancellation_reason?.trim() || null,
  };
}
