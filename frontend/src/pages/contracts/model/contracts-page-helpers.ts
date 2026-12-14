import { useEffect, useMemo, useState, type SetStateAction } from "react";
import { UserRound, UserRoundPlus, type LucideIcon } from "lucide-react";

import {
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
} from "@/components/ui-shell";
import type { TranslationKey, useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import type { User } from "@/lib/auth";

import {
  DEFAULT_AGENCY_SERVICE_FILTERS,
  DEFAULT_CONTRACT_FILTERS,
  DEFAULT_QUOTE_FILTERS,
  blankAgencyServiceForm,
  blankContractForm,
  blankQuoteForm,
  contractToStatusForm,
} from "./contracts-model";
import type {
  AgencyServiceFilters,
  AgencyServiceFormState,
  AgencyServiceItem,
  ContractFilters,
  ContractFormState,
  ContractItem,
  ContractStatusFormState,
  OrderOption,
  PatientOption,
  QuoteFilters,
  QuoteFormState,
  QuoteItem,
  QuoteStatusFormState,
  QuoteVersionItem,
} from "./types";

export const detailCardClassName = "min-w-0 space-y-3 rounded-lg border border-border/70 bg-card p-3 sm:p-4";
export const selectClassName = shellSelectClassName;
export const textareaClassName = shellTextareaClass;

export const CONTRACT_REALTIME_EVENTS = [
  "framework_contract.created",
  "framework_contract.deleted",
  "framework_contract.status_changed",
  "quote.created",
  "quote.deleted",
  "quote.status_changed",
] as const;

export const CONTRACT_SEARCH_DEBOUNCE_MS = 220;
export const CONTRACT_TABLE_PAGE_SIZE = 50;

export const CONTRACT_STATUS_LABEL_KEYS = {
  draft: "revenue_contract_status_draft",
  sent: "revenue_contract_status_sent",
  signed: "revenue_contract_status_signed",
  expired: "revenue_contract_status_expired",
  terminated: "revenue_contract_status_terminated",
} satisfies Partial<Record<string, TranslationKey>>;

export const QUOTE_STATUS_LABEL_KEYS = {
  draft: "revenue_quote_status_draft",
  sent: "revenue_quote_status_sent",
  accepted: "revenue_quote_status_accepted",
  rejected: "revenue_quote_status_rejected",
  expired: "revenue_quote_status_expired",
  superseded: "revenue_quote_status_superseded",
} satisfies Partial<Record<string, TranslationKey>>;

export const QUOTE_VERSION_REASON_LABEL_KEYS = {
  initial_snapshot: "revenue_quotes_version_snapshot",
  status_update: "revenue_quotes_version_status_update",
  superseded: "revenue_quotes_version_superseded",
  order_cancelled: "revenue_quotes_version_order_cancelled",
} satisfies Partial<Record<string, TranslationKey>>;

export function useContractTablePagination<T>(rows: T[], resetKey: string) {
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

export function useDebouncedValue<T>(value: T, delayMs: number) {
  const [debouncedValue, setDebouncedValue] = useState(value);

  useEffect(() => {
    const timeoutId = globalThis.setTimeout(() => setDebouncedValue(value), delayMs);
    return () => globalThis.clearTimeout(timeoutId);
  }, [delayMs, value]);

  return debouncedValue;
}

export function subjectReference(record: ContractItem | QuoteItem) {
  return [record.patient_name, record.patient_pid].filter(Boolean).join(" · ");
}

export type LinkedRecordItem = {
  label: string;
  href: string;
  icon: LucideIcon;
  detail?: string;
};

export function buildSubjectLinks(
  record: ContractItem | QuoteItem,
  user: User | null,
  t: ReturnType<typeof useLang>["t"],
): LinkedRecordItem[] {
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

export interface ContractsWorkspaceState {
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

export interface ContractsUiState {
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

export type ContractsWorkspaceAction =
  | Partial<ContractsWorkspaceState>
  | ((current: ContractsWorkspaceState) => Partial<ContractsWorkspaceState>);

export type ContractsUiAction =
  | Partial<ContractsUiState>
  | ((current: ContractsUiState) => Partial<ContractsUiState>);

export function contractsWorkspaceReducer(
  current: ContractsWorkspaceState,
  action: ContractsWorkspaceAction,
): ContractsWorkspaceState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

export function contractsUiReducer(
  current: ContractsUiState,
  action: ContractsUiAction,
): ContractsUiState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

export function resolveStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

export function createContractsUiFieldPatch<K extends keyof ContractsUiState>(
  field: K,
  nextValue: SetStateAction<ContractsUiState[K]>,
): ContractsUiAction {
  return (current) => ({
    [field]: resolveStateAction(nextValue, current[field]),
  } as Partial<ContractsUiState>);
}

export function createInitialContractsUiState({
  initialPatientId,
  initialOrderId,
  defaultUnit,
}: {
  initialPatientId: string;
  initialOrderId: string;
  defaultUnit: string;
}): ContractsUiState {
  return {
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
    agencyServiceForm: blankAgencyServiceForm(defaultUnit),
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
  };
}

export function createInitialContractsWorkspaceState({
  initialContractId,
  initialQuoteId,
}: {
  initialContractId: string;
  initialQuoteId: string;
}): ContractsWorkspaceState {
  return {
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
  };
}

export function createContractsPageText(
  lang: "de" | "ru",
  t: ReturnType<typeof useLang>["t"],
) {
  return {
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
  };
}

export type ContractsPageText = ReturnType<typeof createContractsPageText>;

export function createContractValidationMessages(
  lang: "de" | "ru",
  t: ReturnType<typeof useLang>["t"],
) {
  return {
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
  };
}
