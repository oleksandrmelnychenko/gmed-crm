import { useEffect, useId, useState } from "react";
import { LoaderCircle, PauseCircle } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Field, textareaClass } from "@/components/ui-shell";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { updateOrderStatus } from "../data/order-api";
import { ORDER_CANCEL_REASON_MAX, isValidOrderCancelReason } from "../model/order-cancellation";

/**
 * Pauses the order with a required reason (QA T2-34). The reason follows the
 * rule of a cancellation reason (3–1000 characters) and is kept with the
 * status change.
 */
export function OrderPauseDialog({
  orderId,
  open,
  lang,
  onClose,
  onPaused,
}: {
  orderId: string | null;
  open: boolean;
  lang: Lang;
  onClose: () => void;
  onPaused: () => void;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const reasonId = useId();
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!open) return;
    setReason("");
    setError("");
  }, [open]);

  const reasonValid = isValidOrderCancelReason(reason);

  async function submit() {
    if (!orderId || busy || !reasonValid) return;
    setBusy(true);
    setError("");
    try {
      await updateOrderStatus(orderId, "paused", reason.trim());
      onClose();
      onPaused();
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tx("Не удалось поставить заказ на паузу.", "Der Auftrag konnte nicht pausiert werden."),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog
      dirty={reason.trim().length > 0 && !busy}
      open={open}
      onOpenChange={(next) => {
        if (!next && !busy) onClose();
      }}
    >
      {open ? (
        <DialogContent className="sm:max-w-md" data-testid="order-pause-dialog">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={PauseCircle}>
                {tx("Поставить заказ на паузу", "Auftrag pausieren")}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <form
            className="grid gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            <Field label={tx("Причина паузы", "Grund der Pause")} htmlFor={reasonId} required>
              <textarea
                id={reasonId}
                data-testid="order-pause-reason"
                className={cn(textareaClass, "min-h-20")}
                value={reason}
                maxLength={ORDER_CANCEL_REASON_MAX}
                disabled={busy}
                onChange={(event) => setReason(event.target.value)}
              />
            </Field>
            {error ? (
              <div
                role="alert"
                className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive"
              >
                <p>{error}</p>
              </div>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button type="submit" disabled={busy || !reasonValid}>
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {tx("На паузу", "Pausieren")}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      ) : null}
    </Dialog>
  );
}
