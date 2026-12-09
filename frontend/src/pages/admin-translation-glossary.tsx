import { useCallback, useEffect, useMemo, useState, type FormEvent } from "react";
import {
  BookOpenText,
  Info,
  Plus,
  RefreshCcw,
  Search,
  SquarePen,
  Trash2,
} from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import {
  AdminSectionTitle,
  AdminSheetScaffold,
  AdminTableCard,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { toast } from "@/components/ui/toast";
import {
  Banner,
  EmptyCell,
  Field,
  PageHeader,
  StatusBadge,
  TabLoader,
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  TRANSLATION_GLOSSARY_KINDS,
  TRANSLATION_GLOSSARY_LANGUAGES,
  canManageTranslationGlossary,
  canViewTranslationGlossary,
  createTranslationGlossaryEntry,
  deleteTranslationGlossaryEntry,
  entryKindRequiresTargetLanguage,
  listTranslationGlossary,
  localizeTranslationGlossaryError,
  translationGlossaryKindHint,
  translationGlossaryKindLabel,
  translationGlossaryLanguageLabel,
  updateTranslationGlossaryEntry,
  validateTranslationGlossaryForm,
  type TranslationGlossaryEntry,
  type TranslationGlossaryEntryKind,
  type TranslationGlossaryLanguage,
} from "@/pages/documents/data/translation-glossary-api";

export type TranslationGlossaryFilters = {
  search: string;
  entryKind: TranslationGlossaryEntryKind | "all";
  targetLanguage: TranslationGlossaryLanguage | "all" | "any";
  status: "all" | "active" | "inactive";
};

export const DEFAULT_GLOSSARY_FILTERS: TranslationGlossaryFilters = {
  search: "",
  entryKind: "all",
  targetLanguage: "all",
  status: "all",
};

export function filterTranslationGlossaryEntries(
  items: readonly TranslationGlossaryEntry[],
  filters: TranslationGlossaryFilters,
): TranslationGlossaryEntry[] {
  const query = filters.search.trim().toLowerCase();
  return items.filter((entry) => {
    if (filters.entryKind !== "all" && entry.entry_kind !== filters.entryKind) {
      return false;
    }
    if (filters.targetLanguage === "any" && entry.target_language !== null) {
      return false;
    }
    if (
      filters.targetLanguage !== "all" &&
      filters.targetLanguage !== "any" &&
      entry.target_language !== filters.targetLanguage
    ) {
      return false;
    }
    if (filters.status === "active" && !entry.is_active) {
      return false;
    }
    if (filters.status === "inactive" && entry.is_active) {
      return false;
    }
    if (!query) return true;
    return (
      entry.source_text.toLowerCase().includes(query) ||
      entry.target_text.toLowerCase().includes(query) ||
      (entry.notes?.toLowerCase().includes(query) ?? false)
    );
  });
}

export function glossarySummaryCounts(
  items: readonly TranslationGlossaryEntry[],
): {
  total: number;
  active: number;
  inactive: number;
  byKind: Record<TranslationGlossaryEntryKind, number>;
} {
  const byKind: Record<TranslationGlossaryEntryKind, number> = {
    term: 0,
    abbreviation: 0,
    heading: 0,
    rewrite: 0,
  };
  let active = 0;
  for (const item of items) {
    if (item.is_active) active += 1;
    byKind[item.entry_kind] = (byKind[item.entry_kind] ?? 0) + 1;
  }
  return {
    total: items.length,
    active,
    inactive: items.length - active,
    byKind,
  };
}

export function translationGlossaryPageCopy(lang: string) {
  if (lang === "de") {
    return {
      title: "Übersetzungsglossar",
      subtitle:
        "Zentrale Fachbegriffe, medizinische Abkürzungen und Übersetzungsregeln für automatische Dokument- und Portalübersetzungen.",
      helperBanner:
        "Fügen Sie medizinische Abkürzungen und Begriffe hinzu: Regeln gelten sofort für alle neuen automatischen Übersetzungen.",
      readOnlyNotice:
        "Nur Lesezugriff: Ihre Rolle kann Glossarregeln einsehen, aber nicht bearbeiten.",
      noAccess: "Sie haben keinen Zugriff auf das Übersetzungsglossar.",
      refresh: "Aktualisieren",
      addRule: "Regel hinzufügen",
      searchPlaceholder: "Nach Begriff, Übersetzung oder Notiz suchen…",
      allKinds: "Alle Typen",
      allTargetLanguages: "Alle Zielsprachen (Filter)",
      anyTargetLanguageOnly: "Ohne feste Zielsprache",
      allStatuses: "Alle Status",
      statusActive: "Aktiv",
      statusInactive: "Deaktiviert",
      resetFilters: "Filter zurücksetzen",
      colSource: "Original",
      colTarget: "Übersetzung / Ersetzung",
      colKind: "Typ",
      colLanguages: "Sprachen",
      colStatus: "Status",
      colUpdated: "Aktualisiert",
      caseSensitiveBadge: "Aa",
      caseSensitiveTooltip: "Groß-/Kleinschreibung wird berücksichtigt",
      anyLangShort: "Alle",
      emptyAll: "Noch keine Glossarregeln vorhanden.",
      emptyFiltered: "Keine Glossarregeln entsprechen den ausgewählten Filtern.",
      totalRules: "Regeln gesamt",
      activeRules: "Aktiv",
      inactiveRules: "Deaktiviert",
      editAction: "Bearbeiten",
      deleteAction: "Löschen",
      toggleLabel: (active: boolean) =>
        active ? "Regel deaktivieren" : "Regel aktivieren",
      sheetCreateTitle: "Neue Glossarregel",
      sheetCreateDesc:
        "Neue Regel wird sofort für alle kommenden automatischen Übersetzungen berücksichtigt.",
      sheetEditTitle: "Glossarregel bearbeiten",
      sheetEditDesc:
        "Änderungen gelten unmittelbar für neue Übersetzungen und leeren den Übersetzungs-Cache.",
      sectionRule: "Regeldefinition",
      entryKind: "Regeltyp",
      sourceLanguage: "Ausgangssprache",
      targetLanguage: "Zielsprache",
      sourceText: "Ausgangstext",
      sourcePlaceholder: "z. B. Z.n., Befund, Arztbrief",
      targetText: "Übersetzung / Ersetzung",
      targetPlaceholder: "z. B. Zustand nach, Заключение",
      caseSensitive: "Groß-/Kleinschreibung beachten",
      isActive: "Regel aktiv",
      notes: "Notiz (optional)",
      notesPlaceholder: "Fachlicher Hinweis oder Anwendungsbeispiel",
      cancel: "Abbrechen",
      save: "Speichern",
      saving: "Speichern…",
      createSuccess: "Glossarregel gespeichert.",
      updateSuccess: "Glossarregel aktualisiert.",
      toggleSuccessActive: "Regel aktiviert.",
      toggleSuccessInactive: "Regel deaktiviert.",
      deleteTitle: "Glossarregel löschen",
      deleteDesc: "Diese Regel wird dauerhaft aus dem Übersetzungsglossar entfernt.",
      deleteConfirm: "Löschen",
      deleting: "Löschen…",
      deleteSuccess: "Glossarregel gelöscht.",
      close: "Schließen",
      previous: "Zurück",
      next: "Weiter",
    };
  }
  return {
    title: "Глоссарий переводов",
    subtitle:
      "Управляемые медицинские термины, аббревиатуры и правила для автоперевода документов и портала пациента.",
    helperBanner:
      "Добавляйте медицинские аббревиатуры и фразы: правила сразу применяются ко всем новым автопереводам документов и портала.",
    readOnlyNotice:
      "Режим просмотра: ваша роль позволяет просматривать правила глоссария без редактирования.",
    noAccess: "У вашей роли нет доступа к глоссарию переводов.",
    refresh: "Обновить",
    addRule: "Добавить правило",
    searchPlaceholder: "Поиск по исходному тексту, переводу или комментарию…",
    allKinds: "Все типы",
    allTargetLanguages: "Все целевые языки (фильтр)",
    anyTargetLanguageOnly: "Для всех целевых языков",
    allStatuses: "Все статусы",
    statusActive: "Активно",
    statusInactive: "Отключено",
    resetFilters: "Сбросить фильтры",
    colSource: "Исходный текст",
    colTarget: "Перевод / замена",
    colKind: "Тип",
    colLanguages: "Языки",
    colStatus: "Статус",
    colUpdated: "Обновлено",
    caseSensitiveBadge: "Aa",
    caseSensitiveTooltip: "Учитывается регистр букв",
    anyLangShort: "Все",
    emptyAll: "В глоссарии пока нет правил.",
    emptyFiltered: "Нет правил, подходящих под выбранные фильтры.",
    totalRules: "Всего правил",
    activeRules: "Активных",
    inactiveRules: "Отключённых",
    editAction: "Редактировать",
    deleteAction: "Удалить",
    toggleLabel: (active: boolean) =>
      active ? "Отключить правило" : "Включить правило",
    sheetCreateTitle: "Новое правило глоссария",
    sheetCreateDesc:
      "Новое правило сразу применяется ко всем последующим автопереводам.",
    sheetEditTitle: "Редактирование правила",
    sheetEditDesc:
      "Изменения сразу вступают в силу для новых переводов и сбрасывают кэш автоперевода.",
    sectionRule: "Параметры правила",
    entryKind: "Тип правила",
    sourceLanguage: "Исходный язык",
    targetLanguage: "Целевой язык",
    sourceText: "Исходный текст",
    sourcePlaceholder: "Например: Z.n., Befund, Arztbrief",
    targetText: "Перевод / замена",
    targetPlaceholder: "Например: Состояние после, Заключение",
    caseSensitive: "Учитывать регистр",
    isActive: "Правило активно",
    notes: "Комментарий (необязательно)",
    notesPlaceholder: "Пояснение или контекст использования",
    cancel: "Отмена",
    save: "Сохранить",
    saving: "Сохранение…",
    createSuccess: "Правило добавлено в глоссарий.",
    updateSuccess: "Правило глоссария обновлено.",
    toggleSuccessActive: "Правило включено.",
    toggleSuccessInactive: "Правило отключено.",
    deleteTitle: "Удалить правило глоссария",
    deleteDesc: "Правило будет безвозвратно удалено из глоссария переводов.",
    deleteConfirm: "Удалить",
    deleting: "Удаление…",
    deleteSuccess: "Правило удалено из глоссария.",
    close: "Закрыть",
    previous: "Назад",
    next: "Вперёд",
  };
}

type EditorFormState = {
  entry_kind: TranslationGlossaryEntryKind;
  source_language: TranslationGlossaryLanguage;
  target_language: TranslationGlossaryLanguage | "";
  source_text: string;
  target_text: string;
  case_sensitive: boolean;
  is_active: boolean;
  notes: string;
};

function emptyEditorForm(): EditorFormState {
  return {
    entry_kind: "term",
    source_language: "de",
    target_language: "ru",
    source_text: "",
    target_text: "",
    case_sensitive: false,
    is_active: true,
    notes: "",
  };
}

function editorFormFromEntry(entry: TranslationGlossaryEntry): EditorFormState {
  return {
    entry_kind: entry.entry_kind,
    source_language: entry.source_language,
    target_language: entry.target_language ?? "",
    source_text: entry.source_text,
    target_text: entry.target_text,
    case_sensitive: entry.case_sensitive,
    is_active: entry.is_active,
    notes: entry.notes ?? "",
  };
}

export function AdminTranslationGlossaryPage() {
  const { user } = useAuth();
  const { lang } = useLang();
  const copy = translationGlossaryPageCopy(lang);
  const canView = canViewTranslationGlossary(user?.role);
  const canManage = canManageTranslationGlossary(user?.role);

  const [items, setItems] = useState<TranslationGlossaryEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [filters, setFilters] = useState<TranslationGlossaryFilters>(
    DEFAULT_GLOSSARY_FILTERS,
  );
  const [togglingId, setTogglingId] = useState<string | null>(null);

  const [sheetOpen, setSheetOpen] = useState(false);
  const [editingEntry, setEditingEntry] =
    useState<TranslationGlossaryEntry | null>(null);
  const [form, setForm] = useState<EditorFormState>(emptyEditorForm);
  const [saveBusy, setSaveBusy] = useState(false);
  const [saveError, setSaveError] = useState("");

  const [deleteTarget, setDeleteTarget] =
    useState<TranslationGlossaryEntry | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");

  const loadGlossary = useCallback(async () => {
    if (!canView) {
      setLoading(false);
      return;
    }
    setLoading(true);
    setError("");
    try {
      const response = await listTranslationGlossary();
      setItems(response.items);
    } catch (caught) {
      setError(localizeTranslationGlossaryError(caught, lang));
    } finally {
      setLoading(false);
    }
  }, [canView, lang]);

  useEffect(() => {
    void loadGlossary();
  }, [loadGlossary]);

  const filteredItems = useMemo(
    () => filterTranslationGlossaryEntries(items, filters),
    [items, filters],
  );
  const summary = useMemo(() => glossarySummaryCounts(items), [items]);
  const hasActiveFilters =
    filters.search.trim().length > 0 ||
    filters.entryKind !== "all" ||
    filters.targetLanguage !== "all" ||
    filters.status !== "all";

  const pagination = useDataTablePagination(
    filteredItems,
    `${filters.search}|${filters.entryKind}|${filters.targetLanguage}|${filters.status}`,
  );

  function openCreateSheet() {
    setEditingEntry(null);
    setForm(emptyEditorForm());
    setSaveError("");
    setSheetOpen(true);
  }

  function openEditSheet(entry: TranslationGlossaryEntry) {
    setEditingEntry(entry);
    setForm(editorFormFromEntry(entry));
    setSaveError("");
    setSheetOpen(true);
  }

  async function handleToggleActive(entry: TranslationGlossaryEntry) {
    if (!canManage || togglingId) return;
    setTogglingId(entry.id);
    setError("");
    try {
      const updated = await updateTranslationGlossaryEntry(entry.id, {
        entry_kind: entry.entry_kind,
        source_language: entry.source_language,
        target_language: entry.target_language,
        source_text: entry.source_text,
        target_text: entry.target_text,
        case_sensitive: entry.case_sensitive,
        is_active: !entry.is_active,
        notes: entry.notes,
      });
      setItems((current) =>
        current.map((item) => (item.id === updated.id ? updated : item)),
      );
      toast.success(
        updated.is_active
          ? copy.toggleSuccessActive
          : copy.toggleSuccessInactive,
      );
    } catch (caught) {
      setError(localizeTranslationGlossaryError(caught, lang));
    } finally {
      setTogglingId(null);
    }
  }

  async function handleSaveForm(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canManage || saveBusy) return;
    const validationError = validateTranslationGlossaryForm(form, lang);
    if (validationError) {
      setSaveError(validationError);
      return;
    }

    setSaveBusy(true);
    setSaveError("");
    const payload = {
      entry_kind: form.entry_kind,
      source_language: form.source_language,
      target_language: form.target_language || null,
      source_text: form.source_text.trim(),
      target_text: form.target_text.trim(),
      case_sensitive: form.case_sensitive,
      is_active: form.is_active,
      notes: form.notes.trim() || null,
    };

    try {
      if (editingEntry) {
        const updated = await updateTranslationGlossaryEntry(
          editingEntry.id,
          payload,
        );
        setItems((current) =>
          current.map((item) => (item.id === updated.id ? updated : item)),
        );
        toast.success(copy.updateSuccess);
      } else {
        const created = await createTranslationGlossaryEntry(payload);
        setItems((current) => [created, ...current]);
        toast.success(copy.createSuccess);
      }
      setSheetOpen(false);
    } catch (caught) {
      setSaveError(localizeTranslationGlossaryError(caught, lang));
    } finally {
      setSaveBusy(false);
    }
  }

  async function handleConfirmDelete() {
    if (!canManage || !deleteTarget || deleteBusy) return;
    setDeleteBusy(true);
    setDeleteError("");
    try {
      await deleteTranslationGlossaryEntry(deleteTarget.id);
      setItems((current) =>
        current.filter((item) => item.id !== deleteTarget.id),
      );
      toast.success(copy.deleteSuccess);
      setDeleteTarget(null);
    } catch (caught) {
      setDeleteError(localizeTranslationGlossaryError(caught, lang));
    } finally {
      setDeleteBusy(false);
    }
  }

  const columns: ColumnDef<TranslationGlossaryEntry>[] = [
    {
      id: "source_text",
      label: copy.colSource,
      accessor: (row) => row.source_text,
      minWidth: 220,
      render: (row) => (
        <div className="min-w-0 space-y-0.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="font-medium text-foreground break-words">
              {row.source_text}
            </span>
            {row.case_sensitive ? (
              <Badge
                variant="outline"
                title={copy.caseSensitiveTooltip}
                className="h-4 px-1 font-mono text-[10px]"
              >
                {copy.caseSensitiveBadge}
              </Badge>
            ) : null}
          </div>
          {row.notes ? (
            <p className="line-clamp-2 text-xs text-muted-foreground">
              {row.notes}
            </p>
          ) : null}
        </div>
      ),
    },
    {
      id: "target_text",
      label: copy.colTarget,
      accessor: (row) => row.target_text,
      minWidth: 220,
      render: (row) => (
        <span className="break-words text-sm text-foreground">
          {row.target_text}
        </span>
      ),
    },
    {
      id: "entry_kind",
      label: copy.colKind,
      accessor: (row) => row.entry_kind,
      width: 165,
      render: (row) => (
        <Badge variant="outline" className="text-xs font-normal">
          {translationGlossaryKindLabel(row.entry_kind, lang)}
        </Badge>
      ),
    },
    {
      id: "languages",
      label: copy.colLanguages,
      accessor: (row) => `${row.source_language}-${row.target_language ?? "*"}`,
      width: 135,
      render: (row) => (
        <span className="inline-flex items-center gap-1 rounded-md border border-border/70 bg-muted/50 px-2 py-0.5 font-mono text-xs text-foreground">
          <span>{row.source_language.toUpperCase()}</span>
          <span className="text-muted-foreground">→</span>
          <span>
            {row.target_language
              ? row.target_language.toUpperCase()
              : copy.anyLangShort}
          </span>
        </span>
      ),
    },
    {
      id: "status",
      label: copy.colStatus,
      accessor: (row) => (row.is_active ? 1 : 0),
      width: 130,
      render: (row) =>
        canManage ? (
          <button
            type="button"
            role="switch"
            aria-checked={row.is_active}
            aria-label={copy.toggleLabel(row.is_active)}
            disabled={togglingId === row.id}
            onClick={() => void handleToggleActive(row)}
            className={cn(
              "inline-flex items-center gap-2 rounded-full border px-2.5 py-1 text-xs font-medium transition-colors disabled:opacity-50",
              row.is_active
                ? "border-emerald-200 bg-emerald-50 text-emerald-700 hover:bg-emerald-100 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-300"
                : "border-border bg-muted/60 text-muted-foreground hover:bg-muted",
            )}
          >
            <span
              aria-hidden="true"
              className={cn(
                "size-2 rounded-full",
                row.is_active ? "bg-emerald-500" : "bg-muted-foreground/50",
              )}
            />
            <span>{row.is_active ? copy.statusActive : copy.statusInactive}</span>
          </button>
        ) : (
          <StatusBadge tone={row.is_active ? "success" : "neutral"}>
            {row.is_active ? copy.statusActive : copy.statusInactive}
          </StatusBadge>
        ),
    },
    {
      id: "updated_at",
      label: copy.colUpdated,
      accessor: (row) => row.updated_at,
      width: 120,
      render: (row) => (
        <span className="font-mono text-xs tabular-nums text-muted-foreground">
          {formatAppDate(row.updated_at) || "—"}
        </span>
      ),
    },
  ];

  if (!canView) {
    return (
      <div className="space-y-3">
        <Banner tone="error">{copy.noAccess}</Banner>
      </div>
    );
  }

  const requiresTargetLanguage = entryKindRequiresTargetLanguage(form.entry_kind);

  return (
    <div className="space-y-3" data-testid="admin-translation-glossary-page">
      <PageHeader
        title={copy.title}
        description={copy.subtitle}
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={loading}
              onClick={() => void loadGlossary()}
            >
              <RefreshCcw
                aria-hidden="true"
                className={cn("size-3.5", loading && "animate-spin")}
              />
              {copy.refresh}
            </Button>
            {canManage ? (
              <Button
                type="button"
                size="sm"
                data-testid="glossary-add-button"
                onClick={openCreateSheet}
              >
                <Plus aria-hidden="true" className="size-3.5" />
                {copy.addRule}
              </Button>
            ) : null}
          </div>
        }
      />

      <div className="flex items-start gap-2.5 rounded-xl border border-sky-200/80 bg-sky-50/70 px-3.5 py-2.5 text-xs leading-5 text-sky-950 dark:border-sky-900/70 dark:bg-sky-950/30 dark:text-sky-200">
        <Info aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-sky-600 dark:text-sky-400" />
        <div className="space-y-1">
          <p>{copy.helperBanner}</p>
          {!canManage ? (
            <p className="text-muted-foreground">{copy.readOnlyNotice}</p>
          ) : null}
        </div>
      </div>

      <div className="grid grid-cols-3 gap-2.5 sm:max-w-md">
        <div className="rounded-xl border border-border/70 bg-card px-3 py-2">
          <p className="text-[11px] text-muted-foreground">{copy.totalRules}</p>
          <p className="mt-0.5 font-mono text-lg font-semibold tabular-nums text-foreground">
            {summary.total}
          </p>
        </div>
        <div className="rounded-xl border border-border/70 bg-card px-3 py-2">
          <p className="text-[11px] text-muted-foreground">{copy.activeRules}</p>
          <p className="mt-0.5 font-mono text-lg font-semibold tabular-nums text-emerald-700 dark:text-emerald-400">
            {summary.active}
          </p>
        </div>
        <div className="rounded-xl border border-border/70 bg-card px-3 py-2">
          <p className="text-[11px] text-muted-foreground">{copy.inactiveRules}</p>
          <p className="mt-0.5 font-mono text-lg font-semibold tabular-nums text-muted-foreground">
            {summary.inactive}
          </p>
        </div>
      </div>

      {error ? <Banner tone="error">{error}</Banner> : null}

      <AdminTableCard>
        <div className="flex flex-col gap-2.5 border-b border-border/60 p-3 sm:flex-row sm:flex-wrap sm:items-center">
          <div className="relative min-w-0 flex-1 sm:min-w-[220px]">
            <Search
              aria-hidden="true"
              className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
            />
            <Input
              aria-label={copy.searchPlaceholder}
              placeholder={copy.searchPlaceholder}
              value={filters.search}
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  search: event.target.value,
                }))
              }
              className={cn(inputClass, "pl-8")}
            />
          </div>

          <NativeComboboxSelect
            aria-label={copy.colKind}
            className={cn(selectClass, "sm:w-44")}
            value={filters.entryKind}
            onChange={(event) =>
              setFilters((current) => ({
                ...current,
                entryKind: event.target.value as TranslationGlossaryFilters["entryKind"],
              }))
            }
          >
            <option value="all">{copy.allKinds}</option>
            {TRANSLATION_GLOSSARY_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {translationGlossaryKindLabel(kind, lang)}
              </option>
            ))}
          </NativeComboboxSelect>

          <NativeComboboxSelect
            aria-label={copy.targetLanguage}
            className={cn(selectClass, "sm:w-48")}
            value={filters.targetLanguage}
            onChange={(event) =>
              setFilters((current) => ({
                ...current,
                targetLanguage: event.target.value as TranslationGlossaryFilters["targetLanguage"],
              }))
            }
          >
            <option value="all">{copy.allTargetLanguages}</option>
            <option value="any">{copy.anyTargetLanguageOnly}</option>
            {TRANSLATION_GLOSSARY_LANGUAGES.map((code) => (
              <option key={code} value={code}>
                {translationGlossaryLanguageLabel(code, lang)}
              </option>
            ))}
          </NativeComboboxSelect>

          <NativeComboboxSelect
            aria-label={copy.colStatus}
            className={cn(selectClass, "sm:w-36")}
            value={filters.status}
            onChange={(event) =>
              setFilters((current) => ({
                ...current,
                status: event.target.value as TranslationGlossaryFilters["status"],
              }))
            }
          >
            <option value="all">{copy.allStatuses}</option>
            <option value="active">{copy.statusActive}</option>
            <option value="inactive">{copy.statusInactive}</option>
          </NativeComboboxSelect>

          {hasActiveFilters ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setFilters(DEFAULT_GLOSSARY_FILTERS)}
            >
              {copy.resetFilters}
            </Button>
          ) : null}
        </div>

        {loading ? (
          <TabLoader />
        ) : filteredItems.length === 0 ? (
          <EmptyCell>{hasActiveFilters ? copy.emptyFiltered : copy.emptyAll}</EmptyCell>
        ) : (
          <>
            <DataTableSurface
              rows={pagination.pagedRows}
              columns={columns}
              rowId={(row) => row.id}
              mobilePrimaryColumnId="source_text"
              rowActionsWidth={canManage ? 84 : undefined}
              rowActions={
                canManage
                  ? (row) => (
                      <div className="flex items-center justify-end gap-1">
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          aria-label={`${copy.editAction}: ${row.source_text}`}
                          title={copy.editAction}
                          onClick={() => openEditSheet(row)}
                        >
                          <SquarePen aria-hidden="true" className="size-3.5" />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          aria-label={`${copy.deleteAction}: ${row.source_text}`}
                          title={copy.deleteAction}
                          className="text-destructive hover:text-destructive"
                          onClick={() => {
                            setDeleteError("");
                            setDeleteTarget(row);
                          }}
                        >
                          <Trash2 aria-hidden="true" className="size-3.5" />
                        </Button>
                      </div>
                    )
                  : undefined
              }
            />
            <DataTablePager
              pageIndex={pagination.pageIndex}
              pageSize={pagination.pageSize}
              totalPages={pagination.totalPages}
              totalRows={pagination.totalRows}
              previousLabel={copy.previous}
              nextLabel={copy.next}
              onPageChange={pagination.onPageChange}
            />
          </>
        )}
      </AdminTableCard>

      <Sheet open={sheetOpen} onOpenChange={setSheetOpen}>
        <SheetContent className="w-full p-0 sm:max-w-[540px]">
          <form
            onSubmit={(event) => void handleSaveForm(event)}
            noValidate
            className="flex h-full min-h-0 flex-col"
          >
            <AdminSheetScaffold
              icon={BookOpenText}
              title={editingEntry ? copy.sheetEditTitle : copy.sheetCreateTitle}
              description={
                editingEntry ? copy.sheetEditDesc : copy.sheetCreateDesc
              }
              footer={
                <SheetFormFooter
                  cancelLabel={copy.cancel}
                  submitLabel={copy.save}
                  submittingLabel={copy.saving}
                  submitting={saveBusy}
                  onCancel={() => setSheetOpen(false)}
                />
              }
            >
            {saveError ? <Banner tone="error">{saveError}</Banner> : null}

            <div className="space-y-3 rounded-xl border border-border/60 bg-card p-3.5">
              <AdminSectionTitle icon={BookOpenText}>
                {copy.sectionRule}
              </AdminSectionTitle>

              <Field label={copy.entryKind} htmlFor="glossary-entry-kind">
                <NativeComboboxSelect
                  id="glossary-entry-kind"
                  className={selectClass}
                  value={form.entry_kind}
                  disabled={saveBusy}
                  onChange={(event) => {
                    const nextKind =
                      event.target.value as TranslationGlossaryEntryKind;
                    setForm((current) => ({
                      ...current,
                      entry_kind: nextKind,
                      target_language:
                        entryKindRequiresTargetLanguage(nextKind) &&
                        !current.target_language
                          ? "ru"
                          : current.target_language,
                    }));
                  }}
                >
                  {TRANSLATION_GLOSSARY_KINDS.map((kind) => (
                    <option key={kind} value={kind}>
                      {translationGlossaryKindLabel(kind, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
                <p className="mt-1 text-xs text-muted-foreground">
                  {translationGlossaryKindHint(form.entry_kind, lang)}
                </p>
              </Field>

              <div className="grid gap-3 sm:grid-cols-2">
                <Field label={copy.sourceLanguage} htmlFor="glossary-source-lang">
                  <NativeComboboxSelect
                    id="glossary-source-lang"
                    className={selectClass}
                    value={form.source_language}
                    disabled={saveBusy}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        source_language: event.target
                          .value as TranslationGlossaryLanguage,
                      }))
                    }
                  >
                    {TRANSLATION_GLOSSARY_LANGUAGES.map((code) => (
                      <option key={code} value={code}>
                        {translationGlossaryLanguageLabel(code, lang)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>

                <Field label={copy.targetLanguage} htmlFor="glossary-target-lang">
                  <NativeComboboxSelect
                    id="glossary-target-lang"
                    className={selectClass}
                    value={form.target_language}
                    disabled={saveBusy}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        target_language: event.target.value as
                          | TranslationGlossaryLanguage
                          | "",
                      }))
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
              </div>

              <Field label={copy.sourceText} htmlFor="glossary-source-text">
                <Input
                  id="glossary-source-text"
                  className={inputClass}
                  value={form.source_text}
                  disabled={saveBusy}
                  maxLength={256}
                  placeholder={copy.sourcePlaceholder}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      source_text: event.target.value,
                    }))
                  }
                />
              </Field>

              <Field label={copy.targetText} htmlFor="glossary-target-text">
                <Input
                  id="glossary-target-text"
                  className={inputClass}
                  value={form.target_text}
                  disabled={saveBusy}
                  maxLength={512}
                  placeholder={copy.targetPlaceholder}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      target_text: event.target.value,
                    }))
                  }
                />
              </Field>

              <Field label={copy.notes} htmlFor="glossary-notes">
                <textarea
                  id="glossary-notes"
                  className={cn(textareaClass, "min-h-[84px]")}
                  value={form.notes}
                  disabled={saveBusy}
                  maxLength={500}
                  placeholder={copy.notesPlaceholder}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      notes: event.target.value,
                    }))
                  }
                />
              </Field>

              <div className="flex flex-col gap-2 pt-1">
                <label className="flex cursor-pointer items-center gap-2 text-xs text-foreground select-none">
                  <input
                    type="checkbox"
                    className={checkboxClass}
                    checked={form.case_sensitive}
                    disabled={saveBusy}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        case_sensitive: event.target.checked,
                      }))
                    }
                  />
                  <span>{copy.caseSensitive}</span>
                </label>

                <label className="flex cursor-pointer items-center gap-2 text-xs text-foreground select-none">
                  <input
                    type="checkbox"
                    className={checkboxClass}
                    checked={form.is_active}
                    disabled={saveBusy}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        is_active: event.target.checked,
                      }))
                    }
                  />
                  <span>{copy.isActive}</span>
                </label>
              </div>
            </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Dialog
        open={Boolean(deleteTarget)}
        onOpenChange={(nextOpen) => {
          if (!nextOpen && !deleteBusy) setDeleteTarget(null);
        }}
      >
        {deleteTarget ? (
          <AdminDialogScaffold
            title={copy.deleteTitle}
            icon={Trash2}
            description={copy.deleteDesc}
            maxWidthClassName="sm:max-w-[440px]"
            closeLabel={copy.close}
            footer={
              <div className="flex items-center justify-end gap-2 px-4 py-3">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={deleteBusy}
                  onClick={() => setDeleteTarget(null)}
                >
                  {copy.cancel}
                </Button>
                <Button
                  type="button"
                  variant="destructive"
                  size="sm"
                  disabled={deleteBusy}
                  onClick={() => void handleConfirmDelete()}
                >
                  {deleteBusy ? copy.deleting : copy.deleteConfirm}
                </Button>
              </div>
            }
          >
            {deleteError ? <Banner tone="error">{deleteError}</Banner> : null}
            <div className="rounded-lg border border-border/70 bg-card p-3 text-sm">
              <p className="font-medium text-foreground">
                {deleteTarget.source_text}
              </p>
              <p className="mt-1 text-muted-foreground">
                → {deleteTarget.target_text}
              </p>
            </div>
          </AdminDialogScaffold>
        ) : null}
      </Dialog>
    </div>
  );
}
