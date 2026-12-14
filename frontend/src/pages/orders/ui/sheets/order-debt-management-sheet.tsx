import { useMemo, useState } from "react";
import { Wallet } from "lucide-react";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Field,
  inputClass as inputClassName,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";
import { updateOrderDebtManagement } from "../../data/order-api";
import { runWithFinally } from "../../model/async-task";
import {
  inputDateTimeToApiValue,
  optString,
  orderProcessGatesToForm,
} from "../../model/order-model";
import { createOrderPageLabels } from "../../model/orders-page-helpers";
import type {
  OrderDetail,
  OrderProcessGateFormState,
  PatientAssignmentOption,
} from "../../model/types";

export type OrderDebtManagementSheetProps = {
  open: boolean;
  orderId: string;
  processGates: OrderDetail["process_gates"];
  activeWorkflowAssignments: PatientAssignmentOption[];
  onClose: () => void;
  onSaved: () => void;
};

const DEBT_STATUSES = [
  "review_required",
  "payment_plan",
  "awaiting_payment",
  "escalated",
  "cleared",
  "not_required",
] as const;

export function OrderDebtManagementSheet(props: OrderDebtManagementSheetProps) {
  if (!props.open) return null;
  return (
    <OrderDebtManagementSheetContent
      key={props.orderId}
      orderId={props.orderId}
      processGates={props.processGates}
      activeWorkflowAssignments={props.activeWorkflowAssignments}
      onClose={props.onClose}
      onSaved={props.onSaved}
    />
  );
}

