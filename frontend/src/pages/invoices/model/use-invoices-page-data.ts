import {
  useCallback,
  useEffect,
  useRef,
  type Dispatch,
  type SetStateAction,
} from "react";
import type { SetURLSearchParams } from "react-router-dom";

import { clearApiCache } from "@/lib/api";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { recordLoadErrorText } from "@/lib/section-load-error";

import {
  fetchAccountingLedger,
  fetchInvoiceLookups,
  fetchInvoiceWorkspace,
  fetchInvoices,
} from "../data/invoice-api";
import { liveSearchParams } from "../ui/shared/invoice-downloads";
import {
  NEW_INVOICE_TYPES,
  blankCreateForm,
  buildInvoicesPath,
  buildSearchParams,
  createInvoiceLineSelection,
  invoiceListFilterQuery,
  invoiceToPayerForm,
  invoiceToStatusForm,
  invoiceToVisibilityForm,
} from "./invoice-model";
import {
  STAFF_INVOICE_REALTIME_EVENTS,
  createInvoiceUiFieldAction,
  type InvoiceUiAction,
  type InvoiceUiState,
  type InvoiceWorkspacePatch,
  type InvoiceWorkspaceState,
  type StatusConfirmationState,
} from "./invoices-page-helpers";
import type {
  DunningEvent,
  Filters,
  InvoiceCreditNoteTransaction,
  InvoiceItem,
  InvoicePaymentTransaction,
  InvoiceRefundTransaction,
  InvoiceType,
  QuoteOption,
} from "./types";

type UseInvoicesPageDataParams = {
  searchParams: URLSearchParams;
  setSearchParams: SetURLSearchParams;
  syncQuery: (
    patch: Record<string, string | null | undefined>,
    options?: { replace?: boolean },
  ) => void;
  canView: boolean;
  canAccounting: boolean;
  canLoadOrderOptions: boolean;
  canLoadQuoteOptions: boolean;
  filters: Filters;
  setFilters: Dispatch<SetStateAction<Filters>>;
  effectiveFilters: Filters;
  createdWithinDays: number | null;
  openAdvances: boolean;
  accountingCurrency: string;
  workspaceState: InvoiceWorkspaceState;
  dispatchWorkspaceState: Dispatch<InvoiceWorkspacePatch>;
  uiState: InvoiceUiState;
  dispatchInvoiceUiState: Dispatch<InvoiceUiAction>;
  selectedCreateQuote: QuoteOption | null;
  createDefaultDueDate: string;
  resetDetailTransactionForms: () => void;
  setStatusConfirmation: Dispatch<SetStateAction<StatusConfirmationState | null>>;
  setStornoConfirmOpen: Dispatch<SetStateAction<boolean>>;
  setDunningOverrideReason: Dispatch<SetStateAction<string>>;
};

