import { useMemo } from "react";
import { MessagesSquare } from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";

import { compactDateTime } from "../../model/list-model";
import {
  interactionNoteLabel,
  useProvidersPageLanguageHelpers,
} from "../../model/providers-page-helpers";
import type { ProviderDetail } from "../../model/types";

type InteractionRow = ProviderDetail["interactions"][number];

const interactionRowId = (item: InteractionRow) => item.id;

export function InteractionHistorySection({
  detail,
}: {
  detail: ProviderDetail;
}) {
  const {
    interactionKindLabel,
    interactionStatusLabel,
    interactionTypeLabel,
  } = useProvidersPageLanguageHelpers();
  const { lang, t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const pagination = useDataTablePagination(
    detail.interactions,
    detail.interactions.map((item) => item.id).join(":"),
  );

  const columns = useMemo<ColumnDef<InteractionRow>[]>(
    () => [
      {
        id: "occurred_at",
        label: t.appointments_date,
        accessor: (item) => item.occurred_at,
        sortable: true,
        filterType: "date",
        required: true,
        width: 160,
        render: (item) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {compactDateTime(item.occurred_at, t.common_not_set)}
          </span>
        ),
      },
      {
        id: "title",
        label: t.appointments_title_col,
        accessor: (item) => item.title,
        sortable: true,
        searchable: true,
        width: 260,
        render: (item) => (
          <span className="block truncate text-xs font-medium text-foreground" title={item.title}>
            {item.title}
          </span>
        ),
      },
      {
        id: "kind",
        label: t.providers_type,
        accessor: (item) => interactionKindLabel(item.kind, t),
        sortable: true,
        width: 200,
        render: (item) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <Badge variant="outline" className="rounded-full font-mono text-[10px]">
              {interactionKindLabel(item.kind, t)}
            </Badge>
            {item.appointment_type ? (
              <Badge
                variant="outline"
                className="rounded-full border-violet-200 bg-violet-50 font-mono text-[10px] text-violet-700"
              >
                {interactionTypeLabel(item.appointment_type, t)}
              </Badge>
            ) : null}
          </div>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (item) => interactionStatusLabel(item.status, t),
        sortable: true,
        width: 150,
        render: (item) => (
          <Badge variant="outline" className="rounded-full font-mono text-[10px]">
            {interactionStatusLabel(item.status, t)}
          </Badge>
        ),
      },
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (item) => `${item.patient_name} ${item.patient_id}`,
        searchable: true,
        sortable: true,
        width: 210,
        render: (item) => (
          <span
            className="block truncate font-mono text-xs text-foreground"
            title={item.patient_id}
          >
            {item.patient_name}
          </span>
        ),
      },
      {
        id: "doctor",
        label: t.uiText.providers_doctor ?? "providers_doctor",
        accessor: (item) => item.doctor_name ?? "",
        searchable: true,
        width: 190,
        render: (item) =>
          item.doctor_name ? (
            <span className="block truncate font-mono text-xs text-foreground">
              {item.doctor_name}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "notes",
        label: t.uiText.patients_note ?? "patients_note",
        accessor: (item) => interactionNoteLabel(item.notes, lang) ?? "",
        searchable: true,
        width: 260,
        render: (item) => {
          const notes = interactionNoteLabel(item.notes, lang);
          return notes ? (
            <span className="block truncate text-xs text-muted-foreground" title={notes}>
              {notes}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
    ],
    [interactionKindLabel, interactionStatusLabel, interactionTypeLabel, lang, t],
  );

  return (
    <DataTableSurface
      rows={pagination.pagedRows}
      columns={columns}
      rowId={interactionRowId}
      dictionary={t as unknown as Record<string, string>}
      emptyState={
        <div className="px-4 py-6 text-center text-sm text-muted-foreground">
          {t.providers_no_activity}
        </div>
      }
      toolbarStart={
        <>
          <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
            <SectionHeading icon={MessagesSquare}>
              {l("providers_interaction_history")}
            </SectionHeading>
          </span>
          <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
        </>
      }
      toolbarAfter={
        <DataTablePager
          pageIndex={pagination.pageIndex}
          pageSize={pagination.pageSize}
          totalPages={pagination.totalPages}
          totalRows={pagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={pagination.onPageChange}
        />
      }
    />
  );
}
