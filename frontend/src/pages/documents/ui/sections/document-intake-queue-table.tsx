import { createContext, useContext, useMemo } from "react";
import { LoaderCircle, Trash2 } from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { createDocumentPreviewColumn } from "@/components/data-table/document-preview-column";
import type { ColumnDef } from "@/components/data-table/types";
import { TabLoader } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { formatDocumentSourceLabel } from "@/lib/document-source-labels";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import {
  formatConfidenceLabel,
  formatDocumentStatusLabel,
  formatVersionDocumentNumber,
} from "../../model/document-model";
import {
  useDocumentPageLanguageHelpers,
  type DocumentsLocalizer,
  type DocumentsPageText,
  type DocumentsPageTranslations,
} from "../../model/document-page-helpers";
import type { DocumentItem } from "../../model/types";

const IntakeActionIdContext = createContext("");

function IntakeRowActionsCell({
  item,
  canDelete,
  onApplySuggestion,
  onDeleteDocument,
  onOpenDocument,
  t,
}: {
  item: DocumentItem;
  canDelete: boolean;
  onApplySuggestion: (item: DocumentItem) => Promise<void>;
  onDeleteDocument: (item: DocumentItem) => void;
  onOpenDocument: (id: string) => void;
  t: DocumentsPageTranslations;
}) {
  const actionId = useContext(IntakeActionIdContext);
  return (
    <div className="flex items-center gap-1.5">
      {item.classification_suggestion ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-7 max-w-full overflow-hidden rounded-md px-2 text-xs"
          disabled={actionId === item.id}
          onClick={(event) => {
            event.stopPropagation();
            void onApplySuggestion(item);
          }}
        >
          {actionId === item.id ? (
            <LoaderCircle className="size-3 shrink-0 animate-spin" />
          ) : null}
          <span className="truncate">
            {item.ursprung === "interpreter_upload" && item.status === "draft"
              ? t.documents_apply_and_release
              : t.documents_apply_suggestion}
          </span>
        </Button>
      ) : item.ursprung === "manual_intake" ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-7 rounded-md px-2 text-xs"
          onClick={(event) => {
            event.stopPropagation();
            onOpenDocument(item.id);
          }}
        >
          {t.documents_open_document}
        </Button>
      ) : null}
      {canDelete && item.ursprung === "manual_intake" && !item.deletion_protected ? (
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className="size-7 shrink-0 rounded-md text-destructive hover:bg-destructive/10 hover:text-destructive"
          aria-label={t.common_delete}
          title={t.common_delete}
          onClick={(event) => {
            event.stopPropagation();
            onDeleteDocument(item);
          }}
        >
          <Trash2 className="size-3.5" />
        </Button>
      ) : null}
    </div>
  );
}

export type DocumentIntakeQueueTableProps = {
  actionId: string;
  canDelete: boolean;
  emptyText: string;
  l: DocumentsLocalizer;
  loading: boolean;
  onApplySuggestion: (item: DocumentItem) => Promise<void>;
  onDeleteDocument: (item: DocumentItem) => void;
  onOpenDocument: (id: string) => void;
  onPreviewDocument: (id: string, title: string) => void;
  rows: DocumentItem[];
  selectedId: string;
  t: DocumentsPageTranslations;
  text: Pick<DocumentsPageText, "pidFallback" | "suggested" | "suggestedClassification">;
};

