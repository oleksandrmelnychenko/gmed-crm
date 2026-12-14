import { useEffect, useId, useState } from "react";
import { Ban, LoaderCircle } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";

import { cancelOrder, fetchOrderCancellationPreview } from "../data/order-cancellation-api";
import { runWithFinally } from "../model/async-task";
import {
  ORDER_CANCEL_REASON_MAX,
  isValidOrderCancelReason,
  orderCancellationBalance,
  orderCancellationErrorMessage,
  orderCancellationOverInvoiced,
  orderCancellationReasonLabel,
  type OrderCancellationSettlement,
  type OrderCancellationSummary,
} from "../model/order-cancellation";

type Bilingual = (ru: string, de: string) => string;

function bilingual(lang: Lang): Bilingual {
  return (ru, de) => (lang === "de" ? de : ru);
}

export function OrderCancellationBasis({
  settlement,
  lang,
}: {
  settlement: OrderCancellationSettlement;
  lang: Lang;
}) {
  const tx = bilingual(lang);
  const money = (value: number) => formatMoneyAmount(value, settlement.currency);
  const balance = orderCancellationBalance(settlement);
  const overInvoiced = orderCancellationOverInvoiced(settlement);
  const rows: Array<[string, number]> = [
    [tx("Оказано и подлежит оплате", "Erbracht und abzurechnen"), settlement.accrued_gross],
    [tx("Выставлено счетами", "In Rechnung gestellt"), settlement.invoiced_gross],
    ...(settlement.advance_invoiced_gross > 0
      ? ([[tx("Выставлено авансом", "Als Vorauszahlung berechnet"), settlement.advance_invoiced_gross]] as Array<[string, number]>)
      : []),
    [tx("Получено от пациента", "Vom Patienten erhalten"), settlement.paid_gross],
  ];
  return (
    <div className="grid gap-2 text-xs">
      <dl className={cn("grid gap-1.5", rows.length > 3 ? "sm:grid-cols-2" : "sm:grid-cols-3")}>
        {rows.map(([label, value]) => (
          <div key={label} className="rounded-lg border border-border/70 bg-card px-3 py-2">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="mt-0.5 font-mono text-sm font-semibold tabular-nums text-foreground">
              {money(value)}
            </dd>
          </div>
        ))}
      </dl>
      <p className="font-medium text-foreground" data-testid="order-cancellation-balance">
        {balance.kind === "to_bill"
          ? <>
              {tx("К итоговому расчёту: пациент должен ещё ", "Für die Schlussabrechnung: Der Patient schuldet noch ")}
              <span className="money">{money(balance.amount)}</span>
              {settlement.uninvoiced_gross > 0 ? (
                <>
                  {tx(" (не выставлено счётом: ", " (noch nicht berechnet: ")}
                  <span className="money">{money(settlement.uninvoiced_gross)}</span>
                  )
                </>
              ) : null}
              .
            </>
          : balance.kind === "to_refund"
            ? <>
                {tx("Пациенту к возврату: ", "Rückerstattung an den Patienten: ")}
                <span className="money">{money(balance.amount)}</span>.
              </>
            : overInvoiced > 0
              ? tx(
                  "Оказанное оплачено, но расчёт не закрыт: есть счета за неоказанные услуги.",
                  "Die erbrachten Leistungen sind bezahlt, die Abrechnung ist aber offen: Es gibt Rechnungen für nicht erbrachte Leistungen.",
                )
              : tx(
                  "Расчёты закрыты: оказанное оплачено полностью.",
                  "Ausgeglichen: Die erbrachten Leistungen sind vollständig bezahlt.",
                )}
      </p>
      {overInvoiced > 0 ? (
        <p className="font-medium text-amber-800 dark:text-amber-300" data-testid="order-cancellation-to-credit">
          {tx("Бухгалтерии: счета заказа на ", "Für die Buchhaltung: Rechnungen des Auftrags über ")}
          <span className="money">{money(overInvoiced)}</span>
          {tx(
            " выставлены за неоказанные услуги — нужен сторно-счёт или кредит-нота. Счета не отменяются автоматически.",
            " betreffen nicht erbrachte Leistungen – Storno oder Gutschrift erforderlich. Rechnungen werden nicht automatisch storniert.",
          )}
        </p>
      ) : null}
      {settlement.pending_overage_gross > 0 ? (
        <p className="text-muted-foreground" data-testid="order-cancellation-pending-overage">
          {tx("Превышение по тарифу ", "Mehrverbrauch aus dem Tarif von ")}
          <span className="money">{money(settlement.pending_overage_gross)}</span>
          {tx(
            " ждёт решения и не входит в суммы выше. Если его подтвердят, оно войдёт в расчёт.",
            " wartet auf eine Entscheidung und ist in den Beträgen oben nicht enthalten. Wird er bestätigt, kommt er zur Abrechnung hinzu.",
          )}
        </p>
      ) : null}
      {settlement.lines.length > 0 ? (
        <ul className="grid gap-1">
          {(() => {
            const seen = new Map<string, number>();
            return settlement.lines.map((line) => {
              const base = `${line.description}\u0000${line.gross}`;
              const count = (seen.get(base) ?? 0) + 1;
              seen.set(base, count);
              return (
                <li
                  key={`${base}\u0000${count}`}
                  className="flex min-w-0 items-baseline justify-between gap-3 border-t border-border/50 pt-1"
                >
                  <span className="min-w-0 break-words text-muted-foreground">{line.description}</span>
                  <span className="shrink-0 font-mono tabular-nums text-foreground">
                    {money(line.gross)}
                  </span>
                </li>
              );
            });
          })()}
        </ul>
      ) : null}
    </div>
  );
}

