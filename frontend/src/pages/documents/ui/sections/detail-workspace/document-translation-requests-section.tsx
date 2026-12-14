import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { BookPlus, ChevronDown, FileText, Languages, MoreHorizontal } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { LANGUAGE_OPTIONS } from "@/components/ui/language-multi-select";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  documentSelectClassName,
  documentTextareaClassName,
  translationRequestChevronTone,
} from "../../../appearance/document-tones";
import { translationStatusBadge } from "../../../appearance/status-appearance";
import { isTranslationAssigneeRole } from "../../../model/document-model";
import {
  formatLanguageLabel,
  formatRoleLabel,
  formatTranslationStatusLabel,
  useDocumentPageLanguageHelpers,
  type DocumentsLocalizer,
  type DocumentsPageTranslations,
  type TranslationUpdateOptions,
} from "../../../model/document-page-helpers";
import { translationWorkspaceDraftFromRequest } from "../../../model/translation-workspace";
import type {
  DocumentItem,
  DocumentTextExtraction,
  MachineTranslationCapability,
  StaffOption,
  TranslationRequest,
  TranslationWorkspaceDraft,
} from "../../../model/types";
import { Banner, Field, SectionCard } from "../../shared/document-page-primitives";

export type DocumentTranslationRequestsSectionProps = {
  detail: DocumentItem;
  textExtraction: DocumentTextExtraction | null;
  translationRequests: TranslationRequest[];
  translationDrafts: Record<string, TranslationWorkspaceDraft>;
  translationBusy: boolean;
  translationError: string;
  machineTranslationCapability: MachineTranslationCapability | null;
  canRequestTranslation: boolean;
  canUpdateTranslation: boolean;
  canManageGlossary: boolean;
  userId: string | undefined;
  userRole: string | undefined;
  staff: StaffOption[];
  onOpenDocument: (id: string) => void;
  onOpenTranslationRequest: () => void;
  onUpdateTranslationRequest: (
    requestId: string,
    status: string,
    patch?: Partial<TranslationWorkspaceDraft>,
    successMessage?: string,
    options?: TranslationUpdateOptions,
  ) => Promise<void>;
  onUpdateTranslationDraft: (
    requestId: string,
    patch: Partial<TranslationWorkspaceDraft>,
  ) => void;
  onUseExtractedTextForTranslation: (requestId: string) => void;
  onMachineTranslationDraft: (requestId: string) => void;
  onOpenQuickGlossary: (context: {
    sourceLanguage: string | null;
    targetLanguage: string | null;
  }) => void;
  onSaveTranslationWorkspace: (requestId: string) => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
};

