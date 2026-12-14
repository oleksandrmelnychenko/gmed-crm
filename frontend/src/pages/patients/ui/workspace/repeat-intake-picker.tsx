import { useEffect, useRef, useState } from "react";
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
import { runWithFinally } from "../../model/async-task";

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
  const [attempt, setAttempt] = useState(0);
  const requestKey = `${patientId}|${attempt}`;
  const [loadState, setLoadState] = useState<{
    key: string;
    drafts: RepeatIntakeSummary[] | null;
    error: string;
  } | null>(null);
  const drafts = loadState?.key === requestKey ? loadState.drafts : null;
  const error = loadState?.key === requestKey ? loadState.error : "";
  const [deleteTarget, setDeleteTarget] = useState<RepeatIntakeSummary | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;

  const onPickRef = useRef(onPick);
  useEffect(() => {
    onPickRef.current = onPick;
  }, [onPick]);

  useEffect(() => {
    const controller = new AbortController();
    void fetchRepeatIntakes(patientId, { signal: controller.signal }).then(items => {
      if (controller.signal.aborted) return;
      if (!items.length) onPickRef.current(null, repeatCreationKey(patientId));
      else {
        try { localStorage.removeItem(`gmed:repeat-intake:pending:${patientId}`); } catch { void 0; }
        if (items.length === 1) onPickRef.current(items[0].id);
        else setLoadState({ key: requestKey, drafts: items, error: "" });
      }
    }).catch(cause => {
      if (!controller.signal.aborted) {
        setLoadState({
          key: requestKey,
          drafts: null,
          error: cause instanceof Error ? cause.message : String(cause),
        });
      }
    });
    return () => { controller.abort(); };
  }, [patientId, requestKey]);

  async function deleteDraft() {
    if (!deleteTarget) return;
    const targetId = deleteTarget.id;
    setDeleteBusy(true);
    setDeleteError("");
    await runWithFinally(
      async () => {
        try {
          await discardRepeatIntake(targetId);
          setLoadState(current =>
            current && current.key === requestKey && current.drafts
              ? { ...current, drafts: current.drafts.filter(item => item.id !== targetId) }
              : current,
          );
          setDeleteTarget(null);
        } catch (cause) {
          setDeleteError(cause instanceof Error ? cause.message : String(cause));
        }
      },
      () => {
        setDeleteBusy(false);
      },
    );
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

    {deleteTarget ? (
      <Dialog
        open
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
    ) : null}
  </>;
}
