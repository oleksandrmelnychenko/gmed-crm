import { useEffect, useState } from "react";
import { Building2, Plus, Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Field, inputClass, selectClass } from "@/components/ui-shell";

import { searchInvoiceRecipientDirectory } from "../data/invoice-api";
import type { ProviderCostForm } from "../model/provider-cost";

const DIRECTORY_LIMIT = 100;
const TYPED = "__typed";

/** What clinics and doctors were paid for the patient: passed on without VAT. */
export function ProviderCostsSection({ de, costs, disabled, onChange, onAdd }: {
  de: boolean;
  costs: readonly ProviderCostForm[];
  disabled?: boolean;
  onChange: (costs: ProviderCostForm[]) => void;
  onAdd: () => void;
}) {
  const [providers, setProviders] = useState<string[]>([]);
  const [typed, setTyped] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => {
    let cancelled = false;
    searchInvoiceRecipientDirectory({ entityType: "provider", limit: DIRECTORY_LIMIT })
      .then((items) => {
        if (!cancelled) setProviders([...new Set(items.map((item) => item.display_name.trim()).filter(Boolean))].sort((a, b) => a.localeCompare(b)));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  const patch = (key: string, next: Partial<ProviderCostForm>) =>
    onChange(costs.map((cost) => (cost.key === key ? { ...cost, ...next } : cost)));

  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card p-3.5" data-testid="invoice-provider-costs">
      <h3><SectionHeading icon={Building2}>{de ? "Kosten der Anbieter" : "Расходы на провайдеров"}</SectionHeading></h3>
      {costs.map((cost, index) => {
        const byHand = typed.has(cost.key) || providers.length === 0;
        const id = `provider-cost-${cost.key}`;
        return (
          <div key={cost.key} className="grid min-w-0 grid-cols-2 items-end gap-2 rounded-lg border border-border/70 p-3 sm:grid-cols-[minmax(0,1fr)_9.5rem_9rem_auto]" data-testid={`invoice-provider-cost-${index}`}>
            <Field className="col-span-2 min-w-0 sm:col-span-4" htmlFor={`${id}-provider`} label={de ? "Anbieter *" : "Провайдер *"}>
              {byHand ? (
                <Input id={`${id}-provider`} className={inputClass} disabled={disabled} value={cost.provider} autoFocus={typed.has(cost.key)}
                  onChange={(event) => patch(cost.key, { provider: event.target.value })} />
              ) : (
                <NativeComboboxSelect id={`${id}-provider`} className={selectClass} disabled={disabled} value={cost.provider}
                  onChange={(event) => {
                    if (event.target.value === TYPED) {
                      setTyped((current) => new Set(current).add(cost.key));
                      patch(cost.key, { provider: "" });
                    } else patch(cost.key, { provider: event.target.value });
                  }}>
                  <option value="">{de ? "Klinik oder Praxis wählen…" : "Выберите клинику или практику…"}</option>
                  <option value={TYPED}>{de ? "Anderer Anbieter: Namen eingeben" : "Другой провайдер: вписать название"}</option>
                  {providers.map((name) => <option key={name} value={name}>{name}</option>)}
                </NativeComboboxSelect>
              )}
            </Field>
            <Field className="col-span-2 min-w-0 sm:col-span-1" htmlFor={`${id}-number`} label={de ? "Rechnungsnummer" : "Номер счёта"}>
              <Input id={`${id}-number`} className={inputClass} disabled={disabled} maxLength={100} value={cost.invoiceNumber}
                onChange={(event) => patch(cost.key, { invoiceNumber: event.target.value })} />
            </Field>
            <Field className="min-w-0" htmlFor={`${id}-date`} label={de ? "Datum" : "Дата"}>
              <Input id={`${id}-date`} type="date" className={inputClass} disabled={disabled} value={cost.date}
                onChange={(event) => patch(cost.key, { date: event.target.value })} />
            </Field>
            <Field className="min-w-0" htmlFor={`${id}-amount`} label={de ? "Betrag brutto *" : "Сумма брутто *"}>
              <MoneyInput id={`${id}-amount`} className={`${inputClass} text-right`} disabled={disabled} value={cost.amount}
                onChange={(event) => patch(cost.key, { amount: event.target.value })} />
            </Field>
            <Button type="button" variant="ghost" size="icon-sm" className="mb-1 text-muted-foreground hover:text-destructive" disabled={disabled}
              title={de ? "Kosten entfernen" : "Удалить расход"} aria-label={de ? "Kosten entfernen" : "Удалить расход"}
              onClick={() => onChange(costs.filter((item) => item.key !== cost.key))}>
              <Trash2 aria-hidden="true" className="size-4" />
            </Button>
          </div>
        );
      })}
      <Button type="button" size="sm" disabled={disabled} onClick={onAdd} data-testid="invoice-add-provider-cost">
        <Plus aria-hidden="true" />
        {de ? "Kosten hinzufügen" : "Добавить расход"}
      </Button>
    </section>
  );
}
