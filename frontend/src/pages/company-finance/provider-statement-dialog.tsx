import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useRef, useState } from "react";
import { FileSpreadsheet, LoaderCircle } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Banner as ShellBanner } from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import { localizeCompanyFinanceError } from "./errors";
import { useFinanceAutoRefresh } from "./use-finance-auto-refresh";

import { fetchCompanyProviderStatement } from "./data";
import type {
  CompanyFinancialFilters,
  CompanyProviderPosition,
  CompanyProviderStatement,
  CompanyProviderStatementMovement,
} from "./types";

type Props = {
  provider: CompanyProviderPosition | null;
  filters: Pick<CompanyFinancialFilters, "from" | "to" | "currency">;
  locale: string;
  onClose: () => void;
  onOpenInvoice: (externalInvoiceId: string) => void;
};

const copy = {
  ru: {
    title: "Взаиморасчёты с партнёром / исполнителем",
    opening: "Осталось выплатить на начало периода",
    charged: "Сумма по счетам партнёра / исполнителя",
    paid: "Выплачено компанией",
    reversed: "Отменённые выплаты",
    expected: "Ожидаемые расходы, ещё не подтверждённые",
    inReview: "Счета на проверке",
    closing: "Осталось выплатить партнёру / исполнителю",
    date: "Дата",
    operation: "Операция",
    document: "Документ",
    patient: "Пациент",
    chargedColumn: "Сумма по счету",
    paidColumn: "Оплачено компанией",
    balance: "Осталось выплатить",
    invoice: "Счёт партнёра / исполнителя",
    payment: "Выплата партнёру / исполнителю",
    reversal: "Отмена выплаты",
    noMovements: "За выбранный период операций нет",
    loadFailed: "Не удалось загрузить взаиморасчёты с партнёром / исполнителем.",
  },
  de: {
    title: "Zahlungsübersicht: Partner / Leistungserbringer",
    opening: "Zu Periodenbeginn noch zu zahlen",
    charged: "Rechnungsbeträge des Partners / Leistungserbringers",
    paid: "Vom Unternehmen bezahlt",
    reversed: "Stornierte Zahlungen",
    expected: "Erwartete, noch nicht freigegebene Kosten",
    inReview: "Rechnungen zu prüfen",
    closing: "Noch an Partner / Leistungserbringer zu zahlen",
    date: "Datum",
    operation: "Vorgang",
    document: "Beleg",
    patient: "Patient",
    chargedColumn: "Rechnungsbetrag",
    paidColumn: "Vom Unternehmen bezahlt",
    balance: "Noch zu zahlen",
    invoice: "Rechnung des Partners / Leistungserbringers",
    payment: "Zahlung an Partner / Leistungserbringer",
    reversal: "Stornierung der Zahlung",
    noMovements: "Im gewählten Zeitraum gibt es keine Vorgänge",
    loadFailed: "Die Zahlungsübersicht für den Partner / Leistungserbringer konnte nicht geladen werden.",
  },
} as const;

// One money style app-wide ("1.234,56 €", see lib/money), whatever the UI language.
function formatMoney(value: string | null | undefined, currency: string, _locale: string) {
  void _locale;
  return formatMoneyAmount(value ?? 0, currency);
}

function formatDate(value: string) {
  return formatAppDate(value) || value;
}

function operationLabel(
  movement: CompanyProviderStatementMovement,
  text: (typeof copy)[keyof typeof copy],
) {
  if (movement.movement_type === "invoice") return text.invoice;
  if (movement.movement_type === "payment") return text.payment;
  return text.reversal;
}

