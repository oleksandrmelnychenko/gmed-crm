import {
  Suspense,
  createContext,
  lazy,
  useCallback,
  useContext,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  ArrowLeftRight,
  BriefcaseBusiness,
  Building2,
  Eye,
  Landmark,
  LoaderCircle,
  ReceiptText,
  Search,
  UsersRound,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Input } from "@/components/ui/input";
import { StaffLink } from "@/components/staff-link";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  Banner as ShellBanner,
  PageHeader,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { pluralWord } from "@/lib/i18n/plural";
import { hasCapability } from "@/lib/permissions";
import { formatMoneyAmount } from "@/lib/money";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { cn } from "@/lib/utils";
import { fetchDocumentBlob, openDocumentPreview } from "@/pages/documents/data/document-api";

import { IssuerTaxRegistrationBanner } from "@/components/issuer-tax-registration-banner";

import { runAsyncAction } from "./async-action";
import { localizeCompanyFinanceError } from "./errors";
import { useFinanceAutoRefresh } from "./use-finance-auto-refresh";
import { cashMovementIsInflow, describeCashMovement, filterCounterpartyBalances, filterPatientPositions, filterProviderDocuments, filterProviderPositions, providerDisplayName, providerGroupKey, type PatientSideFilter, type ProviderSettlementFilter } from "./table-model";
import {
  assignAccountingEntryFinancialAccount,
  fetchCompanyConciergeExpenseQueue,
  fetchCompanyFinancialAccounts,
  fetchCompanyFinancialPosition,
} from "./data";
import type {
  CompanyFinancialAccount,
  CompanyFinancialAccountsPayload,
  CompanyFinancialFilters,
  CompanyFinancialPosition,
  CompanyCashMovement,
  CompanyCounterpartyBalance,
  CompanyPatientPosition,
  CompanyProviderLiability,
  CompanyProviderPosition,
} from "./types";

const LazyCompanyAccountsWorkspace = lazy(async () => {
  const mod = await import("./accounts-workspace");
  return { default: mod.CompanyAccountsWorkspace };
});

const LazyConciergeAdvancesPanel = lazy(async () => {
  const mod = await import("./concierge-advances-panel");
  return { default: mod.ConciergeAdvancesPanel };
});
const LazyConciergePayoutsPanel = lazy(async () => {
  const mod = await import("./concierge-payouts-panel");
  return { default: mod.ConciergePayoutsPanel };
});
const LazyConciergeExpenseReviewPanel = lazy(async () => {
  const mod = await import("./concierge-expense-review-panel");
  return { default: mod.ConciergeExpenseReviewPanel };
});

const LazyProviderSettlementDialog = lazy(async () => {
  const mod = await import("./provider-settlement-dialog");
  return { default: mod.ProviderSettlementDialog };
});

const LazyProviderStatementDialog = lazy(async () => {
  const mod = await import("./provider-statement-dialog");
  return { default: mod.ProviderStatementDialog };
});

type ProviderView = "providers" | "documents";

const today = appDateKey();
const initialFilters: CompanyFinancialFilters = {
  from: `${today.slice(0, 4)}-01-01`,
  to: today,
  currency: "",
  movement: "all",
  search: "",
};

const RECONCILIATION_BALANCE_WORDS = {
  ru: ["пациентский баланс", "пациентских баланса", "пациентских балансов"],
  de: ["Patientensaldo muss abgestimmt werden", "Patientensalden müssen abgestimmt werden"],
} as const;

const textByLanguage = {
  ru: {
    title: "Баланс компании",
    subtitle: "Финансовая позиция, обязательства и движение средств компании",
    searchLabel: "Поиск",
    from: "Денежные операции с",
    to: "по",
    currency: "Валюта",
    movement: "Движение",
    allMovements: "Все движения",
    inflow: "Поступления",
    outflow: "Выплаты",
    search: "Поиск по документу, пациенту или описанию",
    patientReceivables: "Долг пациентов",
    payerReceivables: "Долг плательщиков",
    patientCredits: "Переплаты пациентов",
    payerCredits: "Переплаты плательщиков",
    counterpartyReceivables: "Долг контрагентов",
    counterpartyCredits: "Переплаты контрагентов",
    providerPayables: "Долг поставщикам",
    providerInReview: "Счета на проверке",
    expectedCosts: "Ожидаемые расходы",
    calculatedPosition: "Расчетная позиция",
    confirmedPosition: "Подтвержденная позиция",
    cashInflow: "Поступило за период",
    cashOutflow: "Выплачено за период",
    netCashFlow: "Денежный поток",
    actualCashBalance: "Фактический остаток",
    reconciliationRequired: "Требуется сверка",
    reconciliationMessage: (count: number, amount: ReactNode) => (
      <>
        {`Нужно сверить ${count} ${pluralWord("ru", count, RECONCILIATION_BALANCE_WORDS)}. Нераспределенные расходы: `}
        {amount}.
      </>
    ),
    patients: "Пациенты",
    counterparties: "Контрагенты",
    counterparty: "Контрагент",
    overdueDue: "Просрочено",
    counterpartyKinds: { provider: "Клиника / поставщик", provider_doctor: "Врач", payer_patient: "Пациент", relation: "Близкий пациента", contact: "Контакт" } as Record<string, string>,
    providers: "Поставщики",
    cash: "Движение денег",
    financialAccounts: "Счета GMED",
    conciergeExpenses: "Расходы Concierge",
    financialAccount: "Счет GMED",
    unassignedAccount: "Не распределено",
    assignmentFailed: "Не удалось изменить счет денежной операции.",
    all: "Все",
    debit: "Долг",
    credit: "Переплата",
    settledPatient: "Без долга",
    reconciliation: "Сверка",
    patient: "Пациент",
    invoicesDue: "По счетам",
    payerDue: "Платит плательщик",
    externalReceivable: "Расходы GMED",
    adjustments: "Корректировки",
    advances: "Авансы",
    overpayments: "Переплаты",
    balance: "Сальдо",
    status: "Статус",
    document: "Документ",
    openInvoice: "Открыть счет",
    openProviderInvoice: "Открыть счет поставщика",
    openOriginal: "Открыть оригинал документа",
    previewOriginal: "Просмотр документа",
    documentOpenError: "Не удалось открыть оригинал документа. Повторите попытку.",
    documentPopupBlocked: "Разрешите открытие новой вкладки, чтобы посмотреть документ.",
    provider: "Поставщик",
    order: "Заказ",
    dueDate: "Срок оплаты",
    amount: "Сумма",
    payable: "К оплате",
    inReview: "На проверке",
    overdue: "Просрочен",
    expected: "Ожидается",
    partiallyPaid: "Частично оплачено",
    settledProvider: "Оплачено",
    openProviderPayments: "Открытые",
    providerSettlements: "Расчеты",
    recordPayment: "Записать оплату",
    noOrder: "Без заказа",
    byProviders: "По поставщикам",
    providerDocuments: "Документы",
    allProviders: "Все поставщики",
    providerNotAssigned: "Поставщик не указан",
    invoiceCount: "Счетов",
    openDocuments: "Открытых счетов",
    partialDocuments: "Частично оплаченных",
    settledDocuments: "Оплаченных счетов",
    latestPayment: "Последняя выплата",
    providerStatement: "Взаиморасчеты",
    originalAmount: "Сумма счета",
    companyPaid: "Выплачено компанией",
    remainingAmount: "Осталось выплатить",
    date: "Дата",
    operation: "Операция",
    net: "Нетто",
    vat: "НДС",
    gross: "Брутто",
    noRows: "Нет данных для выбранных фильтров",
    loading: "Загрузка финансовой позиции…",
    inactive: "Неактивен",
    calculated: "Расчетное",
    confirmed: "Подтверждено",
    shown: (shown: number, total: number) => `Показано ${shown} из ${total}`,
    openAdvanceRequests: (amount: ReactNode) => <>Запрошенные авансы (не оплачены, в долг не входят): {amount}.</>,
    nonCashOffsets: (amount: ReactNode) => (
      <>Зачёты переплат между счетами за период: {amount} — без движения денег, в поступления и выплаты не входят.</>
    ),
    loadFailed: "Не удалось загрузить финансовую позицию. Обновите страницу.",
  },
  de: {
    title: "Unternehmenssaldo",
    subtitle: "Finanzposition, Verbindlichkeiten und Geldbewegungen des Unternehmens",
    searchLabel: "Suche",
    from: "Geldbewegungen von",
    to: "bis",
    currency: "Währung",
    movement: "Bewegung",
    allMovements: "Alle Bewegungen",
    inflow: "Einzahlungen",
    outflow: "Auszahlungen",
    search: "Dokument, Patient oder Beschreibung suchen",
    patientReceivables: "Patientenforderungen",
    payerReceivables: "Forderungen an Zahler",
    patientCredits: "Patientenguthaben",
    payerCredits: "Zahlerguthaben",
    counterpartyReceivables: "Forderungen an Geschäftspartner",
    counterpartyCredits: "Guthaben von Geschäftspartnern",
    providerPayables: "Verbindlichkeiten",
    providerInReview: "Rechnungen zu prüfen",
    expectedCosts: "Erwartete Kosten",
    calculatedPosition: "Berechnete Position",
    confirmedPosition: "Bestätigte Position",
    cashInflow: "Einzahlungen im Zeitraum",
    cashOutflow: "Auszahlungen im Zeitraum",
    netCashFlow: "Cashflow",
    actualCashBalance: "Tatsächlicher Kontostand",
    reconciliationRequired: "Abstimmung erforderlich",
    reconciliationMessage: (count: number, amount: ReactNode) => (
      <>
        {`${count} ${pluralWord("de", count, RECONCILIATION_BALANCE_WORDS)}. Nicht zugeordnete Kosten: `}
        {amount}.
      </>
    ),
    patients: "Patienten",
    counterparties: "Geschäftspartner",
    counterparty: "Geschäftspartner",
    overdueDue: "Überfällig",
    counterpartyKinds: { provider: "Klinik / Leistungserbringer", provider_doctor: "Arzt", payer_patient: "Patient", relation: "Angehöriger", contact: "Kontakt" } as Record<string, string>,
    providers: "Leistungserbringer",
    cash: "Geldbewegungen",
    financialAccounts: "GMED-Konten",
    conciergeExpenses: "Concierge-Auslagen",
    financialAccount: "GMED-Konto",
    unassignedAccount: "Nicht zugeordnet",
    assignmentFailed: "Das Konto der Geldbewegung konnte nicht geändert werden.",
    all: "Alle",
    debit: "Forderung",
    credit: "Guthaben",
    settledPatient: "Ausgeglichen",
    reconciliation: "Abstimmung",
    patient: "Patient",
    invoicesDue: "Rechnungen offen",
    payerDue: "Zahlt ein Zahler",
    externalReceivable: "GMED-Auslagen",
    adjustments: "Korrekturen",
    advances: "Vorauszahlungen",
    overpayments: "Überzahlungen",
    balance: "Saldo",
    status: "Status",
    document: "Beleg",
    openInvoice: "Rechnung öffnen",
    openProviderInvoice: "Lieferantenrechnung öffnen",
    openOriginal: "Originaldokument öffnen",
    previewOriginal: "Dokument ansehen",
    documentOpenError: "Das Originaldokument konnte nicht geöffnet werden. Bitte erneut versuchen.",
    documentPopupBlocked: "Bitte das Öffnen eines neuen Tabs erlauben, um das Dokument anzusehen.",
    provider: "Leistungserbringer",
    order: "Auftrag",
    dueDate: "Fällig am",
    amount: "Betrag",
    payable: "Zu zahlen",
    inReview: "Zu prüfen",
    overdue: "Überfällig",
    expected: "Erwartet",
    partiallyPaid: "Teilweise bezahlt",
    settledProvider: "Bezahlt",
    openProviderPayments: "Offen",
    providerSettlements: "Abrechnung",
    recordPayment: "Zahlung erfassen",
    noOrder: "Ohne Auftrag",
    byProviders: "Nach Leistungserbringer",
    providerDocuments: "Belege",
    allProviders: "Alle Leistungserbringer",
    providerNotAssigned: "Leistungserbringer nicht angegeben",
    invoiceCount: "Rechnungen",
    openDocuments: "Offene Rechnungen",
    partialDocuments: "Teilweise bezahlte Rechnungen",
    settledDocuments: "Bezahlte Rechnungen",
    latestPayment: "Letzte Auszahlung",
    providerStatement: "Kontenabstimmung",
    originalAmount: "Rechnungsbetrag",
    companyPaid: "Vom Unternehmen bezahlt",
    remainingAmount: "Noch zu zahlen",
    date: "Datum",
    operation: "Vorgang",
    net: "Netto",
    vat: "MwSt.",
    gross: "Brutto",
    noRows: "Keine Daten für die gewählten Filter",
    loading: "Finanzposition wird geladen…",
    inactive: "Inaktiv",
    calculated: "Berechnet",
    confirmed: "Bestätigt",
    shown: (shown: number, total: number) => `${shown} von ${total} angezeigt`,
    openAdvanceRequests: (amount: ReactNode) => <>Angeforderte Anzahlungen (unbezahlt, nicht in den Forderungen): {amount}.</>,
    nonCashOffsets: (amount: ReactNode) => (
      <>Umbuchungen von Überzahlungen zwischen Rechnungen im Zeitraum: {amount} – ohne Geldbewegung, nicht in Ein- und Auszahlungen.</>
    ),
    loadFailed: "Die Finanzposition konnte nicht geladen werden. Bitte Seite neu laden.",
  },
} as const;