function OrderDebtManagementSheetContent({
  orderId,
  processGates,
  activeWorkflowAssignments,
  onClose,
  onSaved,
}: Omit<OrderDebtManagementSheetProps, "open">) {
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const { l, debtStatusLabel, roleLabel, formatMoney, formatDateTimeLabel } = labels;

  const initialForm = useMemo(() => orderProcessGatesToForm(processGates), [processGates]);
  const [form, setForm] = useState<OrderProcessGateFormState>(() => initialForm);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const debtDirty = hasFormChanges(
    [
      form.debtStatus,
      form.debtNote,
      form.debtOwnerUserId,
      form.debtNextReviewAt,
      form.debtLastContactAt,
      form.debtResolutionNote,
    ],
    [
      initialForm.debtStatus,
      initialForm.debtNote,
      initialForm.debtOwnerUserId,
      initialForm.debtNextReviewAt,
      initialForm.debtLastContactAt,
      initialForm.debtResolutionNote,
    ],
  );

  const debtOwnerOptions = useMemo(() => {
    const items = activeWorkflowAssignments.filter(
      (item) => item.user_role !== "patient",
    );
    const currentOwnerId = processGates?.debt_management?.owner_user_id;
    const currentOwnerName = processGates?.debt_management?.owner_name;
    if (
      currentOwnerId &&
      !items.some((item) => item.user_id === currentOwnerId)
    ) {
      items.push({
        user_id: currentOwnerId,
        user_name: currentOwnerName ?? l("orders_aktueller_owner"),
        user_role: "debt_owner",
        user_active: true,
        revoked_at: null,
      });
    }
    return items;
  }, [
    activeWorkflowAssignments,
    l,
    processGates?.debt_management?.owner_name,
    processGates?.debt_management?.owner_user_id,
  ]);

  async function handleSaveDebtManagement() {
    if (!orderId || busy || !debtDirty) return;

    setBusy(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          await updateOrderDebtManagement(orderId, {
            status: form.debtStatus,
            note: optString(form.debtNote),
            owner_user_id: form.debtOwnerUserId || null,
            next_review_at: inputDateTimeToApiValue(form.debtNextReviewAt),
            last_contact_at: inputDateTimeToApiValue(form.debtLastContactAt),
            resolution_note: optString(form.debtResolutionNote),
          });
          onClose();
          onSaved();
        } catch (err) {
          setError(
            err instanceof Error ? err.message : l("orders_error_update_debt_workflow"),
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
      requireChanges
      dirty={debtDirty}
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !busy) {
          onClose();
        }
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 sm:max-w-xl"
      >
        <form
          className="flex h-full min-h-0 flex-col"
          onSubmit={(event) => {
            event.preventDefault();
            void handleSaveDebtManagement();
          }}
        >
          <AdminSheetScaffold
            icon={Wallet}
            title={l("orders_debt_management")}
            description={l(
              "orders_aktiven_debt_workflow_nachverfolgen_owner_zuweisen_und_d",
            )}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                error={error}
                submitLabel={l("orders_debt_workflow_speichern")}
                submittingLabel={l("orders_debt_workflow_speichern")}
                submitting={busy}
                submitDisabled={busy}
                onCancel={onClose}
              />
            }
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 overscroll-y-contain px-5 py-4"
          >
            <div className="space-y-4 rounded-xl">
              {processGates ? (
                <div className="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-border bg-border sm:grid-cols-3">
                  <div className="bg-card px-3 py-3">
                    <div className="text-[11px] text-muted-foreground">
                      {l("orders_uberfallig_2")}
                    </div>
                    <div className="mt-1 font-mono text-sm font-semibold tabular-nums text-foreground">
                      {processGates.overdue_invoice_count}
                    </div>
                  </div>
                  <div className="bg-card px-3 py-3">
                    <div className="text-[11px] text-muted-foreground">
                      {l("orders_open_balance")}
                    </div>
                    <div className="mt-1 font-mono text-sm font-semibold tabular-nums text-foreground">
                      {formatMoney(
                        processGates.debt_management?.outstanding_balance ??
                          processGates.outstanding_balance ??
                          0,
                      )}
                    </div>
                  </div>
                  <div className="col-span-2 bg-card px-3 py-3 sm:col-span-1">
                    <div className="text-[11px] text-muted-foreground">
                      {l("orders_erledigt")}
                    </div>
                    <div className="mt-1 text-sm font-medium text-foreground">
                      {formatDateTimeLabel(processGates.debt_management?.resolved_at)}
                    </div>
                  </div>
                </div>
              ) : null}

              <div className="grid gap-4 sm:grid-cols-2">
                <Field label={l("orders_debt_status")}>
                  <NativeComboboxSelect
                    value={form.debtStatus}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        debtStatus:
                          event.target.value as OrderProcessGateFormState["debtStatus"],
                      }))
                    }
                    className={selectClassName}
                  >
                    {DEBT_STATUSES.map((status) => (
                      <option key={status} value={status}>
                        {debtStatusLabel(status)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>

                <Field label={l("orders_owner")}>
                  <NativeComboboxSelect
                    value={form.debtOwnerUserId}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        debtOwnerUserId: event.target.value,
                      }))
                    }
                    className={selectClassName}
                  >
                    <option value="">
                      {l("orders_aktuellen_owner_beibehalten")}
                    </option>
                    {debtOwnerOptions.map((item) => (
                      <option key={item.user_id} value={item.user_id}>
                        {item.user_name} · {roleLabel(item.user_role)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>

                <Field label={l("orders_letzter_kontakt")}>
                  <Input
                    type="datetime-local"
                    value={form.debtLastContactAt}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        debtLastContactAt: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>

                <Field label={l("orders_nachstes_review")}>
                  <Input
                    type="datetime-local"
                    value={form.debtNextReviewAt}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        debtNextReviewAt: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>

                <Field label={l("orders_debt_notiz")} className="sm:col-span-2">
                  <textarea
                    value={form.debtNote}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        debtNote: event.target.value,
                      }))
                    }
                    className={textareaClassName}
                    placeholder={l("orders_notiz_zum_debt_workflow")}
                  />
                </Field>

                <Field label={l("orders_losungsnotiz")} className="sm:col-span-2">
                  <textarea
                    value={form.debtResolutionNote}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        debtResolutionNote: event.target.value,
                      }))
                    }
                    className={textareaClassName}
                    placeholder={l("orders_losungsnotiz")}
                  />
                </Field>
              </div>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
