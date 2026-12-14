import type { FormEvent, SetStateAction } from "react";
import { NotebookPen, Package, PackagePlus, WalletCards } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Banner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import type { OrderItem } from "../../../model/detail-tab-types";
import { PatientFormSection } from "../../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";

import type { AssignPackageForm, LocalizeFn, PackageCatalogItem } from "./helpers";

export function AssignPackageDialog({
  open,
  form,
  busy,
  error,
  assignablePackages,
  patientOrders,
  l,
  t,
  onFormChange,
  onOpenChange,
  onSubmit,
}: {
  open: boolean;
  form: AssignPackageForm;
  busy: boolean;
  error: string;
  assignablePackages: PackageCatalogItem[];
  patientOrders: OrderItem[];
  l: LocalizeFn;
  t: ReturnType<typeof useLang>["t"];
  onFormChange: (nextValue: SetStateAction<AssignPackageForm>) => void;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <PatientSheetScaffold
      icon={PackagePlus}
      presentation="dialog"
      open={open}
      onOpenChange={onOpenChange}
      width="form-heavy"
      onSubmit={onSubmit}
      title={t.patient_invoices_assign_package}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={() => onOpenChange(false)}
            disabled={busy}
          >
            {t.patient_invoices_cancel}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 rounded-lg"
            disabled={busy || !form.packageId}
          >
            {t.patient_invoices_assign}
          </Button>
        </>
      }
    >
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}

      <PatientFormSection icon={Package} title={t.patient_invoices_package}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.patient_invoices_package} htmlFor="assign-package-id">
            <NativeComboboxSelect
              id="assign-package-id"
              value={form.packageId || "__empty__"}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  packageId:
                    event.target.value === "__empty__" ? "" : event.target.value,
                }))
              }
              className={selectClass}
              disabled={busy}
            >
              <option value="__empty__">
                {t.patient_invoices_choose_package}
              </option>
              {assignablePackages.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field label={t.patient_invoices_order} htmlFor="assign-package-order">
            <NativeComboboxSelect
              id="assign-package-order"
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
              <option value="__none__">{t.patient_invoices_no_order_link}</option>
              {patientOrders.map((order) => (
                <option key={order.id} value={order.id}>
                  {order.order_number}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field label={t.patient_invoices_starts} htmlFor="assign-package-starts">
            <Input
              id="assign-package-starts"
              type="date"
              value={form.startsOn}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  startsOn: event.target.value,
                }))
              }
              className={inputClass}
              disabled={busy}
            />
          </Field>
          <Field label={t.patient_invoices_ends} htmlFor="assign-package-ends">
            <Input
              id="assign-package-ends"
              type="date"
              value={form.endsOn}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  endsOn: event.target.value,
                }))
              }
              className={inputClass}
              disabled={busy}
            />
          </Field>
        </div>
      </PatientFormSection>

      <PatientFormSection icon={WalletCards} title={t.patient_invoices_payer}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.patient_invoices_payer} htmlFor="assign-package-payer">
            <Input
              id="assign-package-payer"
              value={form.payerName}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  payerName: event.target.value,
                }))
              }
              className={inputClass}
              disabled={busy}
            />
          </Field>
          <Field
            label={t.patient_invoices_relationship}
            htmlFor="assign-package-relationship"
          >
            <Input
              id="assign-package-relationship"
              value={form.payerRelationship}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  payerRelationship: event.target.value,
                }))
              }
              className={inputClass}
              disabled={busy}
            />
          </Field>
        </div>
      </PatientFormSection>

      <PatientFormSection icon={NotebookPen} title={l("patients_additional")}>
        <Field label={t.patient_invoices_notes} htmlFor="assign-package-notes">
          <textarea
            id="assign-package-notes"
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
      </PatientFormSection>
    </PatientSheetScaffold>
  );
}
