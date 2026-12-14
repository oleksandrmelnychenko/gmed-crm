import { startTransition, useEffect, useMemo, useReducer, useState, type FormEvent } from "react";
import { LoaderCircle, RefreshCw, Upload } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Button, buttonVariants } from "@/components/ui/button";
import {
  Banner,
  PageHeader,
  SuccessBanner,
  TabLoader,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { usePortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import {
  fetchPortalAccountStatement,
  fetchPortalInvoiceCreditNotes,
  fetchPortalInvoiceDetail,
  fetchPortalInvoiceDunningLetters,
  fetchPortalInvoicePayments,
  fetchPortalInvoiceRefunds,
  fetchPortalInvoices,
  fetchPortalMolliePaymentStatus,
  startPortalMolliePayment,
  uploadPortalPaymentProof,
} from "@/pages/patients/data/portal-api";
import {
  portalInvoiceIsThirdParty,
  portalInvoiceNeedsPaymentProof,
  portalInvoiceNothingToPay,
  portalInvoicePaidByRepresentative,
  portalMollieReturnNotice,
  portalOwnOpenBalances,
  portalStatementAvailableCredit,
  portalStatementSplit,
  usePortalLabels,
  type PortalMollieStatus,
} from "@/pages/patients/model/portal-shared";

import {
  INITIAL_PATIENT_INVOICES_STATE,
  PORTAL_INVOICE_REALTIME_EVENTS,
  formatPortalCountLabel,
  invoiceAmountsVisible,
  invoicePdfVisible,
  patientInvoicesReducer,
  portalAccountStateLabel,
  portalInvoiceCreditLine,
  portalInvoicesText,
  portalPaymentMethodLabel,
  portalUploadProblemMessage,
  type MollieReturnBanner,
} from "./model/portal-invoices-model";
import { portalUploadProblem } from "./model/portal-upload-types";
import { PortalStatCard as StatCard } from "./ui/portal-page-layout";
import { PortalInvoiceAccountStatementSection } from "./ui/sections/portal-invoice-account-statement";
import { PortalInvoiceDetailSheet } from "./ui/sections/portal-invoice-detail-sheet";
import { PortalInvoiceListSection } from "./ui/sections/portal-invoice-list-section";
import { PortalInvoicePaymentProofDialog } from "./ui/sections/portal-invoice-payment-proof-dialog";

export {
  portalAccountStateLabel,
  portalInvoiceCreditLine,
  portalInvoicesText,
  portalPaymentMethodLabel,
};

export function PatientInvoicesPage() {
  const { portalLang, ptx } = usePortalLang();
  const copy = portalInvoicesText(portalLang);
  const { formatPortalCurrency } = usePortalLabels(portalLang);
  const [accountStatementCurrency, setAccountStatementCurrency] = useState("");
  const [invoicesState, dispatchInvoicesState] = useReducer(
    patientInvoicesReducer,
    INITIAL_PATIENT_INVOICES_STATE,
  );
  const {
    accountStatement,
    detail,
    detailPayments,
    detailCreditNotes,
    detailRefunds,
    detailDunningLetters,
    detailBusy,
    detailError,
    detailActionError,
    error,
    invoices,
    loading,
    notice,
    refreshing,
    selectedInvoiceId,
    uploadBusy,
    uploadError,
    uploadFile,
    uploadNote,
    uploadOpen,
    version,
  } = invoicesState;

  useRealtimeSubscription(PORTAL_INVOICE_REALTIME_EVENTS, (event) => {
    clearApiCache("/me/invoices");
    clearApiCache("/me/account-statement");
    if (event.entity_type === "invoice") {
      clearApiCache(`/me/invoices/${event.entity_id}`);
      clearApiCache(`/me/invoices/${event.entity_id}/payments`);
      clearApiCache(`/me/invoices/${event.entity_id}/credit-notes`);
      clearApiCache(`/me/invoices/${event.entity_id}/refunds`);
    }
    if (selectedInvoiceId) {
      clearApiCache(`/me/invoices/${selectedInvoiceId}`);
      clearApiCache(`/me/invoices/${selectedInvoiceId}/payments`);
      clearApiCache(`/me/invoices/${selectedInvoiceId}/credit-notes`);
      clearApiCache(`/me/invoices/${selectedInvoiceId}/refunds`);
    }
    dispatchInvoicesState((current) => ({ version: current.version + 1 }));
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchInvoicesState((current) => ({
        refreshing: !current.loading,
        error: "",
      }));

      try {
        const [rows, statement] = await Promise.all([
          fetchPortalInvoices(),
          fetchPortalAccountStatement(accountStatementCurrency || undefined).catch(() => null),
        ]);
        if (cancelled) return;
        startTransition(() => {
          if (statement && !accountStatementCurrency) {
            setAccountStatementCurrency(statement.currency);
          }
          dispatchInvoicesState((current) => ({
            invoices: rows,
            accountStatement: statement,
            error: "",
            selectedInvoiceId:
              current.selectedInvoiceId &&
              rows.some((item) => item.id === current.selectedInvoiceId)
                ? current.selectedInvoiceId
                : "",
            loading: false,
            refreshing: false,
          }));
        });
      } catch (err) {
        if (cancelled) return;
        dispatchInvoicesState({
          error: err instanceof Error ? err.message : copy.failedToLoadInvoices,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [accountStatementCurrency, copy.failedToLoadInvoices, version]);

  useEffect(() => {
    if (!selectedInvoiceId) {
      dispatchInvoicesState({
        detail: null,
        detailPayments: [],
        detailCreditNotes: [],
        detailRefunds: [],
        detailDunningLetters: [],
        detailError: "",
        detailActionError: "",
      });
      return;
    }

    let cancelled = false;

    async function loadDetail() {
      dispatchInvoicesState({ detailBusy: true, detailActionError: "" });
      try {
        const invoice = await fetchPortalInvoiceDetail(selectedInvoiceId);
        const [payments, creditNotes, refunds, dunningLetters] = await Promise.all([
          invoiceAmountsVisible(invoice)
            ? fetchPortalInvoicePayments(selectedInvoiceId).then((response) => response.items)
            : Promise.resolve([]),
          fetchPortalInvoiceCreditNotes(selectedInvoiceId).then((response) => response.items),
          invoiceAmountsVisible(invoice)
            ? fetchPortalInvoiceRefunds(selectedInvoiceId).then((response) => response.items)
            : Promise.resolve([]),
          invoicePdfVisible(invoice)
            ? fetchPortalInvoiceDunningLetters(selectedInvoiceId)
                .then((response) => (Array.isArray(response?.items) ? response.items : []))
                .catch(() => [])
            : Promise.resolve([]),
        ]);
        if (cancelled) return;
        dispatchInvoicesState({
          detail: invoice,
          detailPayments: payments,
          detailCreditNotes: creditNotes,
          detailRefunds: refunds,
          detailDunningLetters: dunningLetters,
          detailError: "",
          detailActionError: "",
          detailBusy: false,
        });
      } catch (err) {
        if (cancelled) return;
        dispatchInvoicesState({
          detailError: err instanceof Error ? err.message : copy.failedToLoadDetail,
          detailBusy: false,
        });
      }
    }

    void loadDetail();
    return () => {
      cancelled = true;
    };
  }, [copy.failedToLoadDetail, selectedInvoiceId, version]);

  const totalBalance = useMemo(() => {
    const totals = portalOwnOpenBalances(invoices);
    return (
      [...totals]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([currency, amount]) => formatPortalCurrency(amount, currency))
        .join(" · ") || formatPortalCurrency(0)
    );
  }, [formatPortalCurrency, invoices]);

  const statementSplit = useMemo(
    () => portalStatementSplit(accountStatement?.items ?? []),
    [accountStatement],
  );
  const hiddenAmountCount = useMemo(
    () =>
      invoices.filter((item) => !portalInvoiceIsThirdParty(item) && !invoiceAmountsVisible(item))
        .length,
    [invoices],
  );
  const overdueCount = useMemo(
    () =>
      invoices.filter(
        (item) =>
          item.status === "overdue" &&
          !portalInvoiceIsThirdParty(item) &&
          !portalInvoiceNothingToPay(item),
      ).length,
    [invoices],
  );
  const proofPendingCount = useMemo(
    () => invoices.filter(portalInvoiceNeedsPaymentProof).length,
    [invoices],
  );
  const detailIsThirdParty = Boolean(
    detail &&
      (portalInvoiceIsThirdParty(detail) ||
        invoices.some((item) => item.id === detail.id && portalInvoiceIsThirdParty(item))),
  );
  const detailListItem = detail ? invoices.find((item) => item.id === detail.id) ?? null : null;
  const detailPaidByRepresentative = Boolean(
    detailListItem && portalInvoicePaidByRepresentative(detailListItem),
  );

  const [payBusyId, setPayBusyId] = useState("");
  const [mollieReturnBanner, setMollieReturnBanner] = useState<MollieReturnBanner | null>(null);
  const [molliePollNonce, setMolliePollNonce] = useState(0);

  async function payOnline(invoiceId: string) {
    if (payBusyId) return;
    setPayBusyId(invoiceId);
    setMollieReturnBanner(null);
    dispatchInvoicesState({ error: "", notice: "" });
    try {
      const started = await startPortalMolliePayment(invoiceId);
      window.location.assign(started.checkout_url);
    } catch (reason) {
      setPayBusyId("");
      const code =
        reason && typeof reason === "object" && "body" in reason
          ? (reason as { body?: { code?: unknown } }).body?.code
          : null;
      dispatchInvoicesState({
        error:
          code === "mollie_payment_in_progress"
            ? ptx({
                de: "Für diese Rechnung wird bereits eine Online-Zahlung bearbeitet.",
                ru: "По этому счёту онлайн-оплата уже обрабатывается.",
                en: "An online payment for this invoice is already in progress.",
                es: "Ya hay un pago en línea en curso para esta factura.",
              })
            : ptx({
                de: "Die Online-Zahlung ist gerade nicht möglich. Bitte später erneut versuchen.",
                ru: "Онлайн-оплата сейчас недоступна. Повторите попытку позже.",
                en: "Online payment is currently unavailable. Please try again later.",
                es: "El pago en línea no está disponible en este momento. Inténtelo de nuevo más tarde.",
              }),
      });
    }
  }

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const paymentId = params.get("mollie");
    const invoiceId = params.get("invoice");
    if (!paymentId || !invoiceId) return;
    let cancelled = false;
    dispatchInvoicesState({ selectedInvoiceId: invoiceId });
    void (async () => {
      let status: PortalMollieStatus | string = "unknown";
      let bookingProblem: string | null = null;
      let anySucceeded = false;
      for (let attempt = 0; attempt < 4 && !cancelled; attempt += 1) {
        try {
          const result = await fetchPortalMolliePaymentStatus(invoiceId, paymentId);
          anySucceeded = true;
          status = result.status;
          bookingProblem = result.booking_problem ?? null;
        } catch {
          status = anySucceeded ? "unknown" : "error";
          bookingProblem = null;
        }
        if (!["open", "pending", "authorized", "unknown", "error"].includes(status)) break;
        if (attempt < 3) {
          await new Promise((resolve) => window.setTimeout(resolve, 2000));
        }
      }
      if (cancelled) return;
      if (status !== "error") {
        params.delete("mollie");
        params.delete("invoice");
        const rest = params.toString();
        window.history.replaceState(
          window.history.state,
          "",
          `${window.location.pathname}${rest ? `?${rest}` : ""}`,
        );
      }
      setMollieReturnBanner({
        ...portalMollieReturnNotice(status, portalLang, bookingProblem),
        retryable: status === "error",
      });
      clearApiCache("/me/invoices");
      clearApiCache("/me/account-statement");
      clearApiCache(`/me/invoices/${invoiceId}`);
      dispatchInvoicesState((current) => ({
        version: current.version + 1,
      }));
    })();
    return () => {
      cancelled = true;
    };
  }, [molliePollNonce]);

  async function handlePaymentProofUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail) return;
    if (!uploadFile) {
      dispatchInvoicesState({ uploadError: copy.chooseFileFirst });
      return;
    }
    const problem = portalUploadProblem(uploadFile);
    if (problem) {
      dispatchInvoicesState({ uploadError: portalUploadProblemMessage(problem, portalLang) });
      return;
    }

    dispatchInvoicesState({ uploadBusy: true, uploadError: "", notice: "" });

    try {
      const formData = new FormData();
      formData.set("file", uploadFile);
      if (detail.order_id) {
        formData.set("order_id", detail.order_id);
      }
      formData.set("invoice_id", detail.id);
      formData.set("upload_kind", "payment_proof");
      formData.set("auto_name", `${copy.paymentProof} ${detail.invoice_number}`);
      if (uploadNote.trim()) {
        formData.set("notes", uploadNote.trim());
      }

      await uploadPortalPaymentProof(formData);
      clearApiCache("/me/invoices");
      clearApiCache("/me/account-statement");
      clearApiCache(`/me/invoices/${detail.id}`);
      dispatchInvoicesState((current) => ({
        notice: copy.proofUploadedNotice,
        uploadOpen: false,
        uploadFile: null,
        uploadNote: "",
        uploadBusy: false,
        version: current.version + 1,
      }));
    } catch (err) {
      dispatchInvoicesState({
        uploadError: err instanceof Error ? err.message : copy.failedToUploadProof,
        uploadBusy: false,
      });
    }
  }

  if (loading) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  const availableCredit = accountStatement
    ? portalStatementAvailableCredit(accountStatement.summary)
    : null;
  const availableCreditTotal = availableCredit
    ? availableCredit.advance + availableCredit.overpayment
    : 0;
  const formattedAvailableCredit = formatPortalCurrency(
    availableCreditTotal,
    accountStatement?.currency,
  );
  const outstandingCreditNote =
    availableCreditTotal > 0.004
      ? ptx({
          de: `Guthaben ${formattedAvailableCredit} verfügbar – die Buchhaltung verrechnet es mit einer Rechnung`,
          ru: `Доступно ${formattedAvailableCredit} переплаты/предоплаты – бухгалтерия зачтёт её в счёт`,
          en: `${formattedAvailableCredit} credit/advance available – billing will apply it to an invoice`,
          es: `Saldo/anticipo disponible de ${formattedAvailableCredit}: contabilidad lo aplicará a una factura`,
        })
      : undefined;

  return (
    <div className="w-full min-w-0 space-y-3">
      <PageHeader
        title={copy.myInvoices}
        actions={
          <>
            <StaffLink
              to="/documents"
              data-slot="button"
              data-variant="outline"
              className={cn(
                buttonVariants({ variant: "outline" }),
                tokens.control.primaryButton,
                "min-h-11 sm:min-h-9",
              )}
            >
              <Upload className="size-4" />
              {copy.openDocuments}
            </StaffLink>
            <Button
              variant="outline"
              className={cn(
                tokens.control.primaryButton,
                "min-h-11 sm:min-h-9 pointer-coarse:min-h-11",
              )}
              onClick={() => {
                setMollieReturnBanner(null);
                clearApiCache("/me/invoices");
                clearApiCache("/me/account-statement");
                if (selectedInvoiceId) {
                  clearApiCache(`/me/invoices/${selectedInvoiceId}`);
                  clearApiCache(`/me/invoices/${selectedInvoiceId}/payments`);
                  clearApiCache(`/me/invoices/${selectedInvoiceId}/credit-notes`);
                  clearApiCache(`/me/invoices/${selectedInvoiceId}/refunds`);
                }
                setMolliePollNonce((current) => current + 1);
                dispatchInvoicesState((current) => ({ version: current.version + 1 }));
              }}
            >
              {refreshing ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <RefreshCw className="size-4" />
              )}
              {copy.refresh}
            </Button>
          </>
        }
      />

      {mollieReturnBanner ? (
        mollieReturnBanner.tone === "success" ? (
          <SuccessBanner>{mollieReturnBanner.text}</SuccessBanner>
        ) : (
          <Banner tone={mollieReturnBanner.tone === "error" ? "error" : "warning"}>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>{mollieReturnBanner.text}</span>
              {mollieReturnBanner.retryable ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="min-h-11 gap-1.5 rounded-md px-3 text-xs sm:h-7 sm:min-h-0 sm:px-2.5 pointer-coarse:min-h-11"
                  data-testid="portal-mollie-poll-retry"
                  onClick={() => {
                    setMollieReturnBanner(null);
                    clearApiCache("/me/invoices");
                    clearApiCache("/me/account-statement");
                    setMolliePollNonce((current) => current + 1);
                    dispatchInvoicesState((current) => ({ version: current.version + 1 }));
                  }}
                >
                  <RefreshCw className="size-3.5" />
                  {copy.refresh}
                </Button>
              ) : null}
            </div>
          </Banner>
        )
      ) : null}
      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      {error ? <Banner tone="error">{error}</Banner> : null}

      <section className="grid grid-cols-2 gap-2 md:grid-cols-3 md:gap-3">
        <StatCard label={copy.visibleInvoices} value={String(invoices.length)} />
        <StatCard
          className="order-first col-span-2 md:order-none md:col-span-1"
          label={copy.outstandingBalance}
          value={
            hiddenAmountCount > 0 ? copy.partlyHidden : <span className="money">{totalBalance}</span>
          }
          description={hiddenAmountCount > 0 ? undefined : outstandingCreditNote}
        />
        <StatCard
          label={copy.missingPaymentProof}
          value={String(proofPendingCount)}
          description={
            overdueCount > 0 ? formatPortalCountLabel(copy.overdueCount, overdueCount) : undefined
          }
        />
      </section>

      {accountStatement ? (
        <PortalInvoiceAccountStatementSection
          accountStatement={accountStatement}
          statementSplit={statementSplit}
          copy={copy}
          onSelectCurrency={setAccountStatementCurrency}
        />
      ) : null}

      <PortalInvoiceListSection
        invoices={invoices}
        selectedInvoiceId={selectedInvoiceId}
        payBusyId={payBusyId}
        copy={copy}
        onSelectInvoice={(invoiceId) => dispatchInvoicesState({ selectedInvoiceId: invoiceId })}
        onPayOnline={(invoiceId) => void payOnline(invoiceId)}
      />

      <PortalInvoiceDetailSheet
        open={Boolean(selectedInvoiceId)}
        detail={detail}
        detailListItem={detailListItem}
        detailIsThirdParty={detailIsThirdParty}
        detailPaidByRepresentative={detailPaidByRepresentative}
        detailPayments={detailPayments}
        detailCreditNotes={detailCreditNotes}
        detailRefunds={detailRefunds}
        detailDunningLetters={detailDunningLetters}
        detailBusy={detailBusy}
        detailError={detailError}
        detailActionError={detailActionError}
        uploadBusy={uploadBusy}
        payBusyId={payBusyId}
        copy={copy}
        onClose={() => dispatchInvoicesState({ selectedInvoiceId: "", detailActionError: "" })}
        onClearActionError={() => dispatchInvoicesState({ detailActionError: "" })}
        onSetActionError={(message) => dispatchInvoicesState({ detailActionError: message })}
        onPayOnline={(invoiceId) => void payOnline(invoiceId)}
        onOpenUploadProof={() => dispatchInvoicesState({ uploadError: "", uploadOpen: true })}
      />

      <PortalInvoicePaymentProofDialog
        open={uploadOpen}
        uploadBusy={uploadBusy}
        uploadFile={uploadFile}
        uploadNote={uploadNote}
        uploadError={uploadError}
        portalLang={portalLang}
        copy={copy}
        onOpenChange={(open) => {
          if (uploadBusy) return;
          dispatchInvoicesState(
            open
              ? { uploadOpen: true }
              : { uploadOpen: false, uploadFile: null, uploadNote: "", uploadError: "" },
          );
        }}
        onFileSelect={(file, nextError) =>
          dispatchInvoicesState({ uploadFile: file, uploadError: nextError })
        }
        onNoteChange={(nextNote) => dispatchInvoicesState({ uploadNote: nextNote })}
        onSubmit={handlePaymentProofUpload}
      />
    </div>
  );
}