export function OrderCancellationBanner({
  reason,
  cancelledAtLabel,
  settlement,
  lang,
}: {
  reason: string | null;
  cancelledAtLabel: string | null;
  settlement: OrderCancellationSettlement | null;
  lang: Lang;
}) {
  const tx = bilingual(lang);
  return (
    <Banner tone="warning" withIcon>
      <div className="grid gap-2" data-testid="order-cancellation-banner">
        {cancelledAtLabel ? <p className="font-semibold">{cancelledAtLabel}</p> : null}
        {reason ? (
          <p className="whitespace-pre-wrap break-words">
            {tx("Причина", "Grund")}: {orderCancellationReasonLabel(reason, lang)}
          </p>
        ) : null}
        {settlement ? <OrderCancellationBasis settlement={settlement} lang={lang} /> : null}
      </div>
    </Banner>
  );
}

export function OrderCancellationDialog({
  orderId,
  open,
  lang,
  onClose,
  onCancelled,
}: {
  orderId: string | null;
  open: boolean;
  lang: Lang;
  onClose: () => void;
  onCancelled: (summary: OrderCancellationSummary) => void;
}) {
  if (!open || !orderId) return null;
  return (
    <OrderCancellationDialogOpen
      key={orderId}
      orderId={orderId}
      lang={lang}
      onClose={onClose}
      onCancelled={onCancelled}
    />
  );
}

