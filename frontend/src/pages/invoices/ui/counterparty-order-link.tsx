import { useEffect, useRef, useState } from "react";

import { StaffLink } from "@/components/staff-link";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useLang } from "@/lib/i18n";

import { searchOrderOptions, updateInvoiceRelatedOrder } from "../data/invoice-api";
import { localizeInvoiceError } from "../model/invoice-errors";
import { relatedOrderOptions, relatedOrderLabel } from "../model/related-order";
import type { InvoiceItem, OrderOption } from "../model/types";

/**
 * The order a counterparty invoice was earned on (owner 2026-12-07):
 * internal, never printed. Billing sets, changes or removes it in every
 * status; the others only read it.
 */
export function CounterpartyOrderLink({ invoice, canManage, onUpdated }: {
  invoice: InvoiceItem;
  canManage: boolean;
  onUpdated: (invoice: InvoiceItem) => void;
}) {
  const { lang, t } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [search, setSearch] = useState("");
  const [lookup, setLookup] = useState<{ query: string; items: OrderOption[]; error: boolean } | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const query = search.trim();
  const ready = lookup?.query === query;
  const options = relatedOrderOptions(invoice, ready ? lookup.items : []);
  const linkedId = invoice.related_order_id ?? "";
  const noOrder = tx("Без заказа", "Ohne Auftrag");

  useEffect(() => {
    if (!canManage) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      void searchOrderOptions(query, controller.signal)
        .then((items) => {
          if (!controller.signal.aborted) setLookup({ query, items, error: false });
        })
        .catch(() => {
          if (!controller.signal.aborted) setLookup({ query, items: [], error: true });
        });
    }, 200);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [canManage, query]);

  async function save(orderId: string) {
    if (inFlight.current || orderId === linkedId) return;
    inFlight.current = true;
    setSaving(true);
    setError(null);
    try {
      onUpdated(await updateInvoiceRelatedOrder(invoice.id, orderId || null));
    } catch (failure) {
      setError(localizeInvoiceError(failure, lang, t.common_error, invoice.currency));
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  }

  const orderLink = linkedId && invoice.related_order_patient_id ? (
    <StaffLink
      className="shrink-0 text-xs font-medium text-primary hover:underline"
      to={`/orders?order=${encodeURIComponent(linkedId)}&patient=${encodeURIComponent(invoice.related_order_patient_id)}`}
      data-testid="invoice-related-order-open"
    >
      {tx("Открыть", "Öffnen")}
    </StaffLink>
  ) : null;

  if (!canManage) {
    return (
      <span className="inline-flex min-w-0 flex-wrap items-center justify-end gap-x-2" data-testid="invoice-related-order">
        <span className="min-w-0 break-words">{linkedId ? relatedOrderLabel(invoice) : noOrder}</span>
        {orderLink}
      </span>
    );
  }

  return (
    <span className="flex min-w-0 flex-col items-end gap-1" data-testid="invoice-related-order">
      <span className="flex w-full min-w-0 items-center justify-end gap-2">
        <NativeComboboxSelect
          aria-label={tx("Заказ", "Auftrag")}
          data-testid="invoice-related-order-select"
          className="min-w-0 flex-1"
          value={linkedId}
          selectedLabel={linkedId ? relatedOrderLabel(invoice) : undefined}
          disabled={saving}
          onSearchChange={setSearch}
          searchPlaceholder={tx("Номер заказа, пациент или PID", "Auftragsnummer, Patient oder PID")}
          emptyLabel={!ready
            ? tx("Поиск…", "Suche…")
            : lookup?.error
              ? tx("Поиск недоступен. Повторите ввод.", "Suche nicht verfügbar. Bitte erneut eingeben.")
              : tx("Заказ не найден.", "Kein Auftrag gefunden.")}
          onChange={(event) => void save(event.target.value)}
        >
          <option value="">{noOrder}</option>
          {options.map((order) => (
            <option
              key={order.id}
              value={order.id}
              data-search-text={[order.order_number, order.patient_name, order.patient_pid].filter(Boolean).join(" ")}
            >
              {[order.order_number, order.patient_name, order.patient_pid].filter(Boolean).join(" · ")}
            </option>
          ))}
        </NativeComboboxSelect>
        {orderLink}
      </span>
      {error ? <span role="alert" className="text-xs font-normal text-destructive">{error}</span> : null}
    </span>
  );
}
