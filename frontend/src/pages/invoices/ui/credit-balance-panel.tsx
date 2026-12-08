import { useMemo, useState, type ReactNode } from "react";
import { LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { Banner, StatusBadge, inputClass, selectClass, tokens } from "@/components/ui-shell";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputProblem, normalizeMoneyInput, toCents } from "@/lib/money";
import { cn } from "@/lib/utils";

import { createCreditTransfer, reverseCreditTransfer } from "../data/invoice-api";
import {
  creditTransferDefaultAmount,
  creditTransferDefaultsKey,
  creditTransferProblem,
  creditTransferTargetLabel,
  creditTransferTargets,
  type CreditTransferProblem,
  type InvoiceCreditTransfer,
  type InvoiceCreditTransferTarget,
} from "../model/overpayment";
import { formatDate } from "../model/invoice-model";
import { localizeInvoiceError } from "../model/invoice-errors";
import { GuardedDateInput } from "./guarded-date-input";

function Field({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className={tokens.text.label}>{label}</span>
      {children}
    </label>
  );
}

const PROBLEM_KEYS = {
  invalid_amount: "finance_credit_transfer_error_invalid_amount",
  exceeds_credit: "finance_credit_transfer_error_exceeds_credit",
  exceeds_target: "finance_credit_transfer_error_exceeds_target",
  no_target: "finance_credit_transfer_error_no_target",
} as const satisfies Record<CreditTransferProblem, string>;

type CreditBalancePanelProps = {
  invoiceId: string;
  currency: string;
  /** Cash beyond what the invoice asks for (overpayment or unrefunded credit note). */
  creditBalance: unknown;
  transfers: InvoiceCreditTransfer[] | undefined;
  targets: InvoiceCreditTransferTarget[] | undefined;
  canManage: boolean;
  released: boolean;
  /** Counterparty invoice: the credit belongs to the invoice recipient, not a patient. */
  counterparty?: boolean;
  onChanged: () => void;
};

/**
 * The recipient's credit balance on an invoice and its moves to other open
 * invoices of the recipient. Refunds of the credit stay in the refund section.
 */
