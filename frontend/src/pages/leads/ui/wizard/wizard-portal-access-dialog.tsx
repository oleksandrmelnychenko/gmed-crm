import { KeyRound } from "lucide-react";

import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Lead } from "@/lib/api/types";

import { LeadPortalAccessDetail } from "../lead-portal-access";

/**
 * Compact modal bringing the lead & guardian portal access manager directly
 * into Step 1 of the Lead Wizard so staff no longer have to close the wizard
 * and expand a table row in `/leads` just to issue or resend portal credentials.
 */
export function WizardPortalAccessDialog({
  open,
  onOpenChange,
  lead,
  lang,
  canIssue,
  refreshVersion = 0,
  onChanged,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  lead: Lead | null;
  lang: string;
  canIssue: boolean;
  refreshVersion?: number;
  onChanged?: () => void;
}) {
  const de = lang === "de";
  return (
    <Dialog open={open && Boolean(lead)} onOpenChange={onOpenChange}>
      <DialogContent
        className="flex max-h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),46rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-3xl"
        data-testid="lead-wizard-portal-access-dialog"
      >
        <DialogHeader className="border-b border-border/70 px-4 py-3 sm:px-5">
          <DialogTitle className="flex items-center gap-2 text-base">
            <KeyRound aria-hidden="true" className="size-4 text-[var(--brand)]" />
            {de ? "Zugang zum Kundenkabinett" : "Доступ к кабинету клиента"}
          </DialogTitle>
          <DialogDescription className="text-xs">
            {de
              ? "Zugang anlegen, Einladung kopieren oder per E-Mail senden sowie Elternzugänge verwalten."
              : "Создайте доступ, скопируйте приглашение или отправьте его по e-mail, а также управляйте доступом родителей."}
          </DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-3 sm:p-4">
          {lead ? (
            <LeadPortalAccessDetail
              lead={lead}
              lang={lang}
              canIssue={canIssue}
              refreshVersion={refreshVersion}
              onChanged={onChanged}
            />
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  );
}
