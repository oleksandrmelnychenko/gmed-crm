import { ClipboardList, FileCheck, Flower2, LoaderCircle, ShieldAlert, Upload, X } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { cn } from "@/lib/utils";
import type { ClinicalWarning } from "@/pages/patients/data/patient-clinical";
import {
  ALLERGY_CATEGORY_META,
  CRITICAL_ALLERGY_CATEGORIES,
  NO_KNOWN_ALLERGIES,
  NO_KNOWN_ALLERGIES_TEXT,
  defaultAllergyLabelForCategory,
  isCriticalAllergyCategory,
  isNoKnownAllergies,
  normalizeAllergyCategory,
  type AllergyCategory,
  type AllergyChecklistDraft,
  type AllergyChecklistEntry,
  type AllergyLang,
} from "@/pages/patients/model/allergy-categories";

import { AllergySeveritySelect } from "../allergy-severity-select";
import {
  Field,
  blankToNull,
  clinicalEntryInputClass,
  type Bilingual,
} from "./clinical-entry-shared";

export function editedAllergyCategory(warning: ClinicalWarning): ClinicalWarning["allergy_category"] {
  return isNoKnownAllergies(warning) ? NO_KNOWN_ALLERGIES : normalizeAllergyCategory(warning.allergy_category);
}

function AllergyCategoryChecklistRow({
  category,
  entry,
  lang,
  tx,
  onChange,
}: {
  category: AllergyCategory;
  entry: AllergyChecklistEntry;
  lang: AllergyLang;
  tx: Bilingual;
  onChange: (patch: Partial<AllergyChecklistEntry>) => void;
}) {
  const meta = ALLERGY_CATEGORY_META[category];

  return (
    <div
      data-testid={`allergy-checklist-item-${category}`}
      className={cn(
        "rounded-lg border px-3 py-2 transition-colors",
        entry.checked
          ? meta.critical
            ? "border-destructive/45 bg-background shadow-xs"
            : "border-primary/40 bg-background shadow-xs"
          : meta.critical
            ? "border-destructive/20 bg-background/70"
            : "border-border/60 bg-background/70",
      )}
    >
      <label className="flex cursor-pointer items-center gap-2.5 text-sm font-medium text-foreground">
        <input
          type="checkbox"
          data-testid={`allergy-checklist-checkbox-${category}`}
          className={cn(
            "size-4 rounded border-border",
            meta.critical ? "accent-destructive" : "accent-primary",
          )}
          checked={entry.checked}
          onChange={(event) => onChange({ checked: event.target.checked })}
        />
        <span className={cn(meta.critical && entry.checked && "text-destructive")}>
          {meta.label[lang]}
        </span>
      </label>

      {entry.checked ? (
        <div className="mt-2.5 space-y-2 border-t border-border/50 pt-2.5">
          <Field label={meta.detailLabel[lang]} required={meta.detailRequired}>
            <Input
              data-testid={`allergy-checklist-detail-${category}`}
              required={meta.detailRequired}
              value={entry.detail}
              onChange={(event) => onChange({ detail: event.target.value })}
              className={clinicalEntryInputClass}
              placeholder={meta.placeholder[lang]}
            />
          </Field>
          <div className="grid gap-2 sm:grid-cols-2">
            <Field label={tx("Реакция", "Reaktion")}>
              <Input
                value={entry.reaction}
                onChange={(event) => onChange({ reaction: event.target.value })}
                className={clinicalEntryInputClass}
                placeholder={tx("Сыпь, отёк", "Hautausschlag, Schwellung")}
              />
            </Field>
            <Field label={tx("Тяжесть", "Schweregrad")}>
              <AllergySeveritySelect
                value={entry.severity}
                lang={lang}
                className={clinicalEntryInputClass}
                onChange={(severity) => onChange({ severity })}
              />
            </Field>
          </div>
          <Field label={tx("Примечание", "Notiz")}>
            <Input
              value={entry.note}
              onChange={(event) => onChange({ note: event.target.value })}
              className={clinicalEntryInputClass}
            />
          </Field>
        </div>
      ) : null}
    </div>
  );
}

