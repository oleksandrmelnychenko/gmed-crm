import { useReducer, useState, type FormEvent } from "react";
import { LoaderCircle, NotebookPen } from "lucide-react";

import { Button } from "@/components/ui/button";
import { fieldAudienceInputClass, FieldLabelWithAudience } from "@/components/ui/field-audience-badge";
import { toast } from "@/components/ui/toast";
import {
  Field as FormField,
  textareaClass,
} from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { runWithFinally } from "../../model/async-task";
import { FormSection } from "../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

const notesTextareaClassName = cn(textareaClass, "min-h-[240px]");

export function PatientNotesSheet({
  patientId,
  initial,
  open,
  onOpenChange,
  onSaved,
}: {
  patientId: string;
  initial: string;
  open: boolean;
  onOpenChange: (v: boolean) => void;
  onSaved: () => void;
}) {
  return (
    <PatientNotesSheetContent
      key={`${patientId}:${open ? "open" : "closed"}:${initial}`}
      patientId={patientId}
      initial={initial}
      open={open}
      onOpenChange={onOpenChange}
      onSaved={onSaved}
    />
  );
}

function PatientNotesSheetContent({
  patientId,
  initial,
  open,
  onOpenChange,
  onSaved,
}: {
  patientId: string;
  initial: string;
  open: boolean;
  onOpenChange: (v: boolean) => void;
  onSaved: () => void;
}) {
  const { lang, t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const [value, setValue] = useReducer((_current: string, next: string) => next, initial);
  const [busy, setBusy] = useState(false);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || value.trim() === initial.trim()) return;
    const notesBody = JSON.stringify({
      notes: value.trim() || null,
    });
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          await apiFetch(`/patients/${patientId}/update`, {
            method: "POST",
            body: notesBody,
          });
          toast.success(l("patients_notes_saved"));
          onOpenChange(false);
          onSaved();
        } catch (error) {
          toast.error(error instanceof Error ? error.message : t.common_failed_update);
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <PatientSheetScaffold icon={NotebookPen} requireChanges dirty={value.trim() !== initial.trim()}
      open={open}
      onOpenChange={onOpenChange}
      title={l("patients_edit_notes")}
      width="narrow"
      onSubmit={handleSubmit}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={() => onOpenChange(false)}
          >
            {t.common_cancel}
          </Button>
          <Button type="submit" size="sm" className="h-8 rounded-lg gap-1.5" disabled={busy}>
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {t.common_save}
          </Button>
        </>
      }
    >
      <FormSection icon={NotebookPen} title={l("patients_additional")}>
        <FormField
          label={
            <FieldLabelWithAudience audience="internal" lang={lang}>
              {l("appointments_notes")}
            </FieldLabelWithAudience>
          }
          htmlFor="patient-notes"
        >
        <textarea
          id="patient-notes"
          className={cn(notesTextareaClassName, fieldAudienceInputClass("internal"))}
          value={value}
          onChange={(event) => setValue(event.target.value)}
          placeholder={l("patients_general_notes_context_preferences")}
        />
        </FormField>
      </FormSection>
    </PatientSheetScaffold>
  );
}
