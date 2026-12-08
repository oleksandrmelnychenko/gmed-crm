import { ApiRequestError } from "@/lib/api";
import { roundCents } from "@/lib/money";

type Bilingual = (ru: string, de: string) => string;

/** Server bounds for the reason of `POST /orders/{id}/status {status: "cancelled"}`. */
export const ORDER_CANCEL_REASON_MIN = 3;
export const ORDER_CANCEL_REASON_MAX = 1000;

/** What stays on a cancelled order as the basis for final billing or a refund. */
export type OrderCancellationSettlement = {
  currency: string;
  /** Delivered, approved and invoiced services plus third-party costs. */
  accrued_gross: number;
  /** Released non-advance invoices minus credit notes. */
  invoiced_gross: number;
  /** Issued advance invoices minus credit notes: apart from `invoiced_gross`. */
  advance_invoiced_gross: number;
  /** Cash received from the patient minus refunds. */
  paid_gross: number;
  /** accrued − paid: positive is still owed by the patient, negative is a refund. */
  balance_gross: number;
  /** accrued − invoiced: what still needs a (final) invoice. */
  uninvoiced_gross: number;
  /** Package overage nobody decided yet: outside the figures above. */
  pending_overage_gross: number;
  /** Released invoices billing services never delivered, not credited yet. */
  to_credit_gross: number;
  lines: Array<{ description: string; status: string; gross: number }>;
};

export type OrderCancellationSummary = {
  reason: string | null;
  cancelled_services: Array<{ id: string; description: string; quantity: string; gross: number }>;
  /** Every appointment cancelled with the order, upcoming and past. */
  cancelled_appointment_ids: string[];
  /** The past-dated unfinished ones among them. */
  cancelled_past_appointment_ids: string[];
  /** Past-dated unfinished appointments left open: in progress, or an interpreter is booked or reported. */
  kept_past_appointment_ids: string[];
  /** Open concierge services cancelled with the order. */
  cancelled_concierge_service_ids: string[];
  /** Partner bookings and billed services kept for the concierge's decision. */
  kept_concierge_service_ids: string[];
  closed_quotes: Array<{ id: string; quote_number: string; previous_status: string }>;
  rejected_amendment_ids: string[];
  settlement: OrderCancellationSettlement | null;
  /** Draft invoices that bill planned services: they are cancelled first (preview only). */
  draft_invoices: Array<{ id: string; total_gross: number; currency: string }>;
};

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function text(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : typeof value === "number" ? String(value) : fallback;
}

