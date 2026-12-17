import { useState, type FormEvent } from "react";
import { FolderTree } from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Banner } from "@/components/record-workspace/recipes";
import { Field, checkboxClass } from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import type { Lang } from "@/lib/i18n";

import type { CategoryDraft, DirectoryCategory } from "../data/document-categories-api";
import { categoryError, categoryName } from "../model/document-categories";
import type { Translate } from "../model/specializations-catalog";
import { sheetInputClass, sheetSelectClass } from "./specializations-primitives";

export function DocumentCategorySheet({
  item,
  groups,
  initialGroup,
  initialName,
  busy,
  lang,
  tx,
  onClose,
  onSave,
}: {
  item?: DirectoryCategory;
  groups: DirectoryCategory[];
  initialGroup: string;
  initialName: string;
  busy: boolean;
  lang: Lang;
  tx: Translate;
  onClose: () => void;
  onSave: (item: DirectoryCategory | undefined, draft: CategoryDraft) => Promise<void>;
}) {
  const [initialDraft] = useState<CategoryDraft>(() => ({
    parentKey: item?.parent_key ?? initialGroup,
    nameDe: item?.name_de ?? (lang === "de" ? initialName : ""),
    nameRu: item?.name_ru ?? (lang === "ru" ? initialName : ""),
    selectable: item?.selectable ?? true,
  }));
  const [draft, setDraft] = useState(initialDraft);
  const [error, setError] = useState("");
  const dirty = JSON.stringify(draft) !== JSON.stringify(initialDraft);
  const isGroup = item !== undefined && item.parent_key === null;

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || (item && !dirty)) return;
    setError("");
    try {
      await onSave(item, draft);
    } catch (nextError) {
      setError(categoryError(nextError, tx));
    }
  }

  return (
    <Sheet open requireChanges={Boolean(item)} dirty={dirty} onOpenChange={(open) => !open && onClose()}>
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[440px]"
      >
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={FolderTree}
            title={
              item
                ? tx("Редактировать категорию", "Kategorie bearbeiten")
                : tx("Новая категория", "Neue Kategorie")
            }
            footer={
              <SheetFormFooter
                cancelLabel={tx("Отмена", "Abbrechen")}
                submitLabel={tx("Сохранить", "Speichern")}
                submittingLabel={tx("Сохранение...", "Wird gespeichert...")}
                submitting={busy}
                onCancel={onClose}
              />
            }
          >
            {error ? (
              <Banner tone="error" withIcon>
                {error}
              </Banner>
            ) : null}
            <div className="grid gap-4">
              {isGroup ? null : (
                <Field label={tx("Группа", "Gruppe")} htmlFor="document-category-group" required>
                  <NativeComboboxSelect
                    id="document-category-group"
                    value={draft.parentKey}
                    required
                    disabled={Boolean(item)}
                    onChange={(event) => {
                      const parentKey = event.target.value;
                      setDraft((current) => ({ ...current, parentKey }));
                    }}
                    className={sheetSelectClass}
                  >
                    <option value="">{tx("Выберите группу", "Gruppe wählen")}</option>
                    {groups.map((group) => (
                      <option key={group.key} value={group.key}>
                        {categoryName(group, lang)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              )}
              <Field label={tx("Название DE", "Bezeichnung DE")} htmlFor="document-category-name-de" required>
                <Input
                  id="document-category-name-de"
                  value={draft.nameDe}
                  maxLength={120}
                  required
                  onChange={(event) => {
                    const nameDe = event.target.value;
                    setDraft((current) => ({ ...current, nameDe }));
                  }}
                  className={sheetInputClass}
                />
              </Field>
              <Field label={tx("Название RU", "Bezeichnung RU")} htmlFor="document-category-name-ru" required>
                <Input
                  id="document-category-name-ru"
                  value={draft.nameRu}
                  maxLength={120}
                  required
                  onChange={(event) => {
                    const nameRu = event.target.value;
                    setDraft((current) => ({ ...current, nameRu }));
                  }}
                  className={sheetInputClass}
                />
              </Field>
              {item && !isGroup ? (
                <label className="flex items-center gap-2 text-sm text-foreground">
                  <input
                    type="checkbox"
                    checked={draft.selectable}
                    onChange={(event) => {
                      const selectable = event.target.checked;
                      setDraft((current) => ({ ...current, selectable }));
                    }}
                    className={checkboxClass}
                  />
                  {tx("Активна", "Aktiv")}
                </label>
              ) : null}
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
