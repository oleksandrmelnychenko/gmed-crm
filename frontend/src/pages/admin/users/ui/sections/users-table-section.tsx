import { useMemo } from "react";
import {
  KeyRound,
  LogOut,
  Mail,
  Pencil,
  Search,
  Unlock,
  UserRoundCheck,
  UserRoundX,
  UsersRound,
} from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DEFAULT_DATA_TABLE_PAGE_SIZE } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  ADMIN_USER_ROLE_KEYS,
  getAdminUserActions,
  isAdminUserLocked,
  isAdminUserLoginPaused,
} from "@/pages/admin-users.helpers";

import {
  ROLE_COLORS,
  formatUserDate,
  formatUserDateTime,
  initials,
  type AdminUser,
} from "../../model/users-model";

export type AdminUserActions = ReturnType<typeof getAdminUserActions>;

export interface UsersTableSectionProps {
  filtered: AdminUser[];
  tableFilteredCount: number | null;
  search: string;
  editUserId: string | null;
  unlockingUserId: string | null;
  revokingUserId: string | null;
  togglingActiveUserId: string | null;
  roleLabel: (role: string) => string;
  actionsFor: (user: AdminUser) => AdminUserActions;
  onSearchChange: (value: string) => void;
  onFilteredCountChange: (count: number) => void;
  onOpenEdit: (user: AdminUser) => void;
  onUnlockUser: (user: AdminUser) => void;
  onRequestRevokeSessions: (user: AdminUser) => void;
  onRequestToggleActive: (user: AdminUser) => void;
}

