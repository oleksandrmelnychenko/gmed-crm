import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { type LucideIcon, HandCoins, Banknote, SquarePen, History, CheckCircle2, LoaderCircle, Undo2 } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useReadOnly } from "@/components/read-only-scope";
import {
  Banner as ShellBanner,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";
import { amountInputText, amountInputValue, normalizeAmountInput } from "./amount-input";
import { localizeCompanyFinanceError } from "./errors";
import { payoutMethodForAccount } from "./payment-account";
import { useFinanceAutoRefresh } from "./use-finance-auto-refresh";
import { UnassignedInvoiceCorrection } from "./unassigned-invoice-correction";
import { canCorrectUnassignedInvoice } from "./unassigned-invoice-model";

import {
  approveProviderInvoice,
  createCompanyProviderPayment,
  fetchCompanyFinancialAccounts,
  fetchCompanyProviderSettlement,
  reverseCompanyProviderPayment,
} from "./data";
import type {
  CompanyFinancialAccount,
  CompanyProviderLiability,
  CompanyProviderPaymentTransaction,
  CompanyProviderSettlement,
} from "./types";

type Props = {
  liability: CompanyProviderLiability | null;
  accounts: CompanyFinancialAccount[];
  locale: string;
  onClose: () => void;
  onChanged: () => void;
};

const copy = {
  ru: {
    title: "Выплаты партнёру / исполнителю",
    invoiceAmount: "Сумма счёта партнёра / исполнителя",
    paid: "Выплачено компанией",
    remaining: "Осталось выплатить партнёру / исполнителю",
    payment: "Записать новую выплату",
    account: "Счёт компании, с которого оплачено",
    amount: "Сумма выплаты",
    date: "Дата выплаты",
    method: "Способ оплаты",
    bankTransfer: "Банковский перевод",
    cash: "Наличные",
    card: "Карта",
    other: "Другой способ",
    reference: "Назначение или номер операции",
    note: "Внутренняя заметка",
    record: "Записать выплату",
    close: "Закрыть",
    history: "История выплат",
    noHistory: "Выплат пока нет",
    paymentOperation: "Выплата",
    reversalOperation: "Отмена выплаты",
    by: "Операцию записал",
    reverse: "Отменить операцию",
    reversalReason: "Причина отмены",
    confirmReversal: "Подтвердить отмену",
    cancel: "Не отменять",
    noAccount: "Нет активного счёта компании в этой валюте.",
    approveFirst: "Входящий счёт ещё не подтверждён.",
    approve: "Подтвердить счёт",
    approvalFailed: "Не удалось подтвердить счёт.",
    expected: "Ожидаемый расход можно оплатить после получения и проверки счёта.",
    paidInFull: "Счёт партнёра / исполнителя полностью оплачен.",
    loadFailed: "Не удалось загрузить историю выплат партнёру / исполнителю.",
    saveFailed: "Не удалось записать выплату.",
    reversalFailed: "Не удалось отменить выплату.",
    correction: "Исправить или отменить счёт без заказа",
    amountExceeds: (remaining: string) =>
      `Сумма больше, чем осталось выплатить по счёту (${remaining}).`,
    amountInvalid: "Введите сумму больше нуля, например 119,00.",
    amountUnreadable: "Введите сумму числом, например 119,00 или 1.234,56.",
    reversalReasonShown: "Причина отмены",
  },
  de: {
    title: "Zahlungen an Partner / Leistungserbringer",
    invoiceAmount: "Rechnungsbetrag des Partners / Leistungserbringers",
    paid: "Vom Unternehmen bezahlt",
    remaining: "Noch an Partner / Leistungserbringer zu zahlen",
    payment: "Neue Zahlung erfassen",
    account: "Unternehmenskonto, von dem bezahlt wurde",
    amount: "Zahlungsbetrag",
    date: "Zahlungsdatum",
    method: "Zahlungsart",
    bankTransfer: "Banküberweisung",
    cash: "Barzahlung",
    card: "Kartenzahlung",
    other: "Andere Zahlungsart",
    reference: "Verwendungszweck oder Referenz",
    note: "Interne Notiz",
    record: "Zahlung erfassen",
    close: "Schließen",
    history: "Zahlungsverlauf",
    noHistory: "Noch keine Zahlungen",
    paymentOperation: "Zahlung",
    reversalOperation: "Stornierung",
    by: "Vorgang erfasst von",
    reverse: "Zahlung stornieren",
    reversalReason: "Stornogrund",
    confirmReversal: "Stornierung bestätigen",
    cancel: "Nicht stornieren",
    noAccount: "Für diese Währung ist kein aktives Unternehmenskonto vorhanden.",
    approveFirst: "Die Eingangsrechnung ist noch nicht bestätigt.",
    approve: "Rechnung freigeben",
    approvalFailed: "Die Rechnung konnte nicht freigegeben werden.",
    expected: "Erwartete Kosten können nach Eingang und Prüfung der Rechnung bezahlt werden.",
    paidInFull: "Die Rechnung des Partners / Leistungserbringers ist vollständig bezahlt.",
    loadFailed: "Der Zahlungsverlauf für den Partner / Leistungserbringer konnte nicht geladen werden.",
    saveFailed: "Die Zahlung konnte nicht erfasst werden.",
    reversalFailed: "Die Zahlung konnte nicht storniert werden.",
    correction: "Rechnung ohne Auftrag korrigieren oder stornieren",
    amountExceeds: (remaining: string) =>
      `Der Betrag übersteigt den noch zu zahlenden Rest der Rechnung (${remaining}).`,
    amountInvalid: "Bitte einen Betrag größer als null eingeben, z. B. 119,00.",
    amountUnreadable: "Bitte den Betrag als Zahl eingeben, z. B. 119,00 oder 1.234,56.",
    reversalReasonShown: "Stornogrund",
  },
} as const;

function todayIso() {
  return appDateKey();
}

// One money style app-wide ("1.234,56 €", see lib/money), whatever the UI language.
function formatMoney(value: string | null | undefined, currency: string, _locale: string) {
  void _locale;
  return formatMoneyAmount(value ?? 0, currency);
}

function formatDate(value: string) {
  return formatAppDate(value) || value;
}

const paymentFieldClassName = "grid min-w-0 gap-1 text-xs font-medium text-muted-foreground [&>span:first-child]:font-mono";
const paymentInputClassName = "h-9 min-w-0 bg-field font-normal text-foreground";

function SettlementSection({ icon, title, action, children }: { icon: LucideIcon; title: ReactNode; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="min-w-0 overflow-hidden rounded-lg bg-card">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
        <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
        {action}
      </div>
      {children}
    </section>
  );
}

export function ProviderSettlementDialog({
  liability,
  accounts,
  locale,
  onClose,
  onChanged,
}: Props) {
  const { lang } = useLang();
  const text = copy[lang];
  const readOnly = useReadOnly();
  const [settlement, setSettlement] = useState<CompanyProviderSettlement | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [paymentBusy, setPaymentBusy] = useState(false);
  const [paymentDirty, setPaymentDirty] = useState(false);
  // The date field shows a date it did not hand to the form (a future day):
  // nothing is booked until it is corrected (release QA D R-01).
  const [paymentDateRefused, setPaymentDateRefused] = useState(false);
  const [reversalDateRefused, setReversalDateRefused] = useState(false);
  const [reversalDirty, setReversalDirty] = useState(false);
  const [correctionDirty, setCorrectionDirty] = useState(false);
  const [paymentError, setPaymentError] = useState<string | null>(null);
  const [approvalBusy, setApprovalBusy] = useState(false);
  // Set before the first await: two clicks in one tick sent two approvals (QA 2026-12-08 T5-38).
  const approvalBusyRef = useRef(false);
  const [approvalError, setApprovalError] = useState<string | null>(null);
  const [paymentForm, setPaymentForm] = useState({
    requestId: crypto.randomUUID(),
    accountId: "",
    amount: "",
    paidOn: todayIso(),
    method: "bank_transfer",
    reference: "",
    note: "",
  });
  const [reversal, setReversal] = useState<CompanyProviderPaymentTransaction | null>(null);
  const [reversalBusy, setReversalBusy] = useState(false);
  const [reversalError, setReversalError] = useState<string | null>(null);
  const [reversalForm, setReversalForm] = useState({
    requestId: crypto.randomUUID(),
    paidOn: todayIso(),
    note: "",
  });

  // The balances in the account picker come from the dialog's own fetch, on
  // open and after every payout or reversal; the page's list was loaded once
  // and showed balances from before the payout (QA 2026-12-08 T5-09).
  const [freshAccounts, setFreshAccounts] = useState<CompanyFinancialAccount[] | null>(null);
  const [accountsToken, setAccountsToken] = useState(0);
  const accountSource = freshAccounts ?? accounts;
  const activeAccounts = useMemo(
    () => accountSource.filter((account) => account.is_active && (!settlement || account.currency === settlement.currency)),
    [accountSource, settlement],
  );
  const activeAccountsRef = useRef(activeAccounts);
  useEffect(() => { activeAccountsRef.current = activeAccounts; }, [activeAccounts]);
  useEffect(() => {
    const defaultAccount = activeAccounts.find(account => account.is_default) ?? activeAccounts[0];
    if (defaultAccount) {
      setPaymentForm(current => current.accountId && activeAccounts.some(account => account.id === current.accountId)
        ? current
        : { ...current, accountId: defaultAccount.id, method: payoutMethodForAccount(defaultAccount.account_type, current.method) });
    }
  }, [activeAccounts]);
  const initializedIdRef = useRef<string | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const liabilityId = liability?.id ?? null;
  useFinanceAutoRefresh(() => setReloadToken((current) => current + 1), loading || paymentBusy || reversalBusy, Boolean(liabilityId));
  const settlementCurrency = settlement?.currency ?? null;
  useEffect(() => {
    if (!liabilityId || !settlementCurrency) {
      setFreshAccounts(null);
      return;
    }
    let active = true;
    void fetchCompanyFinancialAccounts(settlementCurrency, true)
      .then((payload) => { if (active) setFreshAccounts(payload.items); })
      // Without a fresh list the dialog keeps the accounts the page passed.
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [accountsToken, liabilityId, reloadToken, settlementCurrency]);

  function editPaymentForm(patch: Partial<typeof paymentForm>) {
    setPaymentError(null);
    setPaymentForm((current) => ({ ...current, ...patch }));
  }

  async function reload(externalInvoiceId: string, forceFresh = false) {
    const result = await fetchCompanyProviderSettlement(externalInvoiceId, forceFresh);
    setSettlement(result);
    return result;
  }

  useEffect(() => {
    if (!liabilityId) {
      initializedIdRef.current = null;
      setSettlement(null);
      setLoadError(null);
      setPaymentError(null);
      setReversalError(null);
      setApprovalError(null);
      setReversal(null);
      setReversalForm({ requestId: crypto.randomUUID(), paidOn: todayIso(), note: "" });
      setPaymentDirty(false);
      setReversalDirty(false);
      setCorrectionDirty(false);
      setPaymentDateRefused(false);
      setReversalDateRefused(false);
      setLoading(false);
      return;
    }
    let active = true;
    const initializeForm = initializedIdRef.current !== liabilityId;
    if (initializeForm) {
      setApprovalError(null);
      setPaymentError(null);
      setReversalError(null);
      setReversal(null);
      setReversalForm({ requestId: crypto.randomUUID(), paidOn: todayIso(), note: "" });
      setPaymentDateRefused(false);
      setReversalDateRefused(false);
      setCorrectionDirty(false);
      setSettlement(null);
    }
    setLoading(true);
    void fetchCompanyProviderSettlement(liabilityId, true)
      .then((result) => {
        if (!active) return;
        setLoadError(null);
        setSettlement(result);
        if (!initializeForm) return;
        initializedIdRef.current = liabilityId;
        setPaymentDirty(false);
        setReversalDirty(false);
        const currencyAccounts = activeAccountsRef.current.filter((account) => account.currency === result.currency);
        const defaultAccount = currencyAccounts.find((account) => account.is_default)
          ?? currencyAccounts[0];
        setPaymentForm({
          requestId: crypto.randomUUID(),
          accountId: defaultAccount?.id ?? "",
          amount: amountInputText(result.remaining_provider_liability_gross),
          paidOn: todayIso(),
          method: payoutMethodForAccount(defaultAccount?.account_type, "bank_transfer"),
          reference: result.external_invoice_number,
          note: "",
        });
      })
      .catch((error: unknown) => {
        if (!active) return;
        setLoadError(localizeCompanyFinanceError(error, lang, text.loadFailed));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [lang, liabilityId, reloadToken, text.loadFailed]);

  const reversedPaymentIds = useMemo(
    () => new Set(
      (settlement?.transactions ?? [])
        .filter((item) => item.transaction_type === "reversal")
        .map((item) => item.reverses_transaction_id)
        .filter((value): value is string => Boolean(value)),
    ),
    [settlement?.transactions],
  );

  async function handlePayment(event: FormEvent) {
    event.preventDefault();
    if (!liability || paymentDateRefused) return;
    setPaymentBusy(true);
    setPaymentError(null);
    try {
      await createCompanyProviderPayment(liability.id, {
        request_id: paymentForm.requestId,
        financial_account_id: paymentForm.accountId,
        // Typed as "119,00" or "1.234,56" (QA D3-02); the API takes "119.00".
        amount_gross: normalizeAmountInput(paymentForm.amount),
        paid_on: paymentForm.paidOn,
        payment_method: paymentForm.method,
        reference: paymentForm.reference.trim() || null,
        note: paymentForm.note.trim() || null,
      });
      const updated = await reload(liability.id, true);
      setAccountsToken((current) => current + 1);
      setPaymentDirty(false);
      setPaymentForm((current) => ({
        ...current,
        requestId: crypto.randomUUID(),
        amount: amountInputText(updated.remaining_provider_liability_gross),
        reference: updated.external_invoice_number,
        note: "",
      }));
      onChanged();
    } catch (error) {
      // Every refusal in the UI language (QA D3-02: "Invalid amount"); a
      // cash account (Kasse) names the cash it still holds.
      setPaymentError(
        localizeCompanyFinanceError(error, lang, text.saveFailed, settlement?.currency ?? "EUR"),
      );
    } finally {
      setPaymentBusy(false);
    }
  }

  async function handleApproval() {
    if (!liability || approvalBusyRef.current) return;
    approvalBusyRef.current = true;
    setApprovalBusy(true);
    setApprovalError(null);
    try {
      await approveProviderInvoice(liability.id);
      await reload(liability.id, true);
      onChanged();
    } catch (error) {
      setApprovalError(localizeCompanyFinanceError(error, lang, text.approvalFailed, settlement?.currency ?? "EUR"));
    } finally {
      approvalBusyRef.current = false;
      setApprovalBusy(false);
    }
  }

  async function handleReversal(event: FormEvent) {
    event.preventDefault();
    if (!liability || !reversal || reversalDateRefused) return;
    setReversalBusy(true);
    setReversalError(null);
    try {
      await reverseCompanyProviderPayment(liability.id, reversal.id, {
        request_id: reversalForm.requestId,
        paid_on: reversalForm.paidOn,
        note: reversalForm.note.trim() || null,
      });
      const updated = await reload(liability.id, true);
      setAccountsToken((current) => current + 1);
      setPaymentForm((current) => ({
        ...current,
        amount: amountInputText(updated.remaining_provider_liability_gross),
      }));
      setReversal(null);
      setReversalDirty(false);
      setReversalForm({ requestId: crypto.randomUUID(), paidOn: todayIso(), note: "" });
      onChanged();
    } catch (error) {
      setReversalError(localizeCompanyFinanceError(error, lang, text.reversalFailed, settlement?.currency ?? "EUR"));
    } finally {
      setReversalBusy(false);
    }
  }

  const currency = settlement?.currency ?? "EUR";
  const remaining = Number(settlement?.remaining_provider_liability_gross ?? 0);
  const paymentAmount = amountInputValue(paymentForm.amount);
  const paymentAmountInvalid = paymentForm.amount.trim() !== "" && !(paymentAmount > 0);
  const paymentExceedsRemaining = Number.isFinite(paymentAmount) && paymentAmount > remaining;
  const paymentAccount = activeAccounts.find((account) => account.id === paymentForm.accountId);
  const accountLabel = (account: CompanyFinancialAccount) => `${account.name} · ${formatMoney(account.current_balance, account.currency, locale)}`;
  // Read-only roles (CEO assistant) see the settlement, not the payment,
  // approval or reversal controls.
  const canPay = !readOnly
    && settlement
    && remaining > 0
    && (settlement.status === "approved" || settlement.status === "overdue")
    && settlement.paid_by !== "patient";

  return (
    <Dialog open={Boolean(liability)} dirty={paymentDirty || reversalDirty || correctionDirty} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="flex max-h-[calc(100dvh-1rem)] flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-h-[92dvh] sm:max-w-2xl sm:pb-0">
        <DialogHeader className="shrink-0 gap-1.5 border-b border-border/70 bg-muted/20 px-4 py-3.5 pr-12 sm:px-5 sm:pr-14">
          <DialogTitle className="flex min-w-0 items-start gap-2 text-base"><SectionHeading icon={HandCoins}>{text.title}</SectionHeading></DialogTitle>
          <DialogDescription className="break-words text-xs leading-5">
            <span className="font-mono text-foreground">{settlement?.external_invoice_number ?? liability?.external_invoice_number}</span>
          </DialogDescription>
        </DialogHeader>

        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain p-3 sm:p-4">
        {loadError ? <ShellBanner tone="error">{loadError}</ShellBanner> : null}
        {loading && !settlement ? (
          <div className="flex justify-center py-10"><LoaderCircle className="size-5 animate-spin text-muted-foreground" /></div>
        ) : settlement ? (
          <div className="min-w-0 space-y-3">
            <dl className="grid gap-x-4 gap-y-2 px-1 py-2 sm:grid-cols-3">
              {([
                [text.invoiceAmount, settlement.amount_gross, "default"],
                [text.paid, settlement.company_paid_gross, "positive"],
                [text.remaining, settlement.remaining_provider_liability_gross, remaining > 0 ? "negative" : "positive"],
              ] as const).map(([label, value, tone]) => (
                <div key={label} className="flex min-w-0 items-center justify-between gap-3 sm:flex-col sm:items-start sm:gap-1">
                  <dt className="min-w-0 break-words text-xs leading-5 text-muted-foreground">{label}</dt>
                  <dd className={cn(
                    "shrink-0 whitespace-nowrap font-mono text-sm font-semibold tabular-nums sm:text-base",
                    tone === "positive" && "text-emerald-700 dark:text-emerald-400",
                    tone === "negative" && "text-rose-700 dark:text-rose-400",
                  )}>{formatMoney(value, currency, locale)}</dd>
                </div>
              ))}
            </dl>

            {canPay ? (
              <SettlementSection icon={Banknote} title={text.payment}>
              <form onSubmit={handlePayment} onChangeCapture={() => setPaymentDirty(true)}>
                <div className="space-y-2.5 p-3">
                {paymentError ? <ShellBanner tone="error">{paymentError}</ShellBanner> : null}
                {activeAccounts.length === 0 ? <ShellBanner tone="warning">{text.noAccount}</ShellBanner> : null}
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className={paymentFieldClassName}>
                    <span>{text.account}</span>
                    <NativeComboboxSelect className={cn(shellSelectClassName, paymentInputClassName, "w-full text-sm")} required value={paymentForm.accountId} selectedLabel={paymentAccount ? accountLabel(paymentAccount) : undefined} onChange={(event) => editPaymentForm({
                      accountId: event.target.value,
                      method: payoutMethodForAccount(activeAccounts.find((account) => account.id === event.target.value)?.account_type, paymentForm.method),
                    })}>
                      {activeAccounts.map((account) => <option key={account.id} value={account.id}>{accountLabel(account)}</option>)}
                    </NativeComboboxSelect>
                  </label>
                  <label className={paymentFieldClassName}>
                    <span>{text.amount}</span>
                    <Input className={paymentInputClassName} required inputMode="decimal" aria-invalid={paymentExceedsRemaining || paymentAmountInvalid || undefined} value={paymentForm.amount} onChange={(event) => editPaymentForm({ amount: event.target.value })} />
                    {paymentAmountInvalid ? (
                      <span role="alert" className="font-normal text-rose-700 dark:text-rose-400">
                        {/* "1400,009999999,99" is not a number at all, not a zero (QA C-10). */}
                        {Number.isNaN(paymentAmount) ? text.amountUnreadable : text.amountInvalid}
                      </span>
                    ) : paymentExceedsRemaining ? (
                      <span role="alert" className="font-normal text-rose-700 dark:text-rose-400">
                        {text.amountExceeds(formatMoney(settlement.remaining_provider_liability_gross, currency, locale))}
                      </span>
                    ) : null}
                  </label>
                  <label className={paymentFieldClassName}><span>{text.date}</span><GuardedDateInput className={paymentInputClassName} required max={todayIso()} value={paymentForm.paidOn} onRefusedChange={setPaymentDateRefused} onChange={(event) => editPaymentForm({ paidOn: event.target.value })} /></label>
                  <label className={paymentFieldClassName}>
                    <span>{text.method}</span>
                    <NativeComboboxSelect className={cn(shellSelectClassName, paymentInputClassName, "w-full text-sm")} value={paymentForm.method} onChange={(event) => editPaymentForm({ method: event.target.value })}>
                      <option value="bank_transfer">{text.bankTransfer}</option>
                      <option value="cash">{text.cash}</option>
                      <option value="card">{text.card}</option>
                      <option value="other">{text.other}</option>
                    </NativeComboboxSelect>
                  </label>
                </div>
                <label className={paymentFieldClassName}><span>{text.reference}</span><Input className={paymentInputClassName} maxLength={200} value={paymentForm.reference} onChange={(event) => editPaymentForm({ reference: event.target.value })} /></label>
                <label className={paymentFieldClassName}><span>{text.note}</span><Input className={paymentInputClassName} maxLength={1000} value={paymentForm.note} onChange={(event) => editPaymentForm({ note: event.target.value })} /></label>
                </div>
                <div className="flex justify-stretch border-t border-border/60 bg-muted/20 px-3.5 py-3 sm:justify-end">
                  <Button type="submit" size="sm" className="h-9 w-full rounded-md sm:h-8 sm:w-auto" disabled={loading || paymentBusy || paymentDateRefused || Boolean(loadError) || !activeAccounts.some((account) => account.id === paymentForm.accountId) || !(paymentAmount > 0) || paymentAmount > remaining}>
                    {paymentBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}{text.record}
                  </Button>
                </div>
              </form>
              </SettlementSection>
            ) : settlement.status === "received" ? (
              <div className="space-y-2">
                <ShellBanner tone="warning">{text.approveFirst}</ShellBanner>
                {approvalError ? <ShellBanner tone="error">{approvalError}</ShellBanner> : null}
                {readOnly ? null : (
                  <Button type="button" size="sm" data-action="write" disabled={approvalBusy || loading || Boolean(loadError)} onClick={() => void handleApproval()}>{approvalBusy ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCircle2 className="size-4" />}{text.approve}</Button>
                )}
              </div>
            ) : settlement.status === "expected" ? (
              <ShellBanner tone="warning">{text.expected}</ShellBanner>
            ) : remaining <= 0 ? (
              <div role="status" className="flex items-start gap-2 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs leading-5 text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"><CheckCircle2 aria-hidden className="mt-0.5 size-4 shrink-0" /><p>{text.paidInFull}</p></div>
            ) : null}

            {!readOnly && liability && canCorrectUnassignedInvoice({ ...liability, company_paid_gross: settlement.company_paid_gross, status: settlement.status, paid_by: settlement.paid_by }) ? (
              <SettlementSection icon={SquarePen} title={text.correction}>
                <UnassignedInvoiceCorrection
                  key={liability.id}
                  liability={liability}
                  currency={currency}
                  updatedAt={settlement.updated_at ?? liability.updated_at}
                  onDirtyChange={setCorrectionDirty}
                  onChanged={() => {
                    setCorrectionDirty(false);
                    onChanged();
                    onClose();
                  }}
                />
              </SettlementSection>
            ) : null}

            <SettlementSection icon={History} title={text.history} action={<Badge variant="secondary">{(settlement.transactions ?? []).length}</Badge>}>
              {(settlement.transactions ?? []).length === 0 ? (
                <p className="px-3 py-3 text-center text-xs text-muted-foreground">{text.noHistory}</p>
              ) : (
                <div className="divide-y divide-border/60">
                  {settlement.transactions.map((item) => {
                    const isReversal = item.transaction_type === "reversal";
                    const isReversed = !isReversal && reversedPaymentIds.has(item.id);
                    return (
                      <article key={item.id} className="min-w-0 p-3.5">
                        <div className="flex items-start justify-between gap-3">
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-2">
                              <Badge variant={isReversal ? "outline" : "secondary"} className="whitespace-normal text-[10px]">{isReversal ? text.reversalOperation : text.paymentOperation}</Badge>
                              <span className="text-xs text-muted-foreground">{formatDate(item.paid_on)}</span>
                            </div>
                          </div>
                          <p className={cn("shrink-0 whitespace-nowrap font-mono text-sm font-semibold tabular-nums", isReversal ? "text-emerald-700 dark:text-emerald-400" : "text-rose-700 dark:text-rose-400")}>{isReversal ? "+" : "−"} {formatMoney(item.amount_gross, item.currency, locale)}</p>
                        </div>
                        <p className="mt-1.5 break-words text-xs leading-5">{item.financial_account_name}</p>
                        {isReversal ? (
                          // A reversal keeps the payment's reference; its own
                          // note is the reason the user entered.
                          <>
                            {item.reference ? <p className="mt-1 break-words text-xs leading-5 text-muted-foreground">{item.reference}</p> : null}
                            <p className="mt-1 break-words text-xs leading-5 text-muted-foreground">{text.reversalReasonShown}: {item.note || "—"}</p>
                          </>
                        ) : (
                          <p className="mt-1 break-words text-xs leading-5 text-muted-foreground">{item.reference || item.note || "—"}</p>
                        )}
                        <p className="mt-1 break-words text-[11px] leading-5 text-muted-foreground">{text.by}: {item.created_by_name}</p>
                        {!readOnly && !isReversal && !isReversed ? <div className="mt-2 flex justify-end"><Button type="button" size="sm" variant="ghost" data-action="write" className="h-8 rounded-md text-xs text-muted-foreground hover:text-destructive" onClick={() => { setReversalError(null); setReversalDirty(false); setReversal(item); setReversalForm({ requestId: crypto.randomUUID(), paidOn: todayIso(), note: "" }); }}><Undo2 className="size-3.5" />{text.reverse}</Button></div> : null}
                      </article>
                    );
                  })}
                </div>
              )}
            </SettlementSection>

            {reversal ? (
              <SettlementSection icon={Undo2} title={text.reverse} action={<Badge variant="outline" className="money text-rose-700 dark:text-rose-400">{formatMoney(reversal.amount_gross, reversal.currency, locale)}</Badge>}>
              <form onSubmit={handleReversal} onChangeCapture={() => { setReversalDirty(true); setReversalError(null); }}>
                <div className="space-y-2.5 p-3">
                {reversalError ? <ShellBanner tone="error">{reversalError}</ShellBanner> : null}
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className={paymentFieldClassName}><span>{text.date}</span><GuardedDateInput className={paymentInputClassName} required min={reversal.paid_on} max={todayIso()} value={reversalForm.paidOn} onRefusedChange={setReversalDateRefused} onChange={(event) => setReversalForm((current) => ({ ...current, paidOn: event.target.value }))} /></label>
                  <label className={paymentFieldClassName}><span>{text.reversalReason}</span><Input className={paymentInputClassName} required maxLength={1000} value={reversalForm.note} onChange={(event) => setReversalForm((current) => ({ ...current, note: event.target.value }))} /></label>
                </div>
                </div>
                <div className="flex flex-col gap-2 border-t border-border/60 bg-muted/20 px-3.5 py-3 sm:flex-row sm:flex-wrap sm:justify-end"><Button type="button" variant="outline" size="sm" className="h-9 rounded-md sm:h-8" onClick={() => { setReversal(null); setReversalDirty(false); }}>{text.cancel}</Button><Button type="submit" variant="destructive" size="sm" className="h-9 rounded-md sm:h-8" disabled={reversalBusy || reversalDateRefused || !reversalForm.note.trim()}>{reversalBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}{text.confirmReversal}</Button></div>
              </form>
              </SettlementSection>
            ) : null}

          </div>
        ) : null}
        </div>
        <div className="flex shrink-0 justify-end border-t border-border/70 bg-muted/20 px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] sm:px-5"><Button type="button" variant="outline" size="sm" className="h-9 w-full rounded-md sm:h-8 sm:w-auto" onClick={onClose}>{text.close}</Button></div>
      </DialogContent>
    </Dialog>
  );
}
