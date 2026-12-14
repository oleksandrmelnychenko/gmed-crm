import { useState, type FormEvent } from "react";
import { BookPlus } from "lucide-react";

import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import {
  Banner,
  Field,
  checkboxClass,
  inputClass,
  selectClass,
} from "@/components/ui-shell";

import { runWithErrorHandling } from "../model/async-runner";
import {
  TRANSLATION_GLOSSARY_KINDS,
  TRANSLATION_GLOSSARY_LANGUAGES,
  createTranslationGlossaryEntry,
  entryKindRequiresTargetLanguage,
  localizeTranslationGlossaryError,
  normalizeGlossaryLanguage,
  translationGlossaryKindHint,
  translationGlossaryKindLabel,
  translationGlossaryLanguageLabel,
  validateTranslationGlossaryForm,
  type TranslationGlossaryEntry,
  type TranslationGlossaryEntryKind,
  type TranslationGlossaryLanguage,
} from "../data/translation-glossary-api";

export type QuickGlossaryEntryDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  lang: string;
  defaultSourceLanguage?: string | null;
  defaultTargetLanguage?: string | null;
  defaultSourceText?: string;
  defaultTargetText?: string;
  onCreated?: (entry: TranslationGlossaryEntry) => void;
};

function quickGlossaryCopy(lang: string) {
  if (lang === "de") {
    return {
      title: "Korrektur ins Glossar speichern",
      description:
        "Speichern Sie einen Fachbegriff, eine Abkürzung oder eine Phrase — alle neuen automatischen Übersetzungen berücksichtigen diese Regel sofort.",
      sectionRule: "Glossarregel",
      entryKind: "Regeltyp",
      sourceLanguage: "Ausgangssprache",
      targetLanguage: "Zielsprache",
      sourceText: "Originaltext (z. B. deutsch)",
      sourcePlaceholder: "z. B. Z.n. oder Arztbrief",
      targetText: "Geprüfte Übersetzung / Ersetzung",
      targetPlaceholder: "z. B. Zustand nach oder Выписка",
      caseSensitive: "Groß-/Kleinschreibung beachten",
      notes: "Notiz (optional)",
      notesPlaceholder: "Kontext oder Hinweis für das Team",
      cancel: "Abbrechen",
      save: "Im Glossar speichern",
      saving: "Speichern…",
      savedToast:
        "Im Glossar gespeichert – künftige Übersetzungen berücksichtigen diese Korrektur.",
      close: "Schließen",
    };
  }
  return {
    title: "Сохранить правку в словарь",
    description:
      "Добавьте медицинский термин, аббревиатуру или фразу — все следующие автопереводы документов и портала сразу учтут это правило.",
    sectionRule: "Правило словаря",
    entryKind: "Тип правила",
    sourceLanguage: "Исходный язык",
    targetLanguage: "Целевой язык",
    sourceText: "Исходный текст (например, немецкий)",
    sourcePlaceholder: "Например: Z.n. или Arztbrief",
    targetText: "Проверенный перевод / замена",
    targetPlaceholder: "Например: Состояние после или Выписка",
    caseSensitive: "Учитывать регистр",
    notes: "Комментарий (необязательно)",
    notesPlaceholder: "Контекст или пояснение для команды",
    cancel: "Отмена",
    save: "Сохранить в словарь",
    saving: "Сохранение…",
    savedToast: "Сохранено в словарь — следующие переводы учтут эту правку.",
    close: "Закрыть",
  };
}

