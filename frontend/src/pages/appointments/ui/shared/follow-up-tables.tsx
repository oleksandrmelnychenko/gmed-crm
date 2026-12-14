import { BellRing, ListChecks, type LucideIcon } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { useMemo, type ReactNode } from "react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import {
  CLOSED_WITHOUT_COMPLETION_BADGE_CLASS,
  useClosureLabels,
} from "@/pages/appointments/model/closure";
import { EmptyCell } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { localizeTaskNote, localizeTaskTitle } from "@/lib/task-labels";
import { cn } from "@/lib/utils";

import {
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import { useAppointmentFormatters } from "@/pages/appointments/model/runtime-formatters";
import type { ReminderEntry, TaskEntry } from "@/pages/appointments/model/types";

function taskStatusChipClass(status: string) {
  switch (status) {
    case "completed":
      return "border-emerald-200 bg-emerald-50 text-emerald-700";
    case "in_progress":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "cancelled":
      return "border-slate-200 bg-slate-100 text-slate-600";
    default:
      return "border-amber-200 bg-amber-50 text-amber-700";
  }
}

function taskPriorityChipClass(priority: string) {
  switch (priority) {
    case "urgent":
      return "border-rose-200 bg-rose-50 text-rose-700";
    case "high":
      return "border-orange-200 bg-orange-50 text-orange-700";
    case "low":
      return "border-slate-200 bg-slate-100 text-slate-600";
    default:
      return "border-border/60 bg-muted/25 text-foreground";
  }
}

const getRowId = <T extends { id: string }>(item: T) => item.id;

function followUpTableToolbarStart(
  icon: LucideIcon,
  title: string | undefined,
  extra?: ReactNode,
) {
  if (!title && !extra) return undefined;
  return (
    <>
      {title ? (
        <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
          <SectionHeading icon={icon}>{title}</SectionHeading>
        </span>
      ) : null}
      {extra}
      <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
    </>
  );
}

function followUpTablePager(
  pagination: ReturnType<typeof useDataTablePagination>,
  tr: Record<string, string>,
) {
  return (
    <DataTablePager
      pageIndex={pagination.pageIndex}
      pageSize={pagination.pageSize}
      totalPages={pagination.totalPages}
      totalRows={pagination.totalRows}
      previousLabel={tr.pagination_previous}
      nextLabel={tr.pagination_next}
      onPageChange={pagination.onPageChange}
    />
  );
}

export function AppointmentRemindersTable({
  reminders,
  title,
  emptyText,
  toolbarExtra,
  rowActions,
  rowActionsWidth,
}: {
  reminders: readonly ReminderEntry[];
  title?: string;
  emptyText: string;
  toolbarExtra?: ReactNode;
  rowActions?: (item: ReminderEntry) => ReactNode;
  rowActionsWidth?: number;
}) {
  const { appointmentText } = useAppointmentLabels();
  const { formatAppointmentDateTimeLabel } = useAppointmentFormatters();
  const { closedWithoutCompletionLabel } = useClosureLabels();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const pagination = useDataTablePagination(
    reminders as ReminderEntry[],
    reminders.map((item) => item.id).join(":"),
  );
  const columns = useMemo<ColumnDef<ReminderEntry>[]>(
    () => [
      {
        id: "title",
        label: tr.appointments_title_col ?? tr.appointments_title,
        accessor: (item) => localizeTaskTitle(item.title, lang),
        filterType: "text",
        sortable: true,
        required: true,
        width: 300,
        render: (item) => (
          <span
            className={cn(
              "block truncate text-xs font-medium text-foreground",
              item.is_completed && "text-muted-foreground line-through",
            )}
            title={localizeTaskTitle(item.title, lang)}
          >
            {localizeTaskTitle(item.title, lang)}
          </span>
        ),
      },
      {
        id: "user",
        label: appointmentText("patients_owner"),
        accessor: (item) => item.user_name,
        filterType: "text",
        sortable: true,
        width: 190,
        render: (item) => (
          <span className="block truncate font-mono text-xs text-foreground">
            {item.user_name}
          </span>
        ),
      },
      {
        id: "remind_at",
        label: tr.appointments_date,
        accessor: (item) => item.remind_at,
        filterType: "date",
        sortable: true,
        width: 170,
        render: (item) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {formatAppointmentDateTimeLabel(item.remind_at)}
          </span>
        ),
      },
      {
        id: "status",
        label: tr.users_status,
        accessor: (item) =>
          closedWithoutCompletionLabel(item)
          ?? (item.is_completed ? tr.common_completed : tr.common_pending),
        filterType: "enum",
        filterOptions: [
          { value: tr.common_completed, label: tr.common_completed },
          { value: tr.common_pending, label: tr.common_pending },
        ],
        sortable: true,
        width: 140,
        render: (item) => closedWithoutCompletionLabel(item) ? (
          <span className={CLOSED_WITHOUT_COMPLETION_BADGE_CLASS}>
            {closedWithoutCompletionLabel(item)}
          </span>
        ) : (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px]",
              item.is_completed
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-amber-200 bg-amber-50 text-amber-700",
            )}
          >
            {item.is_completed ? tr.common_completed : tr.common_pending}
          </Badge>
        ),
      },
      {
        id: "description",
        label: tr.contracts_notes,
        accessor: (item) => localizeTaskNote(item.description, lang),
        filterType: "text",
        width: 300,
        render: (item) => (
          <span
            className="block truncate text-xs text-foreground"
            title={localizeTaskNote(item.description, lang) || undefined}
          >
            {localizeTaskNote(item.description, lang).trim() || tr.common_not_set}
          </span>
        ),
      },
    ],
    [
      appointmentText,
      closedWithoutCompletionLabel,
      formatAppointmentDateTimeLabel,
      lang,
      tr,
    ],
  );

  return (
    <DataTableSurface
      rows={pagination.pagedRows}
      columns={columns}
      rowId={getRowId}
      dictionary={tr}
      emptyState={<EmptyCell>{emptyText}</EmptyCell>}
      toolbarStart={followUpTableToolbarStart(BellRing, title, toolbarExtra)}
      toolbarAfter={followUpTablePager(pagination, tr)}
      rowActions={rowActions}
      rowActionsWidth={rowActionsWidth}
    />
  );
}

