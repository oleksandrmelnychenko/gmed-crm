import { useState, type FormEvent } from "react";
import { ClipboardPenLine, ListTree, LoaderCircle, Trash2 } from "lucide-react";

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
  blankSpecializationDraft,
  hasSpecializationDraftChanges,
  specializationDeLabel,
  specializationDraftPayload,
  specializationOptionLabel,
  specializationRuLabel,
  specializationToDraft,
  type SpecializationDraft,
} from "../../model/providers-page-helpers";
import type { SpecializationItem } from "../../model/types";
import { Banner, EmptyPanel, Field } from "../shared/provider-basic-primitives";

export function SpecializationManagerSheet({
  open,
  items,
  busy,
  error,
  onOpenChange,
  onCreate,
  onUpdate,
  onToggleActive,
  onDelete,
}: {
  open: boolean;
  items: SpecializationItem[];
  busy: boolean;
  error: string;
  onOpenChange: (open: boolean) => void;
  onCreate: (payload: Record<string, unknown>) => Promise<void>;
  onUpdate: (specializationId: string, payload: Record<string, unknown>) => Promise<void>;
  onToggleActive: (specializationId: string, active: boolean) => Promise<void>;
  onDelete: (specializationId: string) => Promise<void>;
}) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const [editingId, setEditingId] = useState("");
  const [draft, setDraft] = useState<SpecializationDraft>(() => blankSpecializationDraft());
  const editingItem = items.find((item) => item.id === editingId);
  const isDirty = hasSpecializationDraftChanges(draft, editingItem);

  function handleOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      setEditingId("");
      setDraft(blankSpecializationDraft());
    }
    onOpenChange(nextOpen);
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const payload = specializationDraftPayload(draft);
    if (!payload.name_en) return;

    if (editingId) {
      await onUpdate(editingId, payload);
    } else {
      await onCreate(payload);
    }
    setEditingId("");
    setDraft(blankSpecializationDraft());
  }

  function startEdit(item: SpecializationItem) {
    setEditingId(item.id);
    setDraft(specializationToDraft(item));
  }

  async function handleDelete(item: SpecializationItem) {
    const label = specializationOptionLabel(item, lang);
    if (!window.confirm(formatUiText(l("providers_specialization_delete_confirm"), { name: label }))) {
      return;
    }
    try {
      await onDelete(item.id);
      if (editingId === item.id) {
        setEditingId("");
        setDraft(blankSpecializationDraft());
      }
    } catch {
      void 0;
    }
  }

  return (
    <Sheet requireChanges={Boolean(editingId)} open={open} onOpenChange={handleOpenChange} dirty={isDirty}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <AdminSheetScaffold
          icon={ListTree}
          title={l("providers_specializations_title")}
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
                form="provider-specialization-form"
                className="h-9 rounded-lg"
                disabled={busy || !(draft.nameRu.trim() || draft.nameDe.trim())}
              >
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {editingId
                  ? l("providers_specialization_update")
                  : l("providers_specialization_create")}
              </Button>
            </SheetActionsFooter>
          }
        >
          <div className="space-y-4 p-4">
            {error ? <Banner tone="error">{error}</Banner> : null}

            <form id="provider-specialization-form" onSubmit={handleSubmit} className="space-y-3">
              <Section
                icon={ClipboardPenLine}
                title={
                  editingItem
                    ? formatUiText(l("common_edit_label"), {
                        label: specializationOptionLabel(editingItem, lang),
                      })
                    : l("providers_specialization_create")
                }
              >
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={l("providers_specialization_name_ru")} required={!draft.nameDe.trim()}>
                    <Input
                      value={draft.nameRu}
                      onChange={(event) =>
                        setDraft((current) => ({ ...current, nameRu: event.target.value }))
                      }
                      className={shellInputClassName}
                      required={!draft.nameDe.trim()}
                    />
                  </Field>
                  <Field label={l("providers_specialization_name_de")} required={!draft.nameRu.trim()}>
                    <Input
                      value={draft.nameDe}
                      onChange={(event) =>
                        setDraft((current) => ({ ...current, nameDe: event.target.value }))
                      }
                      className={shellInputClassName}
                      required={!draft.nameRu.trim()}
                    />
                  </Field>
                  <Field label={l("providers_specialization_sort_order")}>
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
                  {l("providers_specialization_active")}
                </label>
              </Section>
            </form>

            <Section icon={ListTree} title={l("providers_specializations_list")}>
              {items.length === 0 ? (
                <EmptyPanel
                  title={l("providers_specializations_title")}
                  text={l("providers_specializations_empty")}
                />
              ) : (
                <div className="space-y-2">
                  {items.map((item) => (
                    <div
                      key={item.id}
                      className="grid gap-2.5 rounded-lg border border-border bg-card/70 p-3 md:grid-cols-[minmax(0,1fr)_auto]"
                    >
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <p className="min-w-0 break-words text-sm font-semibold text-foreground">
                            {specializationOptionLabel(item, lang)}
                          </p>
                          <Badge
                            variant="outline"
                            className={cn(
                              "rounded-full px-2 py-0.5 text-[11px] font-medium",
                              activeBadgeClass(item.is_active),
                            )}
                          >
                            {item.is_active ? t.common_active : t.common_inactive}
                          </Badge>
                        </div>
                        <p className="mt-1 break-words text-xs text-muted-foreground">
                          {item.code} - {l("providers_specialization_sort_order")}: {item.sort_order}
                        </p>
                        <p className="mt-1 break-words text-xs text-muted-foreground">
                          DE: {specializationDeLabel(item) || "-"} / RU: {specializationRuLabel(item) || "-"}
                        </p>
                      </div>
                      <div className="flex flex-wrap items-center gap-2 md:justify-end">
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="h-8 rounded-lg bg-muted/20"
                          disabled={busy}
                          onClick={() => startEdit(item)}
                        >
                          {l("patients_edit")}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="h-8 rounded-lg bg-muted/20"
                          disabled={busy}
                          onClick={() => onToggleActive(item.id, !item.is_active)}
                        >
                          {item.is_active
                            ? l("providers_specialization_deactivate")
                            : l("providers_specialization_activate")}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="h-8 rounded-lg border-red-200 bg-red-50 text-red-700 hover:bg-red-100 hover:text-red-800"
                          disabled={busy}
                          onClick={() => void handleDelete(item)}
                        >
                          <Trash2 className="size-3.5" />
                          {l("providers_specialization_delete")}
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

export default SpecializationManagerSheet;