function QuickGlossaryEntryDialogBody(props: {
  lang: string;
  defaultSourceLanguage?: string | null;
  defaultTargetLanguage?: string | null;
  defaultSourceText?: string;
  defaultTargetText?: string;
  onClose: () => void;
  onCreated?: (entry: TranslationGlossaryEntry) => void;
}) {
  const {
    lang,
    defaultSourceLanguage,
    defaultTargetLanguage,
    onClose,
    onCreated,
  } = props;
  const defaultSourceText = props.defaultSourceText ?? "";
  const defaultTargetText = props.defaultTargetText ?? "";
  const copy = quickGlossaryCopy(lang);
  const [entryKind, setEntryKind] = useState<TranslationGlossaryEntryKind>("term");
  const [sourceLanguage, setSourceLanguage] =
    useState<TranslationGlossaryLanguage>(() =>
      normalizeGlossaryLanguage(defaultSourceLanguage, "de"),
    );
  const [targetLanguage, setTargetLanguage] = useState<
    TranslationGlossaryLanguage | ""
  >(() =>
    defaultTargetLanguage
      ? normalizeGlossaryLanguage(defaultTargetLanguage, "ru")
      : "ru",
  );
  const [sourceText, setSourceText] = useState(defaultSourceText);
  const [targetText, setTargetText] = useState(defaultTargetText);
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [notes, setNotes] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const requiresTargetLanguage = entryKindRequiresTargetLanguage(entryKind);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const validationError = validateTranslationGlossaryForm(
      {
        entry_kind: entryKind,
        source_language: sourceLanguage,
        target_language: targetLanguage,
        source_text: sourceText,
        target_text: targetText,
        notes,
      },
      lang,
    );
    if (validationError) {
      setError(validationError);
      return;
    }

    setBusy(true);
    setError("");
    await runWithErrorHandling(
      async () => {
        const created = await createTranslationGlossaryEntry({
          entry_kind: entryKind,
          source_language: sourceLanguage,
          target_language: targetLanguage || null,
          source_text: sourceText.trim(),
          target_text: targetText.trim(),
          case_sensitive: caseSensitive,
          is_active: true,
          notes: notes.trim() || null,
        });
        toast.success(copy.savedToast);
        onCreated?.(created);
        onClose();
      },
      (caught) => {
        setError(localizeTranslationGlossaryError(caught, lang));
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <AdminDialogScaffold
      title={copy.title}
      icon={BookPlus}
      description={copy.description}
      maxWidthClassName="sm:max-w-[560px]"
      onSubmit={(event) => void handleSubmit(event)}
      noValidate
      testId="quick-glossary-entry-dialog"
      closeLabel={copy.close}
      footer={
        <SheetFormFooter
          cancelLabel={copy.cancel}
          submitLabel={copy.save}
          submittingLabel={copy.saving}
          submitting={busy}
          onCancel={onClose}
        />
      }
    >
      {error ? <Banner tone="error">{error}</Banner> : null}
      <AdminFormSection icon={BookPlus} title={copy.sectionRule}>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field
            label={copy.entryKind}
            htmlFor="quick-glossary-kind"
            className="sm:col-span-2"
          >
            <NativeComboboxSelect
              id="quick-glossary-kind"
              className={selectClass}
              value={entryKind}
              disabled={busy}
              onChange={(event) => {
                const nextKind = event.target.value as TranslationGlossaryEntryKind;
                setEntryKind(nextKind);
                if (entryKindRequiresTargetLanguage(nextKind) && !targetLanguage) {
                  setTargetLanguage(
                    normalizeGlossaryLanguage(defaultTargetLanguage, "ru"),
                  );
                }
              }}
            >
              {TRANSLATION_GLOSSARY_KINDS.map((kind) => (
                <option key={kind} value={kind}>
                  {translationGlossaryKindLabel(kind, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <p className="mt-1 text-xs text-muted-foreground">
              {translationGlossaryKindHint(entryKind, lang)}
            </p>
          </Field>

          <Field label={copy.sourceLanguage} htmlFor="quick-glossary-source-lang">
            <NativeComboboxSelect
              id="quick-glossary-source-lang"
              className={selectClass}
              value={sourceLanguage}
              disabled={busy}
              onChange={(event) =>
                setSourceLanguage(
                  event.target.value as TranslationGlossaryLanguage,
                )
              }
            >
              {TRANSLATION_GLOSSARY_LANGUAGES.map((code) => (
                <option key={code} value={code}>
                  {translationGlossaryLanguageLabel(code, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>

          <Field label={copy.targetLanguage} htmlFor="quick-glossary-target-lang">
            <NativeComboboxSelect
              id="quick-glossary-target-lang"
              className={selectClass}
              value={targetLanguage}
              disabled={busy}
              onChange={(event) =>
                setTargetLanguage(
                  event.target.value as TranslationGlossaryLanguage | "",
                )
              }
            >
              {!requiresTargetLanguage ? (
                <option value="">
                  {translationGlossaryLanguageLabel(null, lang)}
                </option>
              ) : null}
              {TRANSLATION_GLOSSARY_LANGUAGES.map((code) => (
                <option key={code} value={code}>
                  {translationGlossaryLanguageLabel(code, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>

          <Field
            label={copy.sourceText}
            htmlFor="quick-glossary-source-text"
            className="sm:col-span-2"
          >
            <Input
              id="quick-glossary-source-text"
              className={inputClass}
              value={sourceText}
              disabled={busy}
              maxLength={256}
              placeholder={copy.sourcePlaceholder}
              onChange={(event) => setSourceText(event.target.value)}
            />
          </Field>

          <Field
            label={copy.targetText}
            htmlFor="quick-glossary-target-text"
            className="sm:col-span-2"
          >
            <Input
              id="quick-glossary-target-text"
              className={inputClass}
              value={targetText}
              disabled={busy}
              maxLength={512}
              placeholder={copy.targetPlaceholder}
              onChange={(event) => setTargetText(event.target.value)}
            />
          </Field>

          <Field
            label={copy.notes}
            htmlFor="quick-glossary-notes"
            className="sm:col-span-2"
          >
            <Input
              id="quick-glossary-notes"
              className={inputClass}
              value={notes}
              disabled={busy}
              maxLength={500}
              placeholder={copy.notesPlaceholder}
              onChange={(event) => setNotes(event.target.value)}
            />
          </Field>
        </div>

        <label className="flex cursor-pointer items-center gap-2 pt-1 text-xs text-foreground select-none">
          <input
            type="checkbox"
            className={checkboxClass}
            checked={caseSensitive}
            disabled={busy}
            onChange={(event) => setCaseSensitive(event.target.checked)}
          />
          <span>{copy.caseSensitive}</span>
        </label>
      </AdminFormSection>
    </AdminDialogScaffold>
  );
}

export function QuickGlossaryEntryDialog({
  open,
  onOpenChange,
  lang,
  defaultSourceLanguage,
  defaultTargetLanguage,
  defaultSourceText,
  defaultTargetText,
  onCreated,
}: QuickGlossaryEntryDialogProps) {
  if (!open) return null;
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <QuickGlossaryEntryDialogBody
        key={`${defaultSourceLanguage ?? "de"}:${defaultTargetLanguage ?? "ru"}:${defaultSourceText ?? ""}:${defaultTargetText ?? ""}`}
        lang={lang}
        defaultSourceLanguage={defaultSourceLanguage}
        defaultTargetLanguage={defaultTargetLanguage}
        defaultSourceText={defaultSourceText}
        defaultTargetText={defaultTargetText}
        onClose={() => onOpenChange(false)}
        onCreated={onCreated}
      />
    </Dialog>
  );
}
