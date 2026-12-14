import { useEffect, useRef, useState, type FormEvent } from "react";
import { FileUp, Languages, LoaderCircle, Upload } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { FilePicker } from "@/components/ui/file-picker";
import { Banner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  requestPortalDocumentTranslation,
  uploadPortalDocument,
} from "@/pages/patients/data/portal-api";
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
  initialUploadKind,
  t,
  l,
  onOpenChange,
  onUploaded,
}: {
  open: boolean;
  initialUploadKind: string;
  t: Translations;
  l: (key: string) => string;
  onOpenChange: (open: boolean) => void;
  onUploaded: () => void | Promise<void>;
}) {
  const uploadFileInputRef = useRef<HTMLInputElement>(null);
  const [uploadKind, setUploadKind] = useState(initialUploadKind);
  const [uploadName, setUploadName] = useState("");
  const [uploadFile, setUploadFile] = useState<File | null>(null);
  const [uploadNotes, setUploadNotes] = useState("");
  const [uploadBusy, setUploadBusy] = useState(false);
  const [uploadError, setUploadError] = useState("");

  useEffect(() => {
    if (!open || initialUploadKind !== IDENTITY_UPLOAD_KIND) return;
    const frame = requestAnimationFrame(() => uploadFileInputRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [open, initialUploadKind]);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (uploadBusy) return;
    if (!uploadFile) {
      setUploadError(t.portal_documents_choose_a_file_first);
      return;
    }
    const problem = portalUploadProblem(uploadFile);
    if (problem) {
      setUploadError(l(PORTAL_UPLOAD_PROBLEM_KEYS[problem]));
      return;
    }

    setUploadBusy(true);
    setUploadError("");

    try {
      const formData = new FormData();
      formData.set("file", uploadFile);
      formData.set("upload_kind", uploadKind);
      if (uploadName.trim()) {
        formData.set("auto_name", uploadName.trim());
      }
      if (uploadNotes.trim()) {
        formData.set("notes", uploadNotes.trim());
      }

      await uploadPortalDocument(formData);
      if (uploadFileInputRef.current) uploadFileInputRef.current.value = "";
      setUploadBusy(false);
      void onUploaded();
    } catch (err) {
      setUploadError(
        err instanceof Error ? err.message : t.portal_documents_failed_to_upload_document,
      );
      setUploadBusy(false);
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (uploadBusy) return;
        onOpenChange(nextOpen);
      }}
    >
      <AdminDialogScaffold
        icon={FileUp}
        title={t.portal_documents_upload_documents}
        description={
          t.portal_documents_send_files_to_the_care_team_payment_proofs_stay_internal_and_can
        }
        bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
        onSubmit={(event) => void handleSubmit(event)}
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
              onChange={(event) => setUploadKind(event.target.value)}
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
              onChange={(event) => setUploadName(event.target.value)}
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
              setUploadFile(file);
              setUploadError(problem ? l(PORTAL_UPLOAD_PROBLEM_KEYS[problem]) : "");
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
            onChange={(event) => setUploadNotes(event.target.value)}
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
  defaultLanguage,
  t,
  l,
  onClose,
  onSubmitted,
}: {
  translationDocument: PortalDocumentItem;
  defaultLanguage: string;
  t: Translations;
  l: (key: string) => string;
  onClose: () => void;
  onSubmitted: () => void;
}) {
  const [translationLanguage, setTranslationLanguage] = useState(defaultLanguage);
  const [translationNote, setTranslationNote] = useState("");
  const [translationBusy, setTranslationBusy] = useState(false);
  const [translationError, setTranslationError] = useState("");

  async function handleSubmit() {
    if (translationBusy) return;
    setTranslationBusy(true);
    setTranslationError("");

    const trimmedNote = translationNote.trim();
    const translationPayload = {
      requested_language: translationLanguage,
      note: trimmedNote || undefined,
    };

    try {
      await requestPortalDocumentTranslation(translationDocument.id, translationPayload);
      clearApiCache("/me/translation-requests");
      setTranslationBusy(false);
      onSubmitted();
    } catch (err) {
      setTranslationError(
        err instanceof Error ? err.message : t.portal_documents_failed_to_request_translation,
      );
      setTranslationBusy(false);
    }
  }

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !translationBusy) onClose();
      }}
    >
      <AdminDialogScaffold
        icon={Languages}
        title={t.portal_documents_request_translation}
        description={
          <span className="[overflow-wrap:anywhere]">
            {translationDocument.auto_name ?? t.portal_documents_select_document}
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
              onClick={() => void handleSubmit()}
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
            onChange={(event) => setTranslationLanguage(event.target.value)}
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
            onChange={(event) => setTranslationNote(event.target.value)}
            placeholder={t.portal_documents_optional_context_for_the_care_team}
            className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
          />
        </Field>
        {translationError ? <Banner tone="error">{translationError}</Banner> : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}
