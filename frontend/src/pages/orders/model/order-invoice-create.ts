import {
  blankCreateForm,
  createInvoiceLineSelection,
  isQuoteAvailableForInvoice,
  quoteHeldByDraft,
  quoteUnavailableReason,
} from "@/pages/invoices/model/invoice-model";
import type { CreateForm, InvoiceType, QuoteOption } from "@/pages/invoices/model/types";

const INVOICE_TYPE_LABELS: Record<InvoiceType, { ru: string; de: string }> = {
  advance: { ru: "Аванс", de: "Anzahlung" },
  interim: { ru: "Промежуточный счёт", de: "Zwischenrechnung" },
  final: { ru: "Итоговый счёт", de: "Schlussrechnung" },
};

/**
 * Why «Аванс», «Промежуточный» or «Итоговый счёт» of the order cannot bill
 * anything now, or null when one of the order's quotes can be billed with
 * that type (the quotes the create dialog offers, `isQuoteAvailableForInvoice`).
 * The buttons opened an empty dialog without a reason, e.g. after the final
 * invoice (QA 2026-12-08, T4-09); a blocked quote names its reason.
 */
export function orderInvoiceUnavailableMessage(
  quotes: ReadonlyArray<QuoteOption>,
  invoiceType: InvoiceType,
  lang: "de" | "ru",
): string | null {
  if (quotes.some((quote) => isQuoteAvailableForInvoice(quote, invoiceType))) return null;
  // A quote held by an unreleased draft: the dialog names that draft and
  // opens it (owner 2026-11-28), so it still opens.
  if (quotes.some((quote) => quoteHeldByDraft(quote, invoiceType))) return null;
  const de = lang === "de";
  if (quotes.length === 0) {
    return de ? "Zum Auftrag gibt es noch keinen Kostenvoranschlag." : "По заказу ещё нет сметы.";
  }
  const label = INVOICE_TYPE_LABELS[invoiceType]?.[lang] ?? invoiceType;
  const blocked = quotes
    .map((quote) => {
      const reason = quoteUnavailableReason(quote, invoiceType, lang);
      return reason ? `${quote.quote_number}: ${reason}` : null;
    })
    .find((reason): reason is string => Boolean(reason));
  const message = de
    ? `${label}: Aus den Kostenvoranschlägen des Auftrags ist derzeit nichts abzurechnen.`
    : `${label}: по сметам заказа сейчас нечего выставить.`;
  return blocked ? `${message} ${blocked}.` : message;
}

/**
 * The create form the order's «Счета пациенту» tab opens with: the quote's
 * open positions selected with their quantities, as on /invoices (QA
 * 2026-12-08, T4-02: «Итоговый счёт» opened with empty quantities).
 */
export function orderInvoiceCreateForm(
  quote: Pick<QuoteOption, "id" | "line_items" | "delivered_services_outside_quote"> | null,
  invoiceType: InvoiceType,
): CreateForm {
  return {
    ...blankCreateForm(quote?.id ?? ""),
    invoiceType,
    ...(quote
      ? createInvoiceLineSelection(
          quote.line_items ?? [],
          invoiceType,
          quote.delivered_services_outside_quote ?? [],
        )
      : {}),
  };
}