function parseAmount(value: string | null | undefined) {
  const parsed = Number(value ?? 0);
  return Number.isFinite(parsed) ? parsed : 0;
}

function formatMoney(value: string | null | undefined, currency: string, _locale: string) {
  void _locale;
  return formatMoneyAmount(parseAmount(value), currency);
}

function formatDate(value: string | null) {
  if (!value) return "—";
  return formatAppDate(value) || value;
}

function SummaryCard(props: {
  label: string;
  value: string;
  tone?: "default" | "positive" | "negative" | "warning" | "info";
}) {
  const { label, value } = props;
  const tone = props.tone ?? "default";
  return (
    <div className="min-w-0">
      <p className="text-xs leading-4 text-muted-foreground" title={label}>{label}</p>
      <p
        className={cn(
          "mt-0.5 break-words font-mono text-sm font-semibold tabular-nums",
          tone === "positive" && "text-emerald-700 dark:text-emerald-400",
          tone === "negative" && "text-rose-700 dark:text-rose-400",
          tone === "warning" && "text-amber-700 dark:text-amber-400",
          tone === "info" && "text-sky-700 dark:text-sky-400",
        )}
        title={value}
      >
        {value}
      </p>
    </div>
  );
}

type ProviderDocumentCellContextValue = {
  openingDocumentId: string | null;
  onOpenDocument: (documentId: string) => void;
};

const ProviderDocumentCellContext = createContext<ProviderDocumentCellContextValue>({
  openingDocumentId: null,
  onOpenDocument: () => undefined,
});

function ProviderDocumentCell({
  row,
  openOriginalLabel,
  previewOriginalLabel,
}: {
  row: CompanyProviderLiability;
  openOriginalLabel: string;
  previewOriginalLabel: string;
}) {
  const { openingDocumentId, onOpenDocument } = useContext(ProviderDocumentCellContext);
  if (!row.source_document_id) {
    return (
      <div className="truncate font-medium" title={row.external_invoice_number}>
        {row.external_invoice_number}
      </div>
    );
  }
  const sourceDocumentId = row.source_document_id;
  const isOpening = openingDocumentId === sourceDocumentId;
  return (
    <div className="flex min-w-0 max-w-full items-center gap-1">
      <button
        type="button"
        className="min-w-0 truncate rounded text-left font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
        title={`${openOriginalLabel}: ${row.source_document_name || row.external_invoice_number}`}
        aria-label={`${openOriginalLabel}: ${row.external_invoice_number}`}
        aria-busy={isOpening}
        disabled={Boolean(openingDocumentId)}
        onKeyDown={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()}
        onClick={(event) => { event.stopPropagation(); onOpenDocument(sourceDocumentId); }}
      >
        {row.external_invoice_number}
      </button>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        title={previewOriginalLabel}
        aria-label={`${previewOriginalLabel}: ${row.external_invoice_number}`}
        data-document-preview-id={sourceDocumentId}
        aria-busy={isOpening}
        disabled={Boolean(openingDocumentId)}
        onKeyDown={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()}
        onClick={(event) => { event.stopPropagation(); onOpenDocument(sourceDocumentId); }}
      >
        {isOpening ? <LoaderCircle aria-hidden className="size-4 animate-spin" /> : <Eye aria-hidden className="size-4" />}
      </Button>
    </div>
  );
}

type CashAccountCellContextValue = {
  accounts: readonly CompanyFinancialAccount[];
  assignmentBusyId: string;
  readOnly: boolean;
  onAssign: (entryId: string, financialAccountId: string) => void;
};

