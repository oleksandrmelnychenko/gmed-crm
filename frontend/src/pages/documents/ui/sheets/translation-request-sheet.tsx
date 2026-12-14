import type { Dispatch, FormEvent, SetStateAction } from "react";
import { Languages } from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import type { Lang } from "@/lib/i18n";
import {
  documentSelectClassName as selectClassName,
  documentTextareaClassName as textareaClassName,
} from "../../appearance/document-tones";
import {
  TRANSLATION_LANGUAGE_OPTIONS,
  formatLanguageLabel,
  type DocumentsPageTranslations,
} from "../../model/document-page-helpers";
import { Banner, Field } from "../shared/document-page-primitives";

export type TranslationRequestFormState = {
  requestedLanguage: string;
  note: string;
};

export type TranslationRequestSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  translationForm: TranslationRequestFormState;
  setTranslationForm: Dispatch<SetStateAction<TranslationRequestFormState>>;
  translationBusy: boolean;
  translationError: string;
  lang: Lang;
  t: DocumentsPageTranslations;
};

export function TranslationRequestSheet({
  open,
  onOpenChange,
  onSubmit,
  translationForm,
  setTranslationForm,
  translationBusy,
  translationError,
  lang,
  t,
}: TranslationRequestSheetProps) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[560px]">
        <form
          onSubmit={onSubmit}
          className="flex flex-1 min-h-0 flex-col"
        >
          <AdminSheetScaffold
            icon={Languages}
            title={t.documents_request_translation}
            description={t.documents_translation_requests}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.documents_request_translation}
                submittingLabel={t.documents_request_translation}
                submitting={translationBusy}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            {translationError ? <Banner tone="error">{translationError}</Banner> : null}
            <section className="space-y-4 rounded-lg border border-border bg-card p-4">
              <Field label={t.patients_languages} required>
                <NativeComboboxSelect
                  value={translationForm.requestedLanguage}
                  onChange={(event) =>
                    setTranslationForm((current) => ({
                      ...current,
                      requestedLanguage: event.target.value,
                    }))
                  }
                  className={selectClassName}
                >
                  {TRANSLATION_LANGUAGE_OPTIONS.map((language) => (
                    <option key={language} value={language}>
                      {formatLanguageLabel(language, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.patients_notes}>
                <textarea
                  value={translationForm.note}
                  onChange={(event) =>
                    setTranslationForm((current) => ({
                      ...current,
                      note: event.target.value,
                    }))
                  }
                  className={textareaClassName}
                  placeholder={t.documents_translation_note_placeholder}
                />
              </Field>
            </section>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default TranslationRequestSheet;