export function DocumentIntakeQueueTable({
  actionId,
  canDelete,
  emptyText,
  l,
  loading,
  onApplySuggestion,
  onDeleteDocument,
  onOpenDocument,
  onPreviewDocument,
  rows,
  selectedId,
  t,
  text,
}: DocumentIntakeQueueTableProps) {
  const { formatDateTime } = useDocumentPageLanguageHelpers();
  const intakeQueuePagination = useDataTablePagination(
    rows,
    String(rows.length),
  );
  const columns = useMemo<ColumnDef<DocumentItem>[]>(
    () => [
      createDocumentPreviewColumn<DocumentItem>({
        getId: (item) => item.id,
        getTitle: (item) =>
          item.original_filename ?? localizeDocumentCode(item.auto_name, l),
        label: t.documents_preview,
        onPreview: (item) =>
          onPreviewDocument(
            item.id,
            item.original_filename ?? localizeDocumentCode(item.auto_name, l),
          ),
        canSign: (item) => item.has_stored_file && item.status !== "archived",
      }),
      {
        id: "document",
        label: t.documents_filename,
        accessor: (item) =>
          `${formatVersionDocumentNumber(item.document_number)} ${localizeDocumentCode(item.auto_name, l)} ${item.original_filename ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        required: true,
        pinned: "left",
        width: 280,
        render: (item) => (
          <div
            className="flex min-w-0 items-center gap-1.5"
            title={item.original_filename ?? undefined}
          >
            {item.document_number ? (
              <span className="shrink-0 font-mono text-xs tabular-nums text-foreground">
                {formatVersionDocumentNumber(item.document_number)}
              </span>
            ) : null}
            <span className="truncate text-xs font-medium text-foreground">
              {localizeDocumentCode(item.auto_name, l)}
            </span>
            {!item.has_stored_file && item.file_deleted_at ? (
              <span className="shrink-0 rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] font-medium text-muted-foreground">
                {t.documents_file_removed}
              </span>
            ) : null}
          </div>
        ),
      },
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (item) =>
          `${item.patient_pid ?? ""} ${item.patient_name ?? ""} ${item.lead_name ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        width: 220,
        render: (item) =>
          item.patient_name || item.patient_pid ? (
            <div className="flex min-w-0 items-center" title={item.patient_pid ?? undefined}>
              <span className="truncate font-mono text-xs text-foreground">
                {item.patient_name ?? item.patient_pid ?? t.common_not_set}
              </span>
            </div>
          ) : item.lead_name ? (
            <span className="block truncate text-xs text-foreground" title={item.lead_name}>
              {l("documents_grid_lead")}: {item.lead_name}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">
              {t.documents_unlinked_document}
            </span>
          ),
      },
      {
        id: "suggestion",
        label: text.suggestedClassification,
        accessor: (item) =>
          item.classification_suggestion
            ? `${item.classification_suggestion.art} ${item.classification_suggestion.category} ${item.classification_suggestion.confidence}`
            : "",
        searchable: true,
        sortable: true,
        width: 330,
        render: (item) => {
          const suggestion = item.classification_suggestion;
          if (!suggestion) {
            return (
              <span className="block truncate text-xs text-foreground">
                {t.documents_no_auto_classification}
              </span>
            );
          }

          return (
            <div
              className="flex min-w-0 items-center gap-1.5"
              title={suggestion.rationale ?? undefined}
            >
              <span className="truncate text-xs font-medium text-foreground">
                {text.suggested(
                  localizeDocumentCode(suggestion.art, l),
                  localizeDocumentCode(suggestion.category, l),
                )}
              </span>
              <span className="shrink-0 rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">
                {formatConfidenceLabel(suggestion.confidence, t)}
              </span>
            </div>
          );
        },
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (item) => `${item.status} ${item.ursprung ?? ""}`.trim(),
        sortable: true,
        width: 150,
        render: (item) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <Badge
              variant="outline"
              className="shrink-0 rounded-full border-amber-200 bg-amber-50 text-[10px] text-amber-700"
            >
              {t.documents_needs_review}
            </Badge>
            <span className="truncate text-xs text-foreground">
              {[formatDocumentStatusLabel(item.status, t), item.ursprung ? formatDocumentSourceLabel(item.ursprung, t) : null]
                .filter(Boolean)
                .join(" / ")}
            </span>
          </div>
        ),
      },
      {
        id: "updated_at",
        label: t.documents_updated,
        accessor: (item) => item.updated_at,
        filterType: "date",
        sortable: true,
        width: 180,
        render: (item) => (
          <span className="text-xs text-foreground">
            {formatDateTime(item.updated_at)}
          </span>
        ),
      },
      {
        id: "actions",
        label: t.users_actions,
        accessor: () => "",
        sortable: false,
        filterType: undefined,
        width: 220,
        render: (item) => (
          <IntakeRowActionsCell
            item={item}
            canDelete={canDelete}
            onApplySuggestion={onApplySuggestion}
            onDeleteDocument={onDeleteDocument}
            onOpenDocument={onOpenDocument}
            t={t}
          />
        ),
      },
    ],
    [
      canDelete,
      formatDateTime,
      l,
      onApplySuggestion,
      onDeleteDocument,
      onOpenDocument,
      onPreviewDocument,
      t,
      text,
    ],
  );

  return (
    <IntakeActionIdContext.Provider value={actionId}>
      <DataTableSurface
        rows={intakeQueuePagination.pagedRows}
        columns={columns}
        rowId={(item) => item.id}
        activeRowId={selectedId || null}
        defaultDensity="compact"
        dictionary={t as unknown as Record<string, string>}
        loading={loading}
        loadingState={<TabLoader />}
        emptyState={<span>{emptyText}</span>}
        tableClassName="min-h-[360px]"
        toolbarAfter={
          <DataTablePager
            pageIndex={intakeQueuePagination.pageIndex}
            pageSize={intakeQueuePagination.pageSize}
            totalPages={intakeQueuePagination.totalPages}
            totalRows={intakeQueuePagination.totalRows}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
            onPageChange={intakeQueuePagination.onPageChange}
          />
        }
        onRowClick={(item) => onOpenDocument(item.id)}
        rowAccent={() => "bg-amber-500"}
        footer={({ filteredCount, totalCount }) => (
          <span className="tabular-nums">
            {filteredCount === totalCount
              ? `${totalCount}`
              : `${filteredCount} / ${totalCount}`}
          </span>
        )}
      />
    </IntakeActionIdContext.Provider>
  );
}

export default DocumentIntakeQueueTable;
