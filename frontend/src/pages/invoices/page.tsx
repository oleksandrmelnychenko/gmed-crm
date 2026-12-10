import { ServiceDay } from "@/pages/invoices/ui/service-day";
import { SectionHeading } from "@/components/ui/section-heading";
import { hasFormChanges } from "@/lib/form-changes";
import { moneyInputMessage, moneyInputProblem, moneyInputText, parseMoneyInput, roundCents } from "@/lib/money";
import { MoneyInput } from "@/components/ui/money-input";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import {
  Ban,
  BookOpen,
  Building2,
  ChartColumn,
  NotebookPen,
  ContactRound,
  Wallet,
  ReceiptText,
  CreditCard,
  FileBadge2,
  ClipboardCheck,
  FileMinus,
  WalletCards,
  Undo2,
  Banknote,
  Calculator,
  UsersRound,
  ListOrdered,
  BellRing,
  Files,
  FileSearch,
  type LucideIcon,
  ListChecks,
  ArrowUpRight,
  Download,
  Eye,
  FileText,
  FileWarning,
  ConciergeBell,
  ShoppingBasket,
  FileUp,
  FileInput,
  FileOutput,
  Landmark,
  Pencil,
  LoaderCircle,
  Plus,
  RefreshCw,
  Search,
  Send,
  Trash2,
  X,
  CircleAlert,
  PencilLine,
} from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";
import { PdfFileIcon } from "@/components/pdf-file-icon";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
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
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import {
  Banner as ShellBanner,
  PageHeader,
  StatusBadge,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import { agencyServiceNameLabel, agencyServiceUnitShortCount } from "@/lib/agency-service-labels";
import { appDateKey, appDateKeyOf } from "@/lib/app-time-zone";
import { clearApiCache } from "@/lib/api";
import { PaymentMethodWithMark } from "@/components/mollie-mark";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { IssuerTaxRegistrationBanner } from "@/components/issuer-tax-registration-banner";
import { PdfPreview } from "@/components/pdf-pages-preview";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { fetchDocumentBlob, openDocumentPreview, pdfPreviewBlob } from "@/pages/documents/data/document-api";
import { describeCashMovement } from "@/pages/company-finance/table-model";
import { splitOrderBasketItem } from "@/pages/orders/data/order-basket-api";
import { seedTaxProfileNameByText, seedTaxProfileText } from "@/lib/tax-profile-labels";
import { InvoiceImportSheet } from "./ui/invoice-import-sheet";
import { IncomingInvoices } from "./ui/incoming-invoices";
import { CounterpartyOrderLink } from "./ui/counterparty-order-link";
import { TerminationSettlementQueue } from "./termination-settlement/queue";
import { ConciergeBillingQueue, useConciergeBillingQueueCount } from "./concierge-billing/queue";
import { BasketBillingQueue, useBasketBillingQueueCount } from "./basket-billing/queue";
import { canReadBasketBillingQueue } from "./basket-billing/model";
import { canReadConciergeBillingQueue, conciergeQueueBadge } from "./concierge-billing/model";
import { PaymentEditForm } from "./ui/payment-edit-form";
import { PaymentCategorySplit } from "./ui/payment-category-split";
import {
  categoriesForPaymentCorrection,
  paymentSplitOffered,
  paymentSplitPayload,
  paymentSplitProblem,
  paymentSplitSummary,
  type PaymentSplitValues,
} from "./model/payment-split";
import { CreditNoteForm, CreditNoteLinesSummary } from "./ui/credit-note-form";
import {
  creditedSupplierCostGross,
  creditNoteLimit,
  creditNoteSelectionPayload,
  effectiveCreditNoteSelection,
  previewCreditNote,
} from "./model/credit-note";
import { CREDIT_TRANSFER_METHOD, creditablePrepayments, overpaymentConfirmed, paymentOverpayment } from "./model/overpayment";
import { CreditBalancePanel } from "./ui/credit-balance-panel";
import { CreateInvoiceDialog } from "./ui/create-invoice-dialog";
import { finalOrderServicesPayload, formatQuantity } from "./model/final-invoice";
import { InvoiceLineComment } from "./ui/invoice-line-comment";
import { DatevWorkspace } from "./datev/workspace";
import { invoiceCreationErrorMessage } from "./model/billing-release";
import {
  automaticDunningNote,
  dunningBlockReason,
  dunningCreditNotice,
  dunningDeadlineHint,
  dunningDeadlineRunning,
  dunningErrorKey,
  dunningOverrideCopy,
  isDunningDeadlineError,
} from "./model/invoice-dunning";
import { buildPaymentCorrectionPayload, canCorrectPayment } from "./model/payment-correction";
import {
  creditNoteReleases,
  invoiceListAmounts,
  paymentCorrectionLimit,
} from "./model/invoice-amounts";
import {
  invoiceDetailHasUnsavedInput,
  newCreditNoteDraft,
  newPaymentDraft,
  newRefundDraft,
  useDraftWithBaseline,
  type InvoicePrepaymentDraft,
} from "./model/invoice-detail-drafts";
import { zugferdErrorMessage } from "./model/zugferd";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  useLang,
  type TranslationKey,
} from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { PatientInvoicesPage } from "@/pages/patients/portal-invoices-page";
import { usePatientDetailLabels } from "@/pages/patients/model/detail-model";
import { organisationAfterTypedName } from "@/pages/orders/model/order-payer";
import { fetchCompanyFinancialAccounts } from "@/pages/company-finance/data";
import {
  localizeReceiptAccountError,
  receiptAccounts,
  suggestedReceiptAccountId,
} from "@/pages/company-finance/payment-account";
import type { CompanyFinancialAccount } from "@/pages/company-finance/types";
import { cn } from "@/lib/utils";
import {
  dunningLevelTone,
  invoiceTypeTone,
  statusBadgeClass,
} from "./appearance/status-appearance";
import {
  applyInvoicePrepayment,
  closeAdvanceRest,
  createInvoiceCreditNote,
  createInvoicePayment,
  createInvoiceRefund,
  createDunningEvent,
  createInvoice,
  fetchAccountingLedger,
  fetchAccountingLedgerExportBlob,
  fetchCreditNotePdfBlob,
  fetchInvoiceLookups,
  fetchDunningLetterBlob,
  fetchInvoicePdfBlob,
  fetchInvoiceZugferdXmlBlob,
  fetchCreditNoteZugferdXmlBlob,
  fetchInvoiceWorkspace,
  fetchInvoices,
  releaseInvoicePrepayment,
  correctInvoicePayment,
  reverseInvoicePayment,
  reverseInvoiceCreditNote,
  reverseInvoiceRefund,
  searchInvoiceRecipientDirectory,
  updateInvoiceInternalNote,
  updateInvoiceLineComments,
  updateInvoicePayer,
  updateInvoiceStatus,
  updateInvoiceVisibility,
  deleteInvoiceDraft,
} from "./data/invoice-api";
import { DraftInvoiceEditorDialog } from "./ui/draft-invoice-editor";
import { InternalNoteEditor } from "@/components/internal-note-editor";
import { recordLoadErrorText } from "@/lib/section-load-error";
import {
  DEFAULT_FILTERS,
  DEFAULT_INVOICE_PAGE_SIZE,
  INVOICE_STATUSES,
  INVOICE_FILTER_STATUSES,
  invoiceListFilterQuery,
  invoiceListFiltersFromUrl,
  invoiceDisplayStatus,
  activeDunningBlock,
  statusChangeReasonKind,
  canPickInvoiceStatus,
  INVOICE_TYPES,
  NEW_INVOICE_TYPES,
  blankCreateForm,
  buildInvoicesPath,
  parseCreatedWithinDays,
  buildSearchParams,
  createInvoiceLineSelection,
  advancePrepaymentDueDate,
  effectiveAdvanceBasis,
  invoiceLineSelectionPayload,
  isOverageOnlyInvoice,
  isClosingFinalPossible,
  interimServiceSplits,
  isInvoiceSelectionValid,
  formatCurrency,
  formatDate,
  formatDateTime,
  invoiceToStatusForm,
  statusFormChanges,
  statusFormEdited,
  invoiceToPayerForm,
  invoiceToVisibilityForm,
  invoiceDisplayNumber,
  invoiceDisplayQuoteNumber,
  invoiceIssuedAt,
  invoiceStatusFormProblem,
  canStornoInvoice,
  isInvoiceReleased,
  canEditInvoiceDueDate,
  invoiceRecipientAddressLines,
  payerFormToPayload,
  knownPayerRole,
  payerRoleLabel,
  invoicePaidByOtherThanRecipient,
  invoicePayerRelationshipLabel,
  invoiceSubjectName,
  isCounterpartyInvoice,
  payerRelationOptionLabel,
  recipientEntityTypeLabel,
  invoicesPermissions,
  isCoveredByPrepaymentOnly,
  prepaymentLockedByFinal,
  nextDunningLevel,
  dunningLetterFileName,
} from "./model/invoice-model";
import {
  invoiceConfirmationField,
  invoiceReleaseWarningText,
  localizeInvoiceError,
} from "./model/invoice-errors";
import { GuardedDateInput } from "./ui/guarded-date-input";
import { ReleaseDueDateField } from "./ui/release-due-date-field";
import { createDocumentTermsPayload, paymentMethodLabel } from "./model/document-terms";
import { DunningBlockPanel, StornoDocumentCard } from "./ui/invoice-corrections-panel";
import type {
  AccountingEntry,
  AccountingLedgerPayload,
  AccountingMonthlyItem,
  CreateForm,
  DunningEvent,
  DunningForm,
  Filters,
  InvoiceItem,
  InvoiceCreditNoteTransaction,
  InvoiceLineItem,
  InvoicePaymentTransaction,
  InvoiceRefundTransaction,
  InvoiceStatus,
  InvoiceType,
  OrderOption,
  PayerForm,
  PatientOption,
  QuoteOption,
  RecipientDirectoryItem,
  StatusForm,
  VisibilityForm,
} from "./model/types";
const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;
/** The note the server books with a Mollie payment made through the link on the PDF (`online_payment.rs`). */
const MOLLIE_PAY_LINK_NOTE = "Online-Zahlung über Mollie (Zahlungslink ohne Anmeldung)";
const INVOICE_DEFAULT_FROZEN_COLUMNS = ["invoice_number", "patient_name"];
/** Amount cells wrap their sub-lines instead of cutting them (QA C-3). */
const INVOICE_AMOUNT_CELL_CLASS = "min-w-0";

/**
 * A small line under an amount ("в т.ч. предоплата 500,00 €"): the label may
 * wrap, the amount never breaks, so a cell never shows a cut, different-looking
 * number (QA C-3). The row grows with the extra line.
 */
function InvoiceSubAmount({
  label,
  leadingAmount,
  amount,
  title,
  className,
}: {
  label: string;
  /** An amount shown before the label, e.g. «1.182,55 € − кредит-ноты». */
  leadingAmount?: string;
  amount: string;
  title?: string;
  className?: string;
}) {
  return (
    <span
      className={cn("block whitespace-normal font-sans break-words text-xs text-muted-foreground", className)}
      title={title ?? (leadingAmount ? `${leadingAmount} ${label} ${amount}` : `${label} ${amount}`)}
      data-testid="invoice-sub-amount"
    >
      {leadingAmount ? (
        <>
          <span className="money whitespace-nowrap">{leadingAmount}</span>{" "}
        </>
      ) : null}
      {label}{" "}
      <span className="money whitespace-nowrap">{amount}</span>
    </span>
  );
}
// The patient id and the quote repeat what the patient and order columns say;
// hidden by default so the amounts come into view without sideways scrolling.
const INVOICE_DEFAULT_HIDDEN_COLUMNS = ["patient_pid", "quote_number"];
const INVOICE_MAX_FROZEN_COLUMNS = 3;
const ACCOUNTING_DEFAULT_FROZEN_COLUMNS = ["entry_date", "description"];
const ACCOUNTING_MAX_FROZEN_COLUMNS = 3;

type InvoiceWorkspaceState = {
  invoices: InvoiceItem[];
  invoicePage: number;
  invoiceTotal: number;
  invoiceTotalPages: number;
  patients: PatientOption[];
  orders: OrderOption[];
  quotes: QuoteOption[];
  listBusy: boolean;
  listError: string | null;
  optionsError: string | null;
  optionsBusy: boolean;
  selectedInvoiceId: string;
  detail: InvoiceItem | null;
  dunningEvents: DunningEvent[];
  paymentTransactions: InvoicePaymentTransaction[];
  creditNoteTransactions: InvoiceCreditNoteTransaction[];
  refundTransactions: InvoiceRefundTransaction[];
  detailBusy: boolean;
  detailError: string | null;
  reloadToken: number;
  accountingYear: string;
  accountingLedger: AccountingLedgerPayload | null;
  accountingBusy: boolean;
  accountingError: string | null;
};

type InvoiceWorkspacePatch =
  | Partial<InvoiceWorkspaceState>
  | ((current: InvoiceWorkspaceState) => Partial<InvoiceWorkspaceState>);

function invoiceWorkspaceReducer(
  state: InvoiceWorkspaceState,
  patch: InvoiceWorkspacePatch,
): InvoiceWorkspaceState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

const INVOICE_STATUS_LABEL_KEYS = {
  draft: "revenue_invoice_status_draft",
  sent: "revenue_invoice_status_sent",
  partially_paid: "revenue_invoice_status_partially_paid",
  paid: "revenue_invoice_status_paid",
  overdue: "revenue_invoice_status_overdue",
  cancelled: "revenue_invoice_status_cancelled",
  credited: "revenue_invoice_status_credited",
  advance_covered: "revenue_invoice_status_advance_covered",
  advance_set_off: "revenue_invoice_status_advance_set_off",
} satisfies Partial<Record<string, TranslationKey>>;

const INVOICE_TYPE_LABEL_KEYS = {
  advance: "revenue_invoice_type_advance",
  interim: "revenue_invoice_type_interim",
  final: "revenue_invoice_type_final",
} satisfies Partial<Record<string, TranslationKey>>;

const DUNNING_LEVEL_LABEL_KEYS = {
  first: "revenue_dunning_level_first",
  second: "revenue_dunning_level_second",
  collections: "revenue_dunning_level_collections",
} satisfies Partial<Record<string, TranslationKey>>;

const ACCOUNTING_DIRECTION_LABEL_KEYS = {
  income: "revenue_accounting_direction_income",
  expense: "revenue_accounting_direction_expense",
} satisfies Partial<Record<string, TranslationKey>>;

const ACCOUNTING_CATEGORY_LABEL_KEYS = {
  service_revenue: "revenue_accounting_category_service_revenue",
  cost_passthrough_revenue: "revenue_accounting_category_cost_passthrough_revenue",
  patient_credit: "finance_accounting_category_patient_credit",
  provider_expense: "revenue_accounting_category_provider_expense",
} satisfies Partial<Record<string, TranslationKey>>;

const REDACTION_REASON_LABEL_KEYS = {
  invoice_hidden_from_patient: "revenue_invoices_redaction_invoice_hidden",
  amounts_hidden_from_patient: "revenue_invoices_redaction_amounts_hidden",
  line_items_hidden_from_patient: "revenue_invoices_redaction_line_items_hidden",
} satisfies Partial<Record<string, TranslationKey>>;

const VAT_SOURCE_LABEL_KEYS = {
  catalog: "finance_catalog_vat_source_catalog",
  tax_profile: "finance_catalog_vat_source_tax_profile",
  manual: "finance_catalog_vat_source_manual",
  legacy: "finance_catalog_vat_source_legacy",
  // A receipt re-billed as a pass-through cost (QA 2026-11-16 B-1).
  pass_through: "finance_catalog_vat_source_pass_through",
} satisfies Partial<Record<string, TranslationKey>>;

const STAFF_INVOICE_REALTIME_EVENTS = [
  "invoice.created",
  "invoice.status_changed",
  "invoice.payment_recorded",
  "invoice.payment_reversed",
  "invoice.refund_recorded",
  "invoice.refund_reversed",
  "invoice.credit_note_created",
  "invoice.credit_note_reversed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "document.payment_proof_uploaded",
  "provider_payment.recorded",
  "provider_payment.reversed",
] as const;

function quoteOptionLabel(quote: QuoteOption) {
  return [
    quote.quote_number,
    quote.patient_name,
    quote.order_number,
    quote.patient_pid,
  ]
    .filter((value) => value.trim().length > 0)
    .join(" | ");
}

function cappedPrepaymentAmount(available: unknown, balanceDue: unknown) {
  const availableAmount = Number(available ?? 0);
  const balanceAmount = Number(balanceDue ?? 0);
  if (!Number.isFinite(availableAmount) || !Number.isFinite(balanceAmount)) return "";
  // Prefilled the way staff type it ("1.234,56" form, owner 2026-11-11).
  return moneyInputText(Math.max(0, Math.min(availableAmount, balanceAmount)));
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

// The URL as it is now. React Router hands a functional `setSearchParams` the
// params of the render that made the setter, and it commits navigations in a
// transition: «Из DATEV» clicked while «Исходящие» still rendered was undone
// when that render's page effect wrote its older URL back (CI nightly
// 2026-12-10). Every URL write on this page patches this instead.
function liveSearchParams() {
  return new URLSearchParams(window.location.search);
}

function triggerBlobDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

async function downloadInvoicePdf(
  invoiceId: string,
  filename: string,
  fallbackFilename: string,
) {
  const blob = await fetchInvoicePdfBlob(invoiceId);
  triggerBlobDownload(blob, filename || fallbackFilename);
}

/** Anchor of the credit note section the status dialog of a paid invoice points to. */
const INVOICE_CREDIT_NOTE_SECTION_ID = "invoice-credit-note-section";

async function downloadCreditNotePdf(invoiceId: string, creditNoteId: string, documentNumber: string) {
  const blob = await fetchCreditNotePdfBlob(invoiceId, creditNoteId);
  triggerBlobDownload(blob, `RECHNUNGSKORREKTUR-${documentNumber || creditNoteId}.pdf`);
}

/** E-invoice XML of a credit note or its reversal (owner 2026-11-17). */
async function downloadCreditNoteZugferdXml(invoiceId: string, creditNoteId: string, documentNumber: string) {
  const blob = await fetchCreditNoteZugferdXmlBlob(invoiceId, creditNoteId);
  triggerBlobDownload(blob, `${documentNumber || creditNoteId}-factur-x.xml`);
}

async function downloadDunningLetter(invoiceId: string, dunningEventId: string, filename: string) {
  const blob = await fetchDunningLetterBlob(invoiceId, dunningEventId);
  triggerBlobDownload(blob, filename);
}

async function downloadInvoiceZugferdXml(invoiceId: string, invoiceNumber: string) {
  const blob = await fetchInvoiceZugferdXmlBlob(invoiceId);
  triggerBlobDownload(blob, `${invoiceNumber || "invoice"}-factur-x.xml`);
}

async function downloadAccountingLedgerExport(year: string, currency: string) {
  const blob = await fetchAccountingLedgerExportBlob(year, currency);
  triggerBlobDownload(blob, `accounting-ledger-${year}.csv`);
}

type InvoiceUiState = {
  createOpen: boolean;
  createForm: CreateForm;
  createBusy: boolean;
  createError: string | null;
  statusForm: StatusForm;
  statusBusy: boolean;
  statusError: string | null;
  statusDialogOpen: boolean;
  visibilityForm: VisibilityForm;
  visibilityBusy: boolean;
  visibilityError: string | null;
  visibilityDialogOpen: boolean;
  payerForm: PayerForm;
  payerBusy: boolean;
  payerError: string | null;
  payerDialogOpen: boolean;
  dunningBusy: boolean;
  dunningError: string | null;
  dunningForm: DunningForm;
  dunningDialogOpen: boolean;
};

type InvoiceUiAction =
  | { type: "patch"; value: Partial<InvoiceUiState> }
  | { type: "update"; updater: (state: InvoiceUiState) => InvoiceUiState };

type InvoiceCreateSeed = {
  quoteId: string;
  invoiceType: InvoiceType;
  open: boolean;
};

function createInvoiceUiState(seed: InvoiceCreateSeed): InvoiceUiState {
  return {
    createOpen: seed.open,
    createForm: { ...blankCreateForm(seed.quoteId), invoiceType: seed.invoiceType },
    createBusy: false,
    createError: null,
    statusForm: { status: "draft", dueDate: "", notes: "", reason: "" },
    statusBusy: false,
    statusError: null,
    statusDialogOpen: false,
    visibilityForm: {
      portalVisible: true,
      hideAmountsFromPatient: false,
      lineItemsVisibleToPatient: true,
      pdfVisibleToPatient: true,
      visibilityNote: "",
    },
    visibilityBusy: false,
    visibilityError: null,
    visibilityDialogOpen: false,
    payerForm: {
      payerPatientRelationId: "",
      payerPatientPid: "",
      payerRole: "",
      contactName: "",
      isOrganisation: false,
      organisationTouched: false,
      contactEmail: "",
      contactPhone: "",
      contactRelationship: "",
      addressSupplement: "",
      addressStreet: "",
      addressZip: "",
      addressCity: "",
      addressCountry: "",
      notes: "",
    },
    payerBusy: false,
    payerError: null,
    payerDialogOpen: false,
    dunningBusy: false,
    dunningError: null,
    dunningForm: { note: "" },
    dunningDialogOpen: false,
  };
}

function invoiceUiReducer(state: InvoiceUiState, action: InvoiceUiAction): InvoiceUiState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    default:
      return state;
  }
}

function createInvoiceUiFieldAction<K extends keyof InvoiceUiState>(
  field: K,
  value: SetStateAction<InvoiceUiState[K]>,
): InvoiceUiAction {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (current: InvoiceUiState[K]) => InvoiceUiState[K])(currentValue)
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}

