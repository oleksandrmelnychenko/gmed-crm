import { LoaderCircle, Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner as ShellBanner } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { invoiceSubjectName } from "../../model/invoice-model";
import { getInvoiceTypeLabel } from "../../model/invoices-page-helpers";
import type { InvoiceItem } from "../../model/types";

export type InvoiceDraftDeleteDialogProps = {
  open: boolean;
  detail: InvoiceItem | null;
  busy: boolean;
  error: string | null;
  formatMoney: (value: unknown, currency?: string) => string;
  onOpenChange: (open: boolean) => void;
  onConfirmDelete: () => void;
};

export function InvoiceDraftDeleteDialog({
  open,
  detail,
  busy,
  error,
  formatMoney,
  onOpenChange,
  onConfirmDelete,
}: InvoiceDraftDeleteDialogProps) {
  const { t, lang } = useLang();
  const invoiceTypeLabel = (invoiceType: string) => getInvoiceTypeLabel(invoiceType, t);

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => !busy && onOpenChange(nextOpen)}>
      <DialogContent className="sm:max-w-lg">
        <div className="space-y-4" data-testid="invoice-delete-draft-confirmation">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={Trash2}>
                {lang === "de" ? "Entwurf löschen?" : "Удалить черновик?"}
              </SectionHeading>
            </DialogTitle>
            <DialogDescription>
              {detail
                ? [
                    detail.invoice_number,
                    invoiceSubjectName(detail, ""),
                    invoiceTypeLabel(detail.invoice_type),
                    formatMoney(detail.total_gross, detail.currency),
                  ]
                    .filter(Boolean)
                    .join(" · ")
                : null}
            </DialogDescription>
          </DialogHeader>
          {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => onOpenChange(false)}
            >
              {lang === "de" ? "Nicht löschen" : "Не удалять"}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy}
              data-testid="invoice-delete-draft-confirm"
              onClick={onConfirmDelete}
            >
              {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
              {lang === "de" ? "Ja, Entwurf löschen" : "Да, удалить черновик"}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
