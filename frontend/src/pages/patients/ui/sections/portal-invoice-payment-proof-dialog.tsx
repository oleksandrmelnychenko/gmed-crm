import type { FormEvent } from "react";
import { LoaderCircle, Upload } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { FilePicker } from "@/components/ui/file-picker";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import type { PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";

import {
  portalUploadProblemMessage,
  type PortalInvoicesCopy,
} from "../../model/portal-invoices-model";
import { PORTAL_UPLOAD_ACCEPT, portalUploadProblem } from "../../model/portal-upload-types";

export function PortalInvoicePaymentProofDialog({
  open,
  uploadBusy,
  uploadFile,
  uploadNote,
  uploadError,
  portalLang,
  copy,
  onOpenChange,
  onFileSelect,
  onNoteChange,
  onSubmit,
}: {
  open: boolean;
  uploadBusy: boolean;
  uploadFile: File | null;
  uploadNote: string;
  uploadError: string;
  portalLang: PortalLang;
  copy: PortalInvoicesCopy;
  onOpenChange: (open: boolean) => void;
  onFileSelect: (file: File | null, error: string) => void;
  onNoteChange: (note: string) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        title={copy.uploadPaymentProof}
        maxWidthClassName="sm:max-w-xl"
        bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
        onSubmit={(event) => void onSubmit(event)}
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
              onFileSelect(file, problem ? portalUploadProblemMessage(problem, portalLang) : "");
            }}
          />
        </Field>
        <Field label={copy.note} htmlFor="invoice-payment-proof-note">
          <textarea
            id="invoice-payment-proof-note"
            className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
            placeholder={copy.notePlaceholder}
            value={uploadNote}
            onChange={(event) => onNoteChange(event.target.value)}
          />
        </Field>
        {uploadError ? <Banner tone="error">{uploadError}</Banner> : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}
