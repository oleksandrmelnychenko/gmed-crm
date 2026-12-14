import { LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Translations } from "@/lib/i18n";
import { useLeadLabels } from "../../model/leads-model";
import type { LeadListItem } from "../../model/types";
import { LeadBanner } from "../sections/lead-detail-primitives";

export function ConvertLeadDialog({
  pendingConvertLead,
  convertError,
  actionBusy,
  t,
  onClose,
  onConfirm,
}: {
  pendingConvertLead: LeadListItem;
  convertError: string;
  actionBusy: string | null;
  t: Translations;
  onClose: () => void;
  onConfirm: (leadId: string) => void;
}) {
  const { statusLabel } = useLeadLabels();

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t.lead_convert_dialog_title}</DialogTitle>
          <DialogDescription>
            {t.lead_convert_dialog_start}{" "}
            <span className="font-medium text-foreground">
              {pendingConvertLead.first_name} {pendingConvertLead.last_name}
            </span>{" "}
            {t.lead_convert_dialog_end}{" "}
            <span className="font-mono text-xs">{statusLabel("converted", t)}</span>.
          </DialogDescription>
        </DialogHeader>
        {convertError ? (
          <div data-testid="lead-convert-dialog-error">
            <LeadBanner tone="error">{convertError}</LeadBanner>
          </div>
        ) : null}
        <DialogFooter>
          <DialogClose
            render={
              <Button type="button" variant="outline" disabled={Boolean(actionBusy)}>
                {t.common_cancel}
              </Button>
            }
          />
          <Button
            type="button"
            disabled={Boolean(actionBusy)}
            onClick={() => onConfirm(pendingConvertLead.id)}
          >
            {actionBusy === `convert:${pendingConvertLead.id}` ? (
              <LoaderCircle className="mr-2 size-4 animate-spin" />
            ) : null}
            {t.lead_create_patient}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
