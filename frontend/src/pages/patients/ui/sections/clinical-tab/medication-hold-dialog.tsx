import type { FormEvent } from "react";
import { PauseCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { appDateKey } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";

import { CheckboxField, Field } from "./clinical-primitives";
import {
  blankToNull,
  inputClass,
  medicationDateRangeValid,
  type Bilingual,
  type MedicationHoldDraft,
  type MedicationHoldEditor,
} from "./helpers";

export function MedicationHoldDialog({
  editor,
  busy,
  onChange,
  onClose,
  onSubmit,
  tx,
}: {
  editor: MedicationHoldEditor | null;
  busy: boolean;
  onChange: (patch: Partial<MedicationHoldDraft>) => void;
  onClose: () => void;
  onSubmit: () => void;
  tx: Bilingual;
}) {
  const draft = editor?.draft;
  const medicationName =
    editor?.medication.handelsname?.trim() || editor?.medication.wirkstoff?.trim();
  const holdRangeValid = Boolean(
    editor
    && draft
    && medicationDateRangeValid({ ...editor.medication, ...draft }),
  );

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmit();
  }

  return (
    <Dialog
      allowImplicitDismissal
      open={Boolean(editor)}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]" className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[560px] sm:pb-0">
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
          <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
            <DialogTitle className="text-[15px] font-semibold"><SectionHeading icon={PauseCircle}>{tx("На холд", "Auf Hold")}</SectionHeading></DialogTitle>
            <DialogDescription>
              {medicationName || tx("Медикамент", "Medikament")}
            </DialogDescription>
          </DialogHeader>

          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
            {draft ? (
              <div className="space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                <CheckboxField
                  label={tx("Пациент не принимает препарат", "Patient nimmt das Medikament nicht")}
                  checked={draft.on_hold}
                  onChange={(checked) =>
                    onChange({
                      on_hold: checked,
                      hold_from: checked ? (draft.hold_from ?? appDateKey()) : null,
                      hold_until: checked ? draft.hold_until : null,
                      hold_note: checked ? draft.hold_note : null,
                    })
                  }
                />

                {draft.on_hold ? (
                  <div className="grid gap-3">
                    <Field label={tx("Не принимает с", "Pausiert seit")}>
                      <Input
                        type="date"
                        value={draft.hold_from ?? ""}
                        onChange={(event) => onChange({ hold_from: event.target.value || null })}
                        className={inputClass}
                      />
                    </Field>
                    <Field label={tx("До какого числа", "Bis wann")}>
                      <Input
                        type="date"
                        min={draft.hold_from ?? undefined}
                        value={draft.hold_until ?? ""}
                        onChange={(event) => onChange({ hold_until: event.target.value || null })}
                        className={inputClass}
                      />
                    </Field>
                    <Field label={tx("Заметка", "Notiz")}>
                      <textarea
                        value={draft.hold_note ?? ""}
                        onChange={(event) => onChange({ hold_note: blankToNull(event.target.value) })}
                        className={cn(inputClass, "h-24 resize-y py-2")}
                        placeholder={tx("Причина паузы", "Grund der Pause")}
                      />
                    </Field>
                    {!holdRangeValid ? (
                      <p role="alert" className="text-xs text-destructive">
                        {tx(
                          "Дата окончания холда не может быть раньше даты начала.",
                          "Das Hold-Ende darf nicht vor dem Beginn liegen.",
                        )}
                      </p>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>
          <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-8 rounded-lg"
              disabled={busy}
              onClick={onClose}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg"
              disabled={busy || !draft || !holdRangeValid}
            >
              {draft?.on_hold ? tx("Сохранить холд", "Hold speichern") : tx("Снять холд", "Hold entfernen")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
