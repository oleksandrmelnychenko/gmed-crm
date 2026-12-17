import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { FolderTree, LoaderCircle, Pencil, Plus, RefreshCw, Search, Trash2 } from "lucide-react";

import { Banner } from "@/components/record-workspace/recipes";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  deleteDirectoryCategory,
  fetchDirectoryCategories,
  saveDirectoryCategory,
  type CategoryDraft,
  type DirectoryCategory,
} from "../data/document-categories-api";
import { categoryError, categoryName, groupCategories } from "../model/document-categories";
import type { Translate } from "../model/specializations-catalog";
import { DocumentCategorySheet } from "./document-category-sheet";
import { secondaryName } from "../specialization-names";

const iconButtonClass =
  "size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7";
const columnsClass =
  "grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3 px-4 sm:px-5 md:grid-cols-[minmax(0,1fr)_110px_124px_92px]";

function CategoryRow({
  item,
  tx,
  name,
  otherName,
  busy,
  onEdit,
  onChangeStatus,
  onDelete,
}: {
  item: DirectoryCategory;
  tx: Translate;
  name: string;
  otherName: string | null;
  busy: boolean;
  onEdit: () => void;
  onChangeStatus: (selectable: boolean) => void;
  onDelete: () => void;
}) {
  return (
    <li data-category-key={item.key} className={cn(columnsClass, "py-2.5 transition-colors hover:bg-muted/25")}>
      <button
        type="button"
        onClick={onEdit}
        className="min-w-0 rounded-md text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span className="block text-sm font-semibold break-words text-foreground">{name}</span>
        {otherName ? (
          <span className="mt-0.5 block text-xs break-words text-muted-foreground">{otherName}</span>
        ) : null}
      </button>
      <span className="text-right font-mono text-sm tabular-nums text-muted-foreground">
        <span className="font-sans text-xs md:hidden">{tx("Документы", "Dokumente")}: </span>
        {item.document_count}
      </span>
      <NativeComboboxSelect
        aria-label={tx(`Статус категории «${name}»`, `Status der Kategorie „${name}“`)}
        value={item.selectable ? "active" : "inactive"}
        disabled={busy}
        onChange={(event) => onChangeStatus(event.target.value === "active")}
        className={cn(
          "h-10 w-full min-w-0 max-w-40 rounded-full px-2 text-base font-semibold pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[11px]",
          item.selectable
            ? "border-emerald-200 bg-emerald-50 text-emerald-700"
            : "border-border bg-muted text-muted-foreground",
        )}
      >
        <option value="active">{tx("Активно", "Aktiv")}</option>
        <option value="inactive">{tx("Неактивно", "Inaktiv")}</option>
      </NativeComboboxSelect>
      <div className="flex justify-end gap-1">
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className={iconButtonClass}
          title={tx("Редактировать", "Bearbeiten")}
          aria-label={`${tx("Редактировать", "Bearbeiten")}: ${name}`}
          onClick={onEdit}
        >
          <Pencil />
        </Button>
        {item.custom ? (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className={cn(
              iconButtonClass,
              "text-destructive hover:bg-destructive/10 hover:text-destructive",
            )}
            disabled={item.document_count > 0}
            title={
              item.document_count > 0
                ? tx("Используется в документах", "In Dokumenten verwendet")
                : tx("Удалить", "Löschen")
            }
            aria-label={`${tx("Удалить", "Löschen")}: ${name}`}
            onClick={onDelete}
          >
            <Trash2 />
          </Button>
        ) : null}
      </div>
    </li>
  );
}

