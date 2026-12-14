import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  ArrowUpRight,
  Banknote,
  CheckCircle2,
  ChevronDown,
  FileSearch,
  FileSpreadsheet,
  LoaderCircle,
  PencilLine,
  Plus,
  ReceiptText,
  Send,
  Trash2,
  XCircle,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner, StatusBadge, type StatusTone } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { apiFetch, clearApiCache } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import { createQuote, deleteQuote, updateQuoteStatus } from "@/pages/contracts/data/contracts-api";
import type { QuoteItem } from "@/pages/contracts/model/types";
import { pdfPreviewBlob } from "@/pages/documents/data/document-api";
import {
  createInvoice,
  fetchInvoicePdfBlob,
  mergeQuoteOptions,
} from "@/pages/invoices/data/invoice-api";
import { invoiceCreationErrorMessage } from "@/pages/invoices/model/billing-release";
import { createDocumentTermsPayload } from "@/pages/invoices/model/document-terms";
import { finalOrderServicesPayload } from "@/pages/invoices/model/final-invoice";
import {
  blankCreateForm,
  effectiveAdvanceBasis,
  interimServiceSplits,
  invoiceDisplayQuoteNumber,
  invoiceLineSelectionPayload,
  invoicesPermissions,
  isClosingFinalPossible,
  isInvoiceReleased,
  isInvoiceSelectionValid,
  isOverageOnlyInvoice,
  isQuoteAvailableForInvoice,
} from "@/pages/invoices/model/invoice-model";
import type {
  CreateForm,
  InvoiceItem,
  InvoiceListResponse,
  InvoiceType,
  QuoteOption,
} from "@/pages/invoices/model/types";
import { splitOrderBasketItemsSequentially } from "../data/order-basket-api";
import { runWithFinally } from "../model/async-task";
import { type EstimateOutdatedGate, openEstimateOutdatedQuestion } from "../model/estimate-outdated";
import { orderInvoiceCreateForm, orderInvoiceUnavailableMessage } from "../model/order-invoice-create";
import { orderLineFormula } from "../model/order-line-formula";
import {
  isOwnOrderInvoice,
  orderInvoiceDrafts,
  type OrderInvoiceStripFigures,
} from "../model/order-invoice-strip";

export { OrderCommercialSubNav } from "./order-commercial-subnav";

const CreateInvoiceDialog = lazy(() =>
  import("@/pages/invoices/ui/create-invoice-dialog").then((module) => ({
    default: module.CreateInvoiceDialog,
  })),
);
const DraftInvoiceEditorDialog = lazy(() =>
  import("@/pages/invoices/ui/draft-invoice-editor").then((module) => ({
    default: module.DraftInvoiceEditorDialog,
  })),
);
const LeadConfirmDialog = lazy(() =>
  import("@/pages/leads/ui/lead-confirm-dialog").then((module) => ({
    default: module.LeadConfirmDialog,
  })),
);
const OrderInvoiceDeleteDraftDialog = lazy(() =>
  import("./order-patient-invoice-modals").then((module) => ({
    default: module.OrderInvoiceDeleteDraftDialog,
  })),
);
const OrderInvoicePaymentDialog = lazy(() =>
  import("./order-patient-invoice-modals").then((module) => ({
    default: module.OrderInvoicePaymentDialog,
  })),
);
const OrderInvoicePdfPreviewDialog = lazy(() =>
  import("./order-patient-invoice-modals").then((module) => ({
    default: module.OrderInvoicePdfPreviewDialog,
  })),
);
const OrderInvoiceReleaseDialog = lazy(() =>
  import("./order-patient-invoice-modals").then((module) => ({
    default: module.OrderInvoiceReleaseDialog,
  })),
);

function buildStableLineItemKeys<
  T extends { description: string; quantity: string; unit_price: string; line_gross: string },
>(items: readonly T[]): Array<{ key: string; line: T }> {
  const counts = new Map<string, number>();
  return items.map((line) => {
    const base = `${line.description}\u0000${line.quantity}\u0000${line.unit_price}\u0000${line.line_gross}`;
    const seen = (counts.get(base) ?? 0) + 1;
    counts.set(base, seen);
    return { key: `${base}\u0000${seen}`, line };
  });
}

const PRIMARY_ACTION_CLASS =
  "h-auto min-h-8 max-w-full whitespace-normal rounded-md bg-emerald-600 px-2.5 py-1 text-left text-xs text-white hover:bg-emerald-700 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0 dark:bg-emerald-600 dark:hover:bg-emerald-500";

function SummaryFigure({
  label,
  value,
  tone = "default",
}: {
  label: string;
  value: string;
  tone?: "default" | "success" | "warning" | "error";
}) {
  return (
    <dl className="shrink-0">
      <dt className="text-[11px] font-medium leading-4 text-muted-foreground">{label}</dt>
      <dd
        className={cn(
          "font-mono text-sm font-semibold leading-snug tabular-nums",
          tone === "success" && "text-emerald-700 dark:text-emerald-300",
          tone === "warning" && "text-amber-700 dark:text-amber-300",
          tone === "error" && "text-destructive",
          tone === "default" && "text-foreground",
        )}
      >
        {value}
      </dd>
    </dl>
  );
}

