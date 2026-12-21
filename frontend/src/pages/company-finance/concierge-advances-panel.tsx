import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { History, Loader2, Plus, Undo2, Wallet } from "lucide-react";

import { useReadOnly } from "@/components/read-only-scope";
import { Banner as ShellBanner, selectClass as shellSelectClassName } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { apiFetch } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputPayload } from "@/lib/money";
import { cn } from "@/lib/utils";

import { runAsyncAction } from "./async-action";
import {
  advanceAccounts,
  defaultAdvanceAccount,
  hasAdvanceFigures,
  validateAdvanceForm,
  type AdvanceForm,
  type ConciergeAdvanceBalance,
  type ConciergeAdvanceMove,
  type ConciergeAdvancesPayload,
} from "./concierge-advances-model";
import { companyFinanceErrorBalance, companyFinanceErrorCode, localizeCompanyFinanceError } from "./errors";
import type { CompanyFinancialAccount } from "./types";
import { useFinanceAutoRefresh } from "./use-finance-auto-refresh";

const ADVANCE_REALTIME_EVENTS = [
  "realtime.connected", "realtime.resync_required",
  "concierge_expense.submitted", "concierge_expense.posted",
  "concierge_expense.rejected", "concierge_expense.reversed",
  "concierge_expense.advance_created", "concierge_expense.advance_reversed",
] as const;

const textByLanguage = {
  ru: {
    title: "Деньги на руках у консьержей",
    issue: "Выдать деньги",
    takeBack: "Принять возврат",
    history: "Выдачи и возвраты",
    holds: "На руках",
    owed: "GMED должен",
    settled: "Закрыто",
    issued: "Выдано",
    returned: "Возвращено",
    spent: "Чеки",
    pending: "На проверке",
    issueTitle: "Выдача денег",
    returnTitle: (name: string) => `Возврат: ${name}`,
    concierge: "Консьерж",
    chooseConcierge: "Выберите консьержа",
    amount: "Сумма",
    date: "Дата",
    account: "Счёт GMED",
    chooseAccount: "Выберите счёт",
    note: "Комментарий",
    cancel: "Отмена",
    confirmIssue: "Записать выдачу",
    confirmReturn: "Записать возврат",
    confirmNegative: "Подтверждаю: счёт уйдёт в минус",
    negativeWarning: (after: string) => `После выдачи остаток счёта станет отрицательным: ${after}.`,
    errors: {
      concierge: "Выберите консьержа.",
      amount: "Введите сумму больше нуля.",
      date: "Дата — не позже сегодняшнего дня.",
      account: "Выберите активный счёт.",
      held: "Это больше, чем у консьержа на руках.",
    },
    saveFailed: "Не удалось сохранить.",
    loadFailed: "Не удалось загрузить выданные деньги.",
    noMoves: "Выдач пока нет",
    kind: { issue: "Выдано", return: "Возвращено" },
    reversed: "Отменено",
    reverse: "Отменить запись",
    reverseTitle: "Отмена записи",
    reverseDate: "Дата отмены",
    reason: "Причина",
    reverseFailed: "Не удалось отменить запись.",
    reversedLine: (date: string, reason: string) => `Отменено ${date}: ${reason}`,
    back: "Назад",
  },
  de: {
    title: "Vorschüsse der Concierges",
    issue: "Vorschuss ausgeben",
    takeBack: "Rückgabe buchen",
    history: "Vorschüsse und Rückgaben",
    holds: "In der Hand",
    owed: "GMED schuldet",
    settled: "Ausgeglichen",
    issued: "Ausgegeben",
    returned: "Zurückgegeben",
    spent: "Belege",
    pending: "Zur Prüfung",
    issueTitle: "Vorschuss ausgeben",
    returnTitle: (name: string) => `Rückgabe: ${name}`,
    concierge: "Concierge",
    chooseConcierge: "Concierge wählen",
    amount: "Betrag",
    date: "Datum",
    account: "GMED-Konto",
    chooseAccount: "Konto wählen",
    note: "Kommentar",
    cancel: "Abbrechen",
    confirmIssue: "Ausgabe buchen",
    confirmReturn: "Rückgabe buchen",
    confirmNegative: "Bestätigt: Das Konto geht ins Minus",
    negativeWarning: (after: string) => `Nach der Ausgabe ist der Kontostand negativ: ${after}.`,
    errors: {
      concierge: "Bitte einen Concierge wählen.",
      amount: "Bitte einen Betrag größer als null eingeben.",
      date: "Das Datum darf nicht nach heute liegen.",
      account: "Bitte ein aktives Konto wählen.",
      held: "Das ist mehr, als der Concierge in der Hand hat.",
    },
    saveFailed: "Speichern fehlgeschlagen.",
    loadFailed: "Die Vorschüsse konnten nicht geladen werden.",
    noMoves: "Noch keine Vorschüsse",
    kind: { issue: "Ausgegeben", return: "Zurückgegeben" },
    reversed: "Storniert",
    reverse: "Eintrag stornieren",
    reverseTitle: "Eintrag stornieren",
    reverseDate: "Stornodatum",
    reason: "Grund",
    reverseFailed: "Der Eintrag konnte nicht storniert werden.",
    reversedLine: (date: string, reason: string) => `Storniert am ${date}: ${reason}`,
    back: "Zurück",
  },
} as const;

