import { createContext, useContext, useMemo } from "react";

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
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { formatDocumentSourceLabel } from "@/lib/document-source-labels";
import { useLang } from "@/lib/i18n";
import { documentCategoryName, localizeDocumentCode } from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import { documentSelectClassName } from "../../appearance/document-tones";
import { translationStatusBadge } from "../../appearance/status-appearance";
import {
  isTranslationAssigneeRole,
  sortTranslationAssignees,
} from "../../model/document-model";
import {
  formatLanguageLabel,
  formatRoleLabel,
  formatTranslationStatusLabel,
  useDocumentPageLanguageHelpers,
  type DocumentsLocalizer,
  type DocumentsPageTranslations,
  type TranslationUpdateOptions,
} from "../../model/document-page-helpers";
import type { StaffOption, TranslationRequest } from "../../model/types";

const TranslationQueueLoadingContext = createContext(false);

type AssigneeOptionGroups = {
  medical: StaffOption[];
  general: StaffOption[];
  byId: Map<string, StaffOption>;
};

function TranslationRequestActionsCell({
  request,
  assigneeGroups,
  canUpdateTranslation,
  canTakeOverAssigned,
  currentUserId,
  lang,
  onUpdateRequest,
  t,
}: {
  request: TranslationRequest;
  assigneeGroups: AssigneeOptionGroups | null;
  canUpdateTranslation: boolean;
  canTakeOverAssigned: boolean;
  currentUserId: string | null;
  lang: "ru" | "de";
  onUpdateRequest: (
    request: TranslationRequest,
    status: string,
    options?: TranslationUpdateOptions,
  ) => Promise<void>;
  t: DocumentsPageTranslations;
}) {
  const loading = useContext(TranslationQueueLoadingContext);
  const open = request.status !== "completed" && request.status !== "cancelled";
  if (assigneeGroups && canUpdateTranslation && open) {
    const baseOptions = request.document_is_medical
      ? assigneeGroups.medical
      : assigneeGroups.general;
    const assignedMember = request.assigned_to
      ? assigneeGroups.byId.get(request.assigned_to)
      : undefined;
    const options =
      assignedMember && !baseOptions.some((member) => member.id === assignedMember.id)
        ? sortTranslationAssignees([...baseOptions, assignedMember])
        : baseOptions;
    const roleLabel = (role: string) =>
      role === "interpreter"
        ? lang === "de" ? "Übersetzer/in" : "Переводчик"
        : formatRoleLabel(role, lang);
    return (
      <NativeComboboxSelect
        value={request.assigned_to ?? ""}
        aria-label={t.documents_assignee}
        searchPlaceholder={lang === "de" ? "Name suchen" : "Найти по имени"}
        className={cn(documentSelectClassName, "h-7 text-[11px]")}
        disabled={loading}
        onClick={(event) => event.stopPropagation()}
        onChange={(event) => {
          const assignedTo = event.target.value || null;
          void onUpdateRequest(
            request,
            request.status === "pending" && assignedTo ? "in_progress" : request.status,
            { assignedTo },
          );
        }}
      >
        <option value="">{t.documents_unassigned}</option>
        {options.map((member) => (
          <option key={member.id} value={member.id}>
            {member.name.trim()
              ? `${member.name.trim()} / ${roleLabel(member.role)}`
              : roleLabel(member.role)}
          </option>
        ))}
      </NativeComboboxSelect>
    );
  }
  const canAssign =
    canUpdateTranslation &&
    Boolean(currentUserId) &&
    open &&
    request.assigned_to !== currentUserId &&
    (canTakeOverAssigned || !request.assigned_to);

  return canAssign && currentUserId ? (
    <Button
      type="button"
      variant="outline"
      size="sm"
      className="h-7 max-w-full overflow-hidden rounded-md px-2 text-[11px]"
      disabled={loading}
      onClick={(event) => {
        event.stopPropagation();
        void onUpdateRequest(
          request,
          request.status === "pending" ? "in_progress" : request.status,
          { assignedTo: currentUserId },
        );
      }}
    >
      <span className="truncate">{t.documents_assign_to_me}</span>
    </Button>
  ) : null;
}