export function CreditBalancePanel({
  invoiceId,
  currency,
  creditBalance,
  transfers,
  targets,
  canManage,
  released,
  counterparty = false,
  onChanged,
}: CreditBalancePanelProps) {
  const { t, lang } = useLang();
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const money = (value: unknown) => formatMoneyAmount(value, currency);
  const credit = Number(creditBalance ?? 0);
  // Only invoices of the same recipient person (owner decision 2026-11-12).
  const openTargets = useMemo(() => creditTransferTargets(targets), [targets]);
  const [targetId, setTargetId] = useState("");
  const [amountGross, setAmountGross] = useState("");
  const [transferredOn, setTransferredOn] = useState(() => appDateKey());
  const [dateRefused, setDateRefused] = useState(false);
  const [note, setNote] = useState("");
  const [requestId, setRequestId] = useState(() => crypto.randomUUID());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reversingId, setReversingId] = useState("");
  const [reversalReason, setReversalReason] = useState("");

  const target = openTargets.find((item) => item.invoice_id === targetId);
  // Proposes the first target again only when the credit or the targets
  // change: every realtime reload brought a new array and wiped the typed
  // transfer (QA 2026-12-08, T5-08).
  const defaultsKey = creditTransferDefaultsKey(creditBalance, openTargets);
  const [defaultsFor, setDefaultsFor] = useState<string | null>(null);
  if (defaultsFor !== defaultsKey) {
    setDefaultsFor(defaultsKey);
    const first = openTargets[0];
    setTargetId(first?.invoice_id ?? "");
    setAmountGross(first ? creditTransferDefaultAmount(creditBalance, first.balance_due) : "");
  }

  const problem = creditTransferProblem(amountGross, creditBalance, target?.balance_due);
  const hasCredit = toCents(credit) > 0;
  if (!hasCredit && !(transfers?.length)) return null;

  async function send(payload: Parameters<typeof createCreditTransfer>[1]) {
    setBusy(true);
    setError(null);
    try {
      // Another person's invoice is refused with a 422 that the error banner
      // words (`credit_transfer_other_person`, owner decision 2026-11-12).
      await createCreditTransfer(invoiceId, payload);
      setRequestId(crypto.randomUUID());
      setNote("");
      // The reload derives the amount for the new credit; nothing of the
      // booked move stays in the form (QA 2026-11-11, N2).
      setAmountGross("");
      setTransferredOn(appDateKey());
      onChanged();
    } catch (cause) {
      setError(localizeInvoiceError(cause, lang, t.common_error, currency));
    } finally {
      setBusy(false);
    }
  }

  async function submit() {
    if (problem || !target || dateRefused) return;
    await send({
      request_id: requestId,
      target_invoice_id: target.invoice_id,
      amount_gross: normalizeMoneyInput(amountGross) ?? amountGross,
      transferred_on: transferredOn,
      note: note.trim() || null,
    });
  }

  async function reverse(transferId: string) {
    if (!reversalReason.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await reverseCreditTransfer(invoiceId, transferId, { reason: reversalReason.trim() });
      setReversingId("");
      setReversalReason("");
      onChanged();
    } catch (cause) {
      setError(localizeInvoiceError(cause, lang, t.common_error, currency));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-3">
      {hasCredit ? (
        <div className="flex flex-wrap items-start justify-end gap-3 rounded-lg border border-emerald-200 bg-emerald-50/60 px-3 py-2">
          <div className="text-right">
            <div className="text-xs text-muted-foreground">
              {counterparty ? t.finance_credit_balance_amount_recipient : t.finance_credit_balance_amount}
            </div>
            <div className="font-mono font-semibold tabular-nums text-emerald-700">{money(credit)}</div>
          </div>
        </div>
      ) : null}

      {hasCredit && canManage && released ? (
        openTargets.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border px-3 py-3 text-sm text-muted-foreground">
            {counterparty ? t.finance_credit_transfer_no_targets_recipient : t.finance_credit_transfer_no_targets}
          </div>
        ) : (
          <div className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-3 sm:grid-cols-2 lg:grid-cols-3">
            <Field label={t.finance_credit_transfer_target} className="sm:col-span-2 lg:col-span-3">
              <NativeComboboxSelect
                value={targetId}
                onChange={(event) => {
                  const next = openTargets.find((item) => item.invoice_id === event.target.value);
                  setTargetId(event.target.value);
                  setAmountGross(next ? creditTransferDefaultAmount(creditBalance, next.balance_due) : "");
                }}
                className={selectClass}
              >
                {openTargets.map((item) => (
                  <option key={item.invoice_id} value={item.invoice_id}>
                    {creditTransferTargetLabel(item, t.finance_credit_transfer_target_option, lang, money)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            <Field label={t.finance_credit_transfer_amount}>
              <MoneyInput
                value={amountGross}
                onChange={(event) => setAmountGross(event.target.value)}
                className={inputClass}
              />
            </Field>
            <Field label={t.finance_credit_transfer_date}>
              <GuardedDateInput
                onRefusedChange={setDateRefused}
                max={appDateKey()}
                value={transferredOn}
                onChange={(event) => setTransferredOn(event.target.value)}
                className={inputClass}
              />
            </Field>
            <Field label={t.finance_credit_transfer_note}>
              <Input value={note} onChange={(event) => setNote(event.target.value)} className={inputClass} />
            </Field>
            <div className="flex flex-wrap items-center justify-between gap-3 sm:col-span-2 lg:col-span-3">
              <span className="text-sm text-rose-700" aria-live="polite">
                {/* The field names an unreadable or zero amount itself. */}
                {problem && amountGross && !(problem === "invalid_amount" && moneyInputProblem(amountGross))
                  ? counterparty && problem === "exceeds_credit"
                    ? t.finance_credit_transfer_error_exceeds_credit_recipient
                    : t[PROBLEM_KEYS[problem]]
                  : null}
              </span>
              <Button type="button" disabled={busy || problem !== null || !transferredOn || dateRefused} onClick={() => void submit()}>
                {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {t.finance_credit_transfer_submit}
              </Button>
            </div>
          </div>
        )
      ) : null}

      {error ? <Banner tone="error">{error}</Banner> : null}

      {transfers?.length ? (
        <div className="space-y-2">
          <div className={tokens.text.label}>{t.finance_credit_transfer_history_title}</div>
          {transfers.map((transfer) => (
            <div
              key={transfer.id}
              className={cn(
                "rounded-lg border border-border/70 bg-background/70 p-3",
                transfer.is_reversed && "opacity-70",
              )}
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 text-sm">
                  <div className="flex flex-wrap items-center gap-2 font-semibold text-foreground">
                    {transfer.direction === "out"
                      ? t.finance_credit_transfer_out.replace("{number}", transfer.target_invoice_number)
                      : t.finance_credit_transfer_in.replace("{number}", transfer.source_invoice_number)}
                    {transfer.is_reversed ? (
                      <StatusBadge tone="neutral">{t.finance_credit_transfer_reversed}</StatusBadge>
                    ) : null}
                  </div>
                  <div className="mt-1 text-xs text-muted-foreground">
                    {formatDate(transfer.transferred_on, locale)} · {transfer.created_by_name}
                    {transfer.note ? ` · ${transfer.note}` : ""}
                  </div>
                </div>
                <div className="text-right">
                  <div className="font-mono font-semibold tabular-nums text-foreground">
                    {transfer.direction === "out" ? "−" : "+"}
                    {money(transfer.amount_gross)}
                  </div>
                  {canManage && !transfer.is_reversed ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="mt-1 h-7 px-2 text-xs"
                      onClick={() => {
                        setReversingId(transfer.id);
                        setReversalReason("");
                      }}
                    >
                      {t.finance_credit_transfer_reverse}
                    </Button>
                  ) : null}
                </div>
              </div>
              {reversingId === transfer.id ? (
                <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                  <Input
                    value={reversalReason}
                    onChange={(event) => setReversalReason(event.target.value)}
                    placeholder={t.finance_credit_transfer_reversal_reason}
                    className={inputClass}
                  />
                  <div className="flex gap-2">
                    <Button type="button" variant="outline" onClick={() => setReversingId("")}>
                      {t.common_cancel}
                    </Button>
                    <Button
                      type="button"
                      disabled={busy || !reversalReason.trim()}
                      onClick={() => void reverse(transfer.id)}
                    >
                      {t.finance_credit_transfer_reverse}
                    </Button>
                  </div>
                </div>
              ) : null}
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}
