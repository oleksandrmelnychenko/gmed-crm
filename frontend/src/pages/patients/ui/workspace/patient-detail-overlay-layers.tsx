import { lazy, Suspense, type FormEvent } from "react";

import type { AppointmentItem, OrderItem, RelationItem } from "../../model/detail-tab-types";
import type { PatientsDictionary, PatientDetail } from "../../model/list-model";
import type { DunningEvent } from "../../model/detail-tab-types";
import type { ProfileEditorFocus } from "../../model/profile-validation";
import type { DocumentUploadFormState } from "../../model/sheet-forms";

const loadPatientProfileEditorSheet = () => import("../sheets/patient-profile-editor-sheet");
const loadPatientRelationEditorSheet = () => import("../sheets/patient-relation-editor-sheet");
const loadPatientDocumentUploadDialog = () => import("../sheets/patient-document-upload-dialog");
const loadPatientFinancialDialogs = () => import("../sheets/patient-financial-dialogs");

const LazyPatientProfileEditorSheet = lazy(async () => {
  const mod = await loadPatientProfileEditorSheet();
  return { default: mod.MemoizedPatientProfileEditorSheet };
});

const LazyPatientRelationEditorSheet = lazy(async () => {
  const mod = await loadPatientRelationEditorSheet();
  return { default: mod.MemoizedPatientRelationEditorSheet };
});

const LazyPatientDocumentUploadDialog = lazy(async () => {
  const mod = await loadPatientDocumentUploadDialog();
  return { default: mod.MemoizedPatientDocumentUploadDialog };
});

const LazyPatientFinancialDialogs = lazy(async () => {
  const mod = await loadPatientFinancialDialogs();
  return { default: mod.PatientFinancialDialogs };
});

type LocalizeFn = (key: string) => string;
type StatusLabelFn = (status: string) => string;
type DateFormatter = (value?: string | null, fallback?: string) => string;
type DateTimeFormatter = (value?: string | null, fallback?: string) => string;
type MoneyFormatter = (value?: string | null, currency?: string) => string;

type ContractFormState = {
  status: string;
  signedAt: string;
};

type InvoiceStatusFormState = {
  status: string;
  dueDate: string;
  paidAmount: string;
  notes: string;
};

type PatientDetailOverlayLayersProps = {
  appointments: AppointmentItem[];
  canManageInvoices: boolean;
  canManageRelations: boolean;
  contractBusy: boolean;
  contractError?: string;
  contractCreateForm: ContractFormState & { validFrom: string };
  contractCreateOpen: boolean;
  contractSignedScanFile?: File | null;
  contractStatusForm: ContractFormState;
  contractStatusId: string;
  contractStatusScanFile?: File | null;
  contractStatusOptions: readonly string[];
  detail: PatientDetail;
  dictionary: PatientsDictionary;
  documentUploadOpen: boolean;
  /** «Загрузить новый»: the upload dialog starts as the next version of a document. */
  documentUploadInitialForm?: DocumentUploadFormState | null;
  dunningBusy: boolean;
  dunningError?: string;
  dunningEvents: DunningEvent[];
  dunningNote: string;
  editingRelation: RelationItem | null;
  formatDate: DateFormatter;
  formatDateTime: DateTimeFormatter;
  formatMoney: MoneyFormatter;
  invoiceBusy: boolean;
  invoiceManageId: string;
  invoiceNotesAreReason: boolean;
  invoiceNotesLocked: boolean;
  invoiceStatusError?: string;
  invoiceStatusForm: InvoiceStatusFormState;
  invoiceStatusOptions: readonly string[];
  managedInvoiceCurrency?: string | null;
  lang: string;
  l: LocalizeFn;
  nextDunningLevel: (events: DunningEvent[]) => string | null;
  onCloseContractStatus: () => void;
  onCloseInvoiceManager: () => void;
  onContractCreateOpenChange: (open: boolean) => void;
  onContractCreateSignedAtChange: (value: string) => void;
  onContractCreateValidFromChange: (value: string) => void;
  onContractCreateStatusChange: (value: string) => void;
  onContractCreateSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  onContractSignedScanFileChange?: (file: File | null) => void;
  onContractStatusSignedAtChange: (value: string) => void;
  onContractStatusScanFileChange?: (file: File | null) => void;
  onContractStatusSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  onContractStatusValueChange: (value: string) => void;
  onCreateDunning: () => void | Promise<void>;
  onDocumentUploadOpenChange: (open: boolean) => void;
  onDunningNoteChange: (value: string) => void;
  onError: (message: string) => void;
  onInvoiceDueDateChange: (value: string) => void;
  invoiceReleasingDraft?: boolean;
  invoicePaymentTermDays?: number;
  onInvoiceManageOpenChange: (open: boolean) => void;
  onInvoiceNotesChange: (value: string) => void;
  onInvoicePaidAmountChange: (value: string) => void;
  onInvoiceStatusSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  onInvoiceStatusValueChange: (value: string) => void;
  onProfileEditorOpenChange: (open: boolean) => void;
  onRelationEditorOpenChange: (open: boolean) => void;
  onSaved: () => void;
  orders: OrderItem[];
  patientId?: string;
  patientDetailStatusLabel: StatusLabelFn;
  profileEditorOpen: boolean;
  profileEditorFocus?: ProfileEditorFocus | null;
  relationEditorOpen: boolean;
  textareaClassName: string;
};

