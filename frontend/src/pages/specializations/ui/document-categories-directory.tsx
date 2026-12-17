import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { LoaderCircle, Pencil, Plus, RefreshCw, Search, Trash2 } from "lucide-react";

import { Banner } from "@/components/record-workspace/recipes";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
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
import { activeBadge } from "./specializations-primitives";

function CategoryRow({
  item,
  tx,
  name,
  otherName,
  heading = false,
  onEdit,
  onDelete,
}: {
  item: DirectoryCategory;
  tx: Translate;
  name: string;
  otherName: string;
  heading?: boolean;
  onEdit: () => void;
  onDelete: () => void;
}) {
  return (
    <div
      data-category-key={item.key}
      className={cn(
        "flex min-h-11 items-center gap-3 border-b border-border/60 px-4 py-1.5 last:border-b-0 lg:min-h-10",
        heading ? "bg-muted/40" : "pl-8",
      )}
    >
      <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2">
        {heading ? (
          <h2 className="text-sm font-semibold text-foreground">{name}</h2>
        ) : (
          <span className="text-sm text-foreground">{name}</span>
        )}
        {otherName !== name ? (
          <span className="text-xs text-muted-foreground">{otherName}</span>
        ) : null}
      </div>
      {item.selectable ? null : activeBadge(false, tx)}
      <span className="w-24 shrink-0 text-right text-xs tabular-nums text-muted-foreground">
        {tx("Документы", "Dokumente")}: {item.document_count}
      </span>
      <div className="flex w-20 shrink-0 justify-end gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          title={tx("Редактировать", "Bearbeiten")}
          aria-label={`${tx("Редактировать", "Bearbeiten")}: ${name}`}
          onClick={onEdit}
        >
          <Pencil />
        </Button>
        {item.custom ? (
          <Button
            type="button"
            variant="destructive"
            size="icon-sm"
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
    </div>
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

  async function save(item: DirectoryCategory | undefined, draft: CategoryDraft) {
    setBusy(true);
    try {
      await saveDirectoryCategory(item, draft);
      setSheet(null);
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

  const row = (item: DirectoryCategory, heading = false) => (
    <CategoryRow
      key={item.key}
      item={item}
      tx={tx}
      name={categoryName(item, lang)}
      otherName={categoryName(item, otherLang)}
      heading={heading}
      onEdit={() => setSheet({ item })}
      onDelete={() => setPendingDelete(item)}
    />
  );

  return (
    <div className="space-y-4 lg:flex lg:h-full lg:min-h-0 lg:flex-col lg:gap-4 lg:space-y-0">
      <PageHeader
        title={tx("Специализации", "Spezialisierungen")}
        actions={
          <>
            <Button type="button" variant="outline" size="sm" disabled={loading} onClick={() => void load()}>
              <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
              {tx("Обновить", "Aktualisieren")}
            </Button>
            <Button type="button" size="sm" onClick={() => setSheet({})}>
              <Plus className="size-3.5" />
              {tx("Категория", "Kategorie")}
            </Button>
          </>
        }
      />
      {tabs}
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}
      <div className="flex min-h-0 flex-col overflow-hidden rounded-lg border border-border/70 bg-card lg:flex-1">
        <div className="border-b border-border/70 p-3">
          <div className="relative max-w-md">
            <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              className="h-10 rounded-lg bg-field pl-9 text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
              placeholder={tx("Поиск категории", "Kategorie suchen")}
              aria-label={tx("Поиск категории", "Kategorie suchen")}
            />
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
          {loading && categories.length === 0 ? (
            <div className="flex min-h-36 items-center justify-center text-muted-foreground">
              <LoaderCircle className="size-5 animate-spin" />
            </div>
          ) : groups.length === 0 && !error ? (
            <div className="px-3 py-10 text-center text-sm text-muted-foreground">
              {tx("Категории не найдены.", "Keine Kategorien gefunden.")}
            </div>
          ) : (
            groups.map(({ group, items }) => (
              <section key={group.key} className="border-b border-border/60 last:border-b-0">
                {row(group, true)}
                {items.map((item) => row(item))}
              </section>
            ))
          )}
        </div>
      </div>

      {sheet ? (
        <DocumentCategorySheet
          key={sheet.item?.key ?? "new-category"}
          item={sheet.item}
          groups={categories.filter((item) => item.parent_key === null)}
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
