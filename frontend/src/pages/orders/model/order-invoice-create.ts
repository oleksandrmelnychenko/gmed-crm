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

export function orderInvoiceUnavailableMessage(
  quotes: ReadonlyArray<QuoteOption>,
  invoiceType: InvoiceType,
  lang: "de" | "ru",
): string | null {
  if (quotes.some((quote) => isQuoteAvailableForInvoice(quote, invoiceType))) return null;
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
