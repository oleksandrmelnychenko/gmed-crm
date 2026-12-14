import { Suspense, lazy, type FormEvent, type SetStateAction } from "react";

import { clearApiCache } from "@/lib/api";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";
import { roundCents } from "@/lib/money";
import { blankCreateForm, createInvoiceLineSelection } from "../../model/invoice-model";
import type {
  CreateForm,
  Filters,
  InvoiceItem,
  OrderOption,
  PatientOption,
  QuoteOption,
} from "../../model/types";
import type { InvoiceDetailSheetProps } from "./invoice-detail-sheet";
import type { InvoiceDraftDeleteDialogProps } from "./invoice-draft-delete-dialog";
import type { InvoiceDunningDialogProps } from "./invoice-dunning-dialog";
import type { InvoicePayerDialogProps } from "./invoice-payer-dialog";
import type { InvoicePdfPreviewDialogProps } from "./invoice-pdf-preview-dialog";
import type { InvoiceStatusDialogProps } from "./invoice-status-dialog";
import type { InvoiceVisibilityDialogProps } from "./invoice-visibility-dialog";

const LazyInvoiceImportSheet = lazy(async () => {
  const mod = await import("../invoice-import-sheet");
  return { default: mod.InvoiceImportSheet };
});

const LazyCreateInvoiceDialog = lazy(async () => {
  const mod = await import("../create-invoice-dialog");
  return { default: mod.CreateInvoiceDialog };
});

const LazyDraftInvoiceEditorDialog = lazy(async () => {
  const mod = await import("../draft-invoice-editor");
  return { default: mod.DraftInvoiceEditorDialog };
});

const LazyInvoiceDetailSheet = lazy(async () => {
  const mod = await import("./invoice-detail-sheet");
  return { default: mod.InvoiceDetailSheet };
});

const LazyInvoicePdfPreviewDialog = lazy(async () => {
  const mod = await import("./invoice-pdf-preview-dialog");
  return { default: mod.InvoicePdfPreviewDialog };
});

const LazyInvoiceDunningDialog = lazy(async () => {
  const mod = await import("./invoice-dunning-dialog");
  return { default: mod.InvoiceDunningDialog };
});

const LazyInvoiceDraftDeleteDialog = lazy(async () => {
  const mod = await import("./invoice-draft-delete-dialog");
  return { default: mod.InvoiceDraftDeleteDialog };
});

const LazyInvoiceStatusDialog = lazy(async () => {
  const mod = await import("./invoice-status-dialog");
  return { default: mod.InvoiceStatusDialog };
});

const LazyInvoiceVisibilityDialog = lazy(async () => {
  const mod = await import("./invoice-visibility-dialog");
  return { default: mod.InvoiceVisibilityDialog };
});

const LazyInvoicePayerDialog = lazy(async () => {
  const mod = await import("./invoice-payer-dialog");
  return { default: mod.InvoicePayerDialog };
});

export type InvoicePageOverlaysProps = {
  importOpen: boolean;
  patients: PatientOption[];
  orders: OrderOption[];
  filters: Filters;
  optionsError: string | null;
  onCloseImport: () => void;
  onImportCreated: () => void;

  createOpen: boolean;
  createBusy: boolean;
  createError: string | null;
  optionsBusy: boolean;
  createForm: CreateForm;
  createDefaultDueDate: string;
  quotes: QuoteOption[];
  filteredQuotes: QuoteOption[];
  selectedCreateQuote: QuoteOption | null;
  canCreate: boolean;
  canManage: boolean;
  canViewOrders: boolean;
  onCreateOpenChange: (open: boolean) => void;
  onCreateFormChange: (value: SetStateAction<CreateForm>) => void;
  onCreateErrorChange: (error: string | null) => void;
  onCreateSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onCreateRetry: () => void;
  onCreateOpenInvoice: (invoiceId: string) => void;
  onCounterpartyCreated: (created: InvoiceItem) => void;

  selectedInvoiceId: string;
  detailSheetProps: Omit<InvoiceDetailSheetProps, "open">;

  invoicePdfPreview: InvoicePdfPreviewDialogProps["preview"];
  pdfPreviewProps: Omit<InvoicePdfPreviewDialogProps, "preview">;

  dunningDialogProps: InvoiceDunningDialogProps;

  draftEditorOpen: boolean;
  canEditPayer: boolean;
  onDraftEditorOpenChange: (open: boolean) => void;
  onOpenPayerFromDraftEditor: () => void;
  onDraftEditorSaved: () => void;

  draftDeleteDialogProps: InvoiceDraftDeleteDialogProps;
  statusDialogProps: InvoiceStatusDialogProps;
  visibilityDialogProps: InvoiceVisibilityDialogProps;
  payerDialogProps: InvoicePayerDialogProps;
};

