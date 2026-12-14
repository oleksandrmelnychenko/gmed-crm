import { useRef, useState } from "react";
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
import { convertLead } from "../../data/leads-api";
import { runWithFinally } from "../../model/async-runner";
import { useLeadLabels } from "../../model/leads-model";
import type { LeadListItem } from "../../model/types";
import { LeadBanner } from "../sections/lead-detail-primitives";

export function ConvertLeadDialog({
  pendingConvertLead,
  t,
  localizeLeadError,
  onClose,
  onConverted,
  onConvertError,
}: {
  pendingConvertLead: LeadListItem;
  t: Translations;
  localizeLeadError: (error: unknown, fallback?: string) => string;
  onClose: () => void;
  onConverted: (result: { patient_id: string; patient_pid: string }) => void;
  onConvertError?: (message: string) => void;
}) {
  const { statusLabel } = useLeadLabels();
  const [busy, setBusy] = useState(false);
  const [convertError, setConvertError] = useState("");
  const convertInFlightRef = useRef(false);

  async function handleConfirm() {
    if (convertInFlightRef.current || busy) return;
    convertInFlightRef.current = true;
    setBusy(true);
    setConvertError("");
    await runWithFinally(
      async () => {
        try {
          const result = await convertLead(pendingConvertLead.id);
          onConverted(result);
        } catch (actionError) {
          const message = localizeLeadError(actionError, t.common_failed_update);
          setConvertError(message);
          onConvertError?.(message);
        }
      },
      () => {
        convertInFlightRef.current = false;
        setBusy(false);
      },
    );
  }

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
              <Button type="button" variant="outline" disabled={busy}>
                {t.common_cancel}
              </Button>
            }
          />
          <Button
            type="button"
            disabled={busy}
            onClick={() => void handleConfirm()}
          >
            {busy ? (
              <LoaderCircle className="mr-2 size-4 animate-spin" />
            ) : null}
            {t.lead_create_patient}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
