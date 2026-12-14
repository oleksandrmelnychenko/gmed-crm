import type { SetStateAction } from "react";
import { ContactRound, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner as ShellBanner,
  textareaClass as shellTextareaClass,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import type { VisibilityForm } from "../../model/types";
import { Field } from "../shared/invoices-primitives";

const textareaClassName = shellTextareaClass;

export type InvoiceVisibilityDialogProps = {
  open: boolean;
  dirty: boolean;
  canManage: boolean;
  visibilityForm: VisibilityForm;
  visibilityBusy: boolean;
  visibilityError: string | null;
  onOpenChange: (open: boolean) => void;
  onVisibilityFormChange: (value: SetStateAction<VisibilityForm>) => void;
  onSaveVisibility: () => void;
};

export function InvoiceVisibilityDialog({
  open,
  dirty,
  canManage,
  visibilityForm,
  visibilityBusy,
  visibilityError,
  onOpenChange,
  onVisibilityFormChange,
  onSaveVisibility,
}: InvoiceVisibilityDialogProps) {
  const { t } = useLang();

  return (
    <Dialog dirty={dirty} open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-2xl">
        <div className="space-y-5">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={ContactRound}>{t.revenue_invoices_patient_preview}</SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <div className="space-y-4 rounded-xl p-4">
            {visibilityError ? <ShellBanner tone="error">{visibilityError}</ShellBanner> : null}
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                <input
                  type="checkbox"
                  checked={visibilityForm.portalVisible}
                  onChange={(event) =>
                    onVisibilityFormChange((current) => ({
                      ...current,
                      portalVisible: event.target.checked,
                    }))
                  }
                  disabled={!canManage || visibilityBusy}
                />
                {t.revenue_invoices_portal_visible}
              </label>
              <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                <input
                  type="checkbox"
                  checked={visibilityForm.hideAmountsFromPatient}
                  onChange={(event) =>
                    onVisibilityFormChange((current) => ({
                      ...current,
                      hideAmountsFromPatient: event.target.checked,
                      lineItemsVisibleToPatient: event.target.checked
                        ? false
                        : current.lineItemsVisibleToPatient,
                      pdfVisibleToPatient: event.target.checked
                        ? false
                        : current.pdfVisibleToPatient,
                    }))
                  }
                  disabled={!canManage || visibilityBusy}
                />
                {t.revenue_invoices_hide_amounts}
              </label>
              <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                <input
                  type="checkbox"
                  checked={visibilityForm.lineItemsVisibleToPatient}
                  onChange={(event) =>
                    onVisibilityFormChange((current) => ({
                      ...current,
                      lineItemsVisibleToPatient: event.target.checked,
                    }))
                  }
                  disabled={
                    !canManage ||
                    visibilityBusy ||
                    visibilityForm.hideAmountsFromPatient ||
                    !visibilityForm.portalVisible
                  }
                />
                {t.revenue_invoices_patient_sees_lines}
              </label>
              <label className="flex items-center gap-1.5 rounded-md bg-card py-0.5 pr-1.5 text-xs text-muted-foreground">
                <input
                  type="checkbox"
                  checked={visibilityForm.pdfVisibleToPatient}
                  onChange={(event) =>
                    onVisibilityFormChange((current) => ({
                      ...current,
                      pdfVisibleToPatient: event.target.checked,
                    }))
                  }
                  disabled={
                    !canManage ||
                    visibilityBusy ||
                    visibilityForm.hideAmountsFromPatient ||
                    !visibilityForm.portalVisible
                  }
                />
                {t.revenue_invoices_patient_pdf_available}
              </label>
              <Field label={t.revenue_invoices_visibility_note} className="mt-2 sm:col-span-2">
                <textarea
                  className={textareaClassName}
                  value={visibilityForm.visibilityNote}
                  onChange={(event) =>
                    onVisibilityFormChange((current) => ({
                      ...current,
                      visibilityNote: event.target.value,
                    }))
                  }
                  disabled={!canManage || visibilityBusy}
                />
              </Field>
            </div>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={visibilityBusy || !canManage || !dirty}
                onClick={onSaveVisibility}
              >
                {visibilityBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {t.revenue_invoices_save_visibility}
              </Button>
            </div>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
