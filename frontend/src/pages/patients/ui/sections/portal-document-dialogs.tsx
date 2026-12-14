import type { FormEvent, RefObject } from "react";
import { FileUp, Languages, LoaderCircle, Upload } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { FilePicker } from "@/components/ui/file-picker";
import { Banner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { PortalDocumentItem } from "@/pages/patients/model/portal-shared";

import { IDENTITY_UPLOAD_KIND } from "../../model/portal-documents-model";
import {
  PORTAL_TRANSLATION_LANGUAGE_KEYS,
  PORTAL_TRANSLATION_LANGUAGES,
} from "../../model/portal-translation-languages";
import {
  PORTAL_UPLOAD_ACCEPT,
  PORTAL_UPLOAD_PROBLEM_KEYS,
  portalUploadProblem,
} from "../../model/portal-upload-types";

export function PortalDocumentUploadDialog({
  open,
  uploadBusy,
  uploadKind,
  uploadName,
  uploadFile,
  uploadNotes,
  uploadError,
  uploadFileInputRef,
  t,
  l,
  onOpenChange,
  onKindChange,
  onNameChange,
  onFileSelect,
  onNotesChange,
  onSubmit,
}: {
  open: boolean;
  uploadBusy: boolean;
  uploadKind: string;
  uploadName: string;
  uploadFile: File | null;
  uploadNotes: string;
  uploadError: string;
  uploadFileInputRef: RefObject<HTMLInputElement | null>;
  t: Translations;
  l: (key: string) => string;
  onOpenChange: (open: boolean) => void;
  onKindChange: (kind: string) => void;
  onNameChange: (name: string) => void;
  onFileSelect: (file: File | null, error: string) => void;
  onNotesChange: (notes: string) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={FileUp}
        title={t.portal_documents_upload_documents}
        description={
          t.portal_documents_send_files_to_the_care_team_payment_proofs_stay_internal_and_can
        }
        bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
        onSubmit={(event) => void onSubmit(event)}
        footer={
          <div className="flex justify-end px-4 py-3">
            <Button
              type="submit"
              className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
              disabled={uploadBusy}
            >
              {uploadBusy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <Upload className="size-4" />
              )}
              {t.portal_documents_send_upload}
            </Button>
          </div>
        }
      >
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={t.portal_documents_category} htmlFor="portal-document-upload-kind">
            <NativeComboboxSelect
              id="portal-document-upload-kind"
              value={uploadKind}
              onChange={(event) => onKindChange(event.target.value)}
              className={cn(
                selectClass,
                "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            >
              <option value="general">{t.portal_documents_general}</option>
              <option value="correspondence">{t.portal_documents_correspondence}</option>
              <option value="analyses">{t.portal_documents_analyses}</option>
              <option value="conclusions">{t.portal_documents_conclusions}</option>
              <option value="invoices">{t.portal_documents_invoices}</option>
              <option value="translations">{t.portal_documents_translations}</option>
              <option value="insurance_document">{t.portal_documents_insurance_document}</option>
              <option value={IDENTITY_UPLOAD_KIND}>{t.portal_documents_identity_document}</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={t.portal_documents_title} htmlFor="portal-document-upload-title">
            <input
              id="portal-document-upload-title"
              value={uploadName}
              onChange={(event) => onNameChange(event.target.value)}
              placeholder={t.portal_documents_optional_title}
              className={cn(
                inputClass,
                "min-h-11 w-full border border-input px-3 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            />
          </Field>
        </div>
        <Field label={t.portal_documents_file} htmlFor="portal-document-upload-file">
          <FilePicker
            ref={uploadFileInputRef}
            id="portal-document-upload-file"
            selected={uploadFile}
            accept={PORTAL_UPLOAD_ACCEPT}
            onChange={(event) => {
              const file = event.target.files?.[0] ?? null;
              const problem = file ? portalUploadProblem(file) : null;
              onFileSelect(file, problem ? l(PORTAL_UPLOAD_PROBLEM_KEYS[problem]) : "");
            }}
          />
          <span className="font-sans text-xs font-normal text-muted-foreground">
            {l("portal_upload_types_hint")}
          </span>
        </Field>
        <Field label={t.portal_documents_note} htmlFor="portal-document-upload-note">
          <textarea
            id="portal-document-upload-note"
            value={uploadNotes}
            onChange={(event) => onNotesChange(event.target.value)}
            placeholder={t.portal_documents_optional_context_for_the_care_team}
            className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
          />
        </Field>
        {uploadError ? <Banner tone="error">{uploadError}</Banner> : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}

export function PortalDocumentTranslationDialog({
  translationDocument,
  translationLanguage,
  translationNote,
  translationBusy,
  translationError,
  t,
  l,
  onClose,
  onLanguageChange,
  onNoteChange,
  onSubmit,
}: {
  translationDocument: PortalDocumentItem | null;
  translationLanguage: string;
  translationNote: string;
  translationBusy: boolean;
  translationError: string;
  t: Translations;
  l: (key: string) => string;
  onClose: () => void;
  onLanguageChange: (language: string) => void;
  onNoteChange: (note: string) => void;
  onSubmit: () => void;
}) {
  return (
    <Dialog
      open={Boolean(translationDocument)}
      onOpenChange={(open) => {
        if (!open && !translationBusy) onClose();
      }}
    >
      <AdminDialogScaffold
        icon={Languages}
        title={t.portal_documents_request_translation}
        description={
          <span className="[overflow-wrap:anywhere]">
            {translationDocument?.auto_name ?? t.portal_documents_select_document}
          </span>
        }
        maxWidthClassName="sm:max-w-lg"
        bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
        footer={
          <div className="flex flex-col-reverse gap-2 px-4 py-3 sm:flex-row sm:flex-wrap sm:justify-end">
            <Button
              type="button"
              variant="outline"
              className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
              disabled={translationBusy}
              onClick={onClose}
            >
              {t.portal_documents_cancel}
            </Button>
            <Button
              type="button"
              className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
              disabled={translationBusy}
              onClick={onSubmit}
            >
              {translationBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {t.portal_documents_send_request}
            </Button>
          </div>
        }
      >
        <Field label={t.portal_documents_target_language} htmlFor="portal-translation-language">
          <NativeComboboxSelect
            id="portal-translation-language"
            value={translationLanguage}
            onChange={(event) => onLanguageChange(event.target.value)}
            className={cn(
              selectClass,
              "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
            )}
          >
            {PORTAL_TRANSLATION_LANGUAGES.map((language) => (
              <option key={language} value={language}>
                {l(PORTAL_TRANSLATION_LANGUAGE_KEYS[language])}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field label={t.portal_documents_note} htmlFor="portal-translation-note">
          <textarea
            id="portal-translation-note"
            value={translationNote}
            onChange={(event) => onNoteChange(event.target.value)}
            placeholder={t.portal_documents_optional_context_for_the_care_team}
            className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
          />
        </Field>
        {translationError ? <Banner tone="error">{translationError}</Banner> : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}
