import {
  useRef,
  useState,
  type Dispatch,
  type DragEvent,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  FileText,
  FolderInput,
  FolderPlus,
  LoaderCircle,
  ScanLine,
  Upload,
  X,
} from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import {
  MAX_DOCUMENT_UPLOAD_BYTES,
  useDocumentPageLanguageHelpers,
  type DocumentsPageMetaText,
  type DocumentsPageTranslations,
  type IntakeUploadItem,
} from "../../model/document-page-helpers";
import { Banner } from "../shared/document-page-primitives";

export type IntakeBatchUploadDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  intakeUploadBusy: boolean;
  intakeUploadError: string;
  intakeUploadItems: IntakeUploadItem[];
  setIntakeUploadItems: Dispatch<SetStateAction<IntakeUploadItem[]>>;
  onAddFiles: (files: FileList | File[]) => void;
  scanBridgeReady: boolean;
  intakeScanBusy: boolean;
  onScan: () => void;
  t: DocumentsPageTranslations;
  metaText: DocumentsPageMetaText;
};

export function IntakeBatchUploadDialog({
  open,
  onOpenChange,
  onSubmit,
  intakeUploadBusy,
  intakeUploadError,
  intakeUploadItems,
  setIntakeUploadItems,
  onAddFiles,
  scanBridgeReady,
  intakeScanBusy,
  onScan,
  t,
  metaText,
}: IntakeBatchUploadDialogProps) {
  const { formatFileSize } = useDocumentPageLanguageHelpers();
  const intakeFileInput = useRef<HTMLInputElement>(null);
  const [intakeDragActive, setIntakeDragActive] = useState(false);

  function handleIntakeDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setIntakeDragActive(false);
    if (intakeUploadBusy) return;
    onAddFiles(event.dataTransfer.files);
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (intakeUploadBusy) return;
        onOpenChange(nextOpen);
        if (!nextOpen) {
          setIntakeDragActive(false);
        }
      }}
    >
      <AdminDialogScaffold
        icon={FolderInput}
        title={metaText.intakeUploadTitle}
        onSubmit={onSubmit}
        maxWidthClassName="sm:max-w-lg"
        footer={
          <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
            <Button
              type="button"
              variant="outline"
              disabled={intakeUploadBusy}
              onClick={() => onOpenChange(false)}
            >
              {t.common_close}
            </Button>
            <Button
              type="submit"
              disabled={
                intakeUploadBusy ||
                !intakeUploadItems.some(
                  (item) =>
                    item.status === "queued" ||
                    (item.status === "error" && item.file.size <= MAX_DOCUMENT_UPLOAD_BYTES),
                )
              }
            >
              {intakeUploadBusy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <FolderPlus className="size-4" />
              )}
              {metaText.intakeUploadAction(
                intakeUploadItems.filter((item) => item.status !== "uploaded").length,
              )}
            </Button>
          </div>
        }
      >
        {intakeUploadError ? (
          <Banner tone="error">{intakeUploadError}</Banner>
        ) : null}
        <div
          className={cn(
            "flex flex-col items-center justify-center rounded-lg border border-dashed px-4 py-5 text-center transition-colors motion-reduce:transition-none",
            intakeDragActive
              ? "border-ring bg-accent"
              : "border-input bg-card",
            intakeUploadBusy && "pointer-events-none opacity-60",
          )}
          onDragEnter={(event) => {
            event.preventDefault();
            setIntakeDragActive(true);
          }}
          onDragOver={(event) => event.preventDefault()}
          onDragLeave={(event) => {
            if (event.currentTarget.contains(event.relatedTarget as Node)) return;
            setIntakeDragActive(false);
          }}
          onDrop={handleIntakeDrop}
        >
          <Upload aria-hidden="true" className="mb-2 size-5 text-muted-foreground" />
          <p className="text-sm font-semibold text-foreground">
            {metaText.intakeDropTitle}
          </p>
          <p className="mt-1 text-xs text-muted-foreground">
            {metaText.intakeDropHint}
          </p>
          <Input
            ref={intakeFileInput}
            id="intake-document-files"
            type="file"
            multiple
            disabled={intakeUploadBusy}
            hidden
            onChange={(event) => {
              if (event.target.files) onAddFiles(event.target.files);
              event.target.value = "";
            }}
          />
          <div className="mt-3 flex flex-wrap items-center justify-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={intakeUploadBusy}
              onClick={() => intakeFileInput.current?.click()}
            >
              {metaText.intakeBrowse}
            </Button>
            <Button
              type="button"
              variant={scanBridgeReady ? "default" : "outline"}
              size="sm"
              disabled={intakeUploadBusy || intakeScanBusy}
              onClick={onScan}
            >
              {intakeScanBusy ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : (
                <ScanLine className="size-3.5" />
              )}
              {intakeScanBusy ? metaText.intakeScanning : metaText.intakeScan}
            </Button>
          </div>
        </div>

        {intakeUploadItems.length > 0 ? (
          <div className="overflow-hidden rounded-lg border border-border bg-card">
            {intakeUploadItems.map((item) => {
              const statusLabel =
                item.status === "queued"
                  ? metaText.intakeQueued
                  : item.status === "uploading"
                    ? metaText.intakeUploading
                    : item.status === "uploaded"
                      ? metaText.intakeUploaded
                      : metaText.intakeUploadFailed;
              return (
                <div
                  key={item.id}
                  className="flex items-start gap-3 border-b border-border/60 px-4 py-3 last:border-b-0"
                >
                  <FileText className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium text-foreground">
                      {item.file.name}
                    </p>
                    <p className="mt-0.5 text-xs text-muted-foreground">
                      {formatFileSize(item.file.size)}
                      {item.error ? ` · ${item.error}` : ""}
                    </p>
                    {item.duplicateOf?.length && item.status !== "uploaded" ? (
                      <p data-testid="intake-duplicate-warning" className="mt-0.5 text-xs text-amber-700">
                        {metaText.intakeDuplicate(item.duplicateOf.join(", "))}
                      </p>
                    ) : null}
                  </div>
                  <Badge
                    variant="outline"
                    className={cn(
                      "shrink-0 rounded-full text-[10px]",
                      item.status === "uploaded" && "border-emerald-200 bg-emerald-50 text-emerald-700",
                      item.status === "uploading" && "border-blue-200 bg-blue-50 text-blue-700",
                      item.status === "error" && "border-destructive/30 bg-destructive/5 text-destructive",
                    )}
                  >
                    {item.status === "uploading" ? (
                      <LoaderCircle className="mr-1 size-3 animate-spin" />
                    ) : null}
                    {statusLabel}
                  </Badge>
                  {item.status !== "uploading" && item.status !== "uploaded" ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="shrink-0 rounded-md"
                      aria-label={t.common_delete}
                      onClick={() =>
                        setIntakeUploadItems((current) =>
                          current.filter((candidate) => candidate.id !== item.id),
                        )
                      }
                    >
                      <X className="size-3.5" />
                    </Button>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}

export default IntakeBatchUploadDialog;
