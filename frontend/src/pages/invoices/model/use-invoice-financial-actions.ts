import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { moneyInputMessage, moneyInputProblem, parseMoneyInput } from "@/lib/money";
import { fetchCompanyFinancialAccounts } from "@/pages/company-finance/data";
import {
  localizeReceiptAccountError,
  receiptAccounts,
  suggestedReceiptAccountId,
} from "@/pages/company-finance/payment-account";
import type { CompanyFinancialAccount } from "@/pages/company-finance/types";

import {
  applyInvoicePrepayment,
  closeAdvanceRest,
  correctInvoicePayment,
  createInvoiceCreditNote,
  createInvoicePayment,
  createInvoiceRefund,
  releaseInvoicePrepayment,
  reverseInvoiceCreditNote,
  reverseInvoicePayment,
  reverseInvoiceRefund,
} from "../data/invoice-api";
import {
  creditNoteLimit,
  creditNoteSelectionPayload,
  effectiveCreditNoteSelection,
  previewCreditNote,
} from "./credit-note";
import {
  invoiceDetailHasUnsavedInput,
  newCreditNoteDraft,
  newPaymentDraft,
  newRefundDraft,
  useDraftWithBaseline,
  type InvoicePrepaymentDraft,
} from "./invoice-detail-drafts";
import { localizeInvoiceError } from "./invoice-errors";
import { isCounterpartyInvoice } from "./invoice-model";
import { cappedPrepaymentAmount, computeRefundProblem } from "./invoices-page-helpers";
import {
  creditablePrepayments,
  overpaymentConfirmed,
  paymentOverpayment,
} from "./overpayment";
import { buildPaymentCorrectionPayload } from "./payment-correction";
import {
  paymentSplitOffered,
  paymentSplitPayload,
  paymentSplitProblem,
  type PaymentSplitValues,
} from "./payment-split";
import type { InvoiceItem } from "./types";

type UseInvoiceFinancialActionsParams = {
  detail: InvoiceItem | null;
  canManage: boolean;
  formatMoney: (value: unknown, currency?: string) => string;
  onDetailUpdated: (invoice: InvoiceItem) => void;
  onReload: () => void;
};

