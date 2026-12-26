import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useCallback, useMemo, useRef, useState, type FormEvent } from "react";
import {
  ArrowLeftRight,
  CornerUpLeft,
  SquarePen,
  ListPlus,
  SlidersHorizontal,
  History,
  ArrowRight,
  ArrowRightLeft,
  Banknote,
  Building2,
  CreditCard,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Undo2,
  WalletCards,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useReadOnly } from "@/components/read-only-scope";
import { Banner as ShellBanner, selectClass as shellSelectClassName } from "@/components/ui-shell";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { formatPluralCount, useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { runAsyncAction } from "./async-action";
import { CardHolderField } from "./card-holder-field";
import {
  createCompanyFinancialAccount,
  createCompanyFinancialAccountAdjustment,
  createCompanyFinancialAccountTransfer,
  reverseCompanyFinancialAccountAdjustment,
  reverseCompanyFinancialAccountTransfer,
  deleteCompanyFinancialAccount,
  updateCompanyFinancialAccount,
} from "./data";
import { amountInputText, normalizeAmountInput } from "./amount-input";
import {
  companyFinanceErrorBalance,
  companyFinanceErrorCode,
  localizeCompanyFinanceError,
} from "./errors";
import type {
  CompanyFinancialAccount,
  CompanyFinancialAccountAdjustment,
  CompanyFinancialAccountTransfer,
  CompanyFinancialAccountsPayload,
} from "./types";

type Props = {
  payload: CompanyFinancialAccountsPayload;
  currency: string;
  locale: string;
  money: (value: string | null | undefined) => string;
  onChanged: () => void;
};

const copy = {
  ru: {
    create: "Добавить счет",
    createTitle: "Новый счет GMED",
    edit: "Редактировать",
    editTitle: "Редактировать счет",
    activeAccount: "Счет активен",
    holder: "Карта у консьержа",
    noHolder: "Ни за кем",
    delete: "Удалить",
    deleteTitle: "Удалить счет?",
    deleteDescription: "Удалить можно только счет без операций. Счет с историей отключите в редактировании.",
    name: "Название",
    type: "Тип",
    bank: "Банк",
    cash: "Касса",
    card: "Карта",
    other: "Другой",
    iban: "IBAN / реквизиты",
    openingBalance: "Начальный остаток",
    openingDate: "Остаток на начало дня",
    defaultAccount: "Счет по умолчанию",
    save: "Сохранить",
    cancel: "Отмена",
    currentBalance: "Фактический остаток",
    opening: "Начальный",
    movements: "Операции",
    corrections: "Сверка",
    internalTransfers: "Внутренние переводы",
    internalTransfer: "Перевести между счетами",
    transferTitle: "Внутренний перевод",
    conciergeAdvance: "Деньги консьержа",
    sourceAccount: "Со счета",
    targetAccount: "На счет",
    reference: "Назначение / референс",
    transferBalance: "Переводы",
    noTransfers: "Внутренних переводов пока нет",
    transferUnavailable: "Нужно минимум два активных счета в одной валюте",
    transferReversalTitle: "Сторно внутреннего перевода",
    transferReversalDescription: "Сумма вернется на исходный счет.",
    movementCount: { one: "{count} движение", few: "{count} движения", many: "{count} движений" },
    default: "По умолчанию",
    inactive: "Неактивен",
    makeDefault: "Сделать основным",
    addAdjustment: "Операция сверки",
    adjustmentTitle: "Операция сверки счета",
    direction: "Направление",
    inflow: "Увеличить остаток",
    outflow: "Уменьшить остаток",
    amount: "Сумма",
    date: "Дата",
    reason: "Основание",
    note: "Внутренняя заметка",
    history: "История сверки",
    account: "Счет",
    operation: "Операция",
    author: "Автор",
    reverse: "Сторнировать",
    storno: "Сторно",
    reversalTitle: "Сторно операции",
    reversalReason: "Причина сторно",
    noAdjustments: "Операций сверки пока нет",
    available: "Доступно на счете",
    balanceAfter: "Остаток после операции",
    cashCannotGoNegative: "Касса не может уйти в минус: сумма больше остатка в кассе.",
    negativeWarning: (after: string) =>
      `После перевода остаток счета станет отрицательным: ${after}. Проверьте сумму или подтвердите перевод в минус (овердрафт).`,
    confirmNegative: "Подтверждаю: счет уйдет в минус",
    saveNegative: "Перевести и уйти в минус",
    failed: "Не удалось сохранить. Повторите попытку.",
    unassigned: (count: number, amount: string) =>
      `${count} денежных движений еще не привязаны к счету (${amount}).`,
  },
  de: {
    create: "Konto hinzufügen",
    createTitle: "Neues GMED-Konto",
    edit: "Bearbeiten",
    editTitle: "Konto bearbeiten",
    activeAccount: "Konto aktiv",
    holder: "Karte bei Concierge",
    noHolder: "Niemand",
    delete: "Löschen",
    deleteTitle: "Konto löschen?",
    deleteDescription: "Nur ein Konto ohne Buchungen lässt sich löschen. Konten mit Verlauf bitte in der Bearbeitung deaktivieren.",
    name: "Bezeichnung",
    type: "Typ",
    bank: "Bank",
    cash: "Kasse",
    card: "Karte",
    other: "Sonstiges",
    iban: "IBAN / Kontodaten",
    openingBalance: "Anfangsbestand",
    openingDate: "Bestand zu Tagesbeginn",
    defaultAccount: "Standardkonto",
    save: "Speichern",
    cancel: "Abbrechen",
    currentBalance: "Tatsächlicher Bestand",
    opening: "Anfang",
    movements: "Bewegungen",
    corrections: "Abstimmung",
    internalTransfers: "Interne Umbuchungen",
    internalTransfer: "Zwischen Konten umbuchen",
    transferTitle: "Interne Umbuchung",
    conciergeAdvance: "Concierge-Vorschuss",
    sourceAccount: "Vom Konto",
    targetAccount: "Auf Konto",
    reference: "Verwendungszweck / Referenz",
    transferBalance: "Umbuchungen",
    noTransfers: "Noch keine internen Umbuchungen",
    transferUnavailable: "Mindestens zwei aktive Konten derselben Währung sind erforderlich",
    transferReversalTitle: "Interne Umbuchung stornieren",
    transferReversalDescription: "Der Betrag wird auf das ursprüngliche Konto zurückgebucht.",
    movementCount: { one: "{count} Bewegung", few: "{count} Bewegungen", many: "{count} Bewegungen" },
    default: "Standard",
    inactive: "Inaktiv",
    makeDefault: "Als Standard setzen",
    addAdjustment: "Abstimmungsbuchung",
    adjustmentTitle: "Konto abstimmen",
    direction: "Richtung",
    inflow: "Bestand erhöhen",
    outflow: "Bestand verringern",
    amount: "Betrag",
    date: "Datum",
    reason: "Begründung",
    note: "Interne Notiz",
    history: "Abstimmungsverlauf",
    account: "Konto",
    operation: "Vorgang",
    author: "Erfasst von",
    reverse: "Stornieren",
    storno: "Storno",
    reversalTitle: "Buchung stornieren",
    reversalReason: "Stornogrund",
    noAdjustments: "Noch keine Abstimmungsbuchungen",
    available: "Verfügbar auf dem Konto",
    balanceAfter: "Bestand danach",
    cashCannotGoNegative: "Eine Kasse kann nicht ins Minus gehen: Der Betrag übersteigt den Kassenbestand.",
    negativeWarning: (after: string) =>
      `Nach der Umbuchung ist der Kontostand negativ: ${after}. Bitte Betrag prüfen oder die Umbuchung ins Minus (Überziehung) bestätigen.`,
    confirmNegative: "Ich bestätige: Das Konto geht ins Minus",
    saveNegative: "Umbuchen und ins Minus gehen",
    failed: "Speichern fehlgeschlagen. Bitte erneut versuchen.",
    unassigned: (count: number, amount: string) =>
      `${count} Geldbewegungen sind noch keinem Konto zugeordnet (${amount}).`,
  },
} as const;

function todayIso() {
  return appDateKey();
}

function amountValue(value: string) {
  const parsed = Number(normalizeAmountInput(value));
  return Number.isFinite(parsed) ? parsed : Number.NaN;
}

function accountIcon(type: CompanyFinancialAccount["account_type"]) {
  if (type === "cash") return Banknote;
  if (type === "card") return CreditCard;
  if (type === "bank") return Building2;
  return WalletCards;
}

function formatDate(value: string) {
  return formatAppDate(value) || value;
}

export function CompanyAccountsWorkspace({ payload, currency, money, onChanged }: Props) {
  const { lang } = useLang();
  const text = copy[lang];
  const readOnly = useReadOnly();
  const errorText = (error: unknown) => localizeCompanyFinanceError(error, lang, text.failed, currency);
  const [createOpen, setCreateOpen] = useState(false);
  const [createBusy, setCreateBusy] = useState(false);
  const createInFlight = useRef(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [createForm, setCreateForm] = useState({
    name: "",
    accountType: "bank",
    iban: "",
    holderId: "",
    openingBalance: "0,00",
    openingBalanceOn: todayIso(),
    isDefault: false,
  });
  const [adjustAccount, setAdjustAccount] = useState<CompanyFinancialAccount | null>(null);
  const [adjustBusy, setAdjustBusy] = useState(false);
  const [adjustError, setAdjustError] = useState<string | null>(null);
  const [adjustForm, setAdjustForm] = useState({
    requestId: crypto.randomUUID(),
    direction: "inflow",
    amount: "",
    effectiveOn: todayIso(),
    reason: "",
    note: "",
  });
  const [reverseAdjustment, setReverseAdjustment] =
    useState<CompanyFinancialAccountAdjustment | null>(null);
  const [reverseBusy, setReverseBusy] = useState(false);
  const [reverseError, setReverseError] = useState<string | null>(null);
  const [reverseForm, setReverseForm] = useState({
    requestId: crypto.randomUUID(),
    effectiveOn: todayIso(),
    reason: "",
  });
  const [defaultBusyId, setDefaultBusyId] = useState("");
  const [editAccount, setEditAccount] = useState<CompanyFinancialAccount | null>(null);
  const [editBusy, setEditBusy] = useState(false);
  const [editError, setEditError] = useState<string | null>(null);
  const [editForm, setEditForm] = useState({
    name: "",
    accountType: "bank",
    iban: "",
    holderId: "",
    openingBalance: "0,00",
    openingBalanceOn: todayIso(),
    isActive: true,
  });
  const [deleteAccount, setDeleteAccount] = useState<CompanyFinancialAccount | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [workspaceError, setWorkspaceError] = useState<string | null>(null);
  const [transferOpen, setTransferOpen] = useState(false);
  const [transferBusy, setTransferBusy] = useState(false);
  const [transferError, setTransferError] = useState<string | null>(null);
  const [serverNegativeWarning, setServerNegativeWarning] = useState<{
    availableBalance?: string;
    balanceAfter?: string;
  } | null>(null);
  const [transferForm, setTransferForm] = useState({
    requestId: crypto.randomUUID(),
    sourceAccountId: "",
    targetAccountId: "",
    amount: "",
    effectiveOn: todayIso(),
    reference: "",
    note: "",
    confirmNegative: false,
  });
  const [reverseTransfer, setReverseTransfer] =
    useState<CompanyFinancialAccountTransfer | null>(null);
  const [reverseTransferBusy, setReverseTransferBusy] = useState(false);
  const [reverseTransferError, setReverseTransferError] = useState<string | null>(null);
  const [reverseTransferForm, setReverseTransferForm] = useState({
    requestId: crypto.randomUUID(),
    effectiveOn: todayIso(),
    reference: "",
    note: "",
  });
  const activeAccounts = useMemo(
    () => payload.items.filter((account) => account.is_active),
    [payload.items],
  );
  const activeAccountsById = useMemo(
    () => new Map(activeAccounts.map((account) => [account.id, account] as const)),
    [activeAccounts],
  );
  const transferRows = useMemo(() => payload.transfers ?? [], [payload.transfers]);
  const reversedTransferIds = useMemo(
    () => new Set(
      transferRows
        .map((item) => item.reverses_transfer_id)
        .filter((value): value is string => Boolean(value)),
    ),
    [transferRows],
  );
  const reversedAdjustmentIds = useMemo(
    () => new Set(
      payload.adjustments
        .map((item) => item.reverses_adjustment_id)
        .filter((value): value is string => Boolean(value)),
    ),
    [payload.adjustments],
  );

  const transferSource = activeAccountsById.get(transferForm.sourceAccountId);
  const transferAmount = amountValue(transferForm.amount);
  const transferBalanceAfter = transferSource && Number.isFinite(transferAmount)
    ? Number(transferSource.current_balance) - transferAmount
    : null;
  const transferGoesNegative = transferBalanceAfter !== null && transferBalanceAfter < 0;
  const transferCashBlocked = transferGoesNegative && transferSource?.account_type === "cash";
  const clientNeedsConfirmation = transferGoesNegative && !transferCashBlocked;
  const transferNeedsConfirmation =
    !transferCashBlocked && (clientNeedsConfirmation || serverNegativeWarning !== null);
  const transferDisplayBalanceAfter =
    serverNegativeWarning?.balanceAfter
    ?? (transferBalanceAfter !== null ? String(transferBalanceAfter) : null);

  const adjustAmount = amountValue(adjustForm.amount);
  const adjustCashBlocked = Boolean(
    adjustAccount
      && adjustAccount.account_type === "cash"
      && adjustForm.direction === "outflow"
      && Number.isFinite(adjustAmount)
      && Number(adjustAccount.current_balance) - adjustAmount < 0,
  );

  function resetCreateForm() {
    setCreateError(null);
    setCreateForm({
      name: "",
      accountType: "bank",
      iban: "",
      holderId: "",
      openingBalance: "0,00",
      openingBalanceOn: todayIso(),
      isDefault: false,
    });
  }

  function openCreateDialog() {
    resetCreateForm();
    setCreateOpen(true);
  }

  function closeCreateDialog() {
    setCreateOpen(false);
    resetCreateForm();
  }

  function resetAdjustForm() {
    setAdjustError(null);
    setAdjustForm({
      requestId: crypto.randomUUID(),
      direction: "inflow",
      amount: "",
      effectiveOn: todayIso(),
      reason: "",
      note: "",
    });
  }

  function openAdjustDialog(account: CompanyFinancialAccount) {
    resetAdjustForm();
    setAdjustAccount(account);
  }

  function closeAdjustDialog() {
    setAdjustAccount(null);
    resetAdjustForm();
  }

  const resetReverseForm = useCallback(() => {
    setReverseError(null);
    setReverseForm({
      requestId: crypto.randomUUID(),
      effectiveOn: todayIso(),
      reason: "",
    });
  }, []);

  const openReverseAdjustmentDialog = useCallback(
    (adjustment: CompanyFinancialAccountAdjustment) => {
      resetReverseForm();
      setReverseAdjustment(adjustment);
    },
    [resetReverseForm],
  );

  const closeReverseAdjustmentDialog = useCallback(() => {
    setReverseAdjustment(null);
    resetReverseForm();
  }, [resetReverseForm]);

  const resetReverseTransferForm = useCallback(() => {
    setReverseTransferError(null);
    setReverseTransferForm({
      requestId: crypto.randomUUID(),
      effectiveOn: todayIso(),
      reference: "",
      note: "",
    });
  }, []);

  const openReverseTransferDialog = useCallback(
    (transfer: CompanyFinancialAccountTransfer) => {
      resetReverseTransferForm();
      setReverseTransfer(transfer);
    },
    [resetReverseTransferForm],
  );

  const closeReverseTransferDialog = useCallback(() => {
    setReverseTransfer(null);
    resetReverseTransferForm();
  }, [resetReverseTransferForm]);

  function openTransferDialog() {
    const source = activeAccounts.find((account) => account.is_default) ?? activeAccounts[0];
    const target = activeAccounts.find((account) => account.id !== source?.id);
    setTransferError(null);
    setServerNegativeWarning(null);
    setTransferForm({
      requestId: crypto.randomUUID(),
      sourceAccountId: source?.id ?? "",
      targetAccountId: target?.id ?? "",
      amount: "",
      effectiveOn: todayIso(),
      reference: "",
      note: "",
      confirmNegative: false,
    });
    setTransferOpen(true);
  }

  function closeTransferDialog() {
    setTransferOpen(false);
    setTransferError(null);
    setServerNegativeWarning(null);
    setTransferForm({
      requestId: crypto.randomUUID(),
      sourceAccountId: "",
      targetAccountId: "",
      amount: "",
      effectiveOn: todayIso(),
      reference: "",
      note: "",
      confirmNegative: false,
    });
  }

  async function handleCreate(event: FormEvent) {
    event.preventDefault();
    if (createBusy || createInFlight.current) return;
    createInFlight.current = true;
    setCreateBusy(true);
    setCreateError(null);
    await runAsyncAction(
      async () => {
        await createCompanyFinancialAccount({
          name: createForm.name.trim(),
          account_type: createForm.accountType,
          currency,
          iban: createForm.iban.trim() || null,
          holder_user_id: createForm.accountType === "card" ? createForm.holderId || null : null,
          opening_balance: normalizeAmountInput(createForm.openingBalance),
          opening_balance_on: createForm.openingBalanceOn,
          is_default: createForm.isDefault,
        });
        closeCreateDialog();
        onChanged();
      },
      (error) => setCreateError(errorText(error)),
      () => {
        createInFlight.current = false;
        setCreateBusy(false);
      },
    );
  }

  function openEditDialog(account: CompanyFinancialAccount) {
    setEditError(null);
    setEditForm({
      name: account.name,
      accountType: account.account_type,
      iban: account.iban ?? "",
      holderId: account.holder_user_id ?? "",
      openingBalance: amountInputText(account.opening_balance),
      openingBalanceOn: account.opening_balance_on,
      isActive: account.is_active,
    });
    setEditAccount(account);
  }

  function closeEditDialog() {
    setEditAccount(null);
    setEditError(null);
  }

  async function handleEdit(event: FormEvent) {
    event.preventDefault();
    if (!editAccount) return;
    setEditBusy(true);
    setEditError(null);
    await runAsyncAction(
      async () => {
        await updateCompanyFinancialAccount(editAccount.id, {
          name: editForm.name.trim(),
          account_type: editForm.accountType,
          iban: editForm.iban.trim(),
          holder_user_id: editForm.accountType === "card" ? editForm.holderId : "",
          opening_balance: normalizeAmountInput(editForm.openingBalance),
          opening_balance_on: editForm.openingBalanceOn,
          is_active: editForm.isActive,
        });
        closeEditDialog();
        onChanged();
      },
      (error) => setEditError(errorText(error)),
      () => setEditBusy(false),
    );
  }

  function closeDeleteDialog() {
    setDeleteAccount(null);
    setDeleteError(null);
  }

  async function handleDelete() {
    if (!deleteAccount) return;
    setDeleteBusy(true);
    setDeleteError(null);
    await runAsyncAction(
      async () => {
        await deleteCompanyFinancialAccount(deleteAccount.id);
        closeDeleteDialog();
        onChanged();
      },
      (error) => setDeleteError(errorText(error)),
      () => setDeleteBusy(false),
    );
  }

  async function handleMakeDefault(account: CompanyFinancialAccount) {
    setDefaultBusyId(account.id);
    setWorkspaceError(null);
    await runAsyncAction(
      async () => {
        await updateCompanyFinancialAccount(account.id, { is_default: true, is_active: true });
        onChanged();
      },
      (error) => setWorkspaceError(errorText(error)),
      () => setDefaultBusyId(""),
    );
  }

  async function handleAdjustment(event: FormEvent) {
    event.preventDefault();
    if (!adjustAccount || adjustCashBlocked) return;
    setAdjustBusy(true);
    setAdjustError(null);
    await runAsyncAction(
      async () => {
        await createCompanyFinancialAccountAdjustment(adjustAccount.id, {
          request_id: adjustForm.requestId,
          direction: adjustForm.direction,
          amount: normalizeAmountInput(adjustForm.amount),
          effective_on: adjustForm.effectiveOn,
          reason: adjustForm.reason.trim(),
          note: adjustForm.note.trim() || null,
        });
        closeAdjustDialog();
        onChanged();
      },
      (error) => setAdjustError(errorText(error)),
      () => setAdjustBusy(false),
    );
  }

  async function handleReverse(event: FormEvent) {
    event.preventDefault();
    if (!reverseAdjustment) return;
    setReverseBusy(true);
    setReverseError(null);
    await runAsyncAction(
      async () => {
        await reverseCompanyFinancialAccountAdjustment(
          reverseAdjustment.financial_account_id,
          reverseAdjustment.id,
          {
            request_id: reverseForm.requestId,
            effective_on: reverseForm.effectiveOn,
            reason: reverseForm.reason.trim(),
          },
        );
        closeReverseAdjustmentDialog();
        onChanged();
      },
      (error) => setReverseError(errorText(error)),
      () => setReverseBusy(false),
    );
  }

  async function handleTransfer(event: FormEvent) {
    event.preventDefault();
    if (transferCashBlocked || (transferNeedsConfirmation && !transferForm.confirmNegative)) return;
    setTransferBusy(true);
    setTransferError(null);
    await runAsyncAction(
      async () => {
        await createCompanyFinancialAccountTransfer({
          request_id: transferForm.requestId,
          source_account_id: transferForm.sourceAccountId,
          target_account_id: transferForm.targetAccountId,
          amount: normalizeAmountInput(transferForm.amount),
          effective_on: transferForm.effectiveOn,
          reference: transferForm.reference.trim() || null,
          note: transferForm.note.trim() || null,
          confirm_negative_balance: transferForm.confirmNegative,
        });
        closeTransferDialog();
        onChanged();
      },
      (error) => {
        setTransferError(errorText(error));
        const code = companyFinanceErrorCode(error);
        if (code === "account_negative_balance_confirmation_required") {
          const available = companyFinanceErrorBalance(error, "available_balance");
          const balanceAfter = companyFinanceErrorBalance(error, "balance_after");
          setServerNegativeWarning({
            availableBalance: available === null ? undefined : String(available),
            balanceAfter: balanceAfter === null ? undefined : String(balanceAfter),
          });
          setTransferForm((current) => ({ ...current, confirmNegative: false }));
          onChanged();
        } else if (code === "cash_account_insufficient_balance") {
          onChanged();
        }
      },
      () => setTransferBusy(false),
    );
  }

  async function handleReverseTransfer(event: FormEvent) {
    event.preventDefault();
    if (!reverseTransfer) return;
    setReverseTransferBusy(true);
    setReverseTransferError(null);
    await runAsyncAction(
      async () => {
        await reverseCompanyFinancialAccountTransfer(reverseTransfer.id, {
          request_id: reverseTransferForm.requestId,
          effective_on: reverseTransferForm.effectiveOn,
          reference: reverseTransferForm.reference.trim(),
          note: reverseTransferForm.note.trim() || null,
        });
        closeReverseTransferDialog();
        onChanged();
      },
      (error) => setReverseTransferError(errorText(error)),
      () => setReverseTransferBusy(false),
    );
  }

  const transferColumns = useMemo<ColumnDef<CompanyFinancialAccountTransfer>[]>(() => [
    { id: "date", label: text.date, accessor: (row) => row.effective_on, filterType: "date", sortable: true, pinned: "left", width: 130, render: (row) => formatDate(row.effective_on) },
    { id: "source", label: text.sourceAccount, accessor: (row) => row.source_account_name, filterType: "enum", sortable: true, searchable: true, width: 210 },
    { id: "target", label: text.targetAccount, accessor: (row) => row.target_account_name, filterType: "enum", sortable: true, searchable: true, width: 210, render: (row) => <span className="inline-flex items-center gap-2"><ArrowRight className="size-3.5 text-muted-foreground" />{row.target_account_name}</span> },
    {
      id: "reference",
      label: text.reference,
      accessor: (row) => `${row.reference ?? ""} ${row.note ?? ""}`,
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      width: 280,
      render: (row) => (
        <div className="flex min-w-0 items-center gap-2" title={row.reference ?? row.note ?? undefined}>
          {row.transaction_type === "reversal" ? (
            <Badge className="shrink-0 rounded-full text-[10px]" variant="outline">{text.storno}</Badge>
          ) : null}
          <span className="truncate">{row.reference || row.note || (row.is_concierge_advance ? text.conciergeAdvance : "—")}</span>
        </div>
      ),
    },
    { id: "author", label: text.author, accessor: (row) => row.created_by_name, filterType: "text", searchable: true, sortable: true, width: 180, render: (row) => <span className="text-muted-foreground">{row.created_by_name}</span> },
    {
      id: "amount",
      label: text.amount,
      accessor: (row) => Number(row.amount),
      filterType: "number",
      sortable: true,
      width: 160,
      render: (row) => (
        <span className="inline-flex w-full items-center justify-end font-semibold">
          {money(row.amount)}
          {!readOnly && row.transaction_type === "transfer" && !row.is_concierge_payout && !reversedTransferIds.has(row.id) ? (
            <Button type="button" size="icon-xs" variant="ghost" className="ml-2 size-9 pointer-coarse:size-11 lg:pointer-fine:size-6" aria-label={text.reverse} title={text.reverse} data-action="write" onClick={(event) => { event.stopPropagation(); openReverseTransferDialog(row); }}><Undo2 /></Button>
          ) : null}
        </span>
      ),
    },
  ], [money, openReverseTransferDialog, readOnly, reversedTransferIds, text]);

  const adjustmentColumns = useMemo<ColumnDef<CompanyFinancialAccountAdjustment>[]>(() => [
    { id: "date", label: text.date, accessor: (row) => row.effective_on, filterType: "date", sortable: true, pinned: "left", width: 130, render: (row) => formatDate(row.effective_on) },
    { id: "account", label: text.account, accessor: (row) => row.account_name, filterType: "enum", sortable: true, searchable: true, width: 210 },
    { id: "operation", label: text.operation, accessor: (row) => row.transaction_type === "reversal" ? text.storno : row.direction === "inflow" ? text.inflow : text.outflow, filterType: "enum", sortable: true, width: 180, render: (row) => <Badge variant="outline" className="rounded-full text-[10px]">{row.transaction_type === "reversal" ? text.storno : row.direction === "inflow" ? text.inflow : text.outflow}</Badge> },
    { id: "reason", label: text.reason, accessor: (row) => row.reason, filterType: "text", searchable: true, sortable: true, required: true, width: 280, render: (row) => <div className="truncate" title={row.reason}>{row.reason}</div> },
    { id: "author", label: text.author, accessor: (row) => row.created_by_name, filterType: "text", searchable: true, sortable: true, width: 180, render: (row) => <span className="text-muted-foreground">{row.created_by_name}</span> },
    {
      id: "amount",
      label: text.amount,
      accessor: (row) => Number(row.amount),
      filterType: "number",
      sortable: true,
      width: 160,
      render: (row) => (
        <span className={cn("inline-flex w-full items-center justify-end font-semibold", row.direction === "inflow" ? "text-emerald-700 dark:text-emerald-400" : "text-rose-700 dark:text-rose-400")}>
          {row.direction === "inflow" ? "+" : "−"} {money(row.amount)}
          {!readOnly && row.transaction_type === "adjustment" && !reversedAdjustmentIds.has(row.id) ? (
            <Button type="button" size="icon-xs" variant="ghost" className="ml-2 size-9 pointer-coarse:size-11 lg:pointer-fine:size-6" aria-label={text.reverse} title={text.reverse} data-action="write" onClick={(event) => { event.stopPropagation(); openReverseAdjustmentDialog(row); }}><Undo2 /></Button>
          ) : null}
        </span>
      ),
    },
  ], [money, openReverseAdjustmentDialog, readOnly, reversedAdjustmentIds, text]);

  return (
    <div className="space-y-3">
      {workspaceError ? <ShellBanner tone="error">{workspaceError}</ShellBanner> : null}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-xs text-muted-foreground">
          {payload.unassigned_movement_count > 0 ? (
            <ShellBanner tone="warning" withIcon>
              {text.unassigned(payload.unassigned_movement_count, money(payload.unassigned_signed_amount))}
            </ShellBanner>
          ) : null}
        </div>
        {readOnly ? null : (
          <div className="flex flex-wrap gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              data-action="write"
              disabled={activeAccounts.length < 2}
              title={activeAccounts.length < 2 ? text.transferUnavailable : undefined}
              onClick={openTransferDialog}
            >
              <ArrowRightLeft className="size-4" />
              {text.internalTransfer}
            </Button>
            <Button type="button" size="sm" data-action="write" onClick={openCreateDialog}>
              <Plus className="size-4" />
              {text.create}
            </Button>
          </div>
        )}
      </div>

      <div className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
        {payload.items.map((account) => {
          const Icon = accountIcon(account.account_type);
          return (
            <article key={account.id} className={cn("rounded-lg bg-card p-3", !account.is_active && "opacity-60")}>
              <div className="flex items-start justify-between gap-3">
                <div className="flex min-w-0 items-start gap-3">
                  <span className="flex size-6 shrink-0 items-center justify-center text-foreground">
                    <Icon className="size-4" />
                  </span>
                  <div className="min-w-0">
                    <h3 className="truncate font-semibold">{account.name}</h3>
                    <div className="mt-1 flex flex-wrap gap-1">
                      <Badge variant="outline">{text[account.account_type]}</Badge>
                      {account.is_default ? <Badge variant="secondary">{text.default}</Badge> : null}
                      {!account.is_active ? <Badge variant="destructive">{text.inactive}</Badge> : null}
                    </div>
                    {account.holder_name ? <p className="mt-1 truncate text-xs text-foreground">{text.holder}: {account.holder_name}</p> : null}
                    {account.iban ? <p className="mt-1 truncate font-mono text-xs text-muted-foreground">{account.iban}</p> : null}
                  </div>
                </div>
                <span className="text-xs font-medium text-muted-foreground">{account.currency}</span>
              </div>
              <p className="mt-2 text-xs text-muted-foreground">{text.currentBalance}</p>
              <p className={cn("mt-0.5 break-words font-mono text-lg font-semibold tabular-nums", Number(account.current_balance) < 0 && "text-rose-700 dark:text-rose-400")}>{money(account.current_balance)}</p>
              <dl className="mt-2 flex flex-wrap gap-x-4 gap-y-2 text-xs" data-testid="company-account-figures">
                <div className="min-w-[calc(50%-0.5rem)] flex-auto sm:min-w-0"><dt className="text-muted-foreground">{text.opening}</dt><dd className="mt-1 whitespace-nowrap font-medium tabular-nums">{money(account.opening_balance)}</dd></div>
                <div className="min-w-[calc(50%-0.5rem)] flex-auto sm:min-w-0"><dt className="text-muted-foreground">{text.movements}</dt><dd className="mt-1 whitespace-nowrap font-medium tabular-nums">{money(account.movement_balance)}</dd></div>
                <div className="min-w-[calc(50%-0.5rem)] flex-auto sm:min-w-0"><dt className="text-muted-foreground">{text.transferBalance}</dt><dd className="mt-1 whitespace-nowrap font-medium tabular-nums">{money(account.transfer_balance ?? "0")}</dd></div>
                <div className="min-w-[calc(50%-0.5rem)] flex-auto sm:min-w-0"><dt className="text-muted-foreground">{text.corrections}</dt><dd className="mt-1 whitespace-nowrap font-medium tabular-nums">{money(account.adjustment_balance)}</dd></div>
              </dl>
              <p className="mt-2 text-[11px] text-muted-foreground">
                {formatDate(account.opening_balance_on)} · {formatPluralCount(lang, account.movement_count + (account.transfer_count ?? 0), text.movementCount)}
              </p>
              {readOnly ? null : (
                <div className="mt-2 flex flex-wrap items-center justify-between gap-2 pt-1">
                  <Button type="button" size="xs" variant="outline" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" data-action="write" disabled={!account.is_active} onClick={() => openAdjustDialog(account)}>
                    {text.addAdjustment}
                  </Button>
                  <div className="flex shrink-0 items-center gap-0.5">
                    {!account.is_default && account.is_active ? (
                      <Button type="button" size="xs" variant="ghost" className="mr-1 min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" data-action="write" disabled={defaultBusyId === account.id} onClick={() => void handleMakeDefault(account)}>
                        {defaultBusyId === account.id ? <RefreshCw className="animate-spin" /> : null}
                        {text.makeDefault}
                      </Button>
                    ) : null}
                    <Button type="button" size="icon-xs" variant="ghost" className="size-9 pointer-coarse:size-11 lg:pointer-fine:size-6" data-action="write" aria-label={text.edit} title={text.edit} onClick={() => openEditDialog(account)}>
                      <Pencil />
                    </Button>
                    {!account.is_default ? (
                      <Button type="button" size="icon-xs" variant="ghost" className="size-9 text-destructive hover:text-destructive pointer-coarse:size-11 lg:pointer-fine:size-6" data-action="write" aria-label={text.delete} title={text.delete} onClick={() => { setDeleteError(null); setDeleteAccount(account); }}>
                        <Trash2 />
                      </Button>
                    ) : null}
                  </div>
                </div>
              )}
            </article>
          );
        })}
      </div>

      <DataTableSurface toolbarStart={<SectionHeading icon={ArrowRightLeft}>{text.internalTransfers}</SectionHeading>} rows={transferRows} columns={transferColumns} rowId={(row) => row.id} storageKey="company-finance-transfers" defaultDensity="compact" defaultSort={[{ field: "date", dir: "desc" }]} mobilePrimaryColumnId="reference" mobileDetailColumnIds={["date", "source", "target", "amount", "author"]} emptyState={text.noTransfers} pagination={{ pageSize: 25 }} />

      <DataTableSurface toolbarStart={<SectionHeading icon={History}>{text.history}</SectionHeading>} rows={payload.adjustments} columns={adjustmentColumns} rowId={(row) => row.id} storageKey="company-finance-adjustments" defaultDensity="compact" defaultSort={[{ field: "date", dir: "desc" }]} mobilePrimaryColumnId="reason" mobileDetailColumnIds={["date", "account", "operation", "amount", "author"]} emptyState={text.noAdjustments} pagination={{ pageSize: 25 }} />

      <Dialog open={transferOpen} onOpenChange={(open) => { if (!open) closeTransferDialog(); }}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={ArrowLeftRight}>{text.transferTitle}</SectionHeading></DialogTitle>
          </DialogHeader>
          <form className="space-y-4" onSubmit={handleTransfer}>
            {transferError ? <ShellBanner tone="error">{transferError}</ShellBanner> : null}
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="block space-y-1.5 text-sm">
                <span>{text.sourceAccount}</span>
                <NativeComboboxSelect
                  className={shellSelectClassName}
                  required
                  value={transferForm.sourceAccountId}
                  onChange={(event) => {
                    const sourceAccountId = event.target.value;
                    setServerNegativeWarning(null);
                    setTransferForm((current) => ({
                      ...current,
                      sourceAccountId,
                      confirmNegative: false,
                      targetAccountId: current.targetAccountId === sourceAccountId
                        ? activeAccounts.find((account) => account.id !== sourceAccountId)?.id ?? ""
                        : current.targetAccountId,
                    }));
                  }}
                >
                  {activeAccounts.map((account) => <option key={account.id} value={account.id}>{account.name}</option>)}
                </NativeComboboxSelect>
                {transferSource ? (
                  <span className="block text-xs text-muted-foreground">
                    {text.available}: <span className="font-medium tabular-nums text-foreground">{money(serverNegativeWarning?.availableBalance ?? transferSource.current_balance)}</span>
                  </span>
                ) : null}
              </label>
              <label className="block space-y-1.5 text-sm">
                <span>{text.targetAccount}</span>
                <NativeComboboxSelect className={shellSelectClassName} required value={transferForm.targetAccountId} onChange={(event) => { setServerNegativeWarning(null); setTransferForm((current) => ({ ...current, targetAccountId: event.target.value })); }}>
                  {activeAccounts.filter((account) => account.id !== transferForm.sourceAccountId).map((account) => <option key={account.id} value={account.id}>{account.name}</option>)}
                </NativeComboboxSelect>
              </label>
              <label className="block space-y-1.5 text-sm"><span>{text.amount}</span><Input required inputMode="decimal" aria-invalid={transferCashBlocked || undefined} value={transferForm.amount} onChange={(event) => { setServerNegativeWarning(null); setTransferForm((current) => ({ ...current, amount: event.target.value, confirmNegative: false })); }} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.date}</span><Input required type="date" value={transferForm.effectiveOn} onChange={(event) => setTransferForm((current) => ({ ...current, effectiveOn: event.target.value }))} /></label>
            </div>
            {transferCashBlocked ? (
              <p role="alert" className="text-sm text-rose-700 dark:text-rose-400">{text.cashCannotGoNegative}</p>
            ) : null}
            {transferNeedsConfirmation ? (
              <div className="space-y-2">
                {transferDisplayBalanceAfter !== null ? (
                  <ShellBanner tone="warning" withIcon>{text.negativeWarning(money(transferDisplayBalanceAfter))}</ShellBanner>
                ) : null}
                <label className="flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    checked={transferForm.confirmNegative}
                    onChange={(event) => setTransferForm((current) => ({ ...current, confirmNegative: event.target.checked }))}
                  />
                  {text.confirmNegative}
                </label>
              </div>
            ) : null}
            <label className="block space-y-1.5 text-sm"><span>{text.reference}</span><Input maxLength={120} value={transferForm.reference} onChange={(event) => setTransferForm((current) => ({ ...current, reference: event.target.value }))} /></label>
            <label className="block space-y-1.5 text-sm"><span>{text.note}</span><Input maxLength={2000} value={transferForm.note} onChange={(event) => setTransferForm((current) => ({ ...current, note: event.target.value }))} /></label>
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={closeTransferDialog}>{text.cancel}</Button>
              <Button
                type="submit"
                variant={transferNeedsConfirmation ? "destructive" : "default"}
                disabled={
                  transferBusy
                  || !(transferAmount > 0)
                  || !transferForm.sourceAccountId
                  || !transferForm.targetAccountId
                  || transferForm.sourceAccountId === transferForm.targetAccountId
                  || transferCashBlocked
                  || (transferNeedsConfirmation && !transferForm.confirmNegative)
                }
              >
                {transferNeedsConfirmation ? text.saveNegative : text.save}
              </Button>
            </div>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={Boolean(reverseTransfer)} onOpenChange={(open) => { if (!open) closeReverseTransferDialog(); }}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={CornerUpLeft}>{text.transferReversalTitle}</SectionHeading></DialogTitle>
            <DialogDescription>{text.transferReversalDescription}</DialogDescription>
          </DialogHeader>
          <form className="space-y-4" onSubmit={handleReverseTransfer}>
            {reverseTransferError ? <ShellBanner tone="error">{reverseTransferError}</ShellBanner> : null}
            {reverseTransfer ? (
              <div className="rounded-lg border border-border/70 bg-muted/30 p-3 text-sm">
                <div className="flex items-center gap-2 font-medium">
                  {reverseTransfer.source_account_name}
                  <ArrowRight className="size-4 text-muted-foreground" />
                  {reverseTransfer.target_account_name}
                </div>
                <div className="mt-1 text-lg font-semibold tabular-nums">{money(reverseTransfer.amount)}</div>
              </div>
            ) : null}
            <label className="block space-y-1.5 text-sm"><span>{text.date}</span><Input required type="date" value={reverseTransferForm.effectiveOn} onChange={(event) => setReverseTransferForm((current) => ({ ...current, effectiveOn: event.target.value }))} /></label>
            <label className="block space-y-1.5 text-sm"><span>{text.reversalReason}</span><Input required maxLength={120} value={reverseTransferForm.reference} onChange={(event) => setReverseTransferForm((current) => ({ ...current, reference: event.target.value }))} /></label>
            <label className="block space-y-1.5 text-sm"><span>{text.note}</span><Input maxLength={2000} value={reverseTransferForm.note} onChange={(event) => setReverseTransferForm((current) => ({ ...current, note: event.target.value }))} /></label>
            <div className="flex justify-end gap-2"><Button type="button" variant="outline" onClick={closeReverseTransferDialog}>{text.cancel}</Button><Button type="submit" variant="destructive" disabled={reverseTransferBusy || !reverseTransferForm.reference.trim()}>{text.reverse}</Button></div>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={editAccount !== null} onOpenChange={(open) => { if (!open) closeEditDialog(); }}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader><DialogTitle><SectionHeading icon={SquarePen}>{text.editTitle}</SectionHeading></DialogTitle></DialogHeader>
          <form className="space-y-4" onSubmit={handleEdit}>
            {editError ? <ShellBanner tone="error">{editError}</ShellBanner> : null}
            <label className="block space-y-1.5 text-sm"><span>{text.name}</span><Input required maxLength={120} value={editForm.name} onChange={(event) => setEditForm((current) => ({ ...current, name: event.target.value }))} /></label>
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="block space-y-1.5 text-sm"><span>{text.type}</span><NativeComboboxSelect className={shellSelectClassName} value={editForm.accountType} onChange={(event) => setEditForm((current) => ({ ...current, accountType: event.target.value }))}><option value="bank">{text.bank}</option><option value="cash">{text.cash}</option><option value="card">{text.card}</option><option value="other">{text.other}</option></NativeComboboxSelect></label>
              <label className="block space-y-1.5 text-sm"><span>{text.iban}</span><Input maxLength={64} value={editForm.iban} onChange={(event) => setEditForm((current) => ({ ...current, iban: event.target.value }))} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.openingBalance}</span><Input required inputMode="decimal" value={editForm.openingBalance} onChange={(event) => setEditForm((current) => ({ ...current, openingBalance: event.target.value }))} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.openingDate}</span><Input required type="date" value={editForm.openingBalanceOn} onChange={(event) => setEditForm((current) => ({ ...current, openingBalanceOn: event.target.value }))} /></label>
            </div>
            {editForm.accountType === "card" ? <CardHolderField label={text.holder} none={text.noHolder} value={editForm.holderId} currentName={editAccount?.holder_user_id === editForm.holderId ? editAccount?.holder_name ?? null : null} onChange={(holderId) => setEditForm((current) => ({ ...current, holderId }))} /> : null}
            <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={editForm.isActive} disabled={editAccount?.is_default} onChange={(event) => setEditForm((current) => ({ ...current, isActive: event.target.checked }))} />{text.activeAccount}</label>
            <div className="flex justify-end gap-2"><Button type="button" variant="outline" onClick={closeEditDialog}>{text.cancel}</Button><Button type="submit" disabled={editBusy || !editForm.name.trim()}>{text.save}</Button></div>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={deleteAccount !== null} onOpenChange={(open) => { if (!open) closeDeleteDialog(); }}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader><DialogTitle><SectionHeading icon={Trash2}>{text.deleteTitle}</SectionHeading></DialogTitle><DialogDescription>{text.deleteDescription}</DialogDescription></DialogHeader>
          {deleteError ? <ShellBanner tone="error">{deleteError}</ShellBanner> : null}
          <p className="text-sm font-medium">{deleteAccount?.name}</p>
          <div className="flex justify-end gap-2"><Button type="button" variant="outline" onClick={closeDeleteDialog}>{text.cancel}</Button><Button type="button" variant="destructive" data-action="write" disabled={deleteBusy} onClick={() => void handleDelete()}>{text.delete}</Button></div>
        </DialogContent>
      </Dialog>

      <Dialog open={createOpen} onOpenChange={(open) => { if (!open) closeCreateDialog(); }}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader><DialogTitle><SectionHeading icon={ListPlus}>{text.createTitle}</SectionHeading></DialogTitle></DialogHeader>
          <form className="space-y-4" onSubmit={handleCreate}>
            {createError ? <ShellBanner tone="error">{createError}</ShellBanner> : null}
            <label className="block space-y-1.5 text-sm"><span>{text.name}</span><Input required maxLength={120} value={createForm.name} onChange={(event) => setCreateForm((current) => ({ ...current, name: event.target.value }))} /></label>
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="block space-y-1.5 text-sm"><span>{text.type}</span><NativeComboboxSelect className={shellSelectClassName} value={createForm.accountType} onChange={(event) => setCreateForm((current) => ({ ...current, accountType: event.target.value }))}><option value="bank">{text.bank}</option><option value="cash">{text.cash}</option><option value="card">{text.card}</option><option value="other">{text.other}</option></NativeComboboxSelect></label>
              <label className="block space-y-1.5 text-sm"><span>{text.iban}</span><Input maxLength={64} value={createForm.iban} onChange={(event) => setCreateForm((current) => ({ ...current, iban: event.target.value }))} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.openingBalance}</span><Input required inputMode="decimal" value={createForm.openingBalance} onChange={(event) => setCreateForm((current) => ({ ...current, openingBalance: event.target.value }))} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.openingDate}</span><Input required type="date" value={createForm.openingBalanceOn} onChange={(event) => setCreateForm((current) => ({ ...current, openingBalanceOn: event.target.value }))} /></label>
            </div>
            {createForm.accountType === "card" ? <CardHolderField label={text.holder} none={text.noHolder} value={createForm.holderId} currentName={null} onChange={(holderId) => setCreateForm((current) => ({ ...current, holderId }))} /> : null}
            <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={createForm.isDefault} onChange={(event) => setCreateForm((current) => ({ ...current, isDefault: event.target.checked }))} />{text.defaultAccount}</label>
            <div className="flex justify-end gap-2"><Button type="button" variant="outline" onClick={closeCreateDialog}>{text.cancel}</Button><Button type="submit" disabled={createBusy || !createForm.name.trim()}>{text.save}</Button></div>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={Boolean(adjustAccount)} onOpenChange={(open) => { if (!open) closeAdjustDialog(); }}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader><DialogTitle><SectionHeading icon={SlidersHorizontal}>{text.adjustmentTitle}</SectionHeading></DialogTitle><DialogDescription>{adjustAccount ? `${adjustAccount.name} · ${text.currentBalance}: ${money(adjustAccount.current_balance)}` : ""}</DialogDescription></DialogHeader>
          <form className="space-y-4" onSubmit={handleAdjustment}>
            {adjustError ? <ShellBanner tone="error">{adjustError}</ShellBanner> : null}
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="block space-y-1.5 text-sm"><span>{text.direction}</span><NativeComboboxSelect className={shellSelectClassName} value={adjustForm.direction} onChange={(event) => setAdjustForm((current) => ({ ...current, direction: event.target.value }))}><option value="inflow">{text.inflow}</option><option value="outflow">{text.outflow}</option></NativeComboboxSelect></label>
              <label className="block space-y-1.5 text-sm"><span>{text.amount}</span><Input required inputMode="decimal" aria-invalid={adjustCashBlocked || undefined} value={adjustForm.amount} onChange={(event) => setAdjustForm((current) => ({ ...current, amount: event.target.value }))} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.date}</span><Input required type="date" value={adjustForm.effectiveOn} onChange={(event) => setAdjustForm((current) => ({ ...current, effectiveOn: event.target.value }))} /></label>
              <label className="block space-y-1.5 text-sm"><span>{text.reason}</span><Input required maxLength={500} value={adjustForm.reason} onChange={(event) => setAdjustForm((current) => ({ ...current, reason: event.target.value }))} /></label>
            </div>
            {adjustCashBlocked ? (
              <p role="alert" className="text-sm text-rose-700 dark:text-rose-400">{text.cashCannotGoNegative}</p>
            ) : null}
            <label className="block space-y-1.5 text-sm"><span>{text.note}</span><Input maxLength={2000} value={adjustForm.note} onChange={(event) => setAdjustForm((current) => ({ ...current, note: event.target.value }))} /></label>
            <div className="flex justify-end gap-2"><Button type="button" variant="outline" onClick={closeAdjustDialog}>{text.cancel}</Button><Button type="submit" disabled={adjustBusy || !(adjustAmount > 0) || !adjustForm.reason.trim() || adjustCashBlocked}>{text.save}</Button></div>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={Boolean(reverseAdjustment)} onOpenChange={(open) => { if (!open) closeReverseAdjustmentDialog(); }}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader><DialogTitle><SectionHeading icon={Undo2}>{text.reversalTitle}</SectionHeading></DialogTitle><DialogDescription>{reverseAdjustment ? `${reverseAdjustment.account_name} · ${money(reverseAdjustment.amount)}` : ""}</DialogDescription></DialogHeader>
          <form className="space-y-4" onSubmit={handleReverse}>
            {reverseError ? <ShellBanner tone="error">{reverseError}</ShellBanner> : null}
            <label className="block space-y-1.5 text-sm"><span>{text.date}</span><Input required type="date" value={reverseForm.effectiveOn} onChange={(event) => setReverseForm((current) => ({ ...current, effectiveOn: event.target.value }))} /></label>
            <label className="block space-y-1.5 text-sm"><span>{text.reversalReason}</span><Input required maxLength={500} value={reverseForm.reason} onChange={(event) => setReverseForm((current) => ({ ...current, reason: event.target.value }))} /></label>
            <div className="flex justify-end gap-2"><Button type="button" variant="outline" onClick={closeReverseAdjustmentDialog}>{text.cancel}</Button><Button type="submit" variant="destructive" disabled={reverseBusy || !reverseForm.reason.trim()}>{text.reverse}</Button></div>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}