export function PatientDetailOverlayLayers({
  appointments,
  canManageInvoices,
  canManageRelations,
  contractBusy,
  contractError,
  contractCreateForm,
  contractCreateOpen,
  contractSignedScanFile,
  contractStatusForm,
  contractStatusId,
  contractStatusScanFile,
  contractStatusOptions,
  detail,
  dictionary,
  documentUploadOpen,
  documentUploadInitialForm,
  dunningBusy,
  dunningError,
  dunningEvents,
  dunningNote,
  editingRelation,
  formatDate,
  formatDateTime,
  formatMoney,
  invoiceBusy,
  invoiceManageId,
  invoiceNotesAreReason,
  invoiceNotesLocked,
  invoiceStatusError,
  invoiceStatusForm,
  invoiceStatusOptions,
  managedInvoiceCurrency,
  lang,
  l,
  nextDunningLevel,
  onCloseContractStatus,
  onCloseInvoiceManager,
  onContractCreateOpenChange,
  onContractCreateSignedAtChange,
  onContractCreateValidFromChange,
  onContractCreateStatusChange,
  onContractCreateSubmit,
  onContractSignedScanFileChange,
  onContractStatusSignedAtChange,
  onContractStatusScanFileChange,
  onContractStatusSubmit,
  onContractStatusValueChange,
  onCreateDunning,
  onDocumentUploadOpenChange,
  onDunningNoteChange,
  onError,
  onInvoiceDueDateChange,
  invoiceReleasingDraft,
  invoicePaymentTermDays,
  onInvoiceManageOpenChange,
  onInvoiceNotesChange,
  onInvoicePaidAmountChange,
  onInvoiceStatusSubmit,
  onInvoiceStatusValueChange,
  onProfileEditorOpenChange,
  onRelationEditorOpenChange,
  onSaved,
  orders,
  patientId,
  patientDetailStatusLabel,
  profileEditorOpen,
  profileEditorFocus = null,
  relationEditorOpen,
  textareaClassName,
}: PatientDetailOverlayLayersProps) {
  const hasFinancialDialogsOpen =
    contractCreateOpen || Boolean(contractStatusId) || Boolean(invoiceManageId);

  return (
    <>
      {profileEditorOpen ? (
        <Suspense fallback={null}>
          <LazyPatientProfileEditorSheet
            open={profileEditorOpen}
            patientId={patientId}
            detail={detail}
            dictionary={dictionary}
            lang={lang}
            statusLabel={patientDetailStatusLabel}
            onOpenChange={onProfileEditorOpenChange}
            onSaved={onSaved}
            onError={onError}
            initialFocus={profileEditorFocus}
          />
        </Suspense>
      ) : null}

      {relationEditorOpen ? (
        <Suspense fallback={null}>
          <LazyPatientRelationEditorSheet
            open={relationEditorOpen}
            patientId={patientId}
            selfPatientId={detail.id}
            canManageRelations={canManageRelations}
            editingRelation={editingRelation}
            dictionary={dictionary}
            textareaClassName={textareaClassName}
            onOpenChange={onRelationEditorOpenChange}
            onSaved={onSaved}
            onError={onError}
          />
        </Suspense>
      ) : null}

      {documentUploadOpen ? (
        <Suspense fallback={null}>
          <LazyPatientDocumentUploadDialog
            open={documentUploadOpen}
            initialForm={documentUploadInitialForm}
            patientId={patientId}
            orders={orders}
            appointments={appointments}
            dictionary={dictionary}
            l={l}
            lang={lang}
            textareaClassName={textareaClassName}
            statusLabel={patientDetailStatusLabel}
            formatDate={formatDate}
            onOpenChange={onDocumentUploadOpenChange}
            onSaved={onSaved}
            onError={onError}
          />
        </Suspense>
      ) : null}

      {hasFinancialDialogsOpen ? (
        <Suspense fallback={null}>
          <LazyPatientFinancialDialogs
            canManageInvoices={canManageInvoices}
            cancelLabel={dictionary.common_cancel}
            contractBusy={contractBusy}
            contractError={contractError}
            contractCreateForm={contractCreateForm}
            contractCreateOpen={contractCreateOpen}
            contractSignedScanFile={contractSignedScanFile}
            contractStatusForm={contractStatusForm}
            contractStatusId={contractStatusId}
            contractStatusScanFile={contractStatusScanFile}
            contractStatusOptions={contractStatusOptions}
            dunningBusy={dunningBusy}
            dunningError={dunningError}
            dunningEvents={dunningEvents}
            dunningNote={dunningNote}
            formatDateTime={formatDateTime}
            formatMoney={formatMoney}
            invoiceBusy={invoiceBusy}
            invoiceManageId={invoiceManageId}
            invoiceNotesAreReason={invoiceNotesAreReason}
            invoiceNotesLocked={invoiceNotesLocked}
            invoiceStatusError={invoiceStatusError}
            invoiceStatusForm={invoiceStatusForm}
            invoiceStatusOptions={invoiceStatusOptions}
            managedInvoiceCurrency={managedInvoiceCurrency}
            l={l}
            nextDunningLevel={nextDunningLevel}
            onCloseContractStatus={onCloseContractStatus}
            onCloseInvoiceManager={onCloseInvoiceManager}
            onContractCreateOpenChange={onContractCreateOpenChange}
            onContractCreateSignedAtChange={onContractCreateSignedAtChange}
            onContractCreateValidFromChange={onContractCreateValidFromChange}
            onContractCreateStatusChange={onContractCreateStatusChange}
            onContractCreateSubmit={onContractCreateSubmit}
            onContractSignedScanFileChange={onContractSignedScanFileChange}
            onContractStatusSignedAtChange={onContractStatusSignedAtChange}
            onContractStatusScanFileChange={onContractStatusScanFileChange}
            onContractStatusSubmit={onContractStatusSubmit}
            onContractStatusValueChange={onContractStatusValueChange}
            onCreateDunning={onCreateDunning}
            onDunningNoteChange={onDunningNoteChange}
            onInvoiceDueDateChange={onInvoiceDueDateChange}
            invoiceReleasingDraft={invoiceReleasingDraft}
            invoicePaymentTermDays={invoicePaymentTermDays}
            onInvoiceManageOpenChange={onInvoiceManageOpenChange}
            onInvoiceNotesChange={onInvoiceNotesChange}
            onInvoicePaidAmountChange={onInvoicePaidAmountChange}
            onInvoiceStatusSubmit={onInvoiceStatusSubmit}
            onInvoiceStatusValueChange={onInvoiceStatusValueChange}
            patientDetailStatusLabel={patientDetailStatusLabel}
            textareaClassName={textareaClassName}
          />
        </Suspense>
      ) : null}
    </>
  );
}