export function useInvoiceFinancialActions({
  detail,
  canManage,
  formatMoney,
  onDetailUpdated,
  onReload,
}: UseInvoiceFinancialActionsParams) {
  const { t, lang } = useLang();

  const [overpaymentAcceptedFor, setOverpaymentAcceptedFor] = useState<string | null>(null);
  const [prepaymentInvoiceId, setPrepaymentInvoiceId] = useState("");
  const [prepaymentAmount, setPrepaymentAmount] = useState("");
  const [prepaymentRequestId, setPrepaymentRequestId] = useState(() => crypto.randomUUID());
  const [prepaymentBusy, setPrepaymentBusy] = useState(false);
  const prepaymentInFlight = useRef(false);
  const [prepaymentError, setPrepaymentError] = useState<string | null>(null);
  const [advanceRestBusy, setAdvanceRestBusy] = useState(false);
  const advanceRestInFlight = useRef(false);
  const [advanceRestError, setAdvanceRestError] = useState<string | null>(null);
  const [prepaymentBaseline, setPrepaymentBaseline] = useState<InvoicePrepaymentDraft>({
    invoiceId: "",
    amount: "",
  });

  const [paymentDraft, setPaymentForm, resetPaymentForm] = useDraftWithBaseline(() =>
    newPaymentDraft(undefined),
  );
  const paymentForm = paymentDraft.draft;
  const [paymentAccounts, setPaymentAccounts] = useState<CompanyFinancialAccount[]>([]);
  const [pickedPaymentAccountId, setPickedPaymentAccountId] = useState("");
  const [paymentSplit, setPaymentSplit] = useState<PaymentSplitValues | null>(null);
  const [paymentBusy, setPaymentBusy] = useState(false);
  const paymentInFlight = useRef(false);
  const [paymentError, setPaymentError] = useState<string | null>(null);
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
  const creditNoteLimitGross = creditNoteLimit(detail?.credit_note_limit_gross);
  const creditNoteSelection = useMemo(
    () =>
      effectiveCreditNoteSelection(
        detail?.creditable_lines,
        creditNoteLimitGross,
        creditNoteForm.selection,
      ),
    [detail?.creditable_lines, creditNoteLimitGross, creditNoteForm.selection],
  );
  const creditNoteVatRatio =
    Number(detail?.total_gross) > 0
      ? Number(detail?.total_vat ?? 0) / Number(detail?.total_gross)
      : 0;
  const creditNotePreview = useMemo(
    () =>
      previewCreditNote(detail?.creditable_lines, creditNoteSelection, {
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
  const [internalNoteDirty, setInternalNoteDirty] = useState(false);
  const [reversingRefundId, setReversingRefundId] = useState("");
  const [refundReversalReason, setRefundReversalReason] = useState("");

  useEffect(() => {
    const firstAvailable = creditablePrepayments(detail?.available_prepayments)[0];
    const prefilled: InvoicePrepaymentDraft = {
      invoiceId: firstAvailable?.invoice_id ?? "",
      amount: firstAvailable
        ? cappedPrepaymentAmount(firstAvailable.available_amount, detail?.balance_due)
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
    resetPaymentForm(newPaymentDraft(detail?.balance_due));
    setPickedPaymentAccountId("");
    setPaymentSplit(null);
    setPaymentError(null);
    setReversingPaymentId("");
    setReversalNote("");
  }, [detail?.id, detail?.balance_due, resetPaymentForm]);

  const paymentAccountCurrency = detail?.currency;
  useEffect(() => {
    if (!paymentAccountCurrency || !canManage) {
      setPaymentAccounts([]);
      return;
    }
    let active = true;
    void fetchCompanyFinancialAccounts(paymentAccountCurrency, true)
      .then((payload) => {
        if (active) setPaymentAccounts(payload.items ?? []);
      })
      .catch(() => {
        if (active) setPaymentAccounts([]);
      });
    return () => {
      active = false;
    };
  }, [paymentAccountCurrency, canManage]);

  const resetDetailTransactionForms = useCallback(() => {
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
  }, [resetCreditNoteForm, resetRefundForm]);

  async function handleApplyPrepayment() {
    if (!detail || !prepaymentInvoiceId || !(parseMoneyInput(prepaymentAmount) > 0)) return;
    if (prepaymentBusy || prepaymentInFlight.current) return;
    if (
      !creditablePrepayments(detail.available_prepayments).some(
        (item) => item.invoice_id === prepaymentInvoiceId,
      )
    )
      return;
    prepaymentInFlight.current = true;
    setPrepaymentBusy(true);
    setPrepaymentError(null);
    try {
      const updated = await applyInvoicePrepayment(detail.id, {
        request_id: prepaymentRequestId,
        advance_invoice_id: prepaymentInvoiceId,
        amount_gross: parseMoneyInput(prepaymentAmount),
      });
      onDetailUpdated(updated);
      setPrepaymentRequestId(crypto.randomUUID());
      onReload();
    } catch (error) {
      setPrepaymentError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      prepaymentInFlight.current = false;
      setPrepaymentBusy(false);
    }
  }

  async function handleReleasePrepayment(allocationId: string) {
    if (!detail || prepaymentBusy || prepaymentInFlight.current) return;
    prepaymentInFlight.current = true;
    setPrepaymentBusy(true);
    setPrepaymentError(null);
    try {
      const updated = await releaseInvoicePrepayment(detail.id, allocationId);
      onDetailUpdated(updated);
      onReload();
    } catch (error) {
      setPrepaymentError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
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
      onReload();
    } catch (error) {
      setAdvanceRestError(localizeInvoiceError(error, lang, t.common_error));
    } finally {
      advanceRestInFlight.current = false;
      setAdvanceRestBusy(false);
    }
  }

  const paymentSplitShown = Boolean(
    detail?.invoice_type === "advance" &&
      detail.advance_categories &&
      !detail.advance_categories.split_frozen &&
      paymentSplitOffered(
        detail.advance_categories.categories,
        parseMoneyInput(paymentForm.amountGross),
      ),
  );
  const paymentSplitInvalid =
    paymentSplitShown &&
    paymentSplit !== null &&
    paymentSplitProblem(
      detail?.advance_categories?.categories,
      parseMoneyInput(paymentForm.amountGross),
      paymentSplit,
      lang,
    ) !== null;
  const offeredPaymentAccounts = receiptAccounts(paymentAccounts, detail?.currency);
  const paymentAccountId = offeredPaymentAccounts.some(
    (account) => account.id === pickedPaymentAccountId,
  )
    ? pickedPaymentAccountId
    : suggestedReceiptAccountId(paymentAccounts, detail?.currency, paymentForm.paymentMethod);

  async function handleRecordPayment() {
    if (!detail) return;
    const amountProblem =
      moneyInputProblem(paymentForm.amountGross) ??
      (paymentForm.amountGross.trim() === "" ? "not_positive" : null);
    if (amountProblem) {
      setPaymentError(moneyInputMessage(amountProblem, lang));
      return;
    }
    if (paymentDateRefused || paymentSplitInvalid) return;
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
        accept_overpayment:
          overpaymentConfirmed(overpaymentAcceptedFor, paymentForm.amountGross) &&
          paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0,
        ...(paymentSplitShown && paymentSplit
          ? {
              category_split: paymentSplitPayload(
                detail.advance_categories?.categories,
                paymentSplit,
              ),
            }
          : {}),
        ...(paymentAccountId ? { financial_account_id: paymentAccountId } : {}),
      });
      setPaymentSplit(null);
      setPickedPaymentAccountId("");
      resetPaymentForm(newPaymentDraft(undefined));
      setOverpaymentAcceptedFor(null);
      onReload();
    } catch (error) {
      setPaymentError(
        localizeReceiptAccountError(error, lang) ??
          localizeInvoiceError(error, lang, t.common_error, detail.currency),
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
      onReload();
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
      onReload();
    } catch (error) {
      setPaymentError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      paymentInFlight.current = false;
      setPaymentBusy(false);
    }
  }

  async function handleCreateCreditNote() {
    if (
      !detail ||
      creditNotePreview.error ||
      !creditNoteForm.reason.trim() ||
      creditNoteBusy ||
      creditNoteInFlight.current
    )
      return;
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
        portal_visible: isCounterpartyInvoice(detail) ? false : creditNoteForm.portalVisible,
      })) as {
        advance_credit_notes?: {
          document_number: string;
          invoice_number: string | null;
          amount_gross: string;
        }[];
      } | null;
      const followUps = created?.advance_credit_notes ?? [];
      if (followUps.length > 0) {
        const listed = followUps
          .map(
            (credit) =>
              `${credit.document_number} (${credit.invoice_number ?? "—"}, ${formatMoney(credit.amount_gross, detail.currency)})`,
          )
          .join(", ");
        setCreditNoteNotice(
          lang === "de"
            ? `Zusätzlich ausgestellt: ${listed}. Das freigewordene Geld der Anzahlung wird zuerst mit dieser Rechnung verrechnet, nur der Rest ist erstattbar.`
            : `Дополнительно выставлено: ${listed}. Освободившиеся деньги аванса сначала зачтены в этот счёт, к возврату только остаток.`,
        );
      }
      resetCreditNoteForm(newCreditNoteDraft());
      onReload();
    } catch (error) {
      setCreditNoteError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      creditNoteInFlight.current = false;
      setCreditNoteBusy(false);
    }
  }

  async function handleReverseCreditNote(creditNoteId: string) {
    if (
      !detail ||
      !creditNoteReversalReason.trim() ||
      creditNoteBusy ||
      creditNoteInFlight.current
    )
      return;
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
      onReload();
    } catch (error) {
      setCreditNoteError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      creditNoteInFlight.current = false;
      setCreditNoteBusy(false);
    }
  }

  async function handleRecordRefund() {
    if (
      !detail ||
      !(parseMoneyInput(refundForm.amountGross) > 0) ||
      !refundForm.reason.trim() ||
      refundBusy ||
      refundInFlight.current
    )
      return;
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
      onReload();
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
      setPaymentError(null);
      onReload();
    } catch (error) {
      setRefundError(localizeInvoiceError(error, lang, t.common_error, detail.currency));
    } finally {
      refundInFlight.current = false;
      setRefundBusy(false);
    }
  }

  const refundProblem = computeRefundProblem(detail, refundForm, lang, formatMoney);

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

  return {
    overpaymentAcceptedFor,
    setOverpaymentAcceptedFor,
    prepaymentInvoiceId,
    setPrepaymentInvoiceId,
    prepaymentAmount,
    setPrepaymentAmount,
    prepaymentBusy,
    prepaymentError,
    advanceRestBusy,
    advanceRestError,
    paymentForm,
    setPaymentForm,
    paymentSplit,
    setPaymentSplit,
    paymentSplitShown,
    paymentSplitInvalid,
    offeredPaymentAccounts,
    paymentAccountId,
    setPickedPaymentAccountId,
    paymentBusy,
    paymentError,
    paymentDateRefused,
    setPaymentDateRefused,
    reversingPaymentId,
    setReversingPaymentId,
    editingPaymentId,
    setEditingPaymentId,
    setPaymentCorrectionDirty,
    reversalNote,
    setReversalNote,
    creditNoteForm,
    setCreditNoteForm,
    creditNoteLimitGross,
    creditNoteSelection,
    creditNotePreview,
    creditNoteBusy,
    creditNoteError,
    setCreditNoteError,
    creditNoteNotice,
    reversingCreditNoteId,
    setReversingCreditNoteId,
    creditNoteReversalReason,
    setCreditNoteReversalReason,
    refundForm,
    setRefundForm,
    refundBusy,
    refundError,
    refundDateRefused,
    setRefundDateRefused,
    refundProblem,
    reversingRefundId,
    setReversingRefundId,
    refundReversalReason,
    setRefundReversalReason,
    setInternalNoteDirty,
    detailHasUnsavedInput,
    resetDetailTransactionForms,
    handleApplyPrepayment,
    handleReleasePrepayment,
    handleCloseAdvanceRest,
    handleRecordPayment,
    handleReversePayment,
    handleCorrectPayment,
    handleCreateCreditNote,
    handleReverseCreditNote,
    handleRecordRefund,
    handleReverseRefund,
  };
}