export function AppointmentTasksTable({
  tasks,
  title,
  emptyText,
  toolbarExtra,
  rowActions,
  rowActionsWidth,
}: {
  tasks: readonly TaskEntry[];
  title?: string;
  emptyText: string;
  toolbarExtra?: ReactNode;
  rowActions?: (item: TaskEntry) => ReactNode;
  rowActionsWidth?: number;
}) {
  const { appointmentText, roleLabel, taskPriorityLabel, taskStatusLabel } = useAppointmentLabels();
  const { formatAppointmentDateTimeLabel } = useAppointmentFormatters();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const pagination = useDataTablePagination(
    tasks as TaskEntry[],
    tasks.map((item) => item.id).join(":"),
  );
  const columns = useMemo<ColumnDef<TaskEntry>[]>(
    () => [
      {
        id: "title",
        label: tr.appointments_title_col ?? tr.appointments_title,
        accessor: (item) => localizeTaskTitle(item.title, lang),
        filterType: "text",
        sortable: true,
        required: true,
        width: 300,
        render: (item) => (
          <span
            className={cn(
              "block truncate text-xs font-medium text-foreground",
              item.status === "completed" && "text-muted-foreground line-through",
            )}
            title={localizeTaskTitle(item.title, lang)}
          >
            {localizeTaskTitle(item.title, lang)}
          </span>
        ),
      },
      {
        id: "assignee",
        label: appointmentText("patients_owner"),
        accessor: (item) =>
          `${item.assigned_to_name} · ${roleLabel(item.assigned_to_role)}`,
        filterType: "text",
        sortable: true,
        width: 230,
        render: (item) => (
          <span className="block truncate font-mono text-xs text-foreground">
            {item.assigned_to_name} · {roleLabel(item.assigned_to_role)}
          </span>
        ),
      },
      {
        id: "status",
        label: tr.users_status,
        accessor: (item) => taskStatusLabel(item.status),
        filterType: "enum",
        filterOptions: (rows) =>
          [...new Set(rows.map((item) => taskStatusLabel(item.status)))].map(
            (label) => ({ value: label, label }),
          ),
        sortable: true,
        width: 140,
        render: (item) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px]",
              taskStatusChipClass(item.status),
            )}
          >
            {taskStatusLabel(item.status)}
          </Badge>
        ),
      },
      {
        id: "priority",
        label: appointmentText("patients_priority"),
        accessor: (item) => taskPriorityLabel(item.priority),
        filterType: "enum",
        filterOptions: (rows) =>
          [...new Set(rows.map((item) => taskPriorityLabel(item.priority)))].map(
            (label) => ({ value: label, label }),
          ),
        sortable: true,
        width: 130,
        render: (item) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px]",
              taskPriorityChipClass(item.priority),
            )}
          >
            {taskPriorityLabel(item.priority)}
          </Badge>
        ),
      },
      {
        id: "due_date",
        label: appointmentText("patients_due_date"),
        accessor: (item) => item.due_date ?? "",
        filterType: "date",
        sortable: true,
        width: 170,
        render: (item) =>
          item.due_date ? (
            <span className="font-mono text-xs tabular-nums text-foreground">
              {formatAppointmentDateTimeLabel(item.due_date)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{tr.common_not_set}</span>
          ),
      },
      {
        id: "description",
        label: tr.contracts_notes,
        accessor: (item) => localizeTaskNote(item.description, lang),
        filterType: "text",
        width: 300,
        render: (item) => (
          <span
            className="block truncate text-xs text-foreground"
            title={localizeTaskNote(item.description, lang) || undefined}
          >
            {localizeTaskNote(item.description, lang).trim() || tr.common_not_set}
          </span>
        ),
      },
    ],
    [
      appointmentText,
      formatAppointmentDateTimeLabel,
      lang,
      roleLabel,
      taskPriorityLabel,
      taskStatusLabel,
      tr,
    ],
  );

  return (
    <DataTableSurface
      rows={pagination.pagedRows}
      columns={columns}
      rowId={getRowId}
      dictionary={tr}
      emptyState={<EmptyCell>{emptyText}</EmptyCell>}
      toolbarStart={followUpTableToolbarStart(ListChecks, title, toolbarExtra)}
      toolbarAfter={followUpTablePager(pagination, tr)}
      rowActions={rowActions}
      rowActionsWidth={rowActionsWidth}
    />
  );
}
