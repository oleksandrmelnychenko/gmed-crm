import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { FileHeart, LoaderCircle, Pencil, Plus, Search, Trash2 } from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Banner } from "@/components/record-workspace/recipes";
import { Field, PageHeader, checkboxClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { toast } from "@/components/ui/toast";
import { ApiRequestError } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import {
  deleteExaminationType,
  loadExaminationTypes,
  saveExaminationType,
  useExaminationTypes,
  type ExaminationTypeItem,
} from "@/pages/patients/data/examination-types-store";

import type { Translate } from "../model/specializations-catalog";
import { activeBadge, sheetInputClass } from "./specializations-primitives";

function errorText(error: unknown, tx: Translate): string {
  const message = error instanceof ApiRequestError ? error.message : "";
  if (message === "Examination type already exists") return tx("Такой тип уже есть.", "Diese Befundart gibt es bereits.");
  if (message === "Examination type is used by examinations") {
    return tx("Тип используется в обследованиях. Его можно выключить.", "Die Befundart wird verwendet. Sie kann deaktiviert werden.");
  }
  if (message.startsWith("A word must have")) return tx("Слово должно быть не короче 3 букв.", "Ein Wort braucht mindestens 3 Buchstaben.");
  return message || tx("Не удалось сохранить", "Speichern fehlgeschlagen");
}

export function ExaminationTypesDirectory({ tabs }: { tabs: ReactNode }) {
  const { lang } = useLang();
  const tx: Translate = (ru, de) => (lang === "ru" ? ru : de);
  const types = useExaminationTypes();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [search, setSearch] = useState("");
  const [sheet, setSheet] = useState<{ item?: ExaminationTypeItem } | null>(null);
  const [pending, setPending] = useState<ExaminationTypeItem | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    loadExaminationTypes(true)
      .catch((nextError: unknown) => {
        if (active) setError(nextError instanceof Error ? nextError.message : "");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  const query = search.trim().toLocaleLowerCase();
  const shown = types.filter((type) =>
    [type.name_de, type.name_ru, ...type.words].some((text) => text.toLocaleLowerCase().includes(query)));

  async function remove(item: ExaminationTypeItem) {
    setBusy(true);
    try {
      await deleteExaminationType(item.id);
      setPending(null);
    } catch (nextError) {
      toast.error(errorText(nextError, tx));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-4 lg:flex lg:h-full lg:min-h-0 lg:flex-col lg:gap-4 lg:space-y-0">
      <PageHeader title={tx("Специализации", "Spezialisierungen")} />
      {tabs}
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      <section className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border/70 bg-card">
        <div className="flex flex-wrap items-center gap-2 border-b border-border/70 p-3">
          <div className="relative min-w-48 flex-1">
            <Search aria-hidden="true" className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              className="h-9 rounded-lg bg-field pl-9"
              placeholder={tx("Поиск типа", "Befundart suchen")}
              aria-label={tx("Поиск типа", "Befundart suchen")}
            />
          </div>
          <Button type="button" size="sm" onClick={() => setSheet({})}>
            <Plus className="size-3.5" />
            {tx("Добавить тип", "Befundart hinzufügen")}
          </Button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" data-testid="examination-types">
          {loading && types.length === 0 ? (
            <div className="flex min-h-36 items-center justify-center text-muted-foreground"><LoaderCircle className="size-5 animate-spin" /></div>
          ) : (
            <ul className="divide-y divide-border/40">
              {shown.map((type) => (
                <li key={type.id} className="grid items-center gap-x-4 gap-y-1 px-4 py-2 md:grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)_70px_110px_76px]">
                  <span className="min-w-0">
                    <span className="block text-sm font-medium break-words text-foreground">{lang === "de" ? type.name_de : type.name_ru}</span>
                    <span className="block text-xs break-words text-muted-foreground">{lang === "de" ? type.name_ru : type.name_de}</span>
                  </span>
                  <span className="min-w-0 text-xs break-words text-muted-foreground">{type.words.join(", ")}</span>
                  <span className="font-mono text-xs tabular-nums text-muted-foreground md:text-right" title={tx("Обследования", "Befunde")}>{type.examination_count}</span>
                  <span>{activeBadge(type.selectable, tx)}</span>
                  <span className="flex justify-end gap-1">
                    <Button type="button" size="icon-sm" variant="ghost" aria-label={`${tx("Редактировать", "Bearbeiten")}: ${type.name_ru}`} title={tx("Редактировать", "Bearbeiten")} onClick={() => setSheet({ item: type })}>
                      <Pencil className="size-3.5" />
                    </Button>
                    {type.custom ? (
                      <Button type="button" size="icon-sm" variant="ghost" className="text-destructive" aria-label={`${tx("Удалить", "Löschen")}: ${type.name_ru}`} title={tx("Удалить", "Löschen")} onClick={() => setPending(type)}>
                        <Trash2 className="size-3.5" />
                      </Button>
                    ) : null}
                  </span>
                </li>
              ))}
              {shown.length === 0 && !loading ? (
                <li className="px-4 py-8 text-center text-sm text-muted-foreground">{tx("Ничего не найдено", "Nichts gefunden")}</li>
              ) : null}
            </ul>
          )}
        </div>
      </section>
      {sheet ? <ExaminationTypeSheet key={sheet.item?.id ?? "new"} item={sheet.item} tx={tx} onClose={() => setSheet(null)} /> : null}
      {pending ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Удалить тип?", "Befundart löschen?")}
          message={lang === "de" ? pending.name_de : pending.name_ru}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={tx("Удалить", "Löschen")}
          onCancel={() => {
            if (!busy) setPending(null);
          }}
          onConfirm={() => void remove(pending)}
        />
      ) : null}
    </div>
  );
}

function ExaminationTypeSheet({ item, tx, onClose }: { item?: ExaminationTypeItem; tx: Translate; onClose: () => void }) {
  const [initial] = useState(() => ({
    nameDe: item?.name_de ?? "",
    nameRu: item?.name_ru ?? "",
    words: item?.words.join(", ") ?? "",
    selectable: item?.selectable ?? true,
  }));
  const [draft, setDraft] = useState(initial);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const dirty = JSON.stringify(draft) !== JSON.stringify(initial);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || (item && !dirty)) return;
    setBusy(true);
    setError("");
    try {
      await saveExaminationType(item?.id, {
        name_de: draft.nameDe,
        name_ru: draft.nameRu,
        words: draft.words.split(/[,;\n]/).map((word) => word.trim()).filter(Boolean),
        selectable: draft.selectable,
      });
      onClose();
    } catch (nextError) {
      setError(errorText(nextError, tx));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Sheet open requireChanges={Boolean(item)} dirty={dirty} onOpenChange={(open) => !open && onClose()}>
      <SheetContent side="right" className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[440px]">
        <form onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={FileHeart}
            title={item ? tx("Редактировать тип", "Befundart bearbeiten") : tx("Новый тип", "Neue Befundart")}
            footer={(
              <SheetFormFooter
                cancelLabel={tx("Отмена", "Abbrechen")}
                submitLabel={tx("Сохранить", "Speichern")}
                submittingLabel={tx("Сохранение...", "Wird gespeichert...")}
                submitting={busy}
                onCancel={onClose}
              />
            )}
          >
            {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
            <div className="grid gap-4">
              <Field label={tx("Название DE", "Bezeichnung DE")} htmlFor="examination-type-de" required>
                <Input id="examination-type-de" value={draft.nameDe} maxLength={120} required className={sheetInputClass}
                  onChange={(event) => setDraft((now) => ({ ...now, nameDe: event.target.value }))} />
              </Field>
              <Field label={tx("Название RU", "Bezeichnung RU")} htmlFor="examination-type-ru" required>
                <Input id="examination-type-ru" value={draft.nameRu} maxLength={120} required className={sheetInputClass}
                  onChange={(event) => setDraft((now) => ({ ...now, nameRu: event.target.value }))} />
              </Field>
              <Field label={tx("Слова в названии обследования", "Wörter im Befundtitel")} htmlFor="examination-type-words">
                <Input id="examination-type-words" value={draft.words} className={sheetInputClass} placeholder="sonogra, ultraschall, узи"
                  onChange={(event) => setDraft((now) => ({ ...now, words: event.target.value }))} />
              </Field>
              {item ? (
                <label className="flex items-center gap-2 text-sm text-foreground">
                  <input type="checkbox" className={checkboxClass} checked={draft.selectable}
                    onChange={(event) => setDraft((now) => ({ ...now, selectable: event.target.checked }))} />
                  {tx("Активен", "Aktiv")}
                </label>
              ) : null}
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
