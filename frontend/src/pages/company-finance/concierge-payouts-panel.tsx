import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { History, Loader2, Undo2, Wallet } from "lucide-react";

import { useReadOnly } from "@/components/read-only-scope";
import { Banner as ShellBanner, selectClass as shellSelectClassName } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { apiFetch } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";

import { runAsyncAction } from "./async-action";
import {
  defaultPayoutAccount,
  payoutAccounts,
  payoutEarliestDate,
  payoutSelectedTotal,
  validatePayoutForm,
  type ConciergePayout,
  type ConciergePayoutCreatePayload,
  type ConciergePayoutOpenGroup,
  type ConciergePayoutsPayload,
} from "./concierge-payouts-model";
import {
  companyFinanceErrorBalance,
  companyFinanceErrorCode,
  localizeCompanyFinanceError,
} from "./errors";
import type { CompanyFinancialAccount } from "./types";
import { useFinanceAutoRefresh } from "./use-finance-auto-refresh";

const PAYOUT_REALTIME_EVENTS = [
  "realtime.connected", "realtime.resync_required",
  "concierge_expense.posted", "concierge_expense.reversed",
  "concierge_expense.payout_created", "concierge_expense.payout_reversed",
] as const;

const textByLanguage = {
  ru: {
    title: "К возмещению консьержам",
    receipts: (count: number) => `Чеков: ${count}`,
    pay: "Выплатить",
    history: "Выплаты",
    payTitle: (name: string) => `Выплата: ${name}`,
    date: "Дата выплаты",
    account: "Счёт GMED",
    selectAccount: "Выберите счёт",
    reference: "Назначение платежа",
    total: "К выплате",
    patientless: "Без пациента",
    cancel: "Отмена",
    confirm: "Записать выплату",
    confirmNegative: "Подтверждаю: счёт уйдёт в минус",
    negativeWarning: (after: string) => `После выплаты остаток счёта станет отрицательным: ${after}.`,
    errors: {
      receipts: "Отметьте хотя бы один чек.",
      date: "Дата выплаты — не раньше последнего чека и не позже сегодняшнего дня.",
      account: "Выберите активный счёт в валюте чеков.",
    },
    payFailed: "Не удалось записать выплату.",
    loadFailed: "Не удалось загрузить выплаты.",
    changed: "Список чеков изменился. Проверьте выплату ещё раз.",
    historyTitle: "Выплаты консьержам",
    noPayouts: "Выплат пока нет",
    paid: "Выплачено",
    reversed: "Отменена",
    reverse: "Отменить выплату",
    reverseTitle: "Отмена выплаты",
    reverseDate: "Дата отмены",
    reverseReason: "Причина",
    reverseConfirm: "Отменить выплату",
    reverseFailed: "Не удалось отменить выплату.",
    reversedLine: (date: string, reason: string) => `Отменена ${date}: ${reason}`,
    back: "Назад",
  },
  de: {
    title: "Erstattung an Concierges",
    receipts: (count: number) => `Belege: ${count}`,
    pay: "Auszahlen",
    history: "Auszahlungen",
    payTitle: (name: string) => `Auszahlung: ${name}`,
    date: "Auszahlungsdatum",
    account: "GMED-Konto",
    selectAccount: "Konto wählen",
    reference: "Verwendungszweck",
    total: "Auszahlungsbetrag",
    patientless: "Ohne Patient",
    cancel: "Abbrechen",
    confirm: "Auszahlung buchen",
    confirmNegative: "Bestätigt: Das Konto geht ins Minus",
    negativeWarning: (after: string) => `Nach der Auszahlung ist der Kontostand negativ: ${after}.`,
    errors: {
      receipts: "Bitte mindestens einen Beleg markieren.",
      date: "Auszahlungsdatum: nicht vor dem letzten Beleg und nicht nach heute.",
      account: "Bitte ein aktives Konto in der Belegwährung wählen.",
    },
    payFailed: "Die Auszahlung konnte nicht gebucht werden.",
    loadFailed: "Die Auszahlungen konnten nicht geladen werden.",
    changed: "Die Belegliste hat sich geändert. Bitte die Auszahlung erneut prüfen.",
    historyTitle: "Auszahlungen an Concierges",
    noPayouts: "Noch keine Auszahlungen",
    paid: "Ausgezahlt",
    reversed: "Storniert",
    reverse: "Auszahlung stornieren",
    reverseTitle: "Auszahlung stornieren",
    reverseDate: "Stornodatum",
    reverseReason: "Grund",
    reverseConfirm: "Auszahlung stornieren",
    reverseFailed: "Die Auszahlung konnte nicht storniert werden.",
    reversedLine: (date: string, reason: string) => `Storniert am ${date}: ${reason}`,
    back: "Zurück",
  },
} as const;

