import { documentCategoryName } from "@/lib/required-document-labels";
import {
  createContext,
  memo,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react";

import { ColumnVisibilityMenu } from "@/components/data-table/column-visibility-menu";
import { DataTablePager } from "@/components/data-table/data-table-pager";
import { DataTable } from "@/components/data-table/data-table";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { createDocumentPreviewColumn } from "@/components/data-table/document-preview-column";
import {
  splitTranslationTree,
  translationIndent,
  withTranslationChildren,
  type TranslationTree,
} from "@/components/data-table/document-translation-tree";
import { applyFilters } from "@/components/data-table/filter-logic";
import { FilterBuilder } from "@/components/data-table/filter-builder";
import { applySort } from "@/components/data-table/sort-logic";
import { SortBuilder } from "@/components/data-table/sort-builder";
import type {
  ColumnDef,
  FilterPredicate,
  SortStack,
} from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { uiText, useLang, type Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { documentPartyUploadTypeLabel } from "@/pages/documents/model/document-model";
import { documentSpecialtyLabel } from "@/pages/documents/model/medical-specialty";
import { isOutdatedCurrentVersion } from "@/pages/documents/model/outdated-document-version";
import type { DocumentValidityStatus } from "@/pages/documents/model/document-validity";
import {
  hasInvoicePayer,
  invoicePayerColumnLabel,
  invoicePayerLabel,
  type DocumentInvoicePayer,
} from "@/pages/documents/model/document-invoice-payer";
import { DocumentInvoicePayerBadge } from "@/pages/documents/ui/document-invoice-payer";
import { DocumentValidityChip } from "@/pages/documents/ui/document-validity";
import {
  isPreviousVersionRow,
  previousVersionChip,
  previousVersionRows,
  signatureStateChip,
  withPreviousVersionRows,
  type DocumentSignatureState,
} from "@/pages/documents/model/document-versions";
import {
  DocumentStateChip,
  DocumentVersionToggle,
  PreviousVersionLabel,
} from "@/pages/documents/ui/document-version-cells";
import {
  DEFAULT_DOCUMENT_PAGE_SIZE,
  DOCUMENT_PAGE_SIZE_OPTIONS,
  buildDocumentPage,
  formatDocumentCount,
} from "@/pages/documents/model/document-pagination";

export type DocumentsGridItem = {
  id: string;
  medical_specialty?: string | null;
  category_name_de?: string | null;
  category_name_ru?: string | null;
  medical_specialty_name_de?: string | null;
  medical_specialty_name_ru?: string | null;
  auto_name: string;
  original_filename: string | null;
  document_language?: string | null;
  translation_source_document_id?: string | null;
  version_number: number;
  is_latest_version: boolean;
  terms_current?: boolean | null;
  valid_until?: string | null;
  validity_status?: DocumentValidityStatus | null;
  validity_days_left?: number | null;
  patient_name: string | null;
  patient_pid: string | null;
  lead_name?: string | null;
  has_active_portal_release?: boolean;
  art: string;
  category: string | null;
  status: string;
  visibility: string;
  data_sensitivity: string;
  file_size: number | null;
  uploaded_by_name: string | null;
  updated_at: string;
  document_date?: string | null;
  clinical_import_applied?: boolean;
  invoice_paid_by?: DocumentInvoicePayer | null;
  needs_categorization: boolean;
  signed_at?: string | null;
  patient_id?: string | null;
  lead_id?: string | null;
  generated_template_id?: string | null;
  signature_state?: DocumentSignatureState | null;
  signature_sent_at?: string | null;
  previous_versions?: DocumentsGridItem[];
};

type DocumentsGridLabels = {
  selectBulkShare: string;
  preview?: string;
  filename: string;
  patient: string;
  category: string;
  status: string;
  visibility: string;
  uploadedBy: string;
  unclassified: string;
  current: string;
  pidFallback: string;
  notSet: string;
  unknownUploader: string;
  needsCategorization: string;
  lead?: string;
};

function documentTypeLabel(
  item: Pick<DocumentsGridItem, "art" | "category" | "category_name_de" | "category_name_ru">,
  lang: string,
  localizeCode: (value: string) => string,
) {
  return (
    documentPartyUploadTypeLabel(item.art) ??
    (documentCategoryName(item, lang, localizeCode) || localizeCode(item.art || ""))
  );
}

type DocumentsGridProps = {
  documents: DocumentsGridItem[];
  selectedDocumentIds: string[];
  selectedId: string | null;
  showSelection?: boolean;
  labels: DocumentsGridLabels;
  localizeCode: (value: string) => string;
  onSelectionChange: (ids: string[]) => void;
  onToggleSelection: (id: string, checked: boolean) => void;
  onOpenDocument: (id: string) => void;
  onPreviewDocument?: (id: string, title: string) => void;
  onSigned?: () => void;
  onTranslateDocument?: (id: string, title: string, language: string | null) => void;
  translateLabel?: string;
  statusBadge: (value: string) => string;
  visibilityBadge: (value: string) => string;
  sensitivityBadge: (value: string) => string;
  formatStatusLabel: (value: string) => string;
  formatVisibilityLabel: (value: string, portalReleased?: boolean, status?: string | null) => string;
  formatSensitivityLabel: (value: string) => string;
  formatDateTime: (value?: string | null) => string;
  paginated?: boolean;
  paginationResetKey?: string;
  rowActions?: (item: DocumentsGridItem) => ReactNode;
  rowActionsWidth?: number;
  initialExpandedVersions?: readonly string[];
};

type DocumentsRowContextValue = {
  expandedVersions: ReadonlySet<string>;
  onToggleVersions: (id: string) => void;
  depthById: ReadonlyMap<string, number>;
  lang: Lang;
};

const DocumentsRowContext = createContext<DocumentsRowContextValue | null>(null);

function DocumentFilenameCell({
  item,
  localizeCode,
  unclassifiedLabel,
  currentVersionLabel,
  needsCategorization,
}: {
  item: DocumentsGridItem;
  localizeCode: (value: string) => string;
  unclassifiedLabel: string;
  currentVersionLabel: string;
  needsCategorization: string;
}) {
  const ctx = useContext(DocumentsRowContext);
  const lang = ctx?.lang ?? "de";
  const depth = ctx?.depthById.get(item.id);
  const expanded = ctx?.expandedVersions.has(item.id) ?? false;
  const onToggleVersions = ctx?.onToggleVersions;

  if (isPreviousVersionRow(item)) {
    return (
      <div className="flex min-w-0 items-center gap-2" title={item.original_filename ?? undefined}>
        <PreviousVersionLabel document={item} />
        <span className="truncate text-xs text-muted-foreground">
          {localizeCode(item.auto_name)}
        </span>
      </div>
    );
  }

  return (
    <div
      className="flex min-w-0 items-center gap-2"
      style={{ paddingLeft: translationIndent(depth) }}
      title={`${item.original_filename ?? unclassifiedLabel} · ${uiText("common_version_prefix", lang)}${item.version_number}${item.is_latest_version ? ` · ${currentVersionLabel}` : ""}`}
    >
      {depth ? (
        <span aria-hidden className="shrink-0 font-mono text-xs text-muted-foreground">└</span>
      ) : null}
      <span className="truncate text-xs font-medium text-foreground">
        {localizeCode(item.auto_name)}
      </span>
      {onToggleVersions ? (
        <DocumentVersionToggle
          document={item}
          expanded={expanded}
          onToggle={onToggleVersions}
          lang={lang}
        />
      ) : null}
      {item.translation_source_document_id ? (
        <Badge
          variant="outline"
          className="shrink-0 rounded-full border-sky-200 bg-sky-50 text-[10px] text-sky-700"
        >
          {item.document_language?.toUpperCase() ?? "Translation"}
        </Badge>
      ) : null}
      {item.needs_categorization ? (
        <Badge
          variant="outline"
          className="shrink-0 rounded-full border-amber-200 bg-amber-50 text-[10px] text-amber-700"
        >
          {needsCategorization}
        </Badge>
      ) : null}
      {item.clinical_import_applied ? (
        <Badge
          variant="outline"
          data-testid="document-clinical-import-applied"
          className="shrink-0 rounded-full border-emerald-200 bg-emerald-50 text-[10px] text-emerald-700"
        >
          {lang === "de" ? "In Akte übernommen" : "Импорт в карту"}
        </Badge>
      ) : null}
    </div>
  );
}

type PaginatedDocumentsTableProps = {
  columns: readonly ColumnDef<DocumentsGridItem>[];
  documents: readonly DocumentsGridItem[];
  tree: TranslationTree<DocumentsGridItem>;
  onRowClick: (item: DocumentsGridItem) => void;
  onSelectionChange: (ids: string[]) => void;
  paginationResetKey: string;
  selectedDocumentIds: string[];
  selectedId: string | null;
  showSelection: boolean;
  expandedVersions: ReadonlySet<string>;
  rowActions?: (item: DocumentsGridItem) => ReactNode;
  rowActionsWidth?: number;
};

const DEFAULT_HIDDEN_COLUMNS: string[] = ["updated_at"];
const DEFAULT_SORT: SortStack = [{ field: "updated_at", dir: "desc" }];

const versionRowId = (item: DocumentsGridItem) =>
  isPreviousVersionRow(item) ? `${item.previous_version_of}:${item.id}` : item.id;

const versionRowBackground = (item: DocumentsGridItem) =>
  isPreviousVersionRow(item) ? "bg-muted/30" : null;

const PaginatedDocumentsTable = memo(function PaginatedDocumentsTable({
  columns,
  documents,
  tree,
  onRowClick,
  onSelectionChange,
  paginationResetKey,
  selectedDocumentIds,
  selectedId,
  showSelection,
  expandedVersions,
  rowActions,
  rowActionsWidth,
}: PaginatedDocumentsTableProps) {
  const { t, lang } = useLang();
  const [filters, setFilters] = useState<FilterPredicate[]>([]);
  const [sortStack, setSortStack] = useState<SortStack>(DEFAULT_SORT);
  const [hiddenColumns, setHiddenColumns] = useState<string[]>(DEFAULT_HIDDEN_COLUMNS);
  const defaultFrozenColumns = useMemo(
    () =>
      columns.some((column) => column.id === "preview")
        ? ["preview", "filename"]
        : ["filename"],
    [columns],
  );
  const [frozenColumns, setFrozenColumns] = useState<string[]>(
    defaultFrozenColumns,
  );
  const [paginationState, setPaginationState] = useState(() => ({
    pageIndex: 0,
    pageSize: DEFAULT_DOCUMENT_PAGE_SIZE,
    resetKey: paginationResetKey,
  }));
  const pageIndex =
    paginationState.resetKey === paginationResetKey
      ? paginationState.pageIndex
      : 0;
  const pageSize = paginationState.pageSize;

  const setPageIndex = useCallback(
    (nextPageIndex: number) => {
      setPaginationState((current) => ({
        ...current,
        pageIndex: nextPageIndex,
        resetKey: paginationResetKey,
      }));
    },
    [paginationResetKey],
  );

  const setPageSize = useCallback(
    (nextPageSize: number) => {
      setPaginationState({
        pageIndex: 0,
        pageSize: nextPageSize,
        resetKey: paginationResetKey,
      });
    },
    [paginationResetKey],
  );

  const visibleColumnIds = useMemo(
    () => new Set(columns.map((column) => column.id)),
    [columns],
  );
  const effectiveFrozenColumns = useMemo(
    () => frozenColumns.filter((id) => visibleColumnIds.has(id)),
    [frozenColumns, visibleColumnIds],
  );
  const frozenSet = useMemo(
    () => new Set(effectiveFrozenColumns),
    [effectiveFrozenColumns],
  );
  const effectiveHiddenColumns = useMemo(
    () => hiddenColumns.filter((id) => visibleColumnIds.has(id)),
    [hiddenColumns, visibleColumnIds],
  );
  const enhancedColumns = useMemo<ColumnDef<DocumentsGridItem>[]>(() => {
    return columns.map((column) => ({
      ...column,
      filterType:
        column.id === "preview" ? undefined : (column.filterType ?? "text"),
      pinned: frozenSet.has(column.id) ? "left" : undefined,
      sortable: column.sortable ?? true,
    }));
  }, [columns, frozenSet]);
  const accessors = useMemo(
    () =>
      Object.fromEntries(
        enhancedColumns.map((column) => [column.id, column.accessor]),
      ),
    [enhancedColumns],
  );
  const visibleRows = useMemo(
    () =>
      applySort(applyFilters(tree.roots, filters, { accessors }), sortStack, {
        accessors,
      }),
    [accessors, tree.roots, filters, sortStack],
  );
  const page = useMemo(
    () => {
      const roots = buildDocumentPage(visibleRows, pageIndex, pageSize);
      return {
        ...roots,
        rows: withPreviousVersionRows(
          withTranslationChildren(roots.rows, tree.childrenByParent),
          expandedVersions,
        ),
      };
    },
    [expandedVersions, pageIndex, pageSize, tree.childrenByParent, visibleRows],
  );
  const pageIdSet = useMemo(
    () => new Set(page.rows.map((document) => document.id)),
    [page.rows],
  );
  const pageSelectedIds = useMemo(
    () => selectedDocumentIds.filter((id) => pageIdSet.has(id)),
    [pageIdSet, selectedDocumentIds],
  );

  const updateFilters = useCallback(
    (next: FilterPredicate[]) => {
      setFilters(next);
      setPageIndex(0);
    },
    [setPageIndex],
  );

  const updateSort = useCallback(
    (next: SortStack) => {
      setSortStack(next);
      setPageIndex(0);
    },
    [setPageIndex],
  );

  const updatePageSelection = useCallback(
    (nextPageIds: string[]) => {
      const preservedIds = selectedDocumentIds.filter((id) => !pageIdSet.has(id));
      onSelectionChange([...preservedIds, ...nextPageIds]);
    },
    [onSelectionChange, pageIdSet, selectedDocumentIds],
  );

  const updateColumnFreeze = useCallback(
    (columnId: string, frozen: boolean) => {
      if (frozen) {
        if (
          frozenSet.has(columnId) ||
          effectiveFrozenColumns.length >= 3
        ) {
          return;
        }
        setFrozenColumns([...effectiveFrozenColumns, columnId]);
        return;
      }
      setFrozenColumns(effectiveFrozenColumns.filter((id) => id !== columnId));
    },
    [effectiveFrozenColumns, frozenSet],
  );

  const isColumnFreezeDisabled = useCallback(
    (column: ColumnDef<DocumentsGridItem>, nextFrozen: boolean) =>
      nextFrozen &&
      !frozenSet.has(column.id) &&
      effectiveFrozenColumns.length >= 3,
    [effectiveFrozenColumns.length, frozenSet],
  );

  return (
    <div className="overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm">
      <div className="relative z-30 flex flex-wrap items-center gap-2 border-b border-border/70 bg-card p-2.5 sm:gap-1.5 sm:px-3 sm:py-2">
        <FilterBuilder
          columns={enhancedColumns}
          rows={documents}
          filters={filters}
          onChange={updateFilters}
        />
        <SortBuilder
          columns={enhancedColumns}
          value={sortStack}
          onChange={updateSort}
        />
        <ColumnVisibilityMenu
          columns={enhancedColumns}
          hiddenColumns={effectiveHiddenColumns}
          onChange={setHiddenColumns}
          defaultHidden={DEFAULT_HIDDEN_COLUMNS}
          frozenColumns={effectiveFrozenColumns}
          onFrozenColumnsChange={setFrozenColumns}
          defaultFrozen={defaultFrozenColumns}
          maxFrozenColumns={3}
        />
      </div>
      <DataTablePager
        pageIndex={page.pageIndex}
        pageSize={pageSize}
        totalPages={page.totalPages}
        totalRows={visibleRows.length}
        previousLabel={t.pagination_previous}
        nextLabel={t.pagination_next}
        onPageChange={setPageIndex}
        controlsStart={
          <label className="mr-1 flex items-center gap-1.5 whitespace-nowrap text-xs text-muted-foreground">
            <span>{t.pagination_per_page}</span>
            <NativeComboboxSelect
              value={String(pageSize)}
              onChange={(event) => setPageSize(Number(event.target.value))}
              className="h-9 w-[84px] rounded-md bg-field text-base lg:h-7 lg:w-[76px] lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
              aria-label={t.pagination_per_page}
            >
              {DOCUMENT_PAGE_SIZE_OPTIONS.map((value) => (
                <option key={value} value={value}>
                  {value}
                </option>
              ))}
            </NativeComboboxSelect>
          </label>
        }
      />
      <DataTable
        rows={page.rows}
        columns={enhancedColumns}
        hiddenColumns={effectiveHiddenColumns}
        sort={sortStack}
        onSortChange={updateSort}
        onColumnFreezeChange={updateColumnFreeze}
        isColumnFreezeDisabled={isColumnFreezeDisabled}
        rowId={versionRowId}
        activeRowId={selectedId}
        rowBackground={versionRowBackground}
        rowActions={rowActions}
        rowActionsWidth={rowActionsWidth}
        rowsGrowWithContent
        selectionEnabled={showSelection}
        selectedIds={pageSelectedIds}
        onSelectedIdsChange={updatePageSelection}
        onRowClick={onRowClick}
        className="min-h-[360px] rounded-none border-0 shadow-none"
        footer={formatDocumentCount(lang, visibleRows.length)}
      />
    </div>
  );
});

export function DocumentsGrid({
  documents,
  selectedDocumentIds,
  selectedId,
  showSelection = true,
  labels,
  localizeCode,
  onSelectionChange,
  onOpenDocument,
  onPreviewDocument,
  onSigned,
  onTranslateDocument,
  translateLabel,
  statusBadge,
  visibilityBadge,
  sensitivityBadge,
  formatStatusLabel,
  formatVisibilityLabel,
  formatSensitivityLabel,
  formatDateTime,
  paginated = false,
  paginationResetKey = "",
  rowActions,
  rowActionsWidth,
  initialExpandedVersions,
}: DocumentsGridProps) {
  const { lang } = useLang();
  const [expandedVersions, setExpandedVersions] = useState<ReadonlySet<string>>(
    () => new Set(initialExpandedVersions ?? []),
  );
  const toggleVersions = useCallback(
    (id: string) =>
      setExpandedVersions((current) => {
        const next = new Set(current);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        return next;
      }),
    [],
  );
  const {
    preview: previewLabel,
    filename: filenameLabel,
    patient: patientLabel,
    category: categoryLabel,
    status: statusLabel,
    visibility: visibilityLabel,
    uploadedBy: uploadedByLabel,
    unclassified: unclassifiedLabel,
    current: currentVersionLabel,
    notSet,
    unknownUploader,
    needsCategorization,
    lead: leadLabel,
  } = labels;

  const tree = useMemo(() => splitTranslationTree(documents), [documents]);
  const rowContextValue = useMemo<DocumentsRowContextValue>(
    () => ({
      expandedVersions,
      onToggleVersions: toggleVersions,
      depthById: tree.depthById,
      lang,
    }),
    [expandedVersions, lang, toggleVersions, tree.depthById],
  );
  const showInvoicePayer = useMemo(() => hasInvoicePayer(documents), [documents]);
  const columns = useMemo<ColumnDef<DocumentsGridItem>[]>(() => [
    ...(onPreviewDocument && previewLabel
      ? [
          createDocumentPreviewColumn<DocumentsGridItem>({
            getId: (item) => item.id,
            getTitle: (item) =>
              item.original_filename ?? localizeCode(item.auto_name),
            label: previewLabel,
            onSigned,
            canSign: (item) => !isPreviousVersionRow(item),
            canTranslate: (item) => !isPreviousVersionRow(item),
            onPreview: (item) =>
              onPreviewDocument(
                item.id,
                item.original_filename ?? localizeCode(item.auto_name),
              ),
            translateLabel,
            onTranslate: onTranslateDocument
              ? (item) =>
                  onTranslateDocument(
                    item.id,
                    item.original_filename ?? localizeCode(item.auto_name),
                    item.document_language ?? null,
                  )
              : undefined,
          }),
        ]
      : []),
    {
      id: "filename",
      label: filenameLabel,
      accessor: (item) => localizeCode(item.auto_name),
      sortable: true,
      searchable: true,
      required: true,
      pinned: "left",
      width: 300,
      render: (item) => (
        <DocumentFilenameCell
          item={item}
          localizeCode={localizeCode}
          unclassifiedLabel={unclassifiedLabel}
          currentVersionLabel={currentVersionLabel}
          needsCategorization={needsCategorization}
        />
      ),
    },
    {
      id: "patient",
      label: patientLabel,
      accessor: (item) =>
        item.patient_name ||
        (item.lead_name ? `${leadLabel ?? "Lead"}: ${item.lead_name}` : ""),
      sortable: true,
      searchable: true,
      width: 210,
      render: (item) =>
        item.patient_name ? (
          <span
            className="block truncate font-mono text-xs text-foreground"
            title={item.patient_pid ?? undefined}
          >
            {item.patient_name}
          </span>
        ) : item.lead_name ? (
          <span className="block truncate text-xs text-foreground" title={item.lead_name}>
            <span className="text-muted-foreground">{leadLabel ?? "Lead"}:</span>{" "}
            {item.lead_name}
          </span>
        ) : (
          <span className="text-xs text-foreground">{notSet}</span>
        ),
    },
    ...(showInvoicePayer
      ? [
          {
            id: "invoice_paid_by",
            label: invoicePayerColumnLabel(lang),
            accessor: (item) => invoicePayerLabel(item.invoice_paid_by, lang),
            sortable: true,
            width: 150,
            render: (item) => <DocumentInvoicePayerBadge payer={item.invoice_paid_by} />,
          } satisfies ColumnDef<DocumentsGridItem>,
        ]
      : []),
    {
      id: "category",
      label: categoryLabel,
      accessor: (item) => documentTypeLabel(item, lang, localizeCode),
      sortable: true,
      searchable: true,
      width: 210,
      render: (item) =>
        item.art || item.category ? (
          <span
            className="inline-flex max-w-full truncate rounded-md border border-sky-200 bg-sky-50 px-1.5 py-0.5 font-mono text-[11px] font-medium text-sky-700"
            title={item.art ? localizeCode(item.art) : undefined}
          >
            {documentTypeLabel(item, lang, localizeCode)}
          </span>
        ) : (
          <span className="text-xs text-muted-foreground">{unclassifiedLabel}</span>
        ),
    },
    {
      id: "medical_specialty",
      label: lang === "de" ? "Fachgebiet" : "Специализация",
      accessor: (item) => documentSpecialtyLabel(item, lang, localizeCode),
      sortable: true,
      searchable: true,
      width: 160,
      render: (item) =>
        item.medical_specialty ? (
          <span className="truncate text-xs text-foreground">{documentSpecialtyLabel(item, lang, localizeCode)}</span>
        ) : null,
    },
    {
      id: "status",
      label: statusLabel,
      accessor: (item) => item.status,
      sortable: true,
      width: 170,
      cellClassName: "min-w-0 py-1",
      render: (item) => isPreviousVersionRow(item) ? (
        <div className="flex min-w-0 flex-wrap items-center gap-1">
          <DocumentStateChip chip={previousVersionChip(item, lang)} documentId={item.id} />
        </div>
      ) : (
        <div className="flex min-w-0 flex-wrap items-center gap-1">
          <Badge
            variant="outline"
            className={cn("shrink-0 rounded-full text-[10px]", statusBadge(item.status))}
          >
            {formatStatusLabel(item.status)}
          </Badge>
          {isOutdatedCurrentVersion(item) ? (
            <Badge
              variant="outline"
              className="min-w-0 truncate rounded-full border-amber-300 bg-amber-50 text-[10px] text-amber-800 dark:border-amber-700 dark:bg-amber-950/40 dark:text-amber-200"
              title={lang === "de" ? "Veraltet, neue Version nötig" : "Устарел, нужна новая версия"}
              data-testid={`document-outdated-${item.id}`}
            >
              {lang === "de" ? "Veraltet" : "Устарел"}
            </Badge>
          ) : null}
          <DocumentStateChip chip={signatureStateChip(item, lang)} documentId={item.id} />
          <DocumentValidityChip document={item} compact className="min-w-0" />
        </div>
      ),
    },
    {
      id: "visibility",
      label: visibilityLabel,
      accessor: (item) => `${item.visibility} ${item.data_sensitivity}`,
      sortable: true,
      width: 170,
      render: (item) => (
        <div className="flex min-w-0 items-center gap-1">
          <Badge
            variant="outline"
            className={cn("shrink-0 rounded-full text-[10px]", visibilityBadge(item.visibility))}
          >
            {formatVisibilityLabel(item.visibility, item.has_active_portal_release, item.status)}
          </Badge>
          <Badge
            variant="outline"
            title={formatSensitivityLabel(item.data_sensitivity)}
            className={cn(
              "min-w-0 shrink justify-start overflow-hidden rounded-full text-[10px]",
              sensitivityBadge(item.data_sensitivity),
            )}
          >
            <span className="truncate">{formatSensitivityLabel(item.data_sensitivity)}</span>
          </Badge>
        </div>
      ),
    },
    {
      id: "document_date",
      label: lang === "de" ? "Dokumentdatum" : "Дата документа",
      accessor: (item) => item.document_date ?? "",
      sortable: true,
      width: 130,
      render: (item) => (
        <span className="font-mono text-xs tabular-nums text-foreground">
          {item.document_date ? item.document_date.slice(0, 10).split("-").reverse().join(".") : "—"}
        </span>
      ),
    },
    {
      id: "uploaded_by",
      label: uploadedByLabel,
      accessor: (item) => item.uploaded_by_name ?? "",
      sortable: true,
      searchable: true,
      width: 210,
      render: (item) => (
        <div className="flex min-w-0 items-center gap-1.5">
          <span className="truncate text-xs text-foreground">
            {item.uploaded_by_name || unknownUploader}
          </span>
          <span className="shrink-0 font-mono text-xs tabular-nums text-foreground">
            {formatDateTime(item.updated_at)}
          </span>
        </div>
      ),
    },
    {
      id: "updated_at",
      label: uploadedByLabel,
      accessor: (item) => item.updated_at,
      sortable: true,
      defaultVisible: false,
      width: 0,
    },
  ], [
    categoryLabel,
    currentVersionLabel,
    filenameLabel,
    formatDateTime,
    formatSensitivityLabel,
    formatStatusLabel,
    formatVisibilityLabel,
    lang,
    leadLabel,
    localizeCode,
    needsCategorization,
    notSet,
    onPreviewDocument,
    onSigned,
    onTranslateDocument,
    translateLabel,
    patientLabel,
    previewLabel,
    sensitivityBadge,
    showInvoicePayer,
    statusBadge,
    statusLabel,
    unclassifiedLabel,
    unknownUploader,
    uploadedByLabel,
    visibilityBadge,
    visibilityLabel,
  ]);

  const handleRowClick = useCallback(
    (item: DocumentsGridItem) => onOpenDocument(item.id),
    [onOpenDocument],
  );

  const effectiveRowActions = useMemo(
    () =>
      rowActions
        ? (item: DocumentsGridItem) =>
            isPreviousVersionRow(item) ? null : rowActions(item)
        : undefined,
    [rowActions],
  );

  const expandRow = useCallback(
    (item: DocumentsGridItem) => {
      if (isPreviousVersionRow(item)) return null;
      const versions = previousVersionRows(item, expandedVersions);
      const translations = tree.childrenByParent.get(item.id);
      if (versions.length === 0) {
        return translations && translations.length > 0 ? translations : null;
      }
      if (!translations || translations.length === 0) {
        return versions;
      }
      return [...versions, ...translations];
    },
    [expandedVersions, tree.childrenByParent],
  );

  const renderFooter = useCallback(
    ({ filteredCount, totalCount }: { filteredCount: number; totalCount: number }) => (
      <span className="tabular-nums">
        {filteredCount === totalCount
          ? formatDocumentCount(lang, totalCount)
          : `${filteredCount} / ${formatDocumentCount(lang, totalCount)}`}
      </span>
    ),
    [lang],
  );

  if (paginated) {
    return (
      <DocumentsRowContext.Provider value={rowContextValue}>
        <PaginatedDocumentsTable
          columns={columns}
          documents={documents}
          tree={tree}
          onRowClick={handleRowClick}
          onSelectionChange={onSelectionChange}
          paginationResetKey={paginationResetKey}
          selectedDocumentIds={selectedDocumentIds}
          selectedId={selectedId}
          showSelection={showSelection}
          expandedVersions={expandedVersions}
          rowActions={effectiveRowActions}
          rowActionsWidth={rowActionsWidth}
        />
      </DocumentsRowContext.Provider>
    );
  }

  return (
    <DocumentsRowContext.Provider value={rowContextValue}>
      <DataTableSurface
        rows={tree.roots}
        expandRow={expandRow}
        rowBackground={versionRowBackground}
        rowActions={effectiveRowActions}
        rowActionsWidth={rowActionsWidth}
        columns={columns}
        defaultHiddenColumns={DEFAULT_HIDDEN_COLUMNS}
        defaultSort={DEFAULT_SORT}
        rowId={versionRowId}
        activeRowId={selectedId}
        selectionEnabled={showSelection}
        selectedIds={selectedDocumentIds}
        onSelectedIdsChange={onSelectionChange}
        onRowClick={handleRowClick}
        tableClassName="min-h-[360px]"
        footer={renderFooter}
      />
    </DocumentsRowContext.Provider>
  );
}