function openableDocumentColumn(column: ColumnDef<TranslationRequest>): ColumnDef<TranslationRequest> {
  return {
    ...column,
    render: (request) =>
      request.can_open_document === false ? null : column.render?.(request),
  };
}

export type DocumentTranslationRequestsTableProps = {
  canUpdateTranslation: boolean;
  canTakeOverAssigned: boolean;
  currentUserId: string | null;
  distributionStaff?: StaffOption[];
  emptyText: string;
  l: DocumentsLocalizer;
  loading: boolean;
  onOpenDocument: (id: string) => void;
  onPreviewDocument: (id: string, title: string) => void;
  onUpdateRequest: (
    request: TranslationRequest,
    status: string,
    options?: TranslationUpdateOptions,
  ) => Promise<void>;
  rows: TranslationRequest[];
  t: DocumentsPageTranslations;
};

function translationCategoryName(
  request: TranslationRequest,
  lang: string,
  l: (key: string) => string,
) {
  return documentCategoryName(
    {
      category: request.document_category,
      category_name_de: request.document_category_name_de,
      category_name_ru: request.document_category_name_ru,
    },
    lang,
    (code) => localizeDocumentCode(code, l),
  );
}

export function DocumentTranslationRequestsTable({
  canUpdateTranslation,
  canTakeOverAssigned,
  currentUserId,
  distributionStaff,
  emptyText,
  l,
  loading,
  onOpenDocument,
  onPreviewDocument,
  onUpdateRequest,
  rows,
  t,
}: DocumentTranslationRequestsTableProps) {
  const { formatDateTime } = useDocumentPageLanguageHelpers();
  const { lang } = useLang();
  const translationRequestsPagination = useDataTablePagination(
    rows,
    String(rows.length),
  );
  const assigneeGroups = useMemo<AssigneeOptionGroups | null>(() => {
    if (!distributionStaff) return null;
    const byId = new Map<string, StaffOption>();
    for (const member of distributionStaff) byId.set(member.id, member);
    return {
      medical: sortTranslationAssignees(
        distributionStaff.filter((member) =>
          isTranslationAssigneeRole(member.role, true),
        ),
      ),
      general: sortTranslationAssignees(
        distributionStaff.filter((member) =>
          isTranslationAssigneeRole(member.role, false),
        ),
      ),
      byId,
    };
  }, [distributionStaff]);
  const columns = useMemo<ColumnDef<TranslationRequest>[]>(
    () => [
      openableDocumentColumn(
        createDocumentPreviewColumn<TranslationRequest>({
          getId: (request) => request.document_id,
          getTitle: (request) => request.document_name ?? request.document_id,
          label: t.documents_preview,
          onPreview: (request) =>
            onPreviewDocument(
              request.document_id,
              request.document_name ?? request.document_id,
            ),
        }),
      ),
      {
        id: "document",
        label: t.documents_filename,
        accessor: (request) =>
          `${request.document_name ?? request.document_id} ${request.document_category ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        required: true,
        pinned: "left",
        width: 280,
        render: (request) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="truncate text-xs text-foreground">
              {request.document_name || request.document_id}
            </span>
          </div>
        ),
      },
      {
        id: "category",
        label: t.documents_category,
        accessor: (request) => request.document_category ?? "",
        searchable: true,
        sortable: true,
        width: 200,
        render: (request) =>
          request.document_category ? (
            <span
              className="inline-flex max-w-full truncate rounded-md border border-sky-200 bg-sky-50 px-1.5 py-0.5 font-mono text-[11px] font-medium text-sky-700"
              title={translationCategoryName(request, lang, l)}
            >
              {translationCategoryName(request, lang, l)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.documents_unclassified}</span>
          ),
      },
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (request) =>
          `${request.patient_pid ?? ""} ${request.patient_name ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        width: 220,
        render: (request) =>
          request.patient_name || request.patient_pid ? (
            <div className="flex min-w-0 items-center" title={request.patient_pid ?? undefined}>
              <span className="truncate font-mono text-xs text-foreground">
                {request.patient_name ?? request.patient_pid ?? t.common_not_set}
              </span>
            </div>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (request) => request.status,
        sortable: true,
        width: 160,
        render: (request) => (
          <Badge
            variant="outline"
            className={cn("rounded-full text-[10px]", translationStatusBadge(request.status))}
          >
            {formatTranslationStatusLabel(request.status, t)}
          </Badge>
        ),
      },
      {
        id: "language",
        label: t.patients_languages,
        accessor: (request) => request.requested_language,
        searchable: true,
        sortable: true,
        width: 140,
        render: (request) => (
          <Badge
            variant="outline"
            className="rounded-full border-border/60 bg-card text-[10px] text-foreground"
          >
            {formatLanguageLabel(request.requested_language, lang)}
          </Badge>
        ),
      },
      {
        id: "requested_at",
        label: t.documents_requested,
        accessor: (request) => request.requested_at,
        filterType: "date",
        sortable: true,
        width: 158,
        render: (request) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="shrink-0 font-mono text-xs tabular-nums text-foreground">
              {formatDateTime(request.requested_at)}
            </span>
            <span className="truncate text-xs text-foreground">
              {formatDocumentSourceLabel(request.request_source, t)}
            </span>
          </div>
        ),
      },
      {
        id: "assigned",
        label: t.documents_assigned,
        accessor: (request) =>
          `${request.assigned_to_name ?? ""} ${request.translated_document_name ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        width: 120,
        render: (request) => (
          <div
            className="min-w-0 truncate text-xs text-foreground"
            title={request.translated_document_name ?? undefined}
          >
            {request.assigned_to_name ?? t.common_not_set}
          </div>
        ),
      },
      {
        id: "note",
        label: t.documents_review_notes,
        accessor: (request) => request.note ?? "",
        searchable: true,
        width: 196,
        render: (request) => (
          <span className="block truncate text-xs text-foreground">
            {request.note || t.common_not_set}
          </span>
        ),
      },
      {
        id: "actions",
        label: t.users_actions,
        accessor: () => "",
        sortable: false,
        filterType: undefined,
        width: assigneeGroups ? 240 : 180,
        render: (request) => (
          <TranslationRequestActionsCell
            request={request}
            assigneeGroups={assigneeGroups}
            canUpdateTranslation={canUpdateTranslation}
            canTakeOverAssigned={canTakeOverAssigned}
            currentUserId={currentUserId}
            lang={lang}
            onUpdateRequest={onUpdateRequest}
            t={t}
          />
        ),
      },
    ],
    [
      assigneeGroups,
      canTakeOverAssigned,
      canUpdateTranslation,
      currentUserId,
      formatDateTime,
      l,
      lang,
      onPreviewDocument,
      onUpdateRequest,
      t,
    ],
  );

  return (
    <TranslationQueueLoadingContext.Provider value={loading}>
      <DataTableSurface
        rows={translationRequestsPagination.pagedRows}
        columns={columns}
        rowId={(request) => request.id}
        defaultDensity="compact"
        dictionary={t as unknown as Record<string, string>}
        loading={loading}
        loadingState={<TabLoader />}
        emptyState={<span>{emptyText}</span>}
        tableClassName="min-h-[360px]"
        toolbarAfter={
          <DataTablePager
            pageIndex={translationRequestsPagination.pageIndex}
            pageSize={translationRequestsPagination.pageSize}
            totalPages={translationRequestsPagination.totalPages}
            totalRows={translationRequestsPagination.totalRows}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
            onPageChange={translationRequestsPagination.onPageChange}
          />
        }
        onRowClick={(request) => {
          if (request.can_open_document !== false) onOpenDocument(request.document_id);
        }}
        rowAccent={(request) => {
          if (request.status === "completed") return "bg-emerald-500";
          if (request.status === "cancelled") return "bg-rose-500";
          if (request.status === "in_progress") return "bg-sky-500";
          return "bg-amber-500";
        }}
        footer={({ filteredCount, totalCount }) => (
          <span className="flex flex-wrap items-center gap-2">
            <span className="tabular-nums">
              {filteredCount === totalCount
                ? `${totalCount}`
                : `${filteredCount} / ${totalCount}`}
            </span>
            {rows.length >= 100 ? (
              <span className="text-amber-700">{t.documents_translation_queue_truncated}</span>
            ) : null}
          </span>
        )}
      />
    </TranslationQueueLoadingContext.Provider>
  );
}

export default DocumentTranslationRequestsTable;
