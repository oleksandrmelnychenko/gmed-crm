import { useMemo } from "react";
import { BadgeCheck, Pencil, Plus, Trash2, UsersRound } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { useProviderListLabels } from "../../model/list-model";
import {
  contactSummary,
  useProvidersPageLanguageHelpers,
} from "../../model/providers-page-helpers";
import type {
  ProviderDetail,
  ProviderStaff,
  ProviderStaffRoleItem,
} from "../../model/types";

const staffRowId = (staff: ProviderStaff) => staff.id;

export function StaffSection({
  detail,
  busy,
  staffRoles,
  canManage,
  onManageRoles,
  onNew,
  onOpen,
  onEdit,
  onDelete,
}: {
  detail: ProviderDetail;
  busy: boolean;
  staffRoles: ProviderStaffRoleItem[];
  canManage: boolean;
  onManageRoles?: () => void;
  onNew: () => void;
  onOpen: (staff: ProviderStaff) => void;
  onEdit: (staff: ProviderStaff) => void;
  onDelete: (staffId: string, staffName: string) => void;
}) {
  const { staffRoleLabel } = useProvidersPageLanguageHelpers();
  const { humanizeCode } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  const staffColumns = useMemo<ColumnDef<ProviderStaff>[]>(
    () => [
      {
        id: "name",
        label: t.users_name,
        accessor: (staff) => staff.display_name,
        sortable: true,
        searchable: true,
        required: true,
        width: 220,
        render: (staff) => (
          <span className="block truncate font-mono text-xs font-medium text-foreground">
            {staff.display_name}
          </span>
        ),
      },
      {
        id: "role",
        label: t.users_role,
        accessor: (staff) => staffRoleLabel(staff.role, staffRoles, lang),
        sortable: true,
        width: 180,
        render: (staff) => (
          <Badge variant="outline" className="rounded-full font-mono text-[10px]">
            {staffRoleLabel(staff.role, staffRoles, lang)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (staff) => humanizeCode(staff.status),
        sortable: true,
        width: 140,
        render: (staff) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px]",
              staff.status === "active"
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-border bg-muted/40 text-muted-foreground",
            )}
          >
            {humanizeCode(staff.status)}
          </Badge>
        ),
      },
      {
        id: "department",
        label: t.uiText["providers_staff_department"] ?? "providers_staff_department",
        accessor: (staff) => staff.department ?? "",
        searchable: true,
        width: 170,
        render: (staff) =>
          staff.department ? (
            <span className="block truncate text-xs text-foreground">{staff.department}</span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "contacts",
        label: t.uiText["providers_contacts"] ?? "providers_contacts",
        accessor: (staff) => contactSummary(staff.contacts),
        searchable: true,
        width: 240,
        render: (staff) => {
          const contacts = contactSummary(staff.contacts);
          return contacts ? (
            <span className="block truncate font-mono text-xs text-muted-foreground" title={contacts}>
              {contacts}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
      {
        id: "notes",
        label: t.uiText["providers_staff_notes"] ?? "providers_staff_notes",
        accessor: (staff) => staff.notes ?? "",
        searchable: true,
        width: 240,
        render: (staff) => (
          <span
            className="block truncate text-xs text-muted-foreground"
            title={staff.notes ?? undefined}
          >
            {staff.notes || t.common_not_set}
          </span>
        ),
      },
    ],
    [humanizeCode, lang, staffRoleLabel, staffRoles, t],
  );

  return (
    <DataTableSurface
      rows={detail.staff}
      columns={staffColumns}
      rowId={staffRowId}
      dictionary={t as unknown as Record<string, string>}
      onRowClick={(staff) => onOpen(staff)}
      emptyState={
        <div className="px-4 py-6 text-center text-sm text-muted-foreground">
          {l("providers_no_staff")}
        </div>
      }
      toolbarStart={
        <>
          <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
            <SectionHeading icon={UsersRound}>{l("providers_staff")}</SectionHeading>
          </span>
          {canManage ? (
            <>
              <Button
                type="button"
                size="sm"
                className="h-8 shrink-0 self-center rounded-lg"
                onClick={onNew}
              >
                <Plus className="size-3.5" />
                {l("providers_staff_new")}
              </Button>
              {onManageRoles ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 shrink-0 self-center rounded-lg"
                  onClick={onManageRoles}
                >
                  <BadgeCheck className="size-3.5" />
                  {l("providers_staff_roles_manage")}
                </Button>
              ) : null}
            </>
          ) : null}
          <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
        </>
      }
      rowActions={
        canManage
          ? (staff) => (
              <div className="flex items-center gap-1">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                  onClick={() => onEdit(staff)}
                  aria-label={l("patients_edit")}
                  title={l("patients_edit")}
                >
                  <Pencil className="size-3.5" />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-rose-600 hover:bg-rose-50 hover:text-rose-700"
                  disabled={busy}
                  onClick={() => onDelete(staff.id, staff.display_name)}
                  aria-label={l("patients_delete")}
                  title={l("patients_delete")}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
            )
          : undefined
      }
      rowActionsWidth={100}
    />
  );
}