const EMPTY_ACCOUNTS: readonly CompanyFinancialAccount[] = [];

const CashAccountCellContext = createContext<CashAccountCellContextValue>({
  accounts: EMPTY_ACCOUNTS,
  assignmentBusyId: "",
  readOnly: true,
  onAssign: () => undefined,
});

function CashMovementAccountCell({
  row,
  financialAccountLabel,
  unassignedAccountLabel,
  inactiveLabel,
}: {
  row: CompanyCashMovement;
  financialAccountLabel: string;
  unassignedAccountLabel: string;
  inactiveLabel: string;
}) {
  const { accounts, assignmentBusyId, readOnly, onAssign } = useContext(CashAccountCellContext);
  return (
    <div className="min-w-0" onClick={(event) => event.stopPropagation()}>
      <NativeComboboxSelect
        className={cn(shellSelectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:min-w-44 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
        value={row.financial_account_id ?? ""}
        disabled={readOnly || assignmentBusyId === row.id}
        aria-label={financialAccountLabel}
        onChange={(event) => onAssign(row.id, event.target.value)}
      >
        <option value="" disabled>{unassignedAccountLabel}</option>
        {accounts.map((account) => (
          <option key={account.id} value={account.id} disabled={!account.is_active}>
            {account.name}{account.is_active ? "" : ` · ${inactiveLabel}`}
          </option>
        ))}
      </NativeComboboxSelect>
    </div>
  );
}

function isStandalonePwa(): boolean {
  return (
    (typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(display-mode: standalone)").matches) ||
    Boolean(
      typeof window !== "undefined" &&
        (window.navigator as Navigator & { standalone?: boolean }).standalone,
    )
  );
}

async function downloadProviderDocument(documentId: string) {
  const { blob, filename } = await fetchDocumentBlob(documentId, true);
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename || `document-${documentId.slice(0, 8)}.pdf`;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

function CompanyFinancePageContent({ readOnly }: { readOnly: boolean }) {
  const { lang } = useLang();
  const text = textByLanguage[lang];
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const [filters, setFilters] = useState<CompanyFinancialFilters>(initialFilters);
  const [activeTab, setActiveTab] = useState(
    () => {
      const params = new URL(window.location.href).searchParams;
      if (params.has("provider_invoice") || params.has("provider")) return "providers";
      const requestedTab = params.get("tab");
      return ["patients", "counterparties", "providers", "concierge-expenses", "accounts", "cash"].includes(
        requestedTab ?? "",
      )
        ? requestedTab!
        : "patients";
    },
  );
  const [requestedExpenseId] = useState(
    () => new URL(window.location.href).searchParams.get("expense"),
  );
  const [patientSide, setPatientSide] = useState<PatientSideFilter>("all");
  const [counterpartySide, setCounterpartySide] = useState<"all" | "debit" | "credit">("all");
  const [providerFilter, setProviderFilter] = useState<ProviderSettlementFilter>("open");
  const [providerView, setProviderView] = useState<ProviderView>("providers");
  const [selectedProviderId, setSelectedProviderId] = useState<string | null>(null);
  const [selectedProviderLiability, setSelectedProviderLiability] =
    useState<CompanyProviderLiability | null>(null);
  const [statementProvider, setStatementProvider] =
    useState<CompanyProviderPosition | null>(null);
  const [position, setPosition] = useState<CompanyFinancialPosition | null>(null);
  const [accounts, setAccounts] = useState<CompanyFinancialAccountsPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [assignmentError, setAssignmentError] = useState<string | null>(null);
  const [documentError, setDocumentError] = useState<string | null>(null);
  const [openingDocumentId, setOpeningDocumentId] = useState<string | null>(null);
  const documentPreviewBusy = useRef(false);
  const [assignmentBusyId, setAssignmentBusyId] = useState("");
  const [reloadToken, setReloadToken] = useState(0);
  const [conciergeExpensePendingCount, setConciergeExpensePendingCount] = useState(0);

  useFinanceAutoRefresh(() => {
    setReloadToken((current) => current + 1);
  }, loading);

  useEffect(() => {
    if (activeTab === "concierge-expenses") return;
    let active = true;
    fetchCompanyConciergeExpenseQueue(true)
      .then((queue) => {
        if (active) {
          setConciergeExpensePendingCount(queue.rows.filter((row) => row.status === "pending_review").length);
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [activeTab, reloadToken]);

  const langRef = useRef(lang);
  const loadFailedRef = useRef(text.loadFailed);
  const consumedProviderInvoiceRef = useRef(false);
  const consumedProviderRef = useRef(false);
  useEffect(() => {
    langRef.current = lang;
    loadFailedRef.current = text.loadFailed;
  }, [lang, text.loadFailed]);

  useEffect(() => {
    let active = true;
    const timer = window.setTimeout(() => {
      setLoading(true);
      void Promise.all([
        fetchCompanyFinancialPosition(filters, true),
        fetchCompanyFinancialAccounts(filters.currency, true),
      ])
        .then(([result, accountResult]) => {
          if (!active) return;
          setError(null);
          setPosition(result);
          setAccounts(accountResult);
          if (!filters.currency && result.currency) {
            setFilters((current) => ({ ...current, currency: result.currency }));
          }
          const url = new URL(window.location.href);
          let urlChanged = false;
          if (!consumedProviderInvoiceRef.current) {
            const requestedId = url.searchParams.get("provider_invoice");
            if (requestedId) {
              consumedProviderInvoiceRef.current = true;
              const requested = result.provider_liabilities.find((item) => item.id === requestedId);
              url.searchParams.delete("provider_invoice");
              urlChanged = true;
              if (requested) {
                setActiveTab("providers");
                setProviderView("documents");
                setSelectedProviderId(providerGroupKey(requested));
                setProviderFilter("all");
                setSelectedProviderLiability(requested);
              }
            }
          }
          if (!consumedProviderRef.current) {
            const requestedProviderId = url.searchParams.get("provider");
            if (requestedProviderId) {
              consumedProviderRef.current = true;
              const shouldOpenStatement = url.searchParams.get("statement") === "1";
              const requestedProvider = result.provider_positions.find(
                (item) => item.provider_id === requestedProviderId,
              );
              url.searchParams.delete("provider");
              url.searchParams.delete("statement");
              urlChanged = true;
              setActiveTab("providers");
              setProviderView("providers");
              setSelectedProviderId(requestedProviderId);
              if (shouldOpenStatement && requestedProvider) {
                setStatementProvider(requestedProvider);
              }
            }
          }
          if (urlChanged) {
            window.history.replaceState(
              window.history.state,
              "",
              `${url.pathname}${url.search}${url.hash}`,
            );
          }
        })
        .catch((requestError: unknown) => {
          if (!active) return;
          setError(localizeCompanyFinanceError(requestError, langRef.current, loadFailedRef.current, filters.currency || "EUR"));
        })
        .finally(() => {
          if (active) setLoading(false);
        });
    }, filters.search ? 250 : 0);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [filters, reloadToken]);

  const currency = position?.currency || filters.currency || "EUR";
  const deferredSearch = useDeferredValue(filters.search);

  function handleActiveTabChange(value: string) {
    setActiveTab(value);
    const url = new URL(window.location.href);
    url.searchParams.set("tab", value);
    if (value !== "concierge-expenses") url.searchParams.delete("expense");
    window.history.replaceState(
      window.history.state,
      "",
      `${url.pathname}${url.search}${url.hash}`,
    );
  }

  const money = useCallback(
    (value: string | null | undefined) => formatMoney(value, currency, locale),
    [currency, locale],
  );
  const signedMoney = useCallback(
    (value: string | null | undefined) => {
      const amount = parseAmount(value);
      return amount < 0 ? `− ${formatMoneyAmount(-amount, currency)}` : formatMoney(value, currency, locale);
    },
    [currency, locale],
  );
  const patientRows = useMemo(
    () => filterPatientPositions(position?.patient_positions ?? [], patientSide, deferredSearch),
    [patientSide, position?.patient_positions, deferredSearch],
  );
  const counterpartyBalances = position?.counterparty_balances ?? [];
  const counterpartyRows = useMemo(
    () => filterCounterpartyBalances(position?.counterparty_balances ?? [], counterpartySide, deferredSearch),
    [counterpartySide, position?.counterparty_balances, deferredSearch],
  );
  const providerRows = useMemo(
    () => filterProviderDocuments(position?.provider_liabilities ?? [], providerFilter, selectedProviderId, deferredSearch),
    [position?.provider_liabilities, providerFilter, selectedProviderId, deferredSearch],
  );
  const providerPositionRows = useMemo(
    () => filterProviderPositions(position?.provider_positions ?? [], position?.provider_liabilities ?? [], providerFilter, selectedProviderId, deferredSearch),
    [position?.provider_positions, position?.provider_liabilities, providerFilter, selectedProviderId, deferredSearch],
  );
  const providerLiabilitiesById = useMemo(
    () => new Map((position?.provider_liabilities ?? []).map((item) => [item.id, item] as const)),
    [position?.provider_liabilities],
  );
  const selectedProviderName = selectedProviderId === null
    ? null
    : position?.provider_positions.find((row) => providerGroupKey(row) === selectedProviderId)?.provider_name?.trim()
        || position?.provider_liabilities.find((row) => providerGroupKey(row) === selectedProviderId)?.provider_name?.trim()
        || text.providerNotAssigned;
  const selectedProviderDocumentCount = selectedProviderId === null
    ? position?.provider_liabilities.length ?? 0
    : (position?.provider_liabilities ?? []).filter((row) => (
      providerGroupKey(row) === selectedProviderId
    )).length;

  const summary = position?.summary;
  const netCashFlow = parseAmount(summary?.net_cash_flow);
  const calculatedNet = parseAmount(summary?.calculated_net_position);
  const actualCashBalance = (accounts?.items ?? [])
    .reduce((sum, account) => sum + parseAmount(account.current_balance), 0);

  const patientColumns = useMemo<ColumnDef<CompanyPatientPosition>[]>(() => [
    {
      id: "patient",
      label: text.patient,
      accessor: (row) => `${row.patient_name} ${row.patient_pid}`,
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      pinned: "left",
      width: 260,
      render: (row) => (
        <div className="min-w-0">
          <StaffLink className="truncate font-medium text-foreground hover:text-primary hover:underline" to={`/patients/${row.patient_id}?tab=invoices`}>
            {row.patient_name || row.patient_pid}
          </StaffLink>
          {!row.is_active ? (
            <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-muted-foreground">
              <Badge variant="outline" className="rounded-full text-[10px]">{text.inactive}</Badge>
            </div>
          ) : null}
        </div>
      ),
    },
    { id: "invoice_due", label: text.invoicesDue, accessor: (row) => parseAmount(row.invoice_due), filterType: "number", sortable: true, width: 145, render: (row) => <span className="money">{money(row.invoice_due)}</span> },
    { id: "payer_due", label: text.payerDue, accessor: (row) => parseAmount(row.payer_due ?? "0"), filterType: "number", sortable: true, width: 170, render: (row) => parseAmount(row.payer_due ?? "0") > 0 ? <span title={row.payer_names ?? undefined}><span className="money">{money(row.payer_due ?? "0")}</span>{row.payer_names ? <span className="block truncate text-[10px] text-muted-foreground">{row.payer_names}</span> : null}</span> : <span className="money">{money("0")}</span> },
    { id: "external_receivable", label: text.externalReceivable, accessor: (row) => parseAmount(row.external_receivable), filterType: "number", sortable: true, width: 150, render: (row) => <span className="money">{money(row.external_receivable)}</span> },
    { id: "manual_balance", label: text.adjustments, accessor: (row) => parseAmount(row.manual_balance), filterType: "number", sortable: true, width: 140, render: (row) => <span className="money">{signedMoney(row.manual_balance)}</span> },
    { id: "prepayment", label: text.advances, accessor: (row) => parseAmount(row.available_prepayment), filterType: "number", sortable: true, width: 140, render: (row) => parseAmount(row.available_prepayment) > 0 ? <span className="money text-sky-700 dark:text-sky-400">− {money(row.available_prepayment)}</span> : <span className="money">{money("0")}</span> },
    { id: "overpayment", label: text.overpayments, accessor: (row) => parseAmount(row.invoice_cash_credit), filterType: "number", sortable: true, width: 140, render: (row) => parseAmount(row.invoice_cash_credit) > 0 ? <span className="money text-sky-700 dark:text-sky-400">− {money(row.invoice_cash_credit)}</span> : <span className="money">{money("0")}</span> },
    {
      id: "balance",
      label: text.balance,
      accessor: (row) => parseAmount(row.calculated_balance),
      filterType: "number",
      sortable: true,
      width: 150,
      render: (row) => (
        <span className={cn("money font-semibold", row.balance_side === "debit" && "text-rose-700 dark:text-rose-400", row.balance_side === "credit" && "text-sky-700 dark:text-sky-400")}>
          {signedMoney(row.calculated_balance)}
        </span>
      ),
    },
    {
      id: "status",
      label: text.status,
      accessor: (row) => [row.balance_side, ...(row.reconciliation_required ? ["reconciliation"] : [])],
      filterType: "tag_array",
      filterOptions: [
        { value: "debit", label: text.debit },
        { value: "credit", label: text.credit },
        { value: "settled", label: text.settledPatient },
        { value: "reconciliation", label: text.reconciliation },
      ],
      sortable: true,
      width: 200,
      cellClassName: "whitespace-normal",
      render: (row) => (
        <div className="flex flex-wrap items-center gap-1">
          <Badge variant="outline" className={cn(
            "text-[10px]",
            row.balance_side === "debit" && "border-rose-200 bg-rose-50 text-rose-700 dark:border-rose-500/30 dark:bg-rose-500/10 dark:text-rose-400",
            row.balance_side === "credit" && "border-sky-200 bg-sky-50 text-sky-700 dark:border-sky-500/30 dark:bg-sky-500/10 dark:text-sky-400",
            row.balance_side === "settled" && "bg-muted/40 text-muted-foreground",
          )}>
            {row.balance_side === "debit" ? text.debit : row.balance_side === "credit" ? text.credit : text.settledPatient}
          </Badge>
          {row.reconciliation_required ? <Badge variant="outline" className="border-amber-200 bg-amber-50 text-[10px] text-amber-700 dark:border-amber-500/30 dark:bg-amber-500/10 dark:text-amber-400">{text.reconciliation}</Badge> : null}
        </div>
      ),
    },
  ], [money, signedMoney, text]);

  const counterpartyColumns = useMemo<ColumnDef<CompanyCounterpartyBalance>[]>(() => [
    {
      id: "counterparty",
      label: text.counterparty,
      accessor: (row) => row.recipient_name ?? "",
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      pinned: "left",
      width: 260,
      render: (row) => (
        <div className="min-w-0">
          <div className="truncate font-medium text-foreground">{row.recipient_name?.trim() || "—"}</div>
          {row.recipient_kind && text.counterpartyKinds[row.recipient_kind] ? (
            <div className="mt-0.5 truncate text-[10px] text-muted-foreground">{text.counterpartyKinds[row.recipient_kind]}</div>
          ) : null}
        </div>
      ),
    },
    { id: "invoice_due", label: text.invoicesDue, accessor: (row) => parseAmount(row.invoice_due), filterType: "number", sortable: true, width: 145, render: (row) => <span className="money">{money(row.invoice_due)}</span> },
    { id: "overdue_due", label: text.overdueDue, accessor: (row) => parseAmount(row.overdue_due), filterType: "number", sortable: true, width: 140, render: (row) => parseAmount(row.overdue_due) > 0 ? <span className="money text-rose-700 dark:text-rose-400">{money(row.overdue_due)}</span> : <span className="money">{money("0")}</span> },
    { id: "overpayment", label: text.overpayments, accessor: (row) => parseAmount(row.invoice_cash_credit), filterType: "number", sortable: true, width: 140, render: (row) => parseAmount(row.invoice_cash_credit) > 0 ? <span className="money text-sky-700 dark:text-sky-400">− {money(row.invoice_cash_credit)}</span> : <span className="money">{money("0")}</span> },
    {
      id: "balance",
      label: text.balance,
      accessor: (row) => parseAmount(row.calculated_balance),
      filterType: "number",
      sortable: true,
      width: 150,
      render: (row) => (
        <span className={cn("money font-semibold", row.balance_side === "debit" && "text-rose-700 dark:text-rose-400", row.balance_side === "credit" && "text-sky-700 dark:text-sky-400")}>
          {signedMoney(row.calculated_balance)}
        </span>
      ),
    },
    { id: "invoice_count", label: text.invoiceCount, accessor: (row) => row.released_invoice_count, filterType: "number", sortable: true, width: 100, render: (row) => row.released_invoice_count },
  ], [money, signedMoney, text]);

  const providerPositionColumns = useMemo<ColumnDef<CompanyProviderPosition>[]>(() => [
    {
      id: "provider",
      label: text.provider,
      accessor: (row) => providerDisplayName(row, text.providerNotAssigned),
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      pinned: "left",
      width: 260,
      render: (row) => row.provider_id ? (
        <StaffLink className="font-medium hover:text-primary hover:underline" to={`/providers/${row.provider_id}`} onClick={(event) => event.stopPropagation()}>
          {providerDisplayName(row, text.providerNotAssigned)}
        </StaffLink>
      ) : <span className="font-medium">{providerDisplayName(row, text.providerNotAssigned)}</span>,
    },
    { id: "invoice_count", label: text.invoiceCount, accessor: (row) => row.invoice_count, filterType: "number", sortable: true, width: 110 },
    { id: "invoice_total", label: text.originalAmount, accessor: (row) => parseAmount(row.invoice_total_gross), filterType: "number", sortable: true, width: 160, render: (row) => <span className="money">{money(row.invoice_total_gross)}</span> },
    { id: "company_paid", label: text.companyPaid, accessor: (row) => parseAmount(row.company_paid_gross), filterType: "number", sortable: true, width: 180, render: (row) => <span className="money text-emerald-700 dark:text-emerald-400">{money(row.company_paid_gross)}</span> },
    { id: "remaining", label: text.remainingAmount, accessor: (row) => parseAmount(row.payable_remaining_gross), filterType: "number", sortable: true, width: 170, render: (row) => <span className={cn("money font-semibold", parseAmount(row.payable_remaining_gross) > 0 ? "text-rose-700 dark:text-rose-400" : "text-emerald-700 dark:text-emerald-400")}>{money(row.payable_remaining_gross)}</span> },
    { id: "in_review", label: text.inReview, accessor: (row) => parseAmount(row.in_review_remaining_gross ?? "0"), filterType: "number", sortable: true, width: 150, render: (row) => <span className="money">{money(row.in_review_remaining_gross ?? "0")}</span> },
    { id: "expected", label: text.expectedCosts, accessor: (row) => parseAmount(row.expected_remaining_gross), filterType: "number", sortable: true, width: 160, render: (row) => <span className="money">{money(row.expected_remaining_gross)}</span> },
    { id: "open_count", label: text.openDocuments, accessor: (row) => row.open_invoice_count, filterType: "number", sortable: true, width: 150 },
    { id: "partial_count", label: text.partialDocuments, accessor: (row) => row.partial_invoice_count, filterType: "number", sortable: true, width: 190 },
    { id: "settled_count", label: text.settledDocuments, accessor: (row) => row.settled_invoice_count, filterType: "number", sortable: true, width: 170 },
    { id: "latest_payment", label: text.latestPayment, accessor: (row) => row.latest_payment_on, filterType: "date", sortable: true, width: 160, render: (row) => formatDate(row.latest_payment_on) },
    { id: "statement", label: text.providerStatement, accessor: (row) => row.provider_id ?? "", width: 150, render: (row) => row.provider_id ? <Button type="button" size="xs" variant="outline" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-6 lg:pointer-fine:min-h-0" onClick={(event) => { event.stopPropagation(); setStatementProvider(row); }}>{text.providerStatement}</Button> : "—" },
  ], [money, text]);

  const openProviderDocument = useCallback(async (documentId: string) => {
    if (documentPreviewBusy.current) return;
    setDocumentError(null);
    const standalonePwa = isStandalonePwa();
    const previewWindow = standalonePwa ? null : window.open("", "_blank");
    if (!standalonePwa && !previewWindow) {
      setDocumentError(text.documentPopupBlocked);
      return;
    }
    if (previewWindow) previewWindow.opener = null;
    documentPreviewBusy.current = true;
    setOpeningDocumentId(documentId);
    await runAsyncAction(
      async () => {
        if (standalonePwa) {
          await downloadProviderDocument(documentId);
        } else {
          await openDocumentPreview(documentId, text.documentPopupBlocked, previewWindow);
        }
      },
      () => {
        previewWindow?.close();
        setDocumentError(text.documentOpenError);
      },
      () => {
        documentPreviewBusy.current = false;
        setOpeningDocumentId(null);
      },
    );
  }, [text.documentOpenError, text.documentPopupBlocked]);

  const handleOpenProviderDocument = useCallback(
    (documentId: string) => {
      void openProviderDocument(documentId);
    },
    [openProviderDocument],
  );

  const providerDocumentCellContextValue = useMemo<ProviderDocumentCellContextValue>(
    () => ({
      openingDocumentId,
      onOpenDocument: handleOpenProviderDocument,
    }),
    [handleOpenProviderDocument, openingDocumentId],
  );

  const providerColumns = useMemo<ColumnDef<CompanyProviderLiability>[]>(() => [
    {
      id: "document",
      label: text.document,
      accessor: (row) => row.external_invoice_number,
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      pinned: "left",
      width: 190,
      render: (row) => (
        <ProviderDocumentCell
          row={row}
          openOriginalLabel={text.openOriginal}
          previewOriginalLabel={text.previewOriginal}
        />
      ),
    },
    {
      id: "status",
      label: text.status,
      accessor: (row) =>
        row.liability_kind === "payable" && row.status === "overdue"
          ? "overdue"
          : row.liability_kind === "payable" && row.settlement_status === "partial"
            ? "partial"
            : row.liability_kind,
      filterType: "enum",
      filterOptions: [
        { value: "payable", label: text.payable },
        { value: "in_review", label: text.inReview },
        { value: "overdue", label: text.overdue },
        { value: "partial", label: text.partiallyPaid },
        { value: "settled", label: text.settledProvider },
        { value: "expected", label: text.expected },
      ],
      sortable: true,
      width: 175,
      render: (row) => (
          <Badge variant="outline" className={cn(
            "rounded-full text-[10px]",
            row.liability_kind === "settled" && "border-emerald-200 bg-emerald-50 text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-400",
            (row.liability_kind === "expected" || row.liability_kind === "in_review") && "border-amber-200 bg-amber-50 text-amber-700 dark:bg-amber-500/10 dark:text-amber-400",
            row.liability_kind === "payable" && "border-rose-200 bg-rose-50 text-rose-700 dark:bg-rose-500/10 dark:text-rose-400",
          )}>
            {row.liability_kind === "settled"
              ? text.settledProvider
              : row.liability_kind === "expected"
                ? text.expected
                : row.liability_kind === "in_review"
                  ? text.inReview
                  : row.status === "overdue"
                    ? text.overdue
                    : row.settlement_status === "partial"
                      ? text.partiallyPaid
                      : text.payable}
          </Badge>
      ),
    },
    { id: "provider", label: text.provider, accessor: (row) => row.provider_name ?? "", filterType: "text", searchable: true, sortable: true, width: 210, render: (row) => row.provider_id ? <StaffLink className="hover:text-primary hover:underline" to={`/providers/${row.provider_id}`}>{row.provider_name || "—"}</StaffLink> : row.provider_name || "—" },
    { id: "amount", label: text.originalAmount, accessor: (row) => parseAmount(row.amount_gross), filterType: "number", sortable: true, width: 140, render: (row) => <span className="money">{money(row.amount_gross)}</span> },
    { id: "company_paid", label: text.companyPaid, accessor: (row) => parseAmount(row.company_paid_gross), filterType: "number", sortable: true, width: 180, render: (row) => <span className="money text-emerald-700 dark:text-emerald-400">{money(row.company_paid_gross)}</span> },
    { id: "remaining", label: text.remainingAmount, accessor: (row) => parseAmount(row.remaining_gross), filterType: "number", sortable: true, width: 170, render: (row) => <span className={cn("money font-semibold", parseAmount(row.remaining_gross) > 0 ? "text-rose-700 dark:text-rose-400" : "text-emerald-700 dark:text-emerald-400")}>{money(row.remaining_gross)}</span> },
    { id: "due_date", label: text.dueDate, accessor: (row) => row.due_date, filterType: "date", sortable: true, width: 140, render: (row) => formatDate(row.due_date) },
    { id: "patient", label: text.patient, accessor: (row) => `${row.patient_name} ${row.patient_pid ?? ""}`, filterType: "text", searchable: true, sortable: true, width: 210, render: (row) => row.patient_id ? <StaffLink className="hover:text-primary hover:underline" to={`/patients/${row.patient_id}?tab=invoices`}>{row.patient_name || row.patient_pid || "—"}</StaffLink> : "—" },
    { id: "order", label: text.order, accessor: (row) => row.order_number ?? (row.patient_id ? text.noOrder : ""), filterType: "text", searchable: true, sortable: true, width: 150, render: (row) => row.order_id ? <StaffLink className="hover:text-primary hover:underline" to={`/orders/${row.order_id}`}>{row.order_number || "—"}</StaffLink> : row.patient_id ? <Badge variant="outline" className="border-amber-200 bg-amber-50 text-amber-700 dark:bg-amber-500/10 dark:text-amber-400">{text.noOrder}</Badge> : "—" },
  ], [money, text]);

  const openExternalInvoice = useCallback((externalInvoiceId: string) => {
    const liability = providerLiabilitiesById.get(externalInvoiceId);
    if (!liability) return;
    setActiveTab("providers");
    setProviderView("documents");
    setSelectedProviderId(providerGroupKey(liability));
    setProviderFilter("all");
    setSelectedProviderLiability(liability);
  }, [providerLiabilitiesById]);

  const handleAssignMovement = useCallback(async (entryId: string, financialAccountId: string) => {
    setAssignmentBusyId(entryId);
    setAssignmentError(null);
    await runAsyncAction(
      async () => {
        await assignAccountingEntryFinancialAccount(entryId, financialAccountId);
        setReloadToken((current) => current + 1);
      },
      (requestError) => {
        const targetCurrency = accounts?.items.find((account) => account.id === financialAccountId)?.currency || currency;
        setAssignmentError(localizeCompanyFinanceError(requestError, lang, text.assignmentFailed, targetCurrency));
      },
      () => setAssignmentBusyId(""),
    );
  }, [accounts?.items, currency, lang, text.assignmentFailed]);

  const handleAssignMovementClick = useCallback(
    (entryId: string, financialAccountId: string) => {
      void handleAssignMovement(entryId, financialAccountId);
    },
    [handleAssignMovement],
  );

  const cashAccountCellContextValue = useMemo<CashAccountCellContextValue>(
    () => ({
      accounts: accounts?.items ?? EMPTY_ACCOUNTS,
      assignmentBusyId,
      readOnly,
      onAssign: handleAssignMovementClick,
    }),
    [accounts?.items, assignmentBusyId, handleAssignMovementClick, readOnly],
  );

  const cashColumns = useMemo<ColumnDef<CompanyCashMovement>[]>(() => [
    { id: "date", label: text.date, accessor: (row) => row.entry_date, filterType: "date", sortable: true, pinned: "left", width: 130, render: (row) => formatDate(row.entry_date) },
    {
      id: "operation",
      label: text.operation,
      accessor: (row) => `${describeCashMovement(row.description, lang).label} ${row.description} ${row.category}`,
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      width: 280,
      render: (row) => {
        const operation = describeCashMovement(row.description, lang);
        const documentNumber = row.invoice_number || row.external_invoice_number || null;
        const showReference = operation.reference && operation.reference !== documentNumber;
        return (
          <div className="min-w-0" title={row.description}>
            <div className="truncate font-medium">{operation.label}</div>
            {showReference ? <div className="truncate text-[10px] text-muted-foreground">{operation.reference}</div> : null}
          </div>
        );
      },
    },
    {
      id: "document",
      label: text.document,
      accessor: (row) => `${row.invoice_number ?? ""} ${row.external_invoice_number ?? ""} ${row.order_number ?? ""}`,
      filterType: "text",
      searchable: true,
      sortable: true,
      width: 180,
      render: (row) => {
        const documentNode = row.invoice_id && row.invoice_number ? (
          <StaffLink className="font-medium text-foreground hover:text-primary hover:underline" to={`/invoices?invoice=${row.invoice_id}`} title={text.openInvoice} onClick={(event) => event.stopPropagation()}>
            {row.invoice_number}
          </StaffLink>
        ) : row.external_invoice_id && row.external_invoice_number ? (
          <button
            type="button"
            className="truncate text-left font-medium text-foreground hover:text-primary hover:underline"
            title={text.openProviderInvoice}
            onClick={(event) => { event.stopPropagation(); openExternalInvoice(row.external_invoice_id!); }}
          >
            {row.external_invoice_number}
          </button>
        ) : (
          <div>{row.invoice_number || row.external_invoice_number || "—"}</div>
        );
        return (
          <div className="min-w-0">
            {documentNode}
            {row.order_id ? <StaffLink className="block text-[10px] text-muted-foreground hover:text-primary hover:underline" to={`/orders/${row.order_id}`} onClick={(event) => event.stopPropagation()}>{row.order_number}</StaffLink> : null}
          </div>
        );
      },
    },
    { id: "patient", label: text.patient, accessor: (row) => `${row.patient_name ?? ""} ${row.patient_pid ?? ""}`, filterType: "text", searchable: true, sortable: true, width: 210, render: (row) => row.patient_id ? <StaffLink className="hover:text-primary hover:underline" to={`/patients/${row.patient_id}?tab=invoices`}>{row.patient_name || row.patient_pid || "—"}</StaffLink> : "—" },
    {
      id: "account",
      label: text.financialAccount,
      accessor: (row) => row.financial_account_name ?? "",
      filterType: "enum",
      filterOptions: (accounts?.items ?? []).map((account) => ({ value: account.name, label: account.name })),
      sortable: true,
      width: 210,
      render: (row) => (
        <CashMovementAccountCell
          row={row}
          financialAccountLabel={text.financialAccount}
          unassignedAccountLabel={text.unassignedAccount}
          inactiveLabel={text.inactive}
        />
      ),
    },
    { id: "net", label: text.net, accessor: (row) => parseAmount(row.amount_net), filterType: "number", sortable: true, width: 130, render: (row) => <span className="money">{cashMovementIsInflow(row) ? "+" : "−"} {money(row.amount_net)}</span> },
    { id: "vat", label: text.vat, accessor: (row) => parseAmount(row.amount_vat), filterType: "number", sortable: true, width: 120, render: (row) => <span className="money">{cashMovementIsInflow(row) ? "+" : "−"} {money(row.amount_vat)}</span> },
    { id: "gross", label: text.gross, accessor: (row) => parseAmount(row.amount_gross), filterType: "number", sortable: true, width: 150, render: (row) => <span className={cn("money font-semibold", cashMovementIsInflow(row) ? "text-emerald-700 dark:text-emerald-400" : "text-rose-700 dark:text-rose-400")}>{cashMovementIsInflow(row) ? "+" : "−"} {money(row.amount_gross)}</span> },
  ], [accounts?.items, lang, money, openExternalInvoice, text]);

  return (
    <div className="space-y-4">
      <PageHeader
        title={text.title}
        description={text.subtitle}
      />

      <IssuerTaxRegistrationBanner refreshKey={reloadToken} />

      <section className="relative z-30 grid grid-cols-2 items-end gap-2 rounded-lg bg-card p-2.5 sm:flex sm:flex-wrap sm:gap-2 sm:px-3 sm:py-2">
        <ToolbarField label={text.from} className="w-full sm:w-[150px]">
          <Input
            type="date"
            className="h-9 rounded-md bg-field text-base pointer-coarse:text-base lg:h-8 lg:text-xs"
            value={filters.from}
            data-readonly="exempt"
            onChange={(event) => setFilters((current) => ({ ...current, from: event.target.value }))}
          />
        </ToolbarField>
        <ToolbarField label={text.to} className="w-full sm:w-[150px]">
          <Input
            type="date"
            className="h-9 rounded-md bg-field text-base pointer-coarse:text-base lg:h-8 lg:text-xs"
            value={filters.to}
            data-readonly="exempt"
            onChange={(event) => setFilters((current) => ({ ...current, to: event.target.value }))}
          />
        </ToolbarField>
        <ToolbarField label={text.currency} className="w-full sm:w-[96px]">
          <NativeComboboxSelect
            className={cn(shellSelectClassName, "min-h-9 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            value={filters.currency || currency}
            onChange={(event) => setFilters((current) => ({ ...current, currency: event.target.value }))}
          >
            {(position?.available_currencies.length ? position.available_currencies : [currency]).map(
              (value) => <option key={value} value={value}>{value}</option>,
            )}
          </NativeComboboxSelect>
        </ToolbarField>
        <ToolbarField label={text.searchLabel} className="col-span-2 w-full sm:col-auto sm:min-w-[220px] sm:flex-1 sm:max-w-[320px]">
          <span className="relative block">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              type="search"
              className="h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs"
              placeholder={text.search}
              value={filters.search}
              data-readonly="exempt"
              onChange={(event) => setFilters((current) => ({ ...current, search: event.target.value }))}
            />
          </span>
        </ToolbarField>
      </section>

      {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}

      {summary ? (
        <>
          <section className="grid grid-cols-2 gap-x-4 gap-y-2 rounded-lg bg-card px-3 py-2.5 lg:grid-cols-3 xl:grid-cols-5">
            <SummaryCard label={text.patientReceivables} value={money(summary.patient_receivables_calculated)} tone={parseAmount(summary.patient_receivables_calculated) > 0 ? "negative" : "default"} />
            {parseAmount(summary.payer_receivables_calculated ?? "0") > 0 ? <SummaryCard label={text.payerReceivables} value={money(summary.payer_receivables_calculated ?? "0")} tone="negative" /> : null}
            <SummaryCard label={text.patientCredits} value={money(summary.patient_credits)} tone={parseAmount(summary.patient_credits) > 0 ? "info" : "default"} />
            {parseAmount(summary.payer_credits ?? "0") > 0 ? <SummaryCard label={text.payerCredits} value={money(summary.payer_credits ?? "0")} tone="info" /> : null}
            {parseAmount(summary.counterparty_receivables_calculated ?? "0") > 0 ? <SummaryCard label={text.counterpartyReceivables} value={money(summary.counterparty_receivables_calculated ?? "0")} tone="negative" /> : null}
            {parseAmount(summary.counterparty_credits ?? "0") > 0 ? <SummaryCard label={text.counterpartyCredits} value={money(summary.counterparty_credits ?? "0")} tone="info" /> : null}
            <SummaryCard label={text.providerPayables} value={money(summary.provider_payables)} tone={parseAmount(summary.provider_payables) > 0 ? "negative" : "default"} />
            <SummaryCard label={text.expectedCosts} value={money(summary.expected_provider_costs)} tone="warning" />
            {parseAmount(summary.provider_in_review ?? "0") > 0 ? <SummaryCard label={text.providerInReview} value={money(summary.provider_in_review ?? "0")} tone="warning" /> : null}
            <SummaryCard
              label={text.calculatedPosition}
              value={money(summary.calculated_net_position)}
              tone={calculatedNet >= 0 ? "positive" : "negative"}
            />
            <SummaryCard
              label={text.confirmedPosition}
              value={summary.confirmed_net_position === null ? text.reconciliationRequired : money(summary.confirmed_net_position)}
              tone={summary.confirmed_net_position === null ? "warning" : "default"}
            />
            <SummaryCard label={text.cashInflow} value={money(summary.cash_inflow)} tone="positive" />
            <SummaryCard label={text.cashOutflow} value={money(summary.cash_outflow)} tone="negative" />
            <SummaryCard
              label={text.actualCashBalance}
              value={money(String(actualCashBalance))}
              tone={actualCashBalance >= 0 ? "positive" : "negative"}
            />
            <SummaryCard
              label={text.netCashFlow}
              value={money(summary.net_cash_flow)}
              tone={netCashFlow >= 0 ? "positive" : "negative"}
            />
          </section>

          {summary.reconciliation_required ? (
            <ShellBanner tone="warning" withIcon>
              {text.reconciliationMessage(
                summary.reconciliation_patient_count,
                <span className="money">{money(summary.unreconciled_external_receivables)}</span>,
              )}
            </ShellBanner>
          ) : null}

          {parseAmount(summary.open_advance_requests) > 0 || parseAmount(summary.non_cash_offsets) !== 0 ? (
            <div className="space-y-0.5 text-[11px] leading-4 text-muted-foreground" data-testid="company-finance-definitions">
              {parseAmount(summary.open_advance_requests) > 0 ? (
                <p>{text.openAdvanceRequests(<span className="money">{money(summary.open_advance_requests)}</span>)}</p>
              ) : null}
              {parseAmount(summary.non_cash_offsets) !== 0 ? (
                <p>{text.nonCashOffsets(<span className="money">{money(summary.non_cash_offsets)}</span>)}</p>
              ) : null}
            </div>
          ) : null}
        </>
      ) : loading ? (
        <div className="rounded-lg bg-card px-4 py-6 text-center text-sm text-muted-foreground">
          {text.loading}
        </div>
      ) : null}

      {position && accounts ? (
        <Tabs value={activeTab} onValueChange={handleActiveTabChange} className="min-w-0 gap-3">
          <div className="-mx-2.5 overflow-x-auto overflow-y-hidden overscroll-x-contain [-webkit-overflow-scrolling:touch] px-2.5 pb-1 sm:mx-0 sm:px-0">
            <div className="flex w-max min-w-full justify-center">
              <TabsList className="h-auto w-max max-w-none flex-nowrap gap-1 rounded-none bg-transparent p-0">
                {([
                  ["patients", UsersRound, text.patients, position.patient_positions.length],
                  ["counterparties", BriefcaseBusiness, text.counterparties, counterpartyBalances.length],
                  ["providers", Building2, text.providers, position.provider_positions.length],
                  ["concierge-expenses", ReceiptText, text.conciergeExpenses, conciergeExpensePendingCount],
                  ["accounts", Landmark, text.financialAccounts, accounts.items.length],
                  ["cash", ArrowLeftRight, text.cash, position.cash_movement_count],
                ] as const).filter(([value, , , count]) => value !== "counterparties" || count > 0 || activeTab === value).map(([value, Icon, label, count]) => (
                  <TabsTrigger
                    key={value}
                    className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
                    value={value}
                  >
                    <Icon />
                    <span>{label}</span>
                    <span data-count className="rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] leading-none text-muted-foreground">
                      {count}
                    </span>
                  </TabsTrigger>
                ))}
              </TabsList>
            </div>
          </div>

          <TabsContent value="patients">
            <DataTableSurface
              rows={patientRows}
              columns={patientColumns}
              rowId={(row) => row.patient_id}
              storageKey="company-finance-patients"
              defaultDensity="compact"
              rowHeightOverrides={{ comfortable: 52, compact: 44, condensed: 40 }}
              mobilePrimaryColumnId="patient"
              mobileDetailColumnIds={["balance", "status", "invoice_due", "external_receivable", "manual_balance", "prepayment", "overpayment"]}
              toolbarClassName="sm:flex-wrap"
              defaultSort={[{ field: "patient", dir: "asc" }]}
              emptyState={text.noRows}
              pagination={{ pageSize: 50, resetKey: patientSide }}
              toolbarStart={(
                <div className="flex min-w-0 flex-wrap items-center gap-1">
                  {([ ["all", text.all], ["debit", text.debit], ["credit", text.credit], ["reconciliation", text.reconciliation] ] as const).map(([value, label]) => (
                    <Button key={value} type="button" size="sm" className="min-h-9 rounded-md px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="ghost" data-workspace-tab aria-pressed={patientSide === value} onClick={() => setPatientSide(value)}>{label}</Button>
                  ))}
                  <span className="self-center px-1 text-[10px] tabular-nums text-muted-foreground">{text.shown(patientRows.length, position.patient_positions.length)}</span>
                </div>
              )}
            />
          </TabsContent>

          <TabsContent value="counterparties">
            <DataTableSurface
              rows={counterpartyRows}
              columns={counterpartyColumns}
              rowId={(row) => row.recipient_identity}
              storageKey="company-finance-counterparties"
              defaultDensity="compact"
              rowHeightOverrides={{ comfortable: 52, compact: 44, condensed: 40 }}
              mobilePrimaryColumnId="counterparty"
              mobileDetailColumnIds={["balance", "invoice_due", "overdue_due", "overpayment", "invoice_count"]}
              toolbarClassName="sm:flex-wrap"
              defaultSort={[{ field: "balance", dir: "desc" }]}
              emptyState={text.noRows}
              pagination={{ pageSize: 50, resetKey: counterpartySide }}
              toolbarStart={(
                <div className="flex min-w-0 flex-wrap items-center gap-1">
                  {([ ["all", text.all], ["debit", text.debit], ["credit", text.credit] ] as const).map(([value, label]) => (
                    <Button key={value} type="button" size="sm" className="min-h-9 rounded-md px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="ghost" data-workspace-tab aria-pressed={counterpartySide === value} onClick={() => setCounterpartySide(value)}>{label}</Button>
                  ))}
                  <span className="self-center px-1 text-[10px] tabular-nums text-muted-foreground">{text.shown(counterpartyRows.length, counterpartyBalances.length)}</span>
                </div>
              )}
            />
          </TabsContent>

          <TabsContent value="providers" className="space-y-2">
            {documentError ? <ShellBanner tone="error">{documentError}</ShellBanner> : null}
            <div className="flex flex-wrap items-center gap-1 rounded-lg border border-border/70 bg-card p-1.5">
              <Button type="button" size="sm" className="min-h-9 rounded-md px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="ghost" data-workspace-tab aria-pressed={providerView === "providers"} onClick={() => { setProviderView("providers"); setSelectedProviderId(null); }}>{text.byProviders}</Button>
              <Button type="button" size="sm" className="min-h-9 rounded-md px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="ghost" data-workspace-tab aria-pressed={providerView === "documents"} onClick={() => setProviderView("documents")}>{text.providerDocuments}</Button>
              {selectedProviderName ? <Badge variant="outline" className="ml-1 rounded-full">{selectedProviderName}</Badge> : null}
              {selectedProviderId !== null ? (
                <Button type="button" size="sm" className="ml-auto min-h-9 rounded-md px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="outline" onClick={() => setSelectedProviderId(null)}>{text.allProviders}</Button>
              ) : null}
            </div>

            {providerView === "providers" ? (
              <DataTableSurface
                key="provider-positions"
                rows={providerPositionRows}
                columns={providerPositionColumns}
                rowId={providerGroupKey}
                storageKey="company-finance-provider-positions"
                toolbarClassName="sm:flex-wrap"
                defaultDensity="compact"
                defaultSort={[{ field: "remaining", dir: "desc" }]}
                mobilePrimaryColumnId="provider"
                mobileDetailColumnIds={["invoice_total", "company_paid", "remaining", "expected", "invoice_count", "latest_payment", "statement"]}
                emptyState={text.noRows}
                pagination={{ pageSize: 50, resetKey: providerFilter }}
                onRowClick={(row) => {
                  setSelectedProviderId(providerGroupKey(row));
                  setProviderView("documents");
                }}
                toolbarStart={(
                  <div className="flex min-w-0 flex-wrap items-center gap-1">
                    {([
                      ["open", text.openProviderPayments],
                      ["in_review", text.inReview],
                      ["partial", text.partiallyPaid],
                      ["settled", text.settledProvider],
                      ["expected", text.expected],
                      ["all", text.all],
                    ] as const).map(([value, label]) => (
                      <Button key={value} type="button" size="sm" className="min-h-9 rounded-md px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="ghost" data-workspace-tab aria-pressed={providerFilter === value} onClick={() => setProviderFilter(value)}>{label}</Button>
                    ))}
                    <span className="self-center px-1 text-[10px] tabular-nums text-muted-foreground">{text.shown(providerPositionRows.length, position.provider_positions.length)}</span>
                  </div>
                )}
              />
            ) : (
              <ProviderDocumentCellContext value={providerDocumentCellContextValue}>
                <DataTableSurface
                  key="provider-documents"
                  rows={providerRows}
                  columns={providerColumns}
                  rowId={(row) => row.id}
                  storageKey="company-finance-provider-documents"
                  toolbarClassName="sm:flex-wrap"
                  defaultDensity="compact"
                  mobilePrimaryColumnId="document"
                  mobileDetailColumnIds={["status", "provider", "amount", "company_paid", "remaining", "order"]}
                  rowActionsWidth={185}
                  rowActions={(row) => {
                    const pay = !readOnly && row.liability_kind === "payable" && Number(row.remaining_gross) > 0;
                    return <Button type="button" size="sm" variant={pay ? "default" : "outline"} onClick={(event) => { event.stopPropagation(); setSelectedProviderLiability(row); }}>{pay ? text.recordPayment : text.providerSettlements}</Button>;
                  }}
                  defaultSort={[{ field: "due_date", dir: "asc" }]}
                  emptyState={text.noRows}
                  pagination={{ pageSize: 50, resetKey: `${providerFilter}:${selectedProviderId ?? "all"}` }}
                  onRowClick={setSelectedProviderLiability}
                  toolbarStart={(
                    <div className="flex min-w-0 flex-wrap items-center gap-1">
                      {([
                        ["open", text.openProviderPayments],
                        ["in_review", text.inReview],
                        ["partial", text.partiallyPaid],
                        ["settled", text.settledProvider],
                        ["expected", text.expected],
                        ["all", text.all],
                      ] as const).map(([value, label]) => (
                        <Button key={value} type="button" size="sm" className="min-h-9 rounded-md px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" variant="ghost" data-workspace-tab aria-pressed={providerFilter === value} onClick={() => setProviderFilter(value)}>{label}</Button>
                      ))}
                      <span className="self-center px-1 text-[10px] tabular-nums text-muted-foreground">{text.shown(providerRows.length, selectedProviderDocumentCount)}</span>
                    </div>
                  )}
                />
              </ProviderDocumentCellContext>
            )}
          </TabsContent>

          <TabsContent value="accounts">
            {activeTab === "accounts" ? (
              <Suspense
                fallback={
                  <div className="rounded-lg bg-card px-4 py-6 text-center text-sm text-muted-foreground">
                    {text.loading}
                  </div>
                }
              >
                <LazyCompanyAccountsWorkspace
                  payload={accounts}
                  currency={currency}
                  locale={locale}
                  money={money}
                  onChanged={() => setReloadToken((current) => current + 1)}
                />
              </Suspense>
            ) : null}
          </TabsContent>

          <TabsContent value="concierge-expenses">
            {activeTab === "concierge-expenses" ? (
              <Suspense
                fallback={
                  <div className="rounded-lg bg-card px-4 py-6 text-center text-sm text-muted-foreground">
                    {text.loading}
                  </div>
                }
              >
                <LazyConciergeAdvancesPanel
                  accounts={accounts.items}
                  reloadToken={reloadToken}
                  onChanged={() => setReloadToken((current) => current + 1)}
                />
                <LazyConciergePayoutsPanel
                  accounts={accounts.items}
                  reloadToken={reloadToken}
                  onChanged={() => setReloadToken((current) => current + 1)}
                />
                <LazyConciergeExpenseReviewPanel
                  accounts={accounts.items}
                  locale={locale}
                  onChanged={() => setReloadToken((current) => current + 1)}
                  onPendingCountChange={setConciergeExpensePendingCount}
                  requestedExpenseId={requestedExpenseId}
                />
              </Suspense>
            ) : null}
          </TabsContent>

          <TabsContent value="cash" className="space-y-2">
            {assignmentError ? <ShellBanner tone="error">{assignmentError}</ShellBanner> : null}
            <CashAccountCellContext value={cashAccountCellContextValue}>
              <DataTableSurface
                rows={position.cash_movements}
                columns={cashColumns}
                rowId={(row) => row.id}
                storageKey="company-finance-cash"
                className="[&_article_dl>div:has([role=combobox])]:col-span-2"
                defaultDensity="compact"
                defaultSort={[{ field: "date", dir: "desc" }]}
                defaultFrozenColumns={["date"]}
                mobilePrimaryColumnId="operation"
                mobileDetailColumnIds={["date", "document", "patient", "account", "net", "vat", "gross"]}
                emptyState={text.noRows}
                pagination={{ pageSize: 50, resetKey: filters.movement }}
                toolbarStart={(
                  <ToolbarField label={text.movement} className="w-full shrink-0 sm:w-[180px]">
                    <NativeComboboxSelect
                      className={cn(shellSelectClassName, "min-h-9 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                      value={filters.movement}
                      data-readonly="exempt"
                      onChange={(event) => setFilters((current) => ({
                        ...current,
                        movement: event.target.value as CompanyFinancialFilters["movement"],
                      }))}
                    >
                      <option value="all">{text.allMovements}</option>
                      <option value="inflow">{text.inflow}</option>
                      <option value="outflow">{text.outflow}</option>
                    </NativeComboboxSelect>
                  </ToolbarField>
                )}
              />
            </CashAccountCellContext>
            {position.cash_movements_truncated ? (
              <p className="text-xs text-muted-foreground">{text.shown(position.cash_movements.length, position.cash_movement_count)}</p>
            ) : null}
          </TabsContent>
        </Tabs>
      ) : null}

      {selectedProviderLiability ? (
        <Suspense fallback={null}>
          <LazyProviderSettlementDialog
            liability={selectedProviderLiability}
            accounts={accounts?.items ?? []}
            locale={locale}
            onClose={() => setSelectedProviderLiability(null)}
            onChanged={() => setReloadToken((current) => current + 1)}
          />
        </Suspense>
      ) : null}
      {statementProvider ? (
        <Suspense fallback={null}>
          <LazyProviderStatementDialog
            provider={statementProvider}
            filters={filters}
            locale={locale}
            onClose={() => setStatementProvider(null)}
            onOpenInvoice={(externalInvoiceId) => {
              const liability = providerLiabilitiesById.get(externalInvoiceId);
              if (!liability) return;
              setStatementProvider(null);
              setSelectedProviderLiability(liability);
            }}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export function CompanyFinancePage() {
  const { user } = useAuth();
  const readOnly = !hasCapability(user, "company_finance.edit");
  return (
    <ReadOnlyScope active={readOnly}>
      <CompanyFinancePageContent readOnly={readOnly} />
    </ReadOnlyScope>
  );
}
