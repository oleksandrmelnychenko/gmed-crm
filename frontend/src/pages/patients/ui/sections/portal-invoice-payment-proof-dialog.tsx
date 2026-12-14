import { useState, type FormEvent } from "react";
import { LoaderCircle, Upload } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { FilePicker } from "@/components/ui/file-picker";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import type { PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import { uploadPortalPaymentProof } from "@/pages/patients/data/portal-api";
import type { PortalInvoiceItem } from "@/pages/patients/model/portal-shared";

import {
  portalUploadProblemMessage,
  type PortalInvoicesCopy,
} from "../../model/portal-invoices-model";
import { PORTAL_UPLOAD_ACCEPT, portalUploadProblem } from "../../model/portal-upload-types";

export function PortalInvoicePaymentProofDialog({
  open,
  invoice,
  uploadBusy,
  portalLang,
  copy,
  onOpenChange,
  onUploadBusyChange,
  onUploaded,
}: {
  open: boolean;
  invoice: Pick<PortalInvoiceItem, "id" | "invoice_number" | "order_id"> | null;
  uploadBusy: boolean;
  portalLang: PortalLang;
  copy: PortalInvoicesCopy;
  onOpenChange: (open: boolean) => void;
  onUploadBusyChange: (busy: boolean) => void;
  onUploaded: () => void;
}) {
  const [uploadFile, setUploadFile] = useState<File | null>(null);
  const [uploadNote, setUploadNote] = useState("");
  const [uploadError, setUploadError] = useState("");

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!invoice || uploadBusy) return;
    if (!uploadFile) {
      setUploadError(copy.chooseFileFirst);
      return;
    }
    const problem = portalUploadProblem(uploadFile);
    if (problem) {
      setUploadError(portalUploadProblemMessage(problem, portalLang));
      return;
    }

    onUploadBusyChange(true);
    setUploadError("");

    try {
      const formData = new FormData();
      formData.set("file", uploadFile);
      if (invoice.order_id) {
        formData.set("order_id", invoice.order_id);
      }
      formData.set("invoice_id", invoice.id);
      formData.set("upload_kind", "payment_proof");
      formData.set("auto_name", `${copy.paymentProof} ${invoice.invoice_number}`);
      if (uploadNote.trim()) {
        formData.set("notes", uploadNote.trim());
      }

      await uploadPortalPaymentProof(formData);
      clearApiCache("/me/invoices");
      clearApiCache("/me/account-statement");
      clearApiCache(`/me/invoices/${invoice.id}`);
      onUploaded();
    } catch (err) {
      setUploadError(err instanceof Error ? err.message : copy.failedToUploadProof);
      onUploadBusyChange(false);
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (uploadBusy) return;
        if (!nextOpen) {
          setUploadFile(null);
          setUploadNote("");
          setUploadError("");
        }
        onOpenChange(nextOpen);
      }}
    >
      <AdminDialogScaffold
        title={copy.uploadPaymentProof}
        maxWidthClassName="sm:max-w-xl"
        bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
        onSubmit={(event) => void handleSubmit(event)}
        footer={
          <div className="flex flex-col-reverse gap-2 px-4 py-3 sm:flex-row sm:flex-wrap sm:justify-end">
            <Button
              type="button"
              variant="outline"
              className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
              disabled={uploadBusy}
              onClick={() => onOpenChange(false)}
            >
              {copy.cancel}
            </Button>
            <Button
              type="submit"
              className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
              disabled={uploadBusy}
            >
              {uploadBusy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <Upload className="size-4" />
              )}
              {copy.sendProof}
            </Button>
          </div>
        }
      >
        <Field label={copy.file} htmlFor="invoice-payment-proof">
          <FilePicker
            id="invoice-payment-proof"
            selected={uploadFile}
            accept={PORTAL_UPLOAD_ACCEPT}
            onChange={(event) => {
              const file = event.target.files?.[0] ?? null;
              const problem = file ? portalUploadProblem(file) : null;
              setUploadFile(file);
              setUploadError(problem ? portalUploadProblemMessage(problem, portalLang) : "");
            }}
          />
        </Field>
        <Field label={copy.note} htmlFor="invoice-payment-proof-note">
          <textarea
            id="invoice-payment-proof-note"
            className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
            placeholder={copy.notePlaceholder}
            value={uploadNote}
            onChange={(event) => setUploadNote(event.target.value)}
          />
        </Field>
        {uploadError ? <Banner tone="error">{uploadError}</Banner> : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}
