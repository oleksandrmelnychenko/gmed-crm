import { useState } from "react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";

import { STAFF_CONSENT_CHANNELS, STAFF_CONSENT_NOTE_MAX, type StaffConsentChannel, type StaffConsentRecord } from "./lead-request-api";
import { cabinetStaffText } from "./lead-request-staff-mode";

/**
 * Staff record a consent the client gave them (owner decision 2026-10-29): how the client gave it
 * (required) and an optional note, then «Record the consent». Used for the single consents, the
 * consent form options, the trusted persons and the cost-estimate consent. The test ids are
 * `${testId}-record`, `-record-how`, `-record-note`, `-record-save`.
 */
export function StaffConsentRecordFields({
  lang,
  testId,
  busy = false,
  hint,
  howLabel,
  actionLabel,
  actionDisabled = false,
  onRecord,
  onCancel,
}: {
  lang: string;
  testId: string;
  busy?: boolean;
  /** A line above the fields, e.g. that the changes wait for the record. */
  hint?: string;
  /** The label of the way when it is not a consent, e.g. how the client confirmed the details. */
  howLabel?: string;
  /** The button text when it does more than record, e.g. «Send for the client». */
  actionLabel?: string;
  /** Keeps the button off while something else is still missing. */
  actionDisabled?: boolean;
  onRecord: (recorded: StaffConsentRecord) => void;
  onCancel?: () => void;
}) {
  const text = cabinetStaffText(lang);
  const [how, setHow] = useState<StaffConsentChannel | "">("");
  const [note, setNote] = useState("");
  return (
    <div className="mt-2 space-y-2 rounded-lg border border-border/60 bg-muted/30 p-3" data-testid={`${testId}-record`}>
      {/* Without a hint of its own the box says the tick waits for the record (owner 2026-10-30: «чекбокс не працює»). */}
      {hint ?? (howLabel ? null : text.recordPending) ? (
        <p className="text-xs text-muted-foreground" data-testid={`${testId}-record-hint`}>{hint ?? text.recordPending}</p>
      ) : null}
      <label className="block space-y-1 text-xs">
        <span className="font-mono font-medium text-foreground/80">{howLabel ?? text.consentHow}</span>
        <NativeComboboxSelect
          className="h-11 w-full rounded-lg border border-input bg-background px-2 text-base sm:h-9 md:text-sm"
          value={how}
          disabled={busy}
          onChange={(event) => setHow(event.target.value as StaffConsentChannel | "")}
          data-testid={`${testId}-record-how`}
        >
          <option value="">—</option>
          {STAFF_CONSENT_CHANNELS.map((channel) => <option key={channel} value={channel}>{text.channels[channel]}</option>)}
        </NativeComboboxSelect>
      </label>
      <label className="block space-y-1 text-xs">
        <span className="font-mono font-medium text-foreground/80">{text.consentNote}</span>
        <input
          className="h-11 w-full rounded-lg border border-input bg-background px-2 text-base sm:h-9 md:text-sm"
          maxLength={STAFF_CONSENT_NOTE_MAX}
          value={note}
          disabled={busy}
          onChange={(event) => setNote(event.target.value)}
          data-testid={`${testId}-record-note`}
        />
      </label>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className="min-h-10 rounded-lg bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground transition-colors hover:bg-primary/90 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:opacity-50 sm:min-h-8"
          disabled={busy || actionDisabled || !how}
          onClick={() => { if (how) onRecord({ how, note }); }}
          data-testid={`${testId}-record-save`}
        >
          {actionLabel ?? text.recordConsent}
        </button>
        {onCancel ? (
          <button type="button" className="min-h-10 rounded-lg border border-border px-3 text-xs sm:min-h-8" disabled={busy} onClick={onCancel}>
            {text.cancel}
          </button>
        ) : null}
      </div>
    </div>
  );
}
