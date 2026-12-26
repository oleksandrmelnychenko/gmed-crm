import { useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { toast } from "@/components/ui/toast";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { saveLabCategory, useLabAliases, useLabCategories } from "../data/lab-categories-store";
import { LAB_CATEGORY_IDS, labAnalyteKind, labCategoryName, labCategoryOf, type LabCategoryId } from "../model/lab-categories";
import { labCanonicalName } from "../model/lab-names";

/** The category of an analyte: chosen from the fixed list, kept for all patients at once. */
export function LabCategorySelect({ analyteName: documentName, unit, panel, disabled, id, className }: {
  analyteName: string;
  unit?: string | null;
  panel?: string | null;
  disabled?: boolean;
  id?: string;
  className?: string;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const decisions = useLabCategories();
  const [busy, setBusy] = useState(false);
  const analyteName = labCanonicalName(documentName, useLabAliases());
  const item = { analyte_name: analyteName, unit, panel };
  const category = labCategoryOf(item, lang, decisions);
  const known = (LAB_CATEGORY_IDS as string[]).includes(category.key);

  async function change(next: string) {
    if (!next || next === category.key) return;
    setBusy(true);
    try {
      await saveLabCategory(analyteName, labAnalyteKind(item), next as LabCategoryId);
      toast.success(tx(
        `«${analyteName}» теперь в категории «${labCategoryName(next as LabCategoryId, "ru")}» у всех пациентов.`,
        `„${analyteName}“ steht jetzt bei allen Patienten unter „${labCategoryName(next as LabCategoryId, "de")}“.`,
      ));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    } finally {
      setBusy(false);
    }
  }

  return (
    <NativeComboboxSelect
      id={id}
      aria-label={`${tx("Категория", "Kategorie")}: ${analyteName}`}
      value={known ? category.key : ""}
      disabled={disabled || busy || !analyteName.trim()}
      className={cn("h-9 w-full min-w-0", className)}
      onChange={(event) => void change(event.target.value)}
    >
      {known ? null : <option value="">{category.label ?? tx("Без категории", "Ohne Kategorie")}</option>}
      {LAB_CATEGORY_IDS.map((key) => <option key={key} value={key}>{labCategoryName(key, lang)}</option>)}
    </NativeComboboxSelect>
  );
}