export function DocumentTranslationRequestsSection({
  detail,
  textExtraction,
  translationRequests,
  translationDrafts,
  translationBusy,
  translationError,
  machineTranslationCapability,
  canRequestTranslation,
  canUpdateTranslation,
  canManageGlossary,
  userId,
  userRole,
  staff,
  onOpenDocument,
  onOpenTranslationRequest,
  onUpdateTranslationRequest,
  onUpdateTranslationDraft,
  onUseExtractedTextForTranslation,
  onMachineTranslationDraft,
  onOpenQuickGlossary,
  onSaveTranslationWorkspace,
  lang,
  t,
  l,
}: DocumentTranslationRequestsSectionProps) {
  const { formatDateTime } = useDocumentPageLanguageHelpers();
  const [translationActionMenuOpen, setTranslationActionMenuOpen] = useState<
    string | null
  >(null);
  const [translationActionMenuPosition, setTranslationActionMenuPosition] =
    useState<{ left: number; top: number } | null>(null);

  useEffect(() => {
    if (!translationActionMenuOpen) return;

    function handlePointer(event: MouseEvent) {
      const target = event.target as HTMLElement | null;
      if (!target?.closest("[data-translation-action-menu]")) {
        setTranslationActionMenuOpen(null);
        setTranslationActionMenuPosition(null);
      }
    }

    function handleKey(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setTranslationActionMenuOpen(null);
        setTranslationActionMenuPosition(null);
      }
    }

    function closeActionMenu() {
      setTranslationActionMenuOpen(null);
      setTranslationActionMenuPosition(null);
    }

    window.addEventListener("mousedown", handlePointer);
    window.addEventListener("keydown", handleKey);
    window.addEventListener("resize", closeActionMenu);
    window.addEventListener("scroll", closeActionMenu, true);
    return () => {
      window.removeEventListener("mousedown", handlePointer);
      window.removeEventListener("keydown", handleKey);
      window.removeEventListener("resize", closeActionMenu);
      window.removeEventListener("scroll", closeActionMenu, true);
    };
  }, [translationActionMenuOpen]);

  return (
    <SectionCard
      icon={Languages}
      title={t.documents_translation_requests}
      accessory={
        <div className="flex flex-wrap items-center justify-end gap-2">
          <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
            <span className="font-semibold tabular-nums text-foreground">
              {translationRequests.length}
            </span>
            {l("documents_translation_requests_total")}
          </span>
          <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
            <span className="font-semibold tabular-nums text-amber-700">
              {translationRequests.filter((request) => request.status === "pending").length}
            </span>
            {formatTranslationStatusLabel("requested", t)}
          </span>
          <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
            <span className="font-semibold tabular-nums text-sky-700">
              {translationRequests.filter((request) => request.status === "in_progress").length}
            </span>
            {formatTranslationStatusLabel("in_progress", t)}
          </span>
          <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
            <span className="font-semibold tabular-nums text-emerald-700">
              {translationRequests.filter((request) => request.status === "completed").length}
            </span>
            {formatTranslationStatusLabel("completed", t)}
          </span>
          {canRequestTranslation && detail?.has_stored_file ? (
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-lg"
              onClick={onOpenTranslationRequest}
            >
              <FileText className="size-3.5" />
              {t.documents_request_translation}
            </Button>
          ) : null}
        </div>
      }
    >
      {translationError ? <Banner tone="error">{translationError}</Banner> : null}
      {translationRequests.length === 0 ? (
        <div className="flex items-center gap-3 rounded-lg px-3 py-4 text-sm text-muted-foreground">
          <span className="size-2.5 shrink-0 rounded-full bg-muted-foreground/35" />
          <span>{t.documents_no_translation_requests}</span>
        </div>
      ) : (
        <div className="space-y-0">
          {translationRequests.map((request) => {
            const draft =
              translationDrafts[request.id] ??
              translationWorkspaceDraftFromRequest(request);
            const canEditWorkspace =
              canUpdateTranslation && request.status !== "cancelled";
            const canActOnTranslation =
              canUpdateTranslation &&
              request.status !== "completed" &&
              request.status !== "cancelled";
            const canReopenTranslation =
              (userRole === "ceo" || userRole === "teamlead_interpreter") &&
              (request.status === "completed" || request.status === "cancelled");
            const portalNeedsDocument =
              request.request_source === "patient_portal" &&
              !request.translated_document_id;
            const canShowTranslationActionMenu =
              canActOnTranslation ||
              canReopenTranslation ||
              Boolean(request.translated_document_id);
            const actionMenuButtonClass =
              "h-8 w-full justify-start rounded-md px-2.5 text-xs font-medium text-foreground hover:bg-muted hover:text-foreground";

            return (
              <details
                key={request.id}
                className={cn(
                  "group relative pl-9",
                  request.status === "cancelled" && "opacity-75",
                )}
              >
                <summary className="relative grid cursor-pointer list-none gap-2 rounded-lg px-3 py-3 pr-12 transition hover:bg-muted group-open:bg-muted group-open:ring-1 group-open:ring-border/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
                  <div className="absolute -left-9 bottom-0 top-0 flex w-8 items-start justify-center pt-3">
                    <span
                      className={cn(
                        "inline-flex size-7 shrink-0 items-center justify-center transition-colors",
                        translationRequestChevronTone(request.status),
                      )}
                    >
                      <ChevronDown className="size-3.5 transition-transform group-open:rotate-180" />
                    </span>
                  </div>
                  {canShowTranslationActionMenu ? (
                    <div
                      data-translation-action-menu
                      role="presentation"
                      className="absolute right-3 top-3 z-20"
                      onClick={(event) => {
                        event.preventDefault();
                        event.stopPropagation();
                      }}
                      onKeyDown={(event) => event.stopPropagation()}
                    >
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        className="size-10 rounded-full bg-card text-muted-foreground shadow-sm ring-1 ring-border/60 hover:bg-muted hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                        aria-label={t.documents_actions}
                        aria-expanded={translationActionMenuOpen === request.id}
                        onClick={(event) => {
                          if (translationActionMenuOpen === request.id) {
                            setTranslationActionMenuOpen(null);
                            setTranslationActionMenuPosition(null);
                            return;
                          }

                          const rect = event.currentTarget.getBoundingClientRect();
                          const menuWidth = 240;
                          const estimatedMenuHeight = 200;
                          const openUpward =
                            rect.bottom + 8 + estimatedMenuHeight >
                            window.innerHeight - 16;
                          const top = openUpward
                            ? Math.max(8, rect.top - estimatedMenuHeight - 8)
                            : rect.bottom + 8;
                          setTranslationActionMenuPosition({
                            left: Math.max(
                              8,
                              Math.min(
                                window.innerWidth - menuWidth - 8,
                                rect.right - menuWidth,
                              ),
                            ),
                            top,
                          });
                          setTranslationActionMenuOpen(request.id);
                        }}
                      >
                        <MoreHorizontal className="size-4" />
                      </Button>
                      {translationActionMenuOpen === request.id &&
                      translationActionMenuPosition &&
                      typeof document !== "undefined"
                        ? createPortal(
                            <div
                              data-translation-action-menu
                              className="fixed z-[9999] w-60 rounded-lg border border-border/60 bg-card p-1.5 shadow-xl"
                              style={{
                                left: translationActionMenuPosition.left,
                                top: translationActionMenuPosition.top,
                              }}
                            >
                              <span className="absolute -top-1.5 right-3 size-3 rotate-45 border-l border-t border-border/60 bg-card" />
                              {request.translated_document_id ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  className={actionMenuButtonClass}
                                  disabled={translationBusy}
                                  onClick={() => {
                                    setTranslationActionMenuOpen(null);
                                    setTranslationActionMenuPosition(null);
                                    onOpenDocument(request.translated_document_id!);
                                  }}
                                >
                                  {t.documents_open_translation}
                                </Button>
                              ) : null}
                              {canActOnTranslation && request.status !== "in_progress" ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  className={actionMenuButtonClass}
                                  disabled={translationBusy}
                                  onClick={() => {
                                    setTranslationActionMenuOpen(null);
                                    setTranslationActionMenuPosition(null);
                                    void onUpdateTranslationRequest(
                                      request.id,
                                      "in_progress",
                                      undefined,
                                      undefined,
                                      { assignedTo: request.assigned_to ?? userId ?? null },
                                    );
                                  }}
                                >
                                  {t.documents_translation_start}
                                </Button>
                              ) : null}
                              {canActOnTranslation ? (
                                <>
                                  {!portalNeedsDocument ? (
                                    <Button
                                      type="button"
                                      variant="ghost"
                                      size="sm"
                                      className={actionMenuButtonClass}
                                      disabled={translationBusy}
                                      onClick={() => {
                                        setTranslationActionMenuOpen(null);
                                        setTranslationActionMenuPosition(null);
                                        void onUpdateTranslationRequest(
                                          request.id,
                                          "completed",
                                        );
                                      }}
                                    >
                                      {t.documents_translation_complete}
                                    </Button>
                                  ) : null}
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className={actionMenuButtonClass}
                                    disabled={translationBusy || !draft.translatedText.trim()}
                                    onClick={() => {
                                      setTranslationActionMenuOpen(null);
                                      setTranslationActionMenuPosition(null);
                                      void onUpdateTranslationRequest(
                                        request.id,
                                        "completed",
                                        undefined,
                                        t.documents_translation_completed_document_notice,
                                        { createTranslatedDocument: true },
                                      );
                                    }}
                                  >
                                    {t.documents_translation_complete_with_document}
                                  </Button>
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className={actionMenuButtonClass}
                                    disabled={translationBusy}
                                    onClick={() => {
                                      setTranslationActionMenuOpen(null);
                                      setTranslationActionMenuPosition(null);
                                      void onUpdateTranslationRequest(
                                        request.id,
                                        "cancelled",
                                      );
                                    }}
                                  >
                                    {t.documents_translation_cancel}
                                  </Button>
                                </>
                              ) : null}
                              {canReopenTranslation ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  className={actionMenuButtonClass}
                                  disabled={translationBusy}
                                  onClick={() => {
                                    setTranslationActionMenuOpen(null);
                                    setTranslationActionMenuPosition(null);
                                    void onUpdateTranslationRequest(
                                      request.id,
                                      request.status === "completed" ? "in_progress" : "pending",
                                    );
                                  }}
                                >
                                  {lang === "de" ? "Wieder öffnen" : "Открыть снова"}
                                </Button>
                              ) : null}
                            </div>,
                            document.body,
                          )
                        : null}
                    </div>
                  ) : null}
                  <div className="grid min-w-0 gap-2 lg:grid-cols-[minmax(0,1fr)_auto] lg:items-start">
                    <div className="min-w-0">
                      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                        <p className="max-w-full break-words text-[15px] font-semibold leading-5 text-foreground">
                          {request.requested_by_name || t.documents_unknown_requester}
                        </p>
                        <span className="size-1 rounded-full bg-muted-foreground/35" />
                        <span className="text-xs tabular-nums text-muted-foreground">
                          {formatDateTime(request.requested_at)}
                        </span>
                        {request.completed_at ? (
                          <>
                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                            <span className="text-xs tabular-nums text-muted-foreground">
                              {formatTranslationStatusLabel("completed", t)}{" "}
                              {formatDateTime(request.completed_at)}
                            </span>
                          </>
                        ) : null}
                      </div>
                      <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                        <span>
                          {t.documents_assigned}:{" "}
                          <span className="font-medium text-foreground">
                            {request.assigned_to_name ?? t.documents_unassigned}
                          </span>
                        </span>
                        {request.translated_by_name ? (
                          <>
                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                            <span>
                              {l("documents_workspace_label")}{" "}
                              <span className="font-medium text-foreground">
                                {request.translated_by_name}
                              </span>
                            </span>
                          </>
                        ) : null}
                      </div>
                    </div>
                    <div className="flex min-w-0 flex-wrap justify-start gap-1.5 lg:max-w-[420px] lg:justify-end lg:pr-1">
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full",
                          translationStatusBadge(request.status),
                        )}
                      >
                        {formatTranslationStatusLabel(request.status, t)}
                      </Badge>
                      <Badge
                        variant="outline"
                        className="rounded-full border-0 bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground"
                      >
                        {formatLanguageLabel(request.requested_language, lang)}
                      </Badge>
                      {request.translated_document_name ? (
                        <Badge
                          variant="outline"
                          className="max-w-[220px] truncate rounded-full border-0 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700"
                        >
                          {request.translated_document_name}
                        </Badge>
                      ) : null}
                    </div>
                  </div>
                </summary>
                <div
                  aria-hidden="true"
                  className="ml-20 flex h-3 items-center px-3"
                >
                  <span className="h-px w-12 bg-gradient-to-r from-transparent via-border/70 to-border/70" />
                  <span className="size-1.5 rounded-full bg-border" />
                  <span className="h-px flex-1 bg-gradient-to-r from-border/70 to-transparent" />
                </div>
                <div className="mb-2 ml-20 overflow-hidden rounded-lg bg-muted p-2 shadow-sm">
                  {request.translated_document_id ? (
                    <div className="flex items-center gap-3 px-3 py-2">
                      <div className="min-w-0">
                        <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                          {t.documents_ready_document}
                        </p>
                        <p className="mt-1 break-words text-sm font-medium text-foreground">
                          {request.translated_document_name ?? t.documents_translated_text}
                        </p>
                      </div>
                    </div>
                  ) : null}
                  {canEditWorkspace ? (
                    <div>
                      <div className="grid gap-3 px-3 py-3 xl:grid-cols-[minmax(24rem,1fr)_auto] xl:items-end">
                        <div className="grid gap-3 md:grid-cols-2">
                          <Field label={t.documents_source_language}>
                            <NativeComboboxSelect
                              value={draft.sourceLanguage}
                              onChange={(event) =>
                                onUpdateTranslationDraft(request.id, {
                                  sourceLanguage: event.target.value,
                                })
                              }
                              className={documentSelectClassName}
                            >
                              <option value="">{t.common_not_set}</option>
                              {LANGUAGE_OPTIONS.map((language) => (
                                <option key={language.value} value={language.value}>
                                  {formatLanguageLabel(language.value, lang)}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={t.documents_assignee}>
                            <NativeComboboxSelect
                              value={draft.assignedTo ?? ""}
                              onChange={(event) => {
                                const assignedTo = event.target.value || null;
                                onUpdateTranslationDraft(request.id, { assignedTo });
                                void onUpdateTranslationRequest(
                                  request.id,
                                  request.status === "pending" && assignedTo
                                    ? "in_progress"
                                    : request.status,
                                  { assignedTo },
                                  t.documents_assignee_updated,
                                  { assignedTo },
                                );
                              }}
                              className={documentSelectClassName}
                              disabled={translationBusy}
                            >
                              <option value="">{t.documents_unassigned}</option>
                              {staff
                                .filter(
                                  (member) =>
                                    isTranslationAssigneeRole(
                                      member.role,
                                      Boolean(detail.is_medical),
                                    ) || member.id === draft.assignedTo,
                                )
                                .map((member) => (
                                  <option key={member.id} value={member.id}>
                                    {member.name.trim()
                                      ? `${member.name.trim()} / ${formatRoleLabel(member.role, lang)}`
                                      : formatRoleLabel(member.role, lang)}
                                  </option>
                                ))}
                            </NativeComboboxSelect>
                          </Field>
                        </div>
                        <div className="flex flex-wrap items-center gap-2 lg:justify-end">
                          {textExtraction?.extracted_text ? (
                            <Button
                              type="button"
                              variant="outline"
                              className="h-8 rounded-lg bg-card"
                              disabled={translationBusy}
                              onClick={() => onUseExtractedTextForTranslation(request.id)}
                            >
                              {t.documents_use_extracted_text}
                            </Button>
                          ) : null}
                          {canActOnTranslation ? (
                            <Button
                              type="button"
                              variant="outline"
                              className="h-8 rounded-lg bg-card"
                              disabled={
                                translationBusy ||
                                !machineTranslationCapability?.external_calls_enabled ||
                                !draft.sourceText.trim()
                              }
                              title={
                                machineTranslationCapability?.status === "blocked"
                                  ? t.documents_machine_translation_blocked
                                  : machineTranslationCapability?.external_calls_enabled
                                    ? undefined
                                    : t.documents_machine_translation_unavailable
                              }
                              onClick={() => onMachineTranslationDraft(request.id)}
                            >
                              {t.documents_machine_translation_draft}
                            </Button>
                          ) : null}
                          {canManageGlossary ? (
                            <Button
                              type="button"
                              variant="outline"
                              className="h-8 gap-1.5 rounded-lg bg-card"
                              disabled={translationBusy}
                              data-testid="translation-save-to-glossary"
                              onClick={() =>
                                onOpenQuickGlossary({
                                  sourceLanguage:
                                    draft.sourceLanguage ||
                                    request.source_language ||
                                    "de",
                                  targetLanguage:
                                    request.requested_language || "ru",
                                })
                              }
                            >
                              <BookPlus aria-hidden="true" className="size-3.5" />
                              {lang === "de"
                                ? "Korrektur ins Glossar"
                                : "Сохранить правку в словарь"}
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            variant="outline"
                            className="h-8 rounded-lg bg-card"
                            disabled={translationBusy}
                            onClick={() => onSaveTranslationWorkspace(request.id)}
                          >
                            {t.documents_save_workspace}
                          </Button>
                        </div>
                      </div>
                      <div className="grid lg:grid-cols-2">
                        <div className="px-3 py-3 lg:pr-4">
                          <Field label={t.documents_source_text}>
                            <textarea
                              value={draft.sourceText}
                              onChange={(event) =>
                                onUpdateTranslationDraft(request.id, {
                                  sourceText: event.target.value,
                                })
                              }
                              className={cn(documentTextareaClassName, "min-h-[260px]")}
                              placeholder={t.documents_source_text_placeholder}
                            />
                          </Field>
                        </div>
                        <div className="px-3 py-3 lg:pl-4">
                          <Field label={t.documents_translated_text}>
                            <textarea
                              value={draft.translatedText}
                              onChange={(event) =>
                                onUpdateTranslationDraft(request.id, {
                                  translatedText: event.target.value,
                                })
                              }
                              className={cn(documentTextareaClassName, "min-h-[260px]")}
                              placeholder={t.documents_translated_text_placeholder}
                            />
                          </Field>
                        </div>
                      </div>
                      <div className="px-3 py-3">
                        <Field label={t.patients_notes}>
                          <textarea
                            value={draft.note}
                            onChange={(event) =>
                              onUpdateTranslationDraft(request.id, {
                                note: event.target.value,
                              })
                            }
                            className={cn(documentTextareaClassName, "min-h-[92px]")}
                            placeholder={t.documents_translation_note_placeholder}
                          />
                        </Field>
                      </div>
                    </div>
                  ) : (
                    <div>
                      {request.note ? (
                        <div className="px-3 py-3">
                          <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {t.patients_notes}
                          </p>
                          <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                            {request.note}
                          </p>
                        </div>
                      ) : null}
                      {request.source_text || request.translated_text ? (
                        <div className="grid lg:grid-cols-2">
                          {request.source_text ? (
                            <div className="px-3 py-3 lg:pr-4">
                              <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                {t.documents_source_text}
                              </p>
                              <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                                {request.source_text}
                              </p>
                            </div>
                          ) : null}
                          {request.translated_text ? (
                            <div className="px-3 py-3 lg:pl-4">
                              <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                {t.documents_translated_text}
                              </p>
                              <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                                {request.translated_text}
                              </p>
                            </div>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  )}
                </div>
              </details>
            );
          })}
        </div>
      )}
    </SectionCard>
  );
}
