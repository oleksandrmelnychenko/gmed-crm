import { SectionHeading } from "@/components/ui/section-heading";
import { hasFormChanges } from "@/lib/form-changes";
import { ServiceDescriptionEditor } from "@/components/service-description-editor";
import { serviceDescriptionItems, serviceDescriptionText } from "@/lib/service-description";
import {
  startTransition,
  useCallback,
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
  ArrowUpRight,
  BookOpen,
  CalendarDays,
  CalendarRange,
  ChevronLeft,
  ChevronRight,
  ClipboardCheck,
  ClipboardList,
  ContactRound,
  FileBadge2,
  FilePlus2,
  Files,
  FileSignature,
  FileText,
  FolderOpen,
  History,
  Link2,
  ListChecks,
  ListOrdered,
  ListTodo,
  LoaderCircle,
  MessageSquare,
  NotebookPen,
  NotebookText,
  Plus,
  ReceiptText,
  Route,
  ScrollText,
  Search,
  StickyNote,
  Tags,
  Trash2,
  UserRound,
  UserRoundPlus,
  type LucideIcon,
  X,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { DocumentSignatureAction, SIGNING_ROLES } from "@/pages/documents/ui/document-signature-action";
import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import {
  PageHeader,
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { parseMoneyInput } from "@/lib/money";
import { Banner as ShellBanner } from "@/components/record-workspace/recipes";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Sheet,
  SheetContent,
} from "@/components/ui/sheet";
import { clearApiCache } from "@/lib/api";
import { appDateKey, berlinLocalInputToIso } from "@/lib/app-time-zone";
import { deNormalize } from "@/components/data-table/search";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import {
  agencyCatalogItemDescription,
  agencyCatalogItemName,
  agencyServiceLineDescription,
  agencyServiceNameLabel,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { formatEnumLabelFromKeys, useLang, type TranslationKey } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import {
  contractStatusClassName,
  quoteStatusClassName,
} from "./appearance/status-appearance";
import {
  CONTRACT_CREATE_STATUSES,
  CONTRACT_MANUAL_STATUSES,
  CONTRACT_STATUSES,
  DEFAULT_AGENCY_SERVICE_FILTERS,
  DEFAULT_CONTRACT_FILTERS,
  DEFAULT_QUOTE_FILTERS,
  QUOTE_FILTER_STATUSES,
  agencyServiceToForm,
  quoteValidityPassed,
  selectableQuoteStatuses,
  hasAgencyServiceFormChanges,
  blankAgencyServiceForm,
  blankContractForm,
  blankQuoteForm,
  buildAgencyServicesPath,
  buildContractsPath,
  buildQuotesPath,
  buildSearchParams,
  canDeleteContractStatus,
  canTerminateContractStatus,
  contractActionErrorMessage,
  contractConditionsText,
  contractToStatusForm,
  contractsPermissions,
  deleteContractErrorMessage,
  enumLabel,
  formatCurrency,
  formatDate,
  formatDateTime,
  formatQuantity,
  isContractClosed,
  isQuoteSuperseded,
  orderOptionLabel,
  parseContractConditionsText,
  patientOptionLabel,
  quoteToStatusForm,
  toOptional,
  validateContractStatusForm,
  validateCreateContractForm,
  valueToInput,
} from "./model/contracts-model";
import {
  createContract,
  createQuote,
  deleteContract,
  deleteQuote,
  fetchAgencyServices,
  fetchContract,
  fetchContracts,
  fetchContractsLookups,
  fetchQuoteWorkspace,
  fetchQuotes,
  saveAgencyService,
  updateContractStatus,
  updateQuoteInternalNote,
  updateQuoteStatus,
} from "./data/contracts-api";
import { ContractTerminationNote, TerminateContractDialog } from "./ui/terminate-contract-dialog";
import { InternalNoteEditor } from "@/components/internal-note-editor";
import { INTERNAL_NOTE_MAX_LENGTH } from "@/lib/internal-note";
import type {
  AgencyServiceFilters,
  AgencyServiceFormState,
  AgencyServiceItem,
  ContractFilters,
  ContractFormState,
  ContractItem,
  ContractStatus,
  ContractStatusFormState,
  OrderOption,
  PatientOption,
  QuoteFilters,
  QuoteFormState,
  QuoteItem,
  QuoteLineItemRow,
  QuoteStatus,
  QuoteStatusFormState,
  QuoteVersionItem,
} from "./model/types";

const detailCardClassName = "min-w-0 space-y-3 rounded-lg border border-border/70 bg-card p-3 sm:p-4";
const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;
const CONTRACT_REALTIME_EVENTS = [
  "framework_contract.created",
  "framework_contract.deleted",
  "framework_contract.status_changed",
  "quote.created",
  "quote.deleted",
  "quote.status_changed",
] as const;
const CONTRACT_SEARCH_DEBOUNCE_MS = 220;
const CONTRACT_TABLE_PAGE_SIZE = 50;

function useContractTablePagination<T>(rows: T[], resetKey: string) {
  const [state, setState] = useState(() => ({
    pageIndex: 0,
    resetKey,
  }));
  const pageIndex = state.resetKey === resetKey ? state.pageIndex : 0;
  const totalPages = Math.max(1, Math.ceil(rows.length / CONTRACT_TABLE_PAGE_SIZE));
  const safePageIndex = Math.min(pageIndex, totalPages - 1);
  const pagedRows = useMemo(() => {
    const start = safePageIndex * CONTRACT_TABLE_PAGE_SIZE;
    return rows.slice(start, start + CONTRACT_TABLE_PAGE_SIZE);
  }, [rows, safePageIndex]);

  return {
    pageIndex: safePageIndex,
    pagedRows,
    totalPages,
    totalRows: rows.length,
    onPageChange(nextPageIndex: number) {
      setState({ pageIndex: nextPageIndex, resetKey });
    },
  };
}

const CONTRACT_STATUS_LABEL_KEYS = {
  draft: "revenue_contract_status_draft",
  sent: "revenue_contract_status_sent",
  signed: "revenue_contract_status_signed",
  expired: "revenue_contract_status_expired",
  terminated: "revenue_contract_status_terminated",
} satisfies Partial<Record<string, TranslationKey>>;

const QUOTE_STATUS_LABEL_KEYS = {
  draft: "revenue_quote_status_draft",
  sent: "revenue_quote_status_sent",
  accepted: "revenue_quote_status_accepted",
  rejected: "revenue_quote_status_rejected",
  expired: "revenue_quote_status_expired",
  superseded: "revenue_quote_status_superseded",
} satisfies Partial<Record<string, TranslationKey>>;

const QUOTE_VERSION_REASON_LABEL_KEYS = {
  initial_snapshot: "revenue_quotes_version_snapshot",
  status_update: "revenue_quotes_version_status_update",
  superseded: "revenue_quotes_version_superseded",
  order_cancelled: "revenue_quotes_version_order_cancelled",
} satisfies Partial<Record<string, TranslationKey>>;

function useDebouncedValue<T>(value: T, delayMs: number) {
  const [debouncedValue, setDebouncedValue] = useState(value);

  useEffect(() => {
    const timeoutId = globalThis.setTimeout(() => setDebouncedValue(value), delayMs);
    return () => globalThis.clearTimeout(timeoutId);
  }, [delayMs, value]);

  return debouncedValue;
}

function subjectReference(record: ContractItem | QuoteItem) {
  return [record.patient_name, record.patient_pid].filter(Boolean).join(" · ");
}

function LinkedRecordLinks({ records }: {
  records: { label: string; href: string; icon: LucideIcon; detail?: string }[];
}) {
  if (records.length === 0) return null;
  return (
    <div className="grid gap-2 sm:grid-cols-2">
      {records.map(({ href, label, icon: Icon, detail }) => (
        <a
          key={href}
          href={href}
          target="_blank"
          rel="noopener noreferrer"
          className="flex min-w-0 items-center gap-2 rounded-lg border border-border bg-card px-3 py-2 text-foreground hover:border-input hover:bg-muted/50 focus-visible:outline-2 focus-visible:outline-ring"
        >
          <Icon aria-hidden="true" className="size-4 shrink-0" />
          <span className="min-w-0 flex-1 break-words text-sm font-medium">
            {label}
            {detail ? <span className="block text-xs font-normal text-muted-foreground">{detail}</span> : null}
          </span>
          <ArrowUpRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
        </a>
      ))}
    </div>
  );
}

function ContractSummaryLine({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-center gap-3 rounded-lg py-2">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 bg-border/70" />
      <span className="max-w-[48%] text-right text-sm font-semibold leading-tight text-foreground">{value}</span>
    </div>
  );
}

interface ContractsWorkspaceState {
  contracts: ContractItem[];
  quotes: QuoteItem[];
  agencyServices: AgencyServiceItem[];
  patients: PatientOption[];
  orders: OrderOption[];
  contractsLoading: boolean;
  quotesLoading: boolean;
  agencyServicesLoading: boolean;
  optionsLoading: boolean;
  contractsError: string | null;
  quotesError: string | null;
  agencyServicesError: string | null;
  optionsError: string | null;
  selectedContractId: string;
  selectedQuoteId: string;
  contractDetail: ContractItem | null;
  quoteDetail: QuoteItem | null;
  quoteVersions: QuoteVersionItem[];
  contractDetailLoading: boolean;
  quoteDetailLoading: boolean;
  quoteVersionsLoading: boolean;
  contractDetailError: string | null;
  quoteDetailError: string | null;
  quoteVersionsError: string | null;
  contractsReloadToken: number;
  quotesReloadToken: number;
  agencyServicesReloadToken: number;
}

interface ContractsUiState {
  contractFilters: ContractFilters;
  quoteFilters: QuoteFilters;
  agencyServiceSheetOpen: boolean;
  createContractOpen: boolean;
  createQuoteOpen: boolean;
  createContractForm: ContractFormState;
  createQuoteForm: QuoteFormState;
  createContractBusy: boolean;
  createQuoteBusy: boolean;
  createContractError: string | null;
  createQuoteError: string | null;
  agencyServiceFilters: AgencyServiceFilters;
  agencyServiceForm: AgencyServiceFormState;
  agencyServiceBusy: boolean;
  agencyServiceFormError: string | null;
  contractStatusForm: ContractStatusFormState;
  quoteStatusForm: QuoteStatusFormState;
  contractStatusBusy: boolean;
  quoteStatusBusy: boolean;
  contractStatusError: string | null;
  quoteStatusError: string | null;
}

type ContractsWorkspaceAction =
  | Partial<ContractsWorkspaceState>
  | ((current: ContractsWorkspaceState) => Partial<ContractsWorkspaceState>);

type ContractsUiAction =
  | Partial<ContractsUiState>
  | ((current: ContractsUiState) => Partial<ContractsUiState>);

function contractsWorkspaceReducer(
  current: ContractsWorkspaceState,
  action: ContractsWorkspaceAction,
): ContractsWorkspaceState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

function contractsUiReducer(
  current: ContractsUiState,
  action: ContractsUiAction,
): ContractsUiState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

function resolveStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function createContractsUiFieldPatch<K extends keyof ContractsUiState>(
  field: K,
  nextValue: SetStateAction<ContractsUiState[K]>,
): ContractsUiAction {
  return (current) => ({
    [field]: resolveStateAction(nextValue, current[field]),
  } as Partial<ContractsUiState>);
}

function useContractsPageContent() {
  const { user } = useAuth();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const [searchParams, setSearchParams] = useSearchParams();
  const permissions = contractsPermissions(user);
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const text = useMemo(
    () => ({
      accessDenied: t.revenue_contracts_access_denied,
      workspaceTitle: t.revenue_contracts_workspace_title,
      refresh: t.revenue_contracts_refresh,
      newContract: t.revenue_contracts_new_contract,
      newQuote: t.revenue_contracts_new_quote,
      contractsTab: t.revenue_contracts_tab_contracts,
      quotesTab: t.revenue_contracts_tab_quotes,
      contractStatsDescription: t.revenue_contracts_stats_signed_sent,
      quoteStatsDescription: t.revenue_contracts_stats_accepted,
      agencyServiceTitle: t.revenue_agency_service_title,
      agencyServiceDescription: t.revenue_agency_service_description,
      agencyServiceSearchPlaceholder: t.revenue_agency_service_search_placeholder,
      activeOnly: t.revenue_agency_service_active_only,
      allStatuses: t.revenue_agency_service_all_statuses,
      inactiveOnly: t.revenue_agency_service_inactive_only,
      catalogItems: t.revenue_agency_service_catalog_items,
      activeLabel: t.revenue_agency_service_active_metric,
      priced: t.revenue_agency_service_priced_metric,
      noCatalogItems: t.revenue_agency_service_empty_title,
      noCatalogItemsDescription: t.revenue_agency_service_empty_description,
      activeState: t.revenue_agency_service_active_state,
      inactiveState: t.revenue_agency_service_inactive_state,
      unitPrice: t.revenue_agency_service_unit_price,
      unit: t.revenue_agency_service_unit,
      updated: t.revenue_agency_service_updated,
      editCatalogItem: t.revenue_agency_service_edit_title,
      newCatalogItem: t.revenue_agency_service_new_title,
      catalogHelp: t.revenue_agency_service_help,
      serviceName: t.revenue_agency_service_service_name,
      unitLabel: t.revenue_agency_service_unit_label,
      currency: t.revenue_agency_service_currency,
      vatPercent: t.revenue_agency_service_vat_percent,
      patientId: t.revenue_common_patient_id,
      basicData: t.revenue_common_basic_data,
      validityPeriod: t.revenue_common_validity_period,
      pricing: t.finance_catalog_package_pricing,
      description: t.revenue_agency_service_description_label,
      descriptionStatus: t.revenue_agency_service_description_status,
      itemIsActive: t.revenue_agency_service_active_hint,
      saveCatalogItem: t.revenue_agency_service_save,
      createCatalogItem: t.revenue_agency_service_create,
      contractPatientStatus: t.revenue_contracts_section_patient_status,
      contractDates: t.revenue_contracts_section_contract_dates,
      contractConditions: t.revenue_contracts_section_conditions,
      createContractDescription: t.revenue_contracts_create_description,
      selectPatient: t.revenue_contracts_select_patient,
      createContract: t.revenue_contracts_create,
      quoteOrderSection: t.revenue_quotes_section_order,
      quoteNotesSection: t.revenue_quotes_section_notes,
      createQuoteDescription: t.revenue_quotes_create_description,
      loadingOrders: t.revenue_quotes_loading_orders,
      selectOrder: t.revenue_quotes_select_order,
      chooseOrder: t.revenue_quotes_choose_order,
      createQuote: t.revenue_quotes_create,
      contractSheetDescription: t.revenue_contracts_sheet_description,
      contractOverviewDescription: t.revenue_contracts_overview_description,
      linkedContractDescription: t.revenue_contracts_linked_description,
      orders: t.revenue_contracts_orders,
      documents: t.revenue_contracts_documents,
      saveContract: t.revenue_contracts_save,
      quoteSheetDescription: t.revenue_quotes_sheet_description,
      quoteOverviewDescription: t.revenue_quotes_overview_description,
      vatTotal: t.revenue_quotes_vat_total,
      grossTotal: t.revenue_quotes_gross_total,
      snapshotVersion: t.revenue_quotes_snapshot_version,
      linkedQuoteDescription: t.revenue_quotes_linked_description,
      order: t.revenue_quotes_order,
      invoices: t.revenue_quotes_invoices,
      quoteLifecycle: t.revenue_quotes_lifecycle,
      quoteLifecycleDescription: t.revenue_quotes_lifecycle_description,
      saveQuote: t.revenue_quotes_save,
      lineItems: t.revenue_quotes_line_items,
      lineItemsDescription: t.revenue_quotes_line_items_description,
      noLineItems: t.revenue_quotes_empty_line_items,
      noLineItemsDescription: t.revenue_quotes_empty_line_items_description,
      quantity: t.revenue_common_quantity,
      net: t.revenue_common_net,
      gross: t.revenue_common_gross,
      versionHistory: t.revenue_quotes_version_history,
      versionHistoryDescription: t.revenue_quotes_version_history_description,
      noVersions: t.revenue_quotes_empty_versions,
      noVersionsDescription: t.revenue_quotes_empty_versions_description,
      version: t.revenue_quotes_version,
      snapshotFallback: t.revenue_quotes_version_snapshot,
      lineItemsCount: t.revenue_quotes_line_items_count,
      updatedAt: t.revenue_common_updated_at,
      linkedData: lang === "de" ? "Verknüpfte Daten" : "Связанные данные",
      deleteContract: lang === "de" ? "Entwurf löschen" : "Удалить черновик",
      deleteContractTitle:
        lang === "de" ? "Rahmenvertrags-Entwurf löschen?" : "Удалить черновик договора?",
      deleteContractMessage:
        lang === "de"
          ? "Der nicht unterschriebene Entwurf des Rahmenvertrags wird dauerhaft gelöscht."
          : "Неподписанный черновик рамочного договора будет удалён без возможности восстановления.",
      deleteQuote: lang === "de" ? "Angebot löschen" : "Удалить предложение",
      deleteQuoteTitle: lang === "de" ? "Angebot löschen?" : "Удалить предложение?",
      deleteQuoteMessage:
        lang === "de"
          ? "Das abgelehnte Angebot und seine Versionshistorie werden dauerhaft gelöscht."
          : "Предложение и история его версий будут удалены без возможности восстановления.",
      deleteQuoteLinkedInvoiceError:
        lang === "de"
          ? "Das Angebot kann nicht gelöscht werden, weil bereits eine Rechnung damit verknüpft ist."
          : "Предложение нельзя удалить: с ним уже связан счёт.",
      deleteQuoteStatusError:
        lang === "de"
          ? "Nur Entwürfe sowie abgelehnte oder abgelaufene Angebote können gelöscht werden."
          : "Удалить можно только черновик, отклонённое или просроченное предложение.",
      deleteQuoteReplacedError:
        lang === "de"
          ? "Dieses Angebot hat frühere Angebote ersetzt und kann nicht gelöscht werden. Lehnen Sie es stattdessen ab."
          : "Это предложение заменило предыдущие и не может быть удалено. Вместо этого отклоните его.",
      contractRollbackBlocked:
        lang === "de"
          ? "Der Vertrag ist unterschrieben und es laufen Aufträge darunter; er kann nicht auf Entwurf oder Versendet zurückgesetzt werden."
          : "Договор подписан и по нему идут заказы; вернуть его в черновик или «отправлен» нельзя.",
      quoteExpired: (validUntil: string) =>
        lang === "de"
          ? `Das Angebot ist abgelaufen (gültig bis ${validUntil}). Es kann nicht mehr angenommen werden; erstellen Sie ein neues Angebot.`
          : `Срок действия предложения истёк (действовало до ${validUntil}). Принять его нельзя — создайте новое предложение.`,
      supersededBy: (quoteNumber: string) =>
        lang === "de"
          ? `Durch das neuere Angebot ${quoteNumber} ersetzt. Aus diesem Angebot kann nichts mehr abgerechnet werden; bereits erstellte Rechnungen bleiben gültig.`
          : `Заменено более новым предложением ${quoteNumber}. По этому предложению больше нельзя выставлять счета; уже выставленные счета остаются в силе.`,
    }),
    [lang, t],
  );
  const contractStatusLabel = useCallback(
    (status: string) => formatEnumLabelFromKeys(status, CONTRACT_STATUS_LABEL_KEYS, t),
    [t],
  );
  const quoteStatusLabel = useCallback(
    (status: string) => formatEnumLabelFromKeys(status, QUOTE_STATUS_LABEL_KEYS, t),
    [t],
  );
  const roleLabel = useCallback(
    (roleValue: string) => {
      const translatedRole = tr[`role_${roleValue}`];
      return enumLabel(
        roleValue,
        translatedRole ? { [roleValue]: translatedRole } : {},
        t,
      );
    },
    [t, tr],
  );
  const quoteVersionChangeReasonLabel = useCallback(
    (reason: string | null | undefined) => {
      if (!reason) return text.snapshotFallback;
      return formatEnumLabelFromKeys(reason, QUOTE_VERSION_REASON_LABEL_KEYS, t);
    },
    [t, text.snapshotFallback],
  );

  const initialPatientId = searchParams.get("patient") ?? "";
  const initialOrderId = searchParams.get("order") ?? "";
  const initialContractId = searchParams.get("contract") ?? "";
  const initialQuoteId = searchParams.get("quote") ?? "";

  const [contractsUiState, dispatchContractsUiState] = useReducer(
    contractsUiReducer,
    undefined,
    (): ContractsUiState => ({
      contractFilters: {
        ...DEFAULT_CONTRACT_FILTERS,
        patientId: initialPatientId,
      },
      quoteFilters: {
        ...DEFAULT_QUOTE_FILTERS,
        patientId: initialPatientId,
        orderId: initialOrderId,
      },
      agencyServiceSheetOpen: false,
      createContractOpen: false,
      createQuoteOpen: false,
      createContractForm: blankContractForm(initialPatientId),
      createQuoteForm: blankQuoteForm(initialOrderId),
      createContractBusy: false,
      createQuoteBusy: false,
      createContractError: null,
      createQuoteError: null,
      agencyServiceFilters: DEFAULT_AGENCY_SERVICE_FILTERS,
      agencyServiceForm: blankAgencyServiceForm(t.revenue_unit_default),
      agencyServiceBusy: false,
      agencyServiceFormError: null,
      contractStatusForm: contractToStatusForm({
        id: "",
        patient_id: "",
        patient_name: "",
        patient_pid: "",
        contract_number: "",
        status: "draft",
        signed_at: null,
        valid_from: null,
        valid_to: null,
        conditions: null,
        created_at: "",
        updated_at: "",
      }),
      quoteStatusForm: {
        status: "draft",
        paidAmount: "",
        notes: "",
      },
      contractStatusBusy: false,
      quoteStatusBusy: false,
      contractStatusError: null,
      quoteStatusError: null,
    }),
  );
  const {
    agencyServiceBusy,
    agencyServiceFilters,
    agencyServiceForm,
    agencyServiceFormError,
    agencyServiceSheetOpen,
    contractFilters,
    contractStatusBusy,
    contractStatusError,
    contractStatusForm,
    createContractBusy,
    createContractError,
    createContractForm,
    createContractOpen,
    createQuoteBusy,
    createQuoteError,
    createQuoteForm,
    createQuoteOpen,
    quoteFilters,
    quoteStatusBusy,
    quoteStatusError,
    quoteStatusForm,
  } = contractsUiState;
  const setContractsUiField = <K extends keyof ContractsUiState>(
    field: K,
    nextValue: SetStateAction<ContractsUiState[K]>,
  ) => dispatchContractsUiState(createContractsUiFieldPatch(field, nextValue));
  const setContractFilters = (nextValue: SetStateAction<ContractFilters>) =>
    setContractsUiField("contractFilters", nextValue);
  const setQuoteFilters = (nextValue: SetStateAction<QuoteFilters>) =>
    setContractsUiField("quoteFilters", nextValue);
  const [contractsWorkspaceState, dispatchContractsWorkspaceState] = useReducer(
    contractsWorkspaceReducer,
    {
      contracts: [],
      quotes: [],
      agencyServices: [],
      patients: [],
      orders: [],
      contractsLoading: false,
      quotesLoading: false,
      agencyServicesLoading: false,
      optionsLoading: false,
      contractsError: null,
      quotesError: null,
      agencyServicesError: null,
      optionsError: null,
      selectedContractId: initialContractId,
      selectedQuoteId: initialQuoteId,
      contractDetail: null,
      quoteDetail: null,
      quoteVersions: [],
      contractDetailLoading: false,
      quoteDetailLoading: false,
      quoteVersionsLoading: false,
      contractDetailError: null,
      quoteDetailError: null,
      quoteVersionsError: null,
      contractsReloadToken: 0,
      quotesReloadToken: 0,
      agencyServicesReloadToken: 0,
    },
  );
  const {
    agencyServices,
    agencyServicesError,
    agencyServicesLoading,
    agencyServicesReloadToken,
    contractDetail,
    contractDetailError,
    contractDetailLoading,
    contracts,
    contractsError,
    contractsLoading,
    contractsReloadToken,
    optionsError,
    optionsLoading,
    orders,
    patients,
    quoteDetail,
    quoteDetailError,
    quoteDetailLoading,
    quoteVersions,
    quoteVersionsError,
    quoteVersionsLoading,
    quotes,
    quotesError,
    quotesLoading,
    quotesReloadToken,
    selectedContractId,
    selectedQuoteId,
  } = contractsWorkspaceState;
  const [terminateContractTarget, setTerminateContractTarget] = useState<ContractItem | null>(null);
  const [contractDeleteConfirmOpen, setContractDeleteConfirmOpen] = useState(false);
  const [contractDeleteBusy, setContractDeleteBusy] = useState(false);
  const [quoteDeleteConfirmOpen, setQuoteDeleteConfirmOpen] = useState(false);
  // «Новое предложение» returned the accepted, signed quote that still matches
  // the order instead of a new one: its sheet says why (QA 2026-11-11, N3).
  const [acceptedQuoteKeptId, setAcceptedQuoteKeptId] = useState("");
  const [quoteDeleteBusy, setQuoteDeleteBusy] = useState(false);
  // An internal note typed in the quote sheet but not saved yet.
  const [quoteInternalNoteDirty, setQuoteInternalNoteDirty] = useState(false);
  const setContracts = (nextValue: SetStateAction<ContractItem[]>) =>
    dispatchContractsWorkspaceState((current) => ({
      contracts: resolveStateAction(nextValue, current.contracts),
    }));
  const setQuotes = (nextValue: SetStateAction<QuoteItem[]>) =>
    dispatchContractsWorkspaceState((current) => ({
      quotes: resolveStateAction(nextValue, current.quotes),
    }));
  const setAgencyServices = (nextValue: SetStateAction<AgencyServiceItem[]>) =>
    dispatchContractsWorkspaceState((current) => ({
      agencyServices: resolveStateAction(nextValue, current.agencyServices),
    }));
  const setPatients = (nextValue: SetStateAction<PatientOption[]>) =>
    dispatchContractsWorkspaceState((current) => ({
      patients: resolveStateAction(nextValue, current.patients),
    }));
  const setOrders = (nextValue: SetStateAction<OrderOption[]>) =>
    dispatchContractsWorkspaceState((current) => ({
      orders: resolveStateAction(nextValue, current.orders),
    }));
  const setContractsLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      contractsLoading: resolveStateAction(nextValue, current.contractsLoading),
    }));
  const setQuotesLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      quotesLoading: resolveStateAction(nextValue, current.quotesLoading),
    }));
  const setAgencyServicesLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      agencyServicesLoading: resolveStateAction(nextValue, current.agencyServicesLoading),
    }));
  const setOptionsLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      optionsLoading: resolveStateAction(nextValue, current.optionsLoading),
    }));
  const setContractsError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      contractsError: resolveStateAction(nextValue, current.contractsError),
    }));
  const setQuotesError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      quotesError: resolveStateAction(nextValue, current.quotesError),
    }));
  const setAgencyServicesError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      agencyServicesError: resolveStateAction(nextValue, current.agencyServicesError),
    }));
  const setOptionsError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      optionsError: resolveStateAction(nextValue, current.optionsError),
    }));
  const setSelectedContractId = (nextValue: SetStateAction<string>) =>
    dispatchContractsWorkspaceState((current) => ({
      selectedContractId: resolveStateAction(nextValue, current.selectedContractId),
    }));
  const setSelectedQuoteId = (nextValue: SetStateAction<string>) =>
    dispatchContractsWorkspaceState((current) => ({
      selectedQuoteId: resolveStateAction(nextValue, current.selectedQuoteId),
    }));
  const setContractDetail = (nextValue: SetStateAction<ContractItem | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      contractDetail: resolveStateAction(nextValue, current.contractDetail),
    }));
  const setQuoteDetail = (nextValue: SetStateAction<QuoteItem | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      quoteDetail: resolveStateAction(nextValue, current.quoteDetail),
    }));
  const setQuoteVersions = (nextValue: SetStateAction<QuoteVersionItem[]>) =>
    dispatchContractsWorkspaceState((current) => ({
      quoteVersions: resolveStateAction(nextValue, current.quoteVersions),
    }));
  const setContractDetailLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      contractDetailLoading: resolveStateAction(nextValue, current.contractDetailLoading),
    }));
  const setQuoteDetailLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      quoteDetailLoading: resolveStateAction(nextValue, current.quoteDetailLoading),
    }));
  const setQuoteVersionsLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchContractsWorkspaceState((current) => ({
      quoteVersionsLoading: resolveStateAction(nextValue, current.quoteVersionsLoading),
    }));
  const setContractDetailError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      contractDetailError: resolveStateAction(nextValue, current.contractDetailError),
    }));
  const setQuoteDetailError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      quoteDetailError: resolveStateAction(nextValue, current.quoteDetailError),
    }));
  const setQuoteVersionsError = (nextValue: SetStateAction<string | null>) =>
    dispatchContractsWorkspaceState((current) => ({
      quoteVersionsError: resolveStateAction(nextValue, current.quoteVersionsError),
    }));
  const setContractsReloadToken = (nextValue: SetStateAction<number>) =>
    dispatchContractsWorkspaceState((current) => ({
      contractsReloadToken: resolveStateAction(nextValue, current.contractsReloadToken),
    }));
  const setQuotesReloadToken = (nextValue: SetStateAction<number>) =>
    dispatchContractsWorkspaceState((current) => ({
      quotesReloadToken: resolveStateAction(nextValue, current.quotesReloadToken),
    }));
  const setAgencyServicesReloadToken = (nextValue: SetStateAction<number>) =>
    dispatchContractsWorkspaceState((current) => ({
      agencyServicesReloadToken: resolveStateAction(nextValue, current.agencyServicesReloadToken),
    }));
  const setAgencyServiceSheetOpen = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("agencyServiceSheetOpen", nextValue);
  const setCreateContractOpen = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("createContractOpen", nextValue);
  const setCreateQuoteOpen = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("createQuoteOpen", nextValue);
  const setCreateContractForm = (
    nextValue: SetStateAction<ContractFormState>,
  ) => setContractsUiField("createContractForm", nextValue);
  const setCreateQuoteForm = (nextValue: SetStateAction<QuoteFormState>) =>
    setContractsUiField("createQuoteForm", nextValue);
  const setCreateContractBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("createContractBusy", nextValue);
  const setCreateQuoteBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("createQuoteBusy", nextValue);
  const setCreateContractError = (
    nextValue: SetStateAction<string | null>,
  ) => setContractsUiField("createContractError", nextValue);
  const setCreateQuoteError = (nextValue: SetStateAction<string | null>) =>
    setContractsUiField("createQuoteError", nextValue);
  const setAgencyServiceFilters = (
    nextValue: SetStateAction<AgencyServiceFilters>,
  ) => setContractsUiField("agencyServiceFilters", nextValue);
  const setAgencyServiceForm = (
    nextValue: SetStateAction<AgencyServiceFormState>,
  ) => setContractsUiField("agencyServiceForm", nextValue);
  const setAgencyServiceBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("agencyServiceBusy", nextValue);
  const setAgencyServiceFormError = (
    nextValue: SetStateAction<string | null>,
  ) => setContractsUiField("agencyServiceFormError", nextValue);
  const setContractStatusForm = (
    nextValue: SetStateAction<ContractStatusFormState>,
  ) => setContractsUiField("contractStatusForm", nextValue);
  const setQuoteStatusForm = (
    nextValue: SetStateAction<QuoteStatusFormState>,
  ) => setContractsUiField("quoteStatusForm", nextValue);
  const setContractStatusBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("contractStatusBusy", nextValue);
  const setQuoteStatusBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("quoteStatusBusy", nextValue);
  const setContractStatusError = (
    nextValue: SetStateAction<string | null>,
  ) => setContractsUiField("contractStatusError", nextValue);
  const setQuoteStatusError = (nextValue: SetStateAction<string | null>) =>
    setContractsUiField("quoteStatusError", nextValue);

  const debouncedContractSearch = useDebouncedValue(
    contractFilters.search,
    CONTRACT_SEARCH_DEBOUNCE_MS,
  );
  const debouncedQuoteSearch = useDebouncedValue(
    quoteFilters.search,
    CONTRACT_SEARCH_DEBOUNCE_MS,
  );
  const debouncedAgencyServiceSearch = useDebouncedValue(
    agencyServiceFilters.search,
    CONTRACT_SEARCH_DEBOUNCE_MS,
  );

  useDebouncedRealtimeSubscription(CONTRACT_REALTIME_EVENTS, (_event, events) => {
    if (!permissions.canViewPage) return;
    clearApiCache("/framework-contracts");
    clearApiCache("/quotes");
    clearApiCache("/orders");

    for (const event of events) {
      if (event.entity_type === "framework_contract" && event.entity_id) {
        clearApiCache(`/framework-contracts/${event.entity_id}`);
      }
      if (event.entity_type === "quote" && event.entity_id) {
        clearApiCache(`/quotes/${event.entity_id}`);
        clearApiCache(`/quotes/${event.entity_id}/versions`);
      }

      const orderId =
        typeof event.payload?.order_id === "string" ? event.payload.order_id : "";
      if (orderId) {
        clearApiCache(`/orders/${orderId}`);
      }
    }
    if (selectedContractId) {
      clearApiCache(`/framework-contracts/${selectedContractId}`);
    }
    if (selectedQuoteId) {
      clearApiCache(`/quotes/${selectedQuoteId}`);
      clearApiCache(`/quotes/${selectedQuoteId}/versions`);
    }

    startTransition(() => {
      setContractsReloadToken((current) => current + 1);
      setQuotesReloadToken((current) => current + 1);
    });
  }, 250);

  const contractQuery = useMemo(
    () => ({
      patientId: contractFilters.patientId,
      status: contractFilters.status,
      search: debouncedContractSearch,
    }),
    [contractFilters.patientId, contractFilters.status, debouncedContractSearch],
  );
  const quoteQuery = useMemo(
    () => ({
      patientId: quoteFilters.patientId,
      orderId: quoteFilters.orderId,
      status: quoteFilters.status,
      search: debouncedQuoteSearch,
    }),
    [quoteFilters.patientId, quoteFilters.orderId, quoteFilters.status, debouncedQuoteSearch],
  );
  const agencyServiceQuery = useMemo(
    () => ({
      activeOnly: agencyServiceFilters.activeOnly,
      // Agency-service names are localized in the UI but stored in English, so the server
      // cannot match the visible label. Load all (active) rows and filter client-side over
      // the localized labels — see filteredAgencyServices.
      search: "",
    }),
    [agencyServiceFilters.activeOnly],
  );

  const syncQuery = (
    patch: Record<string, string | null | undefined>,
    options: { replace?: boolean } = {},
  ) => {
    setSearchParams((current) => buildSearchParams(current, patch), {
      replace: options.replace ?? true,
    });
  };

  const filteredOrderOptions = useMemo(() => {
    if (!quoteFilters.patientId) return orders;
    return orders.filter((order) => order.patient_id === quoteFilters.patientId);
  }, [orders, quoteFilters.patientId]);


  const contractParam = searchParams.get("contract") ?? "";
  const quoteParam = searchParams.get("quote") ?? "";

  // The URL opens a sheet only when it changes: closing a sheet clears the
  // URL in a transition, and the old value must not open it again (QA3: the
  // quote sheet did not close).
  const appliedParamsRef = useRef<string | null>(null);
  const createContractInFlightRef = useRef(false);
  const createQuoteInFlightRef = useRef(false);
  const saveAgencyServiceInFlightRef = useRef(false);
  useEffect(() => {
    const params = contractParam + "|" + quoteParam;
    if (appliedParamsRef.current === params) return;
    appliedParamsRef.current = params;
    if (contractParam) {
      if (selectedContractId !== contractParam) setSelectedContractId(contractParam);
      if (selectedQuoteId) setSelectedQuoteId("");
      return;
    }
    if (quoteParam) {
      if (selectedQuoteId !== quoteParam) setSelectedQuoteId(quoteParam);
      if (selectedContractId) setSelectedContractId("");
      return;
    }
    if (selectedContractId) setSelectedContractId("");
    if (selectedQuoteId) setSelectedQuoteId("");
  }, [
    contractParam,
    quoteParam,
    selectedContractId,
    selectedQuoteId,
    setSelectedContractId,
    setSelectedQuoteId,
  ]);

  // Client-side search over the LOCALIZED labels (German-folded), since the server only
  // knows the stored English names.
  const filteredAgencyServices = useMemo(() => {
    const needle = deNormalize(debouncedAgencyServiceSearch.trim());
    if (!needle) return agencyServices;
    return agencyServices.filter((row) => {
      const haystack = deNormalize(
        [
          agencyCatalogItemName(row, t, lang),
          agencyCatalogItemDescription(row, t, lang),
          agencyServiceUnitLabel(row.unit_label, t),
          row.service_key,
          row.service_name,
        ]
          .filter(Boolean)
          .join(" "),
      );
      return haystack.includes(needle);
    });
  }, [agencyServices, debouncedAgencyServiceSearch, lang, t]);
  const agencyServicesPagination = useContractTablePagination(
    filteredAgencyServices,
    JSON.stringify(agencyServiceFilters),
  );
  const contractsPagination = useContractTablePagination(
    contracts,
    JSON.stringify(contractFilters),
  );
  const quotesPagination = useContractTablePagination(
    quotes,
    JSON.stringify(quoteFilters),
  );

  const selectedCreateOrder = useMemo(
    () => orders.find((order) => order.id === createQuoteForm.orderId) ?? null,
    [orders, createQuoteForm.orderId],
  );
  const createContractValidationMessages = useMemo(
    () => ({
      invalidConditionsJson:
        lang === "de"
          ? `${t.contracts_notes}: Bitte geben Sie gültiges JSON ein.`
          : `${t.contracts_notes}: введите корректный JSON.`,
      invalidDate:
        lang === "de"
          ? "Bitte prüfen Sie die Datumsfelder im Vertrag."
          : "Проверьте даты в договоре.",
      invalidDateTime:
        lang === "de"
          ? `${t.contracts_signed_at}: Bitte geben Sie Datum und Uhrzeit korrekt ein.`
          : `${t.contracts_signed_at}: укажите корректные дату и время.`,
      invalidPatient:
        lang === "de"
          ? `${t.contracts_patient}: Bitte wählen Sie einen gültigen Patienten aus.`
          : `${t.contracts_patient}: выберите корректного пациента.`,
      invalidStatus:
        lang === "de"
          ? `${t.users_status}: Bitte wählen Sie einen gültigen Status aus.`
          : `${t.users_status}: выберите корректный статус.`,
      patientRequired: `${t.contracts_patient}: ${t.cf_required}`,
      requiredFields:
        lang === "de"
          ? "Bitte füllen Sie die Pflichtfelder im Vertrag aus."
          : "Заполните обязательные поля договора.",
      sessionExpired:
        t.uiText.contracts_session_expired_retry ?? t.common_error,
    }),
    [
      lang,
      t.cf_required,
      t.common_error,
      t.contracts_notes,
      t.contracts_patient,
      t.contracts_signed_at,
      t.uiText.contracts_session_expired_retry,
      t.users_status,
    ],
  );

  const agencyServiceColumns = useMemo<ColumnDef<AgencyServiceItem>[]>(
    () => [
      {
        id: "service_name",
        label: text.serviceName,
        accessor: (row) => agencyCatalogItemName(row, t, lang),
        sortable: true,
        required: true,
        width: 260,
        render: (row) => (
          <span className="font-mono text-xs text-foreground">
            {agencyCatalogItemName(row, t, lang)}
          </span>
        ),
      },
      {
        id: "description",
        label: text.description,
        accessor: (row) => agencyCatalogItemDescription(row, t, lang),
        width: 460,
        render: (row) => (
          <span
            className="block truncate text-xs text-foreground"
            title={agencyCatalogItemDescription(row, t, lang)}
          >
            {agencyCatalogItemDescription(row, t, lang)}
          </span>
        ),
      },
      {
        id: "unit_price",
        label: text.unitPrice,
        accessor: (row) => Number(row.unit_price ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => (
          <span className="money text-foreground">{formatCurrency(row.unit_price, row.currency)}</span>
        ),
      },
      {
        id: "unit_label",
        label: text.unit,
        accessor: (row) => agencyServiceUnitLabel(row.unit_label, t),
        width: 120,
        render: (row) => (
          <span className="text-xs text-foreground">
            {agencyServiceUnitLabel(row.unit_label, t)}
          </span>
        ),
      },
      {
        id: "vat_rate",
        label: text.vatPercent,
        accessor: (row) => Number(valueToInput(row.vat_rate)) || 0,
        filterType: "number",
        width: 120,
        render: (row) => `${valueToInput(row.vat_rate) || "0"}%`,
      },
      {
        id: "is_active",
        label: t.users_status,
        accessor: (row) => (row.is_active ? "active" : "inactive"),
        width: 140,
        render: (row) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full",
              row.is_active
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-slate-200 bg-slate-100 text-slate-600",
            )}
          >
            {row.is_active ? text.activeState : text.inactiveState}
          </Badge>
        ),
      },
      {
        id: "updated_at",
        label: text.updated,
        accessor: (row) => row.updated_at ?? "",
        sortable: true,
        width: 180,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatDateTime(row.updated_at, locale, t.common_not_set)}
          </span>
        ),
      },
    ],
    [lang, locale, t, text],
  );

  const contractTableColumns = useMemo<ColumnDef<ContractItem>[]>(
    () => [
      {
        id: "contract_number",
        label: t.contracts_framework,
        accessor: (row) => row.contract_number,
        sortable: true,
        required: true,
        width: 220,
        render: (row) => <span className="font-mono text-xs">{row.contract_number}</span>,
      },
      {
        id: "patient_name",
        label: t.contracts_patient,
        accessor: (row) => row.patient_name,
        sortable: true,
        required: true,
        width: 300,
        render: (row) => <span className="font-mono text-xs">{row.patient_name}</span>,
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 150,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", contractStatusClassName(row.status))}>
            {contractStatusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "signed_at",
        label: t.contracts_signed_at,
        accessor: (row) => row.signed_at ?? "",
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.signed_at, locale, t.common_not_set),
      },
      {
        id: "terminated_at",
        label: lang === "de" ? "Gekündigt am" : "Расторгнут",
        accessor: (row) => row.terminated_at ?? "",
        sortable: true,
        width: 180,
        render: (row) =>
          row.terminated_at ? (
            <span title={row.termination_reason ?? undefined}>
              {formatDate(row.terminated_at, locale, t.common_not_set)}
            </span>
          ) : (
            // Not terminated: a dash, not "Не указано" (screens QA E F16).
            <span className="text-muted-foreground">—</span>
          ),
      },
      {
        id: "updated_at",
        label: text.updatedAt,
        accessor: (row) => row.updated_at,
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.updated_at, locale, t.common_not_set),
      },
    ],
    [
      lang,
      locale,
      t.common_not_set,
      t.contracts_framework,
      t.contracts_patient,
      t.contracts_signed_at,
      t.users_status,
      text.updatedAt,
      contractStatusLabel,
    ],
  );

  const quoteTableColumns = useMemo<ColumnDef<QuoteItem>[]>(
    () => [
      {
        id: "quote_number",
        label: text.quotesTab,
        accessor: (row) => row.quote_number,
        sortable: true,
        required: true,
        width: 220,
        render: (row) => <span className="font-mono text-xs">{row.quote_number}</span>,
      },
      {
        id: "patient_name",
        label: t.contracts_patient,
        accessor: (row) => row.patient_name,
        sortable: true,
        required: true,
        width: 280,
        render: (row) => <span className="font-mono text-xs">{row.patient_name}</span>,
      },
      {
        id: "order_number",
        label: t.orders_title,
        accessor: (row) => row.order_number,
        sortable: true,
        width: 160,
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 150,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", quoteStatusClassName(row.status))}>
            {quoteStatusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "total_gross",
        label: text.grossTotal,
        accessor: (row) => Number(row.total_gross ?? 0),
        filterType: "number",
        sortable: true,
        width: 150,
        render: (row) => <span className="money">{formatCurrency(row.total_gross, row.currency)}</span>,
      },
      {
        id: "valid_until",
        label: t.providers_service_valid_to,
        accessor: (row) => row.valid_until ?? "",
        sortable: true,
        width: 150,
        render: (row) => formatDate(row.valid_until, locale, t.common_not_set),
      },
      {
        id: "paid_amount",
        label: t.invoices_paid,
        accessor: (row) => Number(row.paid_amount ?? 0),
        filterType: "number",
        sortable: true,
        width: 150,
        render: (row) => <span className="money">{formatCurrency(row.paid_amount, row.currency)}</span>,
      },
      {
        id: "updated_at",
        label: text.updatedAt,
        accessor: (row) => row.updated_at,
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.updated_at, locale, t.common_not_set),
      },
    ],
    [
      locale,
      t.common_not_set,
      t.contracts_patient,
      t.invoices_paid,
      t.orders_title,
      t.providers_service_valid_to,
      t.users_status,
      text.grossTotal,
      text.quotesTab,
      text.updatedAt,
      quoteStatusLabel,
    ],
  );

  const quoteLineItemRows = useMemo<QuoteLineItemRow[]>(
    () =>
      (quoteDetail?.line_items ?? []).map((line, index) => ({
        ...line,
        id: `${index}-${line.description}-${line.quantity}-${line.unit_price}`,
      })),
    [quoteDetail?.line_items],
  );

  const quoteLineItemColumns = useMemo<ColumnDef<QuoteLineItemRow>[]>(
    () => [
      {
        id: "description",
        label: text.description,
        accessor: (row) => agencyServiceNameLabel(undefined, row.description, t),
        render: (row) => (
          <span className="text-xs text-foreground">
            {agencyServiceNameLabel(undefined, row.description, t)}
          </span>
        ),
        sortable: true,
        required: true,
        width: 320,
      },
      {
        id: "quantity",
        label: text.quantity,
        accessor: (row) => Number(row.quantity ?? 0),
        sortable: true,
        width: 90,
        // "2,5" like the order card, not the API's "2.5".
        render: (row) => formatQuantity(row.quantity),
      },
      {
        id: "unit_price",
        label: text.unitPrice,
        accessor: (row) => Number(row.unit_price ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => (
          <span className="money text-foreground">{formatCurrency(row.unit_price, quoteDetail?.currency)}</span>
        ),
      },
      {
        id: "discount_percent",
        label: lang === "de" ? "Rabatt" : "Скидка",
        accessor: (row) => Number(row.discount_percent ?? 0),
        filterType: "number",
        sortable: true,
        width: 100,
        // «12,5 %», empty without a discount (QA3 B).
        render: (row) =>
          Number(row.discount_percent ?? 0) > 0 ? formatQuantity(String(row.discount_percent)) + " %" : "",
      },
      {
        id: "vat_rate",
        label: t.invoices_vat,
        accessor: (row) => Number(row.vat_rate ?? 0),
        filterType: "number",
        sortable: true,
        width: 110,
        render: (row) => `${row.vat_rate}%`,
      },
      {
        id: "line_net",
        label: text.net,
        accessor: (row) => Number(row.line_net ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.line_net, quoteDetail?.currency)}</span>,
      },
      {
        id: "line_vat",
        label: text.vatTotal,
        accessor: (row) => Number(row.line_vat ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.line_vat, quoteDetail?.currency)}</span>,
      },
      {
        id: "line_gross",
        label: text.gross,
        accessor: (row) => Number(row.line_gross ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.line_gross, quoteDetail?.currency)}</span>,
      },
      {
        id: "passthrough",
        label: t.orders_cost_pass_through_badge,
        accessor: (row) => (row.is_cost_passthrough ? "yes" : "no"),
        width: 180,
        render: (row) =>
          row.is_cost_passthrough ? (
            <Badge variant="outline" className="rounded-full border-orange-200 bg-orange-50 text-orange-700">
              {t.orders_cost_pass_through_badge}
            </Badge>
          ) : (
            <span className="text-foreground">-</span>
          ),
      },
      {
        id: "notes",
        label: t.contracts_notes,
        accessor: (row) => row.notes ?? "",
        width: 280,
        render: (row) => (
          <span className="block max-w-[280px] truncate text-xs text-foreground">
            {/* A catalogue description in the UI language (QA 2026-10-11 C-09). */}
            {(row.notes ?? "")
              .split("\n")
              .map((part) => agencyServiceLineDescription(undefined, part, t))
              .join("\n")
              .trim() || t.common_not_set}
          </span>
        ),
      },
    ],
    [
      quoteDetail?.currency,
      t.common_not_set,
      t.contracts_notes,
      t.invoices_vat,
      t.orders_cost_pass_through_badge,
      t,
      lang,
      text.description,
      text.gross,
      text.net,
      text.quantity,
      text.unitPrice,
      text.vatTotal,
    ],
  );

  const quoteVersionColumns = useMemo<ColumnDef<QuoteVersionItem>[]>(
    () => [
      {
        id: "version_number",
        label: text.version,
        accessor: (row) => row.version_number,
        sortable: true,
        required: true,
        width: 120,
        render: (row) => (
          <span className="font-mono text-xs">
            {t.uiText.common_version_prefix}
            {row.version_number}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 150,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", quoteStatusClassName(row.status))}>
            {quoteStatusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "total_gross",
        label: text.gross,
        accessor: (row) => Number(row.total_gross ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.total_gross, row.currency ?? quoteDetail?.currency)}</span>,
      },
      {
        id: "paid_amount",
        label: t.invoices_paid,
        accessor: (row) => Number(row.paid_amount ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.paid_amount, row.currency ?? quoteDetail?.currency)}</span>,
      },
      {
        id: "valid_until",
        label: t.providers_service_valid_to,
        accessor: (row) => row.valid_until ?? "",
        sortable: true,
        width: 150,
        render: (row) => formatDate(row.valid_until, locale, t.common_not_set),
      },
      {
        id: "paid_at",
        label: t.invoices_paid_at,
        accessor: (row) => row.paid_at ?? "",
        sortable: true,
        width: 170,
        // A payment date is a calendar day, not an instant ("11.10.2026").
        render: (row) => formatDate(row.paid_at, locale, t.common_not_set),
      },
      {
        id: "line_item_count",
        label: text.lineItemsCount,
        accessor: (row) => row.line_item_count,
        sortable: true,
        width: 120,
      },
      {
        id: "change_reason",
        label: t.contracts_notes,
        accessor: (row) => row.change_reason ?? "",
        width: 280,
        render: (row) => (
          <span className="block max-w-[280px] truncate text-xs text-foreground">
            {quoteVersionChangeReasonLabel(row.change_reason)}
          </span>
        ),
      },
      {
        id: "created_by_name",
        label: t.users_created,
        accessor: (row) => row.created_by_name,
        width: 200,
        render: (row) => <span className="text-xs text-foreground">{row.created_by_name}</span>,
      },
      {
        id: "created_by_role",
        label: t.users_role,
        accessor: (row) => row.created_by_role,
        width: 170,
        render: (row) => <span className="text-xs text-foreground">{roleLabel(row.created_by_role)}</span>,
      },
      {
        id: "created_at",
        label: text.updatedAt,
        accessor: (row) => row.created_at,
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.created_at, locale, t.common_not_set),
      },
    ],
    [
      locale,
      quoteDetail?.currency,
      t.common_not_set,
      t.contracts_notes,
      t.invoices_paid,
      t.invoices_paid_at,
      t.providers_service_valid_to,
      t.users_created,
      t.users_role,
      t.users_status,
      text.gross,
      text.lineItemsCount,
      text.updatedAt,
      text.version,
      quoteVersionChangeReasonLabel,
      quoteStatusLabel,
      roleLabel,
    ],
  );

  const startOptionsLoad = useCallback(() => {
    setOptionsLoading(true);
    setOptionsError(null);
  }, []);

  const applyContractOptions = useCallback((result: Awaited<ReturnType<typeof fetchContractsLookups>>) => {
    setPatients(result.patients);
    setOrders(result.orders);
  }, []);

  const failOptionsLoad = useCallback((error: unknown) => {
    setOptionsError(error instanceof Error ? error.message : t.common_error);
  }, [t.common_error]);

  const finishOptionsLoad = useCallback(() => {
    setOptionsLoading(false);
  }, []);

  const startContractsLoad = useCallback(() => {
    setContractsLoading(true);
    setContractsError(null);
  }, []);

  const applyContracts = useCallback((data: Awaited<ReturnType<typeof fetchContracts>>) => {
    setContracts(data);
  }, []);

  const failContractsLoad = useCallback((error: unknown) => {
    setContractsError(error instanceof Error ? error.message : t.common_error);
  }, [t.common_error]);

  const finishContractsLoad = useCallback(() => {
    setContractsLoading(false);
  }, []);

  const startQuotesLoad = useCallback(() => {
    setQuotesLoading(true);
    setQuotesError(null);
  }, []);

  const applyQuotes = useCallback((data: Awaited<ReturnType<typeof fetchQuotes>>) => {
    setQuotes(data);
  }, []);

  const failQuotesLoad = useCallback((error: unknown) => {
    setQuotesError(error instanceof Error ? error.message : t.common_error);
  }, [t.common_error]);

  const finishQuotesLoad = useCallback(() => {
    setQuotesLoading(false);
  }, []);

  const startAgencyServicesLoad = useCallback(() => {
    setAgencyServicesLoading(true);
    setAgencyServicesError(null);
  }, []);

  const applyAgencyServices = useCallback((data: Awaited<ReturnType<typeof fetchAgencyServices>>) => {
    setAgencyServices(data);
  }, []);

  const failAgencyServicesLoad = useCallback((error: unknown) => {
    setAgencyServicesError(error instanceof Error ? error.message : t.common_error);
  }, [t.common_error]);

  const finishAgencyServicesLoad = useCallback(() => {
    setAgencyServicesLoading(false);
  }, []);

  const resetContractDetail = useCallback(() => {
    setContractDetail(null);
    setContractDetailError(null);
    setContractStatusError(null);
  }, []);

  const startContractDetailLoad = useCallback(() => {
    setContractDetailLoading(true);
    setContractDetailError(null);
    setContractStatusError(null);
  }, []);

  const applyContractDetail = useCallback((data: Awaited<ReturnType<typeof fetchContract>>) => {
    setContractDetail(data);
    setContractStatusError(null);
    setContractStatusForm(contractToStatusForm(data));
  }, []);

  const failContractDetailLoad = useCallback((error: unknown) => {
    setContractDetailError(error instanceof Error ? error.message : t.common_error);
  }, [t.common_error]);

  const finishContractDetailLoad = useCallback(() => {
    setContractDetailLoading(false);
  }, []);

  const resetQuoteDetail = useCallback(() => {
    setQuoteDetail(null);
    setQuoteVersions([]);
    setQuoteDetailError(null);
    setQuoteVersionsError(null);
    setQuoteStatusError(null);
  }, []);

  const startQuoteDetailLoad = useCallback(() => {
    setQuoteDetailLoading(true);
    setQuoteVersionsLoading(true);
    setQuoteDetailError(null);
    setQuoteVersionsError(null);
    setQuoteStatusError(null);
  }, []);

  const applyQuoteWorkspace = useCallback((workspace: Awaited<ReturnType<typeof fetchQuoteWorkspace>>) => {
    setQuoteDetail(workspace.quote);
    setQuoteVersions(workspace.versions);
    setQuoteStatusError(null);
    setQuoteStatusForm(quoteToStatusForm(workspace.quote));
  }, []);

  const failQuoteDetailLoad = useCallback((error: unknown) => {
    const message = error instanceof Error ? error.message : t.common_error;
    setQuoteDetailError(message);
    setQuoteVersionsError(message);
  }, [t.common_error]);

  const finishQuoteDetailLoad = useCallback(() => {
    setQuoteDetailLoading(false);
    setQuoteVersionsLoading(false);
  }, []);

  useEffect(() => {
    let ignore = false;
    async function loadOptions() {
      startOptionsLoad();
      try {
        const result = await fetchContractsLookups();
        if (ignore) return;
        applyContractOptions(result);
      } catch (error) {
        if (ignore) return;
        failOptionsLoad(error);
      } finally {
        if (!ignore) finishOptionsLoad();
      }
    }
    void loadOptions();
    return () => {
      ignore = true;
    };
  }, [applyContractOptions, failOptionsLoad, finishOptionsLoad, startOptionsLoad]);

  useEffect(() => {
    let ignore = false;
    async function loadContracts() {
      startContractsLoad();
      try {
        const data = await fetchContracts(buildContractsPath(contractQuery));
        if (!ignore) applyContracts(data);
      } catch (error) {
        if (!ignore) failContractsLoad(error);
      } finally {
        if (!ignore) finishContractsLoad();
      }
    }
    void loadContracts();
    return () => {
      ignore = true;
    };
  }, [applyContracts, contractQuery, contractsReloadToken, failContractsLoad, finishContractsLoad, startContractsLoad]);

  useEffect(() => {
    let ignore = false;
    async function loadQuotes() {
      startQuotesLoad();
      try {
        const data = await fetchQuotes(buildQuotesPath(quoteQuery));
        if (!ignore) applyQuotes(data);
      } catch (error) {
        if (!ignore) failQuotesLoad(error);
      } finally {
        if (!ignore) finishQuotesLoad();
      }
    }
    void loadQuotes();
    return () => {
      ignore = true;
    };
  }, [applyQuotes, failQuotesLoad, finishQuotesLoad, quoteQuery, quotesReloadToken, startQuotesLoad]);

  useEffect(() => {
    let ignore = false;
    async function loadAgencyServices() {
      startAgencyServicesLoad();
      try {
        const data = await fetchAgencyServices(buildAgencyServicesPath(agencyServiceQuery));
        if (!ignore) applyAgencyServices(data);
      } catch (error) {
        if (!ignore) {
          failAgencyServicesLoad(error);
        }
      } finally {
        if (!ignore) finishAgencyServicesLoad();
      }
    }
    void loadAgencyServices();
    return () => {
      ignore = true;
    };
  }, [agencyServiceQuery, agencyServicesReloadToken, applyAgencyServices, failAgencyServicesLoad, finishAgencyServicesLoad, startAgencyServicesLoad]);

  useEffect(() => {
    if (!selectedContractId) {
      resetContractDetail();
      return;
    }
    let ignore = false;
    async function loadContractDetail() {
      startContractDetailLoad();
      try {
        const data = await fetchContract(selectedContractId);
        if (ignore) return;
        applyContractDetail(data);
      } catch (error) {
        if (!ignore) {
          failContractDetailLoad(error);
        }
      } finally {
        if (!ignore) finishContractDetailLoad();
      }
    }
    void loadContractDetail();
    return () => {
      ignore = true;
    };
  }, [applyContractDetail, contractsReloadToken, failContractDetailLoad, finishContractDetailLoad, resetContractDetail, selectedContractId, startContractDetailLoad]);

  useEffect(() => {
    if (!selectedQuoteId) {
      resetQuoteDetail();
      return;
    }
    let ignore = false;
    async function loadQuoteDetail() {
      startQuoteDetailLoad();
      try {
        const workspace = await fetchQuoteWorkspace(selectedQuoteId);
        if (ignore) return;
        applyQuoteWorkspace(workspace);
      } catch (error) {
        if (!ignore) {
          failQuoteDetailLoad(error);
        }
      } finally {
        if (!ignore) {
          finishQuoteDetailLoad();
        }
      }
    }
    void loadQuoteDetail();
    return () => {
      ignore = true;
    };
  }, [applyQuoteWorkspace, failQuoteDetailLoad, finishQuoteDetailLoad, quotesReloadToken, resetQuoteDetail, selectedQuoteId, startQuoteDetailLoad]);

  async function handleCreateContract(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (createContractInFlightRef.current || createContractBusy) return;
    const validationError = validateCreateContractForm(
      createContractForm,
      createContractValidationMessages,
    );
    if (validationError) {
      setCreateContractError(validationError);
      return;
    }
    createContractInFlightRef.current = true;
    setCreateContractBusy(true);
    setCreateContractError(null);
    try {
      const conditions = parseContractConditionsText(createContractForm.conditionsText);
      const payload = {
        patient_id: createContractForm.patientId,
        status: createContractForm.status,
        valid_from: createContractForm.validFrom,
        signed_at: toOptional(createContractForm.signedAt)
          ? berlinLocalInputToIso(createContractForm.signedAt)
          : null,
        conditions,
      };
      const result = await createContract(payload);
      setCreateContractOpen(false);
      setCreateContractForm(blankContractForm(contractFilters.patientId));
      setContractsReloadToken((current) => current + 1);
      openContract(result.id);
    } catch (error) {
      setCreateContractError(
        contractActionErrorMessage(
          error,
          createContractValidationMessages,
          t.common_error,
        ),
      );
    } finally {
      createContractInFlightRef.current = false;
      setCreateContractBusy(false);
    }
  }

  async function handleCreateQuote(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (createQuoteInFlightRef.current || createQuoteBusy) return;
    if (!createQuoteForm.orderId) {
      setCreateQuoteError(text.selectOrder);
      return;
    }
    createQuoteInFlightRef.current = true;
    setCreateQuoteBusy(true);
    setCreateQuoteError(null);
    try {
      const result = await createQuote(createQuoteForm.orderId, {
        valid_until: toOptional(createQuoteForm.validUntil),
        notes: toOptional(createQuoteForm.notes),
        internal_note: toOptional(createQuoteForm.internalNote),
      });
      setCreateQuoteOpen(false);
      setCreateQuoteForm(blankQuoteForm(quoteFilters.orderId));
      setQuotesReloadToken((current) => current + 1);
      // A new quote starts as a draft; an accepted one is the kept estimate.
      setAcceptedQuoteKeptId(result.status === "accepted" ? result.id : "");
      openQuote(result.id);
    } catch (error) {
      setCreateQuoteError(error instanceof Error ? error.message : t.common_error);
    } finally {
      createQuoteInFlightRef.current = false;
      setCreateQuoteBusy(false);
    }
  }

  async function handleSaveAgencyService(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saveAgencyServiceInFlightRef.current || agencyServiceBusy) return;
    saveAgencyServiceInFlightRef.current = true;
    setAgencyServiceBusy(true);
    setAgencyServiceFormError(null);
    try {
      const payload = {
        service_key: agencyServiceForm.serviceKey || null,
        service_name: agencyServiceForm.serviceName,
        description_items: serviceDescriptionItems(agencyServiceForm.descriptionItems, agencyServiceForm.description)
          .map((item) => ({ ...item, text: item.text.trim() })).filter((item) => item.text),
        unit_label: toOptional(agencyServiceForm.unitLabel),
        unit_price: parseMoneyInput(agencyServiceForm.unitPrice),
        currency: toOptional(agencyServiceForm.currency),
        vat_rate: toOptional(agencyServiceForm.vatRate)
          ? Number(agencyServiceForm.vatRate)
          : null,
        is_active: agencyServiceForm.isActive,
        due_in_full_on_termination: agencyServiceForm.dueInFullOnTermination,
        valid_from: agencyServiceForm.validFrom,
        valid_to: toOptional(agencyServiceForm.validTo),
        // Russian UI texts; an empty field clears them (QA 2026-10-11).
        name_ru: agencyServiceForm.nameRu?.trim() ?? "",
        description_ru: agencyServiceForm.descriptionRu?.trim() ?? "",
      };

      await saveAgencyService(agencyServiceForm.id, payload);
      setAgencyServiceSheetOpen(false);
      setAgencyServiceForm(blankAgencyServiceForm(t.revenue_unit_default));
      setAgencyServicesReloadToken((current) => current + 1);
    } catch (error) {
      setAgencyServiceFormError(
        error instanceof Error ? error.message : t.common_error,
      );
    } finally {
      saveAgencyServiceInFlightRef.current = false;
      setAgencyServiceBusy(false);
    }
  }

  function handleEditAgencyService(service: AgencyServiceItem) {
    setAgencyServiceFormError(null);
    setAgencyServiceForm(agencyServiceToForm(service));
    setAgencyServiceSheetOpen(true);
  }

  function resetAgencyServiceForm() {
    setAgencyServiceFormError(null);
    setAgencyServiceForm(blankAgencyServiceForm(t.revenue_unit_default));
  }

  function openNewAgencyServiceSheet() {
    resetAgencyServiceForm();
    setAgencyServiceSheetOpen(true);
  }

  function closeAgencyServiceSheet() {
    resetAgencyServiceForm();
    setAgencyServiceSheetOpen(false);
  }

  const contractStatusDirty = Boolean(contractDetail && hasFormChanges(contractStatusForm, contractToStatusForm(contractDetail)));
  const quoteStatusDirty = Boolean(quoteDetail && hasFormChanges(quoteStatusForm, quoteToStatusForm(quoteDetail)));
  // A newer quote of the order closed this one; its status is final.
  function subjectLinks(record: ContractItem | QuoteItem) {
    if (record.patient_id) {
      return [{
        label: t.contracts_patient,
        detail: subjectReference(record),
        href: `/patients?patient=${record.patient_id}`,
        icon: UserRound,
      }];
    }
    if (record.lead_id && hasCapability(user, "leads.view")) {
      return [{
        label: t.activity_entity_lead,
        detail: record.patient_name,
        href: `/leads?lead=${record.lead_id}`,
        icon: UserRoundPlus,
      }];
    }
    return [];
  }

  const contractLinks = contractDetail ? [
    ...subjectLinks(contractDetail),
    ...(contractDetail.patient_id ? [
      { label: text.orders, href: `/orders?patient=${contractDetail.patient_id}`, icon: ClipboardList },
      { label: text.documents, href: `/documents?patient=${contractDetail.patient_id}`, icon: FolderOpen },
    ] : []),
  ] : [];
  const showContractLinks = contractLinks.length > 0
    || Boolean(user && SIGNING_ROLES.includes(user.role) && (contractDetail?.patient_id || contractDetail?.lead_id));
  const quotePatientFilter = quoteDetail?.patient_id ? `&patient=${quoteDetail.patient_id}` : "";
  const quoteSuperseded = isQuoteSuperseded(quoteDetail?.status);
  const agencyServiceBaseline = agencyServices.find((service) => service.id === agencyServiceForm.id);
  const agencyServiceDirty = Boolean(agencyServiceBaseline && hasAgencyServiceFormChanges(agencyServiceForm, agencyServiceToForm(agencyServiceBaseline)));

  const contractClosed = Boolean(contractDetail && isContractClosed(contractDetail.status));

  function handleContractTerminated(updated: ContractItem) {
    if (updated.id === selectedContractId) {
      applyContractDetail(updated);
      // A refused status change ("signed with running orders") no longer applies.
      setContractStatusError(null);
    }
    setContractsReloadToken((current) => current + 1);
  }

  async function handleSaveContractStatus() {
    if (!selectedContractId || !contractStatusDirty || contractStatusBusy || contractClosed) return;
    const validationError = validateContractStatusForm(
      contractStatusForm,
      createContractValidationMessages,
    );
    if (validationError) {
      setContractStatusError(validationError);
      return;
    }
    setContractStatusBusy(true);
    setContractStatusError(null);
    try {
      const conditions = parseContractConditionsText(contractStatusForm.conditionsText);
      await updateContractStatus(selectedContractId, {
        status: contractStatusForm.status,
        signed_at: toOptional(contractStatusForm.signedAt)
          ? berlinLocalInputToIso(contractStatusForm.signedAt)
          : null,
        conditions,
      });
      setContractsReloadToken((current) => current + 1);
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      setContractStatusError(
        message.includes("cannot go back to draft or sent")
          ? text.contractRollbackBlocked
          : contractActionErrorMessage(
              error,
              createContractValidationMessages,
              t.common_error,
            ),
      );
    } finally {
      setContractStatusBusy(false);
    }
  }

  async function handleDeleteContract() {
    if (!selectedContractId || !contractDetail || contractDeleteBusy) return;
    setContractDeleteBusy(true);
    setContractStatusError(null);
    try {
      await deleteContract(selectedContractId);
      clearApiCache("/framework-contracts");
      clearApiCache(`/framework-contracts/${selectedContractId}`);
      if (contractDetail.patient_id) {
        clearApiCache(`/patients/${contractDetail.patient_id}/framework-contracts`);
        clearApiCache(`/patients/${contractDetail.patient_id}`);
      }
      setContracts((current) => current.filter((contract) => contract.id !== selectedContractId));
      setContractDeleteConfirmOpen(false);
      setSelectedContractId("");
      setContractDetail(null);
      syncQuery({ contract: null }, { replace: false });
      setContractsReloadToken((current) => current + 1);
    } catch (error) {
      setContractStatusError(
        deleteContractErrorMessage(error, lang === "de" ? "de" : "ru", t.common_error),
      );
      setContractDeleteConfirmOpen(false);
    } finally {
      setContractDeleteBusy(false);
    }
  }

  async function handleSaveQuoteStatus() {
    if (!selectedQuoteId || !quoteStatusDirty || quoteStatusBusy) return;
    setQuoteStatusBusy(true);
    setQuoteStatusError(null);
    try {
      await updateQuoteStatus(selectedQuoteId, {
        status: quoteStatusForm.status,
        notes: toOptional(quoteStatusForm.notes),
      });
      setQuotesReloadToken((current) => current + 1);
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      setQuoteStatusError(
        /has expired|was valid until/.test(message) && quoteDetail
          ? text.quoteExpired(formatDate(quoteDetail.valid_until, locale, t.common_not_set))
          : message || t.common_error,
      );
    } finally {
      setQuoteStatusBusy(false);
    }
  }

  async function handleDeleteQuote() {
    if (!selectedQuoteId || !quoteDetail || quoteDeleteBusy) return;
    setQuoteDeleteBusy(true);
    setQuoteStatusError(null);
    try {
      await deleteQuote(selectedQuoteId);
      clearApiCache("/quotes");
      clearApiCache(`/quotes/${selectedQuoteId}`);
      clearApiCache(`/quotes/${selectedQuoteId}/versions`);
      setQuotes((current) => current.filter((quote) => quote.id !== selectedQuoteId));
      setQuoteDeleteConfirmOpen(false);
      setSelectedQuoteId("");
      setQuoteDetail(null);
      setQuoteVersions([]);
      syncQuery({ quote: null }, { replace: false });
      setQuotesReloadToken((current) => current + 1);
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      if (message.includes("linked invoices")) {
        setQuoteStatusError(text.deleteQuoteLinkedInvoiceError);
      } else if (message.includes("draft, rejected, or expired")) {
        setQuoteStatusError(text.deleteQuoteStatusError);
      } else if (message.includes("replaced earlier quotes")) {
        setQuoteStatusError(text.deleteQuoteReplacedError);
      } else {
        setQuoteStatusError(message || t.common_error);
      }
      setQuoteDeleteConfirmOpen(false);
    } finally {
      setQuoteDeleteBusy(false);
    }
  }

  function openContract(contractId: string) {
    setContractStatusError(null);
    setQuoteStatusError(null);
    setSelectedQuoteId("");
    setSelectedContractId(contractId);
    syncQuery({ contract: contractId, quote: null }, { replace: false });
  }

  function openQuote(quoteId: string) {
    setContractStatusError(null);
    setQuoteStatusError(null);
    setSelectedContractId("");
    setSelectedQuoteId(quoteId);
    syncQuery({ quote: quoteId, contract: null }, { replace: false });
  }

  if (!permissions.canViewPage) {
    return (
      <div className="rounded-3xl border border-amber-200 bg-amber-50 px-6 py-5 text-sm text-amber-800 shadow-sm">
        {text.accessDenied}
      </div>
    );
  }

  return (
    <>
      <div className="space-y-5">
        <PageHeader
          title={text.workspaceTitle}
          actions={
            <>
              {permissions.canManageCatalog ? (
                <Button type="button" variant="outline" className="h-9 rounded-lg px-3.5 max-lg:h-auto max-lg:min-h-10 max-lg:whitespace-normal max-lg:py-1.5 max-lg:text-center max-lg:leading-tight" onClick={openNewAgencyServiceSheet}>
                  <Plus className="size-4" />
                  {text.newCatalogItem}
                </Button>
              ) : null}
              {permissions.canCreateContract ? (
                <Button
                  type="button"
                  variant="outline"
                  className="h-9 rounded-lg px-3.5 max-lg:h-auto max-lg:min-h-10 max-lg:whitespace-normal max-lg:py-1.5 max-lg:text-center max-lg:leading-tight"
                  onClick={() => {
                    setCreateContractError(null);
                    setCreateContractForm(blankContractForm(contractFilters.patientId));
                    setCreateContractOpen(true);
                  }}
                >
                  <FileBadge2 className="size-4" />
                  {text.newContract}
                </Button>
              ) : null}
              {permissions.canCreateQuote ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5 max-lg:h-auto max-lg:min-h-10 max-lg:whitespace-normal max-lg:py-1.5 max-lg:text-center max-lg:leading-tight"
                  onClick={() => {
                    setCreateQuoteError(null);
                    setCreateQuoteForm(blankQuoteForm(quoteFilters.orderId));
                    setCreateQuoteOpen(true);
                  }}
                >
                  <Plus className="size-4" />
                  {text.newQuote}
                </Button>
              ) : null}
            </>
          }
        />

        {optionsError ? <ShellBanner tone="error">{optionsError}</ShellBanner> : null}

        <section>
          {agencyServicesError ? (
            <div className="mb-3">
              <ShellBanner tone="error">{agencyServicesError}</ShellBanner>
            </div>
          ) : null}

          <DataTableSurface
            rows={agencyServicesPagination.pagedRows}
            columns={agencyServiceColumns}
            rowId={(row) => row.id}
            defaultDensity="compact"
            mobilePrimaryColumnId="service_name"
            mobileDetailColumnIds={["unit_price", "unit_label", "vat_rate", "is_active", "description", "updated_at"]}
            dictionary={t as unknown as Record<string, string>}
            loading={agencyServicesLoading}
            activeRowId={agencyServiceForm.id || null}
            onRowClick={permissions.canManageCatalog ? handleEditAgencyService : undefined}
            toolbarStart={
              <>
                <h2 className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={BookOpen}>{text.agencyServiceTitle}</SectionHeading>
                </h2>
                <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
                <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[220px] sm:max-w-sm">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    type="search"
                    aria-label={text.agencyServiceSearchPlaceholder}
                    value={agencyServiceFilters.search}
                    data-readonly="exempt"
                    onChange={(event) =>
                      setAgencyServiceFilters((current) => ({
                        ...current,
                        search: event.target.value,
                      }))
                    }
                    className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                    placeholder={text.agencyServiceSearchPlaceholder}
                  />
                </div>
                </ToolbarField>
                <ToolbarField label={t.users_status} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  value={agencyServiceFilters.activeOnly || "__all__"}
                  onChange={(event) =>
                    setAgencyServiceFilters((current) => ({
                      ...current,
                      activeOnly:
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "",
                    }))
                  }
                  className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                >
                  <option value="true">{text.activeOnly}</option>
                  <option value="__all__">{text.allStatuses}</option>
                  <option value="false">{text.inactiveOnly}</option>
                </NativeComboboxSelect>
                </ToolbarField>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() => setAgencyServiceFilters(DEFAULT_AGENCY_SERVICE_FILTERS)}
                >
                  <X className="size-3.5" />
                  {t.access_reset}
                </Button>
              </>
            }
            toolbarAfter={
              <ContractsPager
                pageIndex={agencyServicesPagination.pageIndex}
                totalPages={agencyServicesPagination.totalPages}
                totalRows={agencyServicesPagination.totalRows}
                onPageChange={agencyServicesPagination.onPageChange}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
              />
            }
            emptyState={
              <EmptyState
                title={text.noCatalogItems}
                description={text.noCatalogItemsDescription}
                action={
                  permissions.canManageCatalog ? (
                    <Button type="button" className="h-9 rounded-lg px-3.5" onClick={openNewAgencyServiceSheet}>
                      <Plus className="size-4" />
                      {text.createCatalogItem}
                    </Button>
                  ) : null
                }
              />
            }
          />
        </section>

        <div className="space-y-4">
            <section>
              {contractsError ? (
                <div className="mb-3">
                  <ShellBanner tone="error">{contractsError}</ShellBanner>
                </div>
              ) : null}

              <DataTableSurface
                rows={contractsPagination.pagedRows}
                columns={contractTableColumns}
                rowId={(row) => row.id}
                defaultDensity="compact"
                mobilePrimaryColumnId="contract_number"
                mobileDetailColumnIds={["patient_name", "status", "signed_at", "terminated_at", "updated_at"]}
                dictionary={t as unknown as Record<string, string>}
                loading={contractsLoading}
                activeRowId={selectedContractId || null}
                onRowClick={(row) => openContract(row.id)}
                toolbarStart={
                  <>
                    <h2 className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                      <SectionHeading icon={Files}>{text.contractsTab}</SectionHeading>
                    </h2>
                    <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
                    <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[220px] sm:max-w-sm">
                    <div className="relative">
                      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                      <Input
                        type="search"
                        aria-label={`${text.contractsTab} ${t.common_search}`}
                        value={contractFilters.search}
                        data-readonly="exempt"
                        onChange={(event) =>
                          setContractFilters((current) => ({ ...current, search: event.target.value }))
                        }
                        className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                        placeholder={t.common_search}
                      />
                    </div>
                    </ToolbarField>
                    <ToolbarField label={t.contracts_patient} className="w-full sm:w-auto">
                    <NativeComboboxSelect
                      value={contractFilters.patientId || "__all__"}
                      onChange={(event) => {
                        const patientId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                        setContractFilters((current) => ({ ...current, patientId }));
                        syncQuery({ patient: patientId || null });
                      }}
                      className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[240px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                    >
                      <option value="__all__">
                        {t.revenue_filter_all_patients}
                      </option>
                      {patients.map((patient) => (
                        <option key={patient.id} value={patient.id}>
                          {patientOptionLabel(patient)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    </ToolbarField>
                    <ToolbarField label={t.users_status} className="w-full sm:w-auto">
                    <NativeComboboxSelect
                      value={contractFilters.status || "__all__"}
                      onChange={(event) =>
                        setContractFilters((current) => ({
                          ...current,
                          status:
                            event.target.value && event.target.value !== "__all__"
                              ? event.target.value
                              : "",
                        }))
                      }
                      className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[170px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                    >
                      <option value="__all__">{t.providers_all}</option>
                      {CONTRACT_STATUSES.map((status) => (
                        <option key={status} value={status}>
                          {contractStatusLabel(status)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    </ToolbarField>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                      onClick={() => {
                        setContractFilters({
                          ...DEFAULT_CONTRACT_FILTERS,
                          patientId: searchParams.get("patient") ?? "",
                        });
                      }}
                    >
                      <X className="size-3.5" />
                      {t.access_reset}
                    </Button>
                  </>
                }
                toolbarAfter={
                  <ContractsPager
                    pageIndex={contractsPagination.pageIndex}
                    totalPages={contractsPagination.totalPages}
                    totalRows={contractsPagination.totalRows}
                    onPageChange={contractsPagination.onPageChange}
                    previousLabel={t.pagination_previous}
                    nextLabel={t.pagination_next}
                  />
                }
                emptyState={
                  <EmptyState
                    title={t.common_not_set}
                    description={t.contracts_subtitle}
                    action={
                      permissions.canCreateContract ? (
                        <Button
                          type="button"
                          className="h-9 rounded-lg px-3.5"
                          onClick={() => {
                            setCreateContractError(null);
                            setCreateContractForm(blankContractForm(contractFilters.patientId));
                            setCreateContractOpen(true);
                          }}
                        >
                          <Plus className="size-4" />
                          {text.createContract}
                        </Button>
                      ) : null
                    }
                  />
                  }
                />
            </section>
          
            <section>
              {quotesError ? (
                <div className="mb-3">
                  <ShellBanner tone="error">{quotesError}</ShellBanner>
                </div>
              ) : null}

              <DataTableSurface
                rows={quotesPagination.pagedRows}
                columns={quoteTableColumns}
                rowId={(row) => row.id}
                defaultDensity="compact"
                mobilePrimaryColumnId="quote_number"
                mobileDetailColumnIds={["patient_name", "order_number", "status", "total_gross", "paid_amount", "valid_until", "updated_at"]}
                dictionary={t as unknown as Record<string, string>}
                loading={quotesLoading}
                activeRowId={selectedQuoteId || null}
                onRowClick={(row) => openQuote(row.id)}
                toolbarStart={
                  <>
                  <h2 className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                    <SectionHeading icon={FileText}>{text.quotesTab}</SectionHeading>
                  </h2>
                  <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
                  <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[220px] sm:max-w-sm">
                  <div className="relative">
                    <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <Input
                      type="search"
                      aria-label={`${text.quotesTab} ${t.common_search}`}
                      value={quoteFilters.search}
                      data-readonly="exempt"
                      onChange={(event) =>
                        setQuoteFilters((current) => ({ ...current, search: event.target.value }))
                      }
                      className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                      placeholder={t.common_search}
                    />
                  </div>
                  </ToolbarField>
                  <ToolbarField label={t.contracts_patient} className="w-full sm:w-auto">
                  <NativeComboboxSelect
                    value={quoteFilters.patientId || "__all__"}
                    onChange={(event) => {
                      const patientId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                      setQuoteFilters((current) => ({
                        ...current,
                        patientId,
                        orderId:
                          patientId &&
                          current.orderId &&
                          orders.some((order) => order.id === current.orderId && order.patient_id === patientId)
                            ? current.orderId
                            : patientId
                              ? ""
                              : current.orderId,
                      }));
                      syncQuery({ patient: patientId || null, order: null });
                    }}
                    className={cn(selectClassName, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-[260px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                  >
                    <option value="__all__">
                      {t.revenue_filter_all_patients}
                    </option>
                    {patients.map((patient) => (
                      <option key={patient.id} value={patient.id}>
                        {patientOptionLabel(patient)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                  </ToolbarField>
                  <ToolbarField label={t.orders_title} className="w-full sm:w-auto">
                  <NativeComboboxSelect
                    value={quoteFilters.orderId || "__all__"}
                    onChange={(event) => {
                      const orderId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                      setQuoteFilters((current) => ({ ...current, orderId }));
                      syncQuery({ order: orderId || null });
                    }}
                    className={cn(selectClassName, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-[260px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                  >
                    <option value="__all__">
                      {t.revenue_filter_all_orders}
                    </option>
                    {filteredOrderOptions.map((order) => (
                      <option key={order.id} value={order.id}>
                        {orderOptionLabel(order)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                  </ToolbarField>
                  <ToolbarField label={t.users_status} className="w-full sm:w-auto">
                  <NativeComboboxSelect
                    value={quoteFilters.status || "__all__"}
                    onChange={(event) =>
                      setQuoteFilters((current) => ({
                        ...current,
                        status:
                          event.target.value && event.target.value !== "__all__"
                            ? event.target.value
                            : "",
                      }))
                    }
                    className={cn(selectClassName, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                  >
                    <option value="__all__">{t.providers_all}</option>
                    {QUOTE_FILTER_STATUSES.map((status) => (
                      <option key={status} value={status}>
                        {quoteStatusLabel(status)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                  </ToolbarField>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    onClick={() => {
                      setQuoteFilters({
                        ...DEFAULT_QUOTE_FILTERS,
                        patientId: searchParams.get("patient") ?? "",
                        orderId: searchParams.get("order") ?? "",
                      });
                    }}
                  >
                    <X className="size-3.5" />
                    {t.access_reset}
                  </Button>
                  </>
                }
                toolbarAfter={
                  <ContractsPager
                    pageIndex={quotesPagination.pageIndex}
                    totalPages={quotesPagination.totalPages}
                    totalRows={quotesPagination.totalRows}
                    onPageChange={quotesPagination.onPageChange}
                    previousLabel={t.pagination_previous}
                    nextLabel={t.pagination_next}
                  />
                }
                emptyState={
                  <EmptyState
                    title={t.common_not_set}
                    description={t.contracts_subtitle}
                    action={
                      permissions.canCreateQuote ? (
                        <Button
                          type="button"
                          className="h-9 rounded-lg px-3.5"
                          onClick={() => {
                            setCreateQuoteError(null);
                            setCreateQuoteForm(blankQuoteForm(quoteFilters.orderId));
                            setCreateQuoteOpen(true);
                          }}
                        >
                          <Plus className="size-4" />
                          {text.createQuote}
                        </Button>
                      ) : null
                    }
                  />
                }
              />
            </section>
        </div>
      </div>

      <Sheet dirty={agencyServiceForm.id ? agencyServiceDirty : undefined} requireChanges={Boolean(agencyServiceForm.id)} open={agencyServiceSheetOpen} onOpenChange={(open) => (!open ? closeAgencyServiceSheet() : setAgencyServiceSheetOpen(true))}>
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
          <form className="flex h-full flex-col" onSubmit={handleSaveAgencyService}>
            <AdminSheetScaffold
              icon={BookOpen}
              title={agencyServiceForm.id ? text.editCatalogItem : text.newCatalogItem}
              description={text.catalogHelp}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  error={agencyServiceFormError}
                  submitLabel={agencyServiceForm.id ? text.saveCatalogItem : text.createCatalogItem}
                  submitting={agencyServiceBusy}
                  onCancel={closeAgencyServiceSheet}
                />
              }
            >
              <div className="space-y-4 rounded-xl">
                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ClipboardList}>{text.basicData}</SectionHeading></h2>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <Field label={text.serviceName} className="sm:col-span-2">
                      <Input
                        required
                        className={shellInputClassName}
                        value={agencyServiceForm.serviceName}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, serviceName: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={lang === "de" ? "Name für die russische Oberfläche" : "Название в русском интерфейсе"} className="sm:col-span-2">
                      <Input
                        className={shellInputClassName}
                        maxLength={160}
                        value={agencyServiceForm.nameRu ?? ""}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, nameRu: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={lang === "de" ? "Beschreibung für die russische Oberfläche" : "Описание в русском интерфейсе"} className="sm:col-span-2">
                      <textarea
                        className={textareaClassName}
                        maxLength={4000}
                        rows={2}
                        value={agencyServiceForm.descriptionRu ?? ""}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, descriptionRu: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={text.unitLabel}>
                      <Input
                        className={shellInputClassName}
                        value={agencyServiceForm.unitLabel}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, unitLabel: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={text.currency}>
                      <Input
                        className={shellInputClassName}
                        value={agencyServiceForm.currency}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, currency: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                </section>

                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Tags}>{text.pricing}</SectionHeading></h2>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <Field label={text.unitPrice}>
                      <MoneyInput
                        required
                        allowZero
                        className={shellInputClassName}
                        value={agencyServiceForm.unitPrice}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, unitPrice: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={text.vatPercent}>
                      <Input
                        type="number"
                        step="0.01"
                        min="0"
                        max="100"
                        className={shellInputClassName}
                        value={agencyServiceForm.vatRate}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, vatRate: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                </section>

                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={CalendarRange}>{text.validityPeriod}</SectionHeading></h2>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <Field label={t.providers_service_valid_from}>
                      <Input
                        required
                        type="date"
                        className={shellInputClassName}
                        value={agencyServiceForm.validFrom}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, validFrom: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={t.providers_service_valid_to}>
                      <Input
                        type="date"
                        className={shellInputClassName}
                        value={agencyServiceForm.validTo}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, validTo: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                </section>

                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={NotebookText}>{text.descriptionStatus}</SectionHeading></h2>
                  <div className="mt-5 space-y-4">
                    <ServiceDescriptionEditor
                      items={serviceDescriptionItems(agencyServiceForm.descriptionItems, agencyServiceForm.description)}
                      onChange={(descriptionItems) => setAgencyServiceForm((current) => ({
                        ...current, descriptionItems, description: serviceDescriptionText(descriptionItems),
                      }))}
                      lang={lang}
                      disabled={agencyServiceBusy}
                    />
                    <label
                      className={cn(
                        "flex items-center gap-3 rounded-lg px-3 py-2 text-sm text-foreground",
                        tokens.surface.mutedCard,
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={agencyServiceForm.isActive}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({ ...current, isActive: event.target.checked }))
                        }
                        className={checkboxClass}
                      />
                      {text.itemIsActive}
                    </label>
                    <label
                      className={cn(
                        "flex items-center gap-3 rounded-lg px-3 py-2 text-sm text-foreground",
                        tokens.surface.mutedCard,
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={agencyServiceForm.dueInFullOnTermination}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            dueInFullOnTermination: event.target.checked,
                          }))
                        }
                        className={checkboxClass}
                      />
                      {lang === "de"
                        ? "Bei Kündigung voll fällig (Pauschale)"
                        : "При расторжении оплачивается полностью (паушал)"}
                    </label>
                  </div>
                </section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet open={createContractOpen} onOpenChange={setCreateContractOpen}>
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
          <form className="flex h-full flex-col" onSubmit={handleCreateContract}>
            <AdminSheetScaffold
              icon={FileSignature}
              title={text.newContract}
              description={text.createContractDescription}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  error={createContractError}
                  submitLabel={text.createContract}
                  submitting={createContractBusy}
                  onCancel={() => setCreateContractOpen(false)}
                />
              }
            >
              <div className="space-y-4 rounded-xl">
                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ContactRound}>{text.contractPatientStatus}</SectionHeading></h2>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <Field label={t.contracts_patient} required>
                      <NativeComboboxSelect
                        aria-invalid={Boolean(createContractError && !createContractForm.patientId)}
                        value={createContractForm.patientId || "__empty__"}
                        onChange={(event) =>
                          setCreateContractForm((current) => ({
                            ...current,
                            patientId:
                              event.target.value && event.target.value !== "__empty__"
                                ? event.target.value
                                : "",
                          }))
                        }
                        className={selectClassName}
                      >
                        <option value="__empty__">{text.selectPatient}</option>
                        {patients.map((patient) => (
                          <option key={patient.id} value={patient.id}>
                            {patientOptionLabel(patient)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={t.users_status}>
                      <NativeComboboxSelect
                        value={createContractForm.status}
                        onChange={(event) =>
                          setCreateContractForm((current) => ({
                            ...current,
                            status: event.target.value as ContractStatus,
                          }))
                        }
                        className={selectClassName}
                      >
                        {CONTRACT_CREATE_STATUSES.map((status) => (
                          <option key={status} value={status}>
                            {contractStatusLabel(status)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                      {/* Owner decision 2026-10-11: "signed" only with a signed document. */}
                      <span className="text-[11px] leading-4 text-muted-foreground">
                        {lang === "de"
                          ? "Unterschrieben wird der Vertrag über sein Dokument: elektronische Unterschrift oder „Auf Papier unterschrieben“ mit Scan."
                          : "Подписанным договор становится через свой документ: электронная подпись или «Подписано на бумаге» со сканом."}
                      </span>
                    </Field>
                  </div>
                </section>

                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={CalendarDays}>{text.contractDates}</SectionHeading></h2>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <Field label={t.contracts_valid_from} required>
                      <Input
                        id="create-contract-valid-from"
                        type="date"
                        required
                        className={shellInputClassName}
                        value={createContractForm.validFrom}
                        onChange={(event) =>
                          setCreateContractForm((current) => ({ ...current, validFrom: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={t.contracts_signed_at}>
                      <Input
                        type="datetime-local"
                        className={shellInputClassName}
                        value={createContractForm.signedAt}
                        onChange={(event) =>
                          setCreateContractForm((current) => ({ ...current, signedAt: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                </section>

                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ListChecks}>{text.contractConditions}</SectionHeading></h2>
                  <div className="mt-5">
                    <Field label={t.contracts_notes}>
                      <textarea
                        className={textareaClassName}
                        value={createContractForm.conditionsText}
                        onChange={(event) =>
                          setCreateContractForm((current) => ({
                            ...current,
                            conditionsText: event.target.value,
                          }))
                        }
                        placeholder={t.uiText.contracts_conditions_placeholder}
                      />
                    </Field>
                  </div>
                </section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet open={createQuoteOpen} onOpenChange={setCreateQuoteOpen}>
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
          <form className="flex h-full flex-col" onSubmit={handleCreateQuote}>
            <AdminSheetScaffold
              icon={FilePlus2}
              title={text.newQuote}
              description={text.createQuoteDescription}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  error={createQuoteError}
                  submitLabel={text.createQuote}
                  submitting={createQuoteBusy}
                  submitDisabled={!createQuoteForm.orderId}
                  onCancel={() => setCreateQuoteOpen(false)}
                />
              }
            >
              <div className="space-y-4 rounded-xl">
                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ClipboardCheck}>{text.quoteOrderSection}</SectionHeading></h2>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <Field label={lang === "de" ? "Auftrag" : "Заказ"} className="sm:col-span-2">
                      <NativeComboboxSelect
                        aria-label={lang === "de" ? "Auftrag" : "Заказ"}
                        value={createQuoteForm.orderId || "__empty__"}
                        onChange={(event) =>
                          setCreateQuoteForm((current) => ({
                            ...current,
                            orderId:
                              event.target.value && event.target.value !== "__empty__"
                                ? event.target.value
                                : "",
                          }))
                        }
                        disabled={optionsLoading}
                        className={selectClassName}
                      >
                        <option value="__empty__">
                          {optionsLoading ? text.loadingOrders : text.selectOrder}
                        </option>
                        {filteredOrderOptions.map((order) => (
                          <option key={order.id} value={order.id}>
                            {orderOptionLabel(order)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={lang === "de" ? "Auftragsnummer · Patient · Summe" : "Номер заказа · пациент · сумма"}>
                      <Input
                        readOnly
                        className={cn(shellInputClassName, !selectedCreateOrder && "text-muted-foreground")}
                        value={
                          selectedCreateOrder
                            ? `${selectedCreateOrder.order_number} - ${selectedCreateOrder.patient_pid} - ${formatCurrency(selectedCreateOrder.total_estimated, selectedCreateOrder.currency)}`
                            : text.chooseOrder
                        }
                      />
                    </Field>
                    <Field label={t.providers_service_valid_to}>
                      <Input
                        type="date"
                        className={shellInputClassName}
                        value={createQuoteForm.validUntil}
                        onChange={(event) =>
                          setCreateQuoteForm((current) => ({ ...current, validUntil: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                </section>

                <section className="rounded-lg border border-border/70 bg-card p-5">
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={StickyNote}>{text.quoteNotesSection}</SectionHeading></h2>
                  <div className="mt-5">
                    {/* Printed on the cost estimate and copied into its
                        invoices (QA D-62). */}
                    <Field label={t.finance_quote_printed_notes}>
                      <textarea
                        className={textareaClassName}
                        value={createQuoteForm.notes}
                        onChange={(event) =>
                          setCreateQuoteForm((current) => ({ ...current, notes: event.target.value }))
                        }
                        placeholder={t.patients_notes}
                      />
                    </Field>
                  </div>
                  <div className="mt-5">
                    {/* Staff only: never printed, never copied into the
                        invoices (owner 2026-10-12). */}
                    <Field label={t.finance_internal_note}>
                      <textarea
                        className={textareaClassName}
                        value={createQuoteForm.internalNote}
                        maxLength={INTERNAL_NOTE_MAX_LENGTH}
                        onChange={(event) =>
                          setCreateQuoteForm((current) => ({ ...current, internalNote: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                </section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet
        dirty={contractStatusDirty && !contractClosed && permissions.canManageContract}
        open={Boolean(selectedContractId)}
        onOpenChange={(open) => {
          if (!open) {
            setSelectedContractId("");
            setContractDetail(null);
            setContractDetailError(null);
            setContractStatusError(null);
            syncQuery({ contract: null }, { replace: false });
          }
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-3xl">
          <AdminSheetScaffold
            icon={ScrollText}
            title={contractDetail ? `${contractDetail.contract_number} / ${contractDetail.patient_name}` : t.contracts_framework}
            description={text.contractSheetDescription}
          >
            <div className="space-y-4 rounded-xl">
              {contractDetailLoading ? (
                <LoadingState label={t.common_loading} />
              ) : contractDetailError ? (
                <ShellBanner tone="error">{contractDetailError}</ShellBanner>
              ) : !contractDetail ? (
                <EmptyState title={t.common_not_set} description={t.contracts_subtitle} />
              ) : (
                <>
                  <section className={detailCardClassName}>
                    <div className="flex items-start justify-between gap-4">
                      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ClipboardCheck}>{text.basicData}</SectionHeading></h2>
                      <Badge variant="outline" className={cn("rounded-full", contractStatusClassName(contractDetail.status))}>
                        {contractStatusLabel(contractDetail.status)}
                      </Badge>
                    </div>
                    <div className="space-y-5">
                      <div className="grid gap-x-8 gap-y-1 md:grid-cols-2">
                        <ContractSummaryLine
                          label={contractDetail.lead_id && !contractDetail.patient_id ? t.activity_entity_lead : t.contracts_patient}
                          value={subjectReference(contractDetail) || t.common_not_set}
                        />
                        <ContractSummaryLine
                          label={t.patients_created}
                          value={formatDateTime(contractDetail.created_at, locale, t.common_not_set)}
                        />
                        <ContractSummaryLine
                          label={text.updatedAt}
                          value={formatDateTime(contractDetail.updated_at, locale, t.common_not_set)}
                        />
                        <ContractSummaryLine
                          label={t.contracts_valid_from}
                          value={formatDate(contractDetail.valid_from, locale, t.common_not_set)}
                        />
                        <ContractSummaryLine
                          label={t.contracts_signed_at}
                          value={formatDateTime(contractDetail.signed_at, locale, t.common_not_set)}
                        />
                      </div>
                      <ContractTerminationNote contract={contractDetail} lang={lang} />
                      <div className="space-y-2.5">
                        <h2 className={tokens.text.sectionTitle}><SectionHeading icon={NotebookPen}>{t.contracts_notes}</SectionHeading></h2>
                        <pre className="rounded-xl border border-border bg-background/60 p-4 font-mono text-xs leading-relaxed text-muted-foreground whitespace-pre-wrap break-words">
                          {contractConditionsText(contractDetail.conditions) || t.common_not_set}
                        </pre>
                      </div>
                    </div>
                  </section>

                  {showContractLinks ? (
                    <section className={detailCardClassName}>
                      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Link2}>{text.linkedData}</SectionHeading></h2>
                      <LinkedRecordLinks records={contractLinks} />
                      <div><DocumentSignatureAction scope={{ patientId: contractDetail.patient_id, leadId: contractDetail.patient_id ? undefined : contractDetail.lead_id }} title={contractDetail.contract_number} /></div>
                    </section>
                  ) : null}

                  <section className={detailCardClassName}>
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ListTodo}>{t.contracts_status}</SectionHeading></h2>
                    <div className="space-y-4">
                      {contractStatusError && !contractClosed ? <ShellBanner tone="error">{contractStatusError}</ShellBanner> : null}
                      <div className="grid gap-4 sm:grid-cols-2">
                        <Field label={t.users_status}>
                          <NativeComboboxSelect
                            value={contractStatusForm.status}
                            disabled={contractClosed || !permissions.canManageContract}
                            onChange={(event) =>
                              setContractStatusForm((current) => ({
                                ...current,
                                status: event.target.value as ContractStatus,
                              }))
                            }
                            className={selectClassName}
                          >
                            {(contractClosed
                              ? [contractDetail.status as ContractStatus]
                              : CONTRACT_MANUAL_STATUSES
                            ).map((status) => (
                              <option key={status} value={status}>
                                {contractStatusLabel(status)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={t.contracts_signed_at}>
                          <Input
                            type="datetime-local"
                            className={shellInputClassName}
                            disabled={contractClosed || !permissions.canManageContract}
                            value={contractStatusForm.signedAt}
                            onChange={(event) =>
                              setContractStatusForm((current) => ({ ...current, signedAt: event.target.value }))
                            }
                          />
                        </Field>
                        <Field label={t.contracts_notes} className="sm:col-span-2">
                          <textarea
                            className={textareaClassName}
                            disabled={contractClosed || !permissions.canManageContract}
                            value={contractStatusForm.conditionsText}
                            onChange={(event) =>
                              setContractStatusForm((current) => ({
                                ...current,
                                conditionsText: event.target.value,
                              }))
                            }
                          />
                        </Field>
                      </div>
                      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                        {permissions.canDeleteContract && canDeleteContractStatus(contractDetail) ? (
                          <Button
                            type="button"
                            variant="destructive"
                            data-testid="delete-framework-contract-btn"
                            className="h-9 rounded-lg px-3.5"
                            disabled={contractDeleteBusy || contractStatusBusy}
                            onClick={() => setContractDeleteConfirmOpen(true)}
                          >
                            {contractDeleteBusy ? (
                              <LoaderCircle className="size-4 animate-spin" />
                            ) : (
                              <Trash2 className="size-4" />
                            )}
                            {text.deleteContract}
                          </Button>
                        ) : (
                          <span />
                        )}
                        <div className="flex flex-wrap justify-end gap-2">
                          {permissions.canTerminateContract && canTerminateContractStatus(contractDetail.status) ? (
                            <Button
                              type="button"
                              variant="outline"
                              className="h-9 rounded-lg px-3.5 text-destructive hover:text-destructive"
                              disabled={contractStatusBusy || contractDeleteBusy}
                              onClick={() => setTerminateContractTarget(contractDetail)}
                            >
                              {lang === "de" ? "Vertrag kündigen" : "Расторгнуть договор"}
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            className="h-9 rounded-lg px-3.5"
                            onClick={() => void handleSaveContractStatus()}
                            disabled={contractStatusBusy || contractDeleteBusy || contractClosed || !permissions.canManageContract || !contractStatusDirty}
                          >
                            {contractStatusBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                            {text.saveContract}
                          </Button>
                        </div>
                      </div>
                    </div>
                  </section>
                </>
              )}
            </div>
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>

      <Sheet
        dirty={quoteStatusDirty || quoteInternalNoteDirty}
        open={Boolean(selectedQuoteId)}
        onOpenChange={(open) => {
          if (!open) {
            setSelectedQuoteId("");
            setQuoteDetail(null);
            setQuoteDetailError(null);
            setQuoteStatusError(null);
            setAcceptedQuoteKeptId("");
            syncQuery({ quote: null }, { replace: false });
          }
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-3xl">
          <AdminSheetScaffold
            icon={FileText}
            title={quoteDetail ? `${quoteDetail.quote_number} / ${quoteDetail.patient_name}` : text.quotesTab}
            description={text.quoteSheetDescription}
          >
            <div className="space-y-4 rounded-xl">
              {acceptedQuoteKeptId && acceptedQuoteKeptId === selectedQuoteId ? (
                <ShellBanner tone="warning" data-testid="quote-accepted-kept-notice">
                  {t.revenue_contracts_new_quote_accepted_kept}
                </ShellBanner>
              ) : null}
              {quoteDetailLoading ? (
                <LoadingState label={t.common_loading} />
              ) : quoteDetailError ? (
                <ShellBanner tone="error">{quoteDetailError}</ShellBanner>
              ) : !quoteDetail ? (
                <EmptyState title={t.common_not_set} description={t.contracts_subtitle} />
              ) : (
                <>
                  <section className={detailCardClassName}>
                    <div className="flex items-start justify-between gap-4">
                      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ReceiptText}>{text.basicData}</SectionHeading></h2>
                      <Badge variant="outline" className={cn("rounded-full", quoteStatusClassName(quoteDetail.status))}>
                        {quoteStatusLabel(quoteDetail.status)}
                      </Badge>
                    </div>
                    <div className="space-y-5">
                      <div className="grid gap-x-8 gap-y-1 md:grid-cols-2">
                        <ContractSummaryLine
                          label={quoteDetail.lead_id && !quoteDetail.patient_id ? t.activity_entity_lead : t.contracts_patient}
                          value={subjectReference(quoteDetail) || t.common_not_set}
                        />
                        <ContractSummaryLine label={t.orders_title} value={quoteDetail.order_number} />
                        <ContractSummaryLine
                          label={t.providers_service_valid_to}
                          value={formatDate(quoteDetail.valid_until, locale, t.common_not_set)}
                        />
                        <ContractSummaryLine
                          label={t.invoices_paid_at}
                          value={formatDate(quoteDetail.paid_at, locale, t.common_not_set)}
                        />
                        <ContractSummaryLine label={t.invoices_subtotal} value={<span className="money">{formatCurrency(quoteDetail.total_net, quoteDetail.currency)}</span>} />
                        <ContractSummaryLine label={text.vatTotal} value={<span className="money">{formatCurrency(quoteDetail.total_vat, quoteDetail.currency)}</span>} />
                        <ContractSummaryLine label={text.grossTotal} value={<span className="money">{formatCurrency(quoteDetail.total_gross, quoteDetail.currency)}</span>} />
                        <ContractSummaryLine label={t.invoices_paid} value={<span className="money">{formatCurrency(quoteDetail.paid_amount, quoteDetail.currency)}</span>} />
                        <ContractSummaryLine
                          label={text.snapshotVersion}
                          value={
                            quoteDetail.current_version_number
                              ? `${quoteDetail.current_version_number} / ${quoteDetail.version_count ?? quoteDetail.current_version_number}`
                              : "0"
                          }
                        />
                      </div>
                      <div className="space-y-2.5">
                        <h2 className={tokens.text.sectionTitle}><SectionHeading icon={MessageSquare}>{t.finance_quote_printed_notes}</SectionHeading></h2>
                        <div className="rounded-xl border border-border bg-background/60 p-4 text-sm leading-snug text-muted-foreground">
                          {quoteDetail.notes || t.common_not_set}
                        </div>
                      </div>
                      {/* Staff only, not part of the cost estimate: editable in
                          every status and without a new quote version. */}
                      <InternalNoteEditor
                        value={quoteDetail.internal_note}
                        canEdit={permissions.canManageQuote}
                        onDirtyChange={setQuoteInternalNoteDirty}
                        testId="quote-internal-note"
                        onSave={async (note) => {
                          await updateQuoteInternalNote(quoteDetail.id, note);
                          setQuotesReloadToken((current) => current + 1);
                        }}
                      />
                    </div>
                  </section>

                  <section className={detailCardClassName}>
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Link2}>{text.linkedData}</SectionHeading></h2>
                    <LinkedRecordLinks records={[
                      ...subjectLinks(quoteDetail),
                      { label: text.order, detail: quoteDetail.order_number, href: `/orders?order=${quoteDetail.order_id}${quotePatientFilter}`, icon: ClipboardList },
                      { label: text.invoices, href: `/invoices?quote=${quoteDetail.id}&order=${quoteDetail.order_id}${quotePatientFilter}`, icon: ReceiptText },
                      { label: text.documents, href: `/documents?order=${quoteDetail.order_id}${quotePatientFilter}`, icon: FolderOpen },
                    ]} />
                  </section>

                  <section className={detailCardClassName}>
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Route}>{text.quoteLifecycle}</SectionHeading></h2>
                    <div className="space-y-4">
                      {quoteStatusError ? <ShellBanner tone="error">{quoteStatusError}</ShellBanner> : null}
                      {quoteSuperseded ? (
                        <ShellBanner tone="warning">
                          {text.supersededBy(quoteDetail.superseded_by_quote_number || t.common_not_set)}
                        </ShellBanner>
                      ) : null}
                      {!quoteSuperseded
                      && (quoteDetail.status === "expired"
                        || (quoteDetail.status !== "accepted"
                          && quoteDetail.status !== "rejected"
                          && quoteValidityPassed(quoteDetail.valid_until, appDateKey()))) ? (
                        <ShellBanner tone="warning">
                          {text.quoteExpired(formatDate(quoteDetail.valid_until, locale, t.common_not_set))}
                        </ShellBanner>
                      ) : null}
                      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        <Field label={t.users_status}>
                          <NativeComboboxSelect
                            value={quoteStatusForm.status}
                            disabled={quoteSuperseded || !permissions.canManageQuote}
                            onChange={(event) =>
                              setQuoteStatusForm((current) => ({
                                ...current,
                                status: event.target.value as QuoteStatus,
                              }))
                            }
                            className={selectClassName}
                          >
                            {quoteSuperseded ? (
                              <option value={quoteDetail.status}>{quoteStatusLabel(quoteDetail.status)}</option>
                            ) : null}
                            {selectableQuoteStatuses(
                              quoteDetail.status,
                              quoteDetail.valid_until,
                              appDateKey(),
                            ).map((status) => (
                              <option key={status} value={status}>
                                {quoteStatusLabel(status)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={t.invoices_paid}>
                          <Input
                            type="text"
                            className={shellInputClassName}
                            value={formatCurrency(quoteDetail.paid_amount, quoteDetail.currency)}
                            readOnly
                          />
                        </Field>
                        <Field label={t.invoices_paid_at}>
                          <Input
                            type="text"
                            className={shellInputClassName}
                            value={formatDate(quoteDetail.paid_at, locale, t.common_not_set)}
                            readOnly
                          />
                        </Field>
                        <Field label={t.finance_quote_printed_notes} className="sm:col-span-2 lg:col-span-3">
                          <textarea
                            className={textareaClassName}
                            value={quoteStatusForm.notes}
                            readOnly={quoteSuperseded || !permissions.canManageQuote}
                            onChange={(event) =>
                              setQuoteStatusForm((current) => ({ ...current, notes: event.target.value }))
                            }
                          />
                        </Field>
                      </div>
                      <div className="flex flex-wrap items-center justify-between gap-2 pt-1 pb-[max(0.25rem,var(--safe-area-bottom))]">
                        {(["draft", "rejected", "expired"] as string[]).includes(quoteDetail.status)
                        && !quoteDetail.superseded_quotes?.length ? (
                          <Button
                            type="button"
                            variant="destructive"
                            className="min-h-9 rounded-lg px-3.5 pointer-coarse:min-h-11"
                            onClick={() => setQuoteDeleteConfirmOpen(true)}
                            disabled={quoteDeleteBusy || !permissions.canManageQuote}
                          >
                            {quoteDeleteBusy ? <LoaderCircle className="size-4 animate-spin" /> : <Trash2 className="size-4" />}
                            {text.deleteQuote}
                          </Button>
                        ) : <span />}
                        <Button
                          type="button"
                          className="min-h-9 rounded-lg px-3.5 pointer-coarse:min-h-11"
                          onClick={() => void handleSaveQuoteStatus()}
                          disabled={quoteStatusBusy || !permissions.canManageQuote || !quoteStatusDirty || quoteSuperseded}
                        >
                          {quoteStatusBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                          {text.saveQuote}
                        </Button>
                      </div>
                    </div>
                  </section>

                  <section className={detailCardClassName}>
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ListOrdered}>{text.lineItems}</SectionHeading></h2>
                    <div>
                      <DataTableSurface
                        rows={quoteLineItemRows}
                        columns={quoteLineItemColumns}
                        rowId={(row) => row.id}
                        defaultDensity="compact"
                        mobilePrimaryColumnId="description"
                        mobileDetailColumnIds={[
                          "quantity",
                          "unit_price",
                          "discount_percent",
                          "vat_rate",
                          "line_net",
                          "line_vat",
                          "line_gross",
                          "passthrough",
                          "notes",
                        ]}
                        dictionary={t as unknown as Record<string, string>}
                        rowAccent={(row) => (row.is_cost_passthrough ? "bg-amber-500" : null)}
                        emptyState={<EmptyState title={text.noLineItems} description={text.noLineItemsDescription} />}
                      />
                    </div>
                  </section>

                  <section className={detailCardClassName}>
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={History}>{text.versionHistory}</SectionHeading></h2>
                    <div className="space-y-4">
                      {quoteVersionsError ? <ShellBanner tone="error">{quoteVersionsError}</ShellBanner> : null}
                      <DataTableSurface
                        rows={quoteVersions}
                        columns={quoteVersionColumns}
                        rowId={(row) => row.id}
                        defaultDensity="compact"
                        mobilePrimaryColumnId="version_number"
                        mobileDetailColumnIds={[
                          "status",
                          "total_gross",
                          "paid_amount",
                          "valid_until",
                          "paid_at",
                          "line_item_count",
                          "change_reason",
                          "created_by_name",
                          "created_at",
                        ]}
                        dictionary={t as unknown as Record<string, string>}
                        loading={quoteVersionsLoading}
                        emptyState={<EmptyState title={text.noVersions} description={text.noVersionsDescription} />}
                      />
                    </div>
                  </section>
                </>
              )}
            </div>
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>
      <DirtyDismissConfirmDialog
        open={contractDeleteConfirmOpen}
        title={text.deleteContractTitle}
        message={text.deleteContractMessage}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_delete}
        confirmDisabled={contractDeleteBusy}
        destructive
        onCancel={() => setContractDeleteConfirmOpen(false)}
        onConfirm={() => void handleDeleteContract()}
      />
      <DirtyDismissConfirmDialog
        open={quoteDeleteConfirmOpen}
        title={text.deleteQuoteTitle}
        message={text.deleteQuoteMessage}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_delete}
        confirmDisabled={quoteDeleteBusy}
        destructive
        onCancel={() => setQuoteDeleteConfirmOpen(false)}
        onConfirm={() => void handleDeleteQuote()}
      />
      <TerminateContractDialog
        contract={terminateContractTarget}
        lang={lang}
        onClose={() => setTerminateContractTarget(null)}
        onTerminated={handleContractTerminated}
      />
    </>
  );
}

export function ContractsPage(...args: Parameters<typeof useContractsPageContent>) {
  const { user } = useAuth();
  const content = useContractsPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "contracts.edit")}>{content}</ReadOnlyScope>;
}

function ContractsPager({
  pageIndex,
  totalPages,
  totalRows,
  previousLabel,
  nextLabel,
  onPageChange,
}: {
  nextLabel: string;
  onPageChange: (pageIndex: number) => void;
  pageIndex: number;
  previousLabel: string;
  totalPages: number;
  totalRows: number;
}) {
  const pageStart = pageIndex * CONTRACT_TABLE_PAGE_SIZE;

  return (
    <div className="flex min-h-8 items-center justify-between gap-2 border-b border-border/60 bg-field px-4 py-0.5">
      <span className="font-mono text-xs tabular-nums text-foreground">
        {totalRows === 0
          ? "0 / 0"
          : `${pageStart + 1}-${Math.min(pageStart + CONTRACT_TABLE_PAGE_SIZE, totalRows)} / ${totalRows}`}
      </span>
      <div className="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-9 rounded-md pointer-coarse:size-11 lg:pointer-fine:size-7"
          disabled={pageIndex === 0}
          aria-label={previousLabel}
          title={previousLabel}
          onClick={() => onPageChange(Math.max(0, pageIndex - 1))}
        >
          <ChevronLeft className="size-3.5" />
        </Button>
        <span className="min-w-12 text-center font-mono text-xs font-medium tabular-nums text-foreground">
          {pageIndex + 1} / {totalPages}
        </span>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-9 rounded-md pointer-coarse:size-11 lg:pointer-fine:size-7"
          disabled={pageIndex >= totalPages - 1}
          aria-label={nextLabel}
          title={nextLabel}
          onClick={() => onPageChange(Math.min(totalPages - 1, pageIndex + 1))}
        >
          <ChevronRight className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}

function Field({
  label,
  className,
  children,
  required = false,
}: {
  label: string;
  className?: string;
  children: ReactNode;
  required?: boolean;
}) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className="text-[11.5px] font-medium text-muted-foreground leading-tight">
        {label}
        {required ? (
          <span aria-hidden="true" className="ml-1 text-[var(--brand)]">
            *
          </span>
        ) : null}
      </span>
      {children}
    </label>
  );
}

function LoadingState({ label }: { label: string }) {
  return (
    <div className="rounded-lg border border-border/70 bg-card px-6 py-12 text-center text-sm text-muted-foreground">
      <LoaderCircle className="mx-auto mb-3 size-5 animate-spin" />
      {label}
    </div>
  );
}

function EmptyState({
  title,
  description,
  action,
}: {
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className="rounded-xl border border-dashed border-border bg-muted/20 px-6 py-12 text-center">
      <h3 className="text-lg font-semibold text-foreground">{title}</h3>
      <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">{description}</p>
      {action ? <div className="mt-5 flex justify-center">{action}</div> : null}
    </div>
  );
}
