import { useRef, useState } from "react";

import { StaffLink } from "@/components/staff-link";
import { useLang } from "@/lib/i18n";

import { updateInvoiceRelatedOrder } from "../data/invoice-api";
import { localizeInvoiceError } from "../model/invoice-errors";
import { invoiceRelatedOrder, relatedOrderLabel } from "../model/related-order";
import type { InvoiceItem, OrderOption } from "../model/types";
import { RelatedOrderPicker } from "./related-order-picker";

/**
 * The order a counterparty invoice was earned on (owner 2026-12-07):
 * internal, never printed. Billing sets, changes or removes it in every
 * status and the choice is saved at once; the others only read it.
 */
export function CounterpartyOrderLink({ invoice, canManage, onUpdated }: {
  invoice: InvoiceItem;
  canManage: boolean;
  onUpdated: (invoice: InvoiceItem) => void;
}) {
  const { lang, t } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const linked = invoiceRelatedOrder(invoice);

  async function save(order: OrderOption | null) {
    if (inFlight.current || (order?.id ?? "") === (linked?.id ?? "")) return;
    inFlight.current = true;
    setSaving(true);
    setError(null);
    try {
      onUpdated(await updateInvoiceRelatedOrder(invoice.id, order?.id ?? null));
    } catch (failure) {
      setError(localizeInvoiceError(failure, lang, t.common_error, invoice.currency));
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  }

  const orderLink = linked && linked.patient_id ? (
    <StaffLink
      className="shrink-0 text-xs font-medium text-primary hover:underline"
      to={`/orders?order=${encodeURIComponent(linked.id)}&patient=${encodeURIComponent(linked.patient_id)}`}
      data-testid="invoice-related-order-open"
    >
      {tx("Открыть", "Öffnen")}
    </StaffLink>
  ) : null;

  if (!canManage) {
    return (
      <span className="inline-flex min-w-0 flex-wrap items-center justify-end gap-x-2" data-testid="invoice-related-order">
        <span className="min-w-0 break-words">{linked ? relatedOrderLabel(linked) : tx("Без заказа", "Ohne Auftrag")}</span>
        {orderLink}
      </span>
    );
  }

  return (
    <span className="flex min-w-0 flex-col items-end gap-1" data-testid="invoice-related-order">
      <span className="flex w-full min-w-0 items-center justify-end gap-2">
        <RelatedOrderPicker
          data-testid="invoice-related-order-select"
          className="min-w-0 flex-1"
          value={linked}
          disabled={saving}
          onChange={(order) => void save(order)}
        />
        {orderLink}
      </span>
      {error ? <span role="alert" className="text-xs font-normal text-destructive">{error}</span> : null}
    </span>
  );
}