export function DocumentCategoriesDirectory({ tabs }: { tabs: ReactNode }) {
  const { lang } = useLang();
  const tx: Translate = (ru, de) => (lang === "ru" ? ru : de);
  const otherLang = lang === "de" ? "ru" : "de";
  const [categories, setCategories] = useState<DirectoryCategory[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [search, setSearch] = useState("");
  const [selectedKey, setSelectedKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [sheet, setSheet] = useState<{ item?: DirectoryCategory } | null>(null);
  const [pendingDelete, setPendingDelete] = useState<DirectoryCategory | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      setCategories(await fetchDirectoryCategories());
    } catch (nextError) {
      setError(categoryError(nextError, (ru, de) => (lang === "ru" ? ru : de)));
    } finally {
      setLoading(false);
    }
  }, [lang]);

  useEffect(() => {
    void load();
  }, [load]);

  const groups = useMemo(() => groupCategories(categories, search), [categories, search]);
  // A search may hide the chosen group; its first hit stands in until the search is cleared.
  const selected = groups.find(({ group }) => group.key === selectedKey) ?? groups[0];
  const documentsInGroup = categories
    .filter((item) => selected && (item === selected.group || item.parent_key === selected.group.key))
    .reduce((sum, item) => sum + item.document_count, 0);

  async function save(item: DirectoryCategory | undefined, draft: CategoryDraft) {
    setBusy(true);
    try {
      await saveDirectoryCategory(item, draft);
      setSheet(null);
      if (!item) {
        setSelectedKey(draft.parentKey);
        setSearch("");
      }
      toast.success(
        item
          ? tx("Категория обновлена.", "Kategorie aktualisiert.")
          : tx("Категория создана.", "Kategorie erstellt."),
      );
      await load();
    } finally {
      setBusy(false);
    }
  }

  async function changeStatus(item: DirectoryCategory, selectable: boolean) {
    if (item.selectable === selectable) return;
    try {
      await save(item, {
        parentKey: item.parent_key ?? "",
        nameDe: item.name_de,
        nameRu: item.name_ru,
        selectable,
      });
    } catch (nextError) {
      toast.error(categoryError(nextError, tx));
    }
  }

  async function confirmDelete(item: DirectoryCategory) {
    setBusy(true);
    try {
      await deleteDirectoryCategory(item);
      toast.success(tx("Категория удалена.", "Kategorie gelöscht."));
      await load();
    } catch (nextError) {
      toast.error(categoryError(nextError, tx));
    } finally {
      setBusy(false);
      setPendingDelete(null);
    }
  }

  const name = (item: DirectoryCategory) => categoryName(item, lang);
  const otherName = (item: DirectoryCategory) => secondaryName(name(item), categoryName(item, otherLang));

  return (
    <div className="space-y-4 lg:flex lg:h-full lg:min-h-0 lg:flex-col lg:gap-4 lg:space-y-0">
      <PageHeader
        title={tx("Специализации", "Spezialisierungen")}
        actions={
          <Button type="button" variant="outline" size="sm" disabled={loading} onClick={() => void load()}>
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            {tx("Обновить", "Aktualisieren")}
          </Button>
        }
      />
      {tabs}
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}
      <div className="grid min-h-[620px] overflow-hidden rounded-lg border border-border/70 bg-card lg:min-h-0 lg:flex-1 lg:grid-cols-[380px_minmax(0,1fr)] xl:grid-cols-[420px_minmax(0,1fr)]">
        <aside className="flex min-h-0 flex-col overflow-hidden border-b border-border/70 lg:border-r lg:border-b-0">
          <div className="border-b border-border/70 p-3">
            <div className="relative">
              <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                className="h-10 rounded-lg bg-field pl-9 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                placeholder={tx("Поиск категории", "Kategorie suchen")}
                aria-label={tx("Поиск категории", "Kategorie suchen")}
              />
            </div>
          </div>
          <div className="min-h-0 max-h-[280px] flex-1 overflow-y-auto overscroll-contain p-2 lg:max-h-none">
            {loading && categories.length === 0 ? (
              <div className="flex min-h-36 items-center justify-center text-muted-foreground">
                <LoaderCircle className="size-5 animate-spin" />
              </div>
            ) : groups.length === 0 && !error ? (
              <div className="px-3 py-10 text-center text-sm text-muted-foreground">
                {tx("Категории не найдены.", "Keine Kategorien gefunden.")}
              </div>
            ) : (
              <div className="space-y-1">
                {groups.map(({ group, items }) => (
                  <button
                    key={group.key}
                    type="button"
                    aria-current={group === selected?.group ? "true" : undefined}
                    onClick={() => setSelectedKey(group.key)}
                    className={cn(
                      "relative flex min-h-10 w-full min-w-0 items-center gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
                      group === selected?.group
                        ? "bg-muted/70 text-foreground before:absolute before:top-1.5 before:bottom-1.5 before:left-0 before:w-[3px] before:rounded-r-full before:bg-[var(--brand)]"
                        : "text-muted-foreground hover:bg-muted/45 hover:text-foreground",
                    )}
                  >
                    <FolderTree className="size-3.5 shrink-0" />
                    <span className="min-w-0 flex-1 truncate text-[13px] font-medium">{name(group)}</span>
                    <span
                      className="inline-flex shrink-0 items-center rounded-full border border-border/60 bg-background px-1.5 py-0.5 font-mono text-[9px] font-semibold tabular-nums text-foreground"
                      title={tx("Количество категорий", "Anzahl der Kategorien")}
                    >
                      {items.length}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </aside>

        <main className="min-w-0 lg:flex lg:min-h-0 lg:flex-col lg:overflow-hidden">
          <div className="flex flex-wrap items-start justify-between gap-3 border-b border-border/70 px-4 py-3.5 sm:px-5">
            <div className="min-w-0">
              {selected ? (
                <>
                  <h2 className="truncate text-base font-semibold text-foreground">{name(selected.group)}</h2>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {otherName(selected.group) ? `${otherName(selected.group)} · ` : null}
                    {tx("Документы", "Dokumente")}: {documentsInGroup}
                  </p>
                </>
              ) : null}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {selected ? (
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  className={iconButtonClass}
                  title={tx("Редактировать", "Bearbeiten")}
                  aria-label={tx("Редактировать группу", "Gruppe bearbeiten")}
                  onClick={() => setSheet({ item: selected.group })}
                >
                  <Pencil />
                </Button>
              ) : null}
              <Button
                type="button"
                size="sm"
                className="min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                onClick={() => setSheet({})}
              >
                <Plus className="size-3.5" />
                {tx("Категория", "Kategorie")}
              </Button>
            </div>
          </div>
          <div className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain">
            {selected && selected.items.length > 0 ? (
              <>
                <div
                  className={cn(
                    columnsClass,
                    "hidden border-b border-border/60 bg-muted/25 py-2 text-[11px] font-semibold text-muted-foreground md:grid",
                  )}
                >
                  <span>{tx("Категория", "Kategorie")}</span>
                  <span className="text-right">{tx("Документы", "Dokumente")}</span>
                  <span>{tx("Статус", "Status")}</span>
                  <span className="sr-only">{tx("Действия", "Aktionen")}</span>
                </div>
                <ul className="divide-y divide-border/60">
                  {selected.items.map((item) => (
                    <CategoryRow
                      key={item.key}
                      item={item}
                      tx={tx}
                      name={name(item)}
                      otherName={otherName(item)}
                      busy={busy}
                      onEdit={() => setSheet({ item })}
                      onChangeStatus={(selectable) => void changeStatus(item, selectable)}
                      onDelete={() => setPendingDelete(item)}
                    />
                  ))}
                </ul>
              </>
            ) : selected ? (
              <div className="flex min-h-52 items-center justify-center px-6 text-center text-sm text-muted-foreground">
                {tx("Категории ещё не добавлены.", "Noch keine Kategorien angelegt.")}
              </div>
            ) : null}
          </div>
        </main>
      </div>

      {sheet ? (
        <DocumentCategorySheet
          key={sheet.item?.key ?? "new-category"}
          item={sheet.item}
          groups={categories.filter((item) => item.parent_key === null)}
          initialGroup={selected?.group.key ?? ""}
          initialName={groups.length === 0 ? search.trim() : ""}
          busy={busy}
          lang={lang}
          tx={tx}
          onClose={() => setSheet(null)}
          onSave={save}
        />
      ) : null}

      <DirtyDismissConfirmDialog
        open={pendingDelete !== null}
        destructive
        title={tx("Удалить", "Löschen")}
        message={
          pendingDelete
            ? tx(
                `Удалить категорию «${categoryName(pendingDelete, lang)}»?`,
                `Kategorie „${categoryName(pendingDelete, lang)}“ löschen?`,
              )
            : ""
        }
        cancelLabel={tx("Отмена", "Abbrechen")}
        confirmLabel={tx("Удалить", "Löschen")}
        confirmDisabled={busy}
        onCancel={() => setPendingDelete(null)}
        onConfirm={() => {
          if (pendingDelete) void confirmDelete(pendingDelete);
        }}
      />
    </div>
  );
}
