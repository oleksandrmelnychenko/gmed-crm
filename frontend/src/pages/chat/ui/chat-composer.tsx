import type { FormEvent, RefObject } from "react";
import { Clock3, LoaderCircle, Paperclip, Send, Shield, X } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { CHAT_ATTACHMENT_ACCEPT, type PendingChatAttachment } from "../model/attachments";
import {
  CHAT_TIMER_OPTIONS,
  formatMessageTimerLabel,
  formatSharedPatient,
  type ChatAttachmentUploadProgress,
} from "../model/chat-page-state";
import type { ChatSharedPatient } from "../model/types";
import { PendingAttachment } from "./chat-attachment";

export function ChatComposer({
  t,
  lang,
  activePeer,
  fileInputRef,
  composerRef,
  composerNeedsSafeArea,
  input,
  onInputChange,
  sending,
  pendingFiles,
  attachmentUpload,
  secureStatus,
  onClearSecureStatus,
  messageTimerSeconds,
  messageTimerLabel,
  onMessageTimerChange,
  hasMultipleSharedPatients,
  activeSharedPatients,
  selectedPatientId,
  needsPatientSelection,
  onSelectPatient,
  onAddPendingFiles,
  onRemovePendingFile,
  onSubmit,
}: {
  t: Translations;
  lang: Lang;
  activePeer: string;
  fileInputRef: RefObject<HTMLInputElement | null>;
  composerRef: RefObject<HTMLTextAreaElement | null>;
  composerNeedsSafeArea: boolean;
  input: string;
  onInputChange: (value: string) => void;
  sending: boolean;
  pendingFiles: PendingChatAttachment[];
  attachmentUpload: ChatAttachmentUploadProgress | null;
  secureStatus: string | null;
  onClearSecureStatus: () => void;
  messageTimerSeconds: number;
  messageTimerLabel: string;
  onMessageTimerChange: (seconds: number) => void;
  hasMultipleSharedPatients: boolean;
  activeSharedPatients: ChatSharedPatient[];
  selectedPatientId: string;
  needsPatientSelection: boolean;
  onSelectPatient: (patientId: string) => void;
  onAddPendingFiles: (files: File[]) => void;
  onRemovePendingFile: (fileId: string) => void;
  onSubmit: (event: FormEvent) => void;
}) {
  return (
    <>
      {secureStatus && (
        <div className="flex shrink-0 items-center gap-2 border-t bg-muted/30 px-3 py-2 text-xs text-muted-foreground sm:px-5 sm:text-[11px]">
          <Shield className="size-3.5 shrink-0" />
          <span className="min-w-0 flex-1">{secureStatus}</span>
          <button
            type="button"
            className="flex size-11 shrink-0 items-center justify-center rounded-md hover:bg-muted"
            onClick={onClearSecureStatus}
            aria-label={t.common_close}
            title={t.common_close}
          >
            <X className="size-3.5" />
          </button>
        </div>
      )}

      {pendingFiles.length > 0 ? (
        <div
          data-testid="chat-attachment-queue"
          className="shrink-0 border-t bg-muted/30 px-3 py-2 sm:px-5"
        >
          {attachmentUpload?.peerId === activePeer ? (
            <p role="status" className="mb-2 flex items-center gap-2 text-xs text-muted-foreground">
              <LoaderCircle className="size-3.5 shrink-0 animate-spin" />
              {t.chat_attachments_uploading
                .replace("{index}", String(attachmentUpload.index))
                .replace("{total}", String(attachmentUpload.total))
                .replace("{name}", attachmentUpload.name)}
            </p>
          ) : null}
          <div
            role="list"
            aria-label={t.chat_attachments_queue}
            className="grid max-h-40 gap-2 overflow-y-auto overscroll-y-contain sm:grid-cols-2"
          >
            {pendingFiles.map((entry) => (
              <div role="listitem" key={entry.id}>
                <PendingAttachment
                  file={entry.file}
                  busy={sending}
                  onRemove={() => onRemovePendingFile(entry.id)}
                />
              </div>
            ))}
          </div>
          <p className="mt-1 text-[10px] text-muted-foreground">{t.chat_attachments_limit}</p>
        </div>
      ) : null}

      {hasMultipleSharedPatients ? (
        <div
          data-testid="chat-patient-selector"
          className="flex shrink-0 flex-wrap items-center gap-2 border-t bg-muted/20 px-3 py-1.5 text-xs sm:px-5"
        >
          <label
            htmlFor="chat-patient-context-select"
            className="shrink-0 font-medium text-muted-foreground"
          >
            {lang === "de" ? "Patient:" : "Пациент:"}
          </label>
          <NativeComboboxSelect
            id="chat-patient-context-select"
            value={selectedPatientId}
            onChange={(event) => onSelectPatient(event.target.value)}
            disabled={sending}
            aria-label={
              lang === "de" ? "Patient für diese Nachricht" : "Пациент для этого сообщения"
            }
            className="h-11 min-w-[180px] max-w-xs flex-1 rounded-lg border border-input bg-card px-2.5 text-base md:h-8 md:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
          >
            <option value="">{lang === "de" ? "Patient auswählen…" : "Выберите пациента…"}</option>
            {activeSharedPatients.map((patient) => (
              <option key={patient.id} value={patient.id}>
                {formatSharedPatient(patient)}
              </option>
            ))}
          </NativeComboboxSelect>
          {needsPatientSelection ? (
            <span className="text-[11px] text-amber-700 dark:text-amber-300">
              {lang === "de" ? "Bitte vor dem Senden wählen" : "Выберите перед отправкой"}
            </span>
          ) : null}
        </div>
      ) : null}

      <form
        onSubmit={onSubmit}
        onPaste={(event) => {
          const files = Array.from(event.clipboardData.files);
          if (files.length) {
            event.preventDefault();
            onAddPendingFiles(files);
          }
        }}
        className={cn(
          "flex shrink-0 flex-wrap items-end gap-1 border-t bg-card px-2 pt-2 sm:gap-2 sm:px-3 sm:pt-2",
          composerNeedsSafeArea
            ? "pb-[max(0.5rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]"
            : "pb-2",
        )}
      >
        <input
          ref={fileInputRef}
          type="file"
          accept={CHAT_ATTACHMENT_ACCEPT}
          className="sr-only"
          multiple
          onChange={(event) => {
            onAddPendingFiles(Array.from(event.target.files ?? []));
            event.target.value = "";
          }}
        />
        <button
          type="button"
          onClick={() => fileInputRef.current?.click()}
          disabled={sending}
          title={t.chat_attachment_add}
          aria-label={t.chat_attachment_add}
          className="flex size-11 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Paperclip className="size-[18px]" />
        </button>
        <label
          className={cn(
            "relative flex size-11 shrink-0 cursor-pointer items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-within:ring-2 focus-within:ring-ring",
            messageTimerSeconds > 0 && "text-foreground",
          )}
          title={`${t.chat_message_timer}: ${messageTimerLabel}`}
        >
          <Clock3 className="size-[18px]" />
          {messageTimerSeconds > 0 ? (
            <span className="absolute right-1 top-1 size-1.5 rounded-full bg-[var(--dot,var(--heading-marker))]" />
          ) : null}
          {/* eslint-disable-next-line no-restricted-syntax -- Intentional native <select> overlay for mobile OS wheel picker without searchable combobox keyboard hijack */}
          <select
            value={messageTimerSeconds}
            onChange={(event) => onMessageTimerChange(Number(event.target.value))}
            className="absolute inset-0 size-full cursor-pointer text-base opacity-0"
            aria-label={t.chat_message_timer}
            disabled={sending}
          >
            {CHAT_TIMER_OPTIONS.map((seconds) => (
              <option key={seconds} value={seconds}>
                {formatMessageTimerLabel(seconds, t)}
              </option>
            ))}
          </select>
        </label>
        <textarea
          ref={composerRef}
          disabled={sending && pendingFiles.length > 0}
          value={input}
          onChange={(e) => onInputChange(e.target.value)}
          onKeyDown={(event) => {
            const isCoarsePointer = Boolean(window.matchMedia?.("(pointer: coarse)").matches);
            if (
              !isCoarsePointer &&
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              event.currentTarget.form?.requestSubmit();
            }
          }}
          placeholder={t.chat_type_message}
          autoComplete="off"
          rows={1}
          maxLength={10_000}
          aria-label={t.chat_type_message}
          aria-describedby="chat-composer-keyboard-hint"
          className="min-h-11 max-h-28 min-w-0 flex-1 resize-none rounded-xl border border-input bg-transparent px-2.5 py-2.5 text-base leading-5 outline-none placeholder:truncate placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 sm:px-3 md:min-h-10 md:py-2 md:text-sm pointer-coarse:min-h-11 pointer-coarse:py-2.5 pointer-coarse:text-base"
        />
        <button
          type="submit"
          disabled={sending || needsPatientSelection || (!input.trim() && !pendingFiles.length)}
          aria-label={t.chat_send}
          title={t.chat_send}
          className="flex size-11 shrink-0 items-center justify-center rounded-lg bg-primary text-primary-foreground transition-colors hover:bg-primary/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:cursor-not-allowed disabled:opacity-50 sm:size-10 pointer-coarse:size-11"
        >
          {sending ? <LoaderCircle className="size-4 animate-spin" /> : <Send className="size-4" />}
        </button>
        <p
          id="chat-composer-keyboard-hint"
          className="hidden basis-full pr-1 text-right text-[10px] text-muted-foreground sm:block pointer-coarse:hidden [@media(max-height:520px)]:hidden"
        >
          {t.chat_composer_keyboard_hint}
        </p>
      </form>
    </>
  );
}
