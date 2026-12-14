import type { ReactNode } from "react";
import { CircleHelp, LoaderCircle, TriangleAlert } from "lucide-react";

import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

export function LeadConfirmDialog({
  open,
  title,
  description,
  confirmLabel,
  secondaryLabel,
  cancelLabel,
  destructive: destructiveProp,
  busy: busyProp,
  testId,
  onConfirm,
  onSecondary,
  onCancel,
}: {
  open: boolean;
  title: string;
  description?: ReactNode;
  confirmLabel: string;
  secondaryLabel?: string;
  cancelLabel: string;
  destructive?: boolean;
  busy?: boolean;
  testId?: string;
  onConfirm: () => void;
  onSecondary?: () => void;
  onCancel: () => void;
}) {
  if (!open) return null;
  const destructive = destructiveProp ?? false;
  const busy = busyProp ?? false;
  return (
    <Dialog
      open={open}
      allowImplicitDismissal
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !busy) onCancel();
      }}
    >
      <DialogContent className="sm:max-w-md" data-testid={testId}>
        <DialogHeader>
          <DialogTitle><SectionHeading icon={destructive ? TriangleAlert : CircleHelp}>{title}</SectionHeading></DialogTitle>
          {description ? <DialogDescription>{description}</DialogDescription> : null}
        </DialogHeader>
        <DialogFooter className="flex-wrap gap-2">
          <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
            {cancelLabel}
          </Button>
          {secondaryLabel && onSecondary ? (
            <Button type="button" variant="default" disabled={busy} onClick={onSecondary}>
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {secondaryLabel}
            </Button>
          ) : null}
          <Button type="button" variant={destructive ? "destructive" : "default"} disabled={busy} onClick={onConfirm}>
            {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
