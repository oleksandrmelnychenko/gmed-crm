import { useRef, useState, type FormEvent } from "react";
import { ConciergeBell, FilePlus2, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { Banner, Field, inputClass } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount, parseMoneyInput, roundCents } from "@/lib/money";

import { runAsyncAction } from "../model/async-action";
import { localizeInvoiceError } from "../model/invoice-errors";
import { ReleaseDueDateField } from "../ui/release-due-date-field";
import { patientLabel, type ConciergeBillingQueueItem } from "./model";

function formatInitialDecimal(value: string | null | undefined, fallback = ""): string {
  if (!value) return fallback;
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) return fallback;
  return String(parsed).replace(".", ",");
}

function ConciergeSetPriceDialogContent({
  item,
  onClose,
  onSaved,
}: {
  item: ConciergeBillingQueueItem;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { lang } = useLang();
  const de = lang === "de";
  const tx = (ru: string, deText: string) => (de ? deText : ru);

  const [quantity, setQuantity] = useState(() => formatInitialDecimal(item.quantity, "1"));
  const [unitPrice, setUnitPrice] = useState(() => formatInitialDecimal(item.unit_price, ""));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const parsedQty = parseMoneyInput(quantity);
  const parsedPrice = parseMoneyInput(unitPrice);
  const qtyValid = Number.isFinite(parsedQty) && parsedQty > 0;
  const priceValid = unitPrice.trim() !== "" && Number.isFinite(parsedPrice) && parsedPrice >= 0;
  const computedTotal = qtyValid && priceValid ? roundCents(parsedQty * parsedPrice) : null;
  const currency = item.currency || "EUR";

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || !qtyValid || !priceValid) return;
    setBusy(true);
    setError(null);
    await runAsyncAction(
      async () => {
        await apiFetch(`/concierge-services/${item.id}/update`, {
          method: "POST",
          body: JSON.stringify({
            quantity: parsedQty,
            unit_price: parsedPrice,
          }),
        });
        clearApiCache("/concierge-services");
        clearApiCache("/concierge-billing-queue");
        toast.success(
          tx("Цена продажи сохранена", "Verkaufspreis gespeichert"),
          4000,
        );
        onSaved();
        onClose();
      },
      (cause) => {
        setError(
          localizeInvoiceError(
            cause,
            lang,
            tx("Не удалось сохранить цену услуги.", "Der Verkaufspreis konnte nicht gespeichert werden."),
          ),
        );
      },
      () => setBusy(false),
    );
  }

  return (
    <Dialog open onOpenChange={(nextOpen) => { if (!nextOpen && !busy) onClose(); }}>
      <DialogContent
        showCloseButton={!busy}
        className="gap-0 overflow-hidden rounded-xl p-0 sm:max-w-md sm:pb-0"
        data-testid="concierge-set-price-dialog"
      >
        <DialogHeader className="shrink-0 gap-1 border-b border-border/60 bg-card px-4 py-3 pr-12 sm:px-5">
          <DialogTitle className="text-[15px] font-semibold">
            <SectionHeading icon={ConciergeBell}>
              {tx("Указать цену услуги", "Verkaufspreis festlegen")}
            </SectionHeading>
          </DialogTitle>
          <DialogDescription className="truncate text-xs">
            {[item.title, patientLabel(item), item.order_number].filter(Boolean).join(" · ")}
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={(event) => void handleSubmit(event)}>
          <div className="space-y-3 p-4 sm:p-5">
            {error ? <Banner tone="error">{error}</Banner> : null}

            <div className="grid gap-3 sm:grid-cols-2">
              <Field htmlFor="concierge-price-qty" label={tx("Количество", "Menge")}>
                <Input
                  id="concierge-price-qty"
                  className={`${inputClass} tabular-nums`}
                  inputMode="decimal"
                  disabled={busy}
                  value={quantity}
                  onChange={(event) => setQuantity(event.target.value)}
                />
              </Field>
              <Field
                htmlFor="concierge-price-unit"
                label={tx(`Цена за ед. (${currency}) *`, `Einzelpreis (${currency}) *`)}
              >
                <MoneyInput
                  id="concierge-price-unit"
                  autoFocus
                  className={`${inputClass} text-right`}
                  disabled={busy}
                  value={unitPrice}
                  placeholder="0,00"
                  onChange={(event) => setUnitPrice(event.target.value)}
                />
              </Field>
            </div>

            <div className="flex items-center justify-between rounded-lg border border-border/60 bg-muted/40 px-3 py-2 text-xs">
              <span className="text-muted-foreground">{tx("Цена продажи (итого)", "Verkaufspreis gesamt")}</span>
              <span className="font-mono text-sm font-semibold tabular-nums text-foreground">
                {computedTotal !== null ? formatMoneyAmount(computedTotal, currency) : "—"}
              </span>
            </div>
          </div>

          <div className="flex items-center justify-end gap-2 border-t border-border/60 bg-card px-4 py-3 sm:px-5">
            <Button type="button" variant="outline" size="sm" disabled={busy} onClick={onClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button type="submit" size="sm" disabled={busy || !qtyValid || !priceValid}>
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {tx("Сохранить цену", "Preis speichern")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function ConciergeSetPriceDialog({
  item,
  onClose,
  onSaved,
}: {
  item: ConciergeBillingQueueItem | null;
  onClose: () => void;
  onSaved: () => void;
}) {
  if (!item) return null;
  return <ConciergeSetPriceDialogContent key={item.id} item={item} onClose={onClose} onSaved={onSaved} />;
}

function ConciergeBillDialogContent({
  item,
  onClose,
  onCreated,
}: {
  item: ConciergeBillingQueueItem;
  onClose: () => void;
  onCreated: (invoiceId: string) => void;
}) {
  const { lang } = useLang();
  const de = lang === "de";
  const tx = (ru: string, deText: string) => (de ? deText : ru);

  const [dueDate, setDueDate] = useState("");
  const requestIdRef = useRef("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    if (!requestIdRef.current) {
      requestIdRef.current =
        typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
          ? crypto.randomUUID()
          : `${Date.now()}-${Math.random().toString(16).slice(2)}`;
    }
    setBusy(true);
    setError(null);
    await runAsyncAction(
      async () => {
        const created = await apiFetch<{ id: string; invoice_number?: string | null }>(
          `/patients/${item.patient_id}/billing-invoices`,
          {
            method: "POST",
            body: JSON.stringify({
              request_id: requestIdRef.current,
              order_id: item.order_id ?? null,
              quote_id: null,
              currency: item.currency || "EUR",
              invoice_type: "interim",
              due_date: dueDate || null,
              line_items: null,
              external_invoice_ids: [],
              concierge_service_ids: [item.id],
            }),
          },
        );
        clearApiCache("/concierge-billing-queue");
        clearApiCache("/invoices");
        const number = created.invoice_number ? ` ${created.invoice_number}` : "";
        toast.success(
          de ? `Rechnungsentwurf${number} erstellt` : `Черновик счёта${number} создан`,
          5000,
        );
        onClose();
        onCreated(created.id);
      },
      (cause) => {
        setError(
          localizeInvoiceError(
            cause,
            lang,
            tx("Не удалось создать черновик счёта.", "Der Rechnungsentwurf konnte nicht erstellt werden."),
          ),
        );
      },
      () => setBusy(false),
    );
  }

  return (
    <Dialog open onOpenChange={(nextOpen) => { if (!nextOpen && !busy) onClose(); }}>
      <DialogContent
        showCloseButton={!busy}
        className="gap-0 overflow-hidden rounded-xl p-0 sm:max-w-md sm:pb-0"
        data-testid="concierge-bill-dialog"
      >
        <DialogHeader className="shrink-0 gap-1 border-b border-border/60 bg-card px-4 py-3 pr-12 sm:px-5">
          <DialogTitle className="text-[15px] font-semibold">
            <SectionHeading icon={FilePlus2}>
              {tx("Выставить счёт пациенту", "Rechnung an Patienten erstellen")}
            </SectionHeading>
          </DialogTitle>
          <DialogDescription className="truncate text-xs">
            {patientLabel(item)}
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={(event) => void handleSubmit(event)}>
          <div className="space-y-3 p-4 sm:p-5">
            {error ? <Banner tone="error">{error}</Banner> : null}

            <dl className="space-y-2 rounded-lg border border-border/60 bg-muted/40 p-3 text-xs">
              <div className="flex items-start justify-between gap-3">
                <dt className="text-muted-foreground">{tx("Услуга", "Leistung")}</dt>
                <dd className="text-right font-medium text-foreground">{item.title}</dd>
              </div>
              {item.order_number ? (
                <div className="flex items-center justify-between gap-3">
                  <dt className="text-muted-foreground">{tx("Заказ", "Auftrag")}</dt>
                  <dd className="font-mono text-foreground">{item.order_number}</dd>
                </div>
              ) : null}
              {item.service_date ? (
                <div className="flex items-center justify-between gap-3">
                  <dt className="text-muted-foreground">{tx("Дата", "Datum")}</dt>
                  <dd className="tabular-nums text-foreground">
                    {formatAppDate(item.service_date) || item.service_date}
                  </dd>
                </div>
              ) : null}
              <div className="flex items-center justify-between gap-3 border-t border-border/60 pt-2">
                <dt className="font-medium text-muted-foreground">{tx("Сумма", "Betrag")}</dt>
                <dd className="font-mono text-sm font-semibold tabular-nums text-foreground">
                  {formatMoneyAmount(item.sale_price ?? "0", item.currency || "EUR")}
                </dd>
              </div>
            </dl>

            <Field htmlFor="concierge-bill-due" label={tx("Оплатить до", "Zahlbar bis")}>
              <ReleaseDueDateField
                ariaLabel={tx("Оплатить до", "Zahlbar bis")}
                disabled={busy}
                value={dueDate}
                className={inputClass}
                onChange={setDueDate}
              />
            </Field>
          </div>

          <div className="flex items-center justify-end gap-2 border-t border-border/60 bg-card px-4 py-3 sm:px-5">
            <Button type="button" variant="outline" size="sm" disabled={busy} onClick={onClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button type="submit" size="sm" disabled={busy}>
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {tx("Создать черновик счёта", "Entwurf erstellen")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function ConciergeBillDialog({
  item,
  onClose,
  onCreated,
}: {
  item: ConciergeBillingQueueItem | null;
  onClose: () => void;
  onCreated: (invoiceId: string) => void;
}) {
  if (!item) return null;
  return <ConciergeBillDialogContent key={item.id} item={item} onClose={onClose} onCreated={onCreated} />;
}
