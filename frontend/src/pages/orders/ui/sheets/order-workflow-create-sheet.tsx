import { useEffect, useMemo, useState, type FormEvent } from "react";
import { ListChecks, ListPlus, UserRoundCheck } from "lucide-react";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Field,
  Section as FormSection,
  inputClass as inputClassName,
  selectClass as selectClassName,
} from "@/components/ui-shell";
import { berlinLocalInputToIso } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import {
  createWorkflowChecklistItem,
  fetchBillingWorkflowOwners,
} from "../../data/order-api";
import { runWithFinally } from "../../model/async-task";
import {
  blankWorkflowChecklistForm,
  optString,
  workflowChecklistErrorText,
} from "../../model/order-model";
import { createOrderPageLabels } from "../../model/orders-page-helpers";
import type {
  PatientAssignmentOption,
  WorkflowChecklistFormState,
} from "../../model/types";

export type OrderWorkflowCreateSheetProps = {
  open: boolean;
  orderId: string | null;
  activeWorkflowAssignments: PatientAssignmentOption[];
  currentUserId: string | null;
  onClose: () => void;
  onCreated: () => void;
};

const WORKFLOW_PRIORITIES = ["low", "normal", "high", "urgent"] as const;

export function OrderWorkflowCreateSheet(props: OrderWorkflowCreateSheetProps) {
  if (!props.open) return null;
  return (
    <OrderWorkflowCreateSheetContent
      key={props.orderId ?? "workflow"}
      orderId={props.orderId}
      activeWorkflowAssignments={props.activeWorkflowAssignments}
      currentUserId={props.currentUserId}
      onClose={props.onClose}
      onCreated={props.onCreated}
    />
  );
}

function OrderWorkflowCreateSheetContent({
  orderId,
  activeWorkflowAssignments,
  currentUserId,
  onClose,
  onCreated,
}: Omit<OrderWorkflowCreateSheetProps, "open">) {
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const { l, priorityLabel, roleLabel } = labels;

  const preferredAssignee = useMemo(
    () =>
      activeWorkflowAssignments.find((item) => item.user_id === currentUserId)
        ?.user_id ??
      activeWorkflowAssignments.find((item) => item.user_role !== "patient")
        ?.user_id ??
      "",
    [activeWorkflowAssignments, currentUserId],
  );

  const [form, setForm] = useState<Omit<WorkflowChecklistFormState, "ownerUserId">>(() => {
    const blank = blankWorkflowChecklistForm();
    return { itemText: blank.itemText, priority: blank.priority, dueDate: blank.dueDate };
  });
  const [selectedOwnerUserId, setSelectedOwnerUserId] = useState<string | null>(null);
  const ownerUserId = selectedOwnerUserId ?? preferredAssignee;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [billingWorkflowOwners, setBillingWorkflowOwners] = useState<
    { id: string; name: string; role: string }[] | null
  >(null);

  useEffect(() => {
    let active = true;
    fetchBillingWorkflowOwners()
      .then((owners) => {
        if (active) setBillingWorkflowOwners(owners);
      })
      .catch(() => {
        if (active) setBillingWorkflowOwners([]);
      });
    return () => {
      active = false;
    };
  }, []);

  const workflowOwnerOptions = useMemo(() => {
    const staff: Array<{ user_id: string; user_name: string; user_role: string }> = [];
    const seen = new Set<string>();
    for (const item of activeWorkflowAssignments) {
      if (item.user_role === "patient" || seen.has(item.user_id)) continue;
      seen.add(item.user_id);
      staff.push({
        user_id: item.user_id,
        user_name: item.user_name,
        user_role: item.user_role,
      });
    }
    for (const owner of billingWorkflowOwners ?? []) {
      if (!seen.has(owner.id)) {
        seen.add(owner.id);
        staff.push({
          user_id: owner.id,
          user_name: owner.name,
          user_role: owner.role,
        });
      }
    }
    return staff;
  }, [activeWorkflowAssignments, billingWorkflowOwners]);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!orderId || !form.itemText.trim()) {
      setError(l("orders_error_checklist_item_text_required"));
      return;
    }

    setBusy(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          await createWorkflowChecklistItem(orderId, {
            item_text: form.itemText.trim(),
            owner_user_id: optString(ownerUserId),
            priority: form.priority,
            due_date: form.dueDate ? berlinLocalInputToIso(form.dueDate) : null,
          });
          onClose();
          onCreated();
        } catch (err) {
          setError(
            workflowChecklistErrorText(err, {
              fallback: l("orders_error_create_checklist_item"),
              forbidden: l("orders_checklist_action_forbidden"),
            }),
          );
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <Sheet
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 sm:max-w-[760px]"
      >
        <form className="flex h-full flex-col" onSubmit={handleSubmit}>
          <AdminSheetScaffold
            icon={ListPlus}
            title={l("orders_neuer_workflow_punkt")}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={l("orders_punkt_hinzufugen")}
                submittingLabel={l("orders_wird_hinzugefugt")}
                submitting={busy}
                submitDisabled={!form.itemText.trim()}
                error={error}
                onCancel={onClose}
              />
            }
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
          >
            <FormSection icon={ListChecks} title={l("orders_workflow_punkt")}>
              <Field
                label={l("orders_beschreibung")}
                htmlFor="order-workflow-item-sheet"
              >
                <Input
                  id="order-workflow-item-sheet"
                  maxLength={255}
                  value={form.itemText}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      itemText: event.target.value,
                    }))
                  }
                  className={inputClassName}
                  placeholder={l(
                    "orders_eskalationsanruf_klinik_nachverfolgung_dokumentenubergab",
                  )}
                  disabled={busy}
                />
              </Field>
            </FormSection>

            <FormSection icon={UserRoundCheck} title={l("orders_zustandigkeit")}>
              <div className="grid gap-3 md:grid-cols-2">
                <Field
                  htmlFor="order-workflow-owner-sheet"
                  label={l("orders_verantwortlich")}
                >
                  <NativeComboboxSelect
                    id="order-workflow-owner-sheet"
                    className={selectClassName}
                    value={ownerUserId}
                    onChange={(event) => setSelectedOwnerUserId(event.target.value)}
                    disabled={busy}
                  >
                    <option value="">{l("orders_aktueller_benutzer")}</option>
                    {workflowOwnerOptions.map((item) => (
                      <option key={item.user_id} value={item.user_id}>
                        {item.user_name} · {roleLabel(item.user_role)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>

                <Field
                  htmlFor="order-workflow-priority-sheet"
                  label={l("orders_prioritat")}
                >
                  <NativeComboboxSelect
                    id="order-workflow-priority-sheet"
                    className={selectClassName}
                    value={form.priority}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        priority: event.target.value,
                      }))
                    }
                    disabled={busy}
                  >
                    {WORKFLOW_PRIORITIES.map((priority) => (
                      <option key={priority} value={priority}>
                        {priorityLabel(priority)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>

                <Field
                  htmlFor="order-workflow-due-sheet"
                  label={l("orders_fallig_bis")}
                >
                  <Input
                    id="order-workflow-due-sheet"
                    type="datetime-local"
                    value={form.dueDate}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        dueDate: event.target.value,
                      }))
                    }
                    className={inputClassName}
                    disabled={busy}
                  />
                </Field>
              </div>
            </FormSection>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
