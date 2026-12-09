import { StaffLink } from "@/components/staff-link";
import type { Lang } from "@/lib/i18n";
import { counterpartyIncomeView } from "../model/order-counterparty-income";
import type { OrderEconomics } from "../model/types";

/**
 * Issued invoices to clinics and other counterparties that name the order
 * (owner 2026-12-07): the amount counted in the margin and the invoices
 * behind it.
 */
export function OrderCounterpartyIncome({ economics, lang, formatMoney }: {
  economics: OrderEconomics;
  lang: Lang;
  formatMoney: (value: unknown, currency: string) => string;
}) {
  const view = counterpartyIncomeView(economics.counterparty_income, formatMoney, economics.currency);
  if (!view) return null;
  const de = lang === "de";
  return (
    <div className="min-w-0 text-xs" data-testid="order-counterparty-income">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <h4 className="font-semibold text-foreground">
          {de ? "Erlös von Kliniken und Partnern" : "Доход от клиник и контрагентов"}
        </h4>
        <span className="font-mono font-semibold tabular-nums text-foreground" data-testid="order-counterparty-income-total">
          {view.total}
        </span>
      </div>
      {view.passthrough ? (
        <div className="mt-1 flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 text-muted-foreground">
          <span>{de ? "Davon Durchlaufposten (ohne Marge)" : "В т. ч. транзитные позиции (вне маржи)"}</span>
          <span className="money" data-testid="order-counterparty-income-passthrough">
            {view.passthrough}
          </span>
        </div>
      ) : null}
      <ul className="mt-2 divide-y divide-border/60 rounded-lg border border-border/70">
        {view.rows.map((row) => (
          <li key={row.id} className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3 py-2">
            <StaffLink className="min-w-0 truncate font-medium text-foreground hover:text-primary hover:underline" title={row.title} to={row.href}>{row.title}</StaffLink>
            <span className="flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground">
              {row.outsideTotals ? <span>{de ? "andere Währung" : "другая валюта"}</span> : null}
              <span className="font-mono tabular-nums text-foreground">{row.amount}</span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}