export function InvoicePageOverlays({
  importOpen,
  patients,
  orders,
  filters,
  optionsError,
  onCloseImport,
  onImportCreated,
  createOpen,
  createBusy,
  createError,
  optionsBusy,
  createForm,
  createDefaultDueDate,
  quotes,
  filteredQuotes,
  selectedCreateQuote,
  canCreate,
  canManage,
  canViewOrders,
  onCreateOpenChange,
  onCreateFormChange,
  onCreateErrorChange,
  onCreateSubmit,
  onCreateRetry,
  onCreateOpenInvoice,
  onCounterpartyCreated,
  selectedInvoiceId,
  detailSheetProps,
  invoicePdfPreview,
  pdfPreviewProps,
  dunningDialogProps,
  draftEditorOpen,
  canEditPayer,
  onDraftEditorOpenChange,
  onOpenPayerFromDraftEditor,
  onDraftEditorSaved,
  draftDeleteDialogProps,
  statusDialogProps,
  visibilityDialogProps,
  payerDialogProps,
}: InvoicePageOverlaysProps) {
  const { lang } = useLang();
  const detail = detailSheetProps.detail;

  return (
    <>
      {importOpen ? (
        <Suspense fallback={null}>
          <LazyInvoiceImportSheet
            patients={patients}
            orders={orders}
            initialPatientId={filters.patientId}
            initialOrderId={filters.orderId}
            optionsError={optionsError}
            onClose={onCloseImport}
            onCreated={onImportCreated}
          />
        </Suspense>
      ) : null}

      {createOpen ? (
        <Suspense fallback={null}>
          <LazyCreateInvoiceDialog
            open={createOpen}
            busy={createBusy}
            dirty={hasFormChanges(createForm, {
              ...blankCreateForm(filters.quoteId),
              invoiceType: createForm.invoiceType,
              dueDate: createDefaultDueDate,
              ...createInvoiceLineSelection(
                quotes.find((quote) => quote.id === filters.quoteId)?.line_items ?? [],
                createForm.invoiceType,
                quotes.find((quote) => quote.id === filters.quoteId)
                  ?.delivered_services_outside_quote,
              ),
            })}
            optionsBusy={optionsBusy}
            error={createError}
            optionsError={optionsError}
            form={createForm}
            quotes={filteredQuotes}
            selectedQuote={selectedCreateQuote}
            onOpenChange={onCreateOpenChange}
            onFormChange={(value) => {
              onCreateFormChange(value);
              onCreateErrorChange(null);
            }}
            onSubmit={onCreateSubmit}
            onRetry={onCreateRetry}
            onOpenInvoice={onCreateOpenInvoice}
            counterparty={{
              enabled: canManage,
              quoteEnabled: canCreate,
              canLinkOrder: canViewOrders,
              onCreated: onCounterpartyCreated,
            }}
          />
        </Suspense>
      ) : null}

      {selectedInvoiceId ? (
        <Suspense fallback={null}>
          <LazyInvoiceDetailSheet open={Boolean(selectedInvoiceId)} {...detailSheetProps} />
        </Suspense>
      ) : null}

      {invoicePdfPreview ? (
        <Suspense fallback={null}>
          <LazyInvoicePdfPreviewDialog preview={invoicePdfPreview} {...pdfPreviewProps} />
        </Suspense>
      ) : null}

      {dunningDialogProps.open ? (
        <Suspense fallback={null}>
          <LazyInvoiceDunningDialog {...dunningDialogProps} />
        </Suspense>
      ) : null}

      {detail && detail.status === "draft" && draftEditorOpen ? (
        <Suspense fallback={null}>
          <LazyDraftInvoiceEditorDialog
            open={draftEditorOpen}
            onOpenChange={onDraftEditorOpenChange}
            invoiceId={detail.id}
            currency={detail.currency ?? "EUR"}
            lang={lang}
            receivedDefaultGross={Math.max(
              0,
              roundCents(
                Number(detail.balance_due ?? 0) - Number(detail.expected_prepayment_gross ?? 0),
              ),
            )}
            orderId={detail.order_id}
            canEditRecipient={canEditPayer}
            onEditRecipient={onOpenPayerFromDraftEditor}
            onSaved={() => {
              clearApiCache("/invoices");
              onDraftEditorSaved();
            }}
          />
        </Suspense>
      ) : null}

      {draftDeleteDialogProps.open ? (
        <Suspense fallback={null}>
          <LazyInvoiceDraftDeleteDialog {...draftDeleteDialogProps} />
        </Suspense>
      ) : null}

      {statusDialogProps.open ? (
        <Suspense fallback={null}>
          <LazyInvoiceStatusDialog {...statusDialogProps} />
        </Suspense>
      ) : null}

      {visibilityDialogProps.open ? (
        <Suspense fallback={null}>
          <LazyInvoiceVisibilityDialog {...visibilityDialogProps} />
        </Suspense>
      ) : null}

      {payerDialogProps.open ? (
        <Suspense fallback={null}>
          <LazyInvoicePayerDialog {...payerDialogProps} />
        </Suspense>
      ) : null}
    </>
  );
}
