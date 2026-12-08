import { blankCreateForm, createInvoiceLineSelection } from "@/pages/invoices/model/invoice-model";
import type { CreateForm, InvoiceType, QuoteOption } from "@/pages/invoices/model/types";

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
