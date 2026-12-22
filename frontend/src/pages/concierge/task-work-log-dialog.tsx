import { useEffect, useState } from "react";
import { ClipboardList, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { apiFetch } from "@/lib/api";
import { isoToBerlinLocalInput } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  conciergeDialogContentClassName,
  ConciergeDialogBody,
  ConciergeDialogFooter,
  ConciergeDialogHeader,
} from "./dialog-layout";
import {
  conciergeTaskErrorMessage,
  isConciergeTaskStaleError,
  saveConciergeTaskWorkLog,
  type ConciergeTask,
  type ConciergeTaskDetail,
} from "./model";
import { useOwnReceipt } from "./own-receipt";
import { TaskWorkLogFields, taskWorkLogCopy } from "./task-work-log-fields";
import { rebaseTaskWorkLogDraft, sameTaskWorkLog, taskWorkLogDraft, taskWorkLogInput } from "./task-work-log-model";

const copy = {
  de: { title: "Erbrachte Arbeit", cancel: "Abbrechen", save: "Speichern", finish: "Abschließen", failed: "Die Angaben konnten nicht gespeichert werden. Bitte erneut versuchen." },
  ru: { title: "Выполненная работа", cancel: "Отмена", save: "Сохранить", finish: "Завершить", failed: "Не удалось сохранить данные. Повторите попытку." },
} as const;

/** The record of the work on a task the concierge does but may not edit. */
export function TaskWorkLogDialog({
  task,
  lang,
  open,
  finishing = false,
  onOpenChange,
  onSaved,
}: {
  task: ConciergeTask;
  lang: Lang;
  open: boolean;
  /** The report comes right before the task is finished: saving also finishes it. */
  finishing?: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: (task: ConciergeTask) => void;
}) {
  const labels = copy[lang];
  const fieldLabels = taskWorkLogCopy[lang];
  // The version the form was filled from, not a later one the parent may load.
  const [base, setBase] = useState<Pick<ConciergeTask, "id" | "updated_at">>(task);
  const [initial, setInitial] = useState(() => taskWorkLogDraft(task));
  const [draft, setDraft] = useState(initial);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  // A refresh of the task behind the open form must not replace what is typed.
  useEffect(() => {
    if (!open) return;
    const recorded = taskWorkLogDraft(task);
    setBase(task);
    setInitial(recorded);
    setDraft(recorded);
    setError("");
  }, [open, task.id]);

  const receipt = useOwnReceipt({ active: open && finishing && Boolean(task.patient_id), patientId: task.patient_id, workDay: isoToBerlinLocalInput(task.starts_at ?? task.due_at), lang, disabled: saving });
  const record = taskWorkLogInput(draft);
  const recorded = taskWorkLogInput(initial);
  const dirty = !record.ok || !recorded.ok || !sameTaskWorkLog(record.input, recorded.input);

  async function save() {
    if (saving) return;
    if (!record.ok) {
      setError(record.field === "time" ? fieldLabels.timeInvalid : fieldLabels.mileageInvalid);
      return;
    }
    const receiptProblem = receipt.problem();
    if (receiptProblem) {
      setError(receiptProblem);
      return;
    }
    setSaving(true);
    setError("");
    try {
      let saved = task;
      if (dirty) {
        saved = await saveConciergeTaskWorkLog(base, record.input);
        // A failed receipt keeps the form open: the record itself is stored.
        setBase(saved);
        setInitial(draft);
      }
      let receiptSent = false;
      try {
        receiptSent = await receipt.submit(task);
      } catch (receiptError) {
        setError(receiptError instanceof Error ? receiptError.message : labels.failed);
        return;
      }
      if (receiptSent || saved === task) {
        saved = (await apiFetch<ConciergeTaskDetail>(`/concierge-operational-items/${task.id}`, { forceFresh: true })).item;
      }
      onSaved(saved);
      onOpenChange(false);
    } catch (saveError) {
      if (isConciergeTaskStaleError(saveError)) {
        const fresh = await apiFetch<ConciergeTaskDetail>(`/concierge-operational-items/${task.id}`, { forceFresh: true })
          .catch(() => null);
        setError(fresh ? fieldLabels.stale : labels.failed);
        if (!fresh) return;
        const recorded = taskWorkLogDraft(fresh.item);
        setBase(fresh.item);
        setInitial(recorded);
        setDraft(rebaseTaskWorkLogDraft(draft, initial, recorded));
        return;
      }
      setError(conciergeTaskErrorMessage(saveError, lang, labels.failed));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Dialog open={open} dirty={dirty} onOpenChange={(next) => { if (!saving) onOpenChange(next); }}>
      <DialogContent className={cn(conciergeDialogContentClassName, "sm:max-w-2xl")}>
        <ConciergeDialogHeader icon={ClipboardList} title={labels.title} />
        <form
          noValidate
          className="flex min-h-0 flex-col"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <ConciergeDialogBody>
            {error ? <p role="alert" className="mb-4 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{error}</p> : null}
            <TaskWorkLogFields draft={draft} lang={lang} onChange={setDraft} />
            {finishing && task.patient_id ? <div className="mt-3">{receipt.fields}</div> : null}
          </ConciergeDialogBody>
          <ConciergeDialogFooter>
            <Button type="button" variant="outline" disabled={saving} onClick={() => onOpenChange(false)}>{labels.cancel}</Button>
            <Button type="submit" disabled={saving || (!dirty && !finishing)}>
              {saving ? <LoaderCircle className="animate-spin" /> : null}{finishing ? labels.finish : labels.save}
            </Button>
          </ConciergeDialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
