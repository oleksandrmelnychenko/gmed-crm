import { useState } from "react";

import { Input } from "@/components/ui/input";
import { inputClass } from "@/components/ui-shell";
import { cn } from "@/lib/utils";
import { runAsyncAction } from "../model/async-action";
import { INVOICE_LINE_COMMENT_MAX_LENGTH } from "../model/invoice-model";

type Props = {
  comment: string | null | undefined;
  editable: boolean;
  label: string;
  placeholder: string;
  onSave: (comment: string) => Promise<void>;
};

export function InvoiceLineComment({ comment, editable, label, placeholder, onSave }: Props) {
  const stored = comment?.trim() ?? "";
  const [base, setBase] = useState(stored);
  const [draft, setDraft] = useState(stored);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (base !== stored) {
    setBase(stored);
    setDraft(stored);
    setError(null);
  }

  if (!editable) {
    return stored ? (
      <p className="line-clamp-2 break-words text-xs leading-4 text-muted-foreground" title={stored}>
        {stored}
      </p>
    ) : null;
  }

  async function save() {
    const next = draft.trim();
    if (busy || next === stored) return;
    setBusy(true);
    setError(null);
    await runAsyncAction(
      () => onSave(next),
      (cause) => setError(cause instanceof Error ? cause.message : String(cause)),
      () => setBusy(false),
    );
  }

  return (
    <div className="space-y-1">
      <Input
        aria-label={label}
        aria-invalid={error ? true : undefined}
        placeholder={placeholder}
        maxLength={INVOICE_LINE_COMMENT_MAX_LENGTH}
        disabled={busy}
        value={draft}
        className={cn(inputClass, "h-8 text-xs")}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => void save()}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            void save();
          }
        }}
      />
      {error ? <p role="alert" className="text-xs leading-4 text-destructive">{error}</p> : null}
    </div>
  );
}
