import { useState, type FormEvent } from "react";
import { LoaderCircle, UserRoundCog, UsersRound } from "lucide-react";

import { AdminSheetScaffold, SheetActionsFooter } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Section, checkboxClass, inputClass as shellInputClassName } from "@/components/ui-shell";
import { formatUiText, useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { activeBadgeClass } from "../../appearance/providers-page-appearance";
import {
  blankStaffRoleDraft,
  hasStaffRoleDraftChanges,
  staffRoleDisplayName,
  staffRoleDraftPayload,
  staffRoleToDraft,
  type StaffRoleDraft,
} from "../../model/providers-page-helpers";
import type { ProviderStaffRoleItem } from "../../model/types";
import { Banner, EmptyPanel, Field } from "../shared/provider-basic-primitives";

export function StaffRoleManagerSheet({
  open,
  roles,
  busy,
  error,
  onOpenChange,
  onCreate,
  onUpdate,
  onToggleActive,
}: {
  open: boolean;
  roles: ProviderStaffRoleItem[];
  busy: boolean;
  error: string;
  onOpenChange: (open: boolean) => void;
  onCreate: (payload: Record<string, unknown>) => Promise<void>;
  onUpdate: (roleId: string, payload: Record<string, unknown>) => Promise<void>;
  onToggleActive: (roleId: string, active: boolean) => Promise<void>;
}) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const [editingId, setEditingId] = useState("");
  const [draft, setDraft] = useState<StaffRoleDraft>(() => blankStaffRoleDraft());
  const editingRole = roles.find((role) => role.id === editingId);
  const isDirty = hasStaffRoleDraftChanges(draft, editingRole);

  function handleOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      setEditingId("");
      setDraft(blankStaffRoleDraft());
    }
    onOpenChange(nextOpen);
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const payload = staffRoleDraftPayload(draft);
    if (!payload.name_en) return;

    if (editingId) {
      await onUpdate(editingId, payload);
    } else {
      await onCreate(payload);
    }
    setEditingId("");
    setDraft(blankStaffRoleDraft());
  }

  function startEdit(role: ProviderStaffRoleItem) {
    setEditingId(role.id);
    setDraft(staffRoleToDraft(role));
  }

  return (
    <Sheet requireChanges={Boolean(editingId)} open={open} onOpenChange={handleOpenChange} dirty={isDirty}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <AdminSheetScaffold
          icon={UsersRound}
          title={l("providers_staff_roles_title")}
          footer={
            <SheetActionsFooter>
              <Button
                type="button"
                variant="outline"
                className="h-9 rounded-lg"
                onClick={() => handleOpenChange(false)}
                disabled={busy}
              >
                {t.common_cancel}
              </Button>
              <Button
                type="submit"
                form="provider-staff-role-form"
                className="h-9 rounded-lg"
                disabled={busy || !(draft.nameRu.trim() || draft.nameDe.trim())}
              >
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {editingId ? l("providers_staff_role_update") : l("providers_staff_role_create")}
              </Button>
            </SheetActionsFooter>
          }
        >
          <div className="space-y-4 p-4">
            {error ? <Banner tone="error">{error}</Banner> : null}

            <form id="provider-staff-role-form" onSubmit={handleSubmit} className="space-y-3">
              <Section
                icon={UserRoundCog}
                title={
                  editingRole
                    ? formatUiText(l("common_edit_label"), {
                        label: staffRoleDisplayName(editingRole, lang),
                      })
                    : l("providers_staff_role_create")
                }
              >
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={l("providers_staff_role_name_ru")} required>
                    <Input
                      value={draft.nameRu}
                      onChange={(event) =>
                        setDraft((current) => ({ ...current, nameRu: event.target.value }))
                      }
                      className={shellInputClassName}
                      required
                    />
                  </Field>
                  <Field label={l("providers_staff_role_name_de")}>
                    <Input
                      value={draft.nameDe}
                      onChange={(event) =>
                        setDraft((current) => ({ ...current, nameDe: event.target.value }))
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={l("providers_staff_role_sort_order")}>
                    <Input
                      type="number"
                      min="0"
                      value={draft.sortOrder}
                      onChange={(event) =>
                        setDraft((current) => ({ ...current, sortOrder: event.target.value }))
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                </div>
                <label className="mt-3 flex items-center gap-2 text-sm text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={draft.isActive}
                    onChange={(event) =>
                      setDraft((current) => ({ ...current, isActive: event.target.checked }))
                    }
                    className={checkboxClass}
                  />
                  {l("providers_staff_role_active")}
                </label>
              </Section>
            </form>

            <Section icon={UsersRound} title={l("providers_staff_roles_list")}>
              {roles.length === 0 ? (
                <EmptyPanel
                  title={l("providers_staff_roles_title")}
                  text={l("providers_staff_roles_empty")}
                />
              ) : (
                <div className="space-y-2">
                  {roles.map((role) => (
                    <div
                      key={role.id}
                      className="grid gap-2.5 rounded-lg border border-border bg-card/70 p-3 md:grid-cols-[minmax(0,1fr)_auto]"
                    >
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <p className="min-w-0 break-words text-sm font-semibold text-foreground">
                            {staffRoleDisplayName(role, lang)}
                          </p>
                          <Badge
                            variant="outline"
                            className={cn(
                              "rounded-full px-2 py-0.5 text-[11px] font-medium",
                              activeBadgeClass(role.is_active),
                            )}
                          >
                            {role.is_active ? t.common_active : t.common_inactive}
                          </Badge>
                        </div>
                        <p className="mt-1 break-words text-xs text-muted-foreground">
                          {role.code} - {l("providers_staff_role_sort_order")}: {role.sort_order}
                        </p>
                        <p className="mt-1 break-words text-xs text-muted-foreground">
                          DE: {role.name_de || "-"} / RU: {role.name_ru || "-"}
                        </p>
                      </div>
                      <div className="flex flex-wrap items-center gap-2 md:justify-end">
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="h-8 rounded-lg bg-muted/20"
                          disabled={busy}
                          onClick={() => startEdit(role)}
                        >
                          {l("patients_edit")}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="h-8 rounded-lg bg-muted/20"
                          disabled={busy}
                          onClick={() => onToggleActive(role.id, !role.is_active)}
                        >
                          {role.is_active
                            ? l("providers_staff_role_deactivate")
                            : l("providers_staff_role_activate")}
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </Section>
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}

export default StaffRoleManagerSheet;
