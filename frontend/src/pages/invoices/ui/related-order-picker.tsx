import { useEffect, useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useLang } from "@/lib/i18n";

import { searchOrderOptions } from "../data/invoice-api";
import { relatedOrderLabel, relatedOrderOptions } from "../model/related-order";
import type { OrderOption } from "../model/types";

/**
 * Picks the order a counterparty invoice was earned on, or none. The orders
 * come from a server-side search by number, patient name or PID; the choice
 * is the caller's to keep or save.
 */
export function RelatedOrderPicker({ value, onChange, disabled, id, className, "data-testid": testId }: {
  value: OrderOption | null;
  onChange: (order: OrderOption | null) => void;
  disabled?: boolean;
  id?: string;
  className?: string;
  "data-testid"?: string;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [search, setSearch] = useState("");
  const [lookup, setLookup] = useState<{ query: string; items: OrderOption[]; error: boolean } | null>(null);
  const query = search.trim();
  const ready = lookup?.query === query;
  const options = relatedOrderOptions(value, ready ? lookup.items : []);

  useEffect(() => {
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
  }, [query]);

  return (
    <NativeComboboxSelect
      id={id}
      aria-label={tx("Заказ", "Auftrag")}
      data-testid={testId}
      className={className}
      value={value?.id ?? ""}
      selectedLabel={value ? relatedOrderLabel(value) : undefined}
      disabled={disabled}
      onSearchChange={setSearch}
      searchPlaceholder={tx("Номер заказа, пациент или PID", "Auftragsnummer, Patient oder PID")}
      emptyLabel={!ready
        ? tx("Поиск…", "Suche…")
        : lookup?.error
          ? tx("Поиск недоступен. Повторите ввод.", "Suche nicht verfügbar. Bitte erneut eingeben.")
          : tx("Заказ не найден.", "Kein Auftrag gefunden.")}
      onChange={(event) => onChange(options.find((order) => order.id === event.target.value) ?? null)}
    >
      <option value="">{tx("Без заказа", "Ohne Auftrag")}</option>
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
  );
}
