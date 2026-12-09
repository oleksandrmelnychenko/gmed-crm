import { useRef, type ChangeEvent, type FormEvent } from "react";

import { BellRing, FilePenLine, FileSignature, FileText, LoaderCircle, NotebookPen, ReceiptText, Upload, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import {
  Banner,
  Field as FormField,
  inputClass,
  selectClass,
} from "@/components/ui-shell";

import { t as translateCatalog, useLang, type Lang } from "@/lib/i18n";

import {
  automaticDunningNote,
  dunningDeadlineHint,
  dunningDeadlineRunning,
} from "@/pages/invoices/model/invoice-dunning";

import type { DunningEvent } from "../../model/detail-tab-types";
import { SIGNED_CONTRACT_SCAN_ACCEPT } from "../../model/signed-contract-scan";
import { FormSection, PatientFormSection } from "../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";
import { ReleaseDueDateField } from "@/pages/invoices/ui/release-due-date-field";

/** Dunning levels read as on the invoices page, never as raw keys. */
function dunningLevelLabel(level: string, lang: Lang) {
  const tr = translateCatalog(lang);
  switch (level) {
    case "first":
      return tr.revenue_dunning_level_first;
    case "second":
      return tr.revenue_dunning_level_second;
    case "collections":
      return tr.revenue_dunning_level_collections;
    default:
      return level;
  }
}

type LocalizeFn = (key: string) => string;
type StatusLabelFn = (status: string) => string;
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

type PatientFinancialDialogsProps = {
  canManageInvoices: boolean;
  cancelLabel: string;
  contractBusy: boolean;
  contractError?: string;
  contractCreateForm: ContractFormState & { validFrom: string };
  contractCreateOpen: boolean;
  contractSignedScanFile?: File | null;
  contractStatusForm: ContractFormState;
  contractStatusId: string;
  contractStatusScanFile?: File | null;
  contractStatusOptions: readonly string[];
  dunningBusy: boolean;
  dunningError?: string;
  dunningEvents: DunningEvent[];
  dunningNote: string;
  formatDateTime: DateTimeFormatter;
  formatMoney: MoneyFormatter;
  invoiceBusy: boolean;
  invoiceManageId: string;
  /** The status change asks for a reason (cancellation, dunning block). */
  invoiceNotesAreReason: boolean;
  /** The printed remark is fixed with the release, like the positions. */
  invoiceNotesLocked: boolean;
  invoiceStatusError?: string;
  invoiceStatusForm: InvoiceStatusFormState;
  invoiceStatusOptions: readonly string[];
  managedInvoiceCurrency?: string | null;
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
  onDunningNoteChange: (value: string) => void;
  onInvoiceDueDateChange: (value: string) => void;
  /** The status change releases a draft: due date from the release, named button. */
  invoiceReleasingDraft?: boolean;
  invoicePaymentTermDays?: number;
  onInvoiceManageOpenChange: (open: boolean) => void;
  onInvoiceNotesChange: (value: string) => void;
  onInvoicePaidAmountChange: (value: string) => void;
  onInvoiceStatusSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  onInvoiceStatusValueChange: (value: string) => void;
  patientDetailStatusLabel: StatusLabelFn;
  textareaClassName: string;
};

type ContractCreateFooterProps = {
  busy: boolean;
  cancelLabel: string;
  submitLabel: string;
  onCancel: () => void;
};

function ContractCreateFooter({
  busy,
  cancelLabel,
  submitLabel,
  onCancel,
}: ContractCreateFooterProps) {
  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="h-8 rounded-lg"
        onClick={onCancel}
      >
        {cancelLabel}
      </Button>
      <Button type="submit" size="sm" className="h-8 rounded-lg gap-1.5" disabled={busy}>
        {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
        {submitLabel}
      </Button>
    </>
  );
}

function SignedContractScanPicker({
  file,
  disabled,
  label,
  hint,
  onChange,
  testId,
}: {
  file: File | null | undefined;
  disabled: boolean;
  label: string;
  hint: string;
  onChange: (file: File | null) => void;
  testId: string;
}) {
  const { lang } = useLang();
  const inputRef = useRef<HTMLInputElement | null>(null);
  const de = lang === "de";

  return (
    <div className="space-y-2 rounded-lg border border-border/60 bg-muted/20 p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-xs font-medium text-foreground">{label}</span>
        <input
          ref={inputRef}
          type="file"
          accept={SIGNED_CONTRACT_SCAN_ACCEPT}
          className="hidden"
          data-testid={`${testId}-input`}
          onChange={(event: ChangeEvent<HTMLInputElement>) => {
            onChange(event.target.files?.[0] ?? null);
            event.target.value = "";
          }}
        />
        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 gap-1.5 rounded-lg text-xs"
            disabled={disabled}
            data-testid={`${testId}-button`}
            onClick={() => inputRef.current?.click()}
          >
            <Upload className="size-3.5" />
            {file
              ? de
                ? "Andere Datei wählen"
                : "Выбрать другой файл"
              : de
                ? "PDF / Scan auswählen"
                : "Выбрать PDF / скан"}
          </Button>
          {file ? (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              className="size-7 rounded-lg text-muted-foreground hover:text-foreground"
              disabled={disabled}
              aria-label={de ? "Datei entfernen" : "Удалить файл"}
              onClick={() => onChange(null)}
            >
              <X className="size-3.5" />
            </Button>
          ) : null}
        </div>
      </div>
      {file ? (
        <p className="inline-flex max-w-full items-center gap-1.5 text-xs font-medium text-emerald-700 dark:text-emerald-300">
          <FileText className="size-3.5 shrink-0" />
          <span className="truncate">{file.name}</span>
        </p>
      ) : null}
      <p className="text-[11px] leading-4 text-muted-foreground">{hint}</p>
    </div>
  );
}

type DunningEventsListProps = {
  currency?: string | null;
  dunningEvents: DunningEvent[];
  formatDateTime: DateTimeFormatter;
  formatMoney: MoneyFormatter;
  l: LocalizeFn;
};

function DunningEventsList({
  currency,
  dunningEvents,
  formatDateTime,
  formatMoney,
  l,
}: DunningEventsListProps) {
  const { lang } = useLang();
  return (
    <div className="mt-4 space-y-3">
      {dunningEvents.length === 0 ? (
        <p className="text-sm text-muted-foreground">{l("patients_not_recorded_yet")}</p>
      ) : (
        dunningEvents.map((event) => (
          <div key={event.id} className="rounded-xl border border-border bg-card px-4 py-3">
            <div className="flex items-center justify-between gap-3">
              <Badge variant="outline" className="rounded-full text-[10px]">
                {dunningLevelLabel(event.level, lang)}
              </Badge>
              <span className="text-xs text-muted-foreground">{formatDateTime(event.sent_at)}</span>
            </div>
            <div className="mt-2 space-y-1 text-sm text-muted-foreground">
              <p>{l("patients_balance_due")}: <span className="money">{formatMoney(event.balance_due, currency ?? undefined)}</span></p>
              {/* The automatic run is the system, not a person (QA D2-12). */}
              <p>
                {l("patients_created_by")}:{" "}
                {event.automatic ? (lang === "de" ? "System" : "Система") : event.created_by_name}
              </p>
              {event.automatic ? (
                <p>{automaticDunningNote(event.level, lang)}</p>
              ) : event.note ? (
                <p>{event.note}</p>
              ) : null}
            </div>
          </div>
        ))
      )}
    </div>
  );
}

type ContractCreateDialogProps = Pick<
  PatientFinancialDialogsProps,
  | "cancelLabel"
  | "contractBusy"
  | "contractError"
  | "contractCreateForm"
  | "contractCreateOpen"
  | "contractSignedScanFile"
  | "contractStatusOptions"
  | "l"
  | "onContractCreateOpenChange"
  | "onContractCreateSignedAtChange"
  | "onContractCreateValidFromChange"
  | "onContractCreateStatusChange"
  | "onContractCreateSubmit"
  | "onContractSignedScanFileChange"
  | "patientDetailStatusLabel"
>;

function ContractCreateDialog({
  cancelLabel,
  contractBusy,
  contractError,
  contractCreateForm,
  contractCreateOpen,
  contractSignedScanFile,
  contractStatusOptions,
  l,
  onContractCreateOpenChange,
  onContractCreateSignedAtChange,
  onContractCreateValidFromChange,
  onContractCreateStatusChange,
  onContractCreateSubmit,
  onContractSignedScanFileChange,
  patientDetailStatusLabel,
}: ContractCreateDialogProps) {
  const { t, lang } = useLang();
  const de = lang === "de";
  const hasSignedScan = Boolean(contractSignedScanFile);
  return (
    <PatientSheetScaffold icon={FileSignature} presentation="dialog" open={contractCreateOpen} onOpenChange={onContractCreateOpenChange} width="narrow" onSubmit={onContractCreateSubmit}
      title={l("patients_create_framework_contract")}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <ContractCreateFooter
          busy={contractBusy}
          cancelLabel={cancelLabel}
          submitLabel={
            hasSignedScan
              ? de
                ? "Unterschriebenen Vertrag importieren"
                : "Импортировать подписанный договор"
              : l("patients_create_contract")
          }
          onCancel={() => onContractCreateOpenChange(false)}
        />
      }
    >
      {contractError ? <Banner tone="error">{contractError}</Banner> : null}
      <PatientFormSection icon={FileSignature} title={l("patients_contract")}>
        <div className="grid gap-3 md:grid-cols-2">
          <FormField label={t.contracts_valid_from} htmlFor="contract-valid-from" className="md:col-span-2">
            <Input
              id="contract-valid-from"
              type="date"
              required
              value={contractCreateForm.validFrom}
              onChange={(event) => onContractCreateValidFromChange(event.target.value)}
              className={inputClass}
            />
          </FormField>
          <FormField label={l("patients_status")} htmlFor="contract-status">
          <NativeComboboxSelect
            id="contract-status"
            value={hasSignedScan ? "signed" : contractCreateForm.status}
            disabled={hasSignedScan}
            onChange={(event) => onContractCreateStatusChange(event.target.value ?? contractCreateForm.status)}
            className={selectClass}
          >
              {/* A new contract is signed only through its signed document (owner decision 2026-10-11). */}
              {(hasSignedScan
                ? ["signed"]
                : contractStatusOptions.filter((status) => status !== "signed")
              ).map((status) => (
                <option key={status} value={status}>
                  {patientDetailStatusLabel(status)}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>
          <FormField
            label={l("patients_signed_at")}
            htmlFor="contract-signed-at"
          >
          <Input
            id="contract-signed-at"
            type="datetime-local"
            value={contractCreateForm.signedAt}
            onChange={(event) => onContractCreateSignedAtChange(event.target.value)}
            className={inputClass}
          />
          </FormField>
        </div>
        {onContractSignedScanFileChange ? (
          <SignedContractScanPicker
            file={contractSignedScanFile}
            disabled={contractBusy}
            label={
              de
                ? "Scan eines bereits unterschriebenen Vertrags (Migration, optional)"
                : "Скан подписанного старого договора (миграция, опционально)"
            }
            hint={
              hasSignedScan
                ? de
                  ? "Der Scan wird als unterschriebener Rahmenvertrag abgelegt und der Vertrag direkt auf «Unterschrieben» gesetzt."
                  : "Скан сохранится в документах как подписанный рамочный договор, а договор сразу перейдёт в статус «Подписан»."
                : de
                  ? "Für Bestandspatienten: hängen Sie den Scan des bereits unterschriebenen Altvertrags an, um ihn in einem Schritt als unterschrieben anzulegen."
                  : "Для существующих пациентов: прикрепите скан уже подписанного старого договора, чтобы перенести его в систему в один шаг."
            }
            onChange={onContractSignedScanFileChange}
            testId="contract-create-signed-scan"
          />
        ) : null}
      </PatientFormSection>
    </PatientSheetScaffold>
  );
}

type ContractStatusDialogProps = Pick<
  PatientFinancialDialogsProps,
  | "cancelLabel"
  | "contractBusy"
  | "contractError"
  | "contractStatusForm"
  | "contractStatusId"
  | "contractStatusScanFile"
  | "contractStatusOptions"
  | "l"
  | "onCloseContractStatus"
  | "onContractStatusSignedAtChange"
  | "onContractStatusScanFileChange"
  | "onContractStatusSubmit"
  | "onContractStatusValueChange"
  | "patientDetailStatusLabel"
>;

function ContractStatusDialog({
  contractBusy,
  contractError,
  contractStatusForm,
  contractStatusId,
  contractStatusScanFile,
  contractStatusOptions,
  l,
  onCloseContractStatus,
  onContractStatusSignedAtChange,
  onContractStatusScanFileChange,
  onContractStatusSubmit,
  onContractStatusValueChange,
  patientDetailStatusLabel,
}: ContractStatusDialogProps) {
  const { lang } = useLang();
  const de = lang === "de";
  return (
    <PatientSheetScaffold
      icon={FilePenLine}
      requireChanges
      open={Boolean(contractStatusId)}
      onOpenChange={(open) => {
        if (!open) onCloseContractStatus();
      }}
      width="narrow"
      onSubmit={onContractStatusSubmit}
      title={l("patients_update_contract_status")}
      description={l("patients_adjust_lifecycle_and_validity_dates_without_leaving_the")}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={onCloseContractStatus}
          >
            {l("patients_cancel")}
          </Button>
          <Button type="submit" size="sm" className="h-8 rounded-lg gap-1.5" disabled={contractBusy}>
            {contractBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {l("patients_save_status")}
          </Button>
        </>
      }
    >
      {contractError ? <Banner tone="error">{contractError}</Banner> : null}
      <FormSection icon={FileSignature} title={l("patients_contract")}>
        <div className="grid gap-3 md:grid-cols-2">
          <FormField label={l("patients_status")} htmlFor="contract-status-edit">
            <NativeComboboxSelect
              id="contract-status-edit"
              value={contractStatusForm.status}
              onChange={(event) => onContractStatusValueChange(event.target.value ?? contractStatusForm.status)}
              className={selectClass}
            >
              {contractStatusOptions.map((status) => (
                <option key={status} value={status}>
                  {patientDetailStatusLabel(status)}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>
          <FormField
            label={l("patients_signed_at")}
            htmlFor="contract-signed-at-edit"
          >
            <Input
              id="contract-signed-at-edit"
              type="datetime-local"
              value={contractStatusForm.signedAt}
              onChange={(event) => onContractStatusSignedAtChange(event.target.value)}
              className={inputClass}
            />
          </FormField>
        </div>
        {contractStatusForm.status === "signed" && onContractStatusScanFileChange ? (
          <SignedContractScanPicker
            file={contractStatusScanFile}
            disabled={contractBusy}
            label={
              de
                ? "Scan des unterschriebenen Vertrags (optional, falls noch nicht hochgeladen)"
                : "Скан подписанного договора (опционально, если ещё не загружен)"
            }
            hint={
              de
                ? "Wird vor der Statusänderung als unterschriebener Rahmenvertrag hochgeladen."
                : "Будет загружен как подписанный рамочный договор перед сменой статуса на «Подписан»."
            }
            onChange={onContractStatusScanFileChange}
            testId="contract-status-signed-scan"
          />
        ) : null}
      </FormSection>
    </PatientSheetScaffold>
  );
}

type InvoiceManagerDialogProps = Pick<
  PatientFinancialDialogsProps,
  | "canManageInvoices"
  | "dunningBusy"
  | "dunningError"
  | "dunningEvents"
  | "dunningNote"
  | "formatDateTime"
  | "formatMoney"
  | "invoiceBusy"
  | "invoiceManageId"
  | "invoiceNotesAreReason"
  | "invoiceNotesLocked"
  | "invoiceStatusError"
  | "invoiceStatusForm"
  | "invoiceStatusOptions"
  | "managedInvoiceCurrency"
  | "l"
  | "nextDunningLevel"
  | "onCloseInvoiceManager"
  | "onCreateDunning"
  | "onDunningNoteChange"
  | "onInvoiceDueDateChange"
  | "invoiceReleasingDraft"
  | "invoicePaymentTermDays"
  | "onInvoiceManageOpenChange"
  | "onInvoiceNotesChange"
  | "onInvoicePaidAmountChange"
  | "onInvoiceStatusSubmit"
  | "onInvoiceStatusValueChange"
  | "patientDetailStatusLabel"
  | "textareaClassName"
>;

/**
 * Whether the Patient Card invoice status dialog must block Save because a
 * Storno or dunning block requires a reason of at least 3 trimmed characters
 * (QA T4-14, matching `/invoices` and the server's 3–1000 character rule).
 */
export function patientInvoiceStatusReasonTooShort(
  notesAreReason: boolean,
  notes: string,
): boolean {
  return notesAreReason && notes.trim().length < 3;
}

function InvoiceManagerDialog({
  canManageInvoices,
  dunningBusy,
  dunningError,
  dunningEvents,
  dunningNote,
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
  l,
  nextDunningLevel,
  onCloseInvoiceManager,
  onCreateDunning,
  onDunningNoteChange,
  onInvoiceDueDateChange,
  invoiceReleasingDraft,
  invoicePaymentTermDays,
  onInvoiceManageOpenChange,
  onInvoiceNotesChange,
  onInvoicePaidAmountChange,
  onInvoiceStatusSubmit,
  onInvoiceStatusValueChange,
  patientDetailStatusLabel,
  textareaClassName,
}: InvoiceManagerDialogProps) {
  const { t, lang } = useLang();
  const dunningDeadline = dunningDeadlineRunning(dunningEvents, nextDunningLevel(dunningEvents));
  const invoiceReasonTooShort = patientInvoiceStatusReasonTooShort(
    invoiceNotesAreReason,
    invoiceStatusForm.notes,
  );
  return (
    <PatientSheetScaffold
      icon={ReceiptText}
      requireChanges
      open={Boolean(invoiceManageId)}
      onOpenChange={onInvoiceManageOpenChange}
      width="form-heavy"
      onSubmit={onInvoiceStatusSubmit}
      title={l("patients_manage_invoice")}
      description={l("patients_update_billing_status_and_continue_dunning_flow_directly")}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={onCloseInvoiceManager}
          >
            {l("patients_close")}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 rounded-lg gap-1.5"
            disabled={invoiceBusy || invoiceReasonTooShort}
          >
            {invoiceBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {invoiceReleasingDraft ? (lang === "de" ? "Rechnung ausstellen" : "Выставить счёт") : l("patients_save_invoice")}
          </Button>
        </>
      }
    >
      {invoiceStatusError ? <Banner tone="error">{invoiceStatusError}</Banner> : null}
      <FormSection icon={ReceiptText} title={l("patients_invoice")}>
        <div className="grid gap-3 md:grid-cols-2">
          <FormField label={l("patients_status")} htmlFor="invoice-status-edit">
            <NativeComboboxSelect
              id="invoice-status-edit"
              value={invoiceStatusForm.status}
              onChange={(event) => onInvoiceStatusValueChange(event.target.value ?? invoiceStatusForm.status)}
              className={selectClass}
            >
              {invoiceStatusOptions.map((status) => (
                <option key={status} value={status}>
                  {patientDetailStatusLabel(status)}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>
          <FormField label={l("patients_due_date")} htmlFor="invoice-due-date-edit">
            {invoiceReleasingDraft ? (
              <ReleaseDueDateField
                value={invoiceStatusForm.dueDate}
                termDays={invoicePaymentTermDays}
                onChange={onInvoiceDueDateChange}
                className={inputClass}
              />
            ) : (
              <Input
                id="invoice-due-date-edit"
                type="date"
                value={invoiceStatusForm.dueDate}
                onChange={(event) => onInvoiceDueDateChange(event.target.value)}
                className={inputClass}
              />
            )}
          </FormField>
          <FormField label={l("patients_paid_amount")} htmlFor="invoice-paid-amount-edit">
            {/* Payments are recorded in the invoice payment journal (invoices
                page); the paid amount here is read-only. */}
            <Input
              id="invoice-paid-amount-edit"
              value={invoiceStatusForm.paidAmount}
              onChange={(event) => onInvoicePaidAmountChange(event.target.value)}
              className={inputClass}
              placeholder="0.00"
              readOnly
            />
          </FormField>
        </div>
      </FormSection>

      <FormSection icon={NotebookPen} title={l("patients_additional")}>
        <FormField
          label={invoiceNotesAreReason ? t.revenue_invoices_status_reason : l("appointments_notes")}
          htmlFor="invoice-notes-edit"
          required={invoiceNotesAreReason}
        >
          <textarea
            id="invoice-notes-edit"
            className={textareaClassName}
            value={invoiceStatusForm.notes}
            onChange={(event) => onInvoiceNotesChange(event.target.value)}
            placeholder={
              invoiceNotesLocked
                ? undefined
                : invoiceNotesAreReason
                  ? lang === "de"
                    ? "Begründung angeben (3–1000 Zeichen)"
                    : "Укажите причину (от 3 до 1000 символов)"
                  : l("patients_billing_notes_or_payment_confirmation_details")
            }
            required={invoiceNotesAreReason}
            maxLength={invoiceNotesAreReason ? 1000 : undefined}
            aria-invalid={invoiceReasonTooShort || undefined}
            aria-describedby={invoiceNotesAreReason ? "invoice-notes-edit-hint" : undefined}
            disabled={invoiceNotesLocked}
          />
          {invoiceNotesAreReason ? (
            <p
              id="invoice-notes-edit-hint"
              role={invoiceReasonTooShort ? "alert" : undefined}
              className={
                invoiceReasonTooShort
                  ? "text-xs text-destructive"
                  : "text-xs text-muted-foreground"
              }
            >
              {invoiceReasonTooShort
                ? t.revenue_invoices_reason_required
                : lang === "de"
                  ? "Wird auf dem Stornobeleg bzw. beim Mahnstopp protokolliert (3–1000 Zeichen)."
                  : "Указывается в документе сторно или при блокировке напоминаний (от 3 до 1000 символов)."}
            </p>
          ) : null}
        </FormField>
      </FormSection>

      <FormSection
        icon={BellRing}
        title={l("patients_dunning")}
        accessory={
          canManageInvoices && nextDunningLevel(dunningEvents) ? (
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              onClick={() => void onCreateDunning()}
              disabled={dunningBusy || Boolean(dunningDeadline)}
              aria-describedby={dunningDeadline ? "patient-dunning-deadline" : undefined}
            >
              {dunningBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {l("patients_send")}: {dunningLevelLabel(nextDunningLevel(dunningEvents) ?? "", lang)}
            </Button>
          ) : null
        }
      >
        {dunningError ? <Banner tone="error">{dunningError}</Banner> : null}
        {canManageInvoices && dunningDeadline ? (
          // The next level waits for the previous letter's deadline (QA D2-06);
          // the CEO sends it earlier from the invoice card, with a reason.
          <p id="patient-dunning-deadline" className="text-xs leading-5 text-amber-800 dark:text-amber-200">
            {dunningDeadlineHint(dunningDeadline, lang, false)}
          </p>
        ) : null}
        <div className="mt-3">
          <FormField label={l("patients_reminder_note")} htmlFor="dunning-note">
            <textarea
              id="dunning-note"
              className={textareaClassName}
              value={dunningNote}
              onChange={(event) => onDunningNoteChange(event.target.value)}
              placeholder={l("patients_optional_note_for_billing_trail")}
            />
          </FormField>
        </div>
        <DunningEventsList
          currency={managedInvoiceCurrency}
          dunningEvents={dunningEvents}
          formatDateTime={formatDateTime}
          formatMoney={formatMoney}
          l={l}
        />
      </FormSection>
    </PatientSheetScaffold>
  );
}

export function PatientFinancialDialogs(props: PatientFinancialDialogsProps) {
  return (
    <>
      <ContractCreateDialog {...props} />
      <ContractStatusDialog {...props} />
      <InvoiceManagerDialog {...props} />
    </>
  );
}
