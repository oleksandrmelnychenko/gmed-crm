import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import { FileBadge2, Plus } from "lucide-react";

import { deNormalize } from "@/components/data-table/search";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { Banner as ShellBanner } from "@/components/record-workspace/recipes";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { PageHeader } from "@/components/ui-shell";
import {
  agencyCatalogItemDescription,
  agencyCatalogItemName,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import { clearApiCache } from "@/lib/api";
import { berlinLocalInputToIso } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { hasFormChanges } from "@/lib/form-changes";
import { formatEnumLabelFromKeys, useLang } from "@/lib/i18n";
import { parseMoneyInput } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { serviceDescriptionItems } from "@/lib/service-description";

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
  updateQuoteStatus,
} from "./data/contracts-api";
import {
  agencyServiceToForm,
  blankAgencyServiceForm,
  blankContractForm,
  blankQuoteForm,
  buildAgencyServicesPath,
  buildContractsPath,
  buildQuotesPath,
  buildSearchParams,
  contractActionErrorMessage,
  contractToStatusForm,
  contractsPermissions,
  deleteContractErrorMessage,
  formatDate,
  hasAgencyServiceFormChanges,
  isContractClosed,
  parseContractConditionsText,
  quoteToStatusForm,
  toOptional,
  validateContractStatusForm,
  validateCreateContractForm,
} from "./model/contracts-model";
import {
  CONTRACT_REALTIME_EVENTS,
  CONTRACT_SEARCH_DEBOUNCE_MS,
  CONTRACT_STATUS_LABEL_KEYS,
  QUOTE_STATUS_LABEL_KEYS,
  contractsUiReducer,
  contractsWorkspaceReducer,
  createContractValidationMessages,
  createContractsPageText,
  createContractsUiFieldPatch,
  createInitialContractsUiState,
  createInitialContractsWorkspaceState,
  resolveStateAction,
  useDebouncedValue,
  type ContractsUiState,
} from "./model/contracts-page-helpers";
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
} from "./model/types";
import { AgencyServicesSection } from "./ui/sections/agency-services-section";
import { ContractsListSection } from "./ui/sections/contracts-list-section";
import { QuotesListSection } from "./ui/sections/quotes-list-section";

const LazyAgencyServiceSheet = lazy(async () => {
  const mod = await import("./ui/sheets/agency-service-sheet");
  return { default: mod.AgencyServiceSheet };
});

const LazyCreateContractSheet = lazy(async () => {
  const mod = await import("./ui/sheets/create-contract-sheet");
  return { default: mod.CreateContractSheet };
});

const LazyCreateQuoteSheet = lazy(async () => {
  const mod = await import("./ui/sheets/create-quote-sheet");
  return { default: mod.CreateQuoteSheet };
});

const LazyContractDetailSheet = lazy(async () => {
  const mod = await import("./ui/sheets/contract-detail-sheet");
  return { default: mod.ContractDetailSheet };
});

const LazyQuoteDetailSheet = lazy(async () => {
  const mod = await import("./ui/sheets/quote-detail-sheet");
  return { default: mod.QuoteDetailSheet };
});

const LazyTerminateContractDialog = lazy(async () => {
  const mod = await import("./ui/terminate-contract-dialog");
  return { default: mod.TerminateContractDialog };
});