function DetailFact({
  label,
  value,
  mono = false,
}: {
  label: string;
  value: ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="min-w-0">
      <div className="break-words text-[11px] leading-4 text-muted-foreground">{label}</div>
      <div
        className={cn(
          "mt-0.5 min-w-0 break-words text-xs font-medium leading-snug text-foreground",
          mono && "font-mono tabular-nums",
        )}
      >
        {value}
      </div>
    </div>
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

function quoteDeleteErrorMessage(message: string, de: boolean): string {
  if (message.includes("replaced earlier quotes")) {
    return de
      ? "Dieser KV hat frühere KV ersetzt und kann nicht gelöscht werden. Lehnen Sie ihn stattdessen ab."
      : "Эта смета заменила предыдущие и не может быть удалена. Вместо этого отклоните её.";
  }
  if (message.includes("linked invoices")) {
    return de
      ? "Der KV kann nicht gelöscht werden, weil bereits eine Rechnung damit verknüpft ist."
      : "Смету нельзя удалить: с ней уже связан счёт.";
  }
  if (message.includes("was accepted")) {
    return de
      ? "Ein angenommener KV kann nicht gelöscht werden."
      : "Принятую смету нельзя удалить.";
  }
  if (message.includes("draft, rejected, or expired")) {
    return de
      ? "Nur Entwürfe sowie abgelehnte oder abgelaufene KV können gelöscht werden."
      : "Удалить можно только черновик, отклонённую или просроченную смету.";
  }
  return de ? "KV konnte nicht gelöscht werden." : "Не удалось удалить смету.";
}

function quoteCreateErrorMessage(cause: unknown, de: boolean): string {
  const message = cause instanceof Error ? cause.message : "";
  if (message.includes("No order services available for quote")) {
    return de
      ? "Der Auftrag hat keine Leistungen für einen neuen KV."
      : "В заказе нет услуг для новой сметы.";
  }
  return message || (de ? "Kostenvoranschlag konnte nicht erstellt werden." : "Не удалось создать смету.");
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
  currency,
  lang,
  reloadNonce,
  canCreateQuote,
  openEstimateOutdated = null,
  onChanged,
}: {
  orderId: string;
  currency: string;
  lang: Lang;
  reloadNonce: number;
  canCreateQuote: boolean;
  openEstimateOutdated?: (EstimateOutdatedGate & { quote_id: string }) | null;
  onChanged?: () => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [quotesLoad, setQuotesLoad] = useState<{
    orderId: string;
    quotes: QuoteItem[];
    forbidden: boolean;
    error: string | null;
  } | null>(null);
  const [localReload, setLocalReload] = useState(0);
  const [actionErrorState, setActionErrorState] = useState<{
    orderId: string;
    message: string;
  } | null>(null);
  const quotes = quotesLoad?.orderId === orderId ? quotesLoad.quotes : null;
  const forbidden = quotesLoad?.orderId === orderId ? quotesLoad.forbidden : false;
  const error =
    (actionErrorState?.orderId === orderId ? actionErrorState.message : null) ??
    (quotesLoad?.orderId === orderId ? quotesLoad.error : null);
  const [creating, setCreating] = useState(false);
  const [busyQuoteId, setBusyQuoteId] = useState<string | null>(null);
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [quoteDetails, setQuoteDetails] = useState<Record<string, QuoteItem>>({});
  const [loadingDetailId, setLoadingDetailId] = useState<string | null>(null);
  const [sendConfirm, setSendConfirm] = useState<{ quoteId: string; text: string } | null>(null);
  const [replaceAcceptedNumber, setReplaceAcceptedNumber] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    apiFetch<QuoteItem[]>(`/quotes?order_id=${encodeURIComponent(orderId)}`, {
      forceFresh: reloadNonce > 0 || localReload > 0,
      signal: controller.signal,
    })
      .then((rows) => {
        if (controller.signal.aborted) return;
        setQuotesLoad({
          orderId,
          quotes: Array.isArray(rows) ? rows : [],
          forbidden: false,
          error: null,
        });
      })
      .catch((cause: unknown) => {
        if (controller.signal.aborted) return;
        const status =
          typeof cause === "object" && cause !== null && "status" in cause
            ? Number((cause as { status?: unknown }).status)
            : 0;
        if (status === 403) {
          setQuotesLoad({ orderId, quotes: [], forbidden: true, error: null });
        } else {
          setQuotesLoad({
            orderId,
            quotes: [],
            forbidden: false,
            error: cause instanceof Error ? cause.message : String(cause),
          });
        }
      });
    return () => {
      controller.abort();
    };
  }, [orderId, reloadNonce, localReload]);

  const supersededQuoteIds = useMemo(() => {
    const ids = new Set<string>();
    for (const quote of quotes ?? []) {
      if (quote.superseded_by_quote_id) ids.add(quote.superseded_by_quote_id);
    }
    return ids;
  }, [quotes]);

  const notifyChanged = () => {
    clearApiCache("/quotes");
    clearApiCache("/orders");
    setLocalReload((n) => n + 1);
    onChanged?.();
  };

  async function handleCreateQuote() {
    if (creating || !canCreateQuote) return;
    setCreating(true);
    setActionErrorState(null);
    await runWithFinally(
      async () => {
        try {
          const created = await createQuote(orderId, {});
          const kept = quotes?.some((quote) => quote.id === created.id) ?? false;
          toast.success(
            kept
              ? tx(
                  `Услуги не изменились — смета ${created.quote_number} остаётся актуальной.`,
                  `Leistungen unverändert — KV ${created.quote_number} bleibt aktuell.`,
                )
              : tx(
                  `Смета ${created.quote_number} создана.`,
                  `Kostenvoranschlag ${created.quote_number} erstellt.`,
                ),
            5000,
          );
          notifyChanged();
        } catch (cause: unknown) {
          setActionErrorState({ orderId, message: quoteCreateErrorMessage(cause, de) });
        }
      },
      () => {
        setCreating(false);
      },
    );
  }

  function requestCreateQuote() {
    if (creating || !canCreateQuote) return;
    const accepted = quotes?.find((quote) => quote.status === "accepted");
    if (accepted) {
      setReplaceAcceptedNumber(accepted.quote_number);
      return;
    }
    void handleCreateQuote();
  }

  async function handleQuoteStatus(quoteId: string, nextStatus: "sent" | "rejected") {
    if (busyQuoteId) return;
    setBusyQuoteId(quoteId);
    setActionErrorState(null);
    await runWithFinally(
      async () => {
        try {
          await updateQuoteStatus(quoteId, { status: nextStatus });
          toast.success(
            nextStatus === "sent"
              ? tx("Смета отмечена как отправленная.", "KV als gesendet markiert.")
              : tx("Смета отклонена.", "KV abgelehnt."),
            4000,
          );
          setQuoteDetails((current) => {
            const next = { ...current };
            delete next[quoteId];
            return next;
          });
          notifyChanged();
        } catch (cause: unknown) {
          setActionErrorState({
            orderId,
            message:
              cause instanceof Error
                ? cause.message
                : tx("Не удалось обновить статус сметы.", "KV-Status konnte nicht geändert werden."),
          });
        }
      },
      () => {
        setBusyQuoteId(null);
      },
    );
  }

  function requestSendQuote(quoteId: string) {
    if (openEstimateOutdated?.quote_id === quoteId) {
      setSendConfirm({
        quoteId,
        text: openEstimateOutdatedQuestion(openEstimateOutdated, de ? "de" : "ru", (value) =>
          formatMoneyAmount(value, currency),
        ),
      });
      return;
    }
    void handleQuoteStatus(quoteId, "sent");
  }

  async function handleDeleteQuote(quoteId: string) {
    if (busyQuoteId) return;
    setBusyQuoteId(quoteId);
    setActionErrorState(null);
    await runWithFinally(
      async () => {
        try {
          await deleteQuote(quoteId);
          toast.success(tx("Черновик сметы удалён.", "KV-Entwurf gelöscht."), 4000);
          notifyChanged();
        } catch (cause: unknown) {
          setActionErrorState({
            orderId,
            message: quoteDeleteErrorMessage(cause instanceof Error ? cause.message : "", de),
          });
        }
      },
      () => {
        setBusyQuoteId(null);
      },
    );
  }

  function toggleQuote(quote: QuoteItem) {
    const nextOpen = !expandedIds[quote.id];
    setExpandedIds((current) => ({ ...current, [quote.id]: nextOpen }));
    if (nextOpen && !quoteDetails[quote.id] && loadingDetailId !== quote.id) {
      setLoadingDetailId(quote.id);
      apiFetch<QuoteItem>(`/quotes/${encodeURIComponent(quote.id)}`, { forceFresh: true })
        .then((full) => {
          setQuoteDetails((current) => ({ ...current, [quote.id]: full }));
        })
        .catch(() => undefined)
        .finally(() => {
          setLoadingDetailId((current) => (current === quote.id ? null : current));
        });
    }
  }

  if (forbidden) return null;

  return (
    <section
      data-testid="order-embedded-quotes"
      className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={FileSpreadsheet}>
              {tx("Сметы по заказу", "Kostenvoranschläge (KV)")}
            </SectionHeading>
          </h3>
          {quotes && quotes.length > 0 ? (
            <StatusChip tone="neutral" className="py-0 text-[11px] leading-5 tabular-nums">
              {quotes.length}
            </StatusChip>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {canCreateQuote ? (
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-lg px-3"
              disabled={creating}
              onClick={requestCreateQuote}
              data-testid="order-create-quote-inline"
            >
              {creating ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
              {tx("Создать смету", "KV erstellen")}
            </Button>
          ) : null}
        </div>
      </div>

      {error ? (
        <div className="px-4 pt-3">
          <Banner tone="error">{error}</Banner>
        </div>
      ) : null}

      {quotes === null ? (
        <div className="flex items-center gap-2 px-4 py-3 text-xs text-muted-foreground">
          <LoaderCircle className="size-3.5 animate-spin" />
          {tx("Загружаем сметы…", "Kostenvoranschläge werden geladen…")}
        </div>
      ) : quotes.length === 0 ? (
        <div className="p-4">
          <div className="rounded-lg border border-dashed border-border bg-muted/20 px-3 py-3 text-xs text-muted-foreground">
            {tx(
              "По этому заказу ещё не сформировано ни одной сметы (КВ). Добавьте услуги ниже и нажмите «Создать смету».",
              "Für diesen Auftrag wurde noch kein Kostenvoranschlag (KV) erstellt. Leistungen unten anlegen und «KV erstellen» klicken.",
            )}
          </div>
        </div>
      ) : (
        <div className="divide-y divide-border/60">
          {quotes.map((quote) => {
            const status = quoteStatusMeta(quote.status, de);
            const expanded = Boolean(expandedIds[quote.id]);
            const fullQuote = quoteDetails[quote.id] ?? quote;
            const rowBusy = busyQuoteId === quote.id;
            const quoteCurrency = quote.currency || currency;
            const canSend = canCreateQuote && quote.status === "draft";
            const replacedEarlier = supersededQuoteIds.has(quote.id);
            const canDelete = canCreateQuote && quote.status === "draft" && !replacedEarlier;
            const canReject = canCreateQuote && quote.status === "draft" && replacedEarlier;
            const showActions = canSend || canDelete || canReject;

            return (
              <div
                key={quote.id}
                data-open={String(expanded)}
                className="t-acc px-4 py-3 transition-colors [content-visibility:auto] [contain-intrinsic-size:auto_88px] hover:bg-muted/15"
              >
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-1 space-y-1 pl-3 sm:pl-[2.625rem]">
                    <div className="flex flex-wrap items-center gap-2">
                      <h4 className="m-0 -ml-3 min-w-0 sm:-ml-[2.625rem]">
                        <button
                          type="button"
                          className="t-acc-head inline-flex min-w-0 items-center gap-1.5 rounded-md text-left text-sm font-semibold text-foreground hover:text-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          aria-expanded={expanded}
                          onClick={() => toggleQuote(quote)}
                        >
                          <span className="t-acc-chevron flex size-3.5 shrink-0 items-center justify-center text-muted-foreground">
                            <ChevronDown aria-hidden="true" className="size-3.5" />
                          </span>
                          <FileSpreadsheet aria-hidden="true" className="size-4 shrink-0 text-foreground/80" />
                          <span className="font-mono text-[13.5px] font-semibold">
                            {quote.quote_number}
                          </span>
                        </button>
                      </h4>
                      <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
                      {quote.current_version_number && quote.current_version_number > 1 ? (
                        <Badge variant="outline" className="rounded-full text-[10px]">
                          v{quote.current_version_number}
                        </Badge>
                      ) : null}
                    </div>
                    <div className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
                      <span className="tabular-nums">
                        {tx("От", "Vom")} {formatAppDate(quote.created_at) || "—"}
                      </span>
                      {quote.valid_until ? (
                        <>
                          <span aria-hidden="true" className="text-border">·</span>
                          <span className="tabular-nums">
                            {tx("Действует до", "Gültig bis")} {formatAppDate(quote.valid_until)}
                          </span>
                        </>
                      ) : null}
                      {quote.superseded_by_quote_number ? (
                        <>
                          <span aria-hidden="true" className="text-border">·</span>
                          <span>
                            {tx("Заменена на", "Ersetzt durch")} {quote.superseded_by_quote_number}
                          </span>
                        </>
                      ) : null}
                    </div>
                  </div>
                  <div className="shrink-0 text-right tabular-nums">
                    <div className="font-mono text-sm font-semibold text-foreground">
                      {formatMoneyAmount(quote.total_gross, quoteCurrency)}
                    </div>
                    {Number(quote.total_vat ?? 0) > 0 ? (
                      <div className="mt-0.5 text-[11px] text-muted-foreground">
                        {tx("нетто", "netto")} <span className="money">{formatMoneyAmount(quote.total_net, quoteCurrency)}</span>
                      </div>
                    ) : null}
                  </div>
                </div>

                {showActions ? (
                  <div className="mt-2 flex flex-wrap items-center gap-1.5 pl-3 sm:pl-[2.625rem]">
                    {canSend ? (
                      <Button
                        type="button"
                        size="sm"
                        className={PRIMARY_ACTION_CLASS}
                        disabled={rowBusy}
                        onClick={() => requestSendQuote(quote.id)}
                      >
                        {rowBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Send className="size-3.5" />}
                        {tx("Отметить как отправленную", "Als gesendet markieren")}
                      </Button>
                    ) : null}
                    {canDelete ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="ml-auto h-7 rounded-md px-2 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive"
                        disabled={rowBusy}
                        onClick={() => void handleDeleteQuote(quote.id)}
                      >
                        <Trash2 className="size-3.5" />
                        {tx("Удалить", "Löschen")}
                      </Button>
                    ) : null}
                    {canReject ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="ml-auto h-7 rounded-md px-2 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive"
                        disabled={rowBusy}
                        onClick={() => void handleQuoteStatus(quote.id, "rejected")}
                      >
                        <XCircle className="size-3.5" />
                        {tx("Отклонить", "Ablehnen")}
                      </Button>
                    ) : null}
                  </div>
                ) : null}

                <div className="t-acc-panel" aria-hidden={!expanded} inert={!expanded}>
                  <div className="t-acc-panel-inner">
                    <div className="mt-2.5 ml-0 space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3 text-xs sm:ml-[2.625rem]">
                      <div className="grid grid-cols-2 gap-x-5 gap-y-2 sm:grid-cols-3">
                        <DetailFact
                          label={tx("Нетто", "Netto")}
                          value={formatMoneyAmount(fullQuote.total_net, quoteCurrency)}
                          mono
                        />
                        <DetailFact
                          label={tx("НДС", "MwSt")}
                          value={formatMoneyAmount(fullQuote.total_vat, quoteCurrency)}
                          mono
                        />
                        <DetailFact
                          label={tx("Брутто", "Brutto")}
                          value={formatMoneyAmount(fullQuote.total_gross, quoteCurrency)}
                          mono
                        />
                      </div>

                      {loadingDetailId === quote.id ? (
                        <div className="flex items-center gap-1.5 text-muted-foreground">
                          <LoaderCircle className="size-3.5 animate-spin" />
                          {tx("Загружаем позиции…", "Positionen werden geladen…")}
                        </div>
                      ) : fullQuote.line_items && fullQuote.line_items.length > 0 ? (
                        <ul className="divide-y divide-border/50 rounded-md border border-border/50 bg-card/70">
                          {buildStableLineItemKeys(fullQuote.line_items).map(({ key, line }) => {
                            const amounts = orderLineFormula(line, quoteCurrency, de ? "de" : "ru");
                            return (
                              <li key={key} className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 px-2.5 py-1.5">
                                <span className="min-w-0 flex-1 break-words whitespace-normal text-foreground">{line.description}</span>
                                <span className="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                                  {amounts.formula}{" "}
                                  <strong className="text-foreground">{amounts.total}</strong>
                                </span>
                              </li>
                            );
                          })}
                        </ul>
                      ) : null}

                      {fullQuote.notes?.trim() ? (
                        <div className={cn("space-y-1 rounded-lg border px-2.5 py-2 text-muted-foreground", fieldAudienceInputClass("patient"))}>
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="font-medium text-foreground/80">{tx("Примечание", "Notiz")}</span>
                            <FieldAudienceBadge audience="patient" lang={lang} />
                          </div>
                          <p className="whitespace-pre-wrap break-words">{fullQuote.notes.trim()}</p>
                        </div>
                      ) : null}

                      {fullQuote.internal_note?.trim() ? (
                        <div className={cn("space-y-1 rounded-lg border px-2.5 py-2 text-muted-foreground", fieldAudienceInputClass("internal"))}>
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="font-medium text-foreground/80">
                              {tx("Внутренняя заметка", "Interne Notiz")}
                            </span>
                            <FieldAudienceBadge audience="internal" lang={lang} />
                          </div>
                          <p className="whitespace-pre-wrap break-words">{fullQuote.internal_note.trim()}</p>
                        </div>
                      ) : null}
                    </div>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
      {sendConfirm !== null ? (
        <Suspense fallback={null}>
          <LeadConfirmDialog
            open
            title={tx("Смета устарела", "KV veraltet")}
            description={sendConfirm.text}
            confirmLabel={tx("Отметить как отправленную", "Als gesendet markieren")}
            cancelLabel={tx("Отмена", "Abbrechen")}
            testId="order-quote-send-outdated-confirm"
            onConfirm={() => {
              const quoteId = sendConfirm.quoteId;
              setSendConfirm(null);
              void handleQuoteStatus(quoteId, "sent");
            }}
            onCancel={() => setSendConfirm(null)}
          />
        </Suspense>
      ) : null}
      {replaceAcceptedNumber !== null ? (
        <Suspense fallback={null}>
          <LeadConfirmDialog
            open
            title={tx("Заменить принятую смету?", "Angenommenen KV ersetzen?")}
            description={tx(
              `Смета ${replaceAcceptedNumber} принята (подписана клиентом). Если услуги изменились, новая смета заменит её и будет принята только после подписи клиента.`,
              `KV ${replaceAcceptedNumber} ist angenommen (vom Kunden unterschrieben). Haben sich die Leistungen geändert, ersetzt ihn der neue KV, der erst mit der Unterschrift des Kunden angenommen ist.`,
            )}
            confirmLabel={tx("Создать смету", "KV erstellen")}
            cancelLabel={tx("Отмена", "Abbrechen")}
            testId="order-quote-replace-accepted-confirm"
            onConfirm={() => {
              setReplaceAcceptedNumber(null);
              void handleCreateQuote();
            }}
            onCancel={() => setReplaceAcceptedNumber(null)}
          />
        </Suspense>
      ) : null}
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
  economicsFigures = null,
  onChanged,
}: {
  orderId: string;
  patientId: string | null;
  currency: string;
  lang: Lang;
  reloadNonce: number;
  invoicesHref: string;
  canCreateInvoice: boolean;
  orderStepsLocked: boolean;
  economicsFigures?: OrderInvoiceStripFigures | null;
  onChanged?: () => void;
}) {
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const access = invoicesPermissions(user);
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const [invoicesLoad, setInvoicesLoad] = useState<{
    orderId: string;
    invoices: InvoiceItem[];
    forbidden: boolean;
    error: string | null;
  } | null>(null);
  const [localReload, setLocalReload] = useState(0);
  const [actionErrorState, setActionErrorState] = useState<{
    orderId: string;
    message: string;
  } | null>(null);
  const invoices = invoicesLoad?.orderId === orderId ? invoicesLoad.invoices : null;
  const forbidden = invoicesLoad?.orderId === orderId ? invoicesLoad.forbidden : false;
  const error =
    (actionErrorState?.orderId === orderId ? actionErrorState.message : null) ??
    (invoicesLoad?.orderId === orderId ? invoicesLoad.error : null);

  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [invoiceDetails, setInvoiceDetails] = useState<Record<string, InvoiceItem>>({});
  const [loadingDetailId, setLoadingDetailId] = useState<string | null>(null);

  const [releaseTarget, setReleaseTarget] = useState<InvoiceItem | null>(null);
  const [paymentTarget, setPaymentTarget] = useState<InvoiceItem | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<InvoiceItem | null>(null);
  const [editDraftTarget, setEditDraftTarget] = useState<InvoiceItem | null>(null);
  const [pdfPreview, setPdfPreview] = useState<{
    invoiceId: string;
    invoiceNumber?: string | null;
    title: string;
    data: ArrayBuffer;
  } | null>(null);
  const [pdfBusyId, setPdfBusyId] = useState<string | null>(null);

  const [createOpen, setCreateOpen] = useState(false);
  const [createForm, setCreateForm] = useState<CreateForm>(() => blankCreateForm(""));
  const [createQuotes, setCreateQuotes] = useState<QuoteOption[]>([]);
  const [createOptionsBusy, setCreateOptionsBusy] = useState(false);
  const [createOptionsError, setCreateOptionsError] = useState<string | null>(null);
  const [createBusy, setCreateBusy] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);

  const canCreate = Boolean((access.canCreate || canCreateInvoice) && patientId && !orderStepsLocked);
  const canManage = Boolean(access.canManage || canCreateInvoice);

  useEffect(() => {
    const controller = new AbortController();
    apiFetch<InvoiceListResponse | InvoiceItem[]>(
      `/invoices?order_id=${encodeURIComponent(orderId)}&order_lines=true&per_page=100`,
      {
        forceFresh: reloadNonce > 0 || localReload > 0,
        signal: controller.signal,
      },
    )
      .then((res) => {
        if (controller.signal.aborted) return;
        const items = Array.isArray(res)
          ? res
          : Array.isArray(res?.items)
            ? res.items
            : [];
        setInvoicesLoad({ orderId, invoices: items, forbidden: false, error: null });
      })
      .catch((cause: unknown) => {
        if (controller.signal.aborted) return;
        const status =
          typeof cause === "object" && cause !== null && "status" in cause
            ? Number((cause as { status?: unknown }).status)
            : 0;
        if (status === 403) {
          setInvoicesLoad({ orderId, invoices: [], forbidden: true, error: null });
        } else {
          setInvoicesLoad({
            orderId,
            invoices: [],
            forbidden: false,
            error: cause instanceof Error ? cause.message : String(cause),
          });
        }
      });
    return () => {
      controller.abort();
    };
  }, [orderId, reloadNonce, localReload]);

  const loadOrderCreateQuotes = useCallback(
    async (preferredType?: InvoiceType): Promise<QuoteOption[] | null> => {
      setCreateOptionsBusy(true);
      setCreateOptionsError(null);
      return runWithFinally(
        async () => {
          try {
            const [orderQuotes, invoiceable] = await Promise.all([
              apiFetch<QuoteOption[]>(`/quotes?order_id=${encodeURIComponent(orderId)}`, {
                forceFresh: true,
              }),
              apiFetch<QuoteOption[]>("/quotes?invoiceable=true", { forceFresh: true }),
            ]);
            const merged = mergeQuoteOptions(
              Array.isArray(invoiceable) ? invoiceable.filter((q) => q.order_id === orderId) : [],
              Array.isArray(orderQuotes) ? orderQuotes : [],
            );
            setCreateQuotes(merged);
            if (preferredType) {
              const matchingQuote =
                merged.find((q) => isQuoteAvailableForInvoice(q, preferredType)) ?? merged[0] ?? null;
              setCreateForm(orderInvoiceCreateForm(matchingQuote, preferredType));
            }
            return merged;
          } catch (cause: unknown) {
            setCreateOptionsError(
              cause instanceof Error
                ? cause.message
                : de
                  ? "Kostenvoranschläge konnten nicht geladen werden."
                  : "Не удалось загрузить сметы заказа.",
            );
            return null;
          }
        },
        () => {
          setCreateOptionsBusy(false);
        },
      );
    },
    [orderId, de],
  );

  const [createPendingType, setCreatePendingType] = useState<InvoiceType | null>(null);
  async function openCreateDialog(invoiceType: InvoiceType) {
    if (createPendingType) return;
    setActionErrorState(null);
    setCreateError(null);
    setCreateForm({ ...blankCreateForm(""), invoiceType });
    setCreatePendingType(invoiceType);
    await runWithFinally(
      async () => {
        const quotes = await loadOrderCreateQuotes(invoiceType);
        const unavailable = quotes
          ? orderInvoiceUnavailableMessage(quotes, invoiceType, de ? "de" : "ru")
          : null;
        if (unavailable) {
          setActionErrorState({ orderId, message: unavailable });
          return;
        }
        setCreateOpen(true);
      },
      () => {
        setCreatePendingType(null);
      },
    );
  }

  const selectedCreateQuote = useMemo(
    () => createQuotes.find((q) => q.id === createForm.quoteId) ?? null,
    [createQuotes, createForm.quoteId],
  );

  const notifyChanged = useCallback(() => {
    clearApiCache("/invoices");
    clearApiCache("/orders");
    setInvoiceDetails({});
    setLocalReload((n) => n + 1);
    onChanged?.();
  }, [onChanged]);

  async function handleCreateSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (createBusy || createOptionsBusy || createOptionsError) return;
    if (!selectedCreateQuote) {
      setCreateError(tx("Выберите смету заказа.", "Bitte wählen Sie einen Kostenvoranschlag."));
      return;
    }
    const prepaymentAdvance =
      effectiveAdvanceBasis(createForm, selectedCreateQuote) === "prepayment";
    const overageOnly = isOverageOnlyInvoice(selectedCreateQuote, createForm);
    const closingFinal = isClosingFinalPossible(selectedCreateQuote, createForm);
    const deliveredServices = selectedCreateQuote.delivered_services_outside_quote ?? [];
    if (
      !prepaymentAdvance &&
      !overageOnly &&
      !closingFinal &&
      !isInvoiceSelectionValid(selectedCreateQuote.line_items, createForm, deliveredServices)
    ) {
      setCreateError(
        tx(
          "Проверьте выбранные позиции и количество.",
          "Prüfen Sie die ausgewählten Positionen und Mengen.",
        ),
      );
      return;
    }
    setCreateBusy(true);
    setCreateError(null);
    let basketSplit = false;
    await runWithFinally(
      async () => {
        try {
          const selectedLines = invoiceLineSelectionPayload(createForm);
          const documentTerms = createDocumentTermsPayload(createForm);
          await splitOrderBasketItemsSequentially(
            selectedCreateQuote.order_id,
            interimServiceSplits(createForm, deliveredServices),
            () => {
              basketSplit = true;
            },
          );
          const created = await createInvoice(
            createForm.quoteId,
            prepaymentAdvance
              ? {
                  invoice_type: "advance",
                  advance_basis: "prepayment",
                  due_date: createForm.dueDate || null,
                  notes: createForm.notes.trim() || null,
                  internal_note: createForm.internalNote.trim() || null,
                  ...documentTerms,
                }
              : {
                  invoice_type: createForm.invoiceType,
                  ...(createForm.invoiceType === "advance" ? { advance_basis: "positions" } : {}),
                  due_date: createForm.dueDate || null,
                  notes: createForm.notes.trim() || null,
                  internal_note: createForm.internalNote.trim() || null,
                  ...(overageOnly || closingFinal ? {} : { line_items: selectedLines }),
                  ...documentTerms,
                  ...(createForm.invoiceType === "final" || createForm.invoiceType === "interim"
                    ? { order_services: finalOrderServicesPayload(createForm, deliveredServices) }
                    : {}),
                },
          );
          setCreateOpen(false);
          setCreateForm(blankCreateForm(""));
          setCreateError(null);
          notifyChanged();
          toast.success(
            canManage
              ? tx(
                  "Черновик счёта создан — нажмите «Выставить счёт» прямо здесь.",
                  "Rechnungsentwurf erstellt — Sie können ihn direkt hier ausstellen.",
                )
              : tx("Черновик счёта создан.", "Rechnungsentwurf erstellt."),
            5000,
          );
          if (canManage && created.status === "draft") {
            setReleaseTarget(created);
          }
        } catch (cause: unknown) {
          setCreateError(
            invoiceCreationErrorMessage(
              cause,
              lang,
              tx("Не удалось создать счёт.", "Rechnung konnte nicht erstellt werden."),
            ),
          );
          if (basketSplit) notifyChanged();
        }
      },
      () => {
        setCreateBusy(false);
      },
    );
  }

  async function handlePreviewPdf(invoice: InvoiceItem) {
    if (pdfBusyId) return;
    setPdfBusyId(invoice.id);
    setActionErrorState(null);
    await runWithFinally(
      async () => {
        try {
          const blob = await pdfPreviewBlob(await fetchInvoicePdfBlob(invoice.id));
          if (!blob) {
            setActionErrorState({
              orderId,
              message: tx(
                "Не удалось загрузить PDF счёта.",
                "Rechnungs-PDF konnte nicht geladen werden.",
              ),
            });
            return;
          }
          const data = await blob.arrayBuffer();
          setPdfPreview({
            invoiceId: invoice.id,
            invoiceNumber: invoice.invoice_number,
            title: invoice.invoice_number
              ? `${invoice.invoice_number}.pdf`
              : tx("Черновик счёта.pdf", "Rechnungsentwurf.pdf"),
            data,
          });
        } catch (cause: unknown) {
          setActionErrorState({
            orderId,
            message:
              cause instanceof Error
                ? cause.message
                : tx("Не удалось открыть PDF.", "PDF konnte nicht geöffnet werden."),
          });
        }
      },
      () => {
        setPdfBusyId(null);
      },
    );
  }

  function toggleExpanded(invoice: InvoiceItem) {
    const nextOpen = !expandedIds[invoice.id];
    setExpandedIds((current) => ({ ...current, [invoice.id]: nextOpen }));
    if (nextOpen && !invoiceDetails[invoice.id] && loadingDetailId !== invoice.id) {
      setLoadingDetailId(invoice.id);
      apiFetch<InvoiceItem>(`/invoices/${encodeURIComponent(invoice.id)}`, { forceFresh: true })
        .then((full) => {
          setInvoiceDetails((current) => ({ ...current, [invoice.id]: full }));
        })
        .catch(() => undefined)
        .finally(() => {
          setLoadingDetailId((current) => (current === invoice.id ? null : current));
        });
    }
  }

  const drafts = useMemo(() => orderInvoiceDrafts(invoices ?? [], orderId), [invoices, orderId]);

  if (forbidden) return null;

  const createDirty =
    createForm.notes.trim() !== "" ||
    createForm.internalNote.trim() !== "" ||
    createForm.dueDate !== "";

  return (
    <section
      data-testid="order-embedded-patient-invoices"
      className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={ReceiptText}>
              {tx("Счета пациенту по заказу", "Patientenrechnungen des Auftrags")}
            </SectionHeading>
          </h3>
          {invoices && invoices.length > 0 ? (
            <StatusChip tone="neutral" className="py-0 text-[11px] leading-5 tabular-nums">
              {invoices.length}
            </StatusChip>
          ) : null}
          {drafts.count > 0 ? (
            <StatusChip tone="warning" className="py-0 text-[11px] leading-5 tabular-nums">
              {de ? `Entwürfe: ${drafts.count}` : `Черновиков: ${drafts.count}`}
            </StatusChip>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {canCreate ? (
            <>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg px-2.5 text-xs"
                data-testid="order-create-advance-invoice"
                disabled={createPendingType !== null}
                onClick={() => void openCreateDialog("advance")}
              >
                {createPendingType === "advance" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
                {tx("Аванс", "Anzahlung")}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg px-2.5 text-xs"
                data-testid="order-create-interim-invoice"
                disabled={createPendingType !== null}
                onClick={() => void openCreateDialog("interim")}
              >
                {createPendingType === "interim" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
                {tx("Промежуточный", "Zwischenrechnung")}
              </Button>
              <Button
                type="button"
                size="sm"
                className="h-8 rounded-lg px-2.5 text-xs"
                data-testid="order-create-final-invoice"
                disabled={createPendingType !== null}
                onClick={() => void openCreateDialog("final")}
              >
                {createPendingType === "final" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
                {tx("Итоговый счёт", "Schlussrechnung")}
              </Button>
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

      {invoices && invoices.length > 0 && (economicsFigures || drafts.count > 0) ? (
        <div
          data-testid="order-patient-invoices-summary"
          className="flex flex-wrap items-center gap-x-6 gap-y-2 border-b border-border/60 bg-muted/20 px-4 py-2.5"
        >
          {economicsFigures && economicsFigures.billedGross > 0 ? (
            <SummaryFigure
              label={tx("Выставлено", "Ausgestellt")}
              value={formatMoneyAmount(economicsFigures.billedGross, currency)}
            />
          ) : null}
          {economicsFigures && economicsFigures.openGross > 0 ? (
            <SummaryFigure
              label={tx("К оплате", "Offen")}
              value={formatMoneyAmount(economicsFigures.openGross, currency)}
              tone="warning"
            />
          ) : null}
          {economicsFigures && economicsFigures.collectedGross > 0 ? (
            <SummaryFigure
              label={tx("Оплачено", "Bezahlt")}
              value={formatMoneyAmount(economicsFigures.collectedGross, currency)}
              tone="success"
            />
          ) : null}
          {drafts.count > 0 ? (
            <SummaryFigure
              label={tx("Черновики", "Entwürfe")}
              value={`${drafts.count} · ${formatMoneyAmount(drafts.gross, currency)}`}
              tone="warning"
            />
          ) : null}
        </div>
      ) : null}

      {error ? (
        <div className="px-4 pt-3">
          <Banner tone="error">{error}</Banner>
        </div>
      ) : null}

      {invoices === null ? (
        <div className="flex items-center gap-2 px-4 py-3 text-xs text-muted-foreground">
          <LoaderCircle className="size-3.5 animate-spin" />
          {tx("Загружаем счета…", "Rechnungen werden geladen…")}
        </div>
      ) : invoices.length === 0 ? (
        <div className="p-4">
          <div className="rounded-lg border border-dashed border-border bg-muted/20 px-3 py-3 text-xs text-muted-foreground">
            {patientId
              ? tx(
                  "По этому заказу ещё нет счетов пациенту.",
                  "Für diesen Auftrag gibt es noch keine Patientenrechnungen.",
                )
              : tx(
                  "Счета пациенту станут доступны после конвертации лида в пациента.",
                  "Patientenrechnungen sind nach der Konvertierung des Leads verfügbar.",
                )}
          </div>
        </div>
      ) : (
        <div className="divide-y divide-border/60">
          {invoices.map((invoice) => {
            const displayStatus = invoice.display_status ?? invoice.status;
            const status = invoiceStatusMeta(displayStatus, de);
            const invCurrency = invoice.currency || currency;
            const balanceDue = Number(invoice.balance_due ?? 0) || 0;
            const isDraft = invoice.status === "draft" && !isInvoiceReleased(invoice);
            const isOpenIssued =
              !isDraft &&
              balanceDue > 0 &&
              invoice.status !== "cancelled" &&
              invoice.status !== "credited" &&
              invoice.status !== "paid";
            const expanded = Boolean(expandedIds[invoice.id]);
            const fullInvoice = invoiceDetails[invoice.id] ?? invoice;
            const pdfBusy = pdfBusyId === invoice.id;
            const ownInvoice = isOwnOrderInvoice(invoice, orderId);
            const showActionRow = ownInvoice && (isDraft || isOpenIssued);

            return (
              <div
                key={invoice.id}
                data-testid="order-patient-invoice-row"
                data-open={String(expanded)}
                className={cn(
                  "t-acc px-4 py-3 transition-colors [content-visibility:auto] [contain-intrinsic-size:auto_88px] hover:bg-muted/15",
                  (invoice.status === "cancelled" || invoice.status === "credited") && "opacity-75",
                )}
              >
                <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:justify-between">
                  <div className="min-w-0 flex-1 space-y-1 pl-3 sm:pl-[2.625rem]">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                      <h4 className="m-0 -ml-3 min-w-0 sm:-ml-[2.625rem]">
                        <button
                          type="button"
                          className="t-acc-head inline-flex min-w-0 items-center gap-1.5 rounded-md text-left text-sm font-semibold text-foreground hover:text-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          aria-expanded={expanded}
                          onClick={() => toggleExpanded(invoice)}
                        >
                          <span className="t-acc-chevron flex size-3.5 shrink-0 items-center justify-center text-muted-foreground">
                            <ChevronDown aria-hidden="true" className="size-3.5" />
                          </span>
                          <ReceiptText aria-hidden="true" className="size-4 shrink-0 text-foreground/80" />
                          <span className="min-w-0 break-words font-mono text-[13.5px] font-semibold">
                            {invoice.invoice_number || tx("Черновик счёта", "Rechnungsentwurf")}
                          </span>
                        </button>
                      </h4>
                      <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
                      <Badge variant="outline" className="rounded-full px-2 py-0 text-[10.5px] leading-5">
                        {invoiceTypeLabel(invoice.invoice_type, de)}
                      </Badge>
                      {ownInvoice ? null : (
                        <Badge
                          variant="outline"
                          className="rounded-full px-2 py-0 text-[10.5px] leading-5"
                          data-testid="order-patient-invoice-without-order"
                        >
                          {tx("Общий счёт пациента", "Sammelrechnung des Patienten")}
                        </Badge>
                      )}
                    </div>
                    <div className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
                      <span className="tabular-nums">
                        {tx("От", "Vom")}{" "}
                        {formatAppDate(invoice.released_at ?? invoice.issued_at ?? invoice.created_at) || "—"}
                      </span>
                      {invoice.due_date ? (
                        <>
                          <span aria-hidden="true" className="text-border">·</span>
                          <span
                            className={cn(
                              "tabular-nums",
                              displayStatus === "overdue" && "font-medium text-destructive",
                            )}
                          >
                            {tx("Оплатить до", "Fällig")} {formatAppDate(invoice.due_date)}
                          </span>
                        </>
                      ) : null}
                      {(() => {
                        const displayQuoteNumber = invoiceDisplayQuoteNumber(invoice);
                        return displayQuoteNumber ? (
                          <>
                            <span aria-hidden="true" className="text-border">·</span>
                            <span className="font-mono text-[11px]">
                              {tx("КВ", "KV")}: {displayQuoteNumber}
                            </span>
                          </>
                        ) : null;
                      })()}
                    </div>
                  </div>

                  <div className="flex shrink-0 items-start justify-between gap-3 pl-3 sm:justify-end sm:pl-4">
                    {!showActionRow ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="h-7 rounded-md px-2 text-xs text-muted-foreground hover:text-foreground"
                        disabled={pdfBusy}
                        onClick={() => void handlePreviewPdf(invoice)}
                      >
                        {pdfBusy ? (
                          <LoaderCircle className="size-3.5 animate-spin" />
                        ) : (
                          <FileSearch className="size-3.5" />
                        )}
                        PDF
                      </Button>
                    ) : null}
                    <div className="text-right tabular-nums">
                      <div
                        className={cn(
                          "font-mono text-sm font-semibold leading-5 text-foreground",
                          invoice.status === "cancelled" && "line-through text-muted-foreground",
                        )}
                      >
                        {formatMoneyAmount(invoice.total_gross, invCurrency)}
                      </div>
                      <div
                        className={cn(
                          "mt-0.5 text-[11px] leading-4",
                          isOpenIssued
                            ? "font-medium text-amber-700 dark:text-amber-300"
                            : "text-muted-foreground",
                        )}
                      >
                        {balanceDue > 0
                          ? <>{tx("К оплате", "Offen")}: <span className="money">{formatMoneyAmount(balanceDue, invCurrency)}</span></>
                          : <>{tx("Оплачено", "Bezahlt")}: <span className="money">{formatMoneyAmount(invoice.paid_amount, invCurrency)}</span></>}
                      </div>
                    </div>
                  </div>
                </div>

                {showActionRow ? (
                  <div
                    data-testid="order-patient-invoice-actions"
                    className="mt-2.5 flex flex-wrap items-center gap-1.5 pl-3 sm:pl-[2.625rem]"
                  >
                    {isDraft && canManage ? (
                      <Button
                        type="button"
                        size="sm"
                        className={PRIMARY_ACTION_CLASS}
                        data-testid="order-invoice-release"
                        onClick={() => setReleaseTarget(invoice)}
                      >
                        <CheckCircle2 className="size-3.5" />
                        {tx("Выставить счёт", "Rechnung ausstellen")}
                      </Button>
                    ) : null}
                    {isDraft && (access.canCreate || canManage) ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-7 rounded-md px-2.5 text-xs"
                        data-testid="order-invoice-edit-draft"
                        onClick={() => setEditDraftTarget(invoice)}
                      >
                        <PencilLine className="size-3.5" />
                        {tx("Редактировать", "Bearbeiten")}
                      </Button>
                    ) : null}
                    {isOpenIssued && canManage ? (
                      <Button
                        type="button"
                        size="sm"
                        className={PRIMARY_ACTION_CLASS}
                        data-testid="order-invoice-record-payment"
                        onClick={() => setPaymentTarget(invoice)}
                      >
                        <Banknote className="size-3.5" />
                        {tx("Записать оплату", "Zahlung erfassen")}
                      </Button>
                    ) : null}
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-7 rounded-md px-2.5 text-xs"
                      disabled={pdfBusy}
                      onClick={() => void handlePreviewPdf(invoice)}
                    >
                      {pdfBusy ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <FileSearch className="size-3.5" />
                      )}
                      PDF
                    </Button>
                    {isDraft && (access.canCreate || canManage) ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="ml-auto h-7 rounded-md px-2 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive"
                        data-testid="order-invoice-delete-draft"
                        onClick={() => setDeleteTarget(invoice)}
                      >
                        <Trash2 className="size-3.5" />
                        {tx("Удалить", "Löschen")}
                      </Button>
                    ) : null}
                  </div>
                ) : null}

                <div className="t-acc-panel" aria-hidden={!expanded} inert={!expanded}>
                  <div className="t-acc-panel-inner">
                    <div className="mt-2.5 ml-0 space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3 text-xs sm:ml-[2.625rem]">
                      <div className="grid grid-cols-2 gap-x-5 gap-y-2 sm:grid-cols-3 lg:grid-cols-4">
                        <DetailFact
                          label={tx("Нетто", "Netto")}
                          value={formatMoneyAmount(fullInvoice.total_net, invCurrency)}
                          mono
                        />
                        <DetailFact
                          label={tx("НДС", "MwSt")}
                          value={formatMoneyAmount(fullInvoice.total_vat, invCurrency)}
                          mono
                        />
                        <DetailFact
                          label={tx("Оплачено", "Bezahlt")}
                          value={formatMoneyAmount(fullInvoice.paid_amount, invCurrency)}
                          mono
                        />
                        <DetailFact
                          label={tx("К оплате", "Offen")}
                          value={formatMoneyAmount(fullInvoice.balance_due, invCurrency)}
                          mono
                        />
                        {fullInvoice.payer?.contact_name ? (
                          <DetailFact
                            label={tx("Получатель", "Empfänger")}
                            value={fullInvoice.payer.contact_name}
                          />
                        ) : null}
                      </div>

                      {loadingDetailId === invoice.id ? (
                        <div className="flex items-center gap-1.5 text-muted-foreground">
                          <LoaderCircle className="size-3.5 animate-spin" />
                          {tx("Загружаем позиции счёта…", "Rechnungspositionen werden geladen…")}
                        </div>
                      ) : fullInvoice.line_items && fullInvoice.line_items.length > 0 ? (
                        <ul className="divide-y divide-border/50 rounded-md border border-border/50 bg-card/70">
                          {buildStableLineItemKeys(fullInvoice.line_items).map(({ key, line }) => {
                            const amounts = orderLineFormula(line, invCurrency, de ? "de" : "ru");
                            return (
                              <li key={key} className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 px-2.5 py-1.5">
                                <span className="min-w-0 flex-1 break-words whitespace-normal text-foreground">
                                  {line.description}
                                </span>
                                <span className="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                                  {amounts.formula}{" "}
                                  <strong className="text-foreground">{amounts.total}</strong>
                                </span>
                              </li>
                            );
                          })}
                        </ul>
                      ) : null}

                      {fullInvoice.notes?.trim() ? (
                        <div className={cn("space-y-1 rounded-lg border px-2.5 py-2 text-muted-foreground", fieldAudienceInputClass("patient"))}>
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="font-medium text-foreground/80">
                              {tx("Примечание", "Notiz")}
                            </span>
                            <FieldAudienceBadge audience="patient" lang={lang} />
                          </div>
                          <p className="whitespace-pre-wrap break-words">{fullInvoice.notes.trim()}</p>
                        </div>
                      ) : null}

                      {fullInvoice.internal_note?.trim() ? (
                        <div className={cn("space-y-1 rounded-lg border px-2.5 py-2 text-muted-foreground", fieldAudienceInputClass("internal"))}>
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="font-medium text-foreground/80">
                              {tx("Внутренняя заметка", "Interne Notiz")}
                            </span>
                            <FieldAudienceBadge audience="internal" lang={lang} />
                          </div>
                          <p className="whitespace-pre-wrap break-words">{fullInvoice.internal_note.trim()}</p>
                        </div>
                      ) : null}

                      <div className="flex justify-end border-t border-border/50 pt-2">
                        <StaffLink
                          to={`/invoices?invoice=${encodeURIComponent(invoice.id)}`}
                          className={buttonVariants({ variant: "ghost", size: "sm" })}
                        >
                          {tx("Полная карточка в «Счета»", "Vollansicht in «Rechnungen»")}
                          <ArrowUpRight className="size-3.5" />
                        </StaffLink>
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {createOpen ? (
        <Suspense fallback={null}>
          <CreateInvoiceDialog
            open
            busy={createBusy}
            dirty={createDirty}
            optionsBusy={createOptionsBusy}
            error={createError}
            optionsError={createOptionsError}
            form={createForm}
            quotes={createQuotes}
            selectedQuote={selectedCreateQuote}
            onOpenChange={(open) => {
              setCreateOpen(open);
              if (!open) setCreateError(null);
            }}
            onFormChange={setCreateForm}
            onSubmit={handleCreateSubmit}
            onRetry={() => void loadOrderCreateQuotes()}
            onOpenInvoice={(draftId) => {
              setCreateOpen(false);
              const found = (invoices ?? []).find((item) => item.id === draftId);
              if (found && isOwnOrderInvoice(found, orderId)) setEditDraftTarget(found);
            }}
          />
        </Suspense>
      ) : null}

      {editDraftTarget ? (
        <Suspense fallback={null}>
          <DraftInvoiceEditorDialog
            open
            onOpenChange={(open) => {
              if (!open) setEditDraftTarget(null);
            }}
            invoiceId={editDraftTarget.id}
            currency={editDraftTarget.currency || currency}
            lang={lang}
            receivedDefaultGross={Number(editDraftTarget.balance_due ?? editDraftTarget.total_gross ?? 0)}
            orderId={orderId}
            canEditRecipient={access.canEditPayer}
            onEditRecipient={() => staffGo(`/invoices?invoice=${encodeURIComponent(editDraftTarget.id)}`)}
            onSaved={() => {
              setEditDraftTarget(null);
              notifyChanged();
            }}
          />
        </Suspense>
      ) : null}

      {releaseTarget ? (
        <Suspense fallback={null}>
          <OrderInvoiceReleaseDialog
            invoice={releaseTarget}
            currency={currency}
            lang={lang}
            onClose={() => setReleaseTarget(null)}
            onReleased={() => notifyChanged()}
          />
        </Suspense>
      ) : null}

      {paymentTarget ? (
        <Suspense fallback={null}>
          <OrderInvoicePaymentDialog
            invoice={paymentTarget}
            currency={currency}
            lang={lang}
            onClose={() => setPaymentTarget(null)}
            onPaid={() => notifyChanged()}
          />
        </Suspense>
      ) : null}

      {deleteTarget ? (
        <Suspense fallback={null}>
          <OrderInvoiceDeleteDraftDialog
            invoice={deleteTarget}
            currency={currency}
            lang={lang}
            onClose={() => setDeleteTarget(null)}
            onDeleted={() => notifyChanged()}
          />
        </Suspense>
      ) : null}

      {pdfPreview ? (
        <Suspense fallback={null}>
          <OrderInvoicePdfPreviewDialog
            preview={pdfPreview}
            lang={lang}
            onClose={() => setPdfPreview(null)}
          />
        </Suspense>
      ) : null}
    </section>
  );
}
