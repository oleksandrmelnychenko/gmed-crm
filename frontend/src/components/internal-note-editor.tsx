import { useEffect, useState } from "react";
import { LoaderCircle, Lock } from "lucide-react";

import { Button } from "@/components/ui/button";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { Banner, textareaClass } from "@/components/ui-shell";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { INTERNAL_NOTE_MAX_LENGTH } from "@/lib/internal-note";
import { cn } from "@/lib/utils";

export function InternalNoteEditor({
  value,
  canEdit,
  onSave,
  onDirtyChange,
  testId = "internal-note",
}: {
  value: string | null | undefined;
  canEdit: boolean;
  onSave: (note: string) => Promise<void>;
  onDirtyChange?: (dirty: boolean) => void;
  testId?: string;
}) {
  const { lang, t } = useLang();
  const stored = value ?? "";
  const [draft, setDraft] = useState(stored);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    setDraft(stored);
    setError(null);
  }, [stored]);

  const dirty = canEdit && draft.trim() !== stored.trim();
  const tooLong = draft.trim().length > INTERNAL_NOTE_MAX_LENGTH;

  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange]);

  async function save() {
    if (!dirty || busy || tooLong) return;
    setBusy(true);
    setError(null);
    setSaved(false);
    try {
      await onSave(draft);
      setSaved(true);
    } catch (saveError) {
      setError(saveError instanceof Error ? saveError.message : t.common_error);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-2.5" data-testid={testId}>
      <div className="flex flex-wrap items-center gap-2">
        <h2><SectionHeading icon={Lock}>{t.finance_internal_note}</SectionHeading></h2>
        <FieldAudienceBadge audience="internal" lang={lang} />
      </div>
      {canEdit ? (
        <>
          <textarea
            className={cn(textareaClass, fieldAudienceInputClass("internal"))}
            value={draft}
            maxLength={INTERNAL_NOTE_MAX_LENGTH}
            aria-label={t.finance_internal_note}
            onChange={(event) => {
              setDraft(event.target.value);
              setSaved(false);
            }}
            disabled={busy}
          />
          {tooLong ? (
            <p role="alert" className="text-xs text-destructive">{t.finance_internal_note_too_long}</p>
          ) : null}
          {error ? <Banner tone="error">{error}</Banner> : null}
          <div className="flex items-center justify-end gap-3">
            {saved && !dirty ? (
              <span role="status" className="text-xs text-muted-foreground">
                {t.finance_internal_note_saved}
              </span>
            ) : null}
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={!dirty || busy || tooLong}
              onClick={() => void save()}
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {t.finance_internal_note_save}
            </Button>
          </div>
        </>
      ) : (
        <div className={cn("whitespace-pre-line rounded-xl border border-dashed p-3.5 text-sm leading-snug text-muted-foreground", fieldAudienceInputClass("internal"))}>
          {stored || t.finance_internal_note_empty}
        </div>
      )}
    </div>
  );
}