export function AllergyChecklistDialog({
  open,
  checklist,
  checklistValid,
  busy,
  uiLang,
  tx,
  onClose,
  onUpdateCategory,
  onSubmit,
}: {
  open: boolean;
  checklist: AllergyChecklistDraft;
  checklistValid: boolean;
  busy: boolean;
  uiLang: AllergyLang;
  tx: Bilingual;
  onClose: () => void;
  onUpdateCategory: (category: AllergyCategory, patch: Partial<AllergyChecklistEntry>) => void;
  onSubmit: () => void;
}) {
  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <DialogContent
        overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
        className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0"
        data-testid="allergy-checklist-dialog"
      >
        <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
          <DialogTitle className="text-[15px] font-semibold">
            <SectionHeading icon={ShieldAlert}>
              {tx("Добавить: Аллергии", "Hinzufügen: Allergien")}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
          <div className="space-y-2 rounded-xl border border-destructive/35 bg-destructive/[0.04] p-3">
            <div className="flex items-center gap-1.5 text-xs font-semibold text-destructive">
              <ShieldAlert aria-hidden="true" className="size-3.5 shrink-0" />
              <span>
                {tx(
                  "Медицински значимые аллергии",
                  "Medizinisch relevante Allergien",
                )}
              </span>
            </div>
            <div className="space-y-2">
              {CRITICAL_ALLERGY_CATEGORIES.map((category) => (
                <AllergyCategoryChecklistRow
                  key={category}
                  category={category}
                  entry={checklist[category]}
                  lang={uiLang}
                  tx={tx}
                  onChange={(patch) => onUpdateCategory(category, patch)}
                />
              ))}
            </div>
          </div>

          <div className="space-y-2 rounded-xl border border-border/60 bg-card p-3">
            <p className="text-xs font-semibold text-muted-foreground">
              {tx("Другие аллергии", "Sonstige Allergien")}
            </p>
            <AllergyCategoryChecklistRow
              category="other"
              entry={checklist.other}
              lang={uiLang}
              tx={tx}
              onChange={(patch) => onUpdateCategory("other", patch)}
            />
          </div>
        </div>
        <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-9 rounded-lg text-xs"
            onClick={onClose}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="button"
            size="sm"
            className="h-9 rounded-lg text-xs"
            disabled={busy || !checklistValid}
            onClick={onSubmit}
          >
            {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
            {busy ? tx("Сохранение…", "Wird gespeichert…") : tx("Сохранить", "Speichern")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function AllergyEditDialog({
  editing,
  editingNone,
  busy,
  proofBusy,
  patientId,
  uiLang,
  tx,
  onClose,
  onChangeDraft,
  onUploadProof,
  onSubmit,
}: {
  editing: { index: number; draft: ClinicalWarning } | null;
  editingNone: boolean;
  busy: boolean;
  proofBusy: boolean;
  patientId?: string;
  uiLang: AllergyLang;
  tx: Bilingual;
  onClose: () => void;
  onChangeDraft: (updater: (draft: ClinicalWarning) => ClinicalWarning) => void;
  onUploadProof: (file: File) => void;
  onSubmit: () => void;
}) {
  return (
    <Dialog
      open={Boolean(editing)}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <DialogContent
        overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
        className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0"
        data-testid="allergy-edit-dialog"
      >
        <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
          <DialogTitle className="text-[15px] font-semibold">
            <SectionHeading
              icon={
                editing && isCriticalAllergyCategory(editing.draft.allergy_category)
                  ? ShieldAlert
                  : Flower2
              }
            >
              {tx("Редактировать: Аллергии", "Bearbeiten: Allergien")}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
          {editing ? (
            <div className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={ClipboardList}>
                {editingNone ? NO_KNOWN_ALLERGIES_TEXT[uiLang] : tx("Общие сведения", "Allgemeine Angaben")}
              </AdminSectionTitle>
              {editingNone ? null : (<>
              <Field label={tx("Категория", "Kategorie")}>
                <NativeComboboxSelect
                  data-testid="allergy-edit-category-select"
                  aria-label={tx("Категория", "Kategorie")}
                  className={clinicalEntryInputClass}
                  value={normalizeAllergyCategory(editing.draft.allergy_category) ?? ""}
                  onChange={(event) => {
                    const nextCategory = normalizeAllergyCategory(event.target.value);
                    const fallback = nextCategory
                      ? defaultAllergyLabelForCategory(nextCategory, uiLang)
                      : null;
                    onChangeDraft((draft) => ({
                      ...draft,
                      allergy_category: nextCategory,
                      label:
                        draft.label.trim() === "" && fallback
                          ? fallback
                          : draft.label,
                    }));
                  }}
                >
                  <option value="">
                    {tx("— не указана —", "— nicht angegeben —")}
                  </option>
                  <optgroup
                    label={tx(
                      "Медицински значимые аллергии",
                      "Medizinisch relevante Allergien",
                    )}
                  >
                    {CRITICAL_ALLERGY_CATEGORIES.map((category) => (
                      <option key={category} value={category}>
                        {ALLERGY_CATEGORY_META[category].label[uiLang]}
                      </option>
                    ))}
                  </optgroup>
                  <optgroup label={tx("Другие аллергии", "Sonstige Allergien")}>
                    <option value="other">{ALLERGY_CATEGORY_META.other.label[uiLang]}</option>
                  </optgroup>
                </NativeComboboxSelect>
              </Field>
              <Field required label={tx("Аллерген", "Allergen")}>
                <Input
                  required
                  value={editing.draft.label}
                  onChange={(event) =>
                    onChangeDraft((draft) => ({ ...draft, label: event.target.value }))
                  }
                  className={clinicalEntryInputClass}
                  placeholder={tx("Пенициллин", "Penicillin")}
                />
              </Field>
              <Field label={tx("Реакция", "Reaktion")}>
                <Input
                  value={editing.draft.reaction ?? ""}
                  onChange={(event) =>
                    onChangeDraft((draft) => ({
                      ...draft,
                      reaction: blankToNull(event.target.value),
                    }))
                  }
                  className={clinicalEntryInputClass}
                  placeholder={tx("Сыпь, отёк", "Hautausschlag, Schwellung")}
                />
              </Field>
              <Field label={tx("Тяжесть", "Schweregrad")}>
                <AllergySeveritySelect
                  value={editing.draft.severity}
                  lang={uiLang}
                  className={clinicalEntryInputClass}
                  onChange={(severity) =>
                    onChangeDraft((draft) => ({ ...draft, severity }))
                  }
                />
              </Field>
              </>)}
              <Field label={tx("Примечание", "Notiz")}>
                <Input
                  data-testid="allergy-edit-note"
                  value={editing.draft.note ?? ""}
                  onChange={(event) =>
                    onChangeDraft((draft) => ({
                      ...draft,
                      note: blankToNull(event.target.value),
                    }))
                  }
                  className={clinicalEntryInputClass}
                />
              </Field>
              {patientId || editing.draft.proof_document_id ? (
                <Field label={tx("Подтверждающий документ", "Nachweis")}>
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    {editing.draft.proof_document_id ? (
                      <span
                        data-testid="allergy-edit-proof-name"
                        className="inline-flex min-w-0 max-w-full items-center gap-1 rounded-md border border-border/70 bg-background px-2 py-1 text-xs"
                      >
                        <FileCheck aria-hidden="true" className="size-3.5 shrink-0" />
                        <span className="truncate">
                          {editing.draft.proof_document_name || tx("Документ", "Dokument")}
                        </span>
                        <button
                          type="button"
                          aria-label={tx("Убрать", "Entfernen")}
                          title={tx("Убрать", "Entfernen")}
                          className="shrink-0 rounded p-0.5 text-muted-foreground hover:text-foreground"
                          onClick={() =>
                            onChangeDraft((draft) => ({
                              ...draft,
                              proof_document_id: null,
                              proof_document_name: null,
                            }))
                          }
                        >
                          <X className="size-3" />
                        </button>
                      </span>
                    ) : null}
                    {patientId ? (
                      <label
                        className={cn(
                          "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-background px-2.5 text-xs font-medium hover:bg-muted",
                          proofBusy && "pointer-events-none opacity-60",
                        )}
                      >
                        {proofBusy ? (
                          <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                        ) : (
                          <Upload aria-hidden="true" className="size-3.5" />
                        )}
                        {tx("Загрузить", "Hochladen")}
                        <input
                          type="file"
                          data-testid="allergy-edit-proof-input"
                          className="sr-only"
                          accept="application/pdf,image/*"
                          onChange={(event) => {
                            const file = event.target.files?.[0];
                            event.target.value = "";
                            if (file) onUploadProof(file);
                          }}
                        />
                      </label>
                    ) : null}
                  </div>
                </Field>
              ) : null}
            </div>
          ) : null}
        </div>
        <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-9 rounded-lg text-xs"
            onClick={onClose}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="button"
            size="sm"
            className="h-9 rounded-lg text-xs"
            disabled={busy || proofBusy || !editing || editing.draft.label.trim() === ""}
            onClick={onSubmit}
          >
            {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
            {busy ? tx("Сохранение…", "Wird gespeichert…") : tx("Сохранить", "Speichern")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
