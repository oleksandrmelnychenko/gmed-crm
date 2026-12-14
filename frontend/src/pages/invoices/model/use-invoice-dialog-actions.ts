import {
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { clearApiCache } from "@/lib/api";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";
import {
  fetchDocumentBlob,
  openDocumentPreview,
  pdfPreviewBlob,
} from "@/pages/documents/data/document-api";
import { splitOrderBasketItem } from "@/pages/orders/data/order-basket-api";
import { runAsyncAction, runSequentially } from "./async-action";

import {
  createDunningEvent,
  createInvoice,
  deleteInvoiceDraft,
  fetchInvoicePdfBlob,
  updateInvoiceLineComments,
  updateInvoicePayer,
  updateInvoiceStatus,
  updateInvoiceVisibility,
} from "../data/invoice-api";
import { isStandalonePwa, triggerBlobDownload } from "../ui/shared/invoice-downloads";
import { invoiceCreationErrorMessage } from "./billing-release";
import { createDocumentTermsPayload } from "./document-terms";
import { finalOrderServicesPayload } from "./final-invoice";
import {
  dunningBlockReason,
  dunningDeadlineRunning,
  dunningErrorKey,
  isDunningDeadlineError,
} from "./invoice-dunning";
import { invoiceConfirmationField, localizeInvoiceError } from "./invoice-errors";
import {
  blankCreateForm,
  effectiveAdvanceBasis,
  interimServiceSplits,
  invoiceLineSelectionPayload,
  invoiceStatusFormProblem,
  invoiceToPayerForm,
  invoiceToStatusForm,
  invoiceToVisibilityForm,
  isClosingFinalPossible,
  isCounterpartyInvoice,
  isInvoiceReleased,
  isInvoiceSelectionValid,
  isOverageOnlyInvoice,
  nextDunningLevel,
  payerFormToPayload,
  statusFormChanges,
} from "./invoice-model";
import {
  createInvoiceUiFieldAction,
  type InvoiceUiAction,
  type InvoiceUiState,
  type InvoiceWorkspacePatch,
  type InvoiceWorkspaceState,
  type InvoicesPageText,
  type StatusConfirmationState,
} from "./invoices-page-helpers";
import type {
  AccountingEntry,
  Filters,
  InvoiceItem,
  QuoteOption,
  StatusForm,
} from "./types";

type UseInvoiceDialogActionsParams = {
  workspaceState: InvoiceWorkspaceState;
  dispatchWorkspaceState: Dispatch<InvoiceWorkspacePatch>;
  uiState: InvoiceUiState;
  dispatchInvoiceUiState: Dispatch<InvoiceUiAction>;
  filters: Filters;
  selectedCreateQuote: QuoteOption | null;
  canManage: boolean;
  userRole: string | undefined;
  text: InvoicesPageText;
  syncQuery: (
    patch: Record<string, string | null | undefined>,
    options?: { replace?: boolean },
  ) => void;
  showInvoice: (invoiceId: string, patch?: Record<string, string | null>) => void;
};

export function useInvoiceDialogActions({
  workspaceState,
  dispatchWorkspaceState,
  uiState,
  dispatchInvoiceUiState,
  filters,
  selectedCreateQuote,
  canManage,
  userRole,
  text,
  syncQuery,
  showInvoice,
}: UseInvoiceDialogActionsParams) {
  const { t, lang } = useLang();

  const {
    optionsBusy,
    optionsError,
    selectedInvoiceId,
    detail,
    dunningEvents,
    detailBusy,
    detailError,
  } = workspaceState;

  const {
    createForm,
    createBusy,
    statusForm,
    statusBusy,
    statusDialogOpen,
    visibilityForm,
    visibilityBusy,
    payerForm,
    payerBusy,
    dunningBusy,
    dunningForm,
  } = uiState;

  const setUiField = <K extends keyof InvoiceUiState>(
    field: K,
    value: SetStateAction<InvoiceUiState[K]>,
  ) => dispatchInvoiceUiState(createInvoiceUiFieldAction(field, value));

  const triggerReload = () =>
    dispatchWorkspaceState((current) => ({ reloadToken: current.reloadToken + 1 }));

  const [statusConfirmation, setStatusConfirmation] = useState<StatusConfirmationState | null>(
    null,
  );
  const [stornoConfirmOpen, setStornoConfirmOpen] = useState(false);
  const [statusOpenedForm, setStatusOpenedForm] = useState<StatusForm | null>(null);

  const [invoicePdfPreview, setInvoicePdfPreview] = useState<{
    data: ArrayBuffer;
    title: string;
  } | null>(null);
  const [invoicePdfPreviewBusy, setInvoicePdfPreviewBusy] = useState(false);

  const [draftEditorOpen, setDraftEditorOpen] = useState(false);
  const [draftDeleteOpen, setDraftDeleteOpen] = useState(false);
  const [draftDeleteBusy, setDraftDeleteBusy] = useState(false);
  const draftDeleteBusyRef = useRef(false);
  const [draftDeleteError, setDraftDeleteError] = useState<string | null>(null);

  const nextDunning = useMemo(() => nextDunningLevel(dunningEvents), [dunningEvents]);
  const dunningRequestPending = useRef(false);
  const dunningBlockKey = dunningBlockReason(
    detailBusy || detailError || detail?.id !== selectedInvoiceId ? null : detail,
  );
  const dunningDeadline = dunningDeadlineRunning(dunningEvents, nextDunning);
  const canOverrideDunningDeadline = userRole === "ceo";
  const [dunningOverrideReason, setDunningOverrideReason] = useState("");
  const dunningOverrideReady =
    !dunningDeadline || (canOverrideDunningDeadline && dunningOverrideReason.trim().length >= 3);
  const canCreateDunning =
    canManage &&
    !dunningBusy &&
    !dunningBlockKey &&
    Boolean(nextDunning) &&
    (!dunningDeadline || canOverrideDunningDeadline);
  const dunningActionLabel =
    nextDunning === "collections"
      ? t.invoices_workspace_record_collections
      : nextDunning
        ? text.createDunning
        : text.noFurtherEscalation;

  const setStatusDialogOpen = (value: SetStateAction<boolean>) => {
    const nextOpen = typeof value === "function" ? value(statusDialogOpen) : value;
    setStatusConfirmation(null);
    if (!nextOpen) {
      setStornoConfirmOpen(false);
      setUiField("statusError", null);
      setStatusOpenedForm(null);
      if (detail) {
        setUiField("statusForm", invoiceToStatusForm(detail));
      }
    }
    setUiField("statusDialogOpen", nextOpen);
  };

  const openStatusDialog = (form: StatusForm) => {
    setUiField("statusError", null);
    setStatusConfirmation(null);
    setStornoConfirmOpen(false);
    setUiField("statusForm", form);
    setStatusOpenedForm(form);
    setStatusDialogOpen(true);
  };

  async function handleOpenInvoicePdfPreview(invoice: InvoiceItem) {
    setInvoicePdfPreviewBusy(true);
    dispatchWorkspaceState({ detailError: null });
    await runAsyncAction(
      async () => {
        const blob = await pdfPreviewBlob(await fetchInvoicePdfBlob(invoice.id));
        if (!blob) {
          dispatchWorkspaceState({ detailError: text.pdfOpenError });
          return;
        }
        const data = await blob.arrayBuffer();
        setInvoicePdfPreview({
          data,
          title: invoice.invoice_number
            ? `${invoice.invoice_number}.pdf`
            : t.revenue_invoices_pdf_fallback_filename,
        });
      },
      (error) => {
        dispatchWorkspaceState({
          detailError: error instanceof Error ? error.message : text.pdfOpenError,
        });
      },
      () => setInvoicePdfPreviewBusy(false),
    );
  }

  async function handleCreateInvoice(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (createBusy || optionsBusy || optionsError) return;
    if (!selectedCreateQuote) {
      setUiField("createError", text.chooseQuote);
      return;
    }
    const prepaymentAdvance =
      effectiveAdvanceBasis(createForm, selectedCreateQuote) === "prepayment";
    const overageOnly = isOverageOnlyInvoice(selectedCreateQuote, createForm);
    const closingFinal = isClosingFinalPossible(selectedCreateQuote, createForm);
    const deliveredServices = selectedCreateQuote.delivered_services_outside_quote ?? [];
    if (
      !prepaymentAdvance &&
      !overageOnly &&
      !closingFinal &&
      !isInvoiceSelectionValid(selectedCreateQuote.line_items, createForm, deliveredServices)
    ) {
      setUiField(
        "createError",
        lang === "de"
          ? "Prüfen Sie die ausgewählten Positionen und Mengen."
          : "Проверьте выбранные позиции и количество.",
      );
      return;
    }
    setUiField("createBusy", true);
    setUiField("createError", null);
    let basketSplit = false;
    await runAsyncAction(
      async () => {
        const selectedLines = invoiceLineSelectionPayload(createForm);
        const documentTerms = createDocumentTermsPayload(createForm);
        await runSequentially(
          interimServiceSplits(createForm, deliveredServices),
          async (split) => {
            await splitOrderBasketItem(
              selectedCreateQuote.order_id,
              split.orderLeistungId,
              split.quantity,
              split.remainder,
            );
            basketSplit = true;
          },
        );
        const created = await createInvoice(
          createForm.quoteId,
          prepaymentAdvance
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
                ...(createForm.invoiceType === "final" || createForm.invoiceType === "interim"
                  ? { order_services: finalOrderServicesPayload(createForm, deliveredServices) }
                  : {}),
              },
        );
        clearApiCache();
        setUiField("createOpen", false);
        setUiField("createForm", blankCreateForm(filters.quoteId));
        setUiField("createError", null);
        triggerReload();
        showInvoice(created.id, { create: null });
      },
      (error) => {
        setUiField("createError", invoiceCreationErrorMessage(error, lang, t.common_error));
        if (basketSplit) {
          clearApiCache();
          triggerReload();
        }
      },
      () => setUiField("createBusy", false),
    );
  }

  const statusDirty = Boolean(detail && statusFormChanges(statusForm, detail));
  const statusFormProblem = detail ? invoiceStatusFormProblem(detail, statusForm, new Date()) : null;
  const statusNotesLocked = Boolean(detail && isInvoiceReleased(detail));
  const visibilityDirty = Boolean(
    detail && hasFormChanges(visibilityForm, invoiceToVisibilityForm(detail)),
  );
  const payerDirty = Boolean(detail && hasFormChanges(payerForm, invoiceToPayerForm(detail)));
  const stornoNeedsConfirmation = Boolean(
    detail &&
      isInvoiceReleased(detail) &&
      detail.status !== "cancelled" &&
      statusForm.status === "cancelled",
  );

  async function handleDeleteDraft() {
    if (!detail || draftDeleteBusy || draftDeleteBusyRef.current) return;
    draftDeleteBusyRef.current = true;
    setDraftDeleteBusy(true);
    setDraftDeleteError(null);
    await runAsyncAction(
      async () => {
        await deleteInvoiceDraft(detail.id);
        setDraftDeleteOpen(false);
        dispatchWorkspaceState({ selectedInvoiceId: "", detail: null });
        syncQuery({ invoice: null }, { replace: true });
        clearApiCache("/invoices");
        triggerReload();
      },
      (error) => {
        setDraftDeleteError(localizeInvoiceError(error, lang, t.common_error));
      },
      () => {
        draftDeleteBusyRef.current = false;
        setDraftDeleteBusy(false);
      },
    );
  }

  async function handleSaveStatus(confirmedArg?: Record<string, boolean>) {
    const confirmed = confirmedArg ?? {};
    if (!statusDirty || statusBusy || statusFormProblem) return;
    if (!selectedInvoiceId) return;
    setUiField("statusBusy", true);
    setStatusConfirmation(null);
    await runAsyncAction(
      async () => {
        await updateInvoiceStatus(selectedInvoiceId, {
          status: statusForm.status,
          due_date: statusForm.dueDate || null,
          ...(statusNotesLocked ? {} : { notes: statusForm.notes.trim() || null }),
          reason: statusForm.reason.trim() || null,
          ...confirmed,
        });
        setUiField("statusError", null);
        triggerReload();
        setStatusDialogOpen(false);
      },
      (error) => {
        const field = invoiceConfirmationField(error);
        if (field && !confirmed[field]) {
          setUiField("statusError", null);
          setStatusConfirmation({
            field,
            message: localizeInvoiceError(error, lang, t.common_error, detail?.currency),
            confirmed,
          });
        } else {
          setUiField(
            "statusError",
            localizeInvoiceError(error, lang, t.common_error, detail?.currency, {
              counterparty: isCounterpartyInvoice(detail),
              orderBound: Boolean(detail?.order_id),
            }),
          );
        }
      },
      () => setUiField("statusBusy", false),
    );
  }

  async function handleSaveVisibility() {
    if (!visibilityDirty || visibilityBusy) return;
    if (!selectedInvoiceId) return;
    setUiField("visibilityBusy", true);
    await runAsyncAction(
      async () => {
        await updateInvoiceVisibility(selectedInvoiceId, {
          portal_visible: visibilityForm.portalVisible,
          hide_amounts_from_patient: visibilityForm.hideAmountsFromPatient,
          line_items_visible_to_patient: visibilityForm.lineItemsVisibleToPatient,
          pdf_visible_to_patient: visibilityForm.pdfVisibleToPatient,
          visibility_note: visibilityForm.visibilityNote.trim() || null,
        });
        setUiField("visibilityError", null);
        triggerReload();
        setUiField("visibilityDialogOpen", false);
      },
      (error) => {
        setUiField("visibilityError", localizeInvoiceError(error, lang, t.common_error));
      },
      () => setUiField("visibilityBusy", false),
    );
  }

  async function handleSavePayer() {
    if (!payerDirty || payerBusy) return;
    if (!selectedInvoiceId) return;
    if (
      payerForm.payerRole &&
      !payerForm.payerPatientRelationId &&
      !payerForm.payerPatientPid.trim() &&
      !payerForm.recipientProviderId?.trim() &&
      !payerForm.recipientProviderDoctorId?.trim() &&
      !payerForm.contactName.trim()
    ) {
      setUiField("payerError", text.payerNameRequired);
      return;
    }
    if (payerForm.contactEmail.trim() && !isValidEmailAddress(payerForm.contactEmail)) {
      setUiField("payerError", t.login_error_email_invalid);
      return;
    }
    setUiField("payerBusy", true);
    await runAsyncAction(
      async () => {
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
        setUiField("payerError", null);
        triggerReload();
        setUiField("payerDialogOpen", false);
      },
      (error) => {
        setUiField("payerError", localizeInvoiceError(error, lang, t.common_error));
      },
      () => setUiField("payerBusy", false),
    );
  }

  async function handleSaveLineComment(lineIndex: number, comment: string) {
    if (!selectedInvoiceId) return;
    let failure: Error | null = null;
    await runAsyncAction(
      () =>
        updateInvoiceLineComments(selectedInvoiceId, [
          { line_index: lineIndex, comment: comment || null },
        ]),
      (error) => {
        failure = new Error(localizeInvoiceError(error, lang, t.common_error), { cause: error });
      },
    );
    if (failure) throw failure;
    clearApiCache();
    triggerReload();
  }

  async function handleCreateDunning() {
    if (!selectedInvoiceId || !nextDunning || !canCreateDunning || dunningRequestPending.current)
      return;
    if (!dunningOverrideReady) return;
    dunningRequestPending.current = true;
    setUiField("dunningBusy", true);
    setUiField("dunningError", null);
    await runAsyncAction(
      async () => {
        const created = await createDunningEvent(selectedInvoiceId, {
          level: nextDunning,
          note: dunningForm.note.trim() || null,
          ...(dunningDeadline ? { deadline_override_reason: dunningOverrideReason.trim() } : {}),
        });
        dispatchWorkspaceState((current) => ({
          dunningEvents: [...current.dunningEvents, created],
        }));
        setUiField("dunningForm", { note: "" });
        setDunningOverrideReason("");
        setUiField("dunningDialogOpen", false);
        setUiField("dunningError", null);
        triggerReload();
      },
      (error) => {
        setUiField(
          "dunningError",
          isDunningDeadlineError(error)
            ? localizeInvoiceError(error, lang, t.common_error)
            : t[dunningErrorKey(error)],
        );
      },
      () => {
        dunningRequestPending.current = false;
        setUiField("dunningBusy", false);
      },
    );
  }

  async function openAccountingOriginal(documentId: string) {
    const standalonePwa = isStandalonePwa();
    const previewWindow = standalonePwa ? null : window.open("", "_blank");
    if (!standalonePwa && !previewWindow) {
      dispatchWorkspaceState({ accountingError: text.pdfOpenError });
      return;
    }
    if (previewWindow) previewWindow.opener = null;
    await runAsyncAction(
      async () => {
        if (standalonePwa) {
          const { blob, filename } = await fetchDocumentBlob(documentId, true);
          triggerBlobDownload(blob, filename || `document-${documentId.slice(0, 8)}.pdf`);
        } else {
          await openDocumentPreview(documentId, text.pdfOpenError, previewWindow);
        }
      },
      (error) => {
        previewWindow?.close();
        dispatchWorkspaceState({
          accountingError: error instanceof Error ? error.message : text.pdfOpenError,
        });
      },
    );
  }

  function openAccountingEntry(entry: AccountingEntry) {
    if (entry.invoice_id) {
      showInvoice(entry.invoice_id);
    } else if (entry.source_document_id) {
      void openAccountingOriginal(entry.source_document_id);
    }
  }

  return {
    statusConfirmation,
    setStatusConfirmation,
    stornoConfirmOpen,
    setStornoConfirmOpen,
    statusOpenedForm,
    setStatusDialogOpen,
    openStatusDialog,
    statusDirty,
    statusFormProblem,
    statusNotesLocked,
    visibilityDirty,
    payerDirty,
    stornoNeedsConfirmation,
    invoicePdfPreview,
    setInvoicePdfPreview,
    invoicePdfPreviewBusy,
    draftEditorOpen,
    setDraftEditorOpen,
    draftDeleteOpen,
    setDraftDeleteOpen,
    draftDeleteBusy,
    draftDeleteError,
    setDraftDeleteError,
    nextDunning,
    dunningBlockKey,
    dunningDeadline,
    canOverrideDunningDeadline,
    dunningOverrideReason,
    setDunningOverrideReason,
    dunningOverrideReady,
    canCreateDunning,
    dunningActionLabel,
    handleOpenInvoicePdfPreview,
    handleCreateInvoice,
    handleDeleteDraft,
    handleSaveStatus,
    handleSaveVisibility,
    handleSavePayer,
    handleSaveLineComment,
    handleCreateDunning,
    openAccountingEntry,
    openAccountingOriginal,
  };
}
