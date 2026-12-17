import { StatusBadge } from "@/components/record-workspace/recipes/status-badge";
import { useLang } from "@/lib/i18n";

import {
  invoicePayerLabel,
  invoicePayerTone,
  type DocumentInvoicePayer,
} from "../model/document-invoice-payer";

export function DocumentInvoicePayerBadge({ payer }: { payer?: DocumentInvoicePayer | null }) {
  const { lang } = useLang();
  const label = invoicePayerLabel(payer, lang);
  return payer && label ? <StatusBadge tone={invoicePayerTone(payer)}>{label}</StatusBadge> : null;
}