type FormState = AdvanceForm & {
  conciergeName: string;
  note: string;
  requestId: string;
  confirmNegative: boolean;
  balanceAfter: number | null;
};
type ReverseState = { move: ConciergeAdvanceMove; effectiveOn: string; reason: string; requestId: string };

const selectClass = cn(
  shellSelectClassName,
  "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-sm pointer-coarse:min-h-11",
);
const inputClass = "mt-1 h-9 bg-field text-base lg:text-sm";

function dateLabel(value: string | null) {
  return value ? formatAppDate(value) || value : "—";
}

export function ConciergeAdvancesPanel({ accounts, reloadToken, onChanged }: {
  accounts: CompanyFinancialAccount[];
  reloadToken: number;
  onChanged: () => void;
}) {
  const { lang } = useLang();
  const text = textByLanguage[lang];
  const readOnly = useReadOnly();
  const [data, setData] = useState<ConciergeAdvancesPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [form, setForm] = useState<FormState | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [reverseForm, setReverseForm] = useState<ReverseState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestRef = useRef(0);

  const load = useCallback(async () => {
    const request = ++requestRef.current;
    const current = () => requestRef.current === request;
    setLoading(true);
    await runAsyncAction(
      async () => {
        const result = await apiFetch<ConciergeAdvancesPayload>("/concierge-advances", { forceFresh: true });
        if (!current()) return;
        setData(result);
        setLoadError(null);
      },
      (failure) => { if (current()) setLoadError(localizeCompanyFinanceError(failure, lang, text.loadFailed)); },
      () => { if (current()) setLoading(false); },
    );
  }, [lang, text.loadFailed]);

  useEffect(() => {
    void load();
    return () => { requestRef.current += 1; };
  }, [load, reloadToken]);
  useFinanceAutoRefresh(() => { void load(); }, loading || busy, true, ADVANCE_REALTIME_EVENTS);

  const today = appDateKey();
  const canManage = Boolean(data?.can_manage) && !readOnly;

  function openForm(row?: ConciergeAdvanceBalance) {
    const currency = row?.currency ?? null;
    const concierges = data?.concierges ?? [];
    setError(null);
    setForm({
      kind: row ? "return" : "issue",
      conciergeId: row?.concierge_user_id ?? (concierges.length === 1 ? concierges[0].id : ""),
      conciergeName: row?.concierge_name ?? "",
      accountId: defaultAdvanceAccount(advanceAccounts(accounts, currency ?? "EUR", today))?.id ?? "",
      amount: "",
      effectiveOn: today,
      currency,
      held: row?.balance ?? null,
      note: "",
      requestId: crypto.randomUUID(),
      confirmNegative: false,
      balanceAfter: null,
    });
  }

  function change(patch: Partial<FormState>) {
    // A changed entry is a new one: it needs its own number and confirmation.
    setForm((current) => (current
      ? { ...current, ...patch, requestId: crypto.randomUUID(), confirmNegative: false, balanceAfter: null }
      : current));
  }

  const formAccounts = form ? advanceAccounts(accounts, form.currency, form.effectiveOn) : [];
  const formCurrency = form
    ? form.currency ?? accounts.find((account) => account.id === form.accountId)?.currency ?? "EUR"
    : "EUR";
  const formErrors = form ? validateAdvanceForm(form, accounts, today) : [];
  // An empty form is not yet wrong; the button simply waits.
  const shownErrors = formErrors.filter((code) => code === "held" || code === "date"
    || (code === "amount" && Boolean(form?.amount.trim())));
  const blocked = !form || formErrors.length > 0 || (form.balanceAfter !== null && !form.confirmNegative);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!form || !canManage || blocked) return;
    setBusy(true);
    setError(null);
    await runAsyncAction(
      async () => {
        await apiFetch<{ id: string }>("/concierge-advances", {
          method: "POST",
          body: JSON.stringify({
            request_id: form.requestId,
            kind: form.kind,
            concierge_user_id: form.conciergeId,
            account_id: form.accountId,
            amount: moneyInputPayload(form.amount),
            effective_on: form.effectiveOn,
            note: form.note.trim() || null,
            confirm_negative_balance: form.confirmNegative,
          }),
        });
        setForm(null);
        await load();
        onChanged();
      },
      (failure) => {
        if (companyFinanceErrorCode(failure) === "account_negative_balance_confirmation_required") {
          const after = companyFinanceErrorBalance(failure, "balance_after");
          setForm((current) => (current ? { ...current, confirmNegative: false, balanceAfter: after ?? 0 } : current));
          return;
        }
        const body = (failure as { body?: { code?: unknown } } | null)?.body;
        if (body?.code === "concierge_advance_return_exceeds_balance") {
          setError(text.errors.held);
          void load();
          return;
        }
        setError(localizeCompanyFinanceError(failure, lang, text.saveFailed, formCurrency));
      },
      () => setBusy(false),
    );
  }

  async function submitReverse(event: FormEvent) {
    event.preventDefault();
    if (!reverseForm || !canManage || !reverseForm.reason.trim()) return;
    setBusy(true);
    setError(null);
    await runAsyncAction(
      async () => {
        await apiFetch<{ id: string }>(`/concierge-advances/${reverseForm.move.id}/reversal`, {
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
      (failure) => setError(localizeCompanyFinanceError(failure, lang, text.reverseFailed, reverseForm.move.currency)),
      () => setBusy(false),
    );
  }

  const balances = (data?.balances ?? []).filter(hasAdvanceFigures);
  const moves = data?.moves ?? [];
  if (!loadError && !moves.length && !canManage) return null;

  return (
    <section className="mb-3 rounded-lg border border-border/70 bg-card p-3" data-testid="concierge-advances-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold"><SectionHeading icon={Wallet}>{text.title}</SectionHeading></h3>
        <div className="flex flex-wrap gap-2">
          {moves.length ? (
            <Button type="button" variant="outline" size="sm" data-testid="concierge-advances-history-open" onClick={() => setHistoryOpen(true)}>
              <History className="size-4" />
              {text.history}
            </Button>
          ) : null}
          {canManage ? (
            <Button type="button" size="sm" data-action="write" data-testid="concierge-advance-issue-open" onClick={() => openForm()}>
              <Plus className="size-4" />
              {text.issue}
            </Button>
          ) : null}
        </div>
      </div>
      {loadError ? <div className="mt-2"><ShellBanner tone="error">{loadError}</ShellBanner></div> : null}
      {balances.length ? (
        <ul className="mt-2 divide-y divide-border/60">
          {balances.map((row) => {
            const balance = Number(row.balance);
            return (
              <li
                key={`${row.concierge_user_id}:${row.currency}`}
                className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 py-2"
                data-testid="concierge-advance-balance"
              >
                <div className="min-w-0">
                  <div className="truncate text-sm font-medium">{row.concierge_name}</div>
                  <div className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
                    {([
                      [text.issued, row.issued, true],
                      [text.spent, row.spent, true],
                      [text.returned, row.returned, Number(row.returned) !== 0],
                      [text.pending, row.pending, Number(row.pending) !== 0],
                    ] as const).map(([label, value, shown]) => shown ? (
                      <span key={label}>{label}: <span className="money">{formatMoneyAmount(value, row.currency)}</span></span>
                    ) : null)}
                  </div>
                </div>
                <div className="flex items-center gap-3">
                  <div className="text-right">
                    <div className="text-xs text-muted-foreground">
                      {balance < 0 ? text.owed : balance > 0 ? text.holds : text.settled}
                    </div>
                    <div className={cn("money text-sm font-semibold", balance < 0 && "text-amber-700 dark:text-amber-300")}>
                      {formatMoneyAmount(Math.abs(balance), row.currency)}
                    </div>
                  </div>
                  {canManage && balance > 0 ? (
                    <Button type="button" size="sm" variant="outline" data-action="write" data-testid="concierge-advance-return-open" onClick={() => openForm(row)}>
                      {text.takeBack}
                    </Button>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ul>
      ) : null}

      <Dialog open={form !== null} onOpenChange={(next) => { if (!next && !busy) setForm(null); }}>
        <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-lg">
          {form ? (
            <form className="flex min-w-0 flex-col gap-3" onSubmit={(event) => void submit(event)} data-testid="concierge-advance-form">
              <DialogHeader>
                <DialogTitle>{form.kind === "issue" ? text.issueTitle : text.returnTitle(form.conciergeName)}</DialogTitle>
              </DialogHeader>
              {form.kind === "issue" ? (
                <label className="block text-xs font-medium">
                  {text.concierge} <span className="text-destructive">*</span>
                  <NativeComboboxSelect className={selectClass} value={form.conciergeId} disabled={busy} onChange={(event) => change({ conciergeId: event.target.value })}>
                    <option value="">{text.chooseConcierge}</option>
                    {(data?.concierges ?? []).map((concierge) => (
                      <option key={concierge.id} value={concierge.id}>{concierge.name}</option>
                    ))}
                  </NativeComboboxSelect>
                </label>
              ) : (
                <div className="flex items-center justify-between rounded-md bg-muted/50 px-3 py-2 text-sm">
                  <span className="font-medium">{text.holds}</span>
                  <span className="money font-semibold">{formatMoneyAmount(form.held ?? 0, formCurrency)}</span>
                </div>
              )}
              <div className="grid min-w-0 gap-3 sm:grid-cols-2">
                <label className="block text-xs font-medium">
                  {text.amount}, {formCurrency} <span className="text-destructive">*</span>
                  <Input
                    className={cn(inputClass, "money")}
                    inputMode="decimal"
                    autoComplete="off"
                    placeholder="0,00"
                    required
                    value={form.amount}
                    disabled={busy}
                    data-testid="concierge-advance-amount"
                    onChange={(event) => change({ amount: event.target.value })}
                  />
                </label>
                <label className="block text-xs font-medium">
                  {text.date} <span className="text-destructive">*</span>
                  <Input className={inputClass} type="date" required max={today} value={form.effectiveOn} disabled={busy} onChange={(event) => change({ effectiveOn: event.target.value })} />
                </label>
              </div>
              <label className="block text-xs font-medium">
                {text.account} <span className="text-destructive">*</span>
                <NativeComboboxSelect className={selectClass} value={form.accountId} disabled={busy} onChange={(event) => change({ accountId: event.target.value })}>
                  <option value="">{text.chooseAccount}</option>
                  {formAccounts.map((account) => (
                    <option key={account.id} value={account.id}>{account.name} · {account.currency}</option>
                  ))}
                </NativeComboboxSelect>
              </label>
              <label className="block text-xs font-medium">
                {text.note}
                <Input className={inputClass} maxLength={120} value={form.note} disabled={busy} onChange={(event) => change({ note: event.target.value })} />
              </label>
              {shownErrors.length ? (
                <ShellBanner tone="warning">{shownErrors.map((code) => text.errors[code]).join(" ")}</ShellBanner>
              ) : null}
              {form.balanceAfter !== null ? (
                <div className="space-y-2">
                  <ShellBanner tone="warning" withIcon>{text.negativeWarning(formatMoneyAmount(form.balanceAfter, formCurrency))}</ShellBanner>
                  <label className="flex items-center gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={form.confirmNegative}
                      disabled={busy}
                      onChange={(event) => setForm((current) => (current ? { ...current, confirmNegative: event.target.checked } : current))}
                    />
                    {text.confirmNegative}
                  </label>
                </div>
              ) : null}
              {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
              <div className="flex flex-wrap justify-end gap-2">
                <Button type="button" variant="outline" disabled={busy} onClick={() => setForm(null)}>{text.cancel}</Button>
                <Button type="submit" data-action="write" data-testid="concierge-advance-submit" disabled={!canManage || busy || blocked}>
                  {busy ? <Loader2 className="size-4 animate-spin" /> : null}
                  {form.kind === "issue" ? text.confirmIssue : text.confirmReturn}
                </Button>
              </div>
            </form>
          ) : null}
        </DialogContent>
      </Dialog>

      <Dialog open={historyOpen} onOpenChange={(next) => { if (!busy) { setHistoryOpen(next); if (!next) setReverseForm(null); } }}>
        <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>{reverseForm ? text.reverseTitle : text.history}</DialogTitle>
          </DialogHeader>
          {reverseForm ? (
            <form className="flex min-w-0 flex-col gap-3" onSubmit={(event) => void submitReverse(event)} data-testid="concierge-advance-reverse-form">
              <div className="flex items-center justify-between gap-3 rounded-md bg-muted/50 px-3 py-2 text-sm">
                <span className="min-w-0 truncate">{reverseForm.move.concierge_name} · {text.kind[reverseForm.move.kind]} · {dateLabel(reverseForm.move.effective_on)}</span>
                <span className="money shrink-0 font-semibold">{formatMoneyAmount(reverseForm.move.amount, reverseForm.move.currency)}</span>
              </div>
              <label className="block text-xs font-medium">
                {text.reverseDate} <span className="text-destructive">*</span>
                <Input
                  className={inputClass}
                  type="date"
                  required
                  min={reverseForm.move.effective_on ?? undefined}
                  max={today}
                  value={reverseForm.effectiveOn}
                  disabled={busy}
                  onChange={(event) => setReverseForm((current) => (current ? { ...current, effectiveOn: event.target.value, requestId: crypto.randomUUID() } : current))}
                />
              </label>
              <label className="block text-xs font-medium">
                {text.reason} <span className="text-destructive">*</span>
                <Input
                  className={inputClass}
                  required
                  maxLength={120}
                  value={reverseForm.reason}
                  disabled={busy}
                  onChange={(event) => setReverseForm((current) => (current ? { ...current, reason: event.target.value, requestId: crypto.randomUUID() } : current))}
                />
              </label>
              {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
              <div className="flex flex-wrap justify-end gap-2">
                <Button type="button" variant="outline" disabled={busy} onClick={() => setReverseForm(null)}>{text.back}</Button>
                <Button type="submit" variant="destructive" data-action="write" data-testid="concierge-advance-reverse-submit" disabled={!canManage || busy || !reverseForm.reason.trim() || !reverseForm.effectiveOn}>
                  {busy ? <Loader2 className="size-4 animate-spin" /> : null}
                  {text.reverse}
                </Button>
              </div>
            </form>
          ) : moves.length ? (
            <ul className="divide-y divide-border/60">
              {moves.map((move) => (
                <li key={move.id} className="py-3" data-testid="concierge-advance-row">
                  <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
                    <div className="min-w-0">
                      <div className="truncate text-sm font-medium">{move.concierge_name}</div>
                      <div className="truncate text-xs text-muted-foreground">
                        {dateLabel(move.effective_on)} · {move.account_name}{move.note ? ` · ${move.note}` : ""}
                      </div>
                    </div>
                    <div className="flex items-center gap-3">
                      <StatusChip tone={move.reversal ? "neutral" : move.kind === "issue" ? "info" : "success"}>
                        {move.reversal ? text.reversed : text.kind[move.kind]}
                      </StatusChip>
                      <span className={cn("money text-sm font-semibold", move.reversal && "line-through opacity-60")}>
                        {formatMoneyAmount(move.amount, move.currency)}
                      </span>
                    </div>
                  </div>
                  {move.reversal ? (
                    <p className="mt-2 text-xs text-muted-foreground">{text.reversedLine(dateLabel(move.reversal.effective_on), move.reversal.reason ?? "—")}</p>
                  ) : canManage ? (
                    <div className="mt-2 flex justify-end">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        data-action="write"
                        data-testid="concierge-advance-reverse-open"
                        onClick={() => {
                          setError(null);
                          setReverseForm({ move, effectiveOn: today, reason: "", requestId: crypto.randomUUID() });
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
            <p className="py-6 text-center text-sm text-muted-foreground">{text.noMoves}</p>
          )}
        </DialogContent>
      </Dialog>
    </section>
  );
}
