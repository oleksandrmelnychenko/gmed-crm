import type { SetStateAction } from "react";
import { FileMinus, ListChecks, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner as ShellBanner,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import {
  INVOICE_STATUSES,
  canEditInvoiceDueDate,
  canPickInvoiceStatus,
  canStornoInvoice,
  invoiceStatusFormProblem,
  statusChangeReasonKind,
  statusFormEdited,
} from "../../model/invoice-model";
import {
  INVOICE_CREDIT_NOTE_SECTION_ID,
  getInvoiceStatusLabel,
  type InvoicesPageText,
  type StatusConfirmationState,
} from "../../model/invoices-page-helpers";
import type { InvoiceItem, InvoiceStatus, StatusForm } from "../../model/types";
import { ReleaseDueDateField } from "../release-due-date-field";
import { Field } from "../shared/invoices-primitives";

const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;

export type InvoiceStatusDialogProps = {
  open: boolean;
  detail: InvoiceItem | null;
  canManage: boolean;
  statusForm: StatusForm;
  statusOpenedForm: StatusForm | null;
  statusBusy: boolean;
  statusError: string | null;
  statusDirty: boolean;
  statusFormProblem: ReturnType<typeof invoiceStatusFormProblem>;
  statusNotesLocked: boolean;
  stornoConfirmOpen: boolean;
  stornoNeedsConfirmation: boolean;
  statusConfirmation: StatusConfirmationState | null;
  text: InvoicesPageText;
  onOpenChange: (open: boolean) => void;
  onStatusFormChange: (value: SetStateAction<StatusForm>) => void;
  onStornoConfirmOpenChange: (open: boolean) => void;
  onSaveStatus: (confirmed?: Record<string, boolean>) => void;
};

export function InvoiceStatusDialog({
  open,
  detail,
  canManage,
  statusForm,
  statusOpenedForm,
  statusBusy,
  statusError,
  statusDirty,
  statusFormProblem,
  statusNotesLocked,
  stornoConfirmOpen,
  stornoNeedsConfirmation,
  statusConfirmation,
  text,
  onOpenChange,
  onStatusFormChange,
  onStornoConfirmOpenChange,
  onSaveStatus,
}: InvoiceStatusDialogProps) {
  const { t, lang } = useLang();
  const invoiceStatusLabel = (status: string) => getInvoiceStatusLabel(status, t);

  return (
    <Dialog
      dirty={statusFormEdited(statusForm, statusOpenedForm)}
      open={open}
      onOpenChange={onOpenChange}
    >
      <DialogContent className="sm:max-w-2xl">
        <div className="space-y-5">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={ListChecks}>{t.invoices_status}</SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <div className="space-y-4 rounded-xl p-4">
            {statusError ? <ShellBanner tone="error">{statusError}</ShellBanner> : null}
            {stornoConfirmOpen && stornoNeedsConfirmation ? (
              <div
                role="alert"
                className="space-y-3 rounded-lg border border-amber-300/70 bg-amber-50 px-3 py-3 text-sm text-amber-900 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-100"
                data-testid="invoice-storno-confirmation"
              >
                <p>
                  {lang === "de"
                    ? `Rechnung ${detail?.invoice_number ?? ""} wirklich stornieren? Das lässt sich nicht zurücknehmen.`
                    : `Отменить счёт ${detail?.invoice_number ?? ""}? Это нельзя отменить.`}
                </p>
                <div className="flex flex-wrap justify-end gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    disabled={statusBusy}
                    onClick={() => onStornoConfirmOpenChange(false)}
                  >
                    {lang === "de" ? "Nicht stornieren" : "Не отменять"}
                  </Button>
                  <Button
                    type="button"
                    variant="destructive"
                    disabled={statusBusy}
                    data-testid="invoice-storno-confirm"
                    onClick={() => {
                      onStornoConfirmOpenChange(false);
                      onSaveStatus();
                    }}
                  >
                    {lang === "de" ? "Ja, Rechnung stornieren" : "Да, отменить счёт"}
                  </Button>
                </div>
              </div>
            ) : null}
            {statusConfirmation ? (
              <div
                role="alert"
                className="space-y-3 rounded-lg border border-amber-300/70 bg-amber-50 px-3 py-3 text-sm text-amber-900 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-100"
                data-testid="invoice-release-confirmation"
              >
                <p>{statusConfirmation.message}</p>
                <div className="flex justify-end">
                  <Button
                    type="button"
                    variant="outline"
                    disabled={statusBusy}
                    onClick={() =>
                      onSaveStatus({
                        ...statusConfirmation.confirmed,
                        [statusConfirmation.field]: true,
                      })
                    }
                  >
                    {text.confirmAndRelease}
                  </Button>
                </div>
              </div>
            ) : null}
            <div className="grid gap-4 lg:grid-cols-2">
              <Field label={t.users_status}>
                <NativeComboboxSelect
                  value={statusForm.status}
                  onChange={(event) => {
                    onStornoConfirmOpenChange(false);
                    onStatusFormChange((current) => ({
                      ...current,
                      status: event.target.value as InvoiceStatus,
                    }));
                  }}
                  className={selectClassName}
                  disabled={!canManage}
                >
                  {INVOICE_STATUSES.map((status) => (
                    <option
                      key={status}
                      value={status}
                      disabled={
                        !detail ||
                        !(
                          canPickInvoiceStatus(detail.status, status) ||
                          (status === "cancelled" && canStornoInvoice(detail))
                        )
                      }
                    >
                      {invoiceStatusLabel(status)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.invoices_due_at}>
                {detail?.status === "draft" && statusForm.status === "sent" ? (
                  <ReleaseDueDateField
                    className={shellInputClassName}
                    value={statusForm.dueDate}
                    termDays={detail.payment_term_days}
                    onChange={(value) =>
                      onStatusFormChange((current) => ({ ...current, dueDate: value }))
                    }
                    disabled={!canManage || !canEditInvoiceDueDate(detail)}
                  />
                ) : (
                  <Input
                    type="date"
                    className={shellInputClassName}
                    value={statusForm.dueDate}
                    onChange={(event) =>
                      onStatusFormChange((current) => ({
                        ...current,
                        dueDate: event.target.value,
                      }))
                    }
                    disabled={!canManage || (detail ? !canEditInvoiceDueDate(detail) : false)}
                  />
                )}
              </Field>
              {detail?.status === "draft" && statusForm.status === "sent" ? (
                <p className="rounded-lg bg-muted/50 px-3 py-2 text-xs leading-5 text-muted-foreground lg:col-span-2">
                  {t.revenue_invoices_release_hint}
                </p>
              ) : null}
              {statusFormProblem ? (
                <p role="alert" className="text-xs text-destructive lg:col-span-2">
                  {statusFormProblem === "due_date_before_invoice_date"
                    ? t.revenue_invoices_due_date_before_invoice_date
                    : statusFormProblem === "reason_required"
                      ? t.revenue_invoices_reason_required
                      : t.revenue_invoices_due_date_locked}
                </p>
              ) : null}
              {detail && statusChangeReasonKind(detail, statusForm.status) ? (
                <Field label={t.revenue_invoices_status_reason} className="lg:col-span-2">
                  <Input
                    className={shellInputClassName}
                    value={statusForm.reason}
                    maxLength={1000}
                    onChange={(event) =>
                      onStatusFormChange((current) => ({
                        ...current,
                        reason: event.target.value,
                      }))
                    }
                    disabled={!canManage}
                    data-testid="invoice-status-reason"
                  />
                </Field>
              ) : null}
              <Field label={text.notes} className="lg:col-span-2">
                <textarea
                  className={textareaClassName}
                  value={statusForm.notes}
                  onChange={(event) =>
                    onStatusFormChange((current) => ({
                      ...current,
                      notes: event.target.value,
                    }))
                  }
                  disabled={!canManage || statusNotesLocked}
                />
                {statusNotesLocked &&
                detail &&
                !canStornoInvoice(detail) &&
                detail.status !== "cancelled" ? (
                  <div
                    className="flex flex-wrap items-center gap-2"
                    data-testid="invoice-status-credit-note-hint"
                  >
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-7 gap-1.5 rounded-lg"
                      onClick={() => {
                        onOpenChange(false);
                        window.setTimeout(() => {
                          document
                            .getElementById(INVOICE_CREDIT_NOTE_SECTION_ID)
                            ?.scrollIntoView({ behavior: "smooth", block: "start" });
                        }, 0);
                      }}
                    >
                      <FileMinus className="size-3.5" />
                      {t.revenue_invoices_open_credit_note}
                    </Button>
                  </div>
                ) : null}
              </Field>
            </div>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={
                  statusBusy ||
                  !canManage ||
                  !statusDirty ||
                  Boolean(statusFormProblem) ||
                  (stornoConfirmOpen && stornoNeedsConfirmation)
                }
                onClick={() => {
                  if (stornoNeedsConfirmation) {
                    onStornoConfirmOpenChange(true);
                    return;
                  }
                  onSaveStatus();
                }}
              >
                {statusBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {detail?.status === "draft" && statusForm.status === "sent"
                  ? lang === "de"
                    ? "Rechnung ausstellen"
                    : "Выставить счёт"
                  : text.saveInvoice}
              </Button>
            </div>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