function OrderCancellationDialogOpen({
  orderId,
  lang,
  onClose,
  onCancelled,
}: {
  orderId: string;
  lang: Lang;
  onClose: () => void;
  onCancelled: (summary: OrderCancellationSummary) => void;
}) {
  const tx = bilingual(lang);
  const reasonId = useId();
  const [reason, setReason] = useState("");
  const [previewState, setPreviewState] = useState<{
    orderId: string;
    summary: OrderCancellationSummary | null;
    cause: unknown;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    fetchOrderCancellationPreview(orderId)
      .then((value) => {
        if (active) setPreviewState({ orderId, summary: value, cause: null });
      })
      .catch((cause: unknown) => {
        if (active) setPreviewState({ orderId, summary: null, cause });
      });
    return () => {
      active = false;
    };
  }, [orderId]);

  const preview = previewState?.orderId === orderId ? previewState.summary : null;
  const previewError =
    previewState?.orderId === orderId && previewState.cause !== null
      ? orderCancellationErrorMessage(previewState.cause, tx)
      : "";

  const reasonValid = isValidOrderCancelReason(reason);
  const draftInvoices = preview?.draft_invoices ?? [];

  async function submit() {
    if (busy || !preview || draftInvoices.length > 0) return;
    if (!reasonValid) {
      setError(
        tx(
          "Укажите причину отмены (от 3 символов).",
          "Bitte einen Stornogrund angeben (mindestens 3 Zeichen).",
        ),
      );
      return;
    }
    setBusy(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          const summary = await cancelOrder(orderId, reason.trim());
          toast.success(tx("Заказ отменён.", "Auftrag storniert."));
          onClose();
          onCancelled(summary);
        } catch (cause) {
          setError(orderCancellationErrorMessage(cause, tx));
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  const money = (value: number) =>
    formatMoneyAmount(value, preview?.settlement?.currency ?? "EUR");

  return (
    <Dialog
      dirty={reason.trim().length > 0 && !busy}
      open
      onOpenChange={(next) => {
        if (!next && !busy) onClose();
      }}
    >
      <DialogContent className="sm:max-w-[560px]">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={Ban}>{tx("Отменить заказ", "Auftrag stornieren")}</SectionHeading></DialogTitle>
            <DialogDescription>
              {tx(
                "Невыполненное будет отменено, оказанное останется.",
                "Nicht Erbrachtes wird storniert, Erbrachtes bleibt.",
              )}
            </DialogDescription>
          </DialogHeader>
          <form
            className="grid gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            {previewError ? (
              <Banner tone="error" withIcon>
                {previewError}
              </Banner>
            ) : !preview ? (
              <p className="flex items-center gap-2 text-sm text-muted-foreground">
                <LoaderCircle className="size-4 animate-spin" />
                {tx("Проверяем, что будет отменено…", "Prüfe, was storniert wird…")}
              </p>
            ) : (
              <div className="grid gap-3 rounded-lg border border-border bg-muted/20 p-3 text-sm">
                <div className="grid gap-1">
                  <p className="font-medium text-foreground">{tx("Будет отменено", "Wird storniert")}</p>
                  <ul className="grid gap-0.5 text-xs text-muted-foreground" data-testid="order-cancellation-preview">
                    <li>
                      {tx("Запланированные услуги", "Geplante Leistungen")}:{" "}
                      {preview.cancelled_services.length}
                      {preview.cancelled_services.length > 0 ? (
                        <>
                          {" · "}
                          <span className="money">{money(preview.cancelled_services.reduce((sum, item) => sum + item.gross, 0))}</span>
                        </>
                      ) : null}
                    </li>
                    {preview.cancelled_services.map((service) => (
                      <li key={service.id} className="pl-3">
                        {service.description} · <span className="money">{money(service.gross)}</span>
                      </li>
                    ))}
                    <li>
                      {tx("Предстоящие приёмы", "Anstehende Termine")}:{" "}
                      {preview.cancelled_appointment_ids.length -
                        preview.cancelled_past_appointment_ids.length}
                    </li>
                    {preview.cancelled_past_appointment_ids.length > 0 ? (
                      <li data-testid="order-cancel-past-appointments">
                        {tx("Прошедшие незавершённые приёмы", "Vergangene, nicht abgeschlossene Termine")}:{" "}
                        {preview.cancelled_past_appointment_ids.length}
                      </li>
                    ) : null}
                    {preview.kept_past_appointment_ids.length > 0 ? (
                      <li data-testid="order-cancel-past-appointments-kept">
                        {tx(
                          "Прошедшие приёмы остаются открытыми",
                          "Vergangene Termine bleiben offen",
                        )}
                        : {preview.kept_past_appointment_ids.length}
                      </li>
                    ) : null}
                    {preview.cancelled_concierge_service_ids.length > 0 ? (
                      <li data-testid="order-cancel-concierge-services">
                        {tx("Консьерж-сервисы", "Concierge-Services")}:{" "}
                        {preview.cancelled_concierge_service_ids.length}
                      </li>
                    ) : null}
                    {preview.kept_concierge_service_ids.length > 0 ? (
                      <li data-testid="order-cancel-concierge-bookings-kept">
                        {tx(
                          "Консьерж-сервисы на решение консьержа",
                          "Concierge-Services zur Entscheidung",
                        )}
                        :{" "}
                        {preview.kept_concierge_service_ids.length}
                      </li>
                    ) : null}
                    <li>
                      {tx("Открытые предложения (сметы)", "Offene Angebote")}:{" "}
                      {preview.closed_quotes.length > 0
                        ? preview.closed_quotes.map((quote) => quote.quote_number).join(", ")
                        : "0"}
                    </li>
                    {preview.rejected_amendment_ids.length > 0 ? (
                      <li>
                        {tx("Изменения суммы на согласовании", "Ausstehende Betragsänderungen")}:{" "}
                        {preview.rejected_amendment_ids.length}
                      </li>
                    ) : null}
                  </ul>
                </div>
                {preview.settlement ? (
                  <div className="grid gap-1">
                    <p className="font-medium text-foreground">
                      {tx("Остаётся основанием для расчёта", "Bleibt Grundlage der Abrechnung")}
                    </p>
                    <OrderCancellationBasis settlement={preview.settlement} lang={lang} />
                  </div>
                ) : null}
              </div>
            )}
            {draftInvoices.length > 0 ? (
              <Banner tone="warning" withIcon>
                <span data-testid="order-cancellation-draft-invoices">
                  {tx(
                    "Запланированные услуги есть в черновиках счетов. Сначала отмените черновики, затем заказ:",
                    "Geplante Leistungen stehen in Rechnungsentwürfen. Bitte zuerst die Entwürfe stornieren, dann den Auftrag:",
                  )}{" "}
                  <span className="money">
                    {draftInvoices
                      .map((invoice) => formatMoneyAmount(invoice.total_gross, invoice.currency))
                      .join(", ")}
                  </span>
                </span>
              </Banner>
            ) : null}
            <Field label={tx("Причина отмены", "Stornogrund")} htmlFor={reasonId} required>
              <textarea
                id={reasonId}
                className={cn(textareaClass, "min-h-20")}
                value={reason}
                maxLength={ORDER_CANCEL_REASON_MAX}
                disabled={busy}
                aria-invalid={Boolean(error) && !reasonValid}
                onChange={(event) => setReason(event.target.value)}
              />
            </Field>
            {error ? (
              <div
                role="alert"
                className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive"
              >
                <p>{error}</p>
              </div>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
                {tx("Не отменять", "Nicht stornieren")}
              </Button>
              <Button
                type="submit"
                variant="destructive"
                disabled={busy || !preview || !reasonValid || Boolean(previewError) || draftInvoices.length > 0}
              >
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {tx("Отменить заказ", "Auftrag stornieren")}
              </Button>
            </DialogFooter>
          </form>
      </DialogContent>
    </Dialog>
  );
}
