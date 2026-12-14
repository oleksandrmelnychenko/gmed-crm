import { LoaderCircle, Trash2 } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { documentTextareaClassName as textareaClassName } from "../../appearance/document-tones";
import type { DocumentsPageTranslations } from "../../model/document-page-helpers";
import { Banner, Field } from "../shared/document-page-primitives";

export type DeleteDocumentFileDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onConfirm: () => void;
  targetName: string | undefined;
  deleteBusy: boolean;
  deleteError: string;
  deleteReason: string;
  onDeleteReasonChange: (value: string) => void;
  t: DocumentsPageTranslations;
};

export function DeleteDocumentFileDialog({
  open,
  onOpenChange,
  onConfirm,
  targetName,
  deleteBusy,
  deleteError,
  deleteReason,
  onDeleteReasonChange,
  t,
}: DeleteDocumentFileDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={Trash2}
        title={t.documents_delete_file}
        description={targetName || undefined}
        maxWidthClassName="sm:max-w-xl"
        onSubmit={(event) => {
          event.preventDefault();
          onConfirm();
        }}
        footer={
          <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
            <Button
              type="button"
              variant="outline"
              disabled={deleteBusy}
              onClick={() => onOpenChange(false)}
            >
              {t.common_cancel}
            </Button>
            <Button
              type="submit"
              variant="destructive"
              disabled={deleteBusy}
            >
              {deleteBusy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <Trash2 className="size-4" />
              )}
              {deleteBusy ? t.documents_deleting : t.documents_delete_file_confirm}
            </Button>
          </div>
        }
      >
        {deleteError ? <Banner tone="error">{deleteError}</Banner> : null}
        <Banner tone="warning">{t.documents_delete_file_hint}</Banner>
        <Field label={t.documents_delete_file_reason} required>
          <textarea
            value={deleteReason}
            onChange={(event) => onDeleteReasonChange(event.target.value)}
            placeholder={t.documents_delete_file_reason_placeholder}
            className={textareaClassName}
          />
        </Field>
      </AdminDialogScaffold>
    </Dialog>
  );
}

export default DeleteDocumentFileDialog;