function useStaffInvoicesPageContent() {
  const { patientRelationTypeLabel } = usePatientDetailLabels();
  const { t, lang } = useLang();
  const [searchParams, setSearchParams] = useSearchParams();
  const { user } = useAuth();
  const { staffGo, canStaffPath } = useStaffNavigate();
  const [importOpen, setImportOpen] = useState(false);
  const datevActive = searchParams.get("source") === "datev";
  const incomingActive = searchParams.get("source") === "incoming";
  const settlementsActive = searchParams.get("source") === "settlements";
  const conciergeActive = searchParams.get("source") === "concierge";
  const basketsActive = searchParams.get("source") === "baskets";
  // On a phone the source strip scrolls sideways: the active tab is brought
  // into view when the page opens on it or switches to it (QA T8-17).
  const sourceStripRef = useRef<HTMLDivElement | null>(null);
  const activeSource = searchParams.get("source") ?? "";
  useEffect(() => {
    const active = sourceStripRef.current?.querySelector<HTMLElement>('[data-workspace-tab][aria-current="page"]');
    if (active && typeof active.scrollIntoView === "function") {
      active.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [activeSource]);
  const datevDemo = searchParams.get("datev_mode") === "demo";
  const access = invoicesPermissions(user);
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const [overpaymentAcceptedFor, setOverpaymentAcceptedFor] = useState<string | null>(null);
  const [accountingCurrency, setAccountingCurrency] = useState("EUR");
  // A release warning waiting for billing's confirmation.
  const [statusConfirmation, setStatusConfirmation] = useState<{
    field: string;
    message: string;
    confirmed: Record<string, boolean>;
  } | null>(null);
  const formatMoney = (value: unknown, currency = "EUR") => formatCurrency(value, locale, currency);
  const text = {
    accessDenied: t.invoices_workspace_access_denied,
    workspaceKicker: t.invoices_workspace_kicker,
    refresh: t.invoices_workspace_refresh,
    newInvoice: t.invoices_workspace_new_invoice,
    grossTotal: t.invoices_workspace_gross_total,
    grossTotalDescription: t.invoices_workspace_gross_total_description,
    openBalance: t.invoices_workspace_open_balance,
    openBalanceDescription: t.invoices_workspace_open_balance_description,
    quotesReady: t.invoices_workspace_quotes_ready,
    quotesReadyDescription: t.invoices_workspace_quotes_ready_description,
    accountingTitle: t.invoices_workspace_accounting_title,
    refreshLedger: t.invoices_workspace_refresh_ledger,
    exportCsv: t.invoices_workspace_export_csv,
    cashIncome: t.invoices_workspace_cash_income,
    cashExpense: t.invoices_workspace_cash_expense,
    euerSurplus: t.invoices_workspace_euer_surplus,
    costPassthroughRevenue: t.invoices_workspace_cost_passthrough_revenue,
    noAccountingEntries: t.invoices_workspace_no_accounting_entries,
    noAccountingEntriesDescription: t.invoices_workspace_no_accounting_entries_description,
    noOrder: t.invoices_workspace_no_order,
    noPatient: t.invoices_workspace_no_patient,
    net: t.invoices_workspace_net,
    gross: t.invoices_workspace_gross,
    monthlyEuer: t.invoices_workspace_monthly_euer,
    noCashMovement: t.invoices_workspace_no_cash_movement,
    income: t.invoices_workspace_income,
    expense: t.invoices_workspace_expense,
    surplus: t.invoices_workspace_surplus,
    searchPlaceholder: t.invoices_workspace_search_placeholder,
    allOrders: t.invoices_workspace_all_orders,
    allQuotes: t.invoices_workspace_all_quotes,
    emptyInvoicesDescription: t.invoices_workspace_empty_invoices_description,
    balance: t.invoices_workspace_balance,
    pageLabel: t.invoices_workspace_page_label,
    invoiceCount: t.invoices_workspace_invoice_count,
    previous: t.invoices_workspace_previous,
    next: t.invoices_workspace_next,
    createQuoteSection: t.revenue_invoices_section_quote,
    invoiceSettingsSection: t.revenue_invoices_section_invoice_settings,
    selectedQuoteSnapshot: t.invoices_workspace_selected_quote_snapshot,
    chooseQuote: t.invoices_workspace_choose_quote,
    notes: t.invoices_workspace_notes,
    billingNotePlaceholder: t.invoices_workspace_billing_note_placeholder,
    detailSheetDescription: t.invoices_workspace_detail_sheet_description,
    noInvoiceSelected: t.invoices_workspace_no_invoice_selected,
    noInvoiceSelectedDescription: t.invoices_workspace_no_invoice_selected_description,
    invoiceOverview: t.invoices_workspace_invoice_overview,
    invoiceOverviewDescription: t.invoices_workspace_invoice_overview_description,
    previewPdf: t.invoices_workspace_preview_pdf,
    downloadPdf: t.invoices_workspace_download_pdf,
    balanceDue: t.invoices_workspace_balance_due,
    linkedContextDescription: t.invoices_workspace_linked_context_description,
    quotes: t.invoices_workspace_quotes,
    documents: t.invoices_workspace_documents,
    saveInvoice: t.invoices_workspace_save_invoice,
    dunningTitle: t.invoices_workspace_dunning_title,
    dunningDescription: t.invoices_workspace_dunning_description,
    dunningHistory: t.invoices_workspace_dunning_history,
    dunningAction: t.invoices_workspace_dunning_action,
    dunningSentAt: t.invoices_workspace_dunning_sent_at,
    dunningResponsible: t.invoices_workspace_dunning_responsible,
    dunningBalanceDue: t.invoices_workspace_dunning_balance_due,
    createDunning: t.invoices_workspace_create_dunning,
    noDunningEvents: t.invoices_workspace_no_dunning_events,
    noDunningEventsDescription: t.invoices_workspace_no_dunning_events_description,
    nextEscalation: t.invoices_workspace_next_escalation,
    completed: t.invoices_workspace_completed,
    balancePrefix: t.invoices_workspace_balance_prefix,
    dunningNote: t.invoices_workspace_dunning_note,
    dunningPlaceholder: t.invoices_workspace_dunning_placeholder,
    noFurtherEscalation: t.invoices_workspace_no_further_escalation,
    lineItems: t.invoices_workspace_line_items,
    lineItemsDescription: t.invoices_workspace_line_items_description,
    noLineItems: t.invoices_workspace_no_line_items,
    noLineItemsDescription: t.invoices_workspace_no_line_items_description,
    quantity: t.invoices_workspace_quantity,
    unit: t.invoices_workspace_unit,
    supportingDocuments: t.invoices_workspace_supporting_documents,
    supportingDocumentsDescription: t.invoices_workspace_supporting_documents_description,
    noSupportingDocuments: t.invoices_workspace_no_supporting_documents,
    noSupportingDocumentsDescription: t.invoices_workspace_no_supporting_documents_description,
    linkedOrderDocument: t.invoices_workspace_linked_order_document,
    openDocuments: t.invoices_workspace_open_documents,
    pdfOpenError: t.invoices_workspace_pdf_open_error,
    pdfDownloadError: t.invoices_workspace_pdf_download_error,
    system: t.invoices_workspace_system,
    statsSentWord: t.invoices_workspace_stats_sent_word,
    statsPaidWord: t.invoices_workspace_stats_paid_word,
    pageOf: t.invoices_workspace_page_of,
    linkedOrder: t.invoices_workspace_linked_order,
    originalDocument: lang === "de" ? "Original" : "Оригинал",
    ledgerDate: t.revenue_invoices_ledger_date,
    ledgerDirection: t.revenue_invoices_ledger_direction,
    ledgerEntry: t.revenue_invoices_ledger_entry,
    ledgerCategory: t.revenue_invoices_ledger_category,
    ledgerPeriod: t.revenue_invoices_ledger_period,
    vatSource: t.revenue_invoices_vat_source,
    invoiceLines: lang === "de" ? "Rechnungspositionen" : "Позиции счета",
    invoiceLinesDescription:
      lang === "de"
        ? "Positionen und Mengen für diese Rechnung auswählen. Preise, Beschreibung und USt. bleiben als Snapshot erhalten."
        : "Выберите позиции и количество для этого счёта. Цена, описание и НДС сохраняются как снимок.",
    selectionNet: lang === "de" ? "Netto" : "Нетто",
    selectionVat: lang === "de" ? "Umsatzsteuer" : "НДС",
    selectionGross: lang === "de" ? "Zahlbetrag brutto" : "К оплате брутто",
    advanceVatTitle:
      lang === "de" ? "Vorauszahlung inklusive Umsatzsteuer" : "Предоплата с учетом НДС",
    advanceVatDescription:
      lang === "de"
        ? "Der Patient zahlt den Bruttobetrag: ausgewählter Nettowert plus Umsatzsteuer. Dieser Bruttobetrag steht später zur Anrechnung auf Rechnungen bereit."
        : "Пациент оплачивает сумму брутто: выбранная сумма нетто плюс НДС. Именно сумма брутто затем доступна для зачета в последующих счетах.",
    selectAllLines: lang === "de" ? "Alle Positionen" : "Все позиции",
    prepayment: lang === "de" ? "Vorauszahlung" : "Предоплата",
    prepaymentApplied:
      lang === "de" ? "Angerechnete Vorauszahlung" : "Зачтенная предоплата",
    applyPrepayment:
      lang === "de" ? "Vorauszahlung anrechnen" : "Зачесть предоплату",
    availableAdvance:
      lang === "de" ? "Verfügbare Vorauszahlung" : "Доступная предоплата",
    amountToApply: lang === "de" ? "Anzurechnender Bruttobetrag" : "Сумма зачета брутто",
    payments: lang === "de" ? "Zahlungseingänge" : "Поступления по счёту",
    recordPayment: lang === "de" ? "Zahlung erfassen" : "Записать платёж",
    draftHiddenFromPortal:
      lang === "de" ? "Erst nach dem Ausstellen sichtbar" : "Появится после выпуска счёта",
    payerLockedAfterRelease:
      lang === "de"
        ? "Der Zahler steht auf der ausgestellten Rechnung. Für einen anderen Zahler die Rechnung stornieren und neu ausstellen."
        : "Плательщик указан в выпущенном счёте. Чтобы сменить плательщика, отмените счёт и выпустите новый.",
    recipientLockedAfterRelease:
      lang === "de"
        ? "Der Rechnungsempfänger steht auf der ausgestellten Rechnung. Für einen anderen Empfänger die Rechnung stornieren und neu ausstellen."
        : "Получатель указан в выпущенном счёте. Чтобы сменить получателя, отмените счёт и выпустите новый.",
    payerRole: lang === "de" ? "Rechnungsempfänger" : "Получатель счёта",
    // Counterparty invoices: no patient behind the recipient (QA T5-07).
    recipientAddress: lang === "de" ? "Rechnungsanschrift" : "Адрес в счёте",
    recipientNotes: lang === "de" ? "Notizen zum Rechnungsempfänger" : "Примечания по получателю счёта",
    saveRecipient: lang === "de" ? "Empfänger speichern" : "Сохранить получателя",
    payerRoleContractingParty:
      lang === "de" ? "Rechnungsempfänger ist Vertragspartner" : "Получатель счёта — сторона договора",
    payerRoleRecipientOnly:
      lang === "de" ? "Nur Rechnungsempfänger, es zahlt {name}" : "Только получатель счёта, платит {name}",
    payerRoleCostBearer:
      lang === "de"
        ? "Abweichender Rechnungsempfänger (Zahler/in)"
        : "Другой получатель счёта (сторонний плательщик)",
    payerRoleInvoiceAddress:
      lang === "de"
        ? "Rechnungsanschrift (keine Kostenübernahme)"
        : "Адрес для счёта (без принятия расходов)",
    payerRoleUnset: lang === "de" ? "Bei Ausstellung prüfen" : "Проверить при выпуске",
    // Owner 2026-11-10 (QA D-02): another name at that address is a third party.
    payerRoleInvoiceAddressHint:
      lang === "de"
        ? "„Rechnungsanschrift“ ist der Vertragspartner selbst ({party}) unter einer anderen Anschrift. Steht dort ein anderer Name, verlangt die Ausstellung dieselben Unterlagen wie für eine zahlende dritte Person: die unterschriebene Kostenübernahmeerklärung und den Ausweis (bei einer Organisation den Registerauszug)."
        : "«Адрес для счёта» — это сама сторона договора ({party}) по другому адресу. Если указано другое имя, для выпуска счёта потребуются те же документы, что и для стороннего плательщика: подписанная Kostenübernahmeerklärung и удостоверение личности (для организации — выписка из реестра).",
    payerNameRequired:
      lang === "de"
        ? "Bitte angeben, wer die Rechnung erhält: einen Angehörigen, einen Patienten (Patientennummer) oder einen Namen. Soll der Patient selbst die Rechnung erhalten, die Auswahl „Rechnungsempfänger“ auf „Bei Ausstellung prüfen“ zurücksetzen."
        : "Укажите, кто получает счёт: родственника, пациента (номер пациента) или имя. Если счёт получает сам пациент, верните в поле «Получатель счёта» значение «Проверить при выпуске».",
    recipientEmail: lang === "de" ? "E-Mail für Rechnungen" : "E-mail для счетов",
    recipientVatId: lang === "de" ? "USt-IdNr." : "USt-IdNr. (ИНН НДС)",
    recipientTaxNumber: lang === "de" ? "Steuernummer" : "Steuernummer (налоговый номер)",
    payerPatientPid: lang === "de" ? "Zahler ist Patient (Patientennummer)" : "Плательщик — пациент (номер пациента)",
    payerPatient: lang === "de" ? "Zahler (Patient)" : "Плательщик (пациент)",
    serviceRecipient: lang === "de" ? "Leistungsempfänger" : "Получатель услуг",
    releaseChecks: lang === "de" ? "Vor der Ausstellung prüfen" : "Проверить перед выпуском",
    confirmAndRelease: lang === "de" ? "Bestätigen und fortfahren" : "Подтвердить и продолжить",
    paymentEntry: lang === "de" ? "Zahlungseingang" : "Поступление",
    paymentAmount: lang === "de" ? "Eingang brutto" : "Сумма брутто",
    paymentMethod: lang === "de" ? "Zahlungsart" : "Способ оплаты",
    paymentReference: lang === "de" ? "Referenz" : "Референс",
    paymentDate: lang === "de" ? "Eingangsdatum" : "Дата поступления",
    // Journal remark of one payment; not the invoice's internal note.
    paymentNote: lang === "de" ? "Interner Vermerk zur Zahlung" : "Комментарий к оплате (для сотрудников)",
    importedOpeningPaymentNote:
      lang === "de"
        ? "Übernommener Anfangsbestand der Zahlungen"
        : "Перенесённый начальный остаток оплаты",
    noPayments: lang === "de" ? "Noch keine Zahlungen erfasst." : "Платежей ещё нет.",
    reversal: lang === "de" ? "Stornierung" : "Сторнирование",
    reversePayment: lang === "de" ? "Zahlung stornieren" : "Сторнировать платёж",
    reversalReason: lang === "de" ? "Stornogrund" : "Причина сторнирования",
    reversed: lang === "de" ? "Storniert" : "Сторнирован",
    correctionNotePrefix: lang === "de" ? "Korrektur: " : "Исправление: ",
    refunds: lang === "de" ? "Rückzahlungen" : "Возвраты",
    recordRefund: lang === "de" ? "Rückzahlung erfassen" : "Записать возврат",
    refundEntry: lang === "de" ? "Rückzahlung" : "Возврат",
    refundAmount: lang === "de" ? "Rückzahlung brutto" : "Сумма возврата брутто",
    refundDate: lang === "de" ? "Auszahlungsdatum" : "Дата возврата",
    refundReason: lang === "de" ? "Grund der Rückzahlung" : "Причина возврата",
    refundNote: lang === "de" ? "Interner Vermerk zur Rückzahlung" : "Комментарий к возврату (для сотрудников)",
    noRefunds: lang === "de" ? "Noch keine Rückzahlungen." : "Возвратов пока нет.",
    reverseRefund: lang === "de" ? "Rückzahlung stornieren" : "Сторнировать возврат",
    paymentMethods: {
      bank_transfer: lang === "de" ? "Überweisung" : "Банковский перевод",
      card: lang === "de" ? "Karte" : "Карта",
      cash: lang === "de" ? "Bar" : "Наличные",
      direct_debit: lang === "de" ? "Lastschrift" : "Прямое списание",
      cheque: lang === "de" ? "Scheck" : "Чек",
      other: lang === "de" ? "Sonstige" : "Другое",
      legacy_import: lang === "de" ? "Übernommener Bestand" : "Перенесённый остаток",
      credit_transfer: t.finance_payment_method_credit_transfer,
      mollie: lang === "de" ? "Online" : "Онлайн",
    } as Record<string, string>,
    sendDunning: (level: string) => t.invoices_workspace_send_dunning.replace("{level}", level),
  };
  const invoiceColumnGroups = {
    identity: t.revenue_table_group_identity,
    context: t.revenue_table_group_context,
    status: t.revenue_table_group_status,
    finance: t.revenue_table_group_finance,
    audit: t.revenue_table_group_audit,
  };
  const accountingColumnGroups = {
    accounting: t.revenue_table_group_accounting,
    context: t.revenue_table_group_context,
    finance: t.revenue_table_group_finance,
    audit: t.revenue_table_group_audit,
  };
  const invoiceStatusLabel = (status: string) =>
    formatEnumLabelFromKeys(status, INVOICE_STATUS_LABEL_KEYS, t);
  const invoiceTypeLabel = (invoiceType: string) =>
    formatEnumLabelFromKeys(invoiceType, INVOICE_TYPE_LABEL_KEYS, t);
  const dunningLevelLabel = (level: string) =>
    formatEnumLabelFromKeys(level, DUNNING_LEVEL_LABEL_KEYS, t);
  const accountingDirectionLabel = (direction: string) =>
    formatEnumLabelFromKeys(direction, ACCOUNTING_DIRECTION_LABEL_KEYS, t);
  const accountingCategoryLabel = (category: string) =>
    formatEnumLabelFromKeys(category, ACCOUNTING_CATEGORY_LABEL_KEYS, t);
  const redactionReasonLabel = (reason: string | null | undefined) =>
    formatEnumLabelFromKeys(reason, REDACTION_REASON_LABEL_KEYS, t);
  // A line billed from the estimate takes its VAT from there (QA T7-07).
  const vatSourceLabel = (source: string | null | undefined) =>
    source === "quote"
      ? lang === "de" ? "Angebot" : "Предложение"
      : formatEnumLabelFromKeys(source, VAT_SOURCE_LABEL_KEYS, t);
  const taxProfileLabel = (
    name: string | null | undefined,
    key: string | null | undefined,
    source: string | null | undefined,
  ) => {
    const trimmedName = name?.trim();
    // Seeded profiles carry English names ("Standard VAT"); shown in the UI
    // language like in the finance catalogue (QA D-12/D-44).
    if (trimmedName) {
      return seedTaxProfileText(key, trimmedName, "name", lang)
        ?? seedTaxProfileNameByText(trimmedName, lang)
        ?? trimmedName;
    }
    // A pass-through line bills 0 % of its own; a profile key without a
    // name says nothing more (QA T7-07).
    if (source === "pass_through") return vatSourceLabel(source);
    if (key?.trim()) return formatUnknownValue(key, t);
    if (source === "quote") return lang === "de" ? "Angebot" : "Предложение";
    if (source?.trim()) return vatSourceLabel(source);
    return text.vatSource;
  };
  const canLoadOrderOptions = hasCapability(user, "orders.view") && access.canCreate;
  const currentYear = appDateKey().slice(0, 4);
  const canLoadQuoteOptions = hasCapability(user, "contracts.view");

  const initialPatientId = searchParams.get("patient") ?? "";
  const initialOrderId = searchParams.get("order") ?? "";
  const initialQuoteId = searchParams.get("quote") ?? "";
  const initialInvoiceId = searchParams.get("invoice") ?? "";
  const requestedInvoiceType = searchParams.get("invoice_type") as InvoiceType | null;
  // `?invoice_type=interim` starts an interim invoice again (owner 2026-11-18).
  const initialInvoiceType = requestedInvoiceType && NEW_INVOICE_TYPES.includes(requestedInvoiceType)
    ? requestedInvoiceType
    : "final";
  const initialCreateOpen = searchParams.get("create") === "1";
  const initialPage = Math.max(1, Number(searchParams.get("page") ?? "1") || 1);

  // A dashboard counter opens the list filtered like the counter (QA 2026-11-12,
  // B S3-4); search, status, category and type stay in the URL over a reload
  // (QA T4-06).
  const initialListFilters = invoiceListFiltersFromUrl(searchParams);
  const createdWithinDays = parseCreatedWithinDays(searchParams.get("created_within_days"));
  // «Запрошенные авансы» of the Billing home: open advance invoices (release QA 2026-11-13, C F2).
  const openAdvances = searchParams.get("open_advances") === "1";
  const [filters, setFilters] = useState<Filters>({ ...DEFAULT_FILTERS, ...initialListFilters, patientId: initialPatientId, orderId: initialOrderId, quoteId: initialQuoteId });
  const [workspaceState, dispatchWorkspaceState] = useReducer(
    invoiceWorkspaceReducer,
    undefined,
    () => ({
      invoices: [],
      invoicePage: initialPage,
      invoiceTotal: 0,
      invoiceTotalPages: 1,
      patients: [],
      orders: [],
      quotes: [],
      listBusy: false,
      listError: null,
      optionsError: null,
      optionsBusy: true,
      selectedInvoiceId: initialInvoiceId,
      detail: null,
      dunningEvents: [],
      paymentTransactions: [],
      creditNoteTransactions: [],
      refundTransactions: [],
      detailBusy: false,
      detailError: null,
      reloadToken: 0,
      accountingYear: currentYear,
      accountingLedger: null,
      accountingBusy: false,
      accountingError: null,
    }),
  );
  const {
    invoices,
    invoicePage,
    invoiceTotal,
    invoiceTotalPages,
    patients,
    orders,
    quotes,
    listBusy,
    listError,
    optionsError,
    optionsBusy,
    selectedInvoiceId,
    detail,
    dunningEvents,
    paymentTransactions,
    creditNoteTransactions,
    refundTransactions,
    detailBusy,
    detailError,
    reloadToken,
    accountingYear,
    accountingLedger,
    accountingBusy,
    accountingError,
  } = workspaceState;
  // Concierge services ready to bill (owner 2026-11-12, decision 8): the tab
  // badge counts them; the open list refreshes the number.
  const conciergeQueueCount = useConciergeBillingQueueCount(reloadToken);
  const [conciergeQueueLiveCount, setConciergeQueueLiveCount] = useState<number | null>(null);
  const conciergeBadge = conciergeQueueBadge(conciergeQueueLiveCount ?? conciergeQueueCount);
  // Orders whose basket waits for an invoice (owner 2026-12-03).
  const basketQueueCount = useBasketBillingQueueCount(reloadToken);
  const [basketQueueLiveCount, setBasketQueueLiveCount] = useState<number | null>(null);
  // The open list counts live; closed, its last number is stale.
  const basketBadge = conciergeQueueBadge(
    (basketsActive ? basketQueueLiveCount : null) ?? basketQueueCount,
  );
  // "Refunds to the patient" lists money paid out. Moving credit to another
  // invoice is shown under the credit balance, not as a refund (QA D3-05).
  const cashRefundTransactions = refundTransactions.filter(
    (refund) => refund.payment_method !== CREDIT_TRANSFER_METHOD,
  );
  const setInvoicePage = (nextValue: SetStateAction<number>) => {
    dispatchWorkspaceState((current) => ({
      invoicePage:
        typeof nextValue === "function"
          ? nextValue(current.invoicePage)
          : nextValue,
    }));
  };
  const setReloadToken = (nextValue: SetStateAction<number>) => {
    dispatchWorkspaceState((current) => ({
      reloadToken:
        typeof nextValue === "function"
          ? nextValue(current.reloadToken)
          : nextValue,
    }));
  };
  const setSelectedInvoiceId = (nextValue: SetStateAction<string>) => {
    dispatchWorkspaceState((current) => ({
      selectedInvoiceId:
        typeof nextValue === "function"
          ? nextValue(current.selectedInvoiceId)
          : nextValue,
    }));
  };
  const setDetail = (nextValue: SetStateAction<InvoiceItem | null>) => {
    dispatchWorkspaceState((current) => ({
      detail:
        typeof nextValue === "function"
          ? nextValue(current.detail)
          : nextValue,
    }));
  };
  const setDunningEvents = (nextValue: SetStateAction<DunningEvent[]>) => {
    dispatchWorkspaceState((current) => ({
      dunningEvents:
        typeof nextValue === "function"
          ? nextValue(current.dunningEvents)
          : nextValue,
    }));
  };
  const setDetailError = (nextValue: SetStateAction<string | null>) => {
    dispatchWorkspaceState((current) => ({
      detailError:
        typeof nextValue === "function"
          ? nextValue(current.detailError)
          : nextValue,
    }));
  };
  const setAccountingYear = (nextValue: SetStateAction<string>) => {
    dispatchWorkspaceState((current) => ({
      accountingYear:
        typeof nextValue === "function"
          ? nextValue(current.accountingYear)
          : nextValue,
    }));
  };
  const setAccountingError = (nextValue: SetStateAction<string | null>) => {
    dispatchWorkspaceState((current) => ({
      accountingError:
        typeof nextValue === "function"
          ? nextValue(current.accountingError)
          : nextValue,
    }));
  };
  const [
    {
      createOpen,
      createForm,
      createBusy,
      createError,
      statusForm,
      statusBusy,
      statusError,
      statusDialogOpen,
      visibilityForm,
      visibilityBusy,
      visibilityError,
      visibilityDialogOpen,
      payerForm,
      payerBusy,
      payerError,
      payerDialogOpen,
      dunningBusy,
      dunningError,
      dunningForm,
      dunningDialogOpen,
    },
    dispatchInvoiceUiState,
  ] = useReducer(invoiceUiReducer, {
    quoteId: initialQuoteId,
    invoiceType: initialInvoiceType,
    open: initialCreateOpen,
  }, createInvoiceUiState);
  const setInvoiceUiField = <K extends keyof InvoiceUiState>(
    field: K,
    value: SetStateAction<InvoiceUiState[K]>,
  ) => dispatchInvoiceUiState(createInvoiceUiFieldAction(field, value));
  const setCreateOpen = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("createOpen", value);
  const setCreateForm = (value: SetStateAction<CreateForm>) =>
    setInvoiceUiField("createForm", value);
  const setCreateBusy = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("createBusy", value);
  const setCreateError = (value: SetStateAction<string | null>) =>
    setInvoiceUiField("createError", value);
  const setStatusForm = (value: SetStateAction<StatusForm>) =>
    setInvoiceUiField("statusForm", value);
  const setStatusBusy = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("statusBusy", value);
  const setStatusError = (value: SetStateAction<string | null>) =>
    setInvoiceUiField("statusError", value);
  // Cancelling an issued invoice asks once more before the Storno document
  // is made (QA 2026-11-10, D-13).
  const [stornoConfirmOpen, setStornoConfirmOpen] = useState(false);
  // The status form as the dialog opened with it (QA T4-13, T5-30).
  const [statusOpenedForm, setStatusOpenedForm] = useState<StatusForm | null>(null);
  const setStatusDialogOpen = (value: SetStateAction<boolean>) => {
    const nextOpen = typeof value === "function" ? value(statusDialogOpen) : value;
    // A pending confirmation belongs to the attempt in the open dialog.
    setStatusConfirmation(null);
    if (!nextOpen) {
      // Discarded edits must not survive across close/reopen or bypass statusFormEdited.
      setStornoConfirmOpen(false);
      setStatusError(null);
      setStatusOpenedForm(null);
      if (detail) {
        setStatusForm(invoiceToStatusForm(detail));
      }
    }
    setInvoiceUiField("statusDialogOpen", nextOpen);
  };
  const openStatusDialog = (form: StatusForm) => {
    setStatusError(null);
    setStatusConfirmation(null);
    setStornoConfirmOpen(false);
    setStatusForm(form);
    setStatusOpenedForm(form);
    setStatusDialogOpen(true);
  };
  const setVisibilityForm = (value: SetStateAction<VisibilityForm>) =>
    setInvoiceUiField("visibilityForm", value);
  const setVisibilityBusy = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("visibilityBusy", value);
  const setVisibilityError = (value: SetStateAction<string | null>) =>
    setInvoiceUiField("visibilityError", value);
  const setVisibilityDialogOpen = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("visibilityDialogOpen", value);
  const setPayerForm = (value: SetStateAction<PayerForm>) =>
    setInvoiceUiField("payerForm", value);
  const setPayerBusy = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("payerBusy", value);
  const setPayerError = (value: SetStateAction<string | null>) =>
    setInvoiceUiField("payerError", value);
  const setPayerDialogOpen = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("payerDialogOpen", value);
  const [payerDirectoryQuery, setPayerDirectoryQuery] = useState("");
  const [payerDirectoryItems, setPayerDirectoryItems] = useState<RecipientDirectoryItem[]>([]);
  const [payerDirectoryBusy, setPayerDirectoryBusy] = useState(false);

  useEffect(() => {
    if (!payerDialogOpen || !isCounterpartyInvoice(detail) || !access.canManage) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      setPayerDirectoryBusy(true);
      searchInvoiceRecipientDirectory({ search: payerDirectoryQuery, limit: 20 })
        .then((items) => {
          if (!cancelled) setPayerDirectoryItems(items);
        })
        .catch(() => {
          if (!cancelled) setPayerDirectoryItems([]);
        })
        .finally(() => {
          if (!cancelled) setPayerDirectoryBusy(false);
        });
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [payerDialogOpen, detail, access.canManage, payerDirectoryQuery]);
  const setDunningBusy = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("dunningBusy", value);
  const setDunningError = (value: SetStateAction<string | null>) =>
    setInvoiceUiField("dunningError", value);
  const setDunningForm = (value: SetStateAction<DunningForm>) =>
    setInvoiceUiField("dunningForm", value);
  const setDunningDialogOpen = (value: SetStateAction<boolean>) =>
    setInvoiceUiField("dunningDialogOpen", value);
  const [invoicePdfPreview, setInvoicePdfPreview] = useState<{
    data: ArrayBuffer;
    title: string;
  } | null>(null);
  const [invoicePdfPreviewBusy, setInvoicePdfPreviewBusy] = useState(false);
  const [prepaymentInvoiceId, setPrepaymentInvoiceId] = useState("");
  const [prepaymentAmount, setPrepaymentAmount] = useState("");
  const [prepaymentRequestId, setPrepaymentRequestId] = useState(() => crypto.randomUUID());
  const [prepaymentBusy, setPrepaymentBusy] = useState(false);
  const prepaymentInFlight = useRef(false);
  const [prepaymentError, setPrepaymentError] = useState<string | null>(null);
  const [advanceRestBusy, setAdvanceRestBusy] = useState(false);
  const advanceRestInFlight = useRef(false);
  const [advanceRestError, setAdvanceRestError] = useState<string | null>(null);
  // What the page prefilled for the prepayment; only a change away from it is user input.
  const [prepaymentBaseline, setPrepaymentBaseline] = useState<InvoicePrepaymentDraft>({
    invoiceId: "",
    amount: "",
  });
  const [paymentDraft, setPaymentForm, resetPaymentForm] = useDraftWithBaseline(() =>
    newPaymentDraft(undefined),
  );
  const paymentForm = paymentDraft.draft;
  // The GMED account the receipt is booked on (QA 2026-12-08 T5-02): the
  // suggestion follows the payment method until billing picks one.
  const [paymentAccounts, setPaymentAccounts] = useState<CompanyFinancialAccount[]>([]);
  const [pickedPaymentAccountId, setPickedPaymentAccountId] = useState("");
  // VAT split of a part payment on an advance set by hand (owner 2026-11-15); null = pro rata.
  const [paymentSplit, setPaymentSplit] = useState<PaymentSplitValues | null>(null);
  const [paymentBusy, setPaymentBusy] = useState(false);
  const paymentInFlight = useRef(false);
  const [paymentError, setPaymentError] = useState<string | null>(null);
  // The payment or refund date field shows a date it did not take (a future
  // day): nothing is recorded until it is corrected (QA 2026-11-10, D-05).
  const [paymentDateRefused, setPaymentDateRefused] = useState(false);
  const [refundDateRefused, setRefundDateRefused] = useState(false);
  const [reversingPaymentId, setReversingPaymentId] = useState("");
  const [editingPaymentId, setEditingPaymentId] = useState("");
  const [paymentCorrectionDirty, setPaymentCorrectionDirty] = useState(false);
  const [reversalNote, setReversalNote] = useState("");
  const [creditNoteDraft, setCreditNoteForm, resetCreditNoteForm] = useDraftWithBaseline(() =>
    newCreditNoteDraft(),
  );
  const creditNoteForm = creditNoteDraft.draft;
  // The server's limit (QA D2-01) and, for invoices without creditable
  // lines, credits by amount with the invoice's VAT share (QA D-55).
  const creditNoteLimitGross = creditNoteLimit(detail?.credit_note_limit_gross);
  const creditNoteSelection = useMemo(
    () => effectiveCreditNoteSelection(detail?.creditable_lines, creditNoteLimitGross, creditNoteForm.selection),
    [detail?.creditable_lines, creditNoteLimitGross, creditNoteForm.selection],
  );
  const creditNoteVatRatio = Number(detail?.total_gross) > 0
    ? Number(detail?.total_vat ?? 0) / Number(detail?.total_gross)
    : 0;
  const creditNotePreview = useMemo(
    () => previewCreditNote(detail?.creditable_lines, creditNoteSelection, {
      limit: creditNoteLimitGross,
      vatRatio: creditNoteVatRatio,
    }),
    [detail?.creditable_lines, creditNoteSelection, creditNoteLimitGross, creditNoteVatRatio],
  );
  const [creditNoteBusy, setCreditNoteBusy] = useState(false);
  const creditNoteInFlight = useRef(false);
  const [creditNoteError, setCreditNoteError] = useState<string | null>(null);
  const [creditNoteNotice, setCreditNoteNotice] = useState<string | null>(null);
  const [reversingCreditNoteId, setReversingCreditNoteId] = useState("");
  const [creditNoteReversalReason, setCreditNoteReversalReason] = useState("");
  const [refundDraft, setRefundForm, resetRefundForm] = useDraftWithBaseline(() => newRefundDraft());
  const refundForm = refundDraft.draft;
  const [refundBusy, setRefundBusy] = useState(false);
  const refundInFlight = useRef(false);
  const [refundError, setRefundError] = useState<string | null>(null);
  // An internal note typed in the detail sheet but not saved yet.
  const [internalNoteDirty, setInternalNoteDirty] = useState(false);
  // Draft invoice: «Редактировать» and «Удалить черновик» (owner 2026-11-14).
  const [draftEditorOpen, setDraftEditorOpen] = useState(false);
  const [draftDeleteOpen, setDraftDeleteOpen] = useState(false);
  const [draftDeleteBusy, setDraftDeleteBusy] = useState(false);
  const draftDeleteBusyRef = useRef(false);
  const [draftDeleteError, setDraftDeleteError] = useState<string | null>(null);
  const [reversingRefundId, setReversingRefundId] = useState("");
  const [refundReversalReason, setRefundReversalReason] = useState("");
  const deferredSearch = useDeferredValue(filters.search);
  const effectiveFilters = useMemo(() => ({ ...filters, search: deferredSearch }), [filters, deferredSearch]);

  const syncQuery = (
    patch: Record<string, string | null | undefined>,
    options: { replace?: boolean } = {},
  ) => {
    setSearchParams(() => buildSearchParams(liveSearchParams(), patch), {
      replace: options.replace ?? true,
    });
  };
  // The typed search reaches the URL once typing pauses (QA T4-06).
  const urlSearch = searchParams.get("q") ?? "";
  useEffect(() => {
    if (filters.search.trim() === urlSearch) return;
    const timer = window.setTimeout(() => {
      setSearchParams(
        () => buildSearchParams(liveSearchParams(), invoiceListFilterQuery({ search: filters.search })),
        { replace: true },
      );
    }, 400);
    return () => window.clearTimeout(timer);
  }, [filters.search, urlSearch, setSearchParams]);

  const filteredOrders = useMemo(() => {
    if (!filters.patientId) return orders;
    return orders.filter((order) => order.patient_id === filters.patientId);
  }, [filters.patientId, orders]);

  const filteredQuotes = useMemo(() => {
    return quotes.filter((quote) => {
      if (filters.patientId && quote.patient_id !== filters.patientId) return false;
      if (filters.orderId && quote.order_id !== filters.orderId) return false;
      return true;
    });
  }, [filters.orderId, filters.patientId, quotes]);
  const selectedCreateQuote = useMemo(() => quotes.find((quote) => quote.id === createForm.quoteId) ?? null, [quotes, createForm.quoteId]);
  const createDefaultDueDate = advancePrepaymentDueDate(
    createForm,
    selectedCreateQuote,
    orders.find((order) => order.id === selectedCreateQuote?.order_id)?.prepayment_due_at,
    appDateKey(),
  );
  const anyQuickFilterActive =
    createdWithinDays !== null ||
    openAdvances ||
    filters.search.trim() !== "" ||
    filters.scope !== "" ||
    filters.patientId !== "" ||
    filters.orderId !== "" ||
    filters.quoteId !== "" ||
    filters.status !== "" ||
    filters.invoiceType !== "";
  const invoiceParam = searchParams.get("invoice") ?? "";
  // An invoice opened from code is in the state before it is in the URL.
  // Until the URL moves, it must not clear that invoice again: after a
  // `?create=1…` link («Промежуточный счёт» of a patient) the new draft never
  // opened, so nobody released it and it kept the positions reserved (owner
  // 2026-11-28).
  const invoiceParamRef = useRef(invoiceParam);
  invoiceParamRef.current = invoiceParam;
  const pendingInvoiceRef = useRef<{ id: string; from: string } | null>(null);
  function showInvoice(invoiceId: string, patch: Record<string, string | null> = {}) {
    pendingInvoiceRef.current = { id: invoiceId, from: invoiceParamRef.current };
    setSelectedInvoiceId(invoiceId);
    syncQuery({ ...patch, invoice: invoiceId }, { replace: false });
  }

  useEffect(() => {
    if (!createOpen || !selectedCreateQuote?.line_items.length) return;
    // The quantities staff typed stay; a final invoice line is editable too (owner 2026-11-17).
    if (Object.keys(createForm.lineQuantities).length > 0) return;
    const selection = createInvoiceLineSelection(selectedCreateQuote.line_items, createForm.invoiceType, selectedCreateQuote.delivered_services_outside_quote);
    if (!hasFormChanges({ selectedLineIndexes: createForm.selectedLineIndexes, lineQuantities: createForm.lineQuantities }, selection)) return;
    setCreateForm((current) => ({
      ...current,
      ...selection,
    }));
  }, [createOpen, createForm.invoiceType, createForm.lineQuantities, createForm.selectedLineIndexes, selectedCreateQuote]);

  // The default follows the quote and basis; a date staff typed or cleared stays.
  const appliedDueDateRef = useRef("");
  useEffect(() => {
    if (!createOpen) {
      appliedDueDateRef.current = "";
      return;
    }
    const applied = appliedDueDateRef.current;
    if (createDefaultDueDate === applied) return;
    appliedDueDateRef.current = createDefaultDueDate;
    setCreateForm((current) =>
      !current.dueDate || current.dueDate === applied
        ? { ...current, dueDate: createDefaultDueDate }
        : current,
    );
  }, [createOpen, createDefaultDueDate]);

  // The new invoice's sheet replaces the dialog: a double click left it open,
  // empty, under the sheet (QA 2026-11-01, Y2 B7).
  useEffect(() => {
    if (createOpen && !createBusy && selectedInvoiceId) setCreateOpen(false);
  }, [createOpen, createBusy, selectedInvoiceId]);

  // `?create=1` opens the dialog once: closed in any way, the flag leaves the
  // URL, so a later remount (e.g. after issuing) never reopens it (QA 2026-11-15, A-8).
  const createFlagInUrl = searchParams.get("create") === "1";
  // A `?create=1` link that arrives while the page is already mounted (e.g.
  // «Промежуточный счёт» from a patient with the invoices open) opens the
  // dialog with its type too; before, the flag was dropped unopened (QA
  // 2026-11-19: `?invoice_type=interim` opened the dialog unreliably).
  // Only the flag's arrival opens it: a closed dialog whose flag is still in
  // the URL while other parameters change (the new invoice's `invoice=`)
  // must not reopen (QA 2026-11-15, A-8).
  const createFlagSeenRef = useRef(createFlagInUrl);
  useEffect(() => {
    const arrived = createFlagInUrl && !createFlagSeenRef.current;
    createFlagSeenRef.current = createFlagInUrl;
    if (!createFlagInUrl) return;
    if (arrived && !createOpen) {
      const linkType = searchParams.get("invoice_type") as InvoiceType | null;
      const linkQuoteId = searchParams.get("quote") ?? "";
      setFilters((current) => ({
        ...current,
        patientId: searchParams.get("patient") ?? current.patientId,
        orderId: searchParams.get("order") ?? current.orderId,
        quoteId: linkQuoteId || current.quoteId,
      }));
      setCreateForm({
        ...blankCreateForm(linkQuoteId),
        invoiceType: linkType && NEW_INVOICE_TYPES.includes(linkType) ? linkType : "final",
      });
      setCreateError(null);
      setCreateOpen(true);
      return;
    }
    // The draft just created keeps its `invoice=`: this update is built from
    // the URL of this render and replaced the one that set it, so the new
    // draft did not open after a `?create=1…` link (QA3 B S3).
    if (!createOpen) {
      syncQuery(
        selectedInvoiceId ? { create: null, invoice: selectedInvoiceId } : { create: null },
        { replace: true },
      );
    }
  }, [createOpen, createFlagInUrl, searchParams, selectedInvoiceId]);

  useEffect(() => {
    const firstAvailable = creditablePrepayments(detail?.available_prepayments)[0];
    const prefilled: InvoicePrepaymentDraft = {
      invoiceId: firstAvailable?.invoice_id ?? "",
      amount: firstAvailable
        ? cappedPrepaymentAmount(
            firstAvailable.available_amount,
            detail?.balance_due,
          )
        : "",
    };
    setPrepaymentInvoiceId(prefilled.invoiceId);
    setPrepaymentAmount(prefilled.amount);
    setPrepaymentBaseline(prefilled);
    setPrepaymentRequestId(crypto.randomUUID());
    setPrepaymentError(null);
    setAdvanceRestError(null);
  }, [detail?.id, detail?.available_prepayments]);

  useEffect(() => {
    setCreditNoteNotice(null);
  }, [detail?.id]);

  useEffect(() => {
    // A prefill, not an edit: the open balance received today is the baseline.
    resetPaymentForm(newPaymentDraft(detail?.balance_due));
    setPickedPaymentAccountId("");
    setPaymentSplit(null);
    setPaymentError(null);
    setReversingPaymentId("");
    setReversalNote("");
  }, [detail?.id, detail?.balance_due]);

  const paymentAccountCurrency = detail?.currency;
  useEffect(() => {
    if (!paymentAccountCurrency || !access.canManage) {
      setPaymentAccounts([]);
      return;
    }
    let active = true;
    // Without the list the receipt is booked on the default account.
    void fetchCompanyFinancialAccounts(paymentAccountCurrency, true)
      .then((payload) => { if (active) setPaymentAccounts(payload.items ?? []); })
      .catch(() => { if (active) setPaymentAccounts([]); });
    return () => { active = false; };
  }, [paymentAccountCurrency, access.canManage]);

  async function handleOpenInvoicePdfPreview(invoice: InvoiceItem) {
    setInvoicePdfPreviewBusy(true);
    setDetailError(null);
    try {
      // Drawn by pdf.js: a PDF <iframe> stays blank without the browser's viewer.
      const blob = await pdfPreviewBlob(await fetchInvoicePdfBlob(invoice.id));
      if (!blob) throw new Error(text.pdfOpenError);
      const data = await blob.arrayBuffer();
      setInvoicePdfPreview({
        data,
        title: invoice.invoice_number
          ? `${invoice.invoice_number}.pdf`
          : t.revenue_invoices_pdf_fallback_filename,
      });
    } catch (error) {
      setDetailError(error instanceof Error ? error.message : text.pdfOpenError);
    } finally {
      setInvoicePdfPreviewBusy(false);
    }
  }

  useEffect(() => {
    const pending = pendingInvoiceRef.current;
    if (selectedInvoiceId === invoiceParam) {
      pendingInvoiceRef.current = null;
      return;
    }
    if (pending && pending.id === selectedInvoiceId && pending.from === invoiceParam) return;
    pendingInvoiceRef.current = null;
    setSelectedInvoiceId(invoiceParam);
  }, [invoiceParam, selectedInvoiceId]);

  useDebouncedRealtimeSubscription(STAFF_INVOICE_REALTIME_EVENTS, (_event, events) => {
    if (!access.canView) return;
    clearApiCache("/invoices");
    clearApiCache("/invoices/accounting-ledger");
    for (const event of events) {
      if (event.entity_type === "invoice") {
        clearApiCache(`/invoices/${event.entity_id}`);
      }
    }
    if (selectedInvoiceId) {
      clearApiCache(`/invoices/${selectedInvoiceId}`);
    }
    setReloadToken((current) => current + 1);
  }, 250);

  const invoiceTableColumns: ColumnDef<InvoiceItem>[] = [
      {
        id: "invoice_number",
        label: t.invoices_number,
        accessor: (row) => invoiceDisplayNumber(row, t.revenue_invoices_draft_number),
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        required: true,
        pinned: "left",
        width: 180,
        render: (row) =>
          row.invoice_number ? (
            <span className="font-mono text-xs tracking-[0.14em] text-foreground">
              {row.invoice_number}
            </span>
          ) : (
            <StatusChip className="w-fit">
              <PencilLine aria-hidden="true" className="size-3" />
              {t.revenue_invoices_draft_number}
            </StatusChip>
          ),
      },
      {
        id: "issued_at",
        label: t.invoices_issued_at,
        accessor: (row) => row.issued_at,
        filterType: "date",
        group: "audit",
        sortable: true,
        width: 150,
        render: (row) => formatDateTime(invoiceIssuedAt(row), locale, t.common_not_set),
      },
      {
        id: "patient_name",
        label: lang === "de" ? "Patient / Empfänger" : "Пациент / получатель",
        accessor: (row) => invoiceSubjectName(row, ""),
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        required: true,
        pinned: "left",
        width: 240,
        render: (row) => {
          const subject = invoiceSubjectName(row, t.common_not_set);
          const counterparty = isCounterpartyInvoice(row);
          const entityBadge = counterparty
            ? recipientEntityTypeLabel(
                row.recipient_entity_type ?? row.recipient?.entity_type ?? "custom",
                lang === "de" ? "de" : "ru",
              )
            : null;
          return (
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-mono text-xs text-foreground">{subject}</span>
              {entityBadge ? (
                <Badge variant="outline" className="rounded-full px-1.5 py-0 text-[10px] font-normal">
                  {entityBadge}
                </Badge>
              ) : null}
            </div>
          );
        },
      },
      {
        // Rechnungsempfänger when a payer (relative, another patient or a
        // contact) receives the invoice instead of the patient.
        id: "recipient_name",
        label: text.payerRole,
        accessor: (row) =>
          isCounterpartyInvoice(row) || row.recipient?.is_payer
            ? (row.recipient?.name ?? invoiceSubjectName(row, ""))
            : "",
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        width: 200,
        render: (row) =>
          isCounterpartyInvoice(row) || row.recipient?.is_payer ? (
            <span className="text-xs text-foreground">
              {row.recipient?.name || invoiceSubjectName(row, t.common_not_set)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.invoices_patient}</span>
          ),
      },
      {
        id: "patient_pid",
        label: t.revenue_common_patient_id,
        accessor: (row) => row.patient_pid ?? "",
        sortable: true,
        width: 130,
        render: (row) => (
          <span className="text-xs text-foreground">{row.patient_pid || t.common_not_set}</span>
        ),
      },
      {
        id: "order_number",
        label: t.orders_title,
        // A counterparty invoice shows the order it was earned on.
        accessor: (row) => row.order_number ?? row.related_order_number,
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 180,
        render: (row) => row.order_number ?? row.related_order_number ?? <StatusBadge tone="neutral">{text.noOrder}</StatusBadge>,
      },
      {
        id: "quote_number",
        label: text.createQuoteSection,
        accessor: (row) => invoiceDisplayQuoteNumber(row) ?? "",
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 160,
        render: (row) => invoiceDisplayQuoteNumber(row) ?? t.common_not_set,
      },
      {
        id: "invoice_type",
        label: t.invoices_type,
        accessor: (row) => row.invoice_type,
        filterType: "enum",
        filterOptions: INVOICE_TYPES.map((invoiceType) => ({
          value: invoiceType,
          label: invoiceTypeLabel(invoiceType),
        })),
        group: "status",
        sortable: true,
        width: 140,
        render: (row) => (
          <StatusBadge tone={invoiceTypeTone(row.invoice_type)}>
            {invoiceTypeLabel(row.invoice_type)}
          </StatusBadge>
        ),
      },
      {
        id: "status",
        label: t.invoices_status,
        accessor: (row) => invoiceDisplayStatus(row),
        filterType: "enum",
        filterOptions: INVOICE_FILTER_STATUSES.map((status) => ({
          value: status,
          label: invoiceStatusLabel(status),
        })),
        group: "status",
        sortable: true,
        width: 150,
        render: (row) => (
          <span className="inline-flex flex-wrap items-center gap-1">
            <StatusBadge tone={statusBadgeClass(invoiceDisplayStatus(row))}>
              {invoiceStatusLabel(invoiceDisplayStatus(row))}
            </StatusBadge>
            {activeDunningBlock(row) ? (
              <StatusBadge tone="warning">{t.revenue_invoices_dunning_block}</StatusBadge>
            ) : null}
          </span>
        ),
      },
      {
        id: "due_date",
        label: t.invoices_due_at,
        accessor: (row) => row.due_date ?? "",
        filterType: "date",
        group: "audit",
        sortable: true,
        width: 150,
        render: (row) => formatDate(row.due_date, locale, t.common_not_set),
      },
      // Итого − Оплачено = Баланс on every row (QA D-33): the total after
      // credit notes, paid including the advance money credited into it.
      {
        id: "paid_amount",
        label: lang === "de" ? "Bezahlt / angerechnet" : "Оплачено / зачтено",
        accessor: (row) => invoiceListAmounts(row).settled,
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 150,
        cellClassName: INVOICE_AMOUNT_CELL_CLASS,
        render: (row) => {
          const amounts = invoiceListAmounts(row);
          return (
            <span className="block text-right money text-foreground">
              {formatMoney(amounts.settled, row.currency)}
              {amounts.prepayment > 0 ? (
                <InvoiceSubAmount
                  label={lang === "de" ? "davon Vorauszahlung" : "в т.ч. предоплата"}
                  amount={formatMoney(amounts.prepayment, row.currency)}
                />
              ) : null}
            </span>
          );
        },
      },
      {
        id: "balance_due",
        label: text.balance,
        accessor: (row) => Number(row.balance_due ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 140,
        cellClassName: INVOICE_AMOUNT_CELL_CLASS,
        render: (row) => (
          <span className="block text-right money text-foreground">
            {formatMoney(row.balance_due, row.currency)}
            {Number(row.advance_credit_available ?? 0) > 0 && row.invoice_type !== "final" ? (
              <InvoiceSubAmount
                label={`${t.finance_invoice_amount_to_pay}:`}
                amount={formatMoney(row.amount_to_pay, row.currency)}
                title={t.finance_invoice_advance_credit}
              />
            ) : null}
            {invoiceListAmounts(row).credit > 0 ? (
              <InvoiceSubAmount
                className="text-amber-700"
                label={lang === "de" ? "Guthaben" : "Переплата"}
                amount={formatMoney(invoiceListAmounts(row).credit, row.currency)}
              />
            ) : null}
          </span>
        ),
      },
      {
        id: "total_gross",
        label: t.invoices_total,
        accessor: (row) => invoiceListAmounts(row).total,
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 150,
        cellClassName: INVOICE_AMOUNT_CELL_CLASS,
        render: (row) => {
          const amounts = invoiceListAmounts(row);
          return (
            <span className="block text-right money text-foreground">
              {formatMoney(amounts.total, row.currency)}
              {amounts.credited > 0 ? (
                <InvoiceSubAmount
                  leadingAmount={formatMoney(amounts.issuedTotal, row.currency)}
                  label={`− ${lang === "de" ? "Gutschriften" : "кредит-ноты"}`}
                  amount={formatMoney(amounts.credited, row.currency)}
                />
              ) : null}
            </span>
          );
        },
      },
  ];
  const accountingTableColumns: ColumnDef<AccountingEntry>[] = [
    {
      id: "entry_date",
      label: text.ledgerDate,
      accessor: (row) => row.entry_date,
      filterType: "date",
      group: "audit",
      sortable: true,
      required: true,
      pinned: "left",
      width: 130,
      render: (row) => formatDate(row.entry_date, locale, t.common_not_set),
    },
    {
      id: "direction",
      label: text.ledgerDirection,
      accessor: (row) => row.direction,
      filterType: "enum",
      filterOptions: ["income", "expense"].map((direction) => ({
        value: direction,
        label: accountingDirectionLabel(direction),
      })),
      group: "accounting",
      sortable: true,
      width: 130,
      render: (row) => (
        <StatusBadge tone={row.direction === "income" ? "success" : "error"}>
          {accountingDirectionLabel(row.direction)}
        </StatusBadge>
      ),
    },
    {
      id: "invoice_number",
      label: t.invoices_number,
      accessor: (row) => row.invoice_number ?? row.external_invoice_number ?? "",
      filterType: "text",
      group: "context",
      sortable: true,
      searchable: true,
      width: 260,
      render: (row) => {
        const invoiceNumber = row.invoice_number ?? row.external_invoice_number;
        const canOpenInvoice = Boolean(row.invoice_id);
        const canOpenOriginal = Boolean(row.source_document_id);
        if (!invoiceNumber) return t.common_not_set;

        return (
          <div className="flex min-w-0 items-center gap-1.5">
            {canOpenInvoice || canOpenOriginal ? (
              <button
                type="button"
                className="min-w-0 truncate rounded px-1 py-0.5 text-left font-mono text-xs text-primary underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                title={invoiceNumber}
                onClick={(event) => {
                  event.stopPropagation();
                  if (row.invoice_id) {
                    openInvoice(row.invoice_id);
                  } else if (row.source_document_id) {
                    void openAccountingOriginal(row.source_document_id);
                  }
                }}
              >
                {invoiceNumber}
              </button>
            ) : (
              <span className="min-w-0 truncate font-mono text-xs text-foreground" title={invoiceNumber}>
                {invoiceNumber}
              </span>
            )}
            {row.source_document_id ? (
              <>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-7 shrink-0 gap-1.5 px-2 text-xs"
                title={row.source_document_name ?? text.originalDocument}
                aria-label={`${text.originalDocument}: ${row.source_document_name ?? invoiceNumber}`}
                onClick={(event) => {
                  event.stopPropagation();
                  if (row.source_document_id) {
                    void openAccountingOriginal(row.source_document_id);
                  }
                }}
              >
                <FileText className="size-3.5 text-primary" />
                {text.originalDocument}
              </Button>
              <DocumentSignatureAction documentId={row.source_document_id} title={row.source_document_name ?? invoiceNumber} iconOnly />
              </>
            ) : null}
          </div>
        );
      },
    },
    {
      id: "description",
      label: text.ledgerEntry,
      accessor: (row) => `${describeCashMovement(row.description, lang).label} ${row.description}`,
      filterType: "text",
      group: "accounting",
      sortable: true,
      searchable: true,
      pinned: "left",
      width: 260,
      // Postings store a technical text ("invoice_payment payment INV-…");
      // show the operation the way the company finance page does.
      render: (row) => (
        <span className="block truncate text-xs text-foreground" title={row.description}>
          {describeCashMovement(row.description, lang).label}
        </span>
      ),
    },
    {
      id: "category",
      label: text.ledgerCategory,
      accessor: (row) => accountingCategoryLabel(row.category),
      filterType: "text",
      group: "accounting",
      sortable: true,
      width: 150,
      render: (row) => (
        <span className="block truncate text-xs text-foreground">
          {accountingCategoryLabel(row.category)}
        </span>
      ),
    },
    {
      id: "order_number",
      label: t.orders_title,
      accessor: (row) => row.order_number ?? "",
      filterType: "text",
      group: "context",
      sortable: true,
      searchable: true,
      width: 160,
      render: (row) => row.order_number ?? (row.patient_id && row.external_invoice_id ? <StatusBadge tone="warning">{text.noOrder}</StatusBadge> : text.noOrder),
    },
    {
      id: "patient_name",
      label: t.invoices_patient,
      accessor: (row) => row.patient_name ?? "",
      filterType: "text",
      group: "context",
      sortable: true,
      searchable: true,
      width: 210,
      render: (row) => row.patient_name || text.noPatient,
    },
    {
      id: "patient_pid",
      label: t.revenue_common_patient_id,
      accessor: (row) => row.patient_pid ?? "",
      filterType: "text",
      group: "context",
      sortable: true,
      searchable: true,
      width: 120,
      render: (row) => row.patient_pid || t.common_not_set,
    },
    {
      id: "amount_net",
      label: text.net,
      accessor: (row) => Number(row.amount_net ?? 0),
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 130,
      render: (row) => (
        <span className="block text-right money text-foreground">
          {formatMoney(row.amount_net, row.currency)}
        </span>
      ),
    },
    {
      id: "amount_vat",
      label: t.invoices_vat,
      accessor: (row) => Number(row.amount_vat ?? 0),
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 130,
      render: (row) => (
        <span className="block text-right money text-foreground">
          {formatMoney(row.amount_vat, row.currency)}
        </span>
      ),
    },
    {
      id: "amount_gross",
      label: text.gross,
      accessor: (row) => Number(row.amount_gross ?? 0),
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 140,
      render: (row) => (
        <span className="block text-right money text-foreground">
          {formatMoney(row.amount_gross, row.currency)}
        </span>
      ),
    },
  ];
  const accountingMonthlyTableColumns: ColumnDef<AccountingMonthlyItem>[] = [
    {
      id: "period",
      label: text.ledgerPeriod,
      accessor: (row) => row.period,
      filterType: "text",
      group: "audit",
      sortable: true,
      required: true,
      pinned: "left",
      width: 160,
      // "2026-10" reads "10.2026", like every other date of the app (QA D R-12).
      render: (row) => <span className="text-foreground">{row.period.replace(/^(\d{4})-(\d{2})$/, "$2.$1")}</span>,
    },
    {
      id: "income_gross",
      label: text.income,
      accessor: (row) => Number(row.income_gross ?? 0),
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 170,
      render: (row) => (
        <span className="block text-right money text-foreground">
          {formatMoney(row.income_gross, accountingLedger?.currency ?? accountingCurrency)}
        </span>
      ),
    },
    {
      id: "expense_gross",
      label: text.expense,
      accessor: (row) => Number(row.expense_gross ?? 0),
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 170,
      render: (row) => (
        <span className="block text-right money text-foreground">
          {formatMoney(row.expense_gross, accountingLedger?.currency ?? accountingCurrency)}
        </span>
      ),
    },
    {
      id: "net_surplus",
      label: text.surplus,
      accessor: (row) => Number(row.net_surplus ?? 0),
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 180,
      render: (row) => {
        const value = Number(row.net_surplus ?? 0);
        return (
          <span
            className={cn(
              "block text-right money",
              value > 0 ? "text-emerald-700" : value < 0 ? "text-rose-700" : "text-foreground",
            )}
          >
            {formatMoney(row.net_surplus, accountingLedger?.currency ?? accountingCurrency)}
          </span>
        );
      },
    },
  ];
  const nextDunning = useMemo(() => nextDunningLevel(dunningEvents), [dunningEvents]);
  const dunningRequestPending = useRef(false);
  const dunningBlockKey = dunningBlockReason(
    detailBusy || detailError || detail?.id !== selectedInvoiceId ? null : detail,
  );
  // The next level waits for the deadline of the previous letter; the CEO
  // may send it earlier with a reason (QA D2-06).
  const dunningDeadline = dunningDeadlineRunning(dunningEvents, nextDunning);
  const canOverrideDunningDeadline = user?.role === "ceo";
  const [dunningOverrideReason, setDunningOverrideReason] = useState("");
  const dunningOverrideReady = !dunningDeadline
    || (canOverrideDunningDeadline && dunningOverrideReason.trim().length >= 3);
  const canCreateDunning = access.canManage && !dunningBusy && !dunningBlockKey && Boolean(nextDunning)
    && (!dunningDeadline || canOverrideDunningDeadline);
  const dunningActionLabel = nextDunning === "collections"
    ? t.invoices_workspace_record_collections
    : nextDunning ? text.createDunning : text.noFurtherEscalation;
  const accountingEntries = Array.isArray(accountingLedger?.entries) ? accountingLedger.entries : [];
  const accountingMonthly = Array.isArray(accountingLedger?.monthly) ? accountingLedger.monthly : [];
  const accountingEntriesPagination = useDataTablePagination(
    accountingEntries,
    accountingYear,
  );
  const accountingMonthlyPagination = useDataTablePagination(
    accountingMonthly,
    accountingYear,
  );
  // The invoice whose detail was loaded last: a reload of the same invoice
  // (realtime events of other invoices trigger them) keeps the dunning note
  // being typed (QA 2026-11-15, A-8).
  const loadedInvoiceIdRef = useRef<string | null>(null);
  const statusDialogOpenRef = useRef(statusDialogOpen);
  statusDialogOpenRef.current = statusDialogOpen;
  const payerDialogOpenRef = useRef(payerDialogOpen);
  payerDialogOpenRef.current = payerDialogOpen;
  const visibilityDialogOpenRef = useRef(visibilityDialogOpen);
  visibilityDialogOpenRef.current = visibilityDialogOpen;
  // The invoice the card shows. A reload of it (realtime event, own save)
  // refreshes in place: the loading state unmounted the card, the sheet
  // jumped to the top and open forms lost their input (QA 2026-12-08, T5-08).
  const shownInvoiceIdRef = useRef<string | null>(null);
  shownInvoiceIdRef.current = detail && !detailError ? detail.id : null;
  const keepStatusFormRef = useRef(false);
  const applyLoadedInvoiceDetail = useCallback((
    data: NonNullable<typeof detail>,
    dunning: typeof dunningEvents,
    payments: InvoicePaymentTransaction[],
    creditNotes: InvoiceCreditNoteTransaction[],
    refunds: InvoiceRefundTransaction[],
  ) => {
    // A reload of the same invoice while its status dialog is open keeps the
    // attempt and its refusal: the first «Выставить счёт» refused for a
    // missing country fell back to «Черновик» without the error (QA
    // 2026-11-19). A refusal belongs to the invoice and attempt it was given
    // for: it appeared in the status dialog of the next invoice (QA
    // 2026-11-10, D-11).
    const sameInvoice = loadedInvoiceIdRef.current === data.id;
    if (!(statusDialogOpenRef.current && sameInvoice)) {
      setStatusForm(invoiceToStatusForm(data));
      setStatusError(null);
      setStatusConfirmation(null);
      setStornoConfirmOpen(false);
    }
    // An open recipient or portal dialog of the same invoice keeps what is
    // being typed and its refusal (QA 2026-12-08, T5-08).
    if (!(visibilityDialogOpenRef.current && sameInvoice)) {
      setVisibilityForm(invoiceToVisibilityForm(data));
      setVisibilityError(null);
    }
    if (!(payerDialogOpenRef.current && sameInvoice)) {
      setPayerForm(invoiceToPayerForm(data));
      setPayerError(null);
    }
    if (!sameInvoice) {
      loadedInvoiceIdRef.current = data.id;
      setDunningForm({ note: "" });
      setDunningError(null);
      setDunningOverrideReason("");
      setCreditNoteError(null);
      setRefundError(null);
      setOverpaymentAcceptedFor(null);
      resetCreditNoteForm(newCreditNoteDraft());
      resetRefundForm(newRefundDraft());
      setEditingPaymentId("");
      setPaymentCorrectionDirty(false);
      setReversingCreditNoteId("");
      setCreditNoteReversalReason("");
      setReversingRefundId("");
      setRefundReversalReason("");
    }
    dispatchWorkspaceState({
      detail: data,
      dunningEvents: dunning,
      paymentTransactions: payments,
      creditNoteTransactions: creditNotes,
      refundTransactions: refunds,
      detailError: null,
      detailBusy: false,
    });
  }, [resetCreditNoteForm, resetRefundForm]);

  useEffect(() => {
    let ignore = false;
    async function loadOptions() {
      dispatchWorkspaceState({ optionsBusy: true });
      try {
        const {
          patients: patientsResult,
          orders: ordersResult,
          quotes: quotesResult,
        } = await fetchInvoiceLookups(canLoadOrderOptions, canLoadQuoteOptions);
        if (ignore) return;
        dispatchWorkspaceState({
          patients: patientsResult,
          orders: ordersResult,
          quotes: quotesResult,
          optionsError: null,
          optionsBusy: false,
        });
      } catch (error) {
        if (!ignore) {
          dispatchWorkspaceState({
            optionsError: error instanceof Error ? error.message : t.common_error,
            optionsBusy: false,
          });
        }
      }
    }
    void loadOptions();
    return () => {
      ignore = true;
    };
  }, [canLoadOrderOptions, canLoadQuoteOptions, reloadToken, t.common_error]);

  useEffect(() => {
    let ignore = false;
    async function loadInvoices() {
      dispatchWorkspaceState({ listBusy: true });
      try {
        const data = await fetchInvoices(buildInvoicesPath(effectiveFilters, invoicePage, undefined, createdWithinDays, openAdvances));
        if (!ignore) {
          dispatchWorkspaceState({
            invoices: Array.isArray(data.items) ? data.items : [],
            invoiceTotal: typeof data.total === "number" ? data.total : 0,
            invoiceTotalPages:
              typeof data.total_pages === "number" && data.total_pages > 0
                ? data.total_pages
                : 1,
            invoicePage:
              typeof data.page === "number" && data.page > 0
                ? data.page
                : invoicePage,
            listError: null,
            listBusy: false,
          });
        }
      } catch (error) {
        if (!ignore) {
          dispatchWorkspaceState({
            listError: error instanceof Error ? error.message : t.common_error,
            listBusy: false,
          });
        }
      }
    }
    void loadInvoices();
    return () => {
      ignore = true;
    };
  }, [createdWithinDays, effectiveFilters, invoicePage, openAdvances, reloadToken, t.common_error]);

  // `setSearchParams` changes with every URL change, so this runs after each
  // one: it writes only a page that differs, into the live URL (see liveSearchParams).
  useEffect(() => {
    const page = invoicePage > 1 ? String(invoicePage) : null;
    const live = liveSearchParams();
    if (live.get("page") === page) return;
    setSearchParams(() => buildSearchParams(live, { page }), { replace: true });
  }, [invoicePage, setSearchParams]);

  useEffect(() => {
    if (!selectedInvoiceId) {
      dispatchWorkspaceState({
        detail: null,
        dunningEvents: [],
        paymentTransactions: [],
        creditNoteTransactions: [],
        refundTransactions: [],
        detailError: null,
      });
      return;
    }
    let ignore = false;
    async function loadDetail() {
      if (shownInvoiceIdRef.current !== selectedInvoiceId) {
        dispatchWorkspaceState({ detailBusy: true });
      }
      try {
        const { invoice: data, dunning, payments, creditNotes, refunds } =
          await fetchInvoiceWorkspace(selectedInvoiceId);
        if (!ignore) {
          applyLoadedInvoiceDetail(data, dunning, payments, creditNotes, refunds);
        }
      } catch (error) {
        if (!ignore) {
          dispatchWorkspaceState({
            // Another person's or a missing invoice reads alike, translated
            // (QA 2026-11-12, B S3-2: "Insufficient permissions").
            detailError: recordLoadErrorText(error, lang),
            detailBusy: false,
          });
        }
      }
    }
    void loadDetail();
    return () => {
      ignore = true;
    };
  }, [applyLoadedInvoiceDetail, lang, selectedInvoiceId, reloadToken]);

  useEffect(() => {
    if (!access.canAccounting) {
      dispatchWorkspaceState({
        accountingLedger: null,
        accountingError: null,
        accountingBusy: false,
      });
      return;
    }
    let ignore = false;
    async function loadAccountingLedger() {
      dispatchWorkspaceState({ accountingBusy: true });
      try {
        const data = await fetchAccountingLedger(accountingYear, accountingCurrency);
        if (!ignore) {
          dispatchWorkspaceState({
            accountingLedger: data,
            accountingError: null,
            accountingBusy: false,
          });
        }
      } catch (error) {
        if (!ignore) {
          dispatchWorkspaceState({
            accountingError:
              error instanceof Error ? error.message : t.common_error,
            accountingBusy: false,
          });
        }
      }
    }
    void loadAccountingLedger();
    return () => {
      ignore = true;
    };
  }, [access.canAccounting, accountingYear, accountingCurrency, reloadToken, t.common_error]);

  async function handleCreateInvoice(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (createBusy || optionsBusy || optionsError) return;
    if (!selectedCreateQuote) {
      setCreateError(text.chooseQuote);
      return;
    }
    // An advance invoice bills the order's required prepayment unless staff
    // switched to picking positions (or the order has no prepayment).
    const prepaymentAdvance =
      effectiveAdvanceBasis(createForm, selectedCreateQuote) === "prepayment";
    const overageOnly = isOverageOnlyInvoice(selectedCreateQuote, createForm);
    const closingFinal = isClosingFinalPossible(selectedCreateQuote, createForm);
    const deliveredServices = selectedCreateQuote.delivered_services_outside_quote ?? [];
    if (!prepaymentAdvance && !overageOnly && !closingFinal && !isInvoiceSelectionValid(selectedCreateQuote.line_items, createForm, deliveredServices)) {
      setCreateError(lang === "de" ? "Prüfen Sie die ausgewählten Positionen und Mengen." : "Проверьте выбранные позиции и количество.");
      return;
    }
    setCreateBusy(true);
    setCreateError(null);
    let basketSplit = false;
    try {
      const selectedLines = invoiceLineSelectionPayload(createForm);
      // A period staff entered is sent as entered; left empty, the server
      // computes it (verify2-A S2-4).
      const documentTerms = createDocumentTermsPayload(createForm);
      // An interim billing part of a basket item splits it first: the rest
      // stays in the basket, open or recorded as not billed (owner 2026-12-03).
      for (const split of interimServiceSplits(createForm, deliveredServices)) {
        await splitOrderBasketItem(selectedCreateQuote.order_id, split.orderLeistungId, split.quantity, split.remainder);
        basketSplit = true;
      }
      const created = await createInvoice(createForm.quoteId, prepaymentAdvance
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
            // An interim bills delivered services outside the estimate too (QA3 C S3-13).
            ...(createForm.invoiceType === "final" || createForm.invoiceType === "interim"
              ? { order_services: finalOrderServicesPayload(createForm, deliveredServices) }
              : {}),
          });
      clearApiCache();
      setCreateOpen(false);
      setCreateForm(blankCreateForm(filters.quoteId));
      setCreateError(null);
      setReloadToken((current) => current + 1);
      // Drop the create flag so a remount never reopens the dialog over the new invoice.
      showInvoice(created.id, { create: null });
    } catch (error) {
      setCreateError(invoiceCreationErrorMessage(error, lang, t.common_error));
      // A split is stored even when the invoice is not: the dialog shows the
      // basket as it is now (the item at the billed part, the rest apart).
      if (basketSplit) {
        clearApiCache();
        setReloadToken((current) => current + 1);
      }
    } finally {
      setCreateBusy(false);
    }
  }

  async function handleApplyPrepayment() {
    if (!detail || !prepaymentInvoiceId || !(parseMoneyInput(prepaymentAmount) > 0)) return;
    if (prepaymentBusy || prepaymentInFlight.current) return;
    // Another person's advance is never credited (owner decision
    // 2026-11-12): only the offered advances of the same recipient person.
    if (!creditablePrepayments(detail.available_prepayments).some((item) => item.invoice_id === prepaymentInvoiceId)) return;
    prepaymentInFlight.current = true;
    setPrepaymentBusy(true);
    setPrepaymentError(null);
    try {
      const updated = await applyInvoicePrepayment(detail.id, {
        request_id: prepaymentRequestId,
        advance_invoice_id: prepaymentInvoiceId,
        amount_gross: parseMoneyInput(prepaymentAmount),
      });
      setDetail(updated);
      setPrepaymentRequestId(crypto.randomUUID());
      setReloadToken((current) => current + 1);
    } catch (error) {
      setPrepaymentError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      prepaymentInFlight.current = false;
      setPrepaymentBusy(false);
    }
  }

  async function handleCloseAdvanceRest() {
    if (!detail || advanceRestBusy || advanceRestInFlight.current) return;
    advanceRestInFlight.current = true;
    setAdvanceRestBusy(true);
    setAdvanceRestError(null);
    try {
      await closeAdvanceRest(detail.id);
      setReloadToken((current) => current + 1);
    } catch (error) {
      setAdvanceRestError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      advanceRestInFlight.current = false;
      setAdvanceRestBusy(false);
    }
  }

  const paymentSplitShown = Boolean(
    detail?.invoice_type === "advance"
      && detail.advance_categories
      && !detail.advance_categories.split_frozen
      && paymentSplitOffered(detail.advance_categories.categories, parseMoneyInput(paymentForm.amountGross)),
  );
  const paymentSplitInvalid = paymentSplitShown && paymentSplit !== null
    && paymentSplitProblem(detail?.advance_categories?.categories, parseMoneyInput(paymentForm.amountGross), paymentSplit, lang) !== null;
  const offeredPaymentAccounts = receiptAccounts(paymentAccounts, detail?.currency);
  const paymentAccountId = offeredPaymentAccounts.some((account) => account.id === pickedPaymentAccountId)
    ? pickedPaymentAccountId
    : suggestedReceiptAccountId(paymentAccounts, detail?.currency, paymentForm.paymentMethod);

  async function handleRecordPayment() {
    if (!detail) return;
    // Never a click that does nothing (QA 2026-11-15, A-8): what holds the
    // payment back is said.
    const amountProblem = moneyInputProblem(paymentForm.amountGross) ?? (
      paymentForm.amountGross.trim() === "" ? "not_positive" : null
    );
    if (amountProblem) {
      setPaymentError(moneyInputMessage(amountProblem, lang));
      return;
    }
    if (paymentDateRefused || paymentSplitInvalid) return;
    // A second click before the busy state re-renders the button does nothing;
    // the server also replays a repeated request id instead of booking twice.
    if (paymentInFlight.current) return;
    paymentInFlight.current = true;
    setPaymentBusy(true);
    setPaymentError(null);
    try {
      await createInvoicePayment(detail.id, {
        request_id: paymentForm.requestId,
        amount_gross: parseMoneyInput(paymentForm.amountGross),
        payment_method: paymentForm.paymentMethod,
        payment_reference: paymentForm.paymentReference.trim() || null,
        received_on: paymentForm.receivedOn,
        note: paymentForm.note.trim() || null,
        payer_name: paymentForm.payerName.trim() || null,
        // The notice above the button showed the excess before this click.
        accept_overpayment: overpaymentConfirmed(overpaymentAcceptedFor, paymentForm.amountGross)
          && paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0,
        ...(paymentSplitShown && paymentSplit
          ? { category_split: paymentSplitPayload(detail.advance_categories?.categories, paymentSplit) }
          : {}),
        ...(paymentAccountId ? { financial_account_id: paymentAccountId } : {}),
      });
      setPaymentSplit(null);
      setPickedPaymentAccountId("");
      // The booked payment leaves an empty form (amount, today, bank transfer,
      // no overpayment confirmation), so a second click cannot book it again
      // (QA 2026-11-11, N2). The reload prefills a remaining balance.
      resetPaymentForm(newPaymentDraft(undefined));
      setOverpaymentAcceptedFor(null);
      setReloadToken((current) => current + 1);
    } catch (error) {
      setPaymentError(
        localizeReceiptAccountError(error, lang)
          ?? localizeInvoiceError(error, lang, t.common_error, detail.currency),
      );
    } finally {
      paymentInFlight.current = false;
      setPaymentBusy(false);
    }
  }

  async function handleReversePayment(paymentId: string) {
    if (!detail || !reversalNote.trim() || paymentBusy || paymentInFlight.current) return;
    paymentInFlight.current = true;
    setPaymentBusy(true);
    setPaymentError(null);
    try {
      await reverseInvoicePayment(detail.id, paymentId, {
        reversed_on: appDateKey(),
        note: reversalNote.trim(),
      });
      setReversingPaymentId("");
      setReversalNote("");
      setRefundError(null);
      setReloadToken((current) => current + 1);
    } catch (error) {
      setPaymentError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      paymentInFlight.current = false;
      setPaymentBusy(false);
    }
  }

  async function handleCorrectPayment(
    paymentId: string,
    payload: ReturnType<typeof buildPaymentCorrectionPayload>,
  ) {
    if (!detail || paymentBusy || paymentInFlight.current) return;
    paymentInFlight.current = true;
    setPaymentBusy(true);
    setPaymentError(null);
    try {
      await correctInvoicePayment(detail.id, paymentId, payload);
      setEditingPaymentId("");
      setReloadToken((current) => current + 1);
    } catch (error) {
      setPaymentError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      paymentInFlight.current = false;
      setPaymentBusy(false);
    }
  }

  async function handleCreateCreditNote() {
    if (!detail || creditNotePreview.error || !creditNoteForm.reason.trim() || creditNoteBusy || creditNoteInFlight.current) return;
    creditNoteInFlight.current = true;
    setCreditNoteBusy(true);
    setCreditNoteError(null);
    setCreditNoteNotice(null);
    try {
      const created = (await createInvoiceCreditNote(detail.id, {
        request_id: creditNoteForm.requestId,
        ...creditNoteSelectionPayload(detail.creditable_lines, creditNoteSelection),
        reason: creditNoteForm.reason.trim(),
        issued_on: creditNoteForm.issuedOn,
        // No patient portal behind a counterparty invoice (QA T5-07).
        portal_visible: isCounterpartyInvoice(detail) ? false : creditNoteForm.portalVisible,
      })) as {
        advance_credit_notes?: { document_number: string; invoice_number: string | null; amount_gross: string }[];
      } | null;
      // Credit notes closing the rest of released advances (QA D-63).
      const followUps = created?.advance_credit_notes ?? [];
      if (followUps.length > 0) {
        const listed = followUps
          .map((credit) => `${credit.document_number} (${credit.invoice_number ?? "—"}, ${formatMoney(credit.amount_gross, detail.currency)})`)
          .join(", ");
        setCreditNoteNotice(
          lang === "de"
            ? `Zusätzlich ausgestellt: ${listed}. Das freigewordene Geld der Anzahlung wird zuerst mit dieser Rechnung verrechnet, nur der Rest ist erstattbar.`
            : `Дополнительно выставлено: ${listed}. Освободившиеся деньги аванса сначала зачтены в этот счёт, к возврату только остаток.`,
        );
      }
      resetCreditNoteForm(newCreditNoteDraft());
      setReloadToken((current) => current + 1);
    } catch (error) {
      setCreditNoteError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      creditNoteInFlight.current = false;
      setCreditNoteBusy(false);
    }
  }

  async function handleReverseCreditNote(creditNoteId: string) {
    if (!detail || !creditNoteReversalReason.trim() || creditNoteBusy || creditNoteInFlight.current) return;
    creditNoteInFlight.current = true;
    setCreditNoteBusy(true);
    setCreditNoteError(null);
    try {
      await reverseInvoiceCreditNote(detail.id, creditNoteId, {
        reason: creditNoteReversalReason.trim(),
        issued_on: appDateKey(),
      });
      setReversingCreditNoteId("");
      setCreditNoteReversalReason("");
      setReloadToken((current) => current + 1);
    } catch (error) {
      setCreditNoteError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      creditNoteInFlight.current = false;
      setCreditNoteBusy(false);
    }
  }

  async function handleRecordRefund() {
    if (!detail || !(parseMoneyInput(refundForm.amountGross) > 0) || !refundForm.reason.trim() || refundBusy || refundInFlight.current) return;
    refundInFlight.current = true;
    setRefundBusy(true);
    setRefundError(null);
    try {
      await createInvoiceRefund(detail.id, {
        request_id: refundForm.requestId,
        amount_gross: parseMoneyInput(refundForm.amountGross),
        payment_method: refundForm.paymentMethod,
        payment_reference: refundForm.paymentReference.trim() || null,
        refunded_on: refundForm.refundedOn,
        reason: refundForm.reason.trim(),
        note: refundForm.note.trim() || null,
      });
      resetRefundForm(newRefundDraft());
      setReloadToken((current) => current + 1);
    } catch (error) {
      setRefundError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      refundInFlight.current = false;
      setRefundBusy(false);
    }
  }

  async function handleReverseRefund(refundId: string) {
    if (!detail || !refundReversalReason.trim() || refundBusy || refundInFlight.current) return;
    refundInFlight.current = true;
    setRefundBusy(true);
    setRefundError(null);
    try {
      await reverseInvoiceRefund(detail.id, refundId, {
        reversed_on: appDateKey(),
        reason: refundReversalReason.trim(),
      });
      setReversingRefundId("");
      setRefundReversalReason("");
      // The payment reversal this refund refused can go ahead (QA 2026-11-01, R4-6).
      setPaymentError(null);
      setReloadToken((current) => current + 1);
    } catch (error) {
      setRefundError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      refundInFlight.current = false;
      setRefundBusy(false);
    }
  }

  async function handleReleasePrepayment(allocationId: string) {
    if (!detail || prepaymentBusy || prepaymentInFlight.current) return;
    prepaymentInFlight.current = true;
    setPrepaymentBusy(true);
    setPrepaymentError(null);
    try {
      const updated = await releaseInvoicePrepayment(detail.id, allocationId);
      setDetail(updated);
      setReloadToken((current) => current + 1);
    } catch (error) {
      setPrepaymentError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      prepaymentInFlight.current = false;
      setPrepaymentBusy(false);
    }
  }

  const statusDirty = Boolean(detail && statusFormChanges(statusForm, detail));
  // An open status dialog with input (a Storno reason being typed) survives
  // background reloads of the same invoice (QA 2026-11-19, S2-2).
  keepStatusFormRef.current = Boolean(
    statusDialogOpen && detail && hasFormChanges(statusForm, invoiceToStatusForm(detail)),
  );
  const statusFormProblem = detail
    ? invoiceStatusFormProblem(detail, statusForm, new Date())
    : null;
  // The printed remark is fixed with the release, like the positions.
  const statusNotesLocked = Boolean(detail && isInvoiceReleased(detail));
  const visibilityDirty = Boolean(detail && hasFormChanges(visibilityForm, invoiceToVisibilityForm(detail)));
  const payerDirty = Boolean(detail && hasFormChanges(payerForm, invoiceToPayerForm(detail)));
  // An issued invoice is cancelled with a Storno document that cannot be taken back.
  const stornoNeedsConfirmation = Boolean(
    detail && isInvoiceReleased(detail) && detail.status !== "cancelled" && statusForm.status === "cancelled",
  );
  // Why «record refund» is not available, said next to the button like in
  // the credit-transfer form (QA 2026-11-10, D-12).
  const refundProblem = (() => {
    if (!detail || refundForm.amountGross.trim() === "") return null;
    const amount = parseMoneyInput(refundForm.amountGross);
    const available = Number(detail.refundable_cash_amount ?? 0);
    if (!(amount > 0)) {
      return lang === "de"
        ? "Der Erstattungsbetrag muss größer als null sein."
        : "Сумма возврата должна быть больше нуля.";
    }
    if (amount > available) {
      return lang === "de"
        ? `Der Betrag übersteigt das erstattbare Guthaben (${formatMoney(available, detail.currency)}).`
        : `Сумма больше доступной к возврату переплаты (${formatMoney(available, detail.currency)}).`;
    }
    if (!refundForm.reason.trim()) {
      return lang === "de" ? "Bitte den Grund der Erstattung angeben." : "Укажите причину возврата.";
    }
    return null;
  })();
  // The positions are fixed with the release; until then their remarks can be typed.
  const lineCommentsEditable = Boolean(
    detail && access.canCreate && detail.status === "draft" && !isInvoiceReleased(detail),
  );
  // The detail sheet's inline forms are prefilled and re-prefilled after every
  // save, so compare with those prefills instead of tracking edited fields.
  const detailHasUnsavedInput = invoiceDetailHasUnsavedInput({
    payment: paymentDraft,
    creditNote: creditNoteDraft,
    refund: refundDraft,
    prepayment: {
      draft: { invoiceId: prepaymentInvoiceId, amount: prepaymentAmount },
      baseline: prepaymentBaseline,
    },
    reversalTexts: [reversalNote, creditNoteReversalReason, refundReversalReason],
    paymentCorrectionDirty: editingPaymentId !== "" && paymentCorrectionDirty,
    internalNoteDirty,
  });

  // A draft has no number yet: deleting it frees what it reserved; the server
  // refuses an issued invoice (that one is cancelled with a Storno).
  async function handleDeleteDraft() {
    // Two activations in one tick both see the old state; the ref sends one request (QA T5-38).
    if (!detail || draftDeleteBusy || draftDeleteBusyRef.current) return;
    draftDeleteBusyRef.current = true;
    setDraftDeleteBusy(true);
    setDraftDeleteError(null);
    try {
      await deleteInvoiceDraft(detail.id);
      setDraftDeleteOpen(false);
      setSelectedInvoiceId("");
      setDetail(null);
      // The URL opens the sheet again otherwise, on the deleted draft (QA 2026-11-15, A-4).
      syncQuery({ invoice: null }, { replace: true });
      clearApiCache("/invoices");
      setReloadToken((current) => current + 1);
    } catch (error) {
      setDraftDeleteError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      draftDeleteBusyRef.current = false;
      setDraftDeleteBusy(false);
    }
  }

  async function handleSaveStatus(confirmed: Record<string, boolean> = {}) {
    if (!statusDirty || statusBusy || statusFormProblem) return;
    if (!selectedInvoiceId) return;
    setStatusBusy(true);
    setStatusConfirmation(null);
    try {
      await updateInvoiceStatus(selectedInvoiceId, {
        status: statusForm.status,
        due_date: statusForm.dueDate || null,
        ...(statusNotesLocked ? {} : { notes: statusForm.notes.trim() || null }),
        reason: statusForm.reason.trim() || null,
        ...confirmed,
      });
      setStatusError(null);
      setReloadToken((current) => current + 1);
      setStatusDialogOpen(false);
    } catch (error) {
      // A release warning billing may confirm (minor patient, recipient other
      // than the contracting party, advances of another recipient).
      const field = invoiceConfirmationField(error);
      if (field && !confirmed[field]) {
        setStatusError(null);
        setStatusConfirmation({
          field,
          message: localizeInvoiceError(error, lang, t.common_error, detail?.currency),
          confirmed,
        });
      } else {
        setStatusError(
          localizeInvoiceError(error, lang, t.common_error, detail?.currency, {
            counterparty: isCounterpartyInvoice(detail),
            orderBound: Boolean(detail?.order_id),
          }),
        );
      }
    } finally {
      setStatusBusy(false);
    }
  }

  async function handleSaveVisibility() {
    if (!visibilityDirty || visibilityBusy) return;
    if (!selectedInvoiceId) return;
    setVisibilityBusy(true);
    try {
      await updateInvoiceVisibility(selectedInvoiceId, {
        portal_visible: visibilityForm.portalVisible,
        hide_amounts_from_patient: visibilityForm.hideAmountsFromPatient,
        line_items_visible_to_patient: visibilityForm.lineItemsVisibleToPatient,
        pdf_visible_to_patient: visibilityForm.pdfVisibleToPatient,
        visibility_note: visibilityForm.visibilityNote.trim() || null,
      });
      setVisibilityError(null);
      setReloadToken((current) => current + 1);
      setVisibilityDialogOpen(false);
    } catch (error) {
      setVisibilityError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      setVisibilityBusy(false);
    }
  }

  async function handleSavePayer() {
    if (!payerDirty || payerBusy) return;
    if (!selectedInvoiceId) return;
    // A role without anybody named is dropped by the server: the dialog
    // closed as if it had been saved (QA 2026-11-10, D-13).
    if (
      payerForm.payerRole &&
      !payerForm.payerPatientRelationId &&
      !payerForm.payerPatientPid.trim() &&
      !payerForm.recipientProviderId?.trim() &&
      !payerForm.recipientProviderDoctorId?.trim() &&
      !payerForm.contactName.trim()
    ) {
      setPayerError(text.payerNameRequired);
      return;
    }
    if (payerForm.contactEmail.trim() && !isValidEmailAddress(payerForm.contactEmail)) {
      setPayerError(t.login_error_email_invalid);
      return;
    }
    setPayerBusy(true);
    try {
      const includeCounterpartyFields =
        isCounterpartyInvoice(detail) ||
        Boolean(
          detail?.payer?.vat_id ||
            detail?.payer?.tax_number ||
            detail?.payer?.buyer_reference ||
            payerForm.vatId?.trim() ||
            payerForm.taxNumber?.trim() ||
            payerForm.buyerReference?.trim(),
        );
      await updateInvoicePayer(
        selectedInvoiceId,
        payerFormToPayload(payerForm, { includeCounterpartyFields }),
      );
      setPayerError(null);
      setReloadToken((current) => current + 1);
      setPayerDialogOpen(false);
    } catch (error) {
      setPayerError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      setPayerBusy(false);
    }
  }

  // Rejects with a localized message; the field of the position shows it.
  async function handleSaveLineComment(lineIndex: number, comment: string) {
    if (!selectedInvoiceId) return;
    try {
      await updateInvoiceLineComments(selectedInvoiceId, [
        { line_index: lineIndex, comment: comment || null },
      ]);
    } catch (error) {
      throw new Error(localizeInvoiceError(error, lang, t.common_error), { cause: error });
    }
    clearApiCache();
    setReloadToken((current) => current + 1);
  }

  async function handleCreateDunning() {
    if (!selectedInvoiceId || !nextDunning || !canCreateDunning || dunningRequestPending.current) return;
    if (!dunningOverrideReady) return;
    dunningRequestPending.current = true;
    setDunningBusy(true);
    setDunningError(null);
    try {
      const created = await createDunningEvent(selectedInvoiceId, {
        level: nextDunning,
        note: dunningForm.note.trim() || null,
        ...(dunningDeadline ? { deadline_override_reason: dunningOverrideReason.trim() } : {}),
      });
      setDunningEvents((current) => [...current, created]);
      setDunningForm({ note: "" });
      setDunningOverrideReason("");
      setDunningDialogOpen(false);
      setDunningError(null);
      setReloadToken((current) => current + 1);
    } catch (error) {
      setDunningError(
        isDunningDeadlineError(error)
          ? localizeInvoiceError(error, lang, t.common_error)
          : t[dunningErrorKey(error)],
      );
    } finally {
      dunningRequestPending.current = false;
      setDunningBusy(false);
    }
  }

  function openInvoice(invoiceId: string) {
    showInvoice(invoiceId);
  }

  function openAccountingEntry(entry: AccountingEntry) {
    if (entry.invoice_id) {
      openInvoice(entry.invoice_id);
    } else if (entry.source_document_id) {
      void openAccountingOriginal(entry.source_document_id);
    }
  }

  async function openAccountingOriginal(documentId: string) {
    const standalonePwa = isStandalonePwa();
    const previewWindow = standalonePwa ? null : window.open("", "_blank");
    if (!standalonePwa && !previewWindow) {
      dispatchWorkspaceState({ accountingError: text.pdfOpenError });
      return;
    }
    if (previewWindow) previewWindow.opener = null;
    try {
      if (standalonePwa) {
        const { blob, filename } = await fetchDocumentBlob(documentId, true);
        triggerBlobDownload(blob, filename || `document-${documentId.slice(0, 8)}.pdf`);
      } else {
        await openDocumentPreview(documentId, text.pdfOpenError, previewWindow);
      }
    } catch (error) {
      previewWindow?.close();
      dispatchWorkspaceState({
        accountingError: error instanceof Error ? error.message : text.pdfOpenError,
      });
    }
  }

  if (!access.canView) {
    return (
      <div className="rounded-xl">
        <ShellBanner tone="warning" withIcon>
          {text.accessDenied}
        </ShellBanner>
      </div>
    );
  }

  const paidByOther = invoicePaidByOtherThanRecipient(detail?.payer);
  // A clinic, doctor or contact: recipient wording, no patient portal (QA T5-07).
  const counterpartyDetail = isCounterpartyInvoice(detail);
  const payerSectionTitle = paidByOther || counterpartyDetail ? text.payerRole : t.revenue_invoices_current_payer;

  return (
    <>
      <div className="space-y-5">
        <PageHeader
          title={t.invoices_title}
          actions={(
            <>
              {access.canCreate && !datevActive ? (
                <Button type="button" variant="outline" onClick={() => {
                  // A client created meanwhile is in the dialog's list (QA 2026-10-31, R4-7).
                  clearApiCache();
                  setReloadToken((current) => current + 1);
                  setImportOpen(true);
                }}>
                  <FileUp className="size-4" />
                  {lang === "de" ? "Eingangsrechnung" : "Входящий счёт"}
                </Button>
              ) : null}
              {(access.canCreate || access.canManage) && !datevActive ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5"
                  onClick={() => {
                    clearApiCache();
                    setReloadToken((current) => current + 1);
                    setCreateForm(blankCreateForm(filters.quoteId));
                    setCreateError(null);
                    setCreateOpen(true);
                  }}
                >
                  <Plus className="mr-2 size-4" />
                  {lang === "de" ? "Ausgangsrechnung" : "Исходящий счёт"}
                </Button>
              ) : null}
            </>
          )}
        />

        <IssuerTaxRegistrationBanner refreshKey={reloadToken} />

        <div ref={sourceStripRef} className="-mx-2.5 overflow-x-auto overflow-y-hidden overscroll-x-contain [-webkit-overflow-scrolling:touch] px-2.5 pb-1 sm:mx-0 sm:px-0">
          <nav aria-label={lang === "de" ? "Rechnungsquelle" : "Источник счетов"} className="flex w-max min-w-full justify-center gap-1">
            <Button type="button" size="sm" className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0" variant="ghost" data-workspace-tab aria-current={!datevActive && !incomingActive && !settlementsActive && !conciergeActive && !basketsActive ? "page" : undefined} onClick={() => syncQuery({ source: null, datev_mode: null }, { replace: false })}><FileOutput className="size-4" aria-hidden />{lang === "de" ? "Ausgangsrechnungen" : "Исходящие"}</Button>
            <Button type="button" size="sm" className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0" variant="ghost" data-workspace-tab aria-current={incomingActive ? "page" : undefined} onClick={() => syncQuery({ source: "incoming", invoice: null, datev_mode: null }, { replace: false })}><FileInput className="size-4" aria-hidden />{lang === "de" ? "Eingangsrechnungen" : "Входящие"}</Button>
            <Button type="button" size="sm" className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0" variant="ghost" data-workspace-tab aria-current={datevActive ? "page" : undefined} onClick={() => syncQuery({ source: "datev", invoice: null }, { replace: false })}><Landmark className="size-4" aria-hidden />{lang === "de" ? "Aus DATEV" : "Из DATEV"}</Button>
            <Button type="button" size="sm" className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0" variant="ghost" data-workspace-tab aria-current={settlementsActive ? "page" : undefined} onClick={() => syncQuery({ source: "settlements", invoice: null, datev_mode: null }, { replace: false })}><FileWarning className="size-4" aria-hidden />{lang === "de" ? "Abrechnung bei Kündigung" : "Расчёты при расторжении"}</Button>
            {canReadBasketBillingQueue(user?.role) ? (
              <Button type="button" size="sm" className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0" variant="ghost" data-workspace-tab aria-current={basketsActive ? "page" : undefined} onClick={() => syncQuery({ source: "baskets", invoice: null, datev_mode: null }, { replace: false })}>
                <ShoppingBasket className="size-4" aria-hidden />
                {lang === "de" ? "Körbe zur Abrechnung" : "Корзины к выставлению"}
                {basketBadge ? <Badge variant="secondary" className="ml-1 rounded-full px-1.5 py-0 text-[11px] tabular-nums" data-testid="basket-billing-badge">{basketBadge}</Badge> : null}
              </Button>
            ) : null}
            {canReadConciergeBillingQueue(user?.role) ? (
              <Button type="button" size="sm" className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0" variant="ghost" data-workspace-tab aria-current={conciergeActive ? "page" : undefined} onClick={() => syncQuery({ source: "concierge", invoice: null, datev_mode: null }, { replace: false })}>
                <ConciergeBell className="size-4" aria-hidden />
                {lang === "de" ? "Concierge zur Abrechnung" : "Concierge к выставлению"}
                {conciergeBadge ? <Badge variant="secondary" className="ml-1 rounded-full px-1.5 py-0 text-[11px] tabular-nums" data-testid="concierge-billing-badge">{conciergeBadge}</Badge> : null}
              </Button>
            ) : null}
          </nav>
        </div>
        <DatevWorkspace active={datevActive} demo={datevDemo} onConnection={canStaffPath("/admin/datev") ? () => staffGo("/admin/datev") : undefined} onModeChange={(demo) => syncQuery({ datev_mode: demo ? "demo" : null })} />

        {importOpen ? (
          <InvoiceImportSheet
            patients={patients}
            orders={orders}
            initialPatientId={filters.patientId}
            initialOrderId={filters.orderId}
            optionsError={optionsError}
            onClose={() => setImportOpen(false)}
            onCreated={() => {
              setImportOpen(false);
              clearApiCache();
              setFilters(current => ({ ...current, patientId: "", orderId: "", quoteId: "" }));
              setReloadToken(current => current + 1);
              syncQuery({ source: "incoming", invoice: null, patient: null, order: null, quote: null }, { replace: false });
            }}
          />
        ) : null}

        {incomingActive ? <IncomingInvoices key={`${filters.patientId}:${filters.orderId}`} canManage={access.canManage} patientId={filters.patientId} orderId={filters.orderId} reloadToken={reloadToken} onChanged={() => { clearApiCache("/invoices/accounting-ledger"); setReloadToken(current => current + 1); }} /> : null}
        {settlementsActive ? <TerminationSettlementQueue onOpenInvoice={(invoiceId) => syncQuery({ source: null, invoice: invoiceId }, { replace: false })} /> : null}
        {conciergeActive ? (
          <ConciergeBillingQueue
            initialPatientId={filters.patientId}
            reloadToken={reloadToken}
            onCount={setConciergeQueueLiveCount}
            onOpenInvoice={openInvoice}
            onChanged={() => {
              clearApiCache("/invoices");
              setReloadToken((current) => current + 1);
            }}
          />
        ) : null}
        {basketsActive ? <BasketBillingQueue reloadToken={reloadToken} onCount={setBasketQueueLiveCount} /> : null}
        <div hidden={datevActive || incomingActive || settlementsActive || conciergeActive || basketsActive} className="space-y-5">
        {optionsError ? <ShellBanner tone="error">{optionsError}</ShellBanner> : null}

        <div className="space-y-3">
          {listError ? <ShellBanner tone="error">{listError}</ShellBanner> : null}
          <DataTableSurface
            rows={invoices}
            columns={invoiceTableColumns}
            rowId={(row) => row.id}
            defaultDensity="compact"
            rowsGrowWithContent
            defaultFrozenColumns={INVOICE_DEFAULT_FROZEN_COLUMNS}
            dictionary={t as unknown as Record<string, string>}
            groupLabels={invoiceColumnGroups}
            loading={listBusy}
            maxFrozenColumns={INVOICE_MAX_FROZEN_COLUMNS}
            defaultHiddenColumns={INVOICE_DEFAULT_HIDDEN_COLUMNS}
            mobilePrimaryColumnId="invoice_number"
            mobileDetailColumnIds={[
              "patient_name",
              "invoice_type",
              "status",
              "due_date",
              "paid_amount",
              "balance_due",
              "total_gross",
              "order_number",
            ]}
            toolbarClassName="sm:flex-wrap sm:overflow-x-visible"
            toolbarStart={
              <>
            <span className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={FileOutput}>{lang === "de" ? "Ausgangsrechnungen" : "Исходящие счета"}</SectionHeading>
            </span>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[200px] sm:max-w-xs">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={filters.search}
                data-readonly="exempt"
                onChange={(event) => startTransition(() => {
                  setFilters((current) => ({ ...current, search: event.target.value }));
                  setInvoicePage(1);
                })}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    setFilters((current) => ({ ...current, search: "" }));
                    setInvoicePage(1);
                    (event.target as HTMLInputElement).blur();
                  }
                }}
                className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                placeholder={text.searchPlaceholder}
              />
            </div>
            </ToolbarField>

            <ToolbarField label={t.invoices_patient} className="w-full sm:w-auto">
            <NativeComboboxSelect
              value={filters.patientId || "__all__"}
              onChange={(event) => {
                const patientId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({
                  ...current,
                  patientId,
                  orderId:
                    current.orderId &&
                    orders.some((order) => order.id === current.orderId && order.patient_id === patientId)
                      ? current.orderId
                      : "",
                  quoteId:
                    current.quoteId &&
                    quotes.some((quote) => quote.id === current.quoteId && quote.patient_id === patientId)
                      ? current.quoteId
                      : "",
                }));
                setInvoicePage(1);
                syncQuery({ patient: patientId || null, order: null, quote: null });
              }}
              className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[200px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            >
              <option value="__all__">{t.invoices_patient}</option>
              {patients.map((patient) => (
                <option key={patient.id} value={patient.id}>
                  {`${patient.patient_id} | ${[patient.first_name, patient.last_name]
                    .filter(Boolean)
                    .join(" ")}`}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={t.orders_title} className="w-full sm:w-auto">
            <NativeComboboxSelect
              value={filters.orderId || "__all__"}
              onChange={(event) => {
                const orderId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({
                  ...current,
                  orderId,
                  quoteId:
                    current.quoteId &&
                    quotes.some((quote) => quote.id === current.quoteId && quote.order_id === orderId)
                      ? current.quoteId
                      : "",
                }));
                setInvoicePage(1);
                syncQuery({ order: orderId || null, quote: null });
              }}
              className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[200px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            >
              <option value="__all__">{text.allOrders}</option>
              {filteredOrders.map((order) => (
                <option key={order.id} value={order.id}>
                  {`${order.order_number} | ${order.patient_pid} | ${order.patient_name}`}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={text.allQuotes} className="w-full sm:w-auto">
            <NativeComboboxSelect
              value={filters.quoteId || "__all__"}
              onChange={(event) => {
                const quoteId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({ ...current, quoteId }));
                setInvoicePage(1);
                syncQuery({ quote: quoteId || null });
              }}
              className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[170px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            >
              <option value="__all__">{text.allQuotes}</option>
              {filteredQuotes.map((quote) => (
                <option key={quote.id} value={quote.id}>
                  {quoteOptionLabel(quote)}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={t.invoices_status} className="w-full sm:w-auto">
            <NativeComboboxSelect
              value={filters.status || "__all__"}
              onChange={(event) => {
                const status = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({ ...current, status }));
                setInvoicePage(1);
                syncQuery(invoiceListFilterQuery({ status }));
              }}
              className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[140px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            >
              <option value="__all__">{t.invoices_status}</option>
              {INVOICE_FILTER_STATUSES.map((status) => (
                <option key={status} value={status}>
                  {invoiceStatusLabel(status)}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={lang === "de" ? "Empfängergruppe" : "Категория"} className="w-full sm:w-auto">
            <NativeComboboxSelect
              value={filters.scope || "__all__"}
              data-testid="invoices-scope-filter"
              onChange={(event) => {
                const scope =
                  event.target.value === "patient" || event.target.value === "counterparty"
                    ? event.target.value
                    : "";
                setFilters((current) => ({ ...current, scope }));
                setInvoicePage(1);
                syncQuery(invoiceListFilterQuery({ scope }));
              }}
              className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            >
              <option value="__all__">{lang === "de" ? "Alle Rechnungen" : "Все счета"}</option>
              <option value="patient">{lang === "de" ? "Patienten" : "Пациенты"}</option>
              <option value="counterparty">
                {lang === "de" ? "Kliniken & Empfänger" : "Клиники и контрагенты"}
              </option>
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={t.invoices_type} className="w-full sm:w-auto">
            <NativeComboboxSelect
              value={filters.invoiceType || "__all__"}
              onChange={(event) => {
                const invoiceType = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({ ...current, invoiceType }));
                setInvoicePage(1);
                syncQuery(invoiceListFilterQuery({ invoiceType }));
              }}
              className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[140px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
            >
              <option value="__all__">{t.invoices_type}</option>
              {INVOICE_TYPES.map((invoiceType) => (
                <option key={invoiceType} value={invoiceType}>
                  {invoiceTypeLabel(invoiceType)}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <div className="ml-auto flex items-center gap-1">
              {createdWithinDays !== null ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid="invoices-created-within-filter"
                  title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                  onClick={() => {
                    setInvoicePage(1);
                    syncQuery({ created_within_days: null, page: null });
                  }}
                >
                  {lang === "de"
                    ? `Erstellt in ${createdWithinDays} Tagen`
                    : `Созданы за ${createdWithinDays} дн.`}
                  <X className="size-3.5" />
                </Button>
              ) : null}
              {openAdvances ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid="invoices-open-advances-filter"
                  title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                  onClick={() => {
                    setInvoicePage(1);
                    syncQuery({ open_advances: null, page: null });
                  }}
                >
                  {lang === "de" ? "Angeforderte Anzahlungen (unbezahlt)" : "Запрошенные авансы (не оплачены)"}
                  <X className="size-3.5" />
                </Button>
              ) : null}
              <Button
                type="button"
                variant="outline"
                size="icon-sm"
                title={text.refresh}
                aria-label={text.refresh}
                onClick={() => setReloadToken((current) => current + 1)}
              >
                <RefreshCw className={cn("size-3.5", listBusy && "animate-spin")} />
              </Button>
              {anyQuickFilterActive ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setFilters(DEFAULT_FILTERS);
                    setInvoicePage(1);
                    syncQuery({ patient: null, order: null, quote: null, page: null, status: null, q: null, scope: null, type: null, created_within_days: null, open_advances: null });
                  }}
                >
                  <X className="size-3.5" />
                  {t.common_reset}
                </Button>
              ) : null}
            </div>
              </>
            }
            toolbarAfter={
              <DataTablePager
                pageIndex={Math.max(0, invoicePage - 1)}
                pageSize={DEFAULT_INVOICE_PAGE_SIZE}
                totalPages={invoiceTotalPages}
                totalRows={invoiceTotal}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={(pageIndex) => setInvoicePage(pageIndex + 1)}
              />
            }
            activeRowId={selectedInvoiceId || null}
            onRowClick={(row) => openInvoice(row.id)}
            rowAccent={(row) => {
              if (row.id === selectedInvoiceId) return "bg-sky-500";
              if (row.status === "overdue") return "bg-rose-500";
              if (row.status === "paid") return "bg-emerald-500";
              return null;
            }}
            emptyState={
              anyQuickFilterActive ? (
                // A filtered empty list is not a workspace without invoices
                // (release QA 2026-11-13, C F4).
                <EmptyState
                  title={lang === "de" ? "Keine Rechnungen für diesen Filter" : "Нет счетов по этому фильтру"}
                  description={
                    lang === "de"
                      ? "Keine Rechnung passt zu den gewählten Filtern. Setzen Sie die Filter zurück, um alle Rechnungen zu sehen."
                      : "Ни один счёт не подходит под выбранные фильтры. Сбросьте фильтры, чтобы увидеть все счета."
                  }
                />
              ) : <EmptyState
                title={t.common_not_set}
                description={text.emptyInvoicesDescription}
                action={
                  access.canCreate ? (
                    <Button type="button" onClick={() => setCreateOpen(true)}>
                      <Plus className="mr-2 size-4" />
                      {t.invoices_new}
                    </Button>
                  ) : null
                }
              />
            }
            footer={({ filteredCount, totalCount }) => {
              const pageRowsLabel =
                filteredCount === totalCount
                  ? `${totalCount}`
                  : `${filteredCount} / ${totalCount}`;
              return `${text.pageLabel} ${invoicePage} ${text.pageOf} ${invoiceTotalPages} | ${pageRowsLabel} / ${invoiceTotal} ${text.invoiceCount}`;
            }}
          />
        </div>

        </div>
        <div hidden={datevActive || settlementsActive || conciergeActive || basketsActive} className="space-y-5">
        {access.canAccounting ? (
          <>
            <div className="space-y-2">
              {accountingError ? (
                <ShellBanner tone="error">{accountingError}</ShellBanner>
              ) : null}
              {accountingLedger || accountingBusy ? (
                <DataTableSurface
                  loading={accountingBusy}
                  rows={accountingEntriesPagination.pagedRows}
                  columns={accountingTableColumns}
                  rowId={(row) => row.id}
                  onRowClick={openAccountingEntry}
                  defaultDensity="compact"
                  defaultFrozenColumns={ACCOUNTING_DEFAULT_FROZEN_COLUMNS}
                  dictionary={t as unknown as Record<string, string>}
                  groupLabels={accountingColumnGroups}
                  maxFrozenColumns={ACCOUNTING_MAX_FROZEN_COLUMNS}
                  mobilePrimaryColumnId="entry_date"
                  mobileDetailColumnIds={[
                    "direction",
                    "invoice_number",
                    "description",
                    "patient_name",
                    "amount_net",
                    "amount_vat",
                    "amount_gross",
                  ]}
                  toolbarStart={
                    <>
                      <span className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                        <SectionHeading icon={BookOpen}>{text.accountingTitle}</SectionHeading>
                      </span>
                      <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
                      <ToolbarField label={lang === "de" ? "Währung" : "Валюта"}>
                        <NativeComboboxSelect
                          value={accountingCurrency}
                          onChange={(event) => setAccountingCurrency(event.target.value)}
                          aria-label={lang === "de" ? "Währung" : "Валюта"}
                          className={cn(shellInputClassName, "min-h-9 w-24 rounded-md text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                        >
                          {[...new Set([accountingCurrency, "EUR", ...(accountingLedger?.available_currencies ?? [])])].sort().map((currency) => (
                            <option key={currency} value={currency}>{currency}</option>
                          ))}
                        </NativeComboboxSelect>
                      </ToolbarField>
                      <ToolbarField label={t.dash_this_year}>
                      <Input
                        type="number"
                        min="2020"
                        max="2100"
                        value={accountingYear}
                        onChange={(event) => setAccountingYear(event.target.value || currentYear)}
                        aria-label={text.accountingTitle}
                        className={cn(shellInputClassName, "h-9 w-24 shrink-0 rounded-md bg-field text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                      />
                      </ToolbarField>
                      <Button
                        type="button"
                        variant="outline"
                        size="icon-sm"
                        className="size-9 pointer-coarse:size-11 lg:pointer-fine:size-8"
                        title={text.refreshLedger}
                        aria-label={text.refreshLedger}
                        onClick={() => setReloadToken((current) => current + 1)}
                      >
                        <RefreshCw className={cn("size-3.5", accountingBusy && "animate-spin")} />
                      </Button>
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                        onClick={() =>
                          void downloadAccountingLedgerExport(accountingYear, accountingCurrency).catch((error) =>
                            setAccountingError(
                              error instanceof Error ? error.message : t.common_error,
                            ),
                          )
                        }
                      >
                        <Download className="size-3.5" />
                        {text.exportCsv}
                      </Button>
                    </>
                  }
                  toolbarAfter={
                    <DataTablePager
                      pageIndex={accountingEntriesPagination.pageIndex}
                      pageSize={accountingEntriesPagination.pageSize}
                      totalPages={accountingEntriesPagination.totalPages}
                      totalRows={accountingEntriesPagination.totalRows}
                      previousLabel={t.pagination_previous}
                      nextLabel={t.pagination_next}
                      onPageChange={accountingEntriesPagination.onPageChange}
                    />
                  }
                  rowAccent={(row) => (row.direction === "income" ? "bg-emerald-500" : "bg-rose-500")}
                  emptyState={
                    <EmptyState
                      title={text.noAccountingEntries}
                      description={text.noAccountingEntriesDescription}
                    />
                  }
                />
              ) : null}
            </div>
            {!accountingBusy && !accountingError && accountingLedger ? (
              <section>
                  <DataTableSurface
                    toolbarStart={
                      <>
                        <span className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                          <SectionHeading icon={ChartColumn}>{text.monthlyEuer}</SectionHeading>
                        </span>
                        <span aria-hidden className="mx-1 mb-2 h-4 w-px shrink-0 self-end bg-border" />
                      </>
                    }
                    rows={accountingMonthlyPagination.pagedRows}
                    columns={accountingMonthlyTableColumns}
                    rowId={(row) => row.period}
                    defaultDensity="compact"
                    defaultFrozenColumns={["period"]}
                    dictionary={t as unknown as Record<string, string>}
                    groupLabels={accountingColumnGroups}
                    maxFrozenColumns={2}
                    toolbarClassName="border-b border-border/70 bg-card px-3 py-2"
                    toolbarAfter={
                      <DataTablePager
                        pageIndex={accountingMonthlyPagination.pageIndex}
                        pageSize={accountingMonthlyPagination.pageSize}
                        totalPages={accountingMonthlyPagination.totalPages}
                        totalRows={accountingMonthlyPagination.totalRows}
                        previousLabel={t.pagination_previous}
                        nextLabel={t.pagination_next}
                        onPageChange={accountingMonthlyPagination.onPageChange}
                      />
                    }
                    rowAccent={(row) => {
                      const value = Number(row.net_surplus ?? 0);
                      if (value > 0) return "bg-emerald-500";
                      if (value < 0) return "bg-rose-500";
                      return "bg-slate-300";
                    }}
                    emptyState={
                      <EmptyState
                        title={text.monthlyEuer}
                        description={text.noCashMovement.replace("{year}", accountingYear)}
                      />
                    }
                  />
              </section>
            ) : null}
          </>
        ) : null}

        </div>
      </div>

      <CreateInvoiceDialog
        open={createOpen}
        busy={createBusy}
        dirty={hasFormChanges(createForm, {
          ...blankCreateForm(filters.quoteId),
          invoiceType: createForm.invoiceType,
          dueDate: createDefaultDueDate,
          ...createInvoiceLineSelection(
            quotes.find((quote) => quote.id === filters.quoteId)?.line_items ?? [],
            createForm.invoiceType,
            quotes.find((quote) => quote.id === filters.quoteId)?.delivered_services_outside_quote,
          ),
        })}
        optionsBusy={optionsBusy}
        error={createError}
        optionsError={optionsError}
        form={createForm}
        quotes={filteredQuotes}
        selectedQuote={selectedCreateQuote}
        onOpenChange={setCreateOpen}
        onFormChange={(value) => { setCreateForm(value); setCreateError(null); }}
        onSubmit={handleCreateInvoice}
        onRetry={() => { setCreateError(null); clearApiCache(); setReloadToken((current) => current + 1); }}
        onOpenInvoice={(invoiceId) => {
          // The sheet of the draft replaces the dialog (see the effect above).
          setCreateForm(blankCreateForm(filters.quoteId));
          setCreateError(null);
          showInvoice(invoiceId, { create: null });
        }}
        counterparty={{
          enabled: access.canManage,
          quoteEnabled: access.canCreate,
          canLinkOrder: hasCapability(user, "orders.view"),
          onCreated: (created) => {
            clearApiCache();
            setCreateOpen(false);
            setReloadToken((current) => current + 1);
            showInvoice(created.id, { create: null });
          },
        }}
      />

      <Sheet dirty={detailHasUnsavedInput} open={Boolean(selectedInvoiceId)} onOpenChange={(open) => {
        if (!open) {
          setSelectedInvoiceId("");
          setDetail(null);
          loadedInvoiceIdRef.current = null;
          setDunningEvents([]);
          setDunningForm({ note: "" });
          setDunningError(null);
          setDunningOverrideReason("");
          setVisibilityError(null);
          setPayerError(null);
          setDetailError(null);
          setCreditNoteError(null);
          setRefundError(null);
          setOverpaymentAcceptedFor(null);
          setInvoicePdfPreview(null);
          // Closing discards unsaved input; the next invoice starts from clean forms.
          resetCreditNoteForm(newCreditNoteDraft());
          resetRefundForm(newRefundDraft());
          setEditingPaymentId("");
          setPaymentCorrectionDirty(false);
          setReversingCreditNoteId("");
          setCreditNoteReversalReason("");
          setReversingRefundId("");
          setRefundReversalReason("");
          syncQuery({ invoice: null }, { replace: false });
        }
      }}>
        <SheetContent
          side="right"
          // Wider than the 50vw sheet default: the detail holds the line
          // items, dunning and document tables that otherwise scroll sideways.
          className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(960px,70vw)]"
        >
          <AdminSheetScaffold
            icon={ReceiptText}
            title={detail ? `${detail.invoice_number?.trim() || (lang === "de" ? "Rechnung" : "Счёт")} / ${invoiceSubjectName(detail)}` : t.invoices_title}
            description={text.detailSheetDescription}
          >
            {detailBusy ? <LoadingState label={t.common_loading} /> : detailError ? <ShellBanner tone="error">{detailError}</ShellBanner> : !detail ? <EmptyState title={text.noInvoiceSelected} description={text.noInvoiceSelectedDescription} /> : (
              <div className="space-y-4 rounded-xl">
                <section className="rounded-lg border border-border/70 bg-card">
                  <div className="relative overflow-hidden p-4">
                    <span
                      className={cn(
                        "absolute left-0 top-4 h-12 w-1 rounded-r-full",
                        detail.status === "paid"
                          ? "bg-emerald-500"
                          : detail.status === "overdue"
                            ? "bg-rose-500"
                            : detail.status === "cancelled"
                              ? "bg-slate-400"
                              : "bg-sky-500",
                      )}
                    />
                    <div className="grid gap-4 pl-3">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <StatusBadge tone={statusBadgeClass(invoiceDisplayStatus(detail))}>
                            {invoiceStatusLabel(invoiceDisplayStatus(detail))}
                          </StatusBadge>
                          {activeDunningBlock(detail) ? (
                            <StatusBadge tone="warning">{t.revenue_invoices_dunning_block}</StatusBadge>
                          ) : null}
                          <Badge variant="outline" className="rounded-full font-mono text-xs">{invoiceTypeLabel(detail.invoice_type)}</Badge>
                          {isCounterpartyInvoice(detail) ? (
                            <Badge variant="secondary" className="rounded-full text-xs">
                              {recipientEntityTypeLabel(
                                detail.recipient_entity_type ?? detail.recipient?.entity_type ?? "custom",
                                lang === "de" ? "de" : "ru",
                              ) ?? (lang === "de" ? "Empfänger" : "Контрагент")}
                            </Badge>
                          ) : null}
                        </div>
                        <h3 className="mt-2 text-lg font-semibold leading-none text-foreground">
                          {invoiceSubjectName(detail)}
                        </h3>
                        <p className="mt-2 text-xs leading-5 text-muted-foreground">
                          {[
                            detail.invoice_number?.trim(),
                            detail.order_number,
                            invoiceDisplayQuoteNumber(detail),
                          ]
                            .filter(Boolean)
                            .join(" - ")}
                        </p>
                      </div>
                      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-3">
                        <div className="flex shrink-0 items-center justify-center">
                          <PdfFileIcon className="size-6" />
                        </div>
                        <div className="min-w-[12rem] flex-1">
                          <p className="truncate text-sm font-medium text-foreground">
                            {detail.invoice_number
                              ? `${detail.invoice_number}.pdf`
                              : t.revenue_invoices_draft_preview_pdf}
                          </p>
                          <div className="mt-1">
                            <StatusBadge tone={invoiceTypeTone(detail.invoice_type)}>
                              {invoiceTypeLabel(detail.invoice_type)}
                            </StatusBadge>
                          </div>
                        </div>
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                          <Button
                            type="button"
                            variant="default"
                            size="sm"
                            className="h-8 gap-1.5 rounded-lg"
                            disabled={invoicePdfPreviewBusy}
                            onClick={() => void handleOpenInvoicePdfPreview(detail)}
                          >
                            {invoicePdfPreviewBusy ? (
                              <LoaderCircle className="size-3.5 animate-spin" />
                            ) : (
                              <Eye className="size-3.5" />
                            )}
                            {text.previewPdf}
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-8 gap-1.5 rounded-lg"
                            onClick={() =>
                              void downloadInvoicePdf(
                                detail.id,
                                detail.invoice_number ? `${detail.invoice_number}.pdf` : "",
                                t.revenue_invoices_pdf_fallback_filename,
                              ).catch((error) =>
                                setDetailError(error instanceof Error ? error.message : text.pdfDownloadError),
                              )
                            }
                          >
                            <Download className="size-3.5" />
                            {text.downloadPdf}
                          </Button>
                          {isInvoiceReleased(detail) ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 gap-1.5 rounded-lg"
                              title="ZUGFeRD / Factur-X (EN 16931, CII)"
                              onClick={() =>
                                void downloadInvoiceZugferdXml(detail.id, detail.invoice_number ?? "").catch((error) =>
                                  setDetailError(zugferdErrorMessage(error, lang, text.pdfDownloadError)),
                                )
                              }
                            >
                              <Download className="size-3.5" />
                              {lang === "de" ? "E-Rechnung XML" : "E-счёт XML"}
                            </Button>
                          ) : null}
                        </div>
                      </div>
                    </div>
                  </div>
                </section>

                <SectionCard
                  icon={ReceiptText} title={text.invoiceOverview}
                  action={
                    // At 375 px the draft buttons wrap instead of being cut (QA T8-13).
                    <div className="flex flex-wrap items-center justify-end gap-2">
                      {/* A draft is issued with a named button, not only the
                          pencil (screens QA 2026-11-12, F-C9). */}
                      {detail.status === "draft" && access.canManage ? (
                        <Button
                          type="button"
                          size="sm"
                          className="h-8 gap-1.5 rounded-lg"
                          data-action="write"
                          data-testid="invoice-issue-draft"
                          onClick={() => {
                            openStatusDialog({ ...invoiceToStatusForm(detail), status: "sent" });
                          }}
                        >
                          <Send className="size-3.5" />
                          {lang === "de" ? "Ausstellen" : "Выставить"}
                        </Button>
                      ) : null}
                      {/* The draft is changed and deleted with named buttons
                          (owner 2026-11-14); an issued invoice keeps the
                          status dialog behind the pencil. */}
                      {detail.status === "draft" && !isInvoiceReleased(detail) ? (
                        <>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-8 gap-1.5 rounded-lg"
                            data-testid="invoice-edit-draft"
                            disabled={!access.canCreate}
                            onClick={() => setDraftEditorOpen(true)}
                          >
                            <Pencil className="size-3.5" />
                            {lang === "de" ? "Bearbeiten" : "Редактировать"}
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-8 gap-1.5 rounded-lg text-destructive hover:text-destructive"
                            data-testid="invoice-delete-draft"
                            disabled={!access.canCreate}
                            onClick={() => {
                              setDraftDeleteError(null);
                              setDraftDeleteOpen(true);
                            }}
                          >
                            <Trash2 className="size-3.5" />
                            {lang === "de" ? "Entwurf löschen" : "Удалить черновик"}
                          </Button>
                        </>
                      ) : (
                        <>
                          {/* Storno with a named button (QA 2026-11-15, A-5). */}
                          {access.canManage && canStornoInvoice(detail) ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 gap-1.5 rounded-lg text-destructive hover:text-destructive"
                              data-testid="invoice-storno"
                              onClick={() => {
                                openStatusDialog({ ...invoiceToStatusForm(detail), status: "cancelled" });
                              }}
                            >
                              <Ban className="size-3.5" />
                              {t.revenue_invoices_storno_action}
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-8 rounded-lg"
                            onClick={() => {
                              // Always start from the saved invoice state (never stale discarded input).
                              openStatusDialog(invoiceToStatusForm(detail));
                            }}
                            disabled={!access.canManage}
                            aria-label={t.common_edit}
                            title={t.common_edit}
                          >
                            <Pencil className="size-3.5" />
                          </Button>
                        </>
                      )}
                    </div>
                  }
                >
                  <div className="space-y-4">
                    {detail.mollie_issues && detail.mollie_issues.length > 0 ? (
                      <ShellBanner tone="warning" data-testid="invoice-mollie-issues-banner">
                        <div className="space-y-1.5">
                          <div className="font-semibold">
                            {lang === "de"
                              ? "Mollie-Zahlung erfordert Prüfung durch die Buchhaltung"
                              : "Платёж Mollie требует проверки бухгалтерией"}
                          </div>
                          {detail.mollie_issues.map((issue) => {
                            const problemLabels: Record<string, [string, string]> = {
                              invoice_closed: [
                                "Rechnung wurde storniert, Zahlung bei Mollie eingegangen",
                                "Счёт отменён, но оплата прошла в Mollie",
                              ],
                              currency_mismatch: [
                                "Währung der Mollie-Zahlung weicht von der Rechnung ab",
                                "Валюта платежа Mollie не совпадает со счётом",
                              ],
                              test_on_production: [
                                "Test-Zahlung im Produktivsystem nicht verbucht",
                                "Тестовый платёж на PROD не зачислен",
                              ],
                              unverified: [
                                "Zahlung konnte mit dem aktuellen API-Schlüssel nicht geprüft werden",
                                "Не удалось проверить платёж текущим API-ключом",
                              ],
                              authorized_capture_required: [
                                "Zahlung autorisiert — manueller Einzug (Capture) in Mollie erforderlich",
                                "Платёж авторизован — требуется подтверждение списания (Capture) в Mollie",
                              ],
                            };
                            const reasons: string[] = [];
                            if (issue.booking_problem) {
                              const pair = problemLabels[issue.booking_problem];
                              reasons.push(pair ? (lang === "de" ? pair[0] : pair[1]) : issue.booking_problem);
                            }
                            if (Number(issue.amount_charged_back) > 0) {
                              reasons.push(
                                lang === "de"
                                  ? `Rückbuchung (Chargeback): ${formatMoney(issue.amount_charged_back, issue.currency)}`
                                  : `Чарджбек (Chargeback): ${formatMoney(issue.amount_charged_back, issue.currency)}`,
                              );
                            }
                            if (Number(issue.amount_refunded) > 0) {
                              reasons.push(
                                lang === "de"
                                  ? `In Mollie erstattet: ${formatMoney(issue.amount_refunded, issue.currency)}`
                                  : `Возврат в Mollie: ${formatMoney(issue.amount_refunded, issue.currency)}`,
                              );
                            }
                            return (
                              <div key={issue.id} className="text-xs leading-5">
                                <span className="font-mono font-medium">{issue.mollie_id}</span>
                                {` (${formatMoney(issue.amount_gross, issue.currency)}) — ${reasons.join("; ")}`}
                              </div>
                            );
                          })}
                        </div>
                      </ShellBanner>
                    ) : null}
                    <div className="grid gap-x-5 sm:grid-cols-2">
                      {detail.patient_id ? (
                        <>
                          <SummaryLine label={t.invoices_patient} value={detail.patient_pid ?? t.common_not_set} />
                          <SummaryLine label={t.orders_title} value={detail.order_number ?? text.noOrder} />
                          <SummaryLine
                            label={text.createQuoteSection}
                            value={invoiceDisplayQuoteNumber(detail) ?? t.common_not_set}
                          />
                        </>
                      ) : (
                        <>
                          <SummaryLine
                            wide
                            label={lang === "de" ? "Empfänger" : "Получатель"}
                            value={invoiceSubjectName(detail, t.common_not_set)}
                          />
                          {isCounterpartyInvoice(detail) ? (
                            <SummaryLine
                              wide
                              label={lang === "de" ? "Auftrag" : "Заказ"}
                              value={
                                <CounterpartyOrderLink
                                  key={detail.id}
                                  invoice={detail}
                                  canManage={access.canManage && hasCapability(user, "orders.view")}
                                  onUpdated={(updated) => {
                                    setDetail(updated);
                                    setReloadToken((current) => current + 1);
                                  }}
                                />
                              }
                            />
                          ) : null}
                          {detail.recipient?.buyer_reference || detail.payer_buyer_reference ? (
                            <SummaryLine
                              label={lang === "de" ? "Leitweg-ID / Ref." : "Leitweg-ID / референс"}
                              value={detail.recipient?.buyer_reference ?? detail.payer_buyer_reference ?? t.common_not_set}
                            />
                          ) : null}
                          {detail.recipient?.vat_id || detail.payer_vat_id ? (
                            <SummaryLine
                              label="USt-IdNr."
                              value={detail.recipient?.vat_id ?? detail.payer_vat_id ?? t.common_not_set}
                            />
                          ) : null}
                        </>
                      )}
                      <SummaryLine label={t.invoices_issued_at} value={formatDateTime(invoiceIssuedAt(detail), locale, t.common_not_set)} />
                      <SummaryLine label={t.invoices_due_at} value={formatDate(detail.due_date, locale, t.common_not_set)} />
                      <SummaryLine label={t.invoices_paid_at} value={formatDate(detail.paid_at, locale, t.common_not_set)} />
                      <SummaryLine label={text.grossTotal} value={formatMoney(detail.total_gross, detail?.currency)} />
                      {Number(detail.credited_amount ?? 0) > 0 ? (
                        <SummaryLine
                          label={lang === "de" ? "Gutschriften" : "Кредит-ноты"}
                          value={`−${formatMoney(detail.credited_amount, detail?.currency)}`}
                        />
                      ) : null}
                      {Number(detail.credited_amount ?? 0) > 0 ? (
                        <SummaryLine
                          label={lang === "de" ? "Korrigierter Betrag" : "Сумма после корректировок"}
                          value={formatMoney(detail.adjusted_total_gross ?? detail.total_gross, detail?.currency)}
                        />
                      ) : null}
                      <SummaryLine
                        label={t.invoices_paid}
                        value={
                          // Only an invoice the advance settled in full is "covered";
                          // a partly credited one still shows the cash received (0,00).
                          isCoveredByPrepaymentOnly(detail)
                            ? (lang === "de" ? "Durch Vorauszahlung gedeckt" : "Зачтено предоплатой")
                            : formatMoney(detail.paid_amount, detail?.currency)
                        }
                      />
                      {/* A final draft shows the advance its release deducts (money QA 2026-11-15, S3-3). */}
                      {detail.status === "draft" && Number(detail.expected_prepayment_gross ?? 0) > 0 ? (
                        <>
                          <SummaryLine
                            label={lang === "de" ? "Anzurechnende Vorauszahlung" : "Предоплата к зачёту"}
                            value={formatMoney(detail.expected_prepayment_gross, detail?.currency)}
                          />
                          <SummaryLine
                            label={text.balanceDue}
                            value={formatMoney(
                              Math.max(0, roundCents(Number(detail.balance_due ?? 0) - Number(detail.expected_prepayment_gross ?? 0))),
                              detail?.currency,
                            )}
                          />
                        </>
                      ) : (
                        <>
                          <SummaryLine
                            label={text.prepaymentApplied}
                            value={formatMoney(detail.prepayment_applied_amount ?? 0, detail?.currency)}
                          />
                          <SummaryLine label={text.balanceDue} value={formatMoney(detail.balance_due, detail?.currency)} />
                        </>
                      )}
                      {/* What the draft notes for its release (QA verify2 B-5). */}
                      {detail.status === "draft" && detail.payment_received ? (
                        <SummaryLine
                          label={lang === "de" ? "Zahlung bereits eingegangen" : "Оплата уже поступила"}
                          value={[
                            formatDate(detail.payment_received.received_on, locale, t.common_not_set),
                            formatMoney(
                              detail.payment_received.amount_gross ??
                                Math.max(0, roundCents(Number(detail.balance_due ?? 0) - Number(detail.expected_prepayment_gross ?? 0))),
                              detail?.currency,
                            ),
                            detail.payment_received.payment_method ? paymentMethodLabel(detail.payment_received.payment_method, lang === "de") : null,
                          ].filter(Boolean).join(" · ")}
                        />
                      ) : null}
                      {/* The period stays after the release, as the PDF prints it (QA T5-20). */}
                      {detail.service_period ? (
                        <SummaryLine
                          label={detail.invoice_type === "advance"
                            ? (lang === "de" ? "Voraussichtlicher Leistungszeitraum" : "Предполагаемый период оказания услуг")
                            : (lang === "de" ? "Leistungszeitraum" : "Период оказания услуг")}
                          value={detail.service_period.from
                            ? `${formatDate(detail.service_period.from, locale, "")} – ${formatDate(detail.service_period.to, locale, "")}`
                            : `${lang === "de" ? "bis" : "до"} ${detail.service_period.to.slice(5, 7)}.${detail.service_period.to.slice(0, 4)}`}
                        />
                      ) : null}
                      {Number(detail.advance_credit_available ?? 0) > 0 && detail.invoice_type !== "final" ? (
                        <>
                          <SummaryLine
                            label={t.finance_invoice_advance_credit}
                            value={formatMoney(detail.advance_credit_available, detail?.currency)}
                          />
                          <SummaryLine
                            label={t.finance_invoice_amount_to_pay}
                            value={formatMoney(detail.amount_to_pay, detail?.currency)}
                          />
                        </>
                      ) : null}
                      {Number(detail.credit_balance ?? 0) > 0 ? (
                        <SummaryLine
                          label={
                            counterpartyDetail
                              ? t.finance_credit_balance_amount_recipient
                              : lang === "de"
                                ? "Guthaben des Patienten"
                                : "Переплата пациента"
                          }
                          value={formatMoney(detail.credit_balance, detail?.currency)}
                        />
                      ) : null}
                    </div>
                    {detail.notes ? <div className="space-y-2.5">
                      <div className="flex items-start justify-between gap-4">
                        <div>
                          <h2 className={tokens.text.sectionTitle}><SectionHeading icon={NotebookPen}>{text.notes}</SectionHeading></h2>
                        </div>
                      </div>
                      <div className="rounded-xl border border-border bg-background/60 p-3.5 text-sm leading-snug text-muted-foreground">
                        {detail.notes}
                      </div>
                    </div> : null}
                    {/* Staff only, not part of the issued document: editable
                        in every status (owner 2026-10-12). */}
                    <InternalNoteEditor
                      value={detail.internal_note}
                      canEdit={access.canCreate || access.canManage}
                      onDirtyChange={setInternalNoteDirty}
                      testId="invoice-internal-note"
                      onSave={async (note) => {
                        await updateInvoiceInternalNote(detail.id, note);
                        setReloadToken((current) => current + 1);
                      }}
                    />
                  </div>
                </SectionCard>

                <SectionCard icon={CreditCard} title={text.payments}>
                  <div className="space-y-4">
                    {detail.invoice_type === "advance" && detail.advance_settlement ? (
                      <ShellBanner tone="warning">
                        {lang === "de"
                          ? `Diese Anzahlung rechnet die Schlussrechnung ${detail.advance_settlement.final_invoice_number} ab. Neue Zahlungen bitte auf die Schlussrechnung buchen.`
                          : `Этот аванс закрыт финальным счётом ${detail.advance_settlement.final_invoice_number}. Новые оплаты записывайте на финальный счёт.`}
                      </ShellBanner>
                    ) : null}

                    {(detail.payment_proofs?.length ?? 0) > 0 ? (
                      <div className="space-y-2 rounded-lg border border-sky-200 bg-sky-50/60 p-3">
                        <h3>
                          <SectionHeading icon={FileBadge2}>
                            {lang === "de" ? "Zahlungsnachweise des Patienten" : "Подтверждения оплаты от пациента"}
                          </SectionHeading>
                        </h3>
                        {detail.payment_proofs?.map((proof) => (
                          <div
                            key={proof.id}
                            className="flex flex-wrap items-center justify-between gap-2 text-xs"
                          >
                            <span className="min-w-0 break-words text-foreground">
                              <FileText className="mr-1 inline size-3.5 text-sky-700" />
                              {proof.auto_name || proof.original_filename || proof.id}
                              {" · "}
                              {formatDateTime(proof.uploaded_at, locale, t.common_not_set)}
                              {proof.notes ? ` · ${proof.notes}` : ""}
                            </span>
                            <Button
                              type="button"
                              variant="ghost"
                              size="sm"
                              className="h-7 px-2 text-xs"
                              onClick={() =>
                                window.open(`/documents/${proof.id}`, "_blank", "noopener,noreferrer")
                              }
                            >
                              {lang === "de" ? "Öffnen" : "Открыть"}
                            </Button>
                          </div>
                        ))}
                      </div>
                    ) : null}

                    {/* Receipts are recorded also on settled invoices: money that
                        arrives twice becomes the patient's credit balance. */}
                    {access.canManage &&
                    !["draft", "cancelled"].includes(detail.status) &&
                    // An advance settled by its final takes no new receipts
                    // here (QA 2026-11-16 S3-5).
                    !(detail.invoice_type === "advance" && detail.advance_settlement) ? (
                      <div className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-3 sm:grid-cols-2 lg:grid-cols-3">
                        <Field label={text.paymentAmount}>
                          <MoneyInput
                            value={paymentForm.amountGross}
                            onChange={(event) =>
                              setPaymentForm((current) => ({
                                ...current,
                                amountGross: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        {paymentSplitShown && detail.advance_categories ? (
                          <PaymentCategorySplit
                            lang={lang}
                            categories={detail.advance_categories.categories}
                            amount={parseMoneyInput(paymentForm.amountGross)}
                            value={paymentSplit}
                            disabled={paymentBusy}
                            onChange={setPaymentSplit}
                          />
                        ) : null}
                        <Field label={text.paymentMethod}>
                          <NativeComboboxSelect
                            value={paymentForm.paymentMethod}
                            onChange={(event) =>
                              setPaymentForm((current) => ({
                                ...current,
                                paymentMethod: event.target.value,
                              }))
                            }
                            className={selectClassName}
                          >
                            {[
                              "bank_transfer",
                              "card",
                              "cash",
                              "direct_debit",
                              "cheque",
                              "other",
                            ].map((method) => (
                              <option key={method} value={method}>
                                {text.paymentMethods[method]}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                        {offeredPaymentAccounts.length > 1 ? (
                          <Field label={lang === "de" ? "GMED-Konto, auf dem das Geld eingegangen ist" : "Счёт GMED, куда поступили деньги"}>
                            <NativeComboboxSelect
                              value={paymentAccountId}
                              data-testid="payment-financial-account"
                              onChange={(event) => setPickedPaymentAccountId(event.target.value)}
                              className={selectClassName}
                            >
                              {offeredPaymentAccounts.map((account) => (
                                <option key={account.id} value={account.id}>
                                  {account.name}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                        ) : null}
                        <Field label={text.paymentDate}>
                          <GuardedDateInput
                            key={`payment-date:${detail.id}`}
                            onRefusedChange={setPaymentDateRefused}
                            max={appDateKey()}
                            value={paymentForm.receivedOn}
                            onChange={(event) =>
                              setPaymentForm((current) => ({
                                ...current,
                                receivedOn: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={text.paymentReference}>
                          <Input
                            value={paymentForm.paymentReference}
                            onChange={(event) =>
                              setPaymentForm((current) => ({
                                ...current,
                                paymentReference: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={lang === "de" ? "Zahler (falls nicht der Rechnungsempfänger)" : "Плательщик (если не получатель счёта)"}>
                          <Input
                            value={paymentForm.payerName}
                            maxLength={200}
                            placeholder={detail.recipient?.name ?? ""}
                            onChange={(event) =>
                              setPaymentForm((current) => ({
                                ...current,
                                payerName: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={text.paymentNote} className="sm:col-span-2">
                          <Input
                            value={paymentForm.note}
                            onChange={(event) =>
                              setPaymentForm((current) => ({
                                ...current,
                                note: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <div className="flex flex-wrap items-end justify-between gap-3 sm:col-span-2 lg:col-span-3">
                          <p className="max-w-xl text-xs text-amber-700" aria-live="polite">
                            {paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0
                              ? (counterpartyDetail
                                  ? t.finance_payment_overpayment_notice_recipient
                                  : t.finance_payment_overpayment_notice
                                ).replace(
                                  "{amount}",
                                  formatMoney(
                                    paymentOverpayment(paymentForm.amountGross, detail.balance_due),
                                    detail.currency,
                                  ),
                                )
                              : null}
                          </p>
                          {paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0 ? (
                            <label className="flex items-center gap-2 text-xs text-amber-800">
                              <input
                                type="checkbox"
                                data-testid="payment-overpayment-confirm"
                                checked={overpaymentConfirmed(overpaymentAcceptedFor, paymentForm.amountGross)}
                                onChange={(event) =>
                                  setOverpaymentAcceptedFor(event.target.checked ? paymentForm.amountGross : null)
                                }
                              />
                              {lang === "de" ? "Überzahlung bestätigen" : "Подтверждаю переплату"}
                            </label>
                          ) : null}
                          {paymentForm.receivedOn && detail.issued_at
                            && paymentForm.receivedOn < detail.issued_at.slice(0, 10) ? (
                              <p className="max-w-xl text-xs text-amber-700" data-testid="payment-date-before-invoice">
                                {lang === "de"
                                  ? "Das Zahlungsdatum liegt vor dem Rechnungsdatum."
                                  : "Дата оплаты раньше даты счёта."}
                              </p>
                            ) : null}
                          <Button
                            type="button"
                            disabled={
                              paymentBusy ||
                              paymentDateRefused ||
                              paymentSplitInvalid ||
                              !(parseMoneyInput(paymentForm.amountGross) > 0) ||
                              !paymentForm.receivedOn ||
                              // An overpayment is booked only when confirmed for this amount (R4-6).
                              (paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0
                                && !overpaymentConfirmed(overpaymentAcceptedFor, paymentForm.amountGross))
                            }
                            onClick={() => void handleRecordPayment()}
                          >
                            {paymentBusy ? (
                              <LoaderCircle className="mr-2 size-4 animate-spin" />
                            ) : null}
                            {text.recordPayment}
                          </Button>
                        </div>
                      </div>
                    ) : null}

                    {paymentError ? (
                      <ShellBanner tone="error">{paymentError}</ShellBanner>
                    ) : null}

                    {paymentTransactions.length === 0 ? (
                      <div className="rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
                        {text.noPayments}
                      </div>
                    ) : (
                      <div className="space-y-2">
                        {paymentTransactions.map((payment) => {
                          const isReversal = payment.transaction_type === "reversal";
                          // A credit transfer is reversed as a whole in the credit section.
                          const canReverse =
                            access.canManage &&
                            !isReversal &&
                            !payment.is_reversed &&
                            payment.payment_method !== CREDIT_TRANSFER_METHOD &&
                            detail.status !== "cancelled";
                          const canEdit =
                            access.canManage && canCorrectPayment(payment, detail.status);
                          return (
                            <div
                              key={payment.id}
                              className={cn(
                                "rounded-lg border border-border/70 bg-background/70 p-3",
                                payment.is_reversed && "opacity-70",
                              )}
                            >
                              {/* The details shrink and wrap; the amount and the actions keep the right edge. */}
                              <div className="flex flex-wrap items-start justify-between gap-3">
                                <div className="min-w-[12rem] flex-1">
                                  <div className="flex flex-wrap items-center gap-2">
                                    <span className="font-semibold text-foreground">
                                      {isReversal ? text.reversal : text.paymentEntry}
                                    </span>
                                    {payment.is_reversed ? (
                                      <StatusBadge tone="neutral">{text.reversed}</StatusBadge>
                                    ) : null}
                                    {payment.corrected_by_transaction_id ? (
                                      <StatusBadge tone="neutral">
                                        {lang === "de" ? "Korrigiert" : "Исправлен"}
                                      </StatusBadge>
                                    ) : null}
                                    {payment.corrects_transaction_id ? (
                                      <StatusBadge tone="info">
                                        {lang === "de" ? "Korrektur" : "Исправление"}
                                      </StatusBadge>
                                    ) : null}
                                  </div>
                                  {/* Long references and payer names break inside the sheet (QA C-8). */}
                                  <div className="mt-1 text-xs text-muted-foreground [overflow-wrap:anywhere]">
                                    {formatDate(payment.received_on, locale, t.common_not_set)} · <PaymentMethodWithMark method={payment.payment_method} label={(text.paymentMethods[payment.payment_method] ?? payment.payment_method)} />
                                    {payment.payment_reference
                                      ? ` · ${payment.payment_reference}`
                                      : ""}
                                  </div>
                                  {payment.payer_name ? (
                                    <div className="mt-1 text-xs text-foreground [overflow-wrap:anywhere]">
                                      {lang === "de" ? "Zahler" : "Плательщик"}: {payment.payer_name}
                                    </div>
                                  ) : null}
                                  {paymentSplitSummary(payment.category_split, lang, detail?.currency) ? (
                                    <div className="mt-1 text-xs text-muted-foreground" data-testid="payment-category-split-summary">
                                      {lang === "de" ? "Aufteilung" : "Распределение"}: {paymentSplitSummary(payment.category_split, lang, detail?.currency)}
                                    </div>
                                  ) : null}
                                  {payment.payment_method === CREDIT_TRANSFER_METHOD ? (
                                    <div className="mt-2 text-xs text-muted-foreground">
                                      {t.finance_payment_credit_transfer_from.replace(
                                        "{number}",
                                        payment.payment_reference ?? "—",
                                      )}
                                    </div>
                                  ) : payment.note === MOLLIE_PAY_LINK_NOTE ? null : payment.note ? (
                                    <div className="mt-2 text-xs text-muted-foreground">
                                      {payment.transaction_type === "payment" &&
                                      payment.payment_method === "legacy_import" &&
                                      payment.note === "Imported opening payment balance"
                                        ? text.importedOpeningPaymentNote
                                        : payment.note.replace(/^Correction: /, text.correctionNotePrefix)}
                                    </div>
                                  ) : null}
                                  {/* Who booked it and, for a payment through the link on the
                                      PDF, that nobody was signed in: chips (owner 2026-11-28). */}
                                  {payment.note === MOLLIE_PAY_LINK_NOTE || payment.created_by_name ? (
                                    <div className="mt-2 flex flex-col items-start gap-1.5">
                                      {payment.note === MOLLIE_PAY_LINK_NOTE ? (
                                        <StatusChip tone="info" data-testid="payment-pay-link-chip">
                                          {lang === "de" ? MOLLIE_PAY_LINK_NOTE : "Онлайн-оплата через Mollie (ссылка на оплату без входа)"}
                                        </StatusChip>
                                      ) : null}
                                      {/* Through the pay link nobody is signed in: the journal names the
                                          invoice author, who did not book it. The invoice recipient paid,
                                          unless the receipt names another payer above. */}
                                      {payment.note === MOLLIE_PAY_LINK_NOTE ? (
                                        payment.payer_name ? null : (
                                          <StatusChip data-testid="payment-payer-chip">
                                            {lang === "de" ? "Zahler" : "Плательщик"}: {detail.recipient?.name?.trim() || detail.patient_name}
                                          </StatusChip>
                                        )
                                      ) : payment.created_by_name ? (
                                        <StatusChip data-testid="payment-booked-by-chip">
                                          {lang === "de" ? "Gebucht von" : "Провёл"}: {payment.created_by_name}
                                        </StatusChip>
                                      ) : null}
                                    </div>
                                  ) : null}
                                </div>
                                {/* On a phone the block takes its own line and its buttons wrap (QA T8-15). */}
                                <div className="ml-auto min-w-0 max-w-full text-right">
                                  <div
                                    className={cn(
                                      "whitespace-nowrap font-mono font-semibold tabular-nums",
                                      isReversal ? "text-rose-700" : "text-emerald-700",
                                    )}
                                  >
                                    {isReversal ? "−" : "+"}
                                    {formatMoney(payment.amount_gross, detail?.currency)}
                                  </div>
                                  {/* Real buttons, not text that reads like a label (owner 2026-11-28). */}
                                  {canEdit || canReverse ? (
                                    <div className="mt-2 flex flex-wrap justify-end gap-1.5">
                                      {canEdit ? (
                                        <Button
                                          type="button"
                                          variant="outline"
                                          size="sm"
                                          className="h-7 gap-1.5 px-2 text-xs"
                                          onClick={() => {
                                            setEditingPaymentId(payment.id);
                                            setPaymentCorrectionDirty(false);
                                            setReversingPaymentId("");
                                          }}
                                        >
                                          <Pencil aria-hidden="true" className="size-3.5" />
                                          {lang === "de" ? "Bearbeiten" : "Редактировать"}
                                        </Button>
                                      ) : null}
                                      {canReverse ? (
                                        <Button
                                          type="button"
                                          variant="outline"
                                          size="sm"
                                          className="h-7 gap-1.5 px-2 text-xs"
                                          onClick={() => {
                                            setReversingPaymentId(payment.id);
                                            setEditingPaymentId("");
                                            setReversalNote("");
                                          }}
                                        >
                                          <Undo2 aria-hidden="true" className="size-3.5" />
                                          {text.reversePayment}
                                        </Button>
                                      ) : null}
                                    </div>
                                  ) : null}
                                </div>
                              </div>
                              {editingPaymentId === payment.id && canEdit ? (
                                <PaymentEditForm
                                  lang={lang}
                                  payment={payment}
                                  maxAmount={paymentCorrectionLimit(detail, payment)}
                                  currency={detail.currency ?? "EUR"}
                                  counterparty={counterpartyDetail}
                                  methodLabels={text.paymentMethods}
                                  busy={paymentBusy}
                                  cancelLabel={t.common_cancel}
                                  onCancel={() => setEditingPaymentId("")}
                                  onDirtyChange={setPaymentCorrectionDirty}
                                  splitCategories={
                                    detail.invoice_type === "advance" && detail.advance_categories && !detail.advance_categories.split_frozen
                                      // Only the edited receipt is reversed; other active receipts keep their category allocations.
                                      ? categoriesForPaymentCorrection(detail.advance_categories.categories, payment, paymentTransactions)
                                      : null
                                  }
                                  onSubmit={(payload) => void handleCorrectPayment(payment.id, payload)}
                                />
                              ) : null}
                              {reversingPaymentId === payment.id ? (
                                <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                                  <Input
                                    value={reversalNote}
                                    onChange={(event) => setReversalNote(event.target.value)}
                                    placeholder={text.reversalReason}
                                    className={shellInputClassName}
                                  />
                                  <div className="flex gap-2">
                                    <Button
                                      type="button"
                                      variant="outline"
                                      data-inline-cancel=""
                                      onClick={() => {
                                        setReversingPaymentId("");
                                        setReversalNote("");
                                      }}
                                    >
                                      {t.common_cancel}
                                    </Button>
                                    <Button
                                      type="button"
                                      disabled={paymentBusy || !reversalNote.trim()}
                                      onClick={() => void handleReversePayment(payment.id)}
                                    >
                                      {text.reversePayment}
                                    </Button>
                                  </div>
                                </div>
                              ) : null}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                </SectionCard>

                <div id={INVOICE_CREDIT_NOTE_SECTION_ID} className="scroll-mt-4">
                <SectionCard icon={FileMinus} title={t.finance_credit_note_section_title}>
                  <div className="space-y-4">
                    {access.canManage && !["draft", "cancelled"].includes(detail.status) && Number(detail.adjusted_total_gross ?? detail.total_gross) > 0 ? (
                      <CreditNoteForm
                        key={detail.id}
                        lines={detail.creditable_lines}
                        limit={creditNoteLimitGross}
                        isAdvance={detail.invoice_type === "advance"}
                        draft={creditNoteForm}
                        onChange={(update) => setCreditNoteForm(update)}
                        preview={creditNotePreview}
                        currency={detail.currency ?? "EUR"}
                        minDate={appDateKeyOf(detail.issued_at)}
                        busy={creditNoteBusy}
                        portalOption={!counterpartyDetail}
                        onSubmit={() => void handleCreateCreditNote()}
                      />
                    ) : null}
                    {(() => {
                      // What the credit note releases besides the invoice
                      // amount (QA D-63, D-64): shown before it is issued.
                      if (!access.canManage || creditNotePreview.error) return null;
                      const releases = creditNoteReleases(
                        detail,
                        creditNotePreview.gross,
                        creditedSupplierCostGross(detail.creditable_lines, detail.line_items, creditNoteSelection),
                      );
                      if (releases.prepayment <= 0 && releases.supplierCost <= 0) return null;
                      return (
                        <ShellBanner tone="warning">
                          {releases.prepayment > 0
                            ? lang === "de"
                              ? `Die angerechnete Vorauszahlung sinkt um ${formatMoney(releases.prepayment, detail.currency)}: Die Anzahlung wird in dieser Höhe per Gutschrift geschlossen, das Geld wird erstattbares Guthaben des Patienten. `
                              : `Зачтённая предоплата уменьшится на ${formatMoney(releases.prepayment, detail.currency)}: аванс будет закрыт кредит-нотой на эту сумму, деньги станут переплатой пациента (к возврату). `
                            : ""}
                          {releases.supplierCost > 0
                            ? lang === "de"
                              ? `Weiterberechnete Kosten über ${formatMoney(releases.supplierCost, detail.currency)} gelten danach wieder als nicht berechnet (Liste „Kosten zur Weiterberechnung“).`
                              : `Перевыставленные расходы на ${formatMoney(releases.supplierCost, detail.currency)} снова станут невыставленными (список «Расходы для перевыставления»).`
                            : ""}
                        </ShellBanner>
                      );
                    })()}
                    {creditNoteError ? <ShellBanner tone="error">{creditNoteError}</ShellBanner> : null}
                    {creditNoteNotice ? <ShellBanner tone="warning">{creditNoteNotice}</ShellBanner> : null}
                    {creditNoteTransactions.length === 0 ? (
                      <div className="rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
                        {t.finance_credit_note_empty}
                      </div>
                    ) : (
                      <div className="space-y-2">
                        {creditNoteTransactions.map((credit) => {
                          const isReversal = credit.transaction_type === "reversal";
                          const canReverse = access.canManage && !isReversal && !credit.is_reversed && detail.status !== "cancelled";
                          return (
                            <div key={credit.id} className={cn("rounded-lg border border-border/70 bg-background/70 p-3", credit.is_reversed && "opacity-70")}>
                              {/* A long reason or number breaks inside the card on a phone (QA T8-15). */}
                              <div className="flex flex-wrap items-start justify-between gap-3">
                                <div className="min-w-[12rem] flex-1 [overflow-wrap:anywhere]">
                                  <div className="flex flex-wrap items-center gap-2">
                                    <span className="font-semibold text-foreground">{credit.document_number}</span>
                                    {isReversal ? <StatusBadge tone="info">{t.finance_credit_note_reversal}</StatusBadge> : null}
                                    {credit.is_reversed ? <StatusBadge tone="neutral">{text.reversed}</StatusBadge> : null}
                                  </div>
                                  <div className="mt-1 text-xs text-muted-foreground">{formatDate(credit.issued_on, locale, t.common_not_set)} · {credit.reason}</div>
                                  {counterpartyDetail ? null : (
                                    <div className="mt-1 text-xs text-muted-foreground">
                                      {credit.portal_visible ? t.finance_credit_note_visible_in_portal : t.finance_credit_note_staff_only}
                                    </div>
                                  )}
                                  <CreditNoteLinesSummary credit={credit} currency={detail.currency ?? "EUR"} invoiceLines={detail.line_items} />
                                </div>
                                <div className="ml-auto min-w-0 max-w-full text-right">
                                  <div className={cn("font-mono font-semibold tabular-nums", isReversal ? "text-foreground" : "text-emerald-700")}>{isReversal ? "+" : "−"}{formatMoney(credit.amount_gross, detail?.currency)}</div>
                                  <div className="mt-1 text-xs tabular-nums text-muted-foreground">
                                    {t.finance_credit_note_preview
                                      .replace("{net}", formatMoney(credit.amount_net, detail?.currency))
                                      .replace("{vat}", formatMoney(credit.amount_vat, detail?.currency))
                                      .replace("{gross}", formatMoney(credit.amount_gross, detail?.currency))}
                                  </div>
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className="mt-1 h-7 gap-1 px-2 text-xs"
                                    onClick={() =>
                                      void downloadCreditNotePdf(detail.id, credit.id, credit.document_number).catch(() =>
                                        setCreditNoteError(t.finance_credit_note_pdf_error),
                                      )
                                    }
                                  >
                                    <Download className="size-3.5" />
                                    {t.finance_credit_note_pdf}
                                  </Button>
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className="mt-1 h-7 gap-1 px-2 text-xs"
                                    title="ZUGFeRD / Factur-X (EN 16931, CII)"
                                    data-testid="credit-note-zugferd-xml"
                                    onClick={() =>
                                      void downloadCreditNoteZugferdXml(detail.id, credit.id, credit.document_number).catch((error) =>
                                        setCreditNoteError(zugferdErrorMessage(error, lang, t.finance_credit_note_pdf_error)),
                                      )
                                    }
                                  >
                                    <Download className="size-3.5" />
                                    {lang === "de" ? "E-Rechnung XML" : "E-счёт XML"}
                                  </Button>
                                  {canReverse ? (
                                    <Button type="button" variant="outline" size="sm" className="mt-1 h-7 gap-1.5 px-2 text-xs" onClick={() => { setReversingCreditNoteId(credit.id); setCreditNoteReversalReason(""); }}>
                                      <Undo2 aria-hidden="true" className="size-3.5" />
                                      {t.finance_credit_note_reverse}
                                    </Button>
                                  ) : null}
                                </div>
                              </div>
                              {reversingCreditNoteId === credit.id ? (
                                <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                                  <Input value={creditNoteReversalReason} onChange={(event) => setCreditNoteReversalReason(event.target.value)} placeholder={t.finance_credit_note_reversal_reason} className={shellInputClassName} />
                                  <div className="flex gap-2">
                                    <Button type="button" variant="outline" onClick={() => { setReversingCreditNoteId(""); setCreditNoteReversalReason(""); }}>{t.common_cancel}</Button>
                                    <Button type="button" disabled={creditNoteBusy || !creditNoteReversalReason.trim()} onClick={() => void handleReverseCreditNote(credit.id)}>{t.finance_credit_note_reverse}</Button>
                                  </div>
                                </div>
                              ) : null}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                </SectionCard>
                </div>

                {Number(detail.credit_balance ?? 0) > 0 || (detail.credit_transfers?.length ?? 0) > 0 ? (
                  <SectionCard icon={WalletCards} title={t.finance_credit_section_title}>
                    <CreditBalancePanel
                      key={detail.id}
                      invoiceId={detail.id}
                      currency={detail.currency ?? "EUR"}
                      creditBalance={detail.credit_balance}
                      transfers={detail.credit_transfers}
                      targets={detail.credit_transfer_targets}
                      canManage={access.canManage}
                      released={!["draft", "cancelled"].includes(detail.status)}
                      counterparty={counterpartyDetail}
                      onChanged={() => setReloadToken((current) => current + 1)}
                    />
                  </SectionCard>
                ) : null}

                <SectionCard icon={Undo2} title={text.refunds}>
                  <div className="space-y-4">
                    <div className="flex flex-wrap items-start justify-end gap-3">
                      <div className="rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-right">
                        <div className="text-xs text-muted-foreground">
                          {lang === "de" ? "Verfügbar zur Auszahlung" : "Доступно к возврату"}
                        </div>
                        <div className="font-mono font-semibold tabular-nums text-foreground">
                          {formatMoney(detail.refundable_cash_amount ?? 0, detail?.currency)}
                        </div>
                      </div>
                    </div>

                    {access.canManage &&
                    !["draft", "cancelled"].includes(detail.status) &&
                    Number(detail.refundable_cash_amount ?? 0) > 0 ? (
                      <div className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-3 sm:grid-cols-2 lg:grid-cols-3">
                        <Field label={text.refundAmount}>
                          <MoneyInput
                            value={refundForm.amountGross}
                            onChange={(event) =>
                              setRefundForm((current) => ({
                                ...current,
                                amountGross: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={text.paymentMethod}>
                          <NativeComboboxSelect
                            value={refundForm.paymentMethod}
                            onChange={(event) =>
                              setRefundForm((current) => ({
                                ...current,
                                paymentMethod: event.target.value,
                              }))
                            }
                            className={selectClassName}
                          >
                            {[
                              "bank_transfer",
                              "card",
                              "cash",
                              "direct_debit",
                              "cheque",
                              "mollie",
                              "other",
                            ].map((method) => (
                              <option key={method} value={method}>
                                {text.paymentMethods[method]}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={text.refundDate}>
                          <GuardedDateInput
                            key={`refund-date:${detail.id}`}
                            onRefusedChange={setRefundDateRefused}
                            min={appDateKeyOf(detail.issued_at)}
                            max={appDateKey()}
                            value={refundForm.refundedOn}
                            onChange={(event) =>
                              setRefundForm((current) => ({
                                ...current,
                                refundedOn: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={text.refundReason} className="sm:col-span-2">
                          <Input
                            value={refundForm.reason}
                            onChange={(event) =>
                              setRefundForm((current) => ({
                                ...current,
                                reason: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={text.paymentReference}>
                          <Input
                            value={refundForm.paymentReference}
                            onChange={(event) =>
                              setRefundForm((current) => ({
                                ...current,
                                paymentReference: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={text.refundNote} className="sm:col-span-2">
                          <Input
                            value={refundForm.note}
                            onChange={(event) =>
                              setRefundForm((current) => ({
                                ...current,
                                note: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <div className="flex flex-col items-end justify-end gap-1.5">
                          {refundProblem ? (
                            <p className="text-right text-xs text-rose-700" aria-live="polite" data-testid="refund-problem">
                              {refundProblem}
                            </p>
                          ) : null}
                          <Button
                            type="button"
                            disabled={
                              refundBusy ||
                              refundDateRefused ||
                              !(parseMoneyInput(refundForm.amountGross) > 0) ||
                              parseMoneyInput(refundForm.amountGross) >
                                Number(detail.refundable_cash_amount ?? 0) ||
                              !refundForm.reason.trim() ||
                              !refundForm.refundedOn
                            }
                            onClick={() => void handleRecordRefund()}
                          >
                            {refundBusy ? (
                              <LoaderCircle className="mr-2 size-4 animate-spin" />
                            ) : null}
                            {text.recordRefund}
                          </Button>
                        </div>
                      </div>
                    ) : null}

                    {refundError ? <ShellBanner tone="error">{refundError}</ShellBanner> : null}

                    {cashRefundTransactions.length === 0 ? (
                      <div className="rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
                        {text.noRefunds}
                      </div>
                    ) : (
                      <div className="space-y-2">
                        {cashRefundTransactions.map((refund) => {
                          const isReversal = refund.transaction_type === "reversal";
                          const isCreditTransfer = refund.payment_method === CREDIT_TRANSFER_METHOD;
                          const canReverse =
                            access.canManage &&
                            !isReversal &&
                            !refund.is_reversed &&
                            !isCreditTransfer &&
                            detail.status !== "cancelled";
                          return (
                            <div
                              key={refund.id}
                              className={cn(
                                "rounded-lg border border-border/70 bg-background/70 p-3",
                                refund.is_reversed && "opacity-70",
                              )}
                            >
                              <div className="flex flex-wrap items-start justify-between gap-3">
                                <div className="min-w-0">
                                  <div className="flex flex-wrap items-center gap-2">
                                    <span className="font-semibold text-foreground">
                                      {isReversal ? text.reversal : text.refundEntry}
                                    </span>
                                    {refund.is_reversed ? (
                                      <StatusBadge tone="neutral">{text.reversed}</StatusBadge>
                                    ) : null}
                                  </div>
                                  <div className="mt-1 text-xs text-muted-foreground">
                                    {formatDate(refund.refunded_on, locale, t.common_not_set)} ·{" "}
                                    {isCreditTransfer
                                      ? t.finance_refund_credit_transfer_to.replace(
                                          "{number}",
                                          refund.payment_reference ?? "—",
                                        )
                                      : refund.reason}
                                  </div>
                                  <div className="mt-1 text-xs text-muted-foreground">
                                    {text.paymentMethods[refund.payment_method] ?? refund.payment_method}
                                    {refund.payment_reference ? ` · ${refund.payment_reference}` : ""}
                                  </div>
                                  {refund.note ? (
                                    <div className="mt-2 text-xs text-muted-foreground">{refund.note}</div>
                                  ) : null}
                                  {refund.created_by_name ? (
                                    <div className="mt-1 text-xs text-muted-foreground">
                                      {refund.created_by_name}
                                    </div>
                                  ) : null}
                                </div>
                                <div className="text-right">
                                  <div
                                    className={cn(
                                      "font-mono font-semibold tabular-nums",
                                      isReversal ? "text-foreground" : "text-rose-700",
                                    )}
                                  >
                                    {isReversal ? "+" : "−"}
                                    {formatMoney(refund.amount_gross, detail?.currency)}
                                  </div>
                                  {canReverse ? (
                                    <Button
                                      type="button"
                                      variant="outline"
                                      size="sm"
                                      className="mt-1 h-7 gap-1.5 px-2 text-xs"
                                      onClick={() => {
                                        setReversingRefundId(refund.id);
                                        setRefundReversalReason("");
                                      }}
                                    >
                                      <Undo2 aria-hidden="true" className="size-3.5" />
                                      {text.reverseRefund}
                                    </Button>
                                  ) : null}
                                </div>
                              </div>
                              {reversingRefundId === refund.id ? (
                                <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                                  <Input
                                    value={refundReversalReason}
                                    onChange={(event) => setRefundReversalReason(event.target.value)}
                                    placeholder={text.reversalReason}
                                    className={shellInputClassName}
                                  />
                                  <div className="flex gap-2">
                                    <Button
                                      type="button"
                                      variant="outline"
                                      onClick={() => {
                                        setReversingRefundId("");
                                        setRefundReversalReason("");
                                      }}
                                    >
                                      {t.common_cancel}
                                    </Button>
                                    <Button
                                      type="button"
                                      disabled={refundBusy || !refundReversalReason.trim()}
                                      onClick={() => void handleReverseRefund(refund.id)}
                                    >
                                      {text.reverseRefund}
                                    </Button>
                                  </div>
                                </div>
                              ) : null}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                </SectionCard>

                {detail.invoice_type !== "advance" &&
                (creditablePrepayments(detail.available_prepayments).length > 0 ||
                  (detail.prepayment_allocations?.length ?? 0) > 0) ? (
                  <SectionCard icon={Banknote} title={text.prepayment}>
                    <div className="space-y-4">
                      {(detail.prepayment_allocations?.length ?? 0) > 0 ? (
                        <div className="space-y-2">
                          {detail.prepayment_allocations?.map((allocation) => (
                            <div
                              key={allocation.id}
                              className="flex items-center justify-between gap-4 rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-sm"
                            >
                              <span className="text-muted-foreground">
                                {allocation.advance_invoice_number}
                              </span>
                              <span className="font-mono font-semibold tabular-nums text-foreground">
                                {formatMoney(allocation.amount_gross, detail?.currency)}
                              </span>
                              {/* An advance deducted on an issued final invoice goes only with its Storno (money QA 2026-11-15, S1-2). */}
                              {access.canManage && !prepaymentLockedByFinal(detail) ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="icon"
                                  className="size-7 rounded-md"
                                  disabled={prepaymentBusy}
                                  onClick={() =>
                                    void handleReleasePrepayment(allocation.id)
                                  }
                                  aria-label={
                                    lang === "de"
                                      ? "Vorauszahlung entfernen"
                                      : "Убрать предоплату"
                                  }
                                >
                                  <X className="size-3.5" />
                                </Button>
                              ) : null}
                            </div>
                          ))}
                        </div>
                      ) : null}
                      {creditablePrepayments(detail.available_prepayments).length > 0 && access.canManage ? (
                        <div className="grid gap-3 sm:grid-cols-[1fr_10rem_auto] sm:items-end">
                          <Field label={text.availableAdvance}>
                            <NativeComboboxSelect
                              value={prepaymentInvoiceId}
                              onChange={(event) => {
                                const invoiceId = event.target.value;
                                const advance = creditablePrepayments(detail.available_prepayments).find(
                                  (item) => item.invoice_id === invoiceId,
                                );
                                setPrepaymentInvoiceId(invoiceId);
                                setPrepaymentAmount(
                                  advance
                                    ? cappedPrepaymentAmount(
                                        advance.available_amount,
                                        detail.balance_due,
                                      )
                                    : "",
                                );
                              }}
                              className={selectClassName}
                            >
                              {creditablePrepayments(detail.available_prepayments).map((advance) => (
                                <option key={advance.invoice_id} value={advance.invoice_id}>
                                  {advance.invoice_number} · {formatMoney(advance.available_amount, detail?.currency)}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={text.amountToApply}>
                            <MoneyInput
                              value={prepaymentAmount}
                              onChange={(event) => setPrepaymentAmount(event.target.value)}
                              className={shellInputClassName}
                            />
                          </Field>
                          <Button
                            type="button"
                            disabled={
                              prepaymentBusy ||
                              !prepaymentInvoiceId ||
                              !(parseMoneyInput(prepaymentAmount) > 0)
                            }
                            onClick={() => void handleApplyPrepayment()}
                          >
                            {prepaymentBusy ? (
                              <LoaderCircle className="mr-2 size-4 animate-spin" />
                            ) : null}
                            {text.applyPrepayment}
                          </Button>
                        </div>
                      ) : null}
                      {prepaymentError ? (
                        <ShellBanner tone="error">{prepaymentError}</ShellBanner>
                      ) : null}
                    </div>
                  </SectionCard>
                ) : null}

                {detail.invoice_type === "advance" && detail.advance_settlement ? (
                  <SectionCard icon={Calculator} title={lang === "de" ? "Abrechnung über die Schlussrechnung" : "Расчёт через финальный счёт"}>
                    <div className="space-y-3 text-sm">
                      <p className="text-muted-foreground">
                        {lang === "de"
                          ? `Die Schlussrechnung ${detail.advance_settlement.final_invoice_number} berechnet die Leistung und zieht ${formatMoney(detail.advance_settlement.applied_amount, detail.currency)} dieser Anzahlung ab.${Number(detail.advance_settlement.other_applied_amount ?? 0) > 0 ? ` ${formatMoney(detail.advance_settlement.other_applied_amount, detail.currency)} dieser Anzahlung wurden bereits auf andere Rechnungen angerechnet.` : ""} Weitere Zahlungen bitte auf die Schlussrechnung buchen (offen: ${formatMoney(detail.advance_settlement.final_balance_due, detail.currency)}).`
                          : `Финальный счёт ${detail.advance_settlement.final_invoice_number} выставляет услуги и зачитывает ${formatMoney(detail.advance_settlement.applied_amount, detail.currency)} из этого аванса.${Number(detail.advance_settlement.other_applied_amount ?? 0) > 0 ? ` Ещё ${formatMoney(detail.advance_settlement.other_applied_amount, detail.currency)} из него зачтено в другие счета.` : ""} Дальнейшие оплаты записывайте на финальный счёт (к оплате: ${formatMoney(detail.advance_settlement.final_balance_due, detail.currency)}).`}
                      </p>
                      {Number(detail.advance_settlement.open_rest ?? 0) > 0 ? (
                        <div className="space-y-2 rounded-lg border border-amber-200 bg-amber-50/60 p-3">
                          <p className="text-amber-900">
                            {lang === "de"
                              ? `Offener Rest dieser Anzahlung: ${formatMoney(detail.advance_settlement.open_rest, detail.currency)}${Number(detail.advance_settlement.unpaid_rest ?? 0) > 0 ? `, davon nicht bezahlt ${formatMoney(detail.advance_settlement.unpaid_rest, detail.currency)}` : ""}. Eine Gutschrift schließt ihn: Nicht Bezahltes wird nicht mehr verlangt, bezahltes, nicht angerechnetes Geld wird Guthaben des Patienten (Erstattung oder Umbuchung).`
                              : `Открытый остаток аванса: ${formatMoney(detail.advance_settlement.open_rest, detail.currency)}${Number(detail.advance_settlement.unpaid_rest ?? 0) > 0 ? `, из них не оплачено ${formatMoney(detail.advance_settlement.unpaid_rest, detail.currency)}` : ""}. Кредит-нота закроет его: неоплаченное больше не требуется, оплаченная, но не зачтённая сумма станет переплатой пациента (к возврату или переносу).`}
                          </p>
                          {access.canManage ? (
                            <Button
                              type="button"
                              variant="outline"
                              disabled={advanceRestBusy}
                              onClick={() => void handleCloseAdvanceRest()}
                            >
                              {advanceRestBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                              {lang === "de" ? "Rest per Gutschrift schließen" : "Закрыть остаток кредит-нотой"}
                            </Button>
                          ) : null}
                        </div>
                      ) : null}
                      {advanceRestError ? <ShellBanner tone="error">{advanceRestError}</ShellBanner> : null}
                    </div>
                  </SectionCard>
                ) : null}

                {detail.patient_id ? (
                <SectionCard icon={UsersRound} title={t.providers_linked_patients}>
                  <div className="overflow-hidden rounded-lg border border-border/70 bg-card">
                    {[
                      {
                        key: "patient",
                        label: t.invoices_patient,
                        href: `/patients?patient=${detail.patient_id}`,
                      },
                      ...(detail.order_id ? [{
                        key: "order",
                        label: text.linkedOrder,
                        href: `/orders?order=${detail.order_id}&patient=${detail.patient_id}`,
                      }] : []),
                      ...(detail.order_id && detail.quote_id ? [{
                        key: "quotes",
                        label: text.quotes,
                        href: `/contracts?quote=${detail.quote_id}&order=${detail.order_id}&patient=${detail.patient_id}&tab=quotes`,
                      }] : []),
                      {
                        key: "documents",
                        label: t.nav_documents,
                        href: detail.order_id
                          ? `/documents?order=${detail.order_id}&patient=${detail.patient_id}`
                          : `/documents?patient=${detail.patient_id}`,
                      },
                    ].map((link) => (
                      <button
                        key={link.key}
                        type="button"
                        className="group flex w-full items-center gap-2.5 border-b border-border/50 px-3 py-2 text-left transition-colors last:border-b-0 hover:bg-muted/20"
                        onClick={() => window.open(link.href, "_blank", "noopener,noreferrer")}
                      >
                        <span className="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
                          {link.label}
                        </span>
                        <ArrowUpRight className="size-3.5 shrink-0 text-muted-foreground group-hover:text-orange-700" />
                      </button>
                    ))}
                  </div>
                </SectionCard>
                ) : detail.recipient_provider_id ? (
                <SectionCard icon={Building2} title={lang === "de" ? "Verknüpfte Klinik / Anbieter" : "Связанная клиника / провайдер"}>
                  <div className="overflow-hidden rounded-lg border border-border/70 bg-card">
                    <button
                      type="button"
                      className="group flex w-full items-center gap-2.5 px-3 py-2 text-left transition-colors hover:bg-muted/20"
                      onClick={() => window.open(`/providers?provider=${detail.recipient_provider_id}`, "_blank", "noopener,noreferrer")}
                    >
                      <span className="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
                        {detail.recipient_provider_name || detail.recipient?.name || (lang === "de" ? "Klinik öffnen" : "Открыть клинику")}
                      </span>
                      <ArrowUpRight className="size-3.5 shrink-0 text-muted-foreground group-hover:text-orange-700" />
                    </button>
                  </div>
                </SectionCard>
                ) : null}

                <div className="space-y-4">
                    {detail.patient_id ? (
                    <section className="relative rounded-lg border border-border/70 bg-card p-6">
                      <h2 className={tokens.text.sectionTitle}>
                        <SectionHeading icon={ContactRound}>{t.revenue_invoices_patient_preview}</SectionHeading>
                      </h2>
                      <Button
                        type="button"
                        variant="outline"
                        size="icon"
                        className="absolute right-4 top-4 size-8 rounded-lg"
                        onClick={() => setVisibilityDialogOpen(true)}
                        disabled={!access.canManage}
                        aria-label={t.common_edit}
                      >
                        <Pencil className="size-3.5" />
                      </Button>
                      <div className="mt-5 grid gap-1.5 md:grid-cols-2">
                        <MiniMetric
                          label={t.revenue_invoices_preview_portal}
                          value={
                            // The portal never lists drafts (server rule); the
                            // visibility flags apply once the invoice is released.
                            !isInvoiceReleased(detail)
                              ? text.draftHiddenFromPortal
                              : detail.portal_visibility?.visible_to_patient
                              ? t.revenue_invoices_visible
                              : t.revenue_invoices_hidden_from_patient
                          }
                        />
                        <MiniMetric
                          label={t.revenue_invoices_preview_amounts}
                          value={
                            detail.portal_visibility?.amounts_visible_to_patient
                              ? formatMoney(detail.total_gross, detail?.currency)
                              : t.revenue_invoices_hidden_from_patient
                          }
                        />
                        <MiniMetric
                          label={t.revenue_invoices_preview_lines}
                          value={
                            detail.portal_visibility?.line_items_visible_to_patient
                              ? t.revenue_invoices_line_count_visible.replace(
                                  "{count}",
                                  String(detail.line_items?.length ?? 0),
                                )
                              : t.revenue_invoices_hidden_from_patient
                          }
                        />
                        <MiniMetric
                          label={t.revenue_invoices_preview_pdf}
                          value={
                            detail.portal_visibility?.pdf_visible_to_patient
                              ? t.revenue_invoices_pdf_available
                              : t.revenue_invoices_pdf_blocked
                          }
                        />
                      </div>
                      {detail.portal_visibility?.redaction_reason ? (
                        <div className="mt-4">
                          <StatusBadge tone="warning">
                            {redactionReasonLabel(detail.portal_visibility.redaction_reason)}
                          </StatusBadge>
                        </div>
                      ) : null}
                    </section>
                    ) : null}

                    <section className="relative rounded-lg border border-border/70 bg-card p-6">
                      <h2 className={tokens.text.sectionTitle}>
                        <SectionHeading icon={Wallet}>{payerSectionTitle}</SectionHeading>
                      </h2>
                      <Button
                        type="button"
                        variant="outline"
                        size="icon"
                        className="absolute right-4 top-4 size-8 rounded-lg"
                        onClick={() => setPayerDialogOpen(true)}
                        // The payer is printed on the issued invoice; the server
                        // refuses changes after release (cancel and reissue).
                        disabled={!access.canEditPayer || isInvoiceReleased(detail)}
                        aria-label={t.common_edit}
                        title={
                          isInvoiceReleased(detail)
                            ? counterpartyDetail
                              ? text.recipientLockedAfterRelease
                              : text.payerLockedAfterRelease
                            : undefined
                        }
                      >
                        <Pencil className="size-3.5" />
                      </Button>
                      <div className="mt-5 grid gap-1.5 md:grid-cols-2">
                        <MiniMetric
                          label={t.revenue_invoices_contact_name}
                          value={
                            detail.payer?.contact_name ??
                            detail.payer?.patient_name ??
                            detail.payer?.relation_patient_name ??
                            t.common_not_set
                          }
                        />
                        {/* Without a stored payer role the recipient block below
                            already names the recipient; «Получатель счёта: Не указано»
                            next to it contradicted it (QA C-9). */}
                        {paidByOther || knownPayerRole(detail.payer?.role) || !detail.recipient ? <MiniMetric
                          label={text.payerRole}
                          value={paidByOther ? text.payerRoleRecipientOnly.replace("{name}", paidByOther) : payerRoleLabel(
                            detail.payer?.role,
                            {
                              contracting_party: text.payerRoleContractingParty,
                              cost_bearer: text.payerRoleCostBearer,
                              invoice_address: text.payerRoleInvoiceAddress,
                            },
                            t.common_not_set,
                          )}
                        /> : null}
                        {/* The relationship is the payer's to the patient. */}
                        {counterpartyDetail ? null : (
                          <MiniMetric
                            label={t.revenue_invoices_relationship}
                            value={invoicePayerRelationshipLabel(
                              detail.payer?.contact_relationship,
                              detail.payer?.relation_type,
                              patientRelationTypeLabel,
                              lang === "de" ? "de" : "ru",
                            ) || t.common_not_set}
                          />
                        )}
                        <MiniMetric
                          label={t.revenue_invoices_email}
                          value={detail.payer?.contact_email ?? t.common_not_set}
                        />
                        <MiniMetric
                          label={t.revenue_invoices_phone}
                          value={detail.payer?.contact_phone ?? t.common_not_set}
                        />
                      </div>
                      {detail.recipient ? (
                        <div className="mt-4 space-y-1 text-sm [overflow-wrap:anywhere]" data-testid="invoice-recipient">
                          <p className="text-xs text-muted-foreground">
                            {/* «Адрес для счёта» bears no costs: no «— плательщик» (QA T4-13). */}
                            {paidByOther || detail.payer?.role === "invoice_address"
                              ? text.payerRole
                              : counterpartyDetail
                              ? text.recipientAddress
                              : detail.recipient.is_payer
                              ? t.revenue_invoices_recipient_payer
                              : t.revenue_invoices_recipient_patient}
                          </p>
                          <p className="font-medium">{detail.recipient.name}</p>
                          {invoiceRecipientAddressLines(detail.recipient).map((line) => (
                            <p key={line}>{line}</p>
                          ))}
                          {(
                            [
                              [text.recipientEmail, detail.recipient.email],
                              [text.recipientVatId, detail.recipient.vat_id],
                              [text.recipientTaxNumber, detail.recipient.tax_number],
                              [
                                lang === "de" ? "Leitweg-ID / Bestellref." : "Leitweg-ID / референс",
                                detail.recipient.buyer_reference,
                              ],
                            ] as const
                          ).map(([label, value]) =>
                            value ? (
                              <p key={label} className="text-xs text-muted-foreground">
                                {label}: <span className="text-foreground">{value}</span>
                              </p>
                            ) : null,
                          )}
                          {detail.recipient.service_recipient_name ? (
                            <p className="text-xs text-muted-foreground">
                              {text.serviceRecipient}: {detail.recipient.service_recipient_name}
                            </p>
                          ) : null}
                          {!detail.recipient.has_postal_address ? (
                            <StatusBadge tone="warning">
                              {t.revenue_invoices_recipient_address_missing}
                            </StatusBadge>
                          ) : null}
                        </div>
                      ) : null}
                      {detail.release_checks?.warnings?.length ? (
                        <div className="mt-4 space-y-1.5" data-testid="invoice-release-checks">
                          <h3><SectionHeading icon={ClipboardCheck}>{text.releaseChecks}</SectionHeading></h3>
                          {detail.release_checks.warnings.map((warning) => (
                            <p
                              key={warning.code}
                              className="rounded-md bg-amber-50 px-2.5 py-1.5 text-xs leading-5 text-amber-900 dark:bg-amber-950/40 dark:text-amber-100"
                            >
                              {invoiceReleaseWarningText(warning, lang, detail.currency, { orderBound: Boolean(detail.order_id) })}
                            </p>
                          ))}
                        </div>
                      ) : null}
                    </section>
                  </div>

                {/* Sibling keys differ: one key on both left stale Storno blocks behind (QA T5-23). */}
                <StornoDocumentCard key={`storno-${detail.id}`} invoice={detail} />
                <DunningBlockPanel
                  key={`dunning-${detail.id}`}
                  invoice={detail}
                  canManage={access.canManage}
                  onChanged={() => setReloadToken((current) => current + 1)}
                />
                {/* A draft has no reminders: no how-to text (owner rule, QA3). */}
                {dunningBlockKey && dunningBlockKey !== "invoices_workspace_dunning_not_sent" ? (
                  <StatusChip id="invoice-dunning-block-reason" role="status" tone="warning" className="w-fit">
                    <CircleAlert aria-hidden="true" className="size-3.5" />
                    {t[dunningBlockKey]}
                  </StatusChip>
                ) : null}
                {dunningError && !dunningDialogOpen ? <ShellBanner tone="error">{dunningError}</ShellBanner> : null}
                {access.canManage && dunningDeadline && !dunningBlockKey ? (
                  <p id="invoice-dunning-deadline" className="text-sm text-muted-foreground">
                    {dunningDeadlineHint(dunningDeadline, lang, canOverrideDunningDeadline)}
                  </p>
                ) : null}
                <DataTableSurface
                  rows={dunningEvents}
                  columns={
                    [
                      {
                        id: "level",
                        label: text.dunningTitle,
                        accessor: (event) => dunningLevelLabel(event.level),
                        sortable: true,
                        required: true,
                        width: 190,
                        render: (event) => (
                          <StatusBadge tone={dunningLevelTone(event.level)}>
                            {dunningLevelLabel(event.level)}
                          </StatusBadge>
                        ),
                      },
                      {
                        id: "sent_at",
                        label: t.appointments_date,
                        accessor: (event) => event.sent_at ?? "",
                        filterType: "date",
                        sortable: true,
                        width: 170,
                        render: (event) => (
                          <span className="whitespace-nowrap font-mono text-xs tabular-nums text-foreground">
                            {formatDateTime(event.sent_at, locale, t.common_not_set)}
                          </span>
                        ),
                      },
                      {
                        id: "payment_due_date",
                        label: t.revenue_invoices_dunning_new_deadline,
                        accessor: (event) => event.payment_due_date ?? "",
                        filterType: "date",
                        sortable: true,
                        width: 150,
                        render: (event) => (
                          <span className="whitespace-nowrap font-mono text-xs tabular-nums text-foreground">
                            {formatDate(event.payment_due_date, locale, t.common_not_set)}
                          </span>
                        ),
                      },
                      {
                        id: "letter",
                        label: t.revenue_invoices_dunning_letter,
                        accessor: (event) => dunningLetterFileName(event, detail?.invoice_number),
                        width: 170,
                        render: (event) => (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-7 gap-1.5 rounded-lg text-xs"
                            title={dunningLetterFileName(event, detail?.invoice_number)}
                            onClick={() => {
                              if (!detail) return;
                              void downloadDunningLetter(
                                detail.id,
                                event.id,
                                dunningLetterFileName(event, detail.invoice_number),
                              ).catch((error) =>
                                setDunningError(
                                  error instanceof Error ? error.message : text.pdfDownloadError,
                                ),
                              );
                            }}
                          >
                            <Download className="size-3.5" />
                            {t.revenue_invoices_dunning_letter_download}
                          </Button>
                        ),
                      },
                      {
                        id: "balance_due",
                        label: text.dunningBalanceDue,
                        accessor: (event) => Number(event.balance_due),
                        sortable: true,
                        width: 140,
                        render: (event) => (
                          <span className="block text-right font-mono text-xs font-semibold tabular-nums text-foreground">
                            {formatMoney(event.balance_due, detail?.currency)}
                          </span>
                        ),
                      },
                      {
                        id: "responsible",
                        label: text.dunningResponsible,
                        // The automatic run is the system, not a person (QA D2-12).
                        accessor: (event) => (event.automatic ? text.system : event.created_by_name ?? text.system),
                        sortable: true,
                        width: 200,
                        render: (event) => (
                          <span className="block truncate font-mono text-xs text-foreground">
                            {event.automatic ? text.system : event.created_by_name ?? text.system}
                          </span>
                        ),
                      },
                      {
                        id: "note",
                        label: text.dunningNote,
                        accessor: (event) => (event.automatic ? automaticDunningNote(event.level, lang) : event.note ?? ""),
                        searchable: true,
                        width: 320,
                        render: (event) => {
                          const note = event.automatic ? automaticDunningNote(event.level, lang) : event.note?.trim();
                          return (
                            <span className="block truncate text-xs text-foreground" title={note || undefined}>
                              {note || t.common_not_set}
                            </span>
                          );
                        },
                      },
                    ] satisfies ColumnDef<(typeof dunningEvents)[number]>[]
                  }
                  rowId={(event) => event.id}
                  dictionary={t as unknown as Record<string, string>}
                  emptyState={
                    <div className="px-4 py-6 text-center text-sm text-muted-foreground">
                      {text.noDunningEvents}
                    </div>
                  }
                  toolbarStart={
                    <>
                      <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                        <SectionHeading icon={BellRing}>{text.dunningTitle}</SectionHeading>
                      </span>
                      {/* Never on a draft: only the reason is said next to it, no
                          disabled button beside it (F-C9, QA 2026-11-16 B-3). */}
                      {/* Nor on a cancelled one (QA verify2 B-5). */}
                      {detail.status === "draft" || detail.status === "cancelled" ? null : (
                      <Button
                        type="button"
                        size="sm"
                        className="h-8 shrink-0 self-center rounded-lg"
                        onClick={() => {
                          setDunningError(null);
                          setDunningDialogOpen(true);
                        }}
                        disabled={!canCreateDunning}
                        title={dunningBlockKey ? t[dunningBlockKey] : undefined}
                        aria-describedby={
                          dunningBlockKey && dunningBlockKey !== "invoices_workspace_dunning_not_sent"
                            ? "invoice-dunning-block-reason"
                            : dunningDeadline
                              ? "invoice-dunning-deadline"
                              : undefined
                        }
                      >
                        {dunningActionLabel}
                      </Button>
                      )}
                      <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
                    </>
                  }
                />

                {!detail.line_items || detail.line_items.length === 0 ? (
                  <SectionCard icon={ListOrdered} title={text.lineItems}>
                    <EmptyState title={text.noLineItems} description={text.noLineItemsDescription} />
                  </SectionCard>
                ) : (
                  <DataTableSurface
                    rows={detail.line_items.map((line, index) => ({ line, index }))}
                    rowHeightOverrides={{
                      comfortable: lineCommentsEditable
                        ? 108
                        : detail.line_items.some((line) => line.comment?.trim())
                          ? 104
                          : 72,
                    }}
                    mobilePrimaryColumnId="description"
                    mobileDetailColumnIds={["quantity", "unit_price", "vat_source", "vat_rate", "net", "vat", "gross"]}
                    columns={
                      [
                        {
                          id: "num",
                          label: "#",
                          accessor: (row) => row.index + 1,
                          sortable: true,
                          required: true,
                          width: 56,
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="font-mono text-xs font-semibold tabular-nums text-muted-foreground">
                              {row.index + 1}
                            </span>
                          ),
                        },
                        // The day each position was rendered, as the printed
                        // invoice dates it; left out when no position has one.
                        ...(detail.line_items.some((line) => line.service_date)
                          ? [
                              {
                                id: "service_date",
                                label: lang === "de" ? "Datum" : "Дата",
                                accessor: (row: { line: InvoiceLineItem; index: number }) =>
                                  row.line.service_date ?? "",
                                sortable: true,
                                width: 132,
                                cellClassName: "h-full py-2",
                                render: (row: { line: InvoiceLineItem; index: number }) => (
                                  <ServiceDay date={row.line.service_date} />
                                ),
                              },
                            ]
                          : []),
                        {
                          id: "description",
                          label: text.lineItems,
                          accessor: (row) =>
                            agencyServiceNameLabel(undefined, row.line.description, t),
                          sortable: true,
                          searchable: true,
                          required: true,
                          minWidth: 320,
                          cellClassName: "h-full py-2",
                          render: (row) => {
                            const lineDescription = agencyServiceNameLabel(
                              undefined,
                              row.line.description,
                              t,
                            );
                            return (
                              <div className="min-w-0 w-full space-y-1">
                                <span
                                  className="line-clamp-2 break-words text-xs font-medium leading-4 text-foreground"
                                  title={lineDescription}
                                >
                                  {lineDescription}
                                </span>
                                {row.line.is_cost_passthrough ? (
                                  <span
                                    className="inline-block max-w-full truncate rounded-full border border-amber-200 bg-amber-50 px-2 text-[10px] font-medium leading-4 text-amber-700"
                                    title={t.orders_cost_pass_through_badge}
                                  >
                                    {t.orders_cost_pass_through_badge}
                                  </span>
                                ) : null}
                                <InvoiceLineComment
                                  comment={row.line.comment}
                                  editable={lineCommentsEditable}
                                  label={`${lang === "de" ? "Anmerkung zur Position" : "Примечание к позиции"}: ${lineDescription}`}
                                  placeholder={lang === "de" ? "Anmerkung auf der Rechnung" : "Примечание в счёте"}
                                  onSave={(comment) => handleSaveLineComment(row.index, comment)}
                                />
                              </div>
                            );
                          },
                        },
                        // Quantity and unit price as the invoice prints them (QA T5-19).
                        {
                          id: "quantity",
                          label: t.invoices_workspace_quantity,
                          accessor: (row) => Number(row.line.quantity),
                          filterType: "number",
                          sortable: true,
                          width: 96,
                          align: "right",
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="whitespace-nowrap font-mono text-xs leading-4 tabular-nums text-foreground">
                              {Number.isFinite(Number(row.line.quantity)) && String(row.line.quantity ?? "").trim() !== ""
                                ? agencyServiceUnitShortCount(formatQuantity(Number(row.line.quantity)), row.line.unit, t, lang)
                                : "—"}
                            </span>
                          ),
                        },
                        {
                          id: "unit_price",
                          label: t.invoices_workspace_unit_price,
                          accessor: (row) => Number(row.line.unit_price),
                          filterType: "number",
                          sortable: true,
                          width: 120,
                          align: "right",
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="whitespace-nowrap text-right font-mono text-xs leading-4 tabular-nums text-foreground">
                              {formatMoney(row.line.unit_price, detail?.currency)}
                            </span>
                          ),
                        },
                        {
                          id: "vat_source",
                          label: text.vatSource,
                          accessor: (row) =>
                            taxProfileLabel(row.line.tax_profile_name, row.line.tax_profile_key, row.line.vat_source),
                          filterType: "text",
                          sortable: true,
                          searchable: true,
                          width: 192,
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <div
                              className="min-w-0 w-full"
                              title={[
                                // The server's explanation is English; the
                                // tooltip names source, profile and rate in
                                // the UI language (QA D-12/D-44).
                                row.line.vat_source ? vatSourceLabel(row.line.vat_source) : null,
                                taxProfileLabel(row.line.tax_profile_name, row.line.tax_profile_key, row.line.vat_source),
                                row.line.vat_rate && Number.isFinite(Number(row.line.vat_rate))
                                  ? `${String(Number(row.line.vat_rate)).replace(".", ",")} %`
                                  : null,
                              ].filter(Boolean).join(" · ")}
                            >
                              <StatusBadge tone="brand" className="max-w-full normal-case tracking-normal">
                                <span className="truncate">
                                  {taxProfileLabel(row.line.tax_profile_name, row.line.tax_profile_key, row.line.vat_source)}
                                </span>
                              </StatusBadge>
                            </div>
                          ),
                        },
                        {
                          id: "vat_rate",
                          label: `${t.invoices_vat} %`,
                          accessor: (row) => Number(row.line.vat_rate),
                          filterType: "number",
                          sortable: true,
                          width: 80,
                          align: "right",
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="whitespace-nowrap font-mono text-xs leading-4 tabular-nums text-foreground">
                              {row.line.vat_rate === null || row.line.vat_rate === undefined || String(row.line.vat_rate).trim() === ""
                                ? "—"
                                : `${row.line.vat_rate}%`}
                            </span>
                          ),
                        },
                        {
                          id: "net",
                          label: text.net,
                          accessor: (row) => Number(row.line.line_net),
                          filterType: "number",
                          sortable: true,
                          width: 120,
                          align: "right",
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="whitespace-nowrap text-right font-mono text-xs leading-4 tabular-nums text-foreground">
                              {formatMoney(row.line.line_net, detail?.currency)}
                            </span>
                          ),
                        },
                        {
                          id: "vat",
                          label: t.invoices_vat,
                          accessor: (row) => Number(row.line.line_vat),
                          filterType: "number",
                          sortable: true,
                          width: 120,
                          align: "right",
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="whitespace-nowrap text-right font-mono text-xs leading-4 tabular-nums text-foreground">
                              {formatMoney(row.line.line_vat, detail?.currency)}
                            </span>
                          ),
                        },
                        {
                          id: "gross",
                          label: text.gross,
                          accessor: (row) => Number(row.line.line_gross),
                          filterType: "number",
                          sortable: true,
                          width: 128,
                          align: "right",
                          cellClassName: "h-full py-2",
                          render: (row) => (
                            <span className="whitespace-nowrap text-right font-mono text-xs font-semibold leading-4 tabular-nums text-foreground">
                              {formatMoney(row.line.line_gross, detail?.currency)}
                            </span>
                          ),
                        },
                      ] satisfies ColumnDef<{ line: InvoiceLineItem; index: number }>[]
                    }
                    rowId={(row) => String(row.index)}
                    dictionary={t as unknown as Record<string, string>}
                    toolbarStart={
                      <>
                        <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                          <SectionHeading icon={ListOrdered}>{text.lineItems}</SectionHeading>
                        </span>
                        <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
                      </>
                    }
                  />
                )}

                <DataTableSurface
                  rows={detail.supporting_documents ?? []}
                  columns={
                    [
                      {
                        id: "name",
                        label: t.users_name,
                        accessor: (document) =>
                          document.auto_name || document.original_filename || document.id,
                        sortable: true,
                        searchable: true,
                        required: true,
                        width: 300,
                        render: (document) => (
                          <span className="flex min-w-0 items-center gap-2">
                            <FileText className="size-3.5 shrink-0 text-orange-600" />
                            <span className="truncate font-mono text-xs font-medium text-foreground">
                              {document.auto_name || document.original_filename || document.id}
                            </span>
                          </span>
                        ),
                      },
                      {
                        id: "art",
                        label: t.providers_type,
                        accessor: (document) => document.art ?? "",
                        sortable: true,
                        width: 170,
                        render: (document) =>
                          document.art ? (
                            <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] font-medium text-foreground">
                              {document.art}
                            </span>
                          ) : (
                            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
                          ),
                      },
                      {
                        id: "category",
                        label: t.documents_category,
                        accessor: (document) => document.category ?? "",
                        sortable: true,
                        width: 180,
                        render: (document) =>
                          document.category ? (
                            <span className="inline-flex rounded-full border border-sky-200 bg-sky-50 px-2 py-0.5 font-mono text-[10px] font-medium text-sky-700">
                              {document.category}
                            </span>
                          ) : (
                            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
                          ),
                      },
                      {
                        id: "file",
                        label: text.linkedOrderDocument,
                        accessor: (document) => document.original_filename ?? "",
                        searchable: true,
                        width: 280,
                        render: (document) => (
                          <span
                            className="block truncate font-mono text-xs text-foreground"
                            title={document.original_filename ?? undefined}
                          >
                            {document.original_filename || text.linkedOrderDocument}
                          </span>
                        ),
                      },
                    ] satisfies ColumnDef<
                      NonNullable<typeof detail.supporting_documents>[number]
                    >[]
                  }
                  rowId={(document) => document.id}
                  dictionary={t as unknown as Record<string, string>}
                  onRowClick={
                    detail.patient_id
                      ? () =>
                          window.open(
                            detail.order_id
                              ? `/documents?order=${detail.order_id}&patient=${detail.patient_id}`
                              : `/documents?patient=${detail.patient_id}`,
                            "_blank",
                            "noopener,noreferrer",
                          )
                      : undefined
                  }
                  emptyState={
                    <div className="px-4 py-6 text-center text-sm text-muted-foreground">
                      {text.noSupportingDocuments}
                    </div>
                  }
                  toolbarStart={
                    <>
                      <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                        <SectionHeading icon={Files}>{text.supportingDocuments}</SectionHeading>
                      </span>
                      <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
                    </>
                  }
                />
              </div>
            )}
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>

      <Dialog
        open={Boolean(invoicePdfPreview)}
        onOpenChange={(open) => {
          if (!open) setInvoicePdfPreview(null);
        }}
      >
        <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem)] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[min(calc(var(--vvh,100dvh)-2rem),52rem)] sm:w-[min(96vw,84rem)] sm:max-w-[84rem]">
          <DialogHeader className="shrink-0 border-b border-border px-4 py-3 pr-14 sm:px-5 sm:pr-14">
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 sm:gap-3">
              <div className="min-w-0 flex-1">
                <DialogTitle className="truncate text-base">
                  <SectionHeading icon={FileSearch}>{invoicePdfPreview?.title ?? text.previewPdf}</SectionHeading>
                </DialogTitle>
                <DialogDescription className="truncate">
                  application/pdf
                </DialogDescription>
              </div>
              {detail ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-9 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() =>
                    void downloadInvoicePdf(
                      detail.id,
                      detail.invoice_number ? `${detail.invoice_number}.pdf` : "",
                      t.revenue_invoices_pdf_fallback_filename,
                    ).catch((error) =>
                      setDetailError(
                        error instanceof Error ? error.message : text.pdfDownloadError,
                      ),
                    )
                  }
                >
                  <Download className="size-3.5" />
                  {text.downloadPdf}
                </Button>
              ) : null}
            </div>
          </DialogHeader>
          <div className="min-h-0 flex-1 bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom))]">
            {invoicePdfPreview ? (
              <PdfPreview
                source={invoicePdfPreview.data}
                className="h-full overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border bg-muted/40 p-3"
              />
            ) : null}
          </div>
        </DialogContent>
      </Dialog>

      <Dialog
        open={dunningDialogOpen}
        onOpenChange={(open) => {
          if (!dunningBusy) {
            setDunningDialogOpen(open);
            setDunningError(null);
            if (!open) setDunningOverrideReason("");
          }
        }}
      >
        <DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-w-xl">
            <DialogHeader className="shrink-0 border-b border-border px-5 py-4 pr-12 sm:px-6">
              <DialogTitle><SectionHeading icon={BellRing}>{text.nextEscalation}</SectionHeading></DialogTitle>
            </DialogHeader>
            <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] px-5 py-4 sm:px-6 sm:py-5">
              {dunningError ? (
                <ShellBanner tone="error">
                  <div className="space-y-2">
                    <p>{dunningError}</p>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      disabled={detailBusy}
                      onClick={() => {
                        setDunningError(null);
                        setReloadToken((current) => current + 1);
                      }}
                    >
                      {t.common_refresh}
                    </Button>
                  </div>
                </ShellBanner>
              ) : dunningBlockKey && dunningBlockKey !== "invoices_workspace_dunning_not_sent" ? <ShellBanner tone="warning">{t[dunningBlockKey]}</ShellBanner> : null}
              <div className="grid gap-2 sm:grid-cols-2">
                <div className="rounded-lg border border-border/70 bg-card px-4 py-3">
                  <div className="text-xs text-muted-foreground">{text.dunningAction}</div>
                  <div className="mt-1">
                    <StatusBadge tone={nextDunning ? dunningLevelTone(nextDunning) : "neutral"}>
                      {nextDunning === "collections"
                        ? t.invoices_workspace_dunning_level_collections
                        : nextDunning ? dunningLevelLabel(nextDunning) : text.noFurtherEscalation}
                    </StatusBadge>
                  </div>
                </div>
                <div className="rounded-lg border border-border/70 bg-card px-4 py-3">
                  <div className="text-xs text-muted-foreground">{t.invoices_workspace_balance_due}</div>
                  <div className="mt-1 text-lg font-semibold leading-none text-foreground">
                    {detail ? <span className="money">{formatMoney(detail.reminder_amount ?? detail.balance_due, detail?.currency)}</span> : t.common_not_set}
                  </div>
                </div>
              </div>
              {detail && dunningCreditNotice(detail.recipient_credit_available, formatMoney(detail.recipient_credit_available, detail.currency), lang) ? (
                <ShellBanner tone="warning">
                  <span data-testid="dunning-credit-available">
                    {dunningCreditNotice(detail.recipient_credit_available, formatMoney(detail.recipient_credit_available, detail.currency), lang)}
                  </span>
                </ShellBanner>
              ) : null}
              {dunningDeadline ? (
                <ShellBanner tone="warning">
                  {dunningDeadlineHint(dunningDeadline, lang, canOverrideDunningDeadline)}
                </ShellBanner>
              ) : null}
              {dunningDeadline && canOverrideDunningDeadline ? (
                <Field label={dunningOverrideCopy(lang).label}>
                  <textarea
                    className={textareaClassName}
                    value={dunningOverrideReason}
                    maxLength={1000}
                    onChange={(event) => {
                      setDunningOverrideReason(event.target.value);
                      setDunningError(null);
                    }}
                    disabled={!canCreateDunning}
                    placeholder={dunningOverrideCopy(lang).placeholder}
                  />
                </Field>
              ) : null}
              <Field label={text.dunningNote}>
                <textarea
                  className={textareaClassName}
                  value={dunningForm.note}
                  onChange={(event) => {
                    setDunningForm({ note: event.target.value });
                    setDunningError(null);
                  }}
                  disabled={!canCreateDunning}
                  placeholder={text.dunningPlaceholder}
                />
              </Field>
            </div>
            <div className="flex shrink-0 flex-wrap justify-end gap-2 border-t border-border bg-muted/40 px-5 py-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:px-6 sm:py-4">
              <Button
                type="button"
                variant="outline"
                className="min-h-9 pointer-coarse:min-h-11"
                disabled={dunningBusy}
                onClick={() => {
                  setDunningDialogOpen(false);
                  setDunningError(null);
                  setDunningOverrideReason("");
                }}
              >
                {t.common_cancel}
              </Button>
              <Button
                type="button"
                className="min-h-9 pointer-coarse:min-h-11"
                disabled={!canCreateDunning || !dunningOverrideReady}
                onClick={() => void handleCreateDunning()}
              >
                {dunningBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {dunningActionLabel}
              </Button>
            </div>
        </DialogContent>
      </Dialog>

      {detail && detail.status === "draft" ? (
        <DraftInvoiceEditorDialog
          open={draftEditorOpen}
          onOpenChange={setDraftEditorOpen}
          invoiceId={detail.id}
          currency={detail.currency ?? "EUR"}
          lang={lang}
          receivedDefaultGross={Math.max(0, roundCents(Number(detail.balance_due ?? 0) - Number(detail.expected_prepayment_gross ?? 0)))}
          orderId={detail.order_id}
          canEditRecipient={access.canEditPayer}
          onEditRecipient={() => setPayerDialogOpen(true)}
          onSaved={() => {
            clearApiCache("/invoices");
            setReloadToken((current) => current + 1);
          }}
        />
      ) : null}

      <Dialog open={draftDeleteOpen} onOpenChange={(open) => !draftDeleteBusy && setDraftDeleteOpen(open)}>
        <DialogContent className="sm:max-w-lg">
          <div className="space-y-4" data-testid="invoice-delete-draft-confirmation">
            <DialogHeader>
              <DialogTitle>
                <SectionHeading icon={Trash2}>{lang === "de" ? "Entwurf löschen?" : "Удалить черновик?"}</SectionHeading>
              </DialogTitle>
              <DialogDescription>
                {detail
                  // The title already says «черновик»: no «Черновик (без номера)» again (QA B-3).
                  ? [detail.invoice_number, invoiceSubjectName(detail, ""), invoiceTypeLabel(detail.invoice_type), formatMoney(detail.total_gross, detail.currency)]
                      .filter(Boolean)
                      .join(" · ")
                  : null}
              </DialogDescription>
            </DialogHeader>
            {draftDeleteError ? <ShellBanner tone="error">{draftDeleteError}</ShellBanner> : null}
            <div className="flex flex-wrap justify-end gap-2">
              <Button type="button" variant="outline" disabled={draftDeleteBusy} onClick={() => setDraftDeleteOpen(false)}>
                {lang === "de" ? "Nicht löschen" : "Не удалять"}
              </Button>
              <Button
                type="button"
                variant="destructive"
                disabled={draftDeleteBusy}
                data-testid="invoice-delete-draft-confirm"
                onClick={() => void handleDeleteDraft()}
              >
                {draftDeleteBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {lang === "de" ? "Ja, Entwurf löschen" : "Да, удалить черновик"}
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>

      <Dialog dirty={statusFormEdited(statusForm, statusOpenedForm)} open={statusDialogOpen} onOpenChange={setStatusDialogOpen}>
        <DialogContent className="sm:max-w-2xl">
          <div className="space-y-5">
            <DialogHeader>
              <DialogTitle><SectionHeading icon={ListChecks}>{t.invoices_status}</SectionHeading></DialogTitle>
            </DialogHeader>
            <div className="space-y-4 rounded-xl p-4">
              {statusError ? <ShellBanner tone="error">{statusError}</ShellBanner> : null}
              {stornoConfirmOpen && stornoNeedsConfirmation ? (
                <div
                  role="alert"
                  className="space-y-3 rounded-lg border border-amber-300/70 bg-amber-50 px-3 py-3 text-sm text-amber-900 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-100"
                  data-testid="invoice-storno-confirmation"
                >
                  <p>
                    {lang === "de"
                      ? `Rechnung ${detail?.invoice_number ?? ""} wirklich stornieren? Das lässt sich nicht zurücknehmen.`
                      : `Отменить счёт ${detail?.invoice_number ?? ""}? Это нельзя отменить.`}
                  </p>
                  <div className="flex flex-wrap justify-end gap-2">
                    <Button
                      type="button"
                      variant="outline"
                      disabled={statusBusy}
                      onClick={() => setStornoConfirmOpen(false)}
                    >
                      {lang === "de" ? "Nicht stornieren" : "Не отменять"}
                    </Button>
                    <Button
                      type="button"
                      variant="destructive"
                      disabled={statusBusy}
                      data-testid="invoice-storno-confirm"
                      onClick={() => {
                        setStornoConfirmOpen(false);
                        void handleSaveStatus();
                      }}
                    >
                      {lang === "de" ? "Ja, Rechnung stornieren" : "Да, отменить счёт"}
                    </Button>
                  </div>
                </div>
              ) : null}
              {statusConfirmation ? (
                <div
                  role="alert"
                  className="space-y-3 rounded-lg border border-amber-300/70 bg-amber-50 px-3 py-3 text-sm text-amber-900 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-100"
                  data-testid="invoice-release-confirmation"
                >
                  <p>{statusConfirmation.message}</p>
                  <div className="flex justify-end">
                    <Button
                      type="button"
                      variant="outline"
                      disabled={statusBusy}
                      onClick={() =>
                        void handleSaveStatus({
                          ...statusConfirmation.confirmed,
                          [statusConfirmation.field]: true,
                        })
                      }
                    >
                      {text.confirmAndRelease}
                    </Button>
                  </div>
                </div>
              ) : null}
              <div className="grid gap-4 lg:grid-cols-2">
                <Field label={t.users_status}>
                  <NativeComboboxSelect
                    value={statusForm.status}
                    onChange={(event) => {
                      setStornoConfirmOpen(false);
                      setStatusForm((current) => ({
                        ...current,
                        status: event.target.value as InvoiceStatus,
                      }));
                    }}
                    className={selectClassName}
                    disabled={!access.canManage}
                  >
                    {INVOICE_STATUSES.map((status) => (
                      <option
                        key={status}
                        value={status}
                        disabled={
                          !detail
                          || !(canPickInvoiceStatus(detail.status, status)
                            || (status === "cancelled" && canStornoInvoice(detail)))
                        }
                      >
                        {invoiceStatusLabel(status)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
                <Field label={t.invoices_due_at}>
                  {detail?.status === "draft" && statusForm.status === "sent" ? (
                    <ReleaseDueDateField
                      className={shellInputClassName}
                      value={statusForm.dueDate}
                      termDays={detail.payment_term_days}
                      onChange={(value) => setStatusForm((current) => ({ ...current, dueDate: value }))}
                      disabled={!access.canManage || !canEditInvoiceDueDate(detail)}
                    />
                  ) : (
                    <Input
                      type="date"
                      className={shellInputClassName}
                      value={statusForm.dueDate}
                      onChange={(event) =>
                        setStatusForm((current) => ({ ...current, dueDate: event.target.value }))
                      }
                      disabled={!access.canManage || (detail ? !canEditInvoiceDueDate(detail) : false)}
                    />
                  )}
                </Field>
                {detail?.status === "draft" && statusForm.status === "sent" ? (
                  <p className="rounded-lg bg-muted/50 px-3 py-2 text-xs leading-5 text-muted-foreground lg:col-span-2">
                    {t.revenue_invoices_release_hint}
                  </p>
                ) : null}
                {statusFormProblem ? (
                  <p role="alert" className="text-xs text-destructive lg:col-span-2">
                    {statusFormProblem === "due_date_before_invoice_date"
                      ? t.revenue_invoices_due_date_before_invoice_date
                      : statusFormProblem === "reason_required"
                        ? t.revenue_invoices_reason_required
                        : t.revenue_invoices_due_date_locked}
                  </p>
                ) : null}
                {detail && statusChangeReasonKind(detail, statusForm.status) ? (
                  <Field label={t.revenue_invoices_status_reason} className="lg:col-span-2">
                    <Input
                      className={shellInputClassName}
                      value={statusForm.reason}
                      maxLength={1000}
                      onChange={(event) =>
                        setStatusForm((current) => ({ ...current, reason: event.target.value }))
                      }
                      disabled={!access.canManage}
                      data-testid="invoice-status-reason"
                    />
                  </Field>
                ) : null}
                <Field label={text.notes} className="lg:col-span-2">
                  <textarea
                    className={textareaClassName}
                    value={statusForm.notes}
                    onChange={(event) =>
                      setStatusForm((current) => ({ ...current, notes: event.target.value }))
                    }
                    disabled={!access.canManage || statusNotesLocked}
                  />
                  {statusNotesLocked && detail && !canStornoInvoice(detail) && detail.status !== "cancelled" ? (
                    <div className="flex flex-wrap items-center gap-2" data-testid="invoice-status-credit-note-hint">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-7 gap-1.5 rounded-lg"
                        onClick={() => {
                          setStatusDialogOpen(false);
                          window.setTimeout(() => {
                            document
                              .getElementById(INVOICE_CREDIT_NOTE_SECTION_ID)
                              ?.scrollIntoView({ behavior: "smooth", block: "start" });
                          }, 0);
                        }}
                      >
                        <FileMinus className="size-3.5" />
                        {t.revenue_invoices_open_credit_note}
                      </Button>
                    </div>
                  ) : null}
                </Field>
              </div>
              <div className="flex justify-end">
                <Button
                  type="button"
                  disabled={
                    statusBusy || !access.canManage || !statusDirty || Boolean(statusFormProblem)
                    || (stornoConfirmOpen && stornoNeedsConfirmation)
                  }
                  onClick={() => {
                    if (stornoNeedsConfirmation) {
                      setStornoConfirmOpen(true);
                      return;
                    }
                    void handleSaveStatus();
                  }}
                >
                  {statusBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                  {detail?.status === "draft" && statusForm.status === "sent"
                    ? (lang === "de" ? "Rechnung ausstellen" : "Выставить счёт")
                    : text.saveInvoice}
                </Button>
              </div>
            </div>
          </div>
        </DialogContent>
      </Dialog>

      <Dialog dirty={visibilityDirty} open={visibilityDialogOpen} onOpenChange={setVisibilityDialogOpen}>
        <DialogContent className="sm:max-w-2xl">
          <div className="space-y-5">
            <DialogHeader>
              <DialogTitle><SectionHeading icon={ContactRound}>{t.revenue_invoices_patient_preview}</SectionHeading></DialogTitle>
            </DialogHeader>
            <div className="space-y-4 rounded-xl p-4">
              {visibilityError ? <ShellBanner tone="error">{visibilityError}</ShellBanner> : null}
              <div className="grid gap-3 sm:grid-cols-2">
                <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={visibilityForm.portalVisible}
                    onChange={(event) =>
                      setVisibilityForm((current) => ({
                        ...current,
                        portalVisible: event.target.checked,
                      }))
                    }
                    disabled={!access.canManage || visibilityBusy}
                  />
                  {t.revenue_invoices_portal_visible}
                </label>
                <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={visibilityForm.hideAmountsFromPatient}
                    onChange={(event) =>
                      setVisibilityForm((current) => ({
                        ...current,
                        hideAmountsFromPatient: event.target.checked,
                        lineItemsVisibleToPatient: event.target.checked
                          ? false
                          : current.lineItemsVisibleToPatient,
                        pdfVisibleToPatient: event.target.checked
                          ? false
                          : current.pdfVisibleToPatient,
                      }))
                    }
                    disabled={!access.canManage || visibilityBusy}
                  />
                  {t.revenue_invoices_hide_amounts}
                </label>
                <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={visibilityForm.lineItemsVisibleToPatient}
                    onChange={(event) =>
                      setVisibilityForm((current) => ({
                        ...current,
                        lineItemsVisibleToPatient: event.target.checked,
                      }))
                    }
                    disabled={
                      !access.canManage ||
                      visibilityBusy ||
                      visibilityForm.hideAmountsFromPatient ||
                      !visibilityForm.portalVisible
                    }
                  />
                  {t.revenue_invoices_patient_sees_lines}
                </label>
                <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={visibilityForm.pdfVisibleToPatient}
                    onChange={(event) =>
                      setVisibilityForm((current) => ({
                        ...current,
                        pdfVisibleToPatient: event.target.checked,
                      }))
                    }
                    disabled={
                      !access.canManage ||
                      visibilityBusy ||
                      visibilityForm.hideAmountsFromPatient ||
                      !visibilityForm.portalVisible
                    }
                  />
                  {t.revenue_invoices_patient_pdf_available}
                </label>
                <Field label={t.revenue_invoices_visibility_note} className="sm:col-span-2 mt-2">
                  <textarea
                    className={textareaClassName}
                    value={visibilityForm.visibilityNote}
                    onChange={(event) =>
                      setVisibilityForm((current) => ({
                        ...current,
                        visibilityNote: event.target.value,
                      }))
                    }
                    disabled={!access.canManage || visibilityBusy}
                  />
                </Field>
              </div>
              <div className="flex justify-end">
                <Button
                  type="button"
                  disabled={visibilityBusy || !access.canManage || !visibilityDirty}
                  onClick={() => void handleSaveVisibility()}
                >
                  {visibilityBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                  {t.revenue_invoices_save_visibility}
                </Button>
              </div>
            </div>
          </div>
        </DialogContent>
      </Dialog>

      <Dialog dirty={payerDirty} open={payerDialogOpen} onOpenChange={setPayerDialogOpen}>
        <DialogContent className="sm:max-w-2xl">
          <div className="space-y-5">
            <DialogHeader>
              <DialogTitle><SectionHeading icon={Wallet}>{payerSectionTitle}</SectionHeading></DialogTitle>
            </DialogHeader>
            <div className="space-y-4 rounded-xl p-4">
              {payerError ? <ShellBanner tone="error">{payerError}</ShellBanner> : null}
              {isCounterpartyInvoice(detail) ? (
                <div className="space-y-2 rounded-lg border border-border/70 p-3">
                  <p className="text-xs font-medium text-foreground">
                    {lang === "de"
                      ? "Klinik, Arzt oder Kontakt aus dem System wählen"
                      : "Выбрать клинику, врача или контакт из системы"}
                  </p>
                  <div className="relative">
                    <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <Input
                      className={cn(shellInputClassName, "pl-8")}
                      value={payerDirectoryQuery}
                      onChange={(event) => setPayerDirectoryQuery(event.target.value)}
                      placeholder={
                        lang === "de"
                          ? "Klinik, Arzt, Patient, Lead, Dolmetscher suchen…"
                          : "Поиск клиники, врача, пациента, лида, переводчика…"
                      }
                    />
                  </div>
                  <div className="max-h-32 overflow-y-auto divide-y divide-border/60 rounded-md border border-border/60">
                    {payerDirectoryBusy ? (
                      <div className="flex items-center justify-center gap-1.5 py-3 text-xs text-muted-foreground">
                        <LoaderCircle className="size-3.5 animate-spin" />
                        {t.common_loading}
                      </div>
                    ) : payerDirectoryItems.length === 0 ? (
                      <div className="px-2.5 py-2 text-xs text-muted-foreground">
                        {lang === "de" ? "Keine Treffer" : "Ничего не найдено"}
                      </div>
                    ) : (
                      payerDirectoryItems.map((item) => (
                        <button
                          key={`${item.entity_type}:${item.entity_id}`}
                          type="button"
                          className="flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-xs hover:bg-muted/40"
                          onClick={() =>
                            setPayerForm((current) => ({
                              ...current,
                              payerPatientRelationId: "",
                              payerPatientPid: item.patient_pid ?? "",
                              recipientProviderId:
                                item.provider_id ?? (item.entity_type === "provider" ? item.entity_id : ""),
                              recipientProviderDoctorId:
                                item.provider_doctor_id ??
                                (item.entity_type === "provider_doctor" ? item.entity_id : ""),
                              recipientEntityType: item.entity_type,
                              recipientEntityId: item.entity_id,
                              contactName: item.display_name,
                              isOrganisation: item.is_organisation,
                              organisationTouched: true,
                              contactEmail: item.email ?? "",
                              contactPhone: item.phone ?? "",
                              addressStreet: item.address_street ?? "",
                              addressZip: item.address_zip ?? "",
                              addressCity: item.address_city ?? "",
                              addressCountry: item.address_country ?? "",
                              vatId: item.vat_id ?? current.vatId ?? "",
                              taxNumber: item.tax_number ?? current.taxNumber ?? "",
                            }))
                          }
                        >
                          <span className="truncate font-medium text-foreground">{item.display_name}</span>
                          {recipientEntityTypeLabel(item.entity_type, lang === "de" ? "de" : "ru") ? (
                            <Badge variant="outline" className="shrink-0 text-[10px]">
                              {recipientEntityTypeLabel(item.entity_type, lang === "de" ? "de" : "ru")}
                            </Badge>
                          ) : null}
                        </button>
                      ))
                    )}
                  </div>
                </div>
              ) : null}
              <div className="grid gap-3 sm:grid-cols-2">
                {!isCounterpartyInvoice(detail) ? (
                  <>
                <Field label={t.revenue_invoices_payer_relation}>
                  <NativeComboboxSelect
                    value={payerForm.payerPatientRelationId}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        payerPatientRelationId: event.target.value,
                      }))
                    }
                    className={selectClassName}
                    disabled={!access.canEditPayer || payerBusy}
                  >
                    <option value="">{t.revenue_invoices_payer_relation_none}</option>
                    {(detail?.payer_relation_options ?? []).map((option) => (
                      <option key={option.id} value={option.id}>
                        {payerRelationOptionLabel(option, patientRelationTypeLabel)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
                <Field label={text.payerPatientPid}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.payerPatientPid}
                    placeholder="P-…"
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        payerPatientPid: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy || Boolean(payerForm.payerPatientRelationId)}
                  />
                </Field>
                <Field label={text.payerRole} className="sm:col-span-2">
                  <NativeComboboxSelect
                    value={payerForm.payerRole}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        payerRole: event.target.value as PayerForm["payerRole"],
                      }))
                    }
                    className={selectClassName}
                    disabled={!access.canEditPayer || payerBusy}
                  >
                    <option value="">{text.payerRoleUnset}</option>
                    <option value="contracting_party">{text.payerRoleContractingParty}</option>
                    <option value="cost_bearer">{text.payerRoleCostBearer}</option>
                    <option value="invoice_address">{text.payerRoleInvoiceAddress}</option>
                  </NativeComboboxSelect>
                  {payerForm.payerRole === "invoice_address" ? (
                    <p
                      className="mt-1 text-xs leading-5 text-amber-800 dark:text-amber-200"
                      data-testid="payer-invoice-address-hint"
                    >
                      {text.payerRoleInvoiceAddressHint.replace(
                        "{party}",
                        detail?.release_checks?.contracting_party?.debtor_name?.trim()
                          || (lang === "de" ? "Patient/in bzw. vertragschließender Elternteil" : "пациент или заключивший договор родитель"),
                      )}
                    </p>
                  ) : null}
                </Field>
                  </>
                ) : null}
                <Field label={t.revenue_invoices_contact_name}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.contactName}
                    onChange={(event) => {
                      const contactName = event.target.value;
                      setPayerForm((current) => ({
                        ...current,
                        contactName,
                        isOrganisation: organisationAfterTypedName(current, contactName),
                      }));
                    }}
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                {payerForm.contactName.trim() ? (
                  <label className="flex min-h-9 items-center gap-2 rounded-lg border border-input bg-card px-3 py-2 text-sm text-foreground md:col-span-2">
                    <input
                      type="checkbox"
                      className="size-4"
                      checked={payerForm.isOrganisation}
                      onChange={(event) => {
                        const isOrganisation = event.target.checked;
                        setPayerForm((current) => ({
                          ...current,
                          isOrganisation,
                          organisationTouched: true,
                        }));
                      }}
                      disabled={!access.canEditPayer || payerBusy}
                    />
                    {lang === "de"
                      ? "Organisation (Firma, Stiftung, Versicherung), keine Privatperson"
                      : "Организация (компания, фонд, страховая), а не частное лицо"}
                  </label>
                ) : null}
                <Field label={t.revenue_invoices_email}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.contactEmail}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        contactEmail: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label={t.revenue_invoices_phone}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.contactPhone}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        contactPhone: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                {counterpartyDetail ? null : (
                  <Field label={t.revenue_invoices_relationship}>
                    <Input
                      className={shellInputClassName}
                      value={payerForm.contactRelationship}
                      onChange={(event) =>
                        setPayerForm((current) => ({
                          ...current,
                          contactRelationship: event.target.value,
                        }))
                      }
                      disabled={!access.canEditPayer || payerBusy}
                    />
                  </Field>
                )}
                <Field label={t.revenue_invoices_payer_address_supplement} className="sm:col-span-2">
                  <Input
                    className={shellInputClassName}
                    value={payerForm.addressSupplement}
                    placeholder={t.patients_address_supplement_placeholder}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        addressSupplement: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label={t.revenue_invoices_payer_address_street} className="sm:col-span-2">
                  <Input
                    className={shellInputClassName}
                    value={payerForm.addressStreet}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        addressStreet: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label={t.revenue_invoices_payer_address_zip}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.addressZip}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        addressZip: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label={t.revenue_invoices_payer_address_city}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.addressCity}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        addressCity: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label={t.revenue_invoices_payer_address_country}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.addressCountry}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        addressCountry: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label="USt-IdNr. (BT-48)">
                  <Input
                    className={shellInputClassName}
                    placeholder="DE123456789"
                    value={payerForm.vatId ?? ""}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        vatId: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label="Steuernummer">
                  <Input
                    className={shellInputClassName}
                    value={payerForm.taxNumber ?? ""}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        taxNumber: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field
                  label={lang === "de" ? "Leitweg-ID / Bestellreferenz (BT-10)" : "Leitweg-ID / референс заказа (BT-10)"}
                  className="sm:col-span-2"
                >
                  <Input
                    className={shellInputClassName}
                    placeholder="PO-2026-001"
                    value={payerForm.buyerReference ?? ""}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        buyerReference: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
                <Field label={counterpartyDetail ? text.recipientNotes : t.revenue_invoices_payer_notes} className="sm:col-span-2">
                  <textarea
                    className={textareaClassName}
                    value={payerForm.notes}
                    onChange={(event) =>
                      setPayerForm((current) => ({
                        ...current,
                        notes: event.target.value,
                      }))
                    }
                    disabled={!access.canEditPayer || payerBusy}
                  />
                </Field>
              </div>
              <div className="flex justify-end">
                <Button
                  type="button"
                  disabled={payerBusy || !access.canEditPayer || !payerDirty}
                  onClick={() => void handleSavePayer()}
                >
                  {payerBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                  {counterpartyDetail ? text.saveRecipient : t.revenue_invoices_save_payer}
                </Button>
              </div>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}

function StaffInvoicesPage(...args: Parameters<typeof useStaffInvoicesPageContent>) {
  const { user } = useAuth();
  const content = useStaffInvoicesPageContent(...args);
  const readOnly =
    !hasCapability(user, "invoices.create") && !hasCapability(user, "invoices.finance");
  return <ReadOnlyScope active={readOnly}>{content}</ReadOnlyScope>;
}

export function InvoicesPage() {
  const { user } = useAuth();

  if (user?.role === "patient") {
    return <PatientInvoicesPage />;
  }

  return <StaffInvoicesPage />;
}

function SectionCard({ icon, title, description, action, children }: { icon: LucideIcon; title: string; description?: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="overflow-hidden rounded-xl border border-border bg-card">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
        <div>
          <h2 className={tokens.text.sectionTitle}><SectionHeading icon={icon}>{title}</SectionHeading></h2>
          {description ? <p className={tokens.text.muted}>{description}</p> : null}
        </div>
        {/* The actions take a line of their own and shrink to it on a phone (QA T8-13). */}
        {action ? <div className="min-w-0 max-w-full">{action}</div> : null}
      </div>
      <div className="p-4">{children}</div>
    </section>
  );
}

function MiniMetric({ label, value }: { label: string; value: ReactNode }) {
  return (
    // At 375 px a long e-mail or name breaks inside the pill instead of
    // running out of the sheet (QA C-8).
    <div className="flex min-w-0 flex-1 items-center justify-between gap-3 rounded-full border border-border bg-muted/20 px-4 py-2 sm:min-w-[210px]">
      <span className="min-w-0 truncate text-xs font-medium text-muted-foreground" title={label}>{label}</span>
      <span className="min-w-0 text-right text-sm font-semibold leading-tight text-foreground [overflow-wrap:anywhere]">{value}</span>
    </div>
  );
}

/** `wide`: the row spans both columns of the overview, for a long name or a picker (QA T5-24, T8-14). */
function SummaryLine({ label, value, wide = false }: { label: string; value: ReactNode; wide?: boolean }) {
  return (
    <div
      className={cn(
        "grid min-w-0 items-start gap-3 border-b border-border/60 py-2.5",
        wide
          ? "grid-cols-[minmax(0,1fr)_minmax(0,2fr)] sm:col-span-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,3fr)]"
          : "grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]",
      )}
    >
      <span className="text-xs leading-5 text-muted-foreground">{label}</span>
      <span className={cn("min-w-0 break-words text-right text-sm font-medium leading-5 text-foreground", typeof value === "string" && value.includes("€") && "whitespace-nowrap font-mono tabular-nums")}>{value}</span>
    </div>
  );
}

function Field({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className={tokens.text.label}>
        {label}
      </span>
      {children}
    </label>
  );
}

function LoadingState({ label }: { label: string }) {
  return (
    <div className={cn("rounded-xl px-6 py-12 text-center text-sm text-muted-foreground", tokens.surface.card)}>
      <LoaderCircle className="mx-auto mb-3 size-5 animate-spin" />
      {label}
    </div>
  );
}

function EmptyState({ title, description, action }: { title: string; description: string; action?: ReactNode }) {
  return (
    <div className={cn("rounded-xl px-6 py-12 text-center", tokens.surface.dashed)}>
      <h3 className="text-lg font-semibold text-foreground">{title}</h3>
      <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">{description}</p>
      {action ? <div className="mt-5 flex justify-center">{action}</div> : null}
    </div>
  );
}