function amount(value: unknown): number {
  const parsed = typeof value === "number" ? value : Number(text(value));
  return Number.isFinite(parsed) ? parsed : 0;
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

export function normalizeOrderCancellationSettlement(
  value: unknown,
): OrderCancellationSettlement | null {
  if (!value || typeof value !== "object") return null;
  const source = record(value);
  return {
    currency: text(source.currency, "EUR") || "EUR",
    accrued_gross: amount(source.accrued_gross),
    invoiced_gross: amount(source.invoiced_gross),
    advance_invoiced_gross: amount(source.advance_invoiced_gross),
    paid_gross: amount(source.paid_gross),
    balance_gross: amount(source.balance_gross),
    uninvoiced_gross: amount(source.uninvoiced_gross),
    pending_overage_gross: amount(source.pending_overage_gross),
    to_credit_gross: amount(source.to_credit_gross),
    lines: list(source.lines).map((entry) => {
      const line = record(entry);
      return {
        description: text(line.description),
        status: text(line.status),
        gross: amount(line.gross),
      };
    }),
  };
}

export function normalizeOrderCancellationSummary(value: unknown): OrderCancellationSummary {
  const source = record(value);
  return {
    reason: typeof source.reason === "string" ? source.reason : null,
    cancelled_services: list(source.cancelled_services).map((entry) => {
      const service = record(entry);
      return {
        id: text(service.id),
        description: text(service.description),
        quantity: text(service.quantity, "1"),
        gross: amount(service.gross),
      };
    }),
    cancelled_appointment_ids: list(source.cancelled_appointment_ids).map((id) => text(id)),
    cancelled_past_appointment_ids: list(source.cancelled_past_appointment_ids).map((id) =>
      text(id),
    ),
    kept_past_appointment_ids: list(source.kept_past_appointment_ids).map((id) => text(id)),
    cancelled_concierge_service_ids: list(source.cancelled_concierge_service_ids).map((id) =>
      text(id),
    ),
    kept_concierge_service_ids: list(source.kept_concierge_service_ids).map((id) => text(id)),
    closed_quotes: list(source.closed_quotes).map((entry) => {
      const quote = record(entry);
      return {
        id: text(quote.id),
        quote_number: text(quote.quote_number),
        previous_status: text(quote.previous_status),
      };
    }),
    rejected_amendment_ids: list(source.rejected_amendment_ids).map((id) => text(id)),
    settlement: normalizeOrderCancellationSettlement(source.settlement),
    draft_invoices: list(source.draft_invoices).map((entry) => {
      const invoice = record(entry);
      return {
        id: text(invoice.id),
        total_gross: amount(invoice.total_gross),
        currency: text(invoice.currency, "EUR") || "EUR",
      };
    }),
  };
}

/**
 * The shown cancellation reason: staff text as typed, the reserved reasons of
 * a lead's order withdrawn by the failed-lead workflow in the staff language.
 */
export function orderCancellationReasonLabel(reason: string, lang: string): string {
  const de = lang === "de";
  if (reason === "lead_archived") {
    return de ? "Lead archiviert (Auftrag zurückgezogen)" : "Лид архивирован (заказ отозван)";
  }
  if (reason === "lead_deleted") {
    return de ? "Lead gelöscht und anonymisiert" : "Лид удалён и анонимизирован";
  }
  return reason;
}

/** Counts characters like the server does: Unicode scalars of the trimmed text. */
export function isValidOrderCancelReason(reason: string) {
  const length = Array.from(reason.trim()).length;
  return length >= ORDER_CANCEL_REASON_MIN && length <= ORDER_CANCEL_REASON_MAX;
}

/**
 * What the order's invoices (advance invoices included, credit notes taken
 * off) bill beyond what was rendered: Billing has to cancel it with a Storno
 * or credit note; invoices are never cancelled automatically. 0 when nothing
 * is over-invoiced (QA 2026-11-11, F7: «Расчёты закрыты» was shown while an
 * invoice for services never rendered stayed open).
 */
export function orderCancellationOverInvoiced(
  settlement: Pick<
    OrderCancellationSettlement,
    "accrued_gross" | "invoiced_gross" | "advance_invoiced_gross" | "to_credit_gross"
  > | null,
): number {
  if (!settlement) return 0;
  // The server's `to_credit`: released invoices billing services never
  // delivered. An advance invoice has no service lines: what issued advances
  // bill beyond the rendered amount has to be credited too, even when an
  // interim invoice already covers part of the rendered services.
  const advanceBeyondRendered = Math.max(
    0,
    settlement.advance_invoiced_gross - settlement.accrued_gross,
  );
  const over = roundCents(settlement.to_credit_gross + advanceBeyondRendered);
  return over >= 0.01 ? over : 0;
}

export type OrderCancellationBalance =
  | { kind: "to_bill"; amount: number }
  | { kind: "to_refund"; amount: number }
  | { kind: "settled"; amount: 0 };

/**
 * The final step after a cancellation: the patient still owes (bill it),
 * paid more than accrued (refund) or nothing is open.
 */
export function orderCancellationBalance(
  settlement: Pick<OrderCancellationSettlement, "balance_gross"> | null,
): OrderCancellationBalance {
  const balance = roundCents(settlement?.balance_gross ?? 0);
  if (balance >= 0.01) return { kind: "to_bill", amount: balance };
  if (balance <= -0.01) return { kind: "to_refund", amount: -balance };
  return { kind: "settled", amount: 0 };
}

/** The server's cancellation errors in the staff language. */
export function orderCancellationErrorMessage(error: unknown, tx: Bilingual): string {
  const message = error instanceof Error ? error.message : "";
  if (message === "A cancellation reason of 3 to 1000 characters is required") {
    return tx(
      `Укажите причину отмены (${ORDER_CANCEL_REASON_MIN}–${ORDER_CANCEL_REASON_MAX} символов).`,
      `Bitte einen Stornogrund angeben (${ORDER_CANCEL_REASON_MIN}–${ORDER_CANCEL_REASON_MAX} Zeichen).`,
    );
  }
  if (/^Order status cannot change from \w+ to cancelled$/.test(message)) {
    return tx(
      "Заказ уже завершён или отменён — отменить его нельзя.",
      "Der Auftrag ist bereits abgeschlossen oder storniert und kann nicht storniert werden.",
    );
  }
  if (error instanceof ApiRequestError && error.status === 403) {
    return tx(
      "Недостаточно прав, чтобы отменить заказ.",
      "Für das Stornieren des Auftrags fehlen die Berechtigungen.",
    );
  }
  return message || tx("Не удалось отменить заказ.", "Der Auftrag konnte nicht storniert werden.");
}