export function ProviderStatementDialog({
  provider,
  filters,
  locale,
  onClose,
  onOpenInvoice,
}: Props) {
  const { lang } = useLang();
  const text = copy[lang];
  const [statement, setStatement] = useState<CompanyProviderStatement | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const providerId = provider?.provider_id;
  const { from, to, currency: filterCurrency } = filters;
  const loadedQueryRef = useRef("");
  useFinanceAutoRefresh(() => setReloadToken((current) => current + 1), loading, Boolean(providerId));

  useEffect(() => {
    if (!providerId) {
      setStatement(null);
      setError(null);
      setLoading(false);
      loadedQueryRef.current = "";
      return;
    }
    let active = true;
    const query = JSON.stringify([providerId, from, to, filterCurrency]);
    if (query !== loadedQueryRef.current) setStatement(null);
    setLoading(true);
    void fetchCompanyProviderStatement(providerId, { from, to, currency: filterCurrency }, true)
      .then((result) => {
        if (active) {
          loadedQueryRef.current = query;
          setStatement(result);
          setError(null);
        }
      })
      .catch((requestError: unknown) => {
        if (!active) return;
        setError(localizeCompanyFinanceError(requestError, lang, text.loadFailed, filterCurrency || "EUR"));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [from, to, filterCurrency, lang, providerId, reloadToken, text.loadFailed]);

  const currency = statement?.currency ?? filters.currency ?? "EUR";
  const closingBalance = Number(statement?.summary.closing_balance ?? 0);

  return (
    <Dialog open={Boolean(provider?.provider_id)} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] pb-[max(1rem,var(--safe-area-bottom))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-6xl">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={FileSpreadsheet}>{text.title}</SectionHeading></DialogTitle>
          <DialogDescription>
            {provider?.provider_name}
            {statement ? ` · ${formatDate(statement.period.from)} — ${formatDate(statement.period.to)}` : ""}
          </DialogDescription>
        </DialogHeader>

        {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
        {loading && !statement ? (
          <div className="flex justify-center py-8"><LoaderCircle className="size-5 animate-spin text-muted-foreground" /></div>
        ) : statement ? (
          <div className="space-y-3">
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 py-1 lg:grid-cols-3 xl:grid-cols-6">
              {([
                [text.opening, statement.summary.opening_balance, "default"],
                [text.charged, statement.summary.charged_gross, "negative"],
                [text.paid, statement.summary.paid_gross, "positive"],
                [text.reversed, statement.summary.reversed_gross, "negative"],
                [text.expected, statement.summary.expected_gross, "warning"],
                // Not charged until approved (QA T5-39).
                ...(Number(statement.summary.in_review_gross ?? 0) > 0
                  ? [[text.inReview, statement.summary.in_review_gross ?? "0", "warning"] as const]
                  : []),
                [text.closing, statement.summary.closing_balance, closingBalance > 0 ? "negative" : "positive"],
              ] as const).map(([label, value, tone]) => (
                <div key={label} className="min-w-0">
                  <dt className="break-words text-xs leading-4 text-muted-foreground">{label}</dt>
                  <dd className={cn(
                    "mt-1 break-words font-mono text-sm font-semibold tabular-nums sm:text-base",
                    tone === "positive" && "text-emerald-700 dark:text-emerald-400",
                    tone === "negative" && "text-rose-700 dark:text-rose-400",
                    tone === "warning" && "text-amber-700 dark:text-amber-400",
                  )}>{formatMoney(value, currency, locale)}</dd>
                </div>
              ))}
            </dl>

            <div className="divide-y divide-border/60 sm:hidden">
              {statement.movements.map((movement) => (
                <article key={`${movement.movement_type}:${movement.id}`} className="bg-card py-3">
                  <div className="min-w-0">
                    <div className="min-w-0">
                      <Badge variant={movement.movement_type === "payment" ? "secondary" : "outline"}>
                        {operationLabel(movement, text)}
                      </Badge>
                      <p className="mt-1.5 text-xs text-muted-foreground">{formatDate(movement.movement_date)}</p>
                    </div>
                    <p className="mt-2 flex flex-wrap items-baseline justify-between gap-2 text-sm font-semibold tabular-nums">
                      <span className="text-[10px] font-normal text-muted-foreground">{text.balance}</span>
                      <span className="money">{formatMoney(movement.running_balance, currency, locale)}</span>
                    </p>
                  </div>
                  <div className="mt-2 grid grid-cols-2 gap-2 text-xs">
                    <div className="min-w-0">
                      <p className="text-[10px] text-muted-foreground">{text.document}</p>
                      <Button type="button" variant="link" className="h-auto min-h-9 max-w-full justify-start truncate px-0 py-1 text-xs pointer-coarse:min-h-11 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0" onClick={() => onOpenInvoice(movement.external_invoice_id)}>
                        {movement.external_invoice_number}
                      </Button>
                      <p className="truncate text-[10px] text-muted-foreground">{movement.order_number}</p>
                    </div>
                    <div className="min-w-0 text-right">
                      <p className="text-[10px] text-muted-foreground">{text.patient}</p>
                      <p className="truncate font-medium">{movement.patient_name || movement.patient_pid}</p>
                      <p className="truncate text-[10px] text-muted-foreground">{movement.patient_pid}</p>
                    </div>
                  </div>
                  <div className="mt-2 grid grid-cols-2 gap-2 text-xs">
                    <div>
                      <p className="text-[10px] text-muted-foreground">{text.chargedColumn}</p>
                      <p className="mt-0.5 money font-semibold text-rose-700 dark:text-rose-400">
                        {Number(movement.amount_charged) > 0 ? formatMoney(movement.amount_charged, currency, locale) : "—"}
                      </p>
                    </div>
                    <div className="text-right">
                      <p className="text-[10px] text-muted-foreground">{text.paidColumn}</p>
                      <p className="mt-0.5 money font-semibold text-emerald-700 dark:text-emerald-400">
                        {Number(movement.amount_paid) > 0 ? formatMoney(movement.amount_paid, currency, locale) : "—"}
                      </p>
                    </div>
                  </div>
                  {movement.financial_account_name ? <p className="mt-2 truncate text-[10px] text-muted-foreground">{movement.financial_account_name}</p> : null}
                </article>
              ))}
              {statement.movements.length === 0 ? (
                <p className="px-3 py-5 text-center text-sm text-muted-foreground">{text.noMovements}</p>
              ) : null}
            </div>

            <div className="hidden overflow-x-auto sm:block">
              <table className="w-full min-w-[1040px] text-sm">
                <thead className="bg-muted/40 text-left text-[11px] text-muted-foreground">
                  <tr>
                    <th className="px-3 py-2 font-medium">{text.date}</th>
                    <th className="px-3 py-2 font-medium">{text.operation}</th>
                    <th className="px-3 py-2 font-medium">{text.document}</th>
                    <th className="px-3 py-2 font-medium">{text.patient}</th>
                    <th className="px-3 py-2 text-right font-medium">{text.chargedColumn}</th>
                    <th className="px-3 py-2 text-right font-medium">{text.paidColumn}</th>
                    <th className="px-3 py-2 text-right font-medium">{text.balance}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border/70">
                  {statement.movements.map((movement) => (
                    <tr key={`${movement.movement_type}:${movement.id}`} className="align-top hover:bg-muted/20">
                      <td className="whitespace-nowrap px-3 py-2.5">{formatDate(movement.movement_date)}</td>
                      <td className="px-3 py-2.5">
                        <Badge variant={movement.movement_type === "payment" ? "secondary" : "outline"}>
                          {operationLabel(movement, text)}
                        </Badge>
                        {movement.financial_account_name ? <div className="mt-1 text-[11px] text-muted-foreground">{movement.financial_account_name}</div> : null}
                      </td>
                      <td className="px-3 py-2.5">
                        <Button type="button" variant="link" className="h-auto p-0 text-sm" onClick={() => onOpenInvoice(movement.external_invoice_id)}>
                          {movement.external_invoice_number}
                        </Button>
                        <div className="text-[11px] text-muted-foreground">{movement.order_number}</div>
                      </td>
                      <td className="px-3 py-2.5">
                        <div>{movement.patient_name || movement.patient_pid}</div>
                        <div className="text-[11px] text-muted-foreground">{movement.patient_pid}</div>
                      </td>
                      <td className="px-3 py-2.5 text-right money font-medium text-rose-700 dark:text-rose-400">
                        {Number(movement.amount_charged) > 0 ? formatMoney(movement.amount_charged, currency, locale) : "—"}
                      </td>
                      <td className="px-3 py-2.5 text-right money font-medium text-emerald-700 dark:text-emerald-400">
                        {Number(movement.amount_paid) > 0 ? formatMoney(movement.amount_paid, currency, locale) : "—"}
                      </td>
                      <td className="px-3 py-2.5 money text-right font-semibold">{formatMoney(movement.running_balance, currency, locale)}</td>
                    </tr>
                  ))}
                  {statement.movements.length === 0 ? (
                    <tr><td className="px-3 py-10 text-center text-sm text-muted-foreground" colSpan={7}>{text.noMovements}</td></tr>
                  ) : null}
                </tbody>
              </table>
            </div>
          </div>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}
