import type { FormEvent, ReactNode, SetStateAction } from "react";
import { ClipboardList, NotebookPen, PackageMinus } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Banner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import type { OrderItem } from "../../../model/detail-tab-types";
import { FormSection } from "../../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";

import {
  packageItemLabel,
  type ConsumptionForm,
  type LocalizeFn,
  type PackageGroupEntry,
} from "./helpers";

export function ConsumePackageSheet({
  open,
  consumeTargetId,
  consumeTargetGroup,
  form,
  busy,
  error,
  patientOrders,
  l,
  t,
  onFormChange,
  onClose,
  onSubmit,
}: {
  open: boolean;
  consumeTargetId: string;
  consumeTargetGroup: PackageGroupEntry | null;
  form: ConsumptionForm;
  busy: boolean;
  error: string;
  patientOrders: OrderItem[];
  l: LocalizeFn;
  t: ReturnType<typeof useLang>["t"];
  onFormChange: (nextValue: SetStateAction<ConsumptionForm>) => void;
  onClose: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <PatientSheetScaffold
      icon={ClipboardList}
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
      width="form-heavy"
      onSubmit={onSubmit}
      title={t.patient_invoices_record_consumption}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={onClose}
            disabled={busy}
          >
            {t.patient_invoices_cancel}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 rounded-lg"
            disabled={busy || !consumeTargetId}
          >
            {t.patient_invoices_record}
          </Button>
        </>
      }
    >
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}

      <FormSection icon={PackageMinus} title={l("patients_consumption")}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.patient_invoices_item} htmlFor="consume-package-item">
            <NativeComboboxSelect
              id="consume-package-item"
              value={form.packageItemId || "__summary__"}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  packageItemId:
                    event.target.value === "__summary__"
                      ? ""
                      : event.target.value,
                }))
              }
              className={selectClass}
              disabled={busy}
            >
              {consumeTargetGroup?.items.some((item) => item.package_item_id) ? null : (
                <option value="__summary__">
                  {t.patient_invoices_package_summary}
                </option>
              )}
              {consumeTargetGroup?.items.reduce<ReactNode[]>((options, item) => {
                if (!item.package_item_id) {
                  return options;
                }
                options.push(
                  <option key={item.package_item_id} value={item.package_item_id}>
                    {packageItemLabel(item, t)}
                  </option>,
                );
                return options;
              }, []) ?? []}
            </NativeComboboxSelect>
          </Field>
          <Field label={t.patient_invoices_order} htmlFor="consume-package-order">
            <NativeComboboxSelect
              id="consume-package-order"
              value={form.orderId || "__none__"}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  orderId: event.target.value === "__none__" ? "" : event.target.value,
                }))
              }
              className={selectClass}
              disabled={busy}
            >
              <option value="__none__">{t.patient_invoices_no_order}</option>
              {patientOrders.map((order) => (
                <option key={order.id} value={order.id}>
                  {order.order_number}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field label={t.patient_invoices_quantity} htmlFor="consume-package-quantity">
            <Input
              id="consume-package-quantity"
              value={form.quantity}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  quantity: event.target.value,
                }))
              }
              className={inputClass}
              disabled={busy}
            />
          </Field>
        </div>
      </FormSection>

      <FormSection icon={NotebookPen} title={l("patients_additional")}>
        <Field label={t.patient_invoices_consumption_note} htmlFor="consume-package-note">
          <textarea
            id="consume-package-note"
            value={form.notes}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                notes: event.target.value,
              }))
            }
            className={textareaClass}
            rows={3}
            disabled={busy}
          />
        </Field>
      </FormSection>
    </PatientSheetScaffold>
  );
}
