import { useMemo, useState, type FormEvent } from "react";
import { Stethoscope } from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { Banner } from "@/components/record-workspace/recipes";
import { checkboxClass, textareaClass } from "@/components/ui-shell";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { cn } from "@/lib/utils";
import {
  emptySpecializationChecklist,
  isChecklistTemplate,
} from "@/pages/patients/data/specialization-checklist";
import { SpecializationChecklistForm } from "@/pages/patients/ui/sections/specialization-checklist-form";
import type { SpecializationItem } from "@/pages/providers/model/types";
import {
  genericError,
  specializationDraft,
  type Translate,
} from "../model/specializations-catalog";
import { FormField, sheetInputClass } from "./specializations-primitives";

export function SpecializationSheet({
  item,
  busy,
  tx,
  onClose,
  onSave,
}: {
  item?: SpecializationItem;
  busy: boolean;
  tx: Translate;
  onClose: () => void;
  onSave: (
    item: SpecializationItem | undefined,
    payload: Record<string, unknown>,
  ) => Promise<void>;
}) {
  const initialDraft = useMemo(() => specializationDraft(item), [item]);
  const [draft, setDraft] = useState(initialDraft);
  const [error, setError] = useState("");
  const [previewChecklist, setPreviewChecklist] = useState(() => emptySpecializationChecklist(""));
  const dirty = JSON.stringify(draft) !== JSON.stringify(initialDraft);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || (item && !dirty)) return;
    setError("");
    const nameDe = draft.nameDe.trim();
    const nameRu = draft.nameRu.trim();
    const nameEn = draft.nameEn.trim();
    const nameEs = draft.nameEs.trim();
    if (!nameDe || !nameRu || !nameEn || !nameEs) {
      setError(
        tx(
          "Заполните названия DE, RU, EN и ES.",
          "Füllen Sie die Bezeichnungen DE, RU, EN und ES aus.",
        ),
      );
      return;
    }

    try {
      await onSave(item, {
        name_en: nameEn,
        name_de: nameDe,
        name_ru: nameRu,
        name_es: nameEs,
        sort_order: Number.parseInt(draft.sortOrder, 10) || 1000,
        is_active: draft.isActive,
        anamnesis_template: draft.anamnesisTemplate.trim() || null,
      });
    } catch (nextError) {
      setError(genericError(nextError, tx));
    }
  }

  const title = item
    ? tx("Редактировать специализацию", "Spezialisierung bearbeiten")
    : tx("Новая специализация", "Neue Spezialisierung");

  return (
    <Sheet open requireChanges={Boolean(item)} dirty={dirty} onOpenChange={(open) => !open && onClose()}>
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(92vw,38rem)] data-[side=right]:md:max-w-[min(85vw,42rem)] data-[side=right]:lg:max-w-[680px]"
      >
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={Stethoscope}
            title={title}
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
            <div className="grid gap-4 sm:grid-cols-2">
              <FormField label={tx("Название DE", "Bezeichnung DE")} required>
                <Input
                  value={draft.nameDe}
                  onChange={(event) =>
                    setDraft((current) => ({ ...current, nameDe: event.target.value }))
                  }
                  className={sheetInputClass}
                  required
                  autoFocus
                />
              </FormField>
              <FormField label={tx("Название RU", "Bezeichnung RU")} required>
                <Input
                  value={draft.nameRu}
                  onChange={(event) =>
                    setDraft((current) => ({ ...current, nameRu: event.target.value }))
                  }
                  className={sheetInputClass}
                  required
                />
              </FormField>
              <FormField label={tx("Название EN", "Bezeichnung EN")} required>
                <Input
                  value={draft.nameEn}
                  onChange={(event) =>
                    setDraft((current) => ({ ...current, nameEn: event.target.value }))
                  }
                  className={sheetInputClass}
                  required
                />
              </FormField>
              <FormField label={tx("Название ES", "Bezeichnung ES")} required>
                <Input
                  value={draft.nameEs}
                  onChange={(event) =>
                    setDraft((current) => ({ ...current, nameEs: event.target.value }))
                  }
                  className={sheetInputClass}
                  required
                />
              </FormField>
              <FormField label={tx("Порядок отображения", "Anzeigereihenfolge")}>
                <Input
                  type="number"
                  min="0"
                  step="1"
                  value={draft.sortOrder}
                  onChange={(event) =>
                    setDraft((current) => ({
                      ...current,
                      sortOrder: event.target.value,
                    }))
                  }
                  className={sheetInputClass}
                />
              </FormField>
              <label className="flex items-end gap-2 pb-2 text-sm text-foreground">
                <input
                  type="checkbox"
                  checked={draft.isActive}
                  onChange={(event) =>
                    setDraft((current) => ({
                      ...current,
                      isActive: event.target.checked,
                    }))
                  }
                  className={checkboxClass}
                />
                {tx("Активна", "Aktiv")}
              </label>
              <div className="sm:col-span-2">
                <FormField label={tx("Шаблон анамнеза", "Anamnese-Vorlage")}>
                  <textarea
                    value={draft.anamnesisTemplate}
                    maxLength={4000}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        anamnesisTemplate: event.target.value,
                      }))
                    }
                    className={cn(textareaClass, "min-h-40 resize-y bg-card")}
                  />
                  <p className="text-xs text-muted-foreground">
                    {tx(
                      "Подставляется в «Анамнез по специализации», когда специализацию добавляют в анамнез. Строка со скобкой (ja/nein) становится вопросом «да/нет»; после «+ if ja:» через «+» перечисляются уточнения: Note — заметка, «… (Number)» — число, «Gewicht in kg» — число с единицей, BMI — расчёт по весу и росту, «A/B/C» — варианты. Строки с дефисом под вопросом — его подвопросы: они и уточнения раскрываются только после ответа «да»; с «+ if nein:» — после ответа «нет».",
                      "Wird in „Fachspezifische Anamnese“ eingesetzt, sobald die Spezialisierung zur Anamnese hinzugefügt wird. Eine Zeile mit der Klammer (ja/nein) wird zur Ja/Nein-Frage; nach „+ if ja:“ folgen mit „+“ getrennt die Zusatzangaben: Note – Notiz, „… (Number)“ – Zahl, „Gewicht in kg“ – Zahl mit Einheit, BMI – Berechnung aus Gewicht und Größe, „A/B/C“ – Auswahl. Zeilen mit Spiegelstrich unter einer Frage sind ihre Unterfragen: sie und die Zusatzangaben klappen erst nach der Antwort „Ja“ auf; mit „+ if nein:“ nach der Antwort „Nein“.",
                    )}
                  </p>
                  {isChecklistTemplate(draft.anamnesisTemplate) ? (
                    <div className="space-y-1.5 rounded-lg border border-border/70 bg-muted/20 p-3">
                      <p className="text-xs font-medium text-muted-foreground">
                        {tx("Так чек-лист выглядит в анамнезе", "So erscheint die Checkliste in der Anamnese")}
                      </p>
                      <SpecializationChecklistForm
                        checklist={{ ...previewChecklist, template: draft.anamnesisTemplate }}
                        tx={tx}
                        onChange={setPreviewChecklist}
                      />
                    </div>
                  ) : null}
                </FormField>
              </div>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
