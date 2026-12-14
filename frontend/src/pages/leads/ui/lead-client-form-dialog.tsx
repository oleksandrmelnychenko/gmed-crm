import { Suspense, createContext, lazy, useCallback, useContext, useRef, useState } from "react";
import { AlertTriangle, LoaderCircle, Pencil } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { cn } from "@/lib/utils";
import type { StepId } from "@/pages/patient-lead/lead-request-steps";

import { runWithErrorHandling } from "../model/async-runner";
import { clientFormStepOf, type ClientFormSection } from "../model/lead-client-form-steps";
import type { Tx } from "../model/lead-gwg-statements";

// The cabinet form is a chunk of its own: the wizard loads it when the dialog opens.
const LeadRequestPage = lazy(() =>
  import("@/pages/patient-lead/lead-request-page").then((module) => ({ default: module.LeadRequestPage })),
);

type ClientFormEdit = { open: (step: StepId) => void; tx: Tx };

/**
 * Opens the client's form at a step (owner decision 2026-10-29). Provided by
 * the wizard only while the lead is not converted and the user may edit
 * leads; without it the «Изменить» buttons stay away.
 */
export const ClientFormEditContext = createContext<ClientFormEdit | null>(null);

/** «Изменить» next to a read-only block of the client's answers: the client's form at the step that holds them. */
export function ClientFormEditButton({ section, className }: { section: ClientFormSection; className?: string }) {
  const edit = useContext(ClientFormEditContext);
  if (!edit) return null;
  const step = clientFormStepOf(section);
  return (
    <Button
      type="button"
      variant="ghost"
      size="xs"
      className={cn("shrink-0 text-muted-foreground hover:text-foreground", className)}
      data-testid={`lead-client-form-edit-${section}`}
      data-step={step}
      onClick={() => edit.open(step)}
    >
      <Pencil aria-hidden="true" />
      {edit.tx("Изменить", "Bearbeiten")}
    </Button>
  );
}

/** Warning bar shown inside `LeadClientFormDialog` when closing failed validation/save, offering an explicit discard-and-close escape hatch. */
export function LeadClientFormCloseBlockedBar({
  tx,
  onDiscardClose,
}: {
  tx: Tx;
  onDiscardClose: () => void;
}) {
  return (
    <div
      role="alert"
      data-testid="lead-client-form-close-blocked"
      className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-amber-300/80 bg-amber-50/90 px-4 py-2.5 text-sm text-amber-950 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-100 sm:px-5"
    >
      <div className="flex min-w-0 items-start gap-2">
        <AlertTriangle aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
        <span>
          {tx(
            "Несохранённые изменения на этом шаге содержат незаполненные обязательные поля. Заполните их или закройте окно без сохранения этих изменений.",
            "Ungespeicherte Änderungen in diesem Schritt enthalten unvollständige Pflichtfelder. Ergänzen Sie diese oder schließen Sie das Fenster ohne diese Änderungen zu speichern.",
          )}
        </span>
      </div>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="shrink-0 border-amber-400/90 bg-background text-amber-950 hover:bg-amber-100 dark:border-amber-500/60 dark:text-amber-100 dark:hover:bg-amber-900/50"
        onClick={onDiscardClose}
        data-testid="lead-client-form-discard-close"
      >
        {tx("Закрыть без сохранения", "Ohne Speichern schließen")}
      </Button>
    </div>
  );
}

/**
 * The client's cabinet form inside the wizard (owner decision 2026-10-29: no
 * separate browser tab): the same form as `/leads/{id}/client-form`, opened at
 * `step`. Closing saves every open entry first; if validation or a save failure
 * prevents saving, the dialog stays open with the form's notice and offers an
 * explicit «close without saving» action so staff are never trapped.
 */
export function LeadClientFormDialog({
  leadId,
  open,
  step,
  version,
  tx,
  onClose,
}: {
  leadId: string;
  open: boolean;
  step: StepId;
  /** A new value for every opening: the form is read afresh each time. */
  version: number;
  tx: Tx;
  /** After the dialog closed (saved or discarded): the wizard reads the client's answers again. */
  onClose: () => void;
}) {
  const saveRef = useRef<(() => Promise<boolean>) | null>(null);
  const [closing, setClosing] = useState(false);
  const [blockedVersion, setBlockedVersion] = useState<number | null>(null);
  const closingRef = useRef(false);
  const closeBlocked = open && blockedVersion === version;

  const close = useCallback(async () => {
    if (closingRef.current) return;
    closingRef.current = true;
    setClosing(true);
    await runWithErrorHandling(
      async () => {
        const saved = await (saveRef.current?.() ?? Promise.resolve(true));
        if (saved) {
          setBlockedVersion(null);
          onClose();
        } else {
          setBlockedVersion(version);
        }
      },
      () => {
        setBlockedVersion(version);
      },
      () => {
        closingRef.current = false;
        setClosing(false);
      },
    );
  }, [onClose, version]);

  const discardAndClose = useCallback(() => {
    setBlockedVersion(null);
    onClose();
  }, [onClose]);

  return (
    <Dialog
      open={open}
      // The form saves itself first (`close`); if validation blocks saving,
      // the dialog offers an explicit «close without saving» action.
      allowImplicitDismissal
      onOpenChange={(next) => { if (!next) void close(); }}
    >
      <DialogContent
        showCloseButton={false}
        className="flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-6xl"
        data-testid="lead-client-form-dialog"
      >
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border/70 px-4 py-3 sm:px-5">
          <div className="min-w-0">
            <DialogTitle>{tx("Анкета клиента", "Formular des Kunden")}</DialogTitle>
          </div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={closing}
            onClick={() => void close()}
            data-testid="lead-client-form-close"
          >
            {closing ? <LoaderCircle aria-hidden="true" className="animate-spin" /> : null}
            {tx("Закрыть", "Schließen")}
          </Button>
        </div>
        {closeBlocked ? (
          <LeadClientFormCloseBlockedBar tx={tx} onDiscardClose={discardAndClose} />
        ) : null}
        {/* The padding sits inside the scroll box, not on it: a sticky step footer keeps to the
            scroll box's padding edge, and the form showed through the strip below the footer
            (DEV QA 2026-10-30: a consent checkbox under «Назад / Далее»). */}
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain scroll-pb-32 sm:scroll-pb-28 bg-muted/20 [-webkit-overflow-scrolling:touch]" data-testid="lead-client-form-scroll">
          <div className="p-3 sm:p-5">
          <Suspense
            fallback={(
              <div role="status" className="flex items-center gap-2 py-10 text-sm text-muted-foreground">
                <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                {tx("Загрузка…", "Wird geladen…")}
              </div>
            )}
          >
            <LeadRequestPage key={`${leadId}:${version}`} staffLeadId={leadId} initialStep={step} embedded saveRef={saveRef} />
          </Suspense>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