export function UsersTableSection({
  filtered,
  tableFilteredCount,
  search,
  editUserId,
  unlockingUserId,
  revokingUserId,
  togglingActiveUserId,
  roleLabel,
  actionsFor,
  onSearchChange,
  onFilteredCountChange,
  onOpenEdit,
  onUnlockUser,
  onRequestRevokeSessions,
  onRequestToggleActive,
}: UsersTableSectionProps) {
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;

  const columns = useMemo<ColumnDef<AdminUser>[]>(
    () => [
      {
        id: "name",
        label: t.users_name,
        accessor: (user) => user.name,
        searchable: true,
        required: true,
        pinned: "left",
        width: 260,
        render: (user) => (
          <div className="flex min-w-0 items-center gap-3">
            <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-[11px] font-medium text-muted-foreground">
              {initials(user.name)}
            </div>
            <span className="truncate text-xs font-medium text-foreground">
              {user.name}
            </span>
          </div>
        ),
      },
      {
        id: "email",
        label: t.users_email,
        accessor: (user) => user.email,
        searchable: true,
        required: true,
        width: 280,
        render: (user) => (
          <span className="flex min-w-0 items-center gap-1.5 text-xs text-foreground">
            <Mail className="size-3.5 shrink-0 text-foreground/70" />
            <span className="truncate">{user.email}</span>
          </span>
        ),
      },
      {
        id: "role",
        label: t.users_role,
        accessor: (user) => roleLabel(user.role),
        filterType: "enum",
        filterOptions: ADMIN_USER_ROLE_KEYS.map((role) => ({
          value: roleLabel(role),
          label: roleLabel(role),
        })),
        searchable: true,
        sortable: true,
        width: 190,
        render: (user) => (
          <Badge
            className={cn(
              "font-medium",
              ROLE_COLORS[user.role] ?? ROLE_COLORS.it_admin,
            )}
          >
            {roleLabel(user.role)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (user) => user.is_active,
        filterType: "boolean",
        sortable: true,
        width: 210,
        render: (user) => {
          const locked = isAdminUserLocked(user);
          const paused = !locked && user.is_active && isAdminUserLoginPaused(user);
          return (
            <div className="flex flex-wrap items-center gap-1">
              <Badge
                variant="outline"
                title={
                  locked && user.locked_until
                    ? `${t.users_locked_until} ${formatUserDateTime(user.locked_until)}`
                    : undefined
                }
                className={cn(
                  "rounded-full",
                  locked
                    ? "border-red-300 bg-red-50 text-red-700"
                    : user.is_active
                      ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                      : "border-border/60 bg-muted/25 text-muted-foreground",
                )}
              >
                <span
                  aria-hidden
                  className={cn(
                    "size-1.5 rounded-full",
                    locked
                      ? "bg-red-600"
                      : user.is_active
                        ? "bg-emerald-500"
                        : "bg-muted-foreground/45",
                  )}
                />
                {locked
                  ? t.users_locked
                  : user.is_active
                    ? t.users_active
                    : t.users_inactive}
              </Badge>
              {paused && user.login_paused_until ? (
                <Badge
                  variant="outline"
                  title={t.users_login_paused_hint}
                  className="h-auto max-w-full flex-wrap justify-start whitespace-normal rounded-xl border-amber-300 bg-amber-50 text-left text-amber-800"
                  data-testid="login-paused"
                >
                  <span>{t.users_login_paused_until}</span>{" "}
                  <span className="whitespace-nowrap tabular-nums">
                    {formatUserDateTime(user.login_paused_until)}
                  </span>
                </Badge>
              ) : null}
              {user.password_reset_required ? (
                <Badge
                  variant="outline"
                  className="rounded-full border-amber-300 bg-amber-50 text-amber-800"
                  data-testid="password-reset-required"
                >
                  <KeyRound className="size-3" />
                  {t.users_password_reset_required_badge}
                </Badge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "totp",
        label: t.users_totp,
        accessor: (user) => user.totp_enrolled,
        filterType: "boolean",
        sortable: true,
        width: 150,
        render: (user) => (
          <span
            className={cn(
              "text-xs",
              user.totp_enrolled ? "text-emerald-700" : "text-muted-foreground",
            )}
          >
            {user.totp_enrolled ? t.users_totp_enrolled : t.users_totp_missing}
          </span>
        ),
      },
      {
        id: "last_login_at",
        label: t.users_last_login,
        accessor: (user) => user.last_login_at ?? "",
        filterType: "date",
        sortable: true,
        width: 170,
        render: (user) => (
          <span className="text-xs tabular-nums text-foreground">
            {user.last_login_at ? (
              formatUserDateTime(user.last_login_at)
            ) : (
              <span className="text-muted-foreground">{t.users_never_logged_in}</span>
            )}
          </span>
        ),
      },
      {
        id: "active_sessions",
        label: t.users_sessions,
        accessor: (user) => user.active_sessions,
        filterType: "number",
        sortable: true,
        width: 110,
        render: (user) => (
          <span className="text-xs tabular-nums text-foreground">
            {user.active_sessions}
          </span>
        ),
      },
      {
        id: "created_at",
        label: t.users_created,
        accessor: (user) => user.created_at,
        filterType: "date",
        sortable: true,
        width: 170,
        render: (user) => (
          <span className="text-xs tabular-nums text-foreground">
            {formatUserDate(user.created_at)}
          </span>
        ),
      },
    ],
    [roleLabel, t],
  );

  return (
    <AdminTableCard
      title={t.users_title}
      icon={UsersRound}
      description={t.users_subtitle}
      count={tableFilteredCount ?? filtered.length}
      className="overflow-hidden"
    >
      <DataTableSurface
        rows={filtered}
        onFilteredCountChange={onFilteredCountChange}
        pagination={{ pageSize: DEFAULT_DATA_TABLE_PAGE_SIZE, resetKey: search }}
        columns={columns}
        mobilePrimaryColumnId="name"
        mobileDetailColumnIds={[
          "email",
          "role",
          "status",
          "totp",
          "last_login_at",
          "active_sessions",
        ]}
        toolbarStart={
          <ToolbarField
            label={t.common_search}
            className="w-full min-w-0 flex-1 sm:min-w-[220px] sm:max-w-sm"
          >
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                placeholder={t.common_search}
                value={search}
                onChange={(e) => onSearchChange(e.target.value)}
                className="h-10 w-full rounded-md bg-field pl-8 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-xs"
              />
            </div>
          </ToolbarField>
        }
        defaultDensity="compact"
        rowsGrowWithContent
        defaultFrozenColumns={["name"]}
        defaultSort={[{ field: "created_at", dir: "desc" }]}
        dictionary={tr}
        emptyState={
          <span className="text-sm text-muted-foreground">
            {search ? t.users_empty_no_results : t.users_empty_no_users}
          </span>
        }
        rowId={(user) => user.id}
        activeRowId={editUserId}
        onRowClick={onOpenEdit}
        rowActions={(user) => {
          const actions = actionsFor(user);
          return (
            <>
              {actions.isLocked || actions.isLoginPaused ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-10 min-h-10 min-w-10 rounded-full text-muted-foreground hover:bg-amber-50 hover:text-amber-700 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                  disabled={unlockingUserId === user.id || !actions.canUnlock}
                  onClick={() => onUnlockUser(user)}
                  aria-label={t.users_unlock}
                  title={t.users_unlock}
                >
                  <Unlock className="size-4 lg:pointer-fine:size-3.5" />
                </Button>
              ) : null}
              {user.active_sessions > 0 ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-10 min-h-10 min-w-10 rounded-full text-muted-foreground hover:bg-amber-50 hover:text-amber-700 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                  disabled={revokingUserId === user.id || !actions.canRevokeSessions}
                  onClick={() => onRequestRevokeSessions(user)}
                  aria-label={t.users_revoke_sessions}
                  title={t.users_revoke_sessions}
                >
                  <LogOut className="size-4 lg:pointer-fine:size-3.5" />
                </Button>
              ) : null}
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="size-10 min-h-10 min-w-10 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7"
                disabled={!actions.canEdit}
                onClick={() => onOpenEdit(user)}
                aria-label={t.patients_edit}
                title={actions.canEdit ? t.patients_edit : t.users_ceo_managed_by_ceo_only}
              >
                <Pencil className="size-4 lg:pointer-fine:size-3.5" />
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className={cn(
                  "size-10 min-h-10 min-w-10 rounded-full text-muted-foreground pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7",
                  user.is_active
                    ? "hover:bg-rose-50 hover:text-rose-600"
                    : "hover:bg-emerald-50 hover:text-emerald-700",
                )}
                disabled={
                  togglingActiveUserId === user.id ||
                  (user.is_active ? !actions.canDeactivate : !actions.canActivate)
                }
                onClick={() => onRequestToggleActive(user)}
                aria-label={user.is_active ? t.users_deactivate : t.users_activate}
                title={user.is_active ? t.users_deactivate : t.users_activate}
              >
                {user.is_active ? (
                  <UserRoundX className="size-4 lg:pointer-fine:size-3.5" />
                ) : (
                  <UserRoundCheck className="size-4 lg:pointer-fine:size-3.5" />
                )}
              </Button>
            </>
          );
        }}
        rowActionsWidth={148}
        tableClassName="md:min-h-[420px]"
        footer={({ filteredCount, totalCount }) => (
          <span className="tabular-nums">
            {filteredCount === totalCount
              ? `${totalCount}`
              : `${filteredCount} / ${totalCount}`}{" "}
            {t.users_title.toLowerCase()}
          </span>
        )}
      />
    </AdminTableCard>
  );
}
