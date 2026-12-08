import { useEffect, useState } from "react";
import { ClipboardPlus, LoaderCircle, Trash2 } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { formatAppDate } from "@/lib/app-time-zone";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

import {
  discardRepeatIntake,
  fetchRepeatIntakes,
  type RepeatIntakeSummary,
} from "../../data/repeat-intakes-api";

function repeatCreationKey(patientId: string) {
  const storageKey = `gmed:repeat-intake:pending:${patientId}`;
  try {
    const previous = localStorage.getItem(storageKey);
    if (previous) return previous;
    const key = crypto.randomUUID();
    localStorage.setItem(storageKey, key);
    return key;
  } catch { return crypto.randomUUID(); }
}

export function RepeatIntakePicker({ patientId, lang, onPick, onClose }: {
  patientId: string; lang: string; onPick: (leadId: string | null, creationKey?: string) => void; onClose: () => void;
}) {
  const [drafts, setDrafts] = useState<RepeatIntakeSummary[] | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [deleteTarget, setDeleteTarget] = useState<RepeatIntakeSummary | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;

  useEffect(() => {
    let active = true;
    setError(""); setDrafts(null);
    void fetchRepeatIntakes(patientId).then(items => {
      if (!active) return;
      if (!items.length) onPick(null, repeatCreationKey(patientId));
      else {
        try { localStorage.removeItem(`gmed:repeat-intake:pending:${patientId}`); } catch { /* Storage is optional. */ }
        if (items.length === 1) onPick(items[0].id);
        else setDrafts(items);
      }
    }).catch(cause => { if (active) setError(cause instanceof Error ? cause.message : String(cause)); });
    return () => { active = false; };
  }, [attempt, onPick, patientId]);

  async function deleteDraft() {
    if (!deleteTarget) return;
    setDeleteBusy(true);
    setDeleteError("");
    try {
      await discardRepeatIntake(deleteTarget.id);
      setDrafts(current => current?.filter(item => item.id !== deleteTarget.id) ?? current);
      setDeleteTarget(null);
    } catch (cause) {
      setDeleteError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setDeleteBusy(false);
    }
  }

  return <>
    <Dialog open onOpenChange={open => { if (!open) onClose(); }}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader><DialogTitle><SectionHeading icon={ClipboardPlus}>{tx("Повторное обращение", "Erneute Anfrage")}</SectionHeading></DialogTitle></DialogHeader>
        {error ? <div role="alert" className="space-y-3 text-sm text-destructive">{error}<Button variant="outline" onClick={() => setAttempt(value => value + 1)}>{tx("Повторить", "Erneut versuchen")}</Button></div>
          : !drafts ? <p role="status" className="text-sm text-muted-foreground">{tx("Проверяем сохранённые обращения…", "Gespeicherte Anfragen werden geprüft…")}</p>
          : drafts.length === 0 ? <p className="rounded-lg border p-4 text-sm text-muted-foreground">{tx("Сохранённых черновиков нет.", "Keine gespeicherten Entwürfe vorhanden.")}</p>
          : <div className="rounded-lg border">
            <div className="divide-y sm:hidden">
              <div className="bg-muted/40 px-3 py-2 text-xs font-medium text-muted-foreground">
                {tx("Сохранённые обращения", "Gespeicherte Anfragen")}
              </div>
              {drafts.map(item => (
                <div key={item.id} className="space-y-2.5 p-3 text-sm">
                  <div className="min-w-0">
                    <div className="break-words font-medium text-foreground">{item.concern || tx("Черновик обращения", "Anfrageentwurf")}</div>
                    <div className="mt-0.5 text-xs text-muted-foreground">{formatAppDate(item.created_at)}</div>
                  </div>
                  <div className="flex flex-wrap justify-end gap-2">
                    <Button
                      type="button"
                      variant="destructive"
                      size="sm"
                      className="min-h-10 pointer-coarse:min-h-11"
                      aria-label={`${tx("Удалить черновик", "Entwurf löschen")}: ${item.concern || tx("Черновик обращения", "Anfrageentwurf")}`}
                      onClick={() => {
                        setDeleteError("");
                        setDeleteTarget(item);
                      }}
                    >
                      <Trash2 aria-hidden="true" />{tx("Удалить", "Löschen")}
                    </Button>
                    <Button
                      size="sm"
                      className="min-h-10 pointer-coarse:min-h-11"
                      onClick={() => onPick(item.id)}
                    >
                      {tx("Продолжить", "Fortsetzen")}
                    </Button>
                  </div>
                </div>
              ))}
            </div>
            <div className="hidden overflow-x-auto sm:block">
              <table className="w-full text-sm"><thead className="bg-muted/40 text-muted-foreground"><tr><th className="p-3 text-left font-medium">{tx("Сохранённые обращения", "Gespeicherte Anfragen")}</th><th /></tr></thead><tbody>{drafts.map(item => <tr key={item.id} className="border-t"><td className="p-3"><div>{item.concern || tx("Черновик обращения", "Anfrageentwurf")}</div><div className="text-xs text-muted-foreground">{formatAppDate(item.created_at)}</div></td><td className="p-3"><div className="flex flex-wrap justify-end gap-2"><Button
                type="button"
                variant="destructive"
                size="sm"
                className="pointer-coarse:min-h-11"
                aria-label={`${tx("Удалить черновик", "Entwurf löschen")}: ${item.concern || tx("Черновик обращения", "Anfrageentwurf")}`}
                onClick={() => {
                  setDeleteError("");
                  setDeleteTarget(item);
                }}
              ><Trash2 aria-hidden="true" />{tx("Удалить", "Löschen")}</Button><Button size="sm" className="pointer-coarse:min-h-11" onClick={() => onPick(item.id)}>{tx("Продолжить", "Fortsetzen")}</Button></div></td></tr>)}</tbody></table>
            </div>
          </div>}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
          {drafts && drafts.length === 0 ? (
            <Button
              type="button"
              onClick={() => onPick(null, repeatCreationKey(patientId))}
              data-testid="repeat-intake-start-new"
            >
              {tx("Начать новое обращение", "Neue Anfrage starten")}
            </Button>
          ) : null}
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog
      open={Boolean(deleteTarget)}
      onOpenChange={open => {
        if (!open && !deleteBusy) {
          setDeleteTarget(null);
          setDeleteError("");
        }
      }}
    >
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={Trash2}>{tx("Удалить черновик?", "Entwurf löschen?")}</SectionHeading></DialogTitle>
          <DialogDescription>
            {tx(
              "Это действие нельзя отменить.",
              "Diese Aktion kann nicht rückgängig gemacht werden.",
            )}
          </DialogDescription>
        </DialogHeader>
        {deleteError ? <p role="alert" className="text-sm text-destructive">{deleteError}</p> : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={deleteBusy} onClick={() => setDeleteTarget(null)}>
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button type="button" variant="destructive" disabled={deleteBusy} onClick={() => void deleteDraft()}>
            {deleteBusy ? <LoaderCircle aria-hidden="true" className="animate-spin" /> : <Trash2 aria-hidden="true" />}
            {tx("Удалить черновик", "Entwurf löschen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </>;
}
