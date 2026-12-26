import { moneyInputText } from "@/lib/money";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { serviceBillingUnitLabel } from "@/pages/orders/model/order-service-presentation";

import { blankFreeFormLine, type DraftFreeFormLineForm } from "./draft-editor";
import type { InvoiceDocumentLanguage, TaxProfileOption } from "./types";

export type CatalogServicePick = { service: AgencyServiceItem; unitPrice: unknown; vatRate: unknown };

/** A service of the catalogue as an invoice line, in the language of the document. */
export function catalogServiceLine(
  key: string,
  { service, unitPrice, vatRate }: CatalogServicePick,
  profiles: readonly TaxProfileOption[],
  language: InvoiceDocumentLanguage,
): DraftFreeFormLineForm {
  const rate = Number(vatRate) || 0;
  const russian = language === "ru";
  const line = {
    ...blankFreeFormLine(key),
    description: (russian && service.name_ru?.trim()) || service.service_name,
    unit: serviceBillingUnitLabel(service.unit_label, (ru, de) => (russian ? ru : de)),
    unitPriceNet: moneyInputText(unitPrice),
    vatRate: String(rate).replace(".", ","),
    vatCategory: rate === 0 ? "exempt" : rate === 7 ? "reduced" : "standard",
  };
  // Own services are never passed-through costs, also at 0 %.
  const profile = profiles.find((item) =>
    item.is_active !== false && Number(item.vat_rate) === rate && item.vat_category === line.vatCategory);
  return profile ? { ...line, taxProfileId: profile.id } : line;
}
