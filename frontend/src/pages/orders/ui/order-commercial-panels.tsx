import { useEffect, useState } from "react";
import {
  ArrowUpRight,
  Building2,
  ClipboardList,
  FileSpreadsheet,
  LoaderCircle,
  Plus,
  ReceiptText,
  ShoppingBasket,
  Wallet,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner, StatusBadge, type StatusTone } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { buttonVariants } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { QuoteItem } from "@/pages/contracts/model/types";
import type { InvoiceItem, InvoiceListResponse } from "@/pages/invoices/model/types";

import type { OrderCommercialSubTab } from "../sections";

export function OrderCommercialSubNav({
  activeSubTab,
  servicesCount,
  externalInvoicesCount,
  lang,
  onSelect,
}: {
  activeSubTab: OrderCommercialSubTab;
  servicesCount: number;
  externalInvoicesCount: number;
  lang: Lang;
  onSelect: (sub: OrderCommercialSubTab) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const tabs: Array<{
    key: OrderCommercialSubTab;
    label: string;
    count?: number;
    icon: typeof Wallet;
  }> = [
    {
      key: "basket",
      label: tx("Корзина", "Leistungskorb"),
      icon: ShoppingBasket,
    },
    {
      key: "services",
      label: tx("Услуги и сметы", "Leistungen & KV"),
      count: servicesCount,
      icon: ClipboardList,
    },
    {
      key: "invoices",
      label: tx("Счета пациенту и экономика", "Patientenrechnungen & Finanzen"),
      icon: Wallet,
    },
    {
      key: "supplier-invoices",
      label: tx("Счета клиник и партнёров", "Klinik- & Partnerrechnungen"),
      count: externalInvoicesCount,
      icon: Building2,
    },
  ];

  return (
    <nav
      role="tablist"
      aria-label={tx("Разделы финансов заказа", "Finanzbereiche des Auftrags")}
      data-testid="order-commercial-subnav"
      className="flex flex-wrap gap-1.5 rounded-xl border border-border/70 bg-card p-1.5"
    >
      {tabs.map((tab) => {
        const isActive = activeSubTab === tab.key;
        const Icon = tab.icon;
        return (
          <button
            key={tab.key}
            type="button"
            role="tab"
            aria-selected={isActive}
            data-testid={`order-commercial-subtab-${tab.key}`}
            onClick={() => onSelect(tab.key)}
            className={cn(
              "inline-flex min-h-9 items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              isActive
                ? "bg-primary text-primary-foreground shadow-xs"
                : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
            )}
          >
            <Icon className="size-3.5 shrink-0" />
            <span>{tab.label}</span>
            {typeof tab.count === "number" ? (
              <span
                className={cn(
                  "rounded-full px-1.5 py-0.5 text-[10px] font-semibold tabular-nums",
                  isActive
                    ? "bg-primary-foreground/20 text-primary-foreground"
                    : "bg-muted text-muted-foreground",
                )}
              >
                {tab.count}
              </span>
            ) : null}
          </button>
        );
      })}
    </nav>
  );
}

function quoteStatusMeta(status: string, de: boolean): { label: string; tone: StatusTone } {
  switch (status) {
    case "accepted":
      return { label: de ? "Angenommen" : "Принято", tone: "success" };
    case "sent":
      return { label: de ? "Gesendet" : "Отправлено", tone: "info" };
    case "rejected":
      return { label: de ? "Abgelehnt" : "Отклонено", tone: "error" };
    case "expired":
      return { label: de ? "Abgelaufen" : "Истёк срок", tone: "warning" };
    case "superseded":
      return { label: de ? "Ersetzt" : "Заменено", tone: "neutral" };
    default:
      return { label: de ? "Entwurf" : "Черновик", tone: "neutral" };
  }
}

function invoiceTypeLabel(type: string, de: boolean): string {
  switch (type) {
    case "advance":
      return de ? "Anzahlung" : "Аванс";
    case "interim":
      return de ? "Zwischenrechnung" : "Промежуточный";
    case "final":
      return de ? "Schlussrechnung" : "Итоговый";
    default:
      return type;
  }
}

function invoiceStatusMeta(status: string, de: boolean): { label: string; tone: StatusTone } {
  switch (status) {
    case "paid":
      return { label: de ? "Bezahlt" : "Оплачен", tone: "success" };
    case "partially_paid":
      return { label: de ? "Teilbezahlt" : "Частично оплачен", tone: "info" };
    case "sent":
      return { label: de ? "Gesendet" : "Выставлен", tone: "info" };
    case "overdue":
      return { label: de ? "Überfällig" : "Просрочен", tone: "error" };
    case "cancelled":
      return { label: de ? "Storniert" : "Отменён", tone: "neutral" };
    case "credited":
      return { label: de ? "Gutgeschrieben" : "Закрыт кредит-нотой", tone: "neutral" };
    case "advance_covered":
    case "advance_set_off":
      return { label: de ? "Durch Anzahlung gedeckt" : "Покрыт авансом", tone: "success" };
    default:
      return { label: de ? "Entwurf" : "Черновик", tone: "warning" };
  }
}

export function OrderQuotesEmbeddedPanel({
  orderId,
  patientId,
  currency,
  lang,
  reloadNonce,
  contractsHref,
  canCreateQuote,
}: {
  orderId: string;
  patientId: string | null;
  currency: string;
  lang: Lang;
  reloadNonce: number;
  contractsHref: string;
  canCreateQuote: boolean;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [quotes, setQuotes] = useState<QuoteItem[] | null>(null);
  const [forbidden, setForbidden] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setError(null);
    setForbidden(false);
    apiFetch<QuoteItem[]>(`/quotes?order_id=${encodeURIComponent(orderId)}`, {
      forceFresh: reloadNonce > 0,
    })
      .then((rows) => {
        if (!cancelled) {
          setQuotes(Array.isArray(rows) ? rows : []);
        }
      })
      .catch((cause: unknown) => {
        if (cancelled) return;
        const status =
          typeof cause === "object" && cause !== null && "status" in cause
            ? Number((cause as { status?: unknown }).status)
            : 0;
        if (status === 403) {
          setForbidden(true);
          setQuotes([]);
        } else {
          setError(cause instanceof Error ? cause.message : String(cause));
          setQuotes([]);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [orderId, reloadNonce]);

  if (forbidden) return null;

  return (
    <section
      data-testid="order-embedded-quotes"
      className="rounded-xl border border-border/70 bg-card p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={FileSpreadsheet}>
              {tx("Сметы по заказу", "Kostenvoranschläge (KV)")}
            </SectionHeading>
          </h3>
          {quotes ? (
            <Badge variant="outline" className="rounded-full text-[11px]">
              {quotes.length}
            </Badge>
          ) : null}
        </div>
        {contractsHref ? (
          <StaffLink
            to={contractsHref}
            data-slot="button"
            data-variant={canCreateQuote ? "default" : "outline"}
            data-size="sm"
            className={buttonVariants({
              variant: canCreateQuote ? "default" : "outline",
              size: "sm",
            })}
          >
            {canCreateQuote ? <Plus className="size-3.5" /> : <ArrowUpRight className="size-3.5" />}
            {canCreateQuote
              ? tx("Создать / открыть смету", "KV erstellen / öffnen")
              : tx("Открыть смету", "KV öffnen")}
          </StaffLink>
        ) : null}
      </div>

      <div className="mt-3">
        {error ? <Banner tone="error">{error}</Banner> : null}
        {quotes === null ? (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <LoaderCircle className="size-3.5 animate-spin" />
            {tx("Загружаем сметы…", "Kostenvoranschläge werden geladen…")}
          </div>
        ) : quotes.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border bg-muted/20 px-3 py-3 text-xs text-muted-foreground">
            {tx(
              "По этому заказу ещё не сформировано ни одной сметы (КВ). Добавьте услуги ниже и создайте КВ.",
              "Für diesen Auftrag wurde noch kein Kostenvoranschlag (KV) erstellt. Leistungen unten anlegen und KV erstellen.",
            )}
          </div>
        ) : (
          <ul className="divide-y divide-border/60 overflow-hidden rounded-lg border border-border/70">
            {quotes.map((quote) => {
              const status = quoteStatusMeta(quote.status, de);
              const quoteHref = `/contracts?order=${encodeURIComponent(orderId)}${
                patientId ? `&patient=${encodeURIComponent(patientId)}` : ""
              }&tab=quotes&quote=${encodeURIComponent(quote.id)}`;
              return (
                <li
                  key={quote.id}
                  className="flex flex-wrap items-center justify-between gap-3 px-3 py-2.5 text-xs transition-colors hover:bg-muted/25"
                >
                  <div className="min-w-0 space-y-0.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <StaffLink
                        to={quoteHref}
                        className="font-mono text-[13px] font-semibold text-foreground hover:text-primary hover:underline"
                      >
                        {quote.quote_number}
                      </StaffLink>
                      <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
                      {quote.current_version_number && quote.current_version_number > 1 ? (
                        <Badge variant="outline" className="rounded-full text-[10px]">
                          v{quote.current_version_number}
                        </Badge>
                      ) : null}
                    </div>
                    <div className="flex flex-wrap items-center gap-x-2 text-[11px] text-muted-foreground">
                      <span>
                        {tx("Создана", "Erstellt")}: {formatAppDate(quote.created_at) || "—"}
                      </span>
                      {quote.valid_until ? (
                        <>
                          <span>·</span>
                          <span>
                            {tx("Действует до", "Gültig bis")}{" "}
                            {formatAppDate(quote.valid_until)}
                          </span>
                        </>
                      ) : null}
                      {quote.superseded_by_quote_number ? (
                        <>
                          <span>·</span>
                          <span>
                            {tx("Заменена на", "Ersetzt durch")}{" "}
                            {quote.superseded_by_quote_number}
                          </span>
                        </>
                      ) : null}
                    </div>
                  </div>
                  <div className="flex items-center gap-3">
                    <div className="text-right">
                      <div className="font-mono text-sm font-semibold tabular-nums text-foreground">
                        {formatMoneyAmount(quote.total_gross, quote.currency || currency)}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {tx("нетто", "netto")}{" "}
                        {formatMoneyAmount(quote.total_net, quote.currency || currency)}
                      </div>
                    </div>
                    <StaffLink
                      to={quoteHref}
                      className={buttonVariants({ variant: "outline", size: "sm" })}
                    >
                      {tx("Открыть", "Öffnen")}
                      <ArrowUpRight className="size-3.5" />
                    </StaffLink>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </section>
  );
}

export function OrderPatientInvoicesPanel({
  orderId,
  patientId,
  currency,
  lang,
  reloadNonce,
  invoicesHref,
  canCreateInvoice,
  orderStepsLocked,
}: {
  orderId: string;
  patientId: string | null;
  currency: string;
  lang: Lang;
  reloadNonce: number;
  invoicesHref: string;
  canCreateInvoice: boolean;
  orderStepsLocked: boolean;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [invoices, setInvoices] = useState<InvoiceItem[] | null>(null);
  const [forbidden, setForbidden] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setError(null);
    setForbidden(false);
    apiFetch<InvoiceListResponse | InvoiceItem[]>(
      `/invoices?order_id=${encodeURIComponent(orderId)}&per_page=100`,
      { forceFresh: reloadNonce > 0 },
    )
      .then((res) => {
        if (cancelled) return;
        const items = Array.isArray(res)
          ? res
          : Array.isArray(res?.items)
            ? res.items
            : [];
        setInvoices(items);
      })
      .catch((cause: unknown) => {
        if (cancelled) return;
        const status =
          typeof cause === "object" && cause !== null && "status" in cause
            ? Number((cause as { status?: unknown }).status)
            : 0;
        if (status === 403) {
          setForbidden(true);
          setInvoices([]);
        } else {
          setError(cause instanceof Error ? cause.message : String(cause));
          setInvoices([]);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [orderId, reloadNonce]);

  if (forbidden) return null;

  const createHref = (invoiceType: "advance" | "interim" | "final") =>
    `/invoices?order=${encodeURIComponent(orderId)}&patient=${encodeURIComponent(patientId ?? "")}&create=1&invoice_type=${invoiceType}`;

  const showCreateActions = Boolean(canCreateInvoice && patientId && !orderStepsLocked);

  return (
    <section
      data-testid="order-embedded-patient-invoices"
      className="rounded-xl border border-border/70 bg-card p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={ReceiptText}>
              {tx("Счета пациенту по заказу", "Patientenrechnungen des Auftrags")}
            </SectionHeading>
          </h3>
          {invoices ? (
            <Badge variant="outline" className="rounded-full text-[11px]">
              {invoices.length}
            </Badge>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {showCreateActions ? (
            <>
              <StaffLink
                to={createHref("advance")}
                data-testid="order-create-advance-invoice"
                className={buttonVariants({ variant: "outline", size: "sm" })}
              >
                <Plus className="size-3.5" />
                {tx("Аванс", "Anzahlung")}
              </StaffLink>
              <StaffLink
                to={createHref("interim")}
                data-testid="order-create-interim-invoice"
                className={buttonVariants({ variant: "outline", size: "sm" })}
              >
                <Plus className="size-3.5" />
                {tx("Промежуточный", "Zwischenrechnung")}
              </StaffLink>
              <StaffLink
                to={createHref("final")}
                data-testid="order-create-final-invoice"
                className={buttonVariants({ variant: "default", size: "sm" })}
              >
                <Plus className="size-3.5" />
                {tx("Итоговый счёт", "Schlussrechnung")}
              </StaffLink>
            </>
          ) : null}
          {invoicesHref ? (
            <StaffLink
              to={invoicesHref}
              className={buttonVariants({ variant: "ghost", size: "sm" })}
            >
              {tx("Раздел «Счета»", "Alle Rechnungen")}
              <ArrowUpRight className="size-3.5" />
            </StaffLink>
          ) : null}
        </div>
      </div>

      <div className="mt-3">
        {error ? <Banner tone="error">{error}</Banner> : null}
        {invoices === null ? (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <LoaderCircle className="size-3.5 animate-spin" />
            {tx("Загружаем счета…", "Rechnungen werden geladen…")}
          </div>
        ) : invoices.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border bg-muted/20 px-3 py-3 text-xs text-muted-foreground">
            {patientId
              ? tx(
                  "По этому заказу ещё нет счетов пациенту. Вы можете выставить авансовый, промежуточный или итоговый счёт кнопками выше.",
                  "Für diesen Auftrag gibt es noch keine Patientenrechnungen. Nutzen Sie die Schaltflächen oben für Anzahlung, Zwischen- oder Schlussrechnung.",
                )
              : tx(
                  "Счета пациенту станут доступны после конвертации лида в пациента.",
                  "Patientenrechnungen sind nach der Konvertierung des Leads verfügbar.",
                )}
          </div>
        ) : (
          <ul className="divide-y divide-border/60 overflow-hidden rounded-lg border border-border/70">
            {invoices.map((invoice) => {
              const displayStatus = invoice.display_status ?? invoice.status;
              const status = invoiceStatusMeta(displayStatus, de);
              const invCurrency = invoice.currency || currency;
              const balanceDue = Number(invoice.balance_due ?? 0);
              return (
                <li
                  key={invoice.id}
                  className="flex flex-wrap items-center justify-between gap-3 px-3 py-2.5 text-xs transition-colors hover:bg-muted/25"
                >
                  <div className="min-w-0 space-y-0.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <StaffLink
                        to={`/invoices?invoice=${encodeURIComponent(invoice.id)}`}
                        className="font-mono text-[13px] font-semibold text-foreground hover:text-primary hover:underline"
                      >
                        {invoice.invoice_number || tx("Черновик счёта", "Rechnungsentwurf")}
                      </StaffLink>
                      <Badge variant="outline" className="rounded-full text-[10px]">
                        {invoiceTypeLabel(invoice.invoice_type, de)}
                      </Badge>
                      <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
                    </div>
                    <div className="flex flex-wrap items-center gap-x-2 text-[11px] text-muted-foreground">
                      <span>
                        {tx("От", "Datum")}: {formatAppDate(invoice.released_at ?? invoice.issued_at) || "—"}
                      </span>
                      {invoice.due_date ? (
                        <>
                          <span>·</span>
                          <span>
                            {tx("Оплатить до", "Fällig")}: {formatAppDate(invoice.due_date)}
                          </span>
                        </>
                      ) : null}
                      {invoice.quote_number ? (
                        <>
                          <span>·</span>
                          <span>
                            {tx("КВ", "KV")}: {invoice.quote_number}
                          </span>
                        </>
                      ) : null}
                    </div>
                  </div>

                  <div className="flex items-center gap-3">
                    <div className="text-right">
                      <div className="font-mono text-sm font-semibold tabular-nums text-foreground">
                        {formatMoneyAmount(invoice.total_gross, invCurrency)}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {balanceDue > 0
                          ? `${tx("К оплате", "Offen")}: ${formatMoneyAmount(balanceDue, invCurrency)}`
                          : `${tx("Оплачено", "Bezahlt")}: ${formatMoneyAmount(invoice.paid_amount, invCurrency)}`}
                      </div>
                    </div>
                    <StaffLink
                      to={`/invoices?invoice=${encodeURIComponent(invoice.id)}`}
                      className={buttonVariants({ variant: "outline", size: "sm" })}
                    >
                      {tx("Открыть", "Öffnen")}
                      <ArrowUpRight className="size-3.5" />
                    </StaffLink>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </section>
  );
}