type Props = {
  accounts: CompanyFinancialAccount[];
  reloadToken: number;
  onChanged: () => void;
};

type PayForm = {
  group: ConciergePayoutOpenGroup;
  selected: Set<string>;
  paidOn: string;
  accountId: string;
  reference: string;
  requestId: string;
  confirmNegative: boolean;
  balanceAfter: number | null;
};

type ReverseForm = {
  payout: ConciergePayout;
  effectiveOn: string;
  reason: string;
  requestId: string;
};

function dateLabel(value: string | null) {
  if (!value) return "—";
  return formatAppDate(value) || value;
}

const fieldSelectClass = cn(
  shellSelectClassName,
  "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-sm pointer-coarse:min-h-11",
);

export function ConciergePayoutsPanel({ accounts, reloadToken, onChanged }: Props) {
  const { lang } = useLang();
  const text = textByLanguage[lang];
  const readOnly = useReadOnly();
  const [data, setData] = useState<ConciergePayoutsPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [payForm, setPayForm] = useState<PayForm | null>(null);
  const [payBusy, setPayBusy] = useState(false);
  const [payError, setPayError] = useState<string | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [reverseForm, setReverseForm] = useState<ReverseForm | null>(null);
  const [reverseBusy, setReverseBusy] = useState(false);
  const [reverseError, setReverseError] = useState<string | null>(null);
  const mountedRef = useRef(true);
  const requestRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  const load = useCallback(async () => {
    let loaded: ConciergePayoutsPayload | null = null;
    const request = requestRef.current + 1;
    requestRef.current = request;
    setLoading(true);
    await runAsyncAction(
      async () => {
        const result = await apiFetch<ConciergePayoutsPayload>("/concierge-expense-payouts", { forceFresh: true });
        if (mountedRef.current && requestRef.current === request) {
          loaded = result;
          setData(result);
          setLoadError(null);
        }
      },
      (error) => {
        if (mountedRef.current && requestRef.current === request) {
          setLoadError(localizeCompanyFinanceError(error, lang, text.loadFailed));
        }
      },
      () => {
        if (mountedRef.current && requestRef.current === request) setLoading(false);
      },
    );
    return loaded as ConciergePayoutsPayload | null;
  }, [lang, text.loadFailed]);

  useEffect(() => { void load(); }, [load, reloadToken]);
  useFinanceAutoRefresh(() => { void load(); }, loading || payBusy || reverseBusy, true, PAYOUT_REALTIME_EVENTS);

  const today = appDateKey();
  const canPay = Boolean(data?.can_pay) && !readOnly;

  function openPay(group: ConciergePayoutOpenGroup) {
    const selected = new Set(group.items.map((item) => item.expense_id));
    const options = payoutAccounts(accounts, group.currency, today);
    setPayError(null);
    setPayForm({
      group,
      selected,
      paidOn: today,
      accountId: defaultPayoutAccount(options)?.id ?? "",
      reference: "",
      requestId: crypto.randomUUID(),
      confirmNegative: false,
      balanceAfter: null,
    });
  }

  const payAccounts = useMemo(
    () => (payForm ? payoutAccounts(accounts, payForm.group.currency, payForm.paidOn) : []),
    [accounts, payForm],
  );
  const payErrors = payForm
    ? validatePayoutForm(payForm.group, payForm.selected, payForm.paidOn, payForm.accountId, accounts, today)
    : [];
  const payTotal = payForm ? payoutSelectedTotal(payForm.group, payForm.selected) : "0.00";
  const needsNegativeConfirmation = Boolean(payForm && payForm.balanceAfter !== null);

  async function submitPay(event: FormEvent) {
    event.preventDefault();
    if (!payForm || !canPay || payErrors.length) return;
    if (needsNegativeConfirmation && !payForm.confirmNegative) return;
    const payload: ConciergePayoutCreatePayload = {
      request_id: payForm.requestId,
      concierge_user_id: payForm.group.concierge_user_id,
      expense_ids: payForm.group.items
        .filter((item) => payForm.selected.has(item.expense_id))
        .map((item) => item.expense_id),
      source_account_id: payForm.accountId,
      paid_on: payForm.paidOn,
      reference: payForm.reference.trim() || null,
      note: null,
      confirm_negative_balance: payForm.confirmNegative,
    };
    setPayBusy(true);
    setPayError(null);
    await runAsyncAction(
      async () => {
        await apiFetch<{ id: string }>("/concierge-expense-payouts", {
          method: "POST",
          body: JSON.stringify(payload),
        });
        setPayForm(null);
        await load();
        onChanged();
      },
      (error) => {
        const code = companyFinanceErrorCode(error);
        if (code === "account_negative_balance_confirmation_required") {
          const after = companyFinanceErrorBalance(error, "balance_after");
          setPayForm((current) => (current ? { ...current, confirmNegative: false, balanceAfter: after ?? 0 } : current));
          return;
        }
        const body = (error as { body?: { code?: unknown } } | null)?.body;
        if (body?.code === "concierge_payout_receipts_changed") {
          setPayError(text.changed);
          void load().then((fresh) => {
            if (!fresh) return;
            // What is still open stays chosen; with nothing left the form closes.
            const group = fresh.open.find((row) =>
              row.concierge_user_id === payForm.group.concierge_user_id && row.currency === payForm.group.currency);
            if (!group) {
              setPayForm(null);
              setLoadError(text.changed);
              return;
            }
            changePay({
              group,
              selected: new Set(group.items.map((item) => item.expense_id).filter((id) => payForm.selected.has(id))),
            });
          });
          return;
        }
        setPayError(localizeCompanyFinanceError(error, lang, text.payFailed, payForm.group.currency));
      },
      () => setPayBusy(false),
    );
  }

  function changePay(patch: Partial<PayForm>) {
    // Anything that changes the sum, the day or the account is a new payout.
    setPayForm((current) => (current
      ? { ...current, ...patch, requestId: crypto.randomUUID(), confirmNegative: false, balanceAfter: null }
      : current));
  }

  function toggleReceipt(expenseId: string, checked: boolean) {
    if (!payForm) return;
    const selected = new Set(payForm.selected);
    if (checked) selected.add(expenseId);
    else selected.delete(expenseId);
    const earliest = payoutEarliestDate(payForm.group, selected);
    changePay({ selected, paidOn: payForm.paidOn < earliest ? earliest : payForm.paidOn });
  }

  async function submitReverse(event: FormEvent) {
    event.preventDefault();
    if (!reverseForm || !canPay || !reverseForm.reason.trim()) return;
    setReverseBusy(true);
    setReverseError(null);
    await runAsyncAction(
      async () => {
        await apiFetch<{ id: string }>(`/concierge-expense-payouts/${reverseForm.payout.id}/reversal`, {
          method: "POST",
          body: JSON.stringify({
            request_id: reverseForm.requestId,
            effective_on: reverseForm.effectiveOn,
            reason: reverseForm.reason.trim(),
          }),
        });
        setReverseForm(null);
        await load();
        onChanged();
      },
      (error) => setReverseError(
        localizeCompanyFinanceError(error, lang, text.reverseFailed, reverseForm.payout.currency),
      ),
      () => setReverseBusy(false),
    );
  }

  const open = data?.open ?? [];
  const payouts = data?.payouts ?? [];
  if (!loadError && !open.length && !payouts.length) return null;

  return (
    <section className="mb-3 rounded-lg border border-border/70 bg-card p-3" data-testid="concierge-payouts-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold"><SectionHeading icon={Wallet}>{open.length ? text.title : text.historyTitle}</SectionHeading></h3>
        {payouts.length ? (
          <Button type="button" variant="outline" size="sm" data-testid="concierge-payouts-history-open" onClick={() => setHistoryOpen(true)}>
            <History className="size-4" />
            {text.history}
          </Button>
        ) : null}
      </div>
      {loadError ? <div className="mt-2"><ShellBanner tone="error">{loadError}</ShellBanner></div> : null}
      {open.length ? (
        <ul className="mt-2 divide-y divide-border/60">
          {open.map((group) => (
            <li
              key={`${group.concierge_user_id}:${group.currency}`}
              className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 py-2"
              data-testid="concierge-payout-open-group"
            >
              <div className="min-w-0">
                <div className="truncate text-sm font-medium">{group.concierge_name}</div>
                <div className="text-xs text-muted-foreground">{text.receipts(group.items.length)}</div>
              </div>
              <div className="flex items-center gap-3">
                <span className="money text-sm font-semibold">{formatMoneyAmount(group.total, group.currency)}</span>
                {canPay ? (
                  <Button type="button" size="sm" data-action="write" data-testid="concierge-payout-open" onClick={() => openPay(group)}>
                    {text.pay}
                  </Button>
                ) : null}
              </div>
            </li>
          ))}
        </ul>
      ) : null}

      <Dialog open={payForm !== null} onOpenChange={(next) => { if (!next && !payBusy) setPayForm(null); }}>
        <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-xl">
          {payForm ? (
            <form className="flex min-w-0 flex-col gap-3" onSubmit={(event) => void submitPay(event)} data-testid="concierge-payout-form">
              <DialogHeader>
                <DialogTitle>{text.payTitle(payForm.group.concierge_name)}</DialogTitle>
              </DialogHeader>
              <ul className="divide-y divide-border/60 rounded-md border border-border/70">
                {payForm.group.items.map((item) => (
                  <li key={item.expense_id}>
                    <label className="flex min-w-0 cursor-pointer items-center gap-3 px-3 py-2 text-sm">
                      <input
                        type="checkbox"
                        checked={payForm.selected.has(item.expense_id)}
                        disabled={payBusy}
                        onChange={(event) => toggleReceipt(item.expense_id, event.target.checked)}
                      />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-medium">{item.vendor_name}</span>
                        <span className="block truncate text-xs text-muted-foreground">
                          {dateLabel(item.expense_date)} · {item.patient_name || text.patientless}{item.order_number ? ` · ${item.order_number}` : ""}
                        </span>
                      </span>
                      <span className="money shrink-0">{formatMoneyAmount(item.amount_gross, payForm.group.currency)}</span>
                    </label>
                  </li>
                ))}
              </ul>
              <div className="grid min-w-0 gap-3 sm:grid-cols-2">
                <label className="block text-xs font-medium">
                  {text.date} <span className="text-destructive">*</span>
                  <Input
                    className="mt-1 h-9 bg-field text-base lg:text-sm"
                    type="date"
                    required
                    min={payoutEarliestDate(payForm.group, payForm.selected) || undefined}
                    max={today}
                    value={payForm.paidOn}
                    disabled={payBusy}
                    onChange={(event) => changePay({ paidOn: event.target.value })}
                  />
                </label>
                <label className="block text-xs font-medium">
                  {text.account} <span className="text-destructive">*</span>
                  <NativeComboboxSelect
                    className={fieldSelectClass}
                    value={payForm.accountId}
                    disabled={payBusy}
                    onChange={(event) => changePay({ accountId: event.target.value })}
                  >
                    <option value="">{text.selectAccount}</option>
                    {payAccounts.map((account) => (
                      <option key={account.id} value={account.id}>{account.name} · {account.currency}</option>
                    ))}
                  </NativeComboboxSelect>
                </label>
              </div>
              <label className="block text-xs font-medium">
                {text.reference}
                <Input
                  className="mt-1 h-9 bg-field text-base lg:text-sm"
                  maxLength={120}
                  value={payForm.reference}
                  disabled={payBusy}
                  onChange={(event) => setPayForm((current) => (current ? { ...current, reference: event.target.value } : current))}
                />
              </label>
              <div className="flex items-center justify-between rounded-md bg-muted/50 px-3 py-2 text-sm">
                <span className="font-medium">{text.total}</span>
                <span className="money text-base font-semibold" data-testid="concierge-payout-total">
                  {formatMoneyAmount(payTotal, payForm.group.currency)}
                </span>
              </div>
              {payErrors.length ? (
                <ShellBanner tone="warning">{payErrors.map((code) => text.errors[code]).join(" ")}</ShellBanner>
              ) : null}
              {needsNegativeConfirmation ? (
                <div className="space-y-2">
                  <ShellBanner tone="warning" withIcon>
                    {text.negativeWarning(formatMoneyAmount(payForm.balanceAfter ?? 0, payForm.group.currency))}
                  </ShellBanner>
                  <label className="flex items-center gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={payForm.confirmNegative}
                      disabled={payBusy}
                      onChange={(event) => setPayForm((current) => (current ? { ...current, confirmNegative: event.target.checked } : current))}
                    />
                    {text.confirmNegative}
                  </label>
                </div>
              ) : null}
              {payError ? <ShellBanner tone="error">{payError}</ShellBanner> : null}
              <div className="flex flex-wrap justify-end gap-2">
                <Button type="button" variant="outline" disabled={payBusy} onClick={() => setPayForm(null)}>{text.cancel}</Button>
                <Button
                  type="submit"
                  data-action="write"
                  data-testid="concierge-payout-submit"
                  disabled={!canPay || payBusy || payErrors.length > 0 || (needsNegativeConfirmation && !payForm.confirmNegative)}
                >
                  {payBusy ? <Loader2 className="size-4 animate-spin" /> : null}
                  {text.confirm}
                </Button>
              </div>
            </form>
          ) : null}
        </DialogContent>
      </Dialog>

      <Dialog open={historyOpen} onOpenChange={(next) => { if (!reverseBusy) { setHistoryOpen(next); if (!next) setReverseForm(null); } }}>
        <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>{reverseForm ? text.reverseTitle : text.historyTitle}</DialogTitle>
          </DialogHeader>
          {reverseForm ? (
            <form className="flex min-w-0 flex-col gap-3" onSubmit={(event) => void submitReverse(event)} data-testid="concierge-payout-reverse-form">
              <div className="flex items-center justify-between gap-3 rounded-md bg-muted/50 px-3 py-2 text-sm">
                <span className="min-w-0 truncate">{reverseForm.payout.concierge_name} · {dateLabel(reverseForm.payout.paid_on)}</span>
                <span className="money shrink-0 font-semibold">{formatMoneyAmount(reverseForm.payout.amount, reverseForm.payout.currency)}</span>
              </div>
              <label className="block text-xs font-medium">
                {text.reverseDate} <span className="text-destructive">*</span>
                <Input
                  className="mt-1 h-9 bg-field text-base lg:text-sm"
                  type="date"
                  required
                  min={reverseForm.payout.paid_on ?? undefined}
                  max={today}
                  value={reverseForm.effectiveOn}
                  disabled={reverseBusy}
                  onChange={(event) => setReverseForm((current) => (current ? { ...current, effectiveOn: event.target.value } : current))}
                />
              </label>
              <label className="block text-xs font-medium">
                {text.reverseReason} <span className="text-destructive">*</span>
                <Input
                  className="mt-1 h-9 bg-field text-base lg:text-sm"
                  required
                  maxLength={120}
                  value={reverseForm.reason}
                  disabled={reverseBusy}
                  onChange={(event) => setReverseForm((current) => (current ? { ...current, reason: event.target.value } : current))}
                />
              </label>
              {reverseError ? <ShellBanner tone="error">{reverseError}</ShellBanner> : null}
              <div className="flex flex-wrap justify-end gap-2">
                <Button type="button" variant="outline" disabled={reverseBusy} onClick={() => setReverseForm(null)}>{text.back}</Button>
                <Button
                  type="submit"
                  variant="destructive"
                  data-action="write"
                  data-testid="concierge-payout-reverse-submit"
                  disabled={!canPay || reverseBusy || !reverseForm.reason.trim() || !reverseForm.effectiveOn}
                >
                  {reverseBusy ? <Loader2 className="size-4 animate-spin" /> : null}
                  {text.reverseConfirm}
                </Button>
              </div>
            </form>
          ) : payouts.length ? (
            <ul className="divide-y divide-border/60">
              {payouts.map((payout) => (
                <li key={payout.id} className="py-3" data-testid="concierge-payout-row">
                  <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
                    <div className="min-w-0">
                      <div className="truncate text-sm font-medium">{payout.concierge_name}</div>
                      <div className="truncate text-xs text-muted-foreground">
                        {dateLabel(payout.paid_on)} · {payout.source_account_name}{payout.reference ? ` · ${payout.reference}` : ""}
                      </div>
                    </div>
                    <div className="flex items-center gap-3">
                      <StatusChip tone={payout.reversal ? "neutral" : "success"}>
                        {payout.reversal ? text.reversed : text.paid}
                      </StatusChip>
                      <span className={cn("money text-sm font-semibold", payout.reversal && "line-through opacity-60")}>
                        {formatMoneyAmount(payout.amount, payout.currency)}
                      </span>
                    </div>
                  </div>
                  <ul className="mt-2 space-y-1 text-xs text-muted-foreground">
                    {payout.items.map((item) => (
                      <li key={item.expense_id} className="flex justify-between gap-3">
                        <span className="min-w-0 truncate">
                          {dateLabel(item.expense_date)} · {item.vendor_name} · {item.patient_name || text.patientless}
                        </span>
                        <span className="money shrink-0">{formatMoneyAmount(item.amount_gross, payout.currency)}</span>
                      </li>
                    ))}
                  </ul>
                  {payout.reversal ? (
                    <p className="mt-2 text-xs text-muted-foreground">
                      {text.reversedLine(dateLabel(payout.reversal.effective_on), payout.reversal.reason ?? "—")}
                    </p>
                  ) : canPay ? (
                    <div className="mt-2 flex justify-end">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        data-action="write"
                        data-testid="concierge-payout-reverse-open"
                        onClick={() => {
                          setReverseError(null);
                          setReverseForm({
                            payout,
                            effectiveOn: today,
                            reason: "",
                            requestId: crypto.randomUUID(),
                          });
                        }}
                      >
                        <Undo2 className="size-4" />
                        {text.reverse}
                      </Button>
                    </div>
                  ) : null}
                </li>
              ))}
            </ul>
          ) : (
            <p className="py-6 text-center text-sm text-muted-foreground">{text.noPayouts}</p>
          )}
        </DialogContent>
      </Dialog>
    </section>
  );
}
