import { useEffect, useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { selectClass } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";

import type { ConciergeAdvancesPayload } from "./concierge-advances-model";

/** The active concierge who carries the card, or nobody. */
export function CardHolderField({ label, none, value, currentName, onChange }: {
  label: string;
  none: string;
  value: string;
  /** The holder as saved: one who has left is still named. */
  currentName: string | null;
  onChange: (value: string) => void;
}) {
  const [concierges, setConcierges] = useState<ConciergeAdvancesPayload["concierges"]>([]);
  useEffect(() => {
    let cancelled = false;
    void apiFetch<ConciergeAdvancesPayload>("/concierge-advances", { cacheTtlMs: 60_000 })
      .then((payload) => { if (!cancelled) setConcierges(payload.concierges); })
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, []);
  return (
    <label className="block space-y-1.5 text-sm">
      <span>{label}</span>
      <NativeComboboxSelect className={selectClass} value={value} data-testid="card-holder" onChange={(event) => onChange(event.target.value)}>
        <option value="">{none}</option>
        {value && currentName && !concierges.some((person) => person.id === value) ? <option value={value}>{currentName}</option> : null}
        {concierges.map((person) => <option key={person.id} value={person.id}>{person.name}</option>)}
      </NativeComboboxSelect>
    </label>
  );
}
