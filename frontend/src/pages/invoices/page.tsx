import {
  Suspense,
  lazy,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import { FileUp, Plus } from "lucide-react";

import { IssuerTaxRegistrationBanner } from "@/components/issuer-tax-registration-banner";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { Banner as ShellBanner, PageHeader } from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { useBasketBillingQueueCount } from "./basket-billing/api";
import { conciergeQueueBadge } from "./concierge-billing/model";
import {
  DEFAULT_FILTERS,
  NEW_INVOICE_TYPES,
  advancePrepaymentDueDate,
  blankCreateForm,
  buildSearchParams,
  formatCurrency,
  invoiceListFiltersFromUrl,
  invoicePaidByOtherThanRecipient,
  invoicesPermissions,
  isCounterpartyInvoice,
  isInvoiceReleased,
  parseCreatedWithinDays,
} from "./model/invoice-model";
import {
  buildInvoicesPageText,
  createInvoiceUiFieldAction,
  createInvoiceUiState,
  invoiceUiReducer,
  invoiceWorkspaceReducer,
  type InvoiceUiState,
} from "./model/invoices-page-helpers";
import { CREDIT_TRANSFER_METHOD } from "./model/overpayment";
import type { Filters, InvoiceType } from "./model/types";
import { useInvoiceDialogActions } from "./model/use-invoice-dialog-actions";
import { useInvoiceFinancialActions } from "./model/use-invoice-financial-actions";
import { useInvoicesPageData } from "./model/use-invoices-page-data";
import { AccountingLedgerSection } from "./ui/sections/accounting-ledger-section";
import { InvoicesListSection } from "./ui/sections/invoices-list-section";
import { InvoicesSourceTabs } from "./ui/sections/invoices-source-tabs";
import { liveSearchParams } from "./ui/shared/invoice-downloads";
import { LoadingState } from "./ui/shared/invoices-primitives";
import { useConciergeQueueBadgeCount } from "./ui/shared/use-concierge-queue-count";
import { InvoicePageOverlays } from "./ui/sheets/invoice-page-overlays";

const LazyPatientInvoicesPage = lazy(async () => {
  const mod = await import("@/pages/patients/portal-invoices-page");
  return { default: mod.PatientInvoicesPage };
});

const LazyDatevWorkspace = lazy(async () => {
  const mod = await import("./datev/workspace");
  return { default: mod.DatevWorkspace };
});

const LazyIncomingInvoices = lazy(async () => {
  const mod = await import("./ui/incoming-invoices");
  return { default: mod.IncomingInvoices };
});

const LazyTerminationSettlementQueue = lazy(async () => {
  const mod = await import("./termination-settlement/queue");
  return { default: mod.TerminationSettlementQueue };
});

const LazyConciergeBillingQueue = lazy(async () => {
  const mod = await import("./concierge-billing/queue");
  return { default: mod.ConciergeBillingQueue };
});

const LazyBasketBillingQueue = lazy(async () => {
  const mod = await import("./basket-billing/queue");
  return { default: mod.BasketBillingQueue };
});

function useStaffInvoicesPageContent() {
  const { t, lang } = useLang();
  const [searchParams, setSearchParams] = useSearchParams();
  const { user } = useAuth();
  const { staffGo, canStaffPath } = useStaffNavigate();
  const [importOpen, setImportOpen] = useState(false);

  const activeSource = searchParams.get("source") ?? "";
  const datevActive = activeSource === "datev";
  const incomingActive = activeSource === "incoming";
  const settlementsActive = activeSource === "settlements";
  const conciergeActive = activeSource === "concierge";
  const basketsActive = activeSource === "baskets";

  const [datevEverActive, setDatevEverActive] = useState(datevActive);
  if (datevActive && !datevEverActive) {
    setDatevEverActive(true);
  }

  const datevDemo = searchParams.get("datev_mode") === "demo";
  const access = invoicesPermissions(user);
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const [accountingCurrency, setAccountingCurrency] = useState("EUR");
  const formatMoney = useCallback(
    (value: unknown, currency = "EUR") => formatCurrency(value, locale, currency),
    [locale],
  );
  const text = useMemo(() => buildInvoicesPageText(t, lang), [t, lang]);

  const canViewOrders = hasCapability(user, "orders.view");
  const canLoadOrderOptions = canViewOrders && access.canCreate;
  const currentYear = appDateKey().slice(0, 4);
  const canLoadQuoteOptions = hasCapability(user, "contracts.view");

  const initialPatientId = searchParams.get("patient") ?? "";
  const initialOrderId = searchParams.get("order") ?? "";
  const initialQuoteId = searchParams.get("quote") ?? "";
  const initialInvoiceId = searchParams.get("invoice") ?? "";
  const requestedInvoiceType = searchParams.get("invoice_type") as InvoiceType | null;
  const initialInvoiceType =
    requestedInvoiceType && NEW_INVOICE_TYPES.includes(requestedInvoiceType)
      ? requestedInvoiceType
      : "final";
  const initialCreateOpen = searchParams.get("create") === "1";
  const initialPage = Math.max(1, Number(searchParams.get("page") ?? "1") || 1);

  const initialListFilters = invoiceListFiltersFromUrl(searchParams);
  const createdWithinDays = parseCreatedWithinDays(searchParams.get("created_within_days"));
  const openAdvances = searchParams.get("open_advances") === "1";
  const [filters, setFilters] = useState<Filters>({
    ...DEFAULT_FILTERS,
    ...initialListFilters,
    patientId: initialPatientId,
    orderId: initialOrderId,
    quoteId: initialQuoteId,
  });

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

  const [uiState, dispatchInvoiceUiState] = useReducer(
    invoiceUiReducer,
    {
      quoteId: initialQuoteId,
      invoiceType: initialInvoiceType,
      open: initialCreateOpen,
    },
    createInvoiceUiState,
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

  const {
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
  } = uiState;

  const setInvoiceUiField = <K extends keyof InvoiceUiState>(
    field: K,
    value: SetStateAction<InvoiceUiState[K]>,
  ) => dispatchInvoiceUiState(createInvoiceUiFieldAction(field, value));

  const setReloadToken = (nextValue: SetStateAction<number>) => {
    dispatchWorkspaceState((current) => ({
      reloadToken: typeof nextValue === "function" ? nextValue(current.reloadToken) : nextValue,
    }));
  };

  const conciergeQueueCount = useConciergeQueueBadgeCount(reloadToken);
  const [conciergeQueueLiveCount, setConciergeQueueLiveCount] = useState<number | null>(null);
  const conciergeBadge = conciergeQueueBadge(conciergeQueueLiveCount ?? conciergeQueueCount);
  const basketQueueCount = useBasketBillingQueueCount(reloadToken);
  const [basketQueueLiveCount, setBasketQueueLiveCount] = useState<number | null>(null);
  const basketBadge = conciergeQueueBadge(
    (basketsActive ? basketQueueLiveCount : null) ?? basketQueueCount,
  );

  const cashRefundTransactions = refundTransactions.filter(
    (refund) => refund.payment_method !== CREDIT_TRANSFER_METHOD,
  );

  const deferredSearch = useDeferredValue(filters.search);
  const effectiveFilters = useMemo(
    () => ({ ...filters, search: deferredSearch }),
    [filters, deferredSearch],
  );

  const syncQuery = useCallback(
    (patch: Record<string, string | null | undefined>, options: { replace?: boolean } = {}) => {
      setSearchParams(() => buildSearchParams(liveSearchParams(), patch), {
        replace: options.replace ?? true,
      });
    },
    [setSearchParams],
  );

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

  const selectedCreateQuote = useMemo(
    () => quotes.find((quote) => quote.id === createForm.quoteId) ?? null,
    [quotes, createForm.quoteId],
  );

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
  const invoiceParamRef = useRef(invoiceParam);
  useEffect(() => {
    invoiceParamRef.current = invoiceParam;
  }, [invoiceParam]);
  const pendingInvoiceRef = useRef<{ id: string; from: string } | null>(null);

  const showInvoice = useCallback(
    (invoiceId: string, patch: Record<string, string | null> = {}) => {
      pendingInvoiceRef.current = { id: invoiceId, from: invoiceParamRef.current };
      dispatchWorkspaceState({ selectedInvoiceId: invoiceId });
      syncQuery({ ...patch, invoice: invoiceId }, { replace: false });
    },
    [syncQuery],
  );

  useEffect(() => {
    const pending = pendingInvoiceRef.current;
    if (selectedInvoiceId === invoiceParam) {
      pendingInvoiceRef.current = null;
      return;
    }
    if (pending && pending.id === selectedInvoiceId && pending.from === invoiceParam) return;
    pendingInvoiceRef.current = null;
    dispatchWorkspaceState({ selectedInvoiceId: invoiceParam });
  }, [invoiceParam, selectedInvoiceId]);

  const financial = useInvoiceFinancialActions({
    detail,
    canManage: access.canManage,
    formatMoney,
    onDetailUpdated: (updated) => dispatchWorkspaceState({ detail: updated }),
    onReload: () => setReloadToken((current) => current + 1),
  });

  const dialogs = useInvoiceDialogActions({
    workspaceState,
    dispatchWorkspaceState,
    uiState,
    dispatchInvoiceUiState,
    filters,
    selectedCreateQuote,
    canManage: access.canManage,
    userRole: user?.role,
    text,
    syncQuery,
    showInvoice,
  });

  const { resetLoadedInvoiceRef } = useInvoicesPageData({
    searchParams,
    setSearchParams,
    syncQuery,
    canView: access.canView,
    canAccounting: access.canAccounting,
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
    syncFinancialForDetail: financial.syncForDetail,
    resetDetailTransactionForms: financial.resetDetailTransactionForms,
    setStatusConfirmation: dialogs.setStatusConfirmation,
    setStornoConfirmOpen: dialogs.setStornoConfirmOpen,
    setDunningOverrideReason: dialogs.setDunningOverrideReason,
  });

  const lineCommentsEditable = Boolean(
    detail && access.canCreate && detail.status === "draft" && !isInvoiceReleased(detail),
  );

  const openInvoice = useCallback(
    (invoiceId: string) => {
      showInvoice(invoiceId);
    },
    [showInvoice],
  );

  function handleCloseDetailSheet() {
    dispatchWorkspaceState({
      selectedInvoiceId: "",
      detail: null,
      dunningEvents: [],
      detailError: null,
    });
    resetLoadedInvoiceRef();
    setInvoiceUiField("dunningForm", { note: "" });
    setInvoiceUiField("dunningError", null);
    dialogs.setDunningOverrideReason("");
    setInvoiceUiField("visibilityError", null);
    setInvoiceUiField("payerError", null);
    dialogs.setInvoicePdfPreview(null);
    financial.syncForDetail(null);
    financial.resetDetailTransactionForms();
    syncQuery({ invoice: null }, { replace: false });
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
  const counterpartyDetail = isCounterpartyInvoice(detail);
  const payerSectionTitle =
    paidByOther || counterpartyDetail ? text.payerRole : t.revenue_invoices_current_payer;

  return (
    <>
      <div className="space-y-5">
        <PageHeader
          title={t.invoices_title}
          actions={
            <>
              {access.canCreate && !datevActive ? (
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => {
                    clearApiCache();
                    setReloadToken((current) => current + 1);
                    setImportOpen(true);
                  }}
                >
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
                    setInvoiceUiField("createForm", blankCreateForm(filters.quoteId));
                    setInvoiceUiField("createError", null);
                    setInvoiceUiField("createOpen", true);
                  }}
                >
                  <Plus className="mr-2 size-4" />
                  {lang === "de" ? "Ausgangsrechnung" : "Исходящий счёт"}
                </Button>
              ) : null}
            </>
          }
        />

        <IssuerTaxRegistrationBanner refreshKey={reloadToken} />

        <InvoicesSourceTabs
          activeSource={activeSource}
          userRole={user?.role}
          datevActive={datevActive}
          incomingActive={incomingActive}
          settlementsActive={settlementsActive}
          conciergeActive={conciergeActive}
          basketsActive={basketsActive}
          basketBadge={basketBadge}
          conciergeBadge={conciergeBadge}
          onSyncQuery={syncQuery}
        />

        {datevActive || datevEverActive ? (
          <Suspense fallback={datevActive ? <LoadingState label={t.common_loading} /> : null}>
            <LazyDatevWorkspace
              active={datevActive}
              demo={datevDemo}
              onConnection={canStaffPath("/admin/datev") ? () => staffGo("/admin/datev") : undefined}
              onModeChange={(demo) => syncQuery({ datev_mode: demo ? "demo" : null })}
            />
          </Suspense>
        ) : null}

        {incomingActive ? (
          <Suspense fallback={<LoadingState label={t.common_loading} />}>
            <LazyIncomingInvoices
              key={`${filters.patientId}:${filters.orderId}`}
              canManage={access.canManage}
              patientId={filters.patientId}
              orderId={filters.orderId}
              reloadToken={reloadToken}
              onChanged={() => {
                clearApiCache("/invoices/accounting-ledger");
                setReloadToken((current) => current + 1);
              }}
            />
          </Suspense>
        ) : null}

        {settlementsActive ? (
          <Suspense fallback={<LoadingState label={t.common_loading} />}>
            <LazyTerminationSettlementQueue
              onOpenInvoice={(invoiceId) =>
                syncQuery({ source: null, invoice: invoiceId }, { replace: false })
              }
            />
          </Suspense>
        ) : null}

        {conciergeActive ? (
          <Suspense fallback={<LoadingState label={t.common_loading} />}>
            <LazyConciergeBillingQueue
              initialPatientId={filters.patientId}
              reloadToken={reloadToken}
              onCount={setConciergeQueueLiveCount}
              onOpenInvoice={openInvoice}
              onChanged={() => {
                clearApiCache("/invoices");
                setReloadToken((current) => current + 1);
              }}
            />
          </Suspense>
        ) : null}

        {basketsActive ? (
          <Suspense fallback={<LoadingState label={t.common_loading} />}>
            <LazyBasketBillingQueue reloadToken={reloadToken} onCount={setBasketQueueLiveCount} />
          </Suspense>
        ) : null}

        <div
          hidden={
            datevActive || incomingActive || settlementsActive || conciergeActive || basketsActive
          }
          className="space-y-5"
        >
          <InvoicesListSection
            invoices={invoices}
            invoicePage={invoicePage}
            invoiceTotal={invoiceTotal}
            invoiceTotalPages={invoiceTotalPages}
            listBusy={listBusy}
            listError={listError}
            optionsError={optionsError}
            filters={filters}
            patients={patients}
            orders={orders}
            quotes={quotes}
            filteredOrders={filteredOrders}
            filteredQuotes={filteredQuotes}
            createdWithinDays={createdWithinDays}
            openAdvances={openAdvances}
            anyQuickFilterActive={anyQuickFilterActive}
            selectedInvoiceId={selectedInvoiceId}
            canCreate={access.canCreate}
            text={text}
            locale={locale}
            formatMoney={formatMoney}
            onFiltersChange={setFilters}
            onPageChange={(nextValue) =>
              dispatchWorkspaceState((current) => ({
                invoicePage:
                  typeof nextValue === "function" ? nextValue(current.invoicePage) : nextValue,
              }))
            }
            onSyncQuery={syncQuery}
            onRefresh={() => setReloadToken((current) => current + 1)}
            onOpenInvoice={openInvoice}
            onOpenCreate={() => setInvoiceUiField("createOpen", true)}
          />
        </div>

        <div
          hidden={datevActive || settlementsActive || conciergeActive || basketsActive}
          className="space-y-5"
        >
          {access.canAccounting ? (
            <AccountingLedgerSection
              accountingLedger={accountingLedger}
              accountingBusy={accountingBusy}
              accountingError={accountingError}
              accountingYear={accountingYear}
              accountingCurrency={accountingCurrency}
              currentYear={currentYear}
              text={text}
              locale={locale}
              formatMoney={formatMoney}
              onAccountingYearChange={(accountingYear) =>
                dispatchWorkspaceState({ accountingYear })
              }
              onAccountingCurrencyChange={setAccountingCurrency}
              onAccountingError={(accountingError) =>
                dispatchWorkspaceState({ accountingError })
              }
              onRefresh={() => setReloadToken((current) => current + 1)}
              onOpenInvoice={openInvoice}
              onOpenAccountingEntry={dialogs.openAccountingEntry}
              onOpenAccountingOriginal={(documentId) =>
                void dialogs.openAccountingOriginal(documentId)
              }
            />
          ) : null}
        </div>
      </div>

      <InvoicePageOverlays
        importOpen={importOpen}
        patients={patients}
        orders={orders}
        filters={filters}
        optionsError={optionsError}
        onCloseImport={() => setImportOpen(false)}
        onImportCreated={() => {
          setImportOpen(false);
          clearApiCache();
          setFilters((current) => ({ ...current, patientId: "", orderId: "", quoteId: "" }));
          setReloadToken((current) => current + 1);
          syncQuery(
            { source: "incoming", invoice: null, patient: null, order: null, quote: null },
            { replace: false },
          );
        }}
        createOpen={createOpen}
        createBusy={createBusy}
        createError={createError}
        optionsBusy={optionsBusy}
        createForm={createForm}
        createDefaultDueDate={createDefaultDueDate}
        quotes={quotes}
        filteredQuotes={filteredQuotes}
        selectedCreateQuote={selectedCreateQuote}
        canCreate={access.canCreate}
        canManage={access.canManage}
        canViewOrders={canViewOrders}
        onCreateOpenChange={(value) => setInvoiceUiField("createOpen", value)}
        onCreateFormChange={(value) => setInvoiceUiField("createForm", value)}
        onCreateErrorChange={(value) => setInvoiceUiField("createError", value)}
        onCreateSubmit={dialogs.handleCreateInvoice}
        onCreateRetry={() => {
          setInvoiceUiField("createError", null);
          clearApiCache();
          setReloadToken((current) => current + 1);
        }}
        onCreateOpenInvoice={(invoiceId) => {
          setInvoiceUiField("createForm", blankCreateForm(filters.quoteId));
          setInvoiceUiField("createError", null);
          showInvoice(invoiceId, { create: null });
        }}
        onCounterpartyCreated={(created) => {
          clearApiCache();
          setInvoiceUiField("createOpen", false);
          setReloadToken((current) => current + 1);
          showInvoice(created.id, { create: null });
        }}
        selectedInvoiceId={selectedInvoiceId}
        detailSheetProps={{
          dirty: financial.detailHasUnsavedInput,
          detailBusy,
          detailError,
          detail,
          text,
          locale,
          formatMoney,
          onClose: handleCloseDetailSheet,
          headerProps: {
            counterpartyDetail,
            canCreate: access.canCreate,
            canManage: access.canManage,
            canViewOrders,
            invoicePdfPreviewBusy: dialogs.invoicePdfPreviewBusy,
            onOpenPdfPreview: (invoice) => void dialogs.handleOpenInvoicePdfPreview(invoice),
            onDetailError: (detailError) => dispatchWorkspaceState({ detailError }),
            onOpenStatusDialog: dialogs.openStatusDialog,
            onOpenDraftEditor: () => dialogs.setDraftEditorOpen(true),
            onOpenDraftDelete: () => {
              dialogs.setDraftDeleteError(null);
              dialogs.setDraftDeleteOpen(true);
            },
            onDetailUpdated: (updated) => {
              dispatchWorkspaceState({ detail: updated });
              financial.syncForDetail(updated);
            },
            onReload: () => setReloadToken((current) => current + 1),
            onInternalNoteDirtyChange: financial.setInternalNoteDirty,
          },
          paymentsProps: {
            counterpartyDetail,
            canManage: access.canManage,
            paymentTransactions,
            paymentForm: financial.paymentForm,
            paymentBusy: financial.paymentBusy,
            paymentError: financial.paymentError,
            paymentDateRefused: financial.paymentDateRefused,
            paymentSplit: financial.paymentSplit,
            paymentSplitShown: financial.paymentSplitShown,
            paymentSplitInvalid: financial.paymentSplitInvalid,
            offeredPaymentAccounts: financial.offeredPaymentAccounts,
            paymentAccountId: financial.paymentAccountId,
            overpaymentAcceptedFor: financial.overpaymentAcceptedFor,
            editingPaymentId: financial.editingPaymentId,
            reversingPaymentId: financial.reversingPaymentId,
            reversalNote: financial.reversalNote,
            onPaymentFormChange: financial.setPaymentForm,
            onPaymentDateRefusedChange: financial.setPaymentDateRefused,
            onPaymentSplitChange: financial.setPaymentSplit,
            onPickedPaymentAccountIdChange: financial.setPickedPaymentAccountId,
            onOverpaymentAcceptedForChange: financial.setOverpaymentAcceptedFor,
            onRecordPayment: () => void financial.handleRecordPayment(),
            onEditingPaymentIdChange: financial.setEditingPaymentId,
            onPaymentCorrectionDirtyChange: financial.setPaymentCorrectionDirty,
            onReversingPaymentIdChange: financial.setReversingPaymentId,
            onReversalNoteChange: financial.setReversalNote,
            onCorrectPayment: (paymentId, payload) =>
              void financial.handleCorrectPayment(paymentId, payload),
            onReversePayment: (paymentId) => void financial.handleReversePayment(paymentId),
          },
          creditRefundProps: {
            counterpartyDetail,
            canManage: access.canManage,
            creditNoteTransactions,
            creditNoteForm: financial.creditNoteForm,
            creditNoteLimitGross: financial.creditNoteLimitGross,
            creditNoteSelection: financial.creditNoteSelection,
            creditNotePreview: financial.creditNotePreview,
            creditNoteBusy: financial.creditNoteBusy,
            creditNoteError: financial.creditNoteError,
            creditNoteNotice: financial.creditNoteNotice,
            reversingCreditNoteId: financial.reversingCreditNoteId,
            creditNoteReversalReason: financial.creditNoteReversalReason,
            cashRefundTransactions,
            refundForm: financial.refundForm,
            refundBusy: financial.refundBusy,
            refundError: financial.refundError,
            refundDateRefused: financial.refundDateRefused,
            refundProblem: financial.refundProblem,
            reversingRefundId: financial.reversingRefundId,
            refundReversalReason: financial.refundReversalReason,
            prepaymentInvoiceId: financial.prepaymentInvoiceId,
            prepaymentAmount: financial.prepaymentAmount,
            prepaymentBusy: financial.prepaymentBusy,
            prepaymentError: financial.prepaymentError,
            advanceRestBusy: financial.advanceRestBusy,
            advanceRestError: financial.advanceRestError,
            onCreditNoteFormChange: financial.setCreditNoteForm,
            onCreateCreditNote: () => void financial.handleCreateCreditNote(),
            onCreditNoteError: financial.setCreditNoteError,
            onReversingCreditNoteIdChange: financial.setReversingCreditNoteId,
            onCreditNoteReversalReasonChange: financial.setCreditNoteReversalReason,
            onReverseCreditNote: (creditNoteId) =>
              void financial.handleReverseCreditNote(creditNoteId),
            onRefundFormChange: financial.setRefundForm,
            onRefundDateRefusedChange: financial.setRefundDateRefused,
            onRecordRefund: () => void financial.handleRecordRefund(),
            onReversingRefundIdChange: financial.setReversingRefundId,
            onRefundReversalReasonChange: financial.setRefundReversalReason,
            onReverseRefund: (refundId) => void financial.handleReverseRefund(refundId),
            onPrepaymentInvoiceIdChange: financial.setPrepaymentInvoiceId,
            onPrepaymentAmountChange: financial.setPrepaymentAmount,
            onApplyPrepayment: () => void financial.handleApplyPrepayment(),
            onReleasePrepayment: (allocationId) =>
              void financial.handleReleasePrepayment(allocationId),
            onCloseAdvanceRest: () => void financial.handleCloseAdvanceRest(),
            onReload: () => setReloadToken((current) => current + 1),
          },
          contextProps: {
            counterpartyDetail,
            paidByOther,
            payerSectionTitle,
            canManage: access.canManage,
            canEditPayer: access.canEditPayer,
            onOpenVisibilityDialog: () => setInvoiceUiField("visibilityDialogOpen", true),
            onOpenPayerDialog: () => setInvoiceUiField("payerDialogOpen", true),
          },
          tablesProps: {
            dunningEvents,
            canManage: access.canManage,
            dunningBlockKey: dialogs.dunningBlockKey,
            dunningError,
            dunningDialogOpen,
            dunningDeadline: dialogs.dunningDeadline,
            canOverrideDunningDeadline: dialogs.canOverrideDunningDeadline,
            canCreateDunning: dialogs.canCreateDunning,
            dunningActionLabel: dialogs.dunningActionLabel,
            lineCommentsEditable,
            onReload: () => setReloadToken((current) => current + 1),
            onDunningError: (value) => setInvoiceUiField("dunningError", value),
            onOpenDunningDialog: () => {
              setInvoiceUiField("dunningError", null);
              setInvoiceUiField("dunningDialogOpen", true);
            },
            onSaveLineComment: dialogs.handleSaveLineComment,
          },
        }}
        invoicePdfPreview={dialogs.invoicePdfPreview}
        pdfPreviewProps={{
          detail,
          text,
          onClose: () => dialogs.setInvoicePdfPreview(null),
          onDetailError: (detailError) => dispatchWorkspaceState({ detailError }),
        }}
        dunningDialogProps={{
          open: dunningDialogOpen,
          detail,
          detailBusy,
          dunningBusy,
          dunningError,
          dunningForm,
          dunningBlockKey: dialogs.dunningBlockKey,
          nextDunning: dialogs.nextDunning,
          dunningDeadline: dialogs.dunningDeadline,
          canOverrideDunningDeadline: dialogs.canOverrideDunningDeadline,
          dunningOverrideReason: dialogs.dunningOverrideReason,
          dunningOverrideReady: dialogs.dunningOverrideReady,
          canCreateDunning: dialogs.canCreateDunning,
          dunningActionLabel: dialogs.dunningActionLabel,
          text,
          formatMoney,
          onOpenChange: (value) => setInvoiceUiField("dunningDialogOpen", value),
          onDunningErrorChange: (value) => setInvoiceUiField("dunningError", value),
          onDunningFormChange: (value) => setInvoiceUiField("dunningForm", value),
          onDunningOverrideReasonChange: dialogs.setDunningOverrideReason,
          onReload: () => setReloadToken((current) => current + 1),
          onCreateDunning: () => void dialogs.handleCreateDunning(),
        }}
        draftEditorOpen={dialogs.draftEditorOpen}
        canEditPayer={access.canEditPayer}
        onDraftEditorOpenChange={dialogs.setDraftEditorOpen}
        onOpenPayerFromDraftEditor={() => setInvoiceUiField("payerDialogOpen", true)}
        onDraftEditorSaved={() => setReloadToken((current) => current + 1)}
        draftDeleteDialogProps={{
          open: dialogs.draftDeleteOpen,
          detail,
          busy: dialogs.draftDeleteBusy,
          error: dialogs.draftDeleteError,
          formatMoney,
          onOpenChange: dialogs.setDraftDeleteOpen,
          onConfirmDelete: () => void dialogs.handleDeleteDraft(),
        }}
        statusDialogProps={{
          open: statusDialogOpen,
          detail,
          canManage: access.canManage,
          statusForm,
          statusOpenedForm: dialogs.statusOpenedForm,
          statusBusy,
          statusError,
          statusDirty: dialogs.statusDirty,
          statusFormProblem: dialogs.statusFormProblem,
          statusNotesLocked: dialogs.statusNotesLocked,
          stornoConfirmOpen: dialogs.stornoConfirmOpen,
          stornoNeedsConfirmation: dialogs.stornoNeedsConfirmation,
          statusConfirmation: dialogs.statusConfirmation,
          text,
          onOpenChange: dialogs.setStatusDialogOpen,
          onStatusFormChange: (value) => setInvoiceUiField("statusForm", value),
          onStornoConfirmOpenChange: dialogs.setStornoConfirmOpen,
          onSaveStatus: (confirmed) => void dialogs.handleSaveStatus(confirmed),
        }}
        visibilityDialogProps={{
          open: visibilityDialogOpen,
          dirty: dialogs.visibilityDirty,
          canManage: access.canManage,
          visibilityForm,
          visibilityBusy,
          visibilityError,
          onOpenChange: (value) => setInvoiceUiField("visibilityDialogOpen", value),
          onVisibilityFormChange: (value) => setInvoiceUiField("visibilityForm", value),
          onSaveVisibility: () => void dialogs.handleSaveVisibility(),
        }}
        payerDialogProps={{
          open: payerDialogOpen,
          dirty: dialogs.payerDirty,
          detail,
          counterpartyDetail,
          payerSectionTitle,
          canManage: access.canManage,
          canEditPayer: access.canEditPayer,
          payerForm,
          payerBusy,
          payerError,
          text,
          onOpenChange: (value) => setInvoiceUiField("payerDialogOpen", value),
          onPayerFormChange: (value) => setInvoiceUiField("payerForm", value),
          onSavePayer: () => void dialogs.handleSavePayer(),
        }}
      />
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
  const { t } = useLang();

  if (user?.role === "patient") {
    return (
      <Suspense fallback={<LoadingState label={t.common_loading} />}>
        <LazyPatientInvoicesPage />
      </Suspense>
    );
  }

  return <StaffInvoicesPage />;
}
