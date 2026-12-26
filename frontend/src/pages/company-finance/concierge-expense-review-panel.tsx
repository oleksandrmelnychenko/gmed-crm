import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  FileText,
  Scale,
  Link2,
  Wallet,
  FileInput,
  History,
  ClipboardCheck,
  CheckCircle2,
  Download,
  Eye,
  Loader2,
  ReceiptText,
  Undo2,
  XCircle,
  CircleAlert,
} from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";

import { PdfPreview } from "@/components/pdf-pages-preview";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { formatMoneyAmount } from "@/lib/money";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useReadOnly } from "@/components/read-only-scope";
import { StaffLink } from "@/components/staff-link";
import { Banner as ShellBanner, selectClass as shellSelectClassName } from "@/components/ui-shell";
import { appDateKey, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";
import { billingSuggestionCopy } from "@/pages/concierge/billing-suggestion";
import { runAsyncAction } from "./async-action";
import { localizeCompanyFinanceError } from "./errors";
import { useFinanceAutoRefresh } from "./use-finance-auto-refresh";
import { pdfPreviewBlob } from "@/pages/documents/data/document-api";

import {
  buildExpensePostPayload,
  defaultExpenseAccount,
  eligibleExpenseOrderServices,
  eligibleExpenseOrders,
  externalInvoiceCodeLabel,
  filterConciergeExpenseQueue,
  unmappedTransitLines,
  expensePartnerChoiceOpen,
  expensePartnerChoices,
  proposedExpenseOrderId,
  proposedExpensePartnerId,
  resolveStableRequestId,
  validateExpensePostForm,
  validateExpenseRejection,
  type ExpensePostForm,
  type ExpensePostValidationError,
  type ExpenseReviewFilter,
  type StableRequestIdEntry,
} from "./concierge-expense-review-model";
import {
  downloadCompanyConciergeExpenseReceipt,
  fetchCompanyConciergeExpenseContext,
  fetchCompanyConciergeExpenseQueue,
  fetchCompanyConciergeExpenseReceipt,
  postCompanyConciergeExpense,
  rejectCompanyConciergeExpense,
  reverseCompanyConciergeExpense,
} from "./data";
import type {
  CompanyConciergeExpenseContext,
  CompanyConciergeExpenseReviewRow,
  CompanyFinancialAccount,
} from "./types";

type Props = {
  accounts: CompanyFinancialAccount[];
  locale: string;
  onChanged: () => void;
  onPendingCountChange: (count: number) => void;
  requestedExpenseId?: string | null;
};

const EXPENSE_REALTIME_EVENTS = [
  "realtime.connected",
  "realtime.resync_required",
  "concierge_expense.submitted",
  "concierge_expense.posted",
  "concierge_expense.rejected",
  "concierge_expense.reversed",
] as const;

type PreviewState = {
  url: string;
  contentType: string;
  filename: string;
  pdfData?: ArrayBuffer;
};

const emptyForm: ExpensePostForm = {
  orderId: "",
  orderLeistungId: "",
  providerId: "",
  financialAccountId: "",
  paidOn: "",
  paymentMethod: "bank_transfer",
  paymentReference: "",
};

const textByLanguage = {
  ru: {
    title: "Расходы по задачам",
    search: "Пациент, задача, партнёр или заказ",
    all: "Все",
    pending: "На проверке",
    posted: "Подтверждено",
    rejected: "Отклонено",
    reversed: "Сторнировано",
    patient: "Пациент",
    service: "Задача",
    vendor: "Партнёр или исполнитель",
    expenseDate: "Дата расхода",
    submittedAt: "Передано",
    amount: "Сумма",
    payer: "Кто оплатил",
    status: "Статус",
    patientPaid: "Пациент",
    agencyPaid: "GMED",
    unpaid: "Не оплачено",
    loading: "Загрузка расходов Concierge…",
    empty: "Расходов для выбранного фильтра нет.",
    incompleteTitle: "Очередь загружена не полностью",
    incomplete: (loaded: number, total: number) =>
      `Загружено ${loaded} из ${total} расходов. Проведение, отклонение и отмена заблокированы до полного обновления.`,
    detailTitle: "Проверка расхода",
    postedDetailTitle: "Проведенный расход",
    rejectedDetailTitle: "Отклоненный расход",
    reversedDetailTitle: "Сторнированный расход",
    contextLoading: "Загрузка финансового контекста…",
    contextFailed: "Не удалось загрузить финансовый контекст. Решение заблокировано.",
    receipt: "Чек",
    noReceipt: "Подтверждающего документа нет",
    preview: "Открыть предпросмотр",
    previewLoading: "Загрузка чека…",
    previewUnavailable: "Для этого формата доступно только скачивание.",
    download: "Скачать",
    fileSize: "Размер",
    net: "Нетто",
    vat: "НДС",
    gross: "Брутто",
    note: "Описание",
    submittedBy: "Передал",
    serviceDelivered: "Услуга оказана",
    yes: "Да",
    no: "Нет",
    mapping: "Назначение в заказе",
    order: "Заказ",
    orderOptional: "Необязательно",
    noOrder: "Без привязки к заказу",
    orderService: "Позиция заказа",
    partner: "Партнёр",
    noPartner: "Не выбран",
    noOrderService: "Без конкретной позиции",
    lockedMapping: "Назначение было указано при передаче и не может быть заменено.",
    proposedOrder: "Заказ подставлен из услуги Concierge. При необходимости выберите другой.",
    transitLineWarning: (names: string) => `В заказе есть транзитная позиция: ${names}. Если этот чек — её расходы, выберите её в «Позиция заказа»: тогда чек станет расходом этой позиции и не будет перевыставлен пациенту второй раз. Иначе пациент может оплатить одни и те же расходы дважды.`,
    agencyPayment: "Оплата GMED",
    submitterPaid: "Консьерж — возместить",
    advancePaid: "Консьерж — из выданных GMED",
    limitExceeded: (total: string, limit: string) => `Чеки по задаче больше лимита: ${total} при лимите ${limit}.`,
    paidOn: "Дата оплаты",
    financialAccount: "Счет GMED",
    selectAccount: "Выберите счет",
    paymentMethod: "Способ оплаты",
    bankTransfer: "Банковский перевод",
    cash: "Наличные",
    card: "Карта",
    other: "Другое",
    paymentReference: "Назначение / референс платежа",
    approve: "Подтвердить и провести",
    rejectReason: "Причина отклонения",
    rejectReasonRequired: "Укажите причину отклонения (не более 2000 символов).",
    rejectPlaceholder: "Что необходимо исправить",
    reject: "Отклонить",
    reverseTitle: "Отменить проведение",
    reverseDescription: "Отмена вернёт балансы в исходное состояние.",
    reverseDate: "Дата отмены",
    reverseReason: "Причина отмены",
    reverseReasonRequired: "Укажите причину отмены (не более 2000 символов).",
    reverseDateInvalid: "Дата отмены должна быть между датой расхода и сегодняшним днем.",
    reversePlaceholder: "Почему финансовое проведение необходимо отменить",
    reverse: "Отменить проведение",
    decisionBlocked: "Финансовое решение доступно только после полной загрузки очереди и контекста.",
    balance: "Финансовые последствия",
    patientReceivable: "К оплате пациентом",
    afterDelivery: "начисляется после оказания услуги",
    orderServiceCost: "расход GMED: пациенту выставляется услуга заказа",
    companyPaid: "Оплачено GMED",
    providerLiability: "Долг поставщику",
    postingPending: "Будет создано после подтверждения",
    externalInvoice: "Проведенный документ",
    invoiceStatus: "Статус документа",
    settlementStatus: "Расчет с поставщиком",
    history: "История",
    submitted: "Передано на проверку",
    reason: "Причина",
    noReason: "Без комментария",
    loadFailed: "Не удалось загрузить очередь расходов.",
    previewFailed: "Не удалось открыть чек.",
    downloadFailed: "Не удалось скачать чек.",
    postFailed: "Не удалось провести расход.",
    rejectFailed: "Не удалось отклонить расход.",
    reverseFailed: "Не удалось отменить проведение расхода.",
    approvedSuccess: "Расход проведен.",
    rejectedSuccess: "Расход отклонен.",
    reversedSuccess: "Проведение расхода отменено, балансы пересчитаны.",
    validation: {
      order_invalid: "Выбранный заказ недоступен или имеет другую валюту.",
      order_locked: "Нельзя заменить заказ, указанный при передаче чека.",
      order_service_invalid: "Выбранная позиция заказа недоступна для этого поставщика.",
      order_service_required: "Выберите услугу заказа, которую оплачивает этот счёт.",
      order_service_locked: "Нельзя заменить позицию, указанную при передаче чека.",
      provider_required: "Для неоплаченного счёта выберите партнёра.",
      paid_on_required: "Укажите дату оплаты GMED.",
      paid_on_invalid: "Дата оплаты должна быть между датой расхода и сегодняшним днем.",
      financial_account_required: "Выберите счет GMED.",
      financial_account_invalid: "Счет должен быть активным, в той же валюте и открытым на дату оплаты.",
      payment_reference_required: "Укажите назначение или референс платежа.",
    },
  },
  de: {
    title: "Aufgabenausgaben",
    search: "Patient, Aufgabe, Partner oder Auftrag",
    all: "Alle",
    pending: "Zur Prüfung",
    posted: "Bestätigt",
    rejected: "Abgelehnt",
    reversed: "Storniert",
    patient: "Patient",
    service: "Aufgabe",
    vendor: "Partner oder Leistungserbringer",
    expenseDate: "Auslagendatum",
    submittedAt: "Eingereicht",
    amount: "Betrag",
    payer: "Bezahlt durch",
    status: "Status",
    patientPaid: "Patient",
    agencyPaid: "GMED",
    unpaid: "Unbezahlt",
    loading: "Concierge-Auslagen werden geladen…",
    empty: "Keine Auslagen für den gewählten Filter.",
    incompleteTitle: "Prüfliste unvollständig geladen",
    incomplete: (loaded: number, total: number) =>
      `${loaded} von ${total} Auslagen wurden geladen. Buchen, Ablehnen und Stornieren bleiben bis zur vollständigen Aktualisierung gesperrt.`,
    detailTitle: "Auslage prüfen",
    postedDetailTitle: "Gebuchte Auslage",
    rejectedDetailTitle: "Abgelehnte Auslage",
    reversedDetailTitle: "Stornierte Auslage",
    contextLoading: "Finanzkontext wird geladen…",
    contextFailed: "Der Finanzkontext konnte nicht geladen werden. Die Entscheidung ist gesperrt.",
    receipt: "Beleg",
    noReceipt: "Kein Beleg vorhanden",
    preview: "Vorschau öffnen",
    previewLoading: "Beleg wird geladen…",
    previewUnavailable: "Für dieses Format ist nur der Download verfügbar.",
    download: "Herunterladen",
    fileSize: "Größe",
    net: "Netto",
    vat: "MwSt.",
    gross: "Brutto",
    note: "Beschreibung",
    submittedBy: "Eingereicht von",
    serviceDelivered: "Leistung erbracht",
    yes: "Ja",
    no: "Nein",
    mapping: "Auftragszuordnung",
    order: "Auftrag",
    orderOptional: "Optional",
    noOrder: "Ohne Auftragszuordnung",
    orderService: "Auftragsposition",
    partner: "Partner",
    noPartner: "Nicht gewählt",
    noOrderService: "Ohne konkrete Position",
    lockedMapping: "Die beim Einreichen angegebene Zuordnung kann nicht ersetzt werden.",
    proposedOrder: "Auftrag aus der Concierge-Leistung übernommen. Bei Bedarf einen anderen wählen.",
    transitLineWarning: (names: string) => `Der Auftrag enthält eine Durchlaufposition: ${names}. Gehört dieser Beleg zu ihren Kosten, sie unter «Auftragsposition» wählen: Dann ist der Beleg Kosten dieser Position und wird dem Patienten nicht ein zweites Mal weiterberechnet. Sonst kann der Patient dieselben Kosten doppelt zahlen.`,
    agencyPayment: "GMED-Zahlung",
    submitterPaid: "Concierge — erstatten",
    advancePaid: "Concierge — aus GMED-Vorschuss",
    limitExceeded: (total: string, limit: string) => `Belege der Aufgabe über dem Limit: ${total} bei einem Limit von ${limit}.`,
    paidOn: "Zahlungsdatum",
    financialAccount: "GMED-Konto",
    selectAccount: "Konto auswählen",
    paymentMethod: "Zahlungsart",
    bankTransfer: "Überweisung",
    cash: "Bar",
    card: "Karte",
    other: "Sonstiges",
    paymentReference: "Verwendungszweck / Zahlungsreferenz",
    approve: "Bestätigen und buchen",
    rejectReason: "Ablehnungsgrund",
    rejectReasonRequired: "Bitte einen Ablehnungsgrund mit höchstens 2000 Zeichen angeben.",
    rejectPlaceholder: "Was muss korrigiert werden?",
    reject: "Ablehnen",
    reverseTitle: "Buchung stornieren",
    reverseDescription: "Die Stornierung setzt die Salden zurück.",
    reverseDate: "Stornodatum",
    reverseReason: "Stornogrund",
    reverseReasonRequired: "Bitte einen Stornogrund mit höchstens 2000 Zeichen angeben.",
    reverseDateInvalid: "Das Stornodatum muss zwischen Auslagendatum und heute liegen.",
    reversePlaceholder: "Warum muss diese Finanzbuchung storniert werden?",
    reverse: "Buchung stornieren",
    decisionBlocked: "Eine Finanzentscheidung ist erst nach vollständigem Laden von Prüfliste und Kontext möglich.",
    balance: "Finanzielle Auswirkungen",
    patientReceivable: "Patientenforderung",
    afterDelivery: "wird nach Erbringung der Leistung gebucht",
    orderServiceCost: "GMED-Kosten: dem Patienten wird die Auftragsleistung berechnet",
    companyPaid: "Von GMED bezahlt",
    providerLiability: "Anbieterverbindlichkeit",
    postingPending: "Wird erst nach Bestätigung erzeugt",
    externalInvoice: "Gebuchter Beleg",
    invoiceStatus: "Belegstatus",
    settlementStatus: "Anbieterabrechnung",
    history: "Historie",
    submitted: "Zur Prüfung eingereicht",
    reason: "Grund",
    noReason: "Ohne Kommentar",
    loadFailed: "Die Auslagen-Prüfliste konnte nicht geladen werden.",
    previewFailed: "Der Beleg konnte nicht geöffnet werden.",
    downloadFailed: "Der Beleg konnte nicht heruntergeladen werden.",
    postFailed: "Die Auslage konnte nicht gebucht werden.",
    rejectFailed: "Die Auslage konnte nicht abgelehnt werden.",
    reverseFailed: "Die Buchung der Auslage konnte nicht storniert werden.",
    approvedSuccess: "Die Auslage wurde gebucht.",
    rejectedSuccess: "Die Auslage wurde abgelehnt.",
    reversedSuccess: "Die Auslagenbuchung wurde storniert und die Salden wurden neu berechnet.",
    validation: {
      order_invalid: "Der Auftrag ist nicht verfügbar oder hat eine andere Währung.",
      order_locked: "Der beim Einreichen angegebene Auftrag kann nicht ersetzt werden.",
      order_service_invalid: "Die Auftragsposition ist für diesen Anbieter nicht verfügbar.",
      order_service_required: "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt.",
      order_service_locked: "Die beim Einreichen angegebene Position kann nicht ersetzt werden.",
      provider_required: "Bitte für die unbezahlte Rechnung einen Partner wählen.",
      paid_on_required: "Bitte das GMED-Zahlungsdatum angeben.",
      paid_on_invalid: "Das Zahlungsdatum muss zwischen Auslagendatum und heute liegen.",
      financial_account_required: "Bitte ein GMED-Konto auswählen.",
      financial_account_invalid: "Das Konto muss aktiv, währungsgleich und am Zahlungsdatum eröffnet sein.",
      payment_reference_required: "Bitte Verwendungszweck oder Zahlungsreferenz angeben.",
    },
  },
} as const;

function formatMoney(value: string, currency: string, _locale: string) {
  void _locale;
  return formatMoneyAmount(value, currency);
}

function formatDate(value: string | null) {
  if (!value) return "—";
  return formatAppDate(value) || value;
}

function formatDateTime(value: string | null) {
  if (!value) return "—";
  return formatAppDateTime(value) || value;
}

function formatFileSize(value: number | null) {
  if (!value || value < 1) return "—";
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

function createRequestId() {
  return crypto.randomUUID();
}

export function ConciergeExpenseReviewPanel({
  accounts,
  locale,
  onChanged,
  onPendingCountChange,
  requestedExpenseId,
}: Props) {
  const { lang } = useLang();
  const text = textByLanguage[lang];
  const readOnly = useReadOnly();
  const [queue, setQueue] = useState<Awaited<ReturnType<typeof fetchCompanyConciergeExpenseQueue>> | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [statusFilter, setStatusFilter] = useState<ExpenseReviewFilter>("pending_review");
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [selected, setSelected] = useState<CompanyConciergeExpenseReviewRow | null>(null);
  const [context, setContext] = useState<CompanyConciergeExpenseContext | null>(null);
  const [contextLoading, setContextLoading] = useState(false);
  const [contextError, setContextError] = useState<string | null>(null);
  const [form, setForm] = useState<ExpensePostForm>(emptyForm);
  const [paidOnRefused, setPaidOnRefused] = useState(false);
  const [rejectReason, setRejectReason] = useState("");
  const [reverseReason, setReverseReason] = useState("");
  const [reversedOn, setReversedOn] = useState(() => appDateKey());
  const [reversedOnRefused, setReversedOnRefused] = useState(false);
  const [mutationBusy, setMutationBusy] = useState<"post" | "reject" | "reverse" | null>(null);
  const [mutationError, setMutationError] = useState<string | null>(null);
  const [successMessage, setSuccessMessage] = useState<string | null>(null);
  const [preview, setPreview] = useState<PreviewState | null>(null);
  const [previewBusy, setPreviewBusy] = useState(false);
  const [receiptError, setReceiptError] = useState<string | null>(null);
  const mountedRef = useRef(true);
  const queueRef = useRef<Awaited<ReturnType<typeof fetchCompanyConciergeExpenseQueue>> | null>(null);
  const queueRequestRef = useRef(0);
  const contextRequestRef = useRef(0);
  const previewRequestRef = useRef(0);
  const requestIdsRef = useRef(new Map<string, StableRequestIdEntry>());
  const openedRequestedExpenseRef = useRef(false);
  const langRef = useRef(lang);
  const textRef = useRef(text);
  const onPendingCountChangeRef = useRef(onPendingCountChange);
  const requestedExpenseIdRef = useRef(requestedExpenseId);
  const accountsRef = useRef(accounts);
  useEffect(() => {
    langRef.current = lang;
    textRef.current = text;
    onPendingCountChangeRef.current = onPendingCountChange;
    requestedExpenseIdRef.current = requestedExpenseId;
    accountsRef.current = accounts;
  }, [accounts, lang, onPendingCountChange, requestedExpenseId, text]);

  const previewUrl = preview?.url ?? null;
  useEffect(() => {
    if (!previewUrl) return;
    return () => {
      URL.revokeObjectURL(previewUrl);
    };
  }, [previewUrl]);

  const revokePreview = useCallback(() => {
    setPreview(null);
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const openExpense = useCallback(async (row: CompanyConciergeExpenseReviewRow) => {
    const request = ++contextRequestRef.current;
    previewRequestRef.current += 1;
    revokePreview();
    setSelected(row);
    setContext(null);
    setContextError(null);
    setContextLoading(true);
    setMutationError(null);
    setSuccessMessage(null);
    setPaidOnRefused(false);
    setRejectReason("");
    setReverseReason("");
    setReversedOn(appDateKey());
    setReversedOnRefused(false);
    setReceiptError(null);
    const defaultAccount = defaultExpenseAccount(accountsRef.current, row.currency);
    setForm({
      ...emptyForm,
      orderId: row.order_id ?? "",
      orderLeistungId: row.order_leistung_id ?? "",
      // A card was charged on the day of the receipt.
      paidOn: row.paid_by === "agency" ? (row.paid_account_id ? row.expense_date : appDateKey()) : "",
      financialAccountId: row.paid_by === "agency" ? row.paid_account_id ?? defaultAccount?.id ?? "" : "",
      ...(row.paid_account_id ? { paymentMethod: "card" as const, paymentReference: row.paid_account_name ?? "" } : {}),
    });
    await runAsyncAction(
      async () => {
        const result = await fetchCompanyConciergeExpenseContext(row.task_id);
        if (mountedRef.current && contextRequestRef.current === request) {
          setContext(result);
          if (row.status === "pending_review") {
            const partner = proposedExpensePartnerId(row, result);
            if (partner) setForm((current) => (current.providerId ? current : { ...current, providerId: partner }));
          }
          if (row.status === "pending_review" && !row.order_id) {
            const proposed = proposedExpenseOrderId(row, result);
            if (proposed) {
              setForm((current) => (current.orderId ? current : { ...current, orderId: proposed }));
            }
          }
        }
      },
      (error) => {
        if (mountedRef.current && contextRequestRef.current === request) {
          setContextError(
            localizeCompanyFinanceError(error, langRef.current, textRef.current.contextFailed, row.currency),
          );
        }
      },
      () => {
        if (mountedRef.current && contextRequestRef.current === request) {
          setContextLoading(false);
        }
      },
    );
  }, [revokePreview]);

  const fetchQueue = useCallback((request: number, forceFresh: boolean) => {
    return runAsyncAction(
      async () => {
        const result = await fetchCompanyConciergeExpenseQueue(forceFresh);
        if (queueRequestRef.current !== request) return;
        setLoadError(null);
        queueRef.current = result;
        setQueue(result);
        const pending = result.rows.reduce(
          (count, row) => count + (row.status === "pending_review" ? 1 : 0),
          0,
        );
        onPendingCountChangeRef.current(pending);
        setSelected((current) => (
          current ? result.rows.find((row) => row.id === current.id) ?? current : null
        ));
        const requestedId = requestedExpenseIdRef.current;
        if (requestedId && !openedRequestedExpenseRef.current) {
          const requested = result.rows.find((row) => row.id === requestedId);
          if (requested) {
            openedRequestedExpenseRef.current = true;
            const url = new URL(window.location.href);
            url.searchParams.delete("expense");
            window.history.replaceState(
              window.history.state,
              "",
              `${url.pathname}${url.search}${url.hash}`,
            );
            void openExpense(requested);
          }
        }
      },
      (error) => {
        if (queueRequestRef.current !== request) return;
        setLoadError(localizeCompanyFinanceError(error, langRef.current, textRef.current.loadFailed));
      },
      () => {
        if (queueRequestRef.current === request) setLoading(false);
      },
    );
  }, [openExpense]);

  const loadQueue = useCallback(async (forceFresh: boolean) => {
    const request = ++queueRequestRef.current;
    setLoading(true);
    await fetchQueue(request, forceFresh);
  }, [fetchQueue]);

  useEffect(() => {
    const request = ++queueRequestRef.current;
    void fetchQueue(request, true);
    return () => { queueRequestRef.current += 1; };
  }, [fetchQueue]);

  useFinanceAutoRefresh(() => {
    void loadQueue(true);
  }, loading || mutationBusy !== null, true, EXPENSE_REALTIME_EVENTS);

  const statusCounts = useMemo(() => {
    const counts = { pending_review: 0, posted: 0, rejected: 0, reversed: 0, total: 0 };
    const rows = queue?.rows ?? [];
    counts.total = rows.length;
    for (const row of rows) {
      if (row.status === "pending_review") counts.pending_review += 1;
      else if (row.status === "posted") counts.posted += 1;
      else if (row.status === "rejected") counts.rejected += 1;
      else if (row.status === "reversed") counts.reversed += 1;
    }
    return counts;
  }, [queue?.rows]);

  const filteredRows = useMemo(
    () => filterConciergeExpenseQueue(queue?.rows ?? [], statusFilter, deferredQuery),
    [deferredQuery, queue?.rows, statusFilter],
  );

  const statusLabel = useCallback((status: CompanyConciergeExpenseReviewRow["status"]) => ({
    pending_review: text.pending,
    posted: text.posted,
    rejected: text.rejected,
    reversed: text.reversed,
  })[status], [text]);

  const suggestionText = billingSuggestionCopy[lang];
  const payerLabel = useCallback((row: Pick<CompanyConciergeExpenseReviewRow, "paid_by" | "paid_by_submitter" | "from_advance" | "paid_account_name">) => (
    row.paid_account_name ? `${text.card}: ${row.paid_account_name}` : row.from_advance ? text.advancePaid : row.paid_by_submitter ? text.submitterPaid : ({
      patient: text.patientPaid,
      agency: text.agencyPaid,
      unpaid: text.unpaid,
    })[row.paid_by]), [text]);

  const statusBadge = useCallback((row: CompanyConciergeExpenseReviewRow) => (
    <Badge
      variant={row.status === "rejected" ? "destructive" : "outline"}
      className={cn(
        row.status === "pending_review" && "border-amber-300 bg-amber-50 text-amber-800 dark:bg-amber-500/10 dark:text-amber-300",
        row.status === "posted" && "border-emerald-300 bg-emerald-50 text-emerald-800 dark:bg-emerald-500/10 dark:text-emerald-300",
        row.status === "reversed" && "border-slate-300 bg-slate-100 text-slate-700 dark:border-slate-700 dark:bg-slate-500/10 dark:text-slate-300",
      )}
    >
      {statusLabel(row.status)}
    </Badge>
  ), [statusLabel]);

  const selectedDetailCopy = selected ? ({
    pending_review: { title: text.detailTitle },
    posted: { title: text.postedDetailTitle },
    rejected: { title: text.rejectedDetailTitle },
    reversed: { title: text.reversedDetailTitle },
  } as const)[selected.status] : null;

  const columns = useMemo<ColumnDef<CompanyConciergeExpenseReviewRow>[]>(() => [
    {
      id: "patient",
      label: text.patient,
      accessor: (row) => `${row.service.patient_name} ${row.service.patient_pid}`,
      searchable: true,
      sortable: true,
      required: true,
      pinned: "left",
      width: 230,
      render: (row) => (
        <div className="min-w-0">
          <StaffLink
            to={`/patients/${row.patient_id}?tab=invoices`}
            className="block truncate font-medium hover:text-primary hover:underline"
            onClick={(event) => event.stopPropagation()}
          >
            {row.service.patient_name || row.service.patient_pid}
          </StaffLink>
          <span className="text-[10px] text-muted-foreground">{row.service.patient_pid}</span>
        </div>
      ),
    },
    {
      id: "service",
      label: text.service,
      accessor: (row) => row.service.title,
      searchable: true,
      sortable: true,
      width: 220,
      render: (row) => <span className="line-clamp-2" title={row.service.title}>{row.service.title}</span>,
    },
    {
      id: "vendor",
      label: text.vendor,
      accessor: (row) => row.vendor,
      searchable: true,
      sortable: true,
      width: 190,
    },
    {
      id: "date",
      label: text.expenseDate,
      accessor: (row) => row.expense_date,
      filterType: "date",
      sortable: true,
      width: 135,
      render: (row) => (
        <div>
          <div>{formatDate(row.expense_date)}</div>
          <div className="text-[10px] text-muted-foreground">{text.submittedAt}: {formatDateTime(row.submitted_at)}</div>
        </div>
      ),
    },
    {
      id: "amount",
      label: text.amount,
      accessor: (row) => Number(row.amount_gross),
      filterType: "number",
      sortable: true,
      width: 145,
      render: (row) => <span className="money font-semibold">{formatMoney(row.amount_gross, row.currency, locale)}</span>,
    },
    {
      id: "payer",
      label: text.payer,
      accessor: (row) => row.paid_by,
      filterType: "enum",
      sortable: true,
      width: 130,
      render: (row) => payerLabel(row),
    },
    {
      id: "billing_suggestion",
      label: suggestionText.label,
      accessor: (row) => row.billing_suggestion ?? "",
      filterType: "enum",
      filterOptions: [{ value: "patient", label: suggestionText.patient }, { value: "agency", label: suggestionText.agency }],
      sortable: true,
      width: 170,
      render: (row) => row.billing_suggestion ? suggestionText[row.billing_suggestion] : <span className="text-muted-foreground">—</span>,
    },
    {
      id: "status",
      label: text.status,
      accessor: (row) => row.status,
      filterType: "enum",
      sortable: true,
      width: 150,
      render: statusBadge,
    },
  ], [locale, payerLabel, statusBadge, suggestionText, text]);

  function closeExpense() {
    contextRequestRef.current += 1;
    previewRequestRef.current += 1;
    revokePreview();
    setSelected(null);
    setContext(null);
    setContextError(null);
    setMutationError(null);
    setSuccessMessage(null);
    setPaidOnRefused(false);
    setReversedOnRefused(false);
    setReceiptError(null);
    setPreviewBusy(false);
  }

  async function loadReceiptPreview() {
    const receipt = selected?.receipt;
    if (!selected || !receipt) return;
    const request = ++previewRequestRef.current;
    setPreviewBusy(true);
    setReceiptError(null);
    await runAsyncAction(
      async () => {
        const result = await fetchCompanyConciergeExpenseReceipt(
          selected.task_id,
          selected.id,
        );
        const receiptType = result.contentType || receipt.mime_type || "";
        const pdf = receiptType === "application/pdf" ? await pdfPreviewBlob(result.blob) : null;
        const pdfData = pdf ? await pdf.arrayBuffer() : undefined;
        if (!mountedRef.current || previewRequestRef.current !== request) return;
        const url = URL.createObjectURL(pdf ?? result.blob);
        setPreview({
          url,
          contentType: receiptType === "application/pdf" && !pdf ? "application/octet-stream" : receiptType,
          filename: result.filename || receipt.original_filename || "receipt",
          pdfData,
        });
      },
      (error) => {
        if (mountedRef.current && previewRequestRef.current === request) {
          setReceiptError(localizeCompanyFinanceError(error, lang, text.previewFailed, selected.currency));
        }
      },
      () => {
        if (mountedRef.current && previewRequestRef.current === request) setPreviewBusy(false);
      },
    );
  }

  async function downloadReceipt() {
    const receipt = selected?.receipt;
    if (!selected || !receipt) return;
    setReceiptError(null);
    await runAsyncAction(
      async () => {
        await downloadCompanyConciergeExpenseReceipt(
          selected.task_id,
          selected.id,
          receipt.original_filename || "receipt",
        );
      },
      (error) => {
        setReceiptError(localizeCompanyFinanceError(error, lang, text.downloadFailed, selected.currency));
      },
    );
  }

  function replaceReviewedItem(item: CompanyConciergeExpenseReviewRow) {
    const current = queueRef.current;
    if (current) {
      const rows = current.rows.map((row) => (row.id === item.id ? item : row));
      const nextQueue = { ...current, rows };
      queueRef.current = nextQueue;
      setQueue(nextQueue);
      const pending = rows.reduce(
        (count, row) => count + (row.status === "pending_review" ? 1 : 0),
        0,
      );
      onPendingCountChangeRef.current(pending);
    }
    setSelected(item);
  }

  const partnerChoiceOpen = Boolean(selected && context && expensePartnerChoiceOpen(
    selected,
    context,
    eligibleExpenseOrderServices(selected, context, form.orderId)
      .find((service) => service.id === form.orderLeistungId)?.provider_id ?? null,
  ));
  const postForm = partnerChoiceOpen ? form : { ...form, providerId: "" };

  async function postExpense() {
    if (
      readOnly
      || !selected
      || !context
      || !queue?.complete
      || loading
      || loadError
      || selected.status !== "pending_review"
      || (selected.paid_by === "agency" && !selected.paid_by_submitter && paidOnRefused)
    ) return;
    const validation = validateExpensePostForm(
      selected,
      context,
      accounts,
      postForm,
      appDateKey(),
    );
    if (validation.length) {
      setMutationError(validation.map((code) => text.validation[code]).join(" "));
      return;
    }
    const draft = buildExpensePostPayload(selected, postForm, "");
    const requestId = resolveStableRequestId(
      requestIdsRef.current,
      `post:${selected.id}`,
      { ...draft, request_id: undefined },
      createRequestId,
    );
    setMutationBusy("post");
    setMutationError(null);
    setSuccessMessage(null);
    await runAsyncAction(
      async () => {
        const response = await postCompanyConciergeExpense(
          selected.task_id,
          selected.id,
          { ...draft, request_id: requestId },
        );
        requestIdsRef.current.delete(`post:${selected.id}`);
        replaceReviewedItem({ ...response.item, service: selected.service });
        setSuccessMessage(text.approvedSuccess);
        onChanged();
      },
      (error) => {
        setMutationError(localizeCompanyFinanceError(error, lang, text.postFailed, selected.currency));
      },
      () => setMutationBusy(null),
    );
  }

  async function rejectExpense() {
    if (readOnly || !selected || !context || !queue?.complete || loading || loadError || selected.status !== "pending_review") return;
    const reason = rejectReason.trim();
    if (!validateExpenseRejection(reason)) {
      setMutationError(text.rejectReasonRequired);
      return;
    }
    const requestId = resolveStableRequestId(
      requestIdsRef.current,
      `reject:${selected.id}`,
      { reason },
      createRequestId,
    );
    setMutationBusy("reject");
    setMutationError(null);
    setSuccessMessage(null);
    await runAsyncAction(
      async () => {
        const response = await rejectCompanyConciergeExpense(
          selected.task_id,
          selected.id,
          { request_id: requestId, reason },
        );
        requestIdsRef.current.delete(`reject:${selected.id}`);
        replaceReviewedItem({ ...response.item, service: selected.service });
        setRejectReason("");
        setSuccessMessage(text.rejectedSuccess);
        onChanged();
      },
      (error) => {
        setMutationError(localizeCompanyFinanceError(error, lang, text.rejectFailed, selected.currency));
      },
      () => setMutationBusy(null),
    );
  }

  async function reverseExpense() {
    if (readOnly || !selected || !queue?.complete || loading || loadError || selected.status !== "posted" || reversedOnRefused) return;
    const reason = reverseReason.trim();
    if (!validateExpenseRejection(reason)) {
      setMutationError(text.reverseReasonRequired);
      return;
    }
    if (!reversedOn || reversedOn < selected.expense_date || reversedOn > appDateKey()) {
      setMutationError(text.reverseDateInvalid);
      return;
    }
    const requestId = resolveStableRequestId(
      requestIdsRef.current,
      `reverse:${selected.id}`,
      { reason, reversed_on: reversedOn },
      createRequestId,
    );
    setMutationBusy("reverse");
    setMutationError(null);
    setSuccessMessage(null);
    await runAsyncAction(
      async () => {
        const response = await reverseCompanyConciergeExpense(
          selected.task_id,
          selected.id,
          { request_id: requestId, reason, reversed_on: reversedOn },
        );
        requestIdsRef.current.delete(`reverse:${selected.id}`);
        setReverseReason("");
        setReversedOn(appDateKey());
        replaceReviewedItem({ ...response.item, service: selected.service });
        setSuccessMessage(text.reversedSuccess);
        onChanged();
      },
      (error) => {
        setMutationError(localizeCompanyFinanceError(error, lang, text.reverseFailed, selected.currency));
      },
      () => setMutationBusy(null),
    );
  }

  const availableOrders = selected && context ? eligibleExpenseOrders(selected, context) : [];
  const availableOrderServices = selected && context
    ? eligibleExpenseOrderServices(selected, context, form.orderId)
    : [];
  const transitLines = context ? unmappedTransitLines(context, form.orderId, form.orderLeistungId) : [];
  const availableAccounts = selected ? accounts.filter((account) => (
    account.is_active && account.currency.toLocaleUpperCase() === selected.currency.toLocaleUpperCase()
  )) : [];
  const today = appDateKey();
  const postValidation: ExpensePostValidationError[] = selected && context
    ? validateExpensePostForm(
      selected,
      context,
      accounts,
      postForm,
      today,
    )
    : [];
  const decisionReady = Boolean(
    selected
    && selected.status === "pending_review"
    && context
    && queue?.complete
    && !loading
    && !loadError
    && !contextLoading
    && !contextError,
  );
  const reverseReady = Boolean(
    !readOnly
    && selected
    && selected.status === "posted"
    && queue?.complete
    && !loading
    && !loadError
    && !reversedOnRefused
    && validateExpenseRejection(reverseReason)
    && reversedOn >= selected.expense_date
    && reversedOn <= today,
  );

  return (
    <section className="min-w-0 space-y-3">
      <div className="flex min-w-0 flex-col gap-2 rounded-lg border border-border/70 bg-card p-3 shadow-xs sm:flex-row sm:items-center sm:justify-between">
        <div className="min-w-0">
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <SectionHeading icon={ReceiptText}>{text.title}</SectionHeading>
          </h2>
        </div>
      </div>

      {loadError ? <ShellBanner tone="error">{loadError || text.loadFailed}</ShellBanner> : null}
      {queue && !queue.complete ? (
        <ShellBanner tone="error" withIcon>
          <span className="font-medium">{text.incompleteTitle}.</span>{" "}
          {text.incomplete(queue.loaded_count, queue.total_count)}
        </ShellBanner>
      ) : null}

      <div className="flex min-w-0 flex-col gap-2 rounded-lg border border-border/70 bg-card p-2 sm:flex-row sm:items-center">
        <div className="flex min-w-0 flex-wrap gap-1">
          {([
            ["pending_review", text.pending, statusCounts.pending_review],
            ["posted", text.posted, statusCounts.posted],
            ["rejected", text.rejected, statusCounts.rejected],
            ["reversed", text.reversed, statusCounts.reversed],
            ["all", text.all, statusCounts.total],
          ] as const).map(([value, label, count]) => (
            <Button
              key={value}
              type="button"
              size="sm"
              className="min-h-9 rounded-md px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              variant="ghost" data-workspace-tab aria-pressed={statusFilter === value}
              onClick={() => setStatusFilter(value)}
            >
              {label} <span className="font-mono text-[10px] opacity-75">{count}</span>
            </Button>
          ))}
        </div>
        <Input
          type="search"
          className="h-9 min-w-0 flex-1 rounded-md bg-field text-base pointer-coarse:text-base sm:ml-auto sm:max-w-sm lg:h-8 lg:text-xs"
          placeholder={text.search}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </div>

      {loading && !queue ? (
        <div className="rounded-lg bg-card px-4 py-6 text-center text-sm text-muted-foreground">
          <Loader2 className="mx-auto mb-2 size-5 animate-spin" />
          {text.loading}
        </div>
      ) : (
        <>
          <div className="space-y-2 sm:hidden">
            {filteredRows.length ? filteredRows.map((row) => (
              <button
                key={row.id}
                type="button"
                className="w-full min-w-0 rounded-lg border border-border/70 bg-card p-3 text-left shadow-xs transition-colors hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [content-visibility:auto] [contain-intrinsic-size:auto_116px]"
                onClick={() => void openExpense(row)}
              >
                <div className="flex min-w-0 items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate text-sm font-semibold">{row.service.patient_name || row.service.patient_pid}</div>
                    <div className="truncate text-xs text-muted-foreground">{row.service.patient_pid} · {row.service.title}</div>
                  </div>
                  {statusBadge(row)}
                </div>
                <div className="mt-3 grid min-w-0 grid-cols-2 gap-x-3 gap-y-2 text-xs">
                  <div className="min-w-0"><span className="block text-[10px] text-muted-foreground">{text.vendor}</span><span className="block truncate">{row.vendor}</span></div>
                  <div><span className="block text-[10px] text-muted-foreground">{text.expenseDate}</span>{formatDate(row.expense_date)}</div>
                  <div><span className="block text-[10px] text-muted-foreground">{text.payer}</span>{payerLabel(row)}</div>
                  {row.billing_suggestion ? <div><span className="block text-[10px] text-muted-foreground">{suggestionText.label}</span>{suggestionText[row.billing_suggestion]}</div> : null}
                  <div><span className="block text-[10px] text-muted-foreground">{text.amount}</span><span className="money font-semibold">{formatMoney(row.amount_gross, row.currency, locale)}</span></div>
                </div>
              </button>
            )) : (
              <div className="rounded-lg border border-border/70 bg-card px-4 py-10 text-center text-sm text-muted-foreground">{text.empty}</div>
            )}
          </div>
          <div className="hidden min-w-0 sm:block">
            <DataTableSurface
              rows={filteredRows}
              columns={columns}
              rowId={(row) => row.id}
              storageKey="company-finance-concierge-expenses"
              defaultDensity="compact"
              defaultSort={[{ field: "date", dir: "desc" }]}
              emptyState={text.empty}
              pagination={{ pageSize: 25, resetKey: `${statusFilter}:${deferredQuery}` }}
              onRowClick={(row) => void openExpense(row)}
            />
          </div>
        </>
      )}

      <Dialog
        open={Boolean(selected)}
        dirty={selected && selected.status !== "pending_review" ? false : undefined}
        onOpenChange={(open) => { if (!open) closeExpense(); }}
      >
        <DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem)] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:w-[min(96vw,72rem)] sm:max-w-[72rem]">
          {selected ? (
            <>
              <DialogHeader className="shrink-0 border-b border-border bg-muted/20 px-4 py-4 pr-14 sm:px-5">
                <div className="flex min-w-0 items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <DialogTitle><SectionHeading icon={ClipboardCheck}>{selectedDetailCopy?.title}</SectionHeading></DialogTitle>
                      {statusBadge(selected)}
                    </div>
                  </div>
                </div>
              </DialogHeader>

              <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:p-4 sm:pb-[max(1rem,var(--safe-area-bottom))]">
                <div className="grid min-w-0 gap-4 lg:grid-cols-[minmax(0,1.05fr)_minmax(20rem,.95fr)]">
                  <div className="min-w-0 space-y-4">
                    <section className="min-w-0 rounded-lg border border-border/70 bg-muted/20 p-3">
                      {selected.receipt ? (
                        <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
                          <div className="min-w-0">
                            <h3 className="text-sm font-semibold"><SectionHeading icon={FileText}>{text.receipt}</SectionHeading></h3>
                            <p className="truncate text-xs text-muted-foreground" title={selected.receipt.original_filename ?? undefined}>
                              {selected.receipt.original_filename || "receipt"} · {text.fileSize}: {formatFileSize(selected.receipt.file_size)}
                            </p>
                          </div>
                          <div className="flex w-full gap-2 sm:w-auto">
                            <Button type="button" size="sm" variant="outline" className="min-h-9 min-w-0 flex-1 pointer-coarse:min-h-11 sm:flex-none lg:pointer-fine:min-h-0" disabled={previewBusy} onClick={() => void loadReceiptPreview()}>
                              {previewBusy ? <Loader2 className="size-4 animate-spin" /> : <Eye className="size-4" />}
                              {text.preview}
                            </Button>
                            <Button type="button" size="sm" variant="outline" className="min-h-9 min-w-0 flex-1 pointer-coarse:min-h-11 sm:flex-none lg:pointer-fine:min-h-0" onClick={() => void downloadReceipt()}>
                              <Download className="size-4" />
                              {text.download}
                            </Button>
                          </div>
                        </div>
                      ) : (
                        <div>
                          <h3 className="text-sm font-semibold"><SectionHeading icon={FileText}>{text.receipt}</SectionHeading></h3>
                          <p className="mt-1 text-xs text-muted-foreground">{text.noReceipt}</p>
                        </div>
                      )}
                      {receiptError ? <div className="mt-3"><ShellBanner tone="error">{receiptError}</ShellBanner></div> : null}
                      {preview ? (
                        <div className="mt-3 min-w-0 overflow-hidden rounded-md border border-border bg-background">
                          {preview.contentType.startsWith("image/") ? (
                            <img src={preview.url} alt={preview.filename} className="max-h-[min(22rem,42dvh)] w-full object-contain lg:max-h-[min(34rem,calc(var(--vvh,100dvh)-16rem))]" />
                          ) : preview.pdfData ? (
                            <PdfPreview source={preview.pdfData} className="h-[min(22rem,42dvh)] w-full overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] bg-muted/40 p-3 lg:h-[min(34rem,calc(var(--vvh,100dvh)-16rem))]" />
                          ) : (
                            <p className="px-4 py-10 text-center text-sm text-muted-foreground">{text.previewUnavailable}</p>
                          )}
                        </div>
                      ) : null}
                    </section>

                    <section className="rounded-lg border border-border/70 bg-card p-3">
                      <div className="grid min-w-0 grid-cols-2 gap-3 text-sm sm:grid-cols-3">
                        <div className="min-w-0"><span className="block text-[11px] text-muted-foreground">{text.patient}</span><StaffLink to={`/patients/${selected.patient_id}?tab=invoices`} className="block truncate font-medium hover:underline">{selected.service.patient_name || selected.service.patient_pid}</StaffLink></div>
                        <div className="min-w-0"><span className="block text-[11px] text-muted-foreground">{text.service}</span><span className="block truncate font-medium">{selected.service.title}</span></div>
                        <div className="min-w-0"><span className="block text-[11px] text-muted-foreground">{text.vendor}</span><span className="block truncate font-medium">{selected.vendor}</span></div>
                        <div><span className="block text-[11px] text-muted-foreground">{text.expenseDate}</span>{formatDate(selected.expense_date)}</div>
                        <div><span className="block text-[11px] text-muted-foreground">{text.payer}</span>{payerLabel(selected)}</div>
                        {selected.paid_by === "patient" ? null : <div data-testid="expense-billing-suggestion"><span className="block text-[11px] text-muted-foreground">{suggestionText.label}</span>{suggestionText[selected.billing_suggestion ?? "none"]}</div>}
                        <div><span className="block text-[11px] text-muted-foreground">{text.serviceDelivered}</span>{selected.service_delivered ? text.yes : text.no}</div>
                        <div><span className="block text-[11px] text-muted-foreground">{text.net}</span><span className="money">{formatMoney(selected.amount_net, selected.currency, locale)}</span></div>
                        <div><span className="block text-[11px] text-muted-foreground">{text.vat}</span><span className="money">{formatMoney(selected.amount_vat, selected.currency, locale)}</span></div>
                        <div><span className="block text-[11px] text-muted-foreground">{text.gross}</span><span className="money font-semibold">{formatMoney(selected.amount_gross, selected.currency, locale)}</span></div>
                      </div>
                      {selected.purchase_limit && Number(selected.task_receipts_total) > Number(selected.purchase_limit) ? (
                        <div className="mt-3" data-testid="concierge-expense-limit-warning">
                          <ShellBanner tone="warning" withIcon>
                            {text.limitExceeded(
                              formatMoney(selected.task_receipts_total ?? "0", selected.currency, locale),
                              formatMoney(selected.purchase_limit, selected.currency, locale),
                            )}
                          </ShellBanner>
                        </div>
                      ) : null}
                      <div className="mt-3 border-t border-border/60 pt-3 text-sm">
                        <span className="block text-[11px] text-muted-foreground">{text.note}</span>
                        <p className="whitespace-pre-wrap break-words">{selected.note || "—"}</p>
                      </div>
                      <div className="mt-3 text-xs text-muted-foreground">
                        {text.submittedBy}: {selected.submitted_by.display_name || "—"} · {formatDateTime(selected.submitted_at)}
                      </div>
                    </section>

                    <section className="rounded-lg border border-border/70 bg-card p-3">
                      <h3 className="text-sm font-semibold"><SectionHeading icon={Scale}>{text.balance}</SectionHeading></h3>
                      {selected.balance_consequence.posting_pending ? <p className="mt-1 text-xs text-amber-700 dark:text-amber-300">{text.postingPending}</p> : null}
                      <div className="mt-3 grid grid-cols-1 gap-2 sm:grid-cols-3">
                        {([
                          [text.patientReceivable, selected.balance_consequence.posting_pending ? selected.balance_consequence.intended_patient_receivable_gross : selected.balance_consequence.patient_receivable_gross],
                          [text.companyPaid, selected.balance_consequence.posting_pending ? selected.balance_consequence.intended_company_paid_gross : selected.balance_consequence.company_paid_gross],
                          [text.providerLiability, selected.balance_consequence.posting_pending ? selected.balance_consequence.intended_provider_liability_gross : selected.balance_consequence.provider_liability_gross],
                        ] as const).map(([label, value]) => (
                          <div key={label} className="rounded-md border border-border/60 bg-muted/20 px-3 py-2">
                            <span className="block text-[10px] text-muted-foreground">{label}</span>
                            <span className="money font-semibold">{formatMoney(value, selected.currency, locale)}</span>
                            {label === text.patientReceivable
                              && selected.balance_consequence.posting_pending
                              && selected.balance_consequence.patient_receivable_after_delivery
                              ? <span className="block text-[10px] text-muted-foreground">{text.afterDelivery}</span>
                              : null}
                            {label === text.patientReceivable && selected.balance_consequence.order_service_billed
                              ? <span className="block text-[10px] text-muted-foreground">{text.orderServiceCost}</span>
                              : null}
                          </div>
                        ))}
                      </div>
                    </section>
                  </div>

                  <div className="min-w-0 space-y-4">
                    {contextLoading ? <div role="status" className="rounded-lg border border-border bg-muted/30 px-4 py-3 text-sm text-muted-foreground"><Loader2 className="mr-2 inline size-4 animate-spin" />{text.contextLoading}</div> : null}
                    {contextError ? <ShellBanner tone="error">{contextError || text.contextFailed}</ShellBanner> : null}
                    {selected.status === "pending_review" && context ? (
                      <>
                        {!queue?.complete ? <ShellBanner tone="error">{text.decisionBlocked}</ShellBanner> : null}
                        <section className="rounded-lg border border-border/70 bg-card p-3">
                          <h3 className="text-sm font-semibold"><SectionHeading icon={Link2}>{text.mapping}</SectionHeading></h3>
                          {(selected.order_id || selected.order_leistung_id) ? <StatusChip role="status" tone="warning" className="flex items-start mt-1"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>{text.lockedMapping}</span></StatusChip> : null}
                          <div className="mt-3 space-y-3">
                            <label className="block text-xs font-medium">
                              <span className="flex items-center justify-between gap-2">
                                <span>{text.order}</span>
                                {!selected.order_id ? <span className="font-normal text-muted-foreground">{text.orderOptional}</span> : null}
                              </span>
                              <NativeComboboxSelect
                                className={cn(shellSelectClassName, "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0")}
                                value={form.orderId}
                                disabled={Boolean(selected.order_id) || mutationBusy !== null}
                                onChange={(event) => setForm((current) => ({ ...current, orderId: event.target.value, orderLeistungId: "" }))}
                              >
                                <option value="">{text.noOrder}</option>
                                {availableOrders.map((order) => <option key={order.id} value={order.id}>{order.order_number} · {order.currency}</option>)}
                              </NativeComboboxSelect>
                              {!selected.order_id && context.mapped_order && form.orderId === context.mapped_order.id ? (
                                <span className="mt-1 block font-normal text-muted-foreground" data-testid="concierge-expense-proposed-order">{text.proposedOrder}</span>
                              ) : null}
                            </label>
                            <label className="block text-xs font-medium">
                              {text.orderService}
                              <NativeComboboxSelect
                                className={cn(shellSelectClassName, "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0")}
                                value={form.orderLeistungId}
                                disabled={!form.orderId || Boolean(selected.order_leistung_id) || mutationBusy !== null}
                                onChange={(event) => setForm((current) => ({ ...current, orderLeistungId: event.target.value }))}
                              >
                                <option value="">{text.noOrderService}</option>
                                {availableOrderServices.map((service) => <option key={service.id} value={service.id}>{service.name}{service.description ? ` · ${service.description}` : ""}</option>)}
                              </NativeComboboxSelect>
                            </label>
                            {partnerChoiceOpen ? (
                              <label className="block text-xs font-medium">
                                {text.partner} <span className="text-destructive">*</span>
                                <NativeComboboxSelect
                                  className={cn(shellSelectClassName, "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0")}
                                  value={form.providerId}
                                  disabled={mutationBusy !== null}
                                  data-testid="concierge-expense-partner"
                                  onChange={(event) => setForm((current) => ({ ...current, providerId: event.target.value }))}
                                >
                                  <option value="">{text.noPartner}</option>
                                  {expensePartnerChoices(context).map((partner) => <option key={partner.id} value={partner.id}>{partner.name}</option>)}
                                </NativeComboboxSelect>
                              </label>
                            ) : null}
                            {transitLines.length ? (
                              <div data-testid="concierge-expense-transit-warning">
                                <ShellBanner tone="warning">{text.transitLineWarning(transitLines.map((line) => line.name).join(", "))}</ShellBanner>
                              </div>
                            ) : null}
                          </div>
                        </section>

                        {selected.paid_by === "agency" && !selected.paid_by_submitter ? (
                          <section className="rounded-lg border border-border/70 bg-card p-3">
                            <h3 className="text-sm font-semibold"><SectionHeading icon={Wallet}>{text.agencyPayment}</SectionHeading></h3>
                            <div className="mt-3 grid min-w-0 gap-3 sm:grid-cols-2">
                              <label className="block text-xs font-medium">
                                {text.paidOn} <span className="text-destructive">*</span>
                                <GuardedDateInput
                                  className="mt-1 h-9 bg-field text-base pointer-coarse:text-base lg:text-xs"
                                  min={selected.expense_date}
                                  max={today}
                                  value={form.paidOn}
                                  disabled={readOnly || mutationBusy !== null}
                                  onRefusedChange={setPaidOnRefused}
                                  onChange={(event) => setForm((current) => ({ ...current, paidOn: event.target.value }))}
                                />
                              </label>
                              <label className="block text-xs font-medium">
                                {text.financialAccount} <span className="text-destructive">*</span>
                                <NativeComboboxSelect className={cn(shellSelectClassName, "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0")} value={form.financialAccountId} disabled={mutationBusy !== null} onChange={(event) => setForm((current) => ({ ...current, financialAccountId: event.target.value }))}>
                                  <option value="">{text.selectAccount}</option>
                                  {availableAccounts.map((account) => <option key={account.id} value={account.id}>{account.name} · {account.currency}</option>)}
                                </NativeComboboxSelect>
                              </label>
                              <label className="block text-xs font-medium">
                                {text.paymentMethod} <span className="text-destructive">*</span>
                                <NativeComboboxSelect className={cn(shellSelectClassName, "mt-1 min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0")} value={form.paymentMethod} disabled={mutationBusy !== null} onChange={(event) => setForm((current) => ({ ...current, paymentMethod: event.target.value as ExpensePostForm["paymentMethod"] }))}>
                                  <option value="bank_transfer">{text.bankTransfer}</option>
                                  <option value="cash">{text.cash}</option>
                                  <option value="card">{text.card}</option>
                                  <option value="other">{text.other}</option>
                                </NativeComboboxSelect>
                              </label>
                              <label className="block min-w-0 text-xs font-medium">
                                {text.paymentReference} <span className="text-destructive">*</span>
                                <Input className="mt-1 h-9 min-w-0 bg-field text-base pointer-coarse:text-base lg:text-xs" maxLength={500} value={form.paymentReference} disabled={mutationBusy !== null} onChange={(event) => setForm((current) => ({ ...current, paymentReference: event.target.value }))} />
                              </label>
                            </div>
                          </section>
                        ) : null}

                        {postValidation.length ? (
                          <ShellBanner tone="warning">{postValidation.map((code) => text.validation[code]).join(" ")}</ShellBanner>
                        ) : null}
                        {mutationError ? <ShellBanner tone="error">{mutationError}</ShellBanner> : null}
                        {successMessage ? <div role="status" className="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-700 dark:border-emerald-900 dark:bg-emerald-500/10 dark:text-emerald-300">{successMessage}</div> : null}

                        <div className="grid min-w-0 gap-3 rounded-lg border border-border/70 bg-card p-3">
                          <Button type="button" className="min-h-10 w-full pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" data-action="write" disabled={readOnly || !decisionReady || postValidation.length > 0 || (selected.paid_by === "agency" && !selected.paid_by_submitter && paidOnRefused) || mutationBusy !== null} onClick={() => void postExpense()}>
                            {mutationBusy === "post" ? <Loader2 className="size-4 animate-spin" /> : <CheckCircle2 className="size-4" />}
                            {text.approve}
                          </Button>
                          <div className="border-t border-border/60 pt-3">
                            <label className="block text-xs font-medium">
                              {text.rejectReason} <span className="text-destructive">*</span>
                              <textarea
                                className="mt-1 min-h-24 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50 pointer-coarse:text-base lg:text-sm"
                                maxLength={2000}
                                placeholder={text.rejectPlaceholder}
                                value={rejectReason}
                                disabled={readOnly || mutationBusy !== null}
                                onChange={(event) => setRejectReason(event.target.value)}
                              />
                            </label>
                            <Button type="button" variant="destructive" className="mt-2 min-h-10 w-full pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" data-action="write" disabled={readOnly || !decisionReady || !validateExpenseRejection(rejectReason) || mutationBusy !== null} onClick={() => void rejectExpense()}>
                              {mutationBusy === "reject" ? <Loader2 className="size-4 animate-spin" /> : <XCircle className="size-4" />}
                              {text.reject}
                            </Button>
                          </div>
                        </div>
                      </>
                    ) : null}

                    {selected.external_invoice ? (
                      <section className="rounded-lg border border-emerald-200 bg-emerald-50/60 p-3 dark:border-emerald-900 dark:bg-emerald-500/5">
                        <h3 className="text-sm font-semibold"><SectionHeading icon={FileInput}>{text.externalInvoice}</SectionHeading></h3>
                        <div className="mt-2 grid gap-2 text-xs sm:grid-cols-2">
                          <div className="min-w-0"><span className="block text-muted-foreground">ID</span><span className="block break-all font-mono">{selected.external_invoice.id}</span></div>
                          <div><span className="block text-muted-foreground">{text.invoiceStatus}</span>{externalInvoiceCodeLabel("status", selected.external_invoice.status, lang)}</div>
                          <div><span className="block text-muted-foreground">{text.payer}</span>{externalInvoiceCodeLabel("paid_by", selected.external_invoice.paid_by, lang)}</div>
                          <div><span className="block text-muted-foreground">{text.settlementStatus}</span>{externalInvoiceCodeLabel("settlement_status", selected.external_invoice.settlement_status, lang)}</div>
                        </div>
                        {selected.order_id ? <StaffLink to={`/orders/${selected.order_id}`} className="mt-3 inline-block text-xs font-medium text-primary hover:underline">{text.order}: {selected.order_number || selected.order_id}</StaffLink> : null}
                      </section>
                    ) : null}

                    {selected.status === "posted" ? (
                      <section className="rounded-lg border border-destructive/30 bg-destructive/5 p-3">
                        <h3 className="flex items-center gap-2 text-sm font-semibold">
                          <SectionHeading icon={Undo2}>{text.reverseTitle}</SectionHeading>
                        </h3>
                        <p className="mt-1 text-xs text-muted-foreground">{text.reverseDescription}</p>
                        {!queue?.complete ? <div className="mt-3"><ShellBanner tone="error">{text.decisionBlocked}</ShellBanner></div> : null}
                        <div className="mt-3 grid gap-3">
                          <label className="block text-xs font-medium">
                            {text.reverseDate} <span className="text-destructive">*</span>
                            <GuardedDateInput
                              className="mt-1 h-9 bg-field text-base pointer-coarse:text-base lg:text-xs"
                              min={selected.expense_date}
                              max={today}
                              value={reversedOn}
                              disabled={readOnly || mutationBusy !== null}
                              onRefusedChange={setReversedOnRefused}
                              onChange={(event) => setReversedOn(event.target.value)}
                            />
                          </label>
                          <label className="block text-xs font-medium">
                            {text.reverseReason} <span className="text-destructive">*</span>
                            <textarea
                              className="mt-1 min-h-24 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50 pointer-coarse:text-base lg:text-sm"
                              maxLength={2000}
                              placeholder={text.reversePlaceholder}
                              value={reverseReason}
                              disabled={readOnly || mutationBusy !== null}
                              onChange={(event) => setReverseReason(event.target.value)}
                            />
                          </label>
                          {reversedOn && (reversedOn < selected.expense_date || reversedOn > today) ? (
                            <ShellBanner tone="warning">{text.reverseDateInvalid}</ShellBanner>
                          ) : null}
                          <Button
                            type="button"
                            variant="destructive"
                            className="w-full"
                            data-action="write"
                            disabled={readOnly || !reverseReady || mutationBusy !== null}
                            onClick={() => void reverseExpense()}
                          >
                            {mutationBusy === "reverse" ? <Loader2 className="size-4 animate-spin" /> : <Undo2 className="size-4" />}
                            {text.reverse}
                          </Button>
                        </div>
                      </section>
                    ) : null}

                    {selected.status !== "pending_review" && mutationError ? <ShellBanner tone="error">{mutationError}</ShellBanner> : null}
                    {selected.status !== "pending_review" && successMessage ? <div role="status" className="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-700 dark:border-emerald-900 dark:bg-emerald-500/10 dark:text-emerald-300">{successMessage}</div> : null}

                    <section className="rounded-lg border border-border/70 bg-card p-3">
                      <h3 className="text-sm font-semibold"><SectionHeading icon={History}>{text.history}</SectionHeading></h3>
                      <ol className="mt-3 space-y-3">
                        {selected.history.map((event) => (
                          <li key={`${event.action}:${event.created_at ?? ""}:${event.actor.id ?? event.actor.display_name ?? ""}:${event.reason ?? ""}`} className="relative border-l border-border pl-3 text-xs">
                            <div className="flex flex-wrap items-center justify-between gap-1">
                              <span className="font-semibold">{event.action === "submitted" ? text.submitted : statusLabel(event.action)}</span>
                              <span className="text-muted-foreground">{formatDateTime(event.created_at)}</span>
                            </div>
                            <div className="mt-0.5 text-muted-foreground">{event.actor.display_name || "—"}</div>
                            {event.reason ? <p className="mt-1 whitespace-pre-wrap break-words"><span className="text-muted-foreground">{text.reason}: </span>{event.reason}</p> : null}
                          </li>
                        ))}
                      </ol>
                    </section>
                  </div>
                </div>
              </div>
            </>
          ) : null}
        </DialogContent>
      </Dialog>
    </section>
  );
}
