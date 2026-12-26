import { parseMoneyInput } from "@/lib/money";

import { blankFreeFormLine, type DraftFreeFormLineForm } from "./draft-editor";
import type { InvoiceDocumentLanguage, TaxProfileOption } from "./types";

/** What GMED paid a clinic or doctor for the patient and passes on unchanged. */
export type ProviderCostForm = {
  key: string;
  provider: string;
  invoiceNumber: string;
  date: string;
  /** Gross, as it stands on the provider's invoice. */
  amount: string;
};

export const blankProviderCost = (key: string): ProviderCostForm => ({ key, provider: "", invoiceNumber: "", date: "", amount: "" });

export function providerCostIncomplete(cost: ProviderCostForm): boolean {
  const amount = parseMoneyInput(cost.amount);
  return !cost.provider.trim() || !Number.isFinite(amount) || amount <= 0;
}

const INVOICE_WORD: Record<InvoiceDocumentLanguage, string> = { de: "Rechnung", en: "Invoice", ru: "счёт" };

/** Passed-through costs carry no VAT of ours: the amount goes on as it was paid. */
export function providerCostLine(
  cost: ProviderCostForm,
  profiles: readonly TaxProfileOption[],
  language: InvoiceDocumentLanguage,
): DraftFreeFormLineForm {
  const number = cost.invoiceNumber.trim();
  const profile = profiles.find((item) => item.is_active !== false && item.vat_category === "pass_through");
  return {
    ...blankFreeFormLine(cost.key),
    description: [cost.provider.trim(), number && `${INVOICE_WORD[language] ?? INVOICE_WORD.de} ${number}`].filter(Boolean).join(", "),
    serviceDate: cost.date,
    unitPriceNet: cost.amount,
    taxProfileId: profile?.id ?? "",
    vatRate: "0",
    vatCategory: "pass_through",
  };
}
