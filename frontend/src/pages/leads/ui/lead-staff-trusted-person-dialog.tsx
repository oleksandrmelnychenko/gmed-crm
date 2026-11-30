import { useState } from "react";
import { UserRoundPen, UserRoundPlus } from "lucide-react";

import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { ApiRequestError } from "@/lib/api";
import { TrustedPersonsEditor } from "@/pages/patient-lead/lead-trusted-persons-editor";
import type { RecipientDraft } from "@/pages/patient-lead/lead-trusted-persons-model";
import { StaffConsentRecordFields } from "@/pages/patient-lead/lead-request-staff-consent";

import { addLeadTrustedPerson, editLeadTrustedPerson } from "../data/lead-portal-intake-api";
import type { LeadPortalConsentRecipient } from "../model/lead-portal-consents";
import { staffTrustedPersonError, trustedPersonToSend } from "../model/lead-staff-trusted-person";

type Tx = (ru: string, de: string) => string;

/** What the dialog does: add a person, or change the stored one at `index` of the cabinet list. */
export type StaffTrustedPersonTarget =
  | { kind: "add"; draft: RecipientDraft }
  | { kind: "edit"; index: number; stored: LeadPortalConsentRecipient; draft: RecipientDraft };

/**
 * «Получает информацию (в форму согласия)» of the one «Добавить лицо» (owner 2026-11-30):
 * on — a trusted person (consent recipient); off — a GMED contact.
 */
export function ReceivesInformationToggle({ tx, checked, disabled, onChange }: {
  tx: Tx;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex w-fit cursor-pointer items-center gap-2 rounded-lg border border-border/60 bg-muted/20 px-3 py-2 text-sm text-foreground">
      <input type="checkbox" className="size-4 accent-primary" data-testid="person-receives-information" checked={checked} disabled={disabled}
        onChange={(event) => onChange(event.target.checked)} />
      {tx("Получает информацию (в форму согласия)", "Erhält Auskunft (in der Einverständniserklärung)")}
    </label>
  );
}

/**
 * Staff add or change a trusted person with the cabinet's full data set
 * (owner 2026-11-18), recorded with how the client gave the consent.
 */
export function StaffTrustedPersonDialog({ leadId, target, lang, tx, onClose, onSaved, onAsContact }: {
  leadId: string;
  target: StaffTrustedPersonTarget;
  lang: string;
  tx: Tx;
  onClose: () => void;
  onSaved: () => void;
  /** «Получает информацию» switched off: the person becomes a GMED contact instead (owner 2026-11-30). */
  onAsContact?: (draft: RecipientDraft) => void;
}) {
  const [persons, setPersons] = useState<RecipientDraft[]>([target.draft]);
  const [showErrors, setShowErrors] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const language = lang === "de" ? "de" : "ru";

  const record = async (recorded: { how: string; note: string }) => {
    const person = trustedPersonToSend(persons[0]);
    if (!person) {
      setShowErrors(true);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (target.kind === "add") await addLeadTrustedPerson(leadId, person, language, recorded);
      else await editLeadTrustedPerson(leadId, target.index, target.stored, person, language, recorded);
      onSaved();
      onClose();
    } catch (cause) {
      const body = cause instanceof ApiRequestError ? (cause.body as { code?: string; field?: string } | null) : null;
      const code = cause instanceof ApiRequestError ? cause.code ?? body?.code : undefined;
      setShowErrors(true);
      setError(staffTrustedPersonError(code, body?.field, tx));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open allowImplicitDismissal onOpenChange={(next) => { if (!next && !busy) onClose(); }}>
      <DialogContent className="gap-4 sm:max-w-2xl" data-testid="staff-trusted-person-dialog">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2.5">
            <SectionHeading icon={target.kind === "add" ? UserRoundPlus : UserRoundPen}>
              {target.kind === "add" ? tx("Добавить лицо", "Person hinzufügen") : tx("Изменить доверенное лицо", "Vertrauensperson ändern")}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>
        {target.kind === "add" && onAsContact ? (
          <ReceivesInformationToggle tx={tx} checked disabled={busy} onChange={() => onAsContact(persons[0])} />
        ) : null}
        <TrustedPersonsEditor persons={persons} onChange={setPersons} lang={language} disabled={busy} showErrors={showErrors} variant="staff" single />
        {error ? <p role="alert" className="rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs text-destructive" data-testid="staff-trusted-person-error">{error}</p> : null}
        <StaffConsentRecordFields lang={language} testId="staff-trusted-person" busy={busy} hint="" onRecord={(recorded) => void record(recorded)} onCancel={onClose} />
      </DialogContent>
    </Dialog>
  );
}
