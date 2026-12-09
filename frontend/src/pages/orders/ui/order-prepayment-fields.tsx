import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { Field, checkboxClass } from "@/components/ui-shell";
import { appDateKey, appDateKeyOf } from "@/lib/app-time-zone";
import { formatMoneyAmount, parseMoneyInput } from "@/lib/money";

import { prepaymentDuePastWarning } from "../model/order-date-warnings";
import type { OrderPrepaymentTerms } from "../model/order-prepayment";

/** Required prepayment of an order: flag, amount in the order currency and due date. */
export function OrderPrepaymentFields({
  value,
  maxAmount,
  currency = "EUR",
  lang,
  onChange,
}: {
  value: OrderPrepaymentTerms;
  /** The order total the amount may not exceed, when it is known. */
  maxAmount?: number;
  /** Three-letter ISO currency code of the order (defaults to EUR). */
  currency?: string | null;
  lang: "de" | "ru";
  onChange: (patch: Partial<OrderPrepaymentTerms>) => void;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const normalizedCurrency = (currency ?? "").trim().toUpperCase();
  const resolvedCurrency = /^[A-Z]{3}$/.test(normalizedCurrency) ? normalizedCurrency : "EUR";
  const amountLabel = tx(`Сумма предоплаты, ${resolvedCurrency}`, `Vorauszahlung, ${resolvedCurrency}`);
  const parsedAmount = parseMoneyInput(value.prepayment_amount);
  const exceedsMax =
    value.prepayment_required &&
    typeof maxAmount === "number" &&
    Number.isFinite(maxAmount) &&
    maxAmount > 0 &&
    Number.isFinite(parsedAmount) &&
    parsedAmount > maxAmount + 0.005;
  // A due date in the past is likely a typo: warned, still saved (QA T2-12).
  const dueDateWarning = value.prepayment_required
    ? prepaymentDuePastWarning(appDateKeyOf(value.prepayment_due_at), appDateKey(), lang)
    : null;
  return (
    <>
      <label className="flex items-center gap-2 text-xs font-medium">
        <input
          className={checkboxClass}
          type="checkbox"
          checked={value.prepayment_required}
          onChange={(event) => onChange({ prepayment_required: event.target.checked })}
        />
        {tx("Предоплата предусмотрена", "Vorauszahlung vorgesehen")}
      </label>
      {value.prepayment_required ? (
        <div className="grid gap-3 sm:max-w-2xl sm:grid-cols-2">
          <Field label={amountLabel}>
            <MoneyInput
              aria-label={amountLabel}
              aria-invalid={exceedsMax || undefined}
              allowZero
              value={value.prepayment_amount}
              onChange={(event) => onChange({ prepayment_amount: event.target.value })}
            />
            {exceedsMax ? (
              <p className="mt-1 text-xs text-destructive">
                {tx(
                  `Предоплата не может превышать сумму заказа (${formatMoneyAmount(maxAmount, resolvedCurrency)}).`,
                  `Die Vorauszahlung darf den Auftragswert (${formatMoneyAmount(maxAmount, resolvedCurrency)}) nicht überschreiten.`,
                )}
              </p>
            ) : null}
          </Field>
          <Field label={tx("Срок оплаты", "Zahlungsfrist")}>
            <Input
              type="date"
              value={appDateKeyOf(value.prepayment_due_at)}
              onChange={(event) =>
                onChange({
                  prepayment_due_at: event.target.value
                    ? `${event.target.value}T12:00:00Z`
                    : null,
                })
              }
            />
            {dueDateWarning ? (
              <p data-testid="order-prepayment-due-warning" className="mt-1 text-xs text-amber-700 dark:text-amber-400">
                {dueDateWarning}
              </p>
            ) : null}
          </Field>
        </div>
      ) : null}
    </>
  );
}