function useContractsPageContent() {
  const { user } = useAuth();
  const { t, lang } = useLang();
  const [searchParams, setSearchParams] = useSearchParams();
  const permissions = contractsPermissions(user);
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const text = useMemo(() => createContractsPageText(lang, t), [lang, t]);

  const contractStatusLabel = useCallback(
    (status: string) => formatEnumLabelFromKeys(status, CONTRACT_STATUS_LABEL_KEYS, t),
    [t],
  );
  const quoteStatusLabel = useCallback(
    (status: string) => formatEnumLabelFromKeys(status, QUOTE_STATUS_LABEL_KEYS, t),
    [t],
  );

  const initialPatientId = searchParams.get("patient") ?? "";
  const initialOrderId = searchParams.get("order") ?? "";
  const initialContractId = searchParams.get("contract") ?? "";
  const initialQuoteId = searchParams.get("quote") ?? "";

  const [contractsUiState, dispatchContractsUiState] = useReducer(
    contractsUiReducer,
    undefined,
    () =>
      createInitialContractsUiState({
        initialPatientId,
        initialOrderId,
        defaultUnit: t.revenue_unit_default,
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
    undefined,
    () =>
      createInitialContractsWorkspaceState({
        initialContractId,
        initialQuoteId,
      }),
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
  const [acceptedQuoteKeptId, setAcceptedQuoteKeptId] = useState("");
  const [quoteDeleteBusy, setQuoteDeleteBusy] = useState(false);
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
  const setCreateContractForm = (nextValue: SetStateAction<ContractFormState>) =>
    setContractsUiField("createContractForm", nextValue);
  const setCreateQuoteForm = (nextValue: SetStateAction<QuoteFormState>) =>
    setContractsUiField("createQuoteForm", nextValue);
  const setCreateContractBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("createContractBusy", nextValue);
  const setCreateQuoteBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("createQuoteBusy", nextValue);
  const setCreateContractError = (nextValue: SetStateAction<string | null>) =>
    setContractsUiField("createContractError", nextValue);
  const setCreateQuoteError = (nextValue: SetStateAction<string | null>) =>
    setContractsUiField("createQuoteError", nextValue);
  const setAgencyServiceFilters = (nextValue: SetStateAction<AgencyServiceFilters>) =>
    setContractsUiField("agencyServiceFilters", nextValue);
  const setAgencyServiceForm = (nextValue: SetStateAction<AgencyServiceFormState>) =>
    setContractsUiField("agencyServiceForm", nextValue);
  const setAgencyServiceBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("agencyServiceBusy", nextValue);
  const setAgencyServiceFormError = (nextValue: SetStateAction<string | null>) =>
    setContractsUiField("agencyServiceFormError", nextValue);
  const setContractStatusForm = (nextValue: SetStateAction<ContractStatusFormState>) =>
    setContractsUiField("contractStatusForm", nextValue);
  const setQuoteStatusForm = (nextValue: SetStateAction<QuoteStatusFormState>) =>
    setContractsUiField("quoteStatusForm", nextValue);
  const setContractStatusBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("contractStatusBusy", nextValue);
  const setQuoteStatusBusy = (nextValue: SetStateAction<boolean>) =>
    setContractsUiField("quoteStatusBusy", nextValue);
  const setContractStatusError = (nextValue: SetStateAction<string | null>) =>
    setContractsUiField("contractStatusError", nextValue);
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

  const selectedCreateOrder = useMemo(
    () => orders.find((order) => order.id === createQuoteForm.orderId) ?? null,
    [orders, createQuoteForm.orderId],
  );
  const validationMessages = useMemo(
    () => createContractValidationMessages(lang, t),
    [lang, t],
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
      validationMessages,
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
          validationMessages,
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
  const agencyServiceBaseline = agencyServices.find((service) => service.id === agencyServiceForm.id);
  const agencyServiceDirty = Boolean(agencyServiceBaseline && hasAgencyServiceFormChanges(agencyServiceForm, agencyServiceToForm(agencyServiceBaseline)));
  const contractClosed = Boolean(contractDetail && isContractClosed(contractDetail.status));

  function handleContractTerminated(updated: ContractItem) {
    if (updated.id === selectedContractId) {
      applyContractDetail(updated);
      setContractStatusError(null);
    }
    setContractsReloadToken((current) => current + 1);
  }

  async function handleSaveContractStatus() {
    if (!selectedContractId || !contractStatusDirty || contractStatusBusy || contractClosed) return;
    const validationError = validateContractStatusForm(
      contractStatusForm,
      validationMessages,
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
              validationMessages,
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

  function openCreateContractSheet() {
    setCreateContractError(null);
    setCreateContractForm(blankContractForm(contractFilters.patientId));
    setCreateContractOpen(true);
  }

  function openCreateQuoteSheet() {
    setCreateQuoteError(null);
    setCreateQuoteForm(blankQuoteForm(quoteFilters.orderId));
    setCreateQuoteOpen(true);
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
                  onClick={openCreateContractSheet}
                >
                  <FileBadge2 className="size-4" />
                  {text.newContract}
                </Button>
              ) : null}
              {permissions.canCreateQuote ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5 max-lg:h-auto max-lg:min-h-10 max-lg:whitespace-normal max-lg:py-1.5 max-lg:text-center max-lg:leading-tight"
                  onClick={openCreateQuoteSheet}
                >
                  <Plus className="size-4" />
                  {text.newQuote}
                </Button>
              ) : null}
            </>
          }
        />

        {optionsError ? <ShellBanner tone="error">{optionsError}</ShellBanner> : null}

        <AgencyServicesSection
          filteredAgencyServices={filteredAgencyServices}
          agencyServiceFilters={agencyServiceFilters}
          agencyServicesLoading={agencyServicesLoading}
          agencyServicesError={agencyServicesError}
          activeServiceId={agencyServiceForm.id || null}
          canManageCatalog={permissions.canManageCatalog}
          lang={lang}
          locale={locale}
          t={t}
          text={text}
          onFiltersChange={setAgencyServiceFilters}
          onEditAgencyService={handleEditAgencyService}
          onOpenNewAgencyService={openNewAgencyServiceSheet}
        />

        <div className="space-y-4">
          <ContractsListSection
            contracts={contracts}
            contractFilters={contractFilters}
            contractsLoading={contractsLoading}
            contractsError={contractsError}
            selectedContractId={selectedContractId}
            patients={patients}
            canCreateContract={permissions.canCreateContract}
            urlPatientId={searchParams.get("patient") ?? ""}
            lang={lang}
            locale={locale}
            t={t}
            text={text}
            contractStatusLabel={contractStatusLabel}
            onFiltersChange={setContractFilters}
            onSyncPatientQuery={(patientId) => syncQuery({ patient: patientId || null })}
            onOpenContract={openContract}
            onOpenCreateContract={openCreateContractSheet}
          />

          <QuotesListSection
            quotes={quotes}
            quoteFilters={quoteFilters}
            quotesLoading={quotesLoading}
            quotesError={quotesError}
            selectedQuoteId={selectedQuoteId}
            patients={patients}
            orders={orders}
            filteredOrderOptions={filteredOrderOptions}
            canCreateQuote={permissions.canCreateQuote}
            urlPatientId={searchParams.get("patient") ?? ""}
            urlOrderId={searchParams.get("order") ?? ""}
            locale={locale}
            t={t}
            text={text}
            quoteStatusLabel={quoteStatusLabel}
            onFiltersChange={setQuoteFilters}
            onSyncQuery={(patch) => syncQuery(patch)}
            onOpenQuote={openQuote}
            onOpenCreateQuote={openCreateQuoteSheet}
          />
        </div>
      </div>

      {agencyServiceSheetOpen ? (
        <Suspense fallback={null}>
          <LazyAgencyServiceSheet
            open={agencyServiceSheetOpen}
            dirty={agencyServiceDirty}
            form={agencyServiceForm}
            busy={agencyServiceBusy}
            error={agencyServiceFormError}
            lang={lang}
            t={t}
            text={text}
            onFormChange={setAgencyServiceForm}
            onOpenChange={(open) => (!open ? closeAgencyServiceSheet() : setAgencyServiceSheetOpen(true))}
            onClose={closeAgencyServiceSheet}
            onSubmit={handleSaveAgencyService}
          />
        </Suspense>
      ) : null}

      {createContractOpen ? (
        <Suspense fallback={null}>
          <LazyCreateContractSheet
            open={createContractOpen}
            form={createContractForm}
            busy={createContractBusy}
            error={createContractError}
            patients={patients}
            lang={lang}
            t={t}
            text={text}
            contractStatusLabel={contractStatusLabel}
            onFormChange={setCreateContractForm}
            onOpenChange={setCreateContractOpen}
            onSubmit={handleCreateContract}
          />
        </Suspense>
      ) : null}

      {createQuoteOpen ? (
        <Suspense fallback={null}>
          <LazyCreateQuoteSheet
            open={createQuoteOpen}
            form={createQuoteForm}
            busy={createQuoteBusy}
            error={createQuoteError}
            optionsLoading={optionsLoading}
            filteredOrderOptions={filteredOrderOptions}
            selectedCreateOrder={selectedCreateOrder}
            lang={lang}
            t={t}
            text={text}
            onFormChange={setCreateQuoteForm}
            onOpenChange={setCreateQuoteOpen}
            onSubmit={handleCreateQuote}
          />
        </Suspense>
      ) : null}

      {selectedContractId ? (
        <Suspense fallback={null}>
          <LazyContractDetailSheet
            open={Boolean(selectedContractId)}
            contractDetail={contractDetail}
            contractDetailLoading={contractDetailLoading}
            contractDetailError={contractDetailError}
            contractStatusForm={contractStatusForm}
            contractStatusDirty={contractStatusDirty}
            contractClosed={contractClosed}
            contractStatusBusy={contractStatusBusy}
            contractStatusError={contractStatusError}
            contractDeleteBusy={contractDeleteBusy}
            canManageContract={permissions.canManageContract}
            canDeleteContract={permissions.canDeleteContract}
            canTerminateContract={permissions.canTerminateContract}
            user={user}
            lang={lang}
            locale={locale}
            t={t}
            text={text}
            contractStatusLabel={contractStatusLabel}
            onStatusFormChange={setContractStatusForm}
            onClose={() => {
              setSelectedContractId("");
              setContractDetail(null);
              setContractDetailError(null);
              setContractStatusError(null);
              syncQuery({ contract: null }, { replace: false });
            }}
            onSaveStatus={() => void handleSaveContractStatus()}
            onOpenDeleteConfirm={() => setContractDeleteConfirmOpen(true)}
            onOpenTerminate={setTerminateContractTarget}
          />
        </Suspense>
      ) : null}

      {selectedQuoteId ? (
        <Suspense fallback={null}>
          <LazyQuoteDetailSheet
            open={Boolean(selectedQuoteId)}
            selectedQuoteId={selectedQuoteId}
            acceptedQuoteKeptId={acceptedQuoteKeptId}
            quoteDetail={quoteDetail}
            quoteVersions={quoteVersions}
            quoteDetailLoading={quoteDetailLoading}
            quoteDetailError={quoteDetailError}
            quoteVersionsLoading={quoteVersionsLoading}
            quoteVersionsError={quoteVersionsError}
            quoteStatusForm={quoteStatusForm}
            quoteStatusDirty={quoteStatusDirty}
            quoteInternalNoteDirty={quoteInternalNoteDirty}
            quoteStatusBusy={quoteStatusBusy}
            quoteStatusError={quoteStatusError}
            quoteDeleteBusy={quoteDeleteBusy}
            canManageQuote={permissions.canManageQuote}
            user={user}
            lang={lang}
            locale={locale}
            t={t}
            text={text}
            quoteStatusLabel={quoteStatusLabel}
            onStatusFormChange={setQuoteStatusForm}
            onInternalNoteDirtyChange={setQuoteInternalNoteDirty}
            onQuotesReload={() => setQuotesReloadToken((current) => current + 1)}
            onClose={() => {
              setSelectedQuoteId("");
              setQuoteDetail(null);
              setQuoteDetailError(null);
              setQuoteStatusError(null);
              setAcceptedQuoteKeptId("");
              syncQuery({ quote: null }, { replace: false });
            }}
            onSaveStatus={() => void handleSaveQuoteStatus()}
            onOpenDeleteConfirm={() => setQuoteDeleteConfirmOpen(true)}
          />
        </Suspense>
      ) : null}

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
      {terminateContractTarget ? (
        <Suspense fallback={null}>
          <LazyTerminateContractDialog
            contract={terminateContractTarget}
            lang={lang}
            onClose={() => setTerminateContractTarget(null)}
            onTerminated={handleContractTerminated}
          />
        </Suspense>
      ) : null}
    </>
  );
}

export function ContractsPage(...args: Parameters<typeof useContractsPageContent>) {
  const { user } = useAuth();
  const content = useContractsPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "contracts.edit")}>{content}</ReadOnlyScope>;
}