export function useInvoicesPageData({
  searchParams,
  setSearchParams,
  syncQuery,
  canView,
  canAccounting,
  canLoadOrderOptions,
  canLoadQuoteOptions,
  filters,
  setFilters,
  effectiveFilters,
  createdWithinDays,
  openAdvances,
  accountingCurrency,
  workspaceState,
  dispatchWorkspaceState,
  uiState,
  dispatchInvoiceUiState,
  selectedCreateQuote,
  createDefaultDueDate,
  resetDetailTransactionForms,
  setStatusConfirmation,
  setStornoConfirmOpen,
  setDunningOverrideReason,
}: UseInvoicesPageDataParams) {
  const { t, lang } = useLang();

  const {
    invoicePage,
    selectedInvoiceId,
    detail,
    detailError,
    reloadToken,
    accountingYear,
  } = workspaceState;

  const {
    createOpen,
    createForm,
    createBusy,
    statusDialogOpen,
    visibilityDialogOpen,
    payerDialogOpen,
  } = uiState;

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

  useEffect(() => {
    if (!createOpen || !selectedCreateQuote?.line_items.length) return;
    if (Object.keys(createForm.lineQuantities).length > 0) return;
    const selection = createInvoiceLineSelection(
      selectedCreateQuote.line_items,
      createForm.invoiceType,
      selectedCreateQuote.delivered_services_outside_quote,
    );
    if (
      !hasFormChanges(
        {
          selectedLineIndexes: createForm.selectedLineIndexes,
          lineQuantities: createForm.lineQuantities,
        },
        selection,
      )
    )
      return;
    dispatchInvoiceUiState(
      createInvoiceUiFieldAction("createForm", (current) => ({
        ...current,
        ...selection,
      })),
    );
  }, [
    createOpen,
    createForm.invoiceType,
    createForm.lineQuantities,
    createForm.selectedLineIndexes,
    dispatchInvoiceUiState,
    selectedCreateQuote,
  ]);

  const appliedDueDateRef = useRef("");
  useEffect(() => {
    if (!createOpen) {
      appliedDueDateRef.current = "";
      return;
    }
    const applied = appliedDueDateRef.current;
    if (createDefaultDueDate === applied) return;
    appliedDueDateRef.current = createDefaultDueDate;
    dispatchInvoiceUiState(
      createInvoiceUiFieldAction("createForm", (current) =>
        !current.dueDate || current.dueDate === applied
          ? { ...current, dueDate: createDefaultDueDate }
          : current,
      ),
    );
  }, [createOpen, createDefaultDueDate, dispatchInvoiceUiState]);

  useEffect(() => {
    if (createOpen && !createBusy && selectedInvoiceId) {
      dispatchInvoiceUiState(createInvoiceUiFieldAction("createOpen", false));
    }
  }, [createOpen, createBusy, dispatchInvoiceUiState, selectedInvoiceId]);

  const createFlagInUrl = searchParams.get("create") === "1";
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
      dispatchInvoiceUiState(
        createInvoiceUiFieldAction("createForm", {
          ...blankCreateForm(linkQuoteId),
          invoiceType: linkType && NEW_INVOICE_TYPES.includes(linkType) ? linkType : "final",
        }),
      );
      dispatchInvoiceUiState(createInvoiceUiFieldAction("createError", null));
      dispatchInvoiceUiState(createInvoiceUiFieldAction("createOpen", true));
      return;
    }
    if (!createOpen) {
      syncQuery(
        selectedInvoiceId ? { create: null, invoice: selectedInvoiceId } : { create: null },
        { replace: true },
      );
    }
  }, [
    createOpen,
    createFlagInUrl,
    dispatchInvoiceUiState,
    searchParams,
    selectedInvoiceId,
    setFilters,
    syncQuery,
  ]);

  useDebouncedRealtimeSubscription(
    STAFF_INVOICE_REALTIME_EVENTS,
    (_event, events) => {
      if (!canView) return;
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
      dispatchWorkspaceState((current) => ({ reloadToken: current.reloadToken + 1 }));
    },
    250,
  );

  const loadedInvoiceIdRef = useRef<string | null>(null);
  const statusDialogOpenRef = useRef(statusDialogOpen);
  const payerDialogOpenRef = useRef(payerDialogOpen);
  const visibilityDialogOpenRef = useRef(visibilityDialogOpen);
  const shownInvoiceIdRef = useRef<string | null>(null);

  useEffect(() => {
    statusDialogOpenRef.current = statusDialogOpen;
    payerDialogOpenRef.current = payerDialogOpen;
    visibilityDialogOpenRef.current = visibilityDialogOpen;
  }, [statusDialogOpen, payerDialogOpen, visibilityDialogOpen]);

  useEffect(() => {
    shownInvoiceIdRef.current = detail && !detailError ? detail.id : null;
  }, [detail, detailError]);

  const applyLoadedInvoiceDetail = useCallback(
    (
      data: InvoiceItem,
      dunning: DunningEvent[],
      payments: InvoicePaymentTransaction[],
      creditNotes: InvoiceCreditNoteTransaction[],
      refunds: InvoiceRefundTransaction[],
    ) => {
      const sameInvoice = loadedInvoiceIdRef.current === data.id;
      if (!(statusDialogOpenRef.current && sameInvoice)) {
        dispatchInvoiceUiState(createInvoiceUiFieldAction("statusForm", invoiceToStatusForm(data)));
        dispatchInvoiceUiState(createInvoiceUiFieldAction("statusError", null));
        setStatusConfirmation(null);
        setStornoConfirmOpen(false);
      }
      if (!(visibilityDialogOpenRef.current && sameInvoice)) {
        dispatchInvoiceUiState(
          createInvoiceUiFieldAction("visibilityForm", invoiceToVisibilityForm(data)),
        );
        dispatchInvoiceUiState(createInvoiceUiFieldAction("visibilityError", null));
      }
      if (!(payerDialogOpenRef.current && sameInvoice)) {
        dispatchInvoiceUiState(createInvoiceUiFieldAction("payerForm", invoiceToPayerForm(data)));
        dispatchInvoiceUiState(createInvoiceUiFieldAction("payerError", null));
      }
      if (!sameInvoice) {
        loadedInvoiceIdRef.current = data.id;
        dispatchInvoiceUiState(createInvoiceUiFieldAction("dunningForm", { note: "" }));
        dispatchInvoiceUiState(createInvoiceUiFieldAction("dunningError", null));
        setDunningOverrideReason("");
        resetDetailTransactionForms();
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
    },
    [
      dispatchInvoiceUiState,
      dispatchWorkspaceState,
      resetDetailTransactionForms,
      setDunningOverrideReason,
      setStatusConfirmation,
      setStornoConfirmOpen,
    ],
  );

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
  }, [canLoadOrderOptions, canLoadQuoteOptions, dispatchWorkspaceState, reloadToken, t.common_error]);

  useEffect(() => {
    let ignore = false;
    async function loadInvoices() {
      dispatchWorkspaceState({ listBusy: true });
      try {
        const data = await fetchInvoices(
          buildInvoicesPath(effectiveFilters, invoicePage, undefined, createdWithinDays, openAdvances),
        );
        if (!ignore) {
          dispatchWorkspaceState({
            invoices: Array.isArray(data.items) ? data.items : [],
            invoiceTotal: typeof data.total === "number" ? data.total : 0,
            invoiceTotalPages:
              typeof data.total_pages === "number" && data.total_pages > 0 ? data.total_pages : 1,
            invoicePage: typeof data.page === "number" && data.page > 0 ? data.page : invoicePage,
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
  }, [
    createdWithinDays,
    dispatchWorkspaceState,
    effectiveFilters,
    invoicePage,
    openAdvances,
    reloadToken,
    t.common_error,
  ]);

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
        const {
          invoice: data,
          dunning,
          payments,
          creditNotes,
          refunds,
        } = await fetchInvoiceWorkspace(selectedInvoiceId);
        if (!ignore) {
          applyLoadedInvoiceDetail(data, dunning, payments, creditNotes, refunds);
        }
      } catch (error) {
        if (!ignore) {
          dispatchWorkspaceState({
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
  }, [applyLoadedInvoiceDetail, dispatchWorkspaceState, lang, reloadToken, selectedInvoiceId]);

  useEffect(() => {
    if (!canAccounting) {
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
            accountingError: error instanceof Error ? error.message : t.common_error,
            accountingBusy: false,
          });
        }
      }
    }
    void loadAccountingLedger();
    return () => {
      ignore = true;
    };
  }, [
    accountingCurrency,
    accountingYear,
    canAccounting,
    dispatchWorkspaceState,
    reloadToken,
    t.common_error,
  ]);

  const resetLoadedInvoiceRef = useCallback(() => {
    loadedInvoiceIdRef.current = null;
  }, []);

  return { resetLoadedInvoiceRef };
}
