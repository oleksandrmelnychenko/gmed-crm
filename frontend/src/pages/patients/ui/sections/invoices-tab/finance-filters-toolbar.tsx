import type { SetStateAction } from "react";
import { Download, RotateCcw } from "lucide-react";

import { AdminToolbar } from "@/components/admin-page-patterns";
import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Field, inputClass, selectClass } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import type { OrderItem } from "../../../model/detail-tab-types";

import {
  downloadPatientLedgerExport,
  type FinanceFilters,
} from "./helpers";

export function FinanceFiltersToolbar({
  patientId,
  financeFilters,
  financeBusy,
  financeQuery,
  patientOrders,
  filterPackageOptions,
  t,
  onFinanceFiltersChange,
  onFinanceError,
}: {
  patientId: string;
  financeFilters: FinanceFilters;
  financeBusy: boolean;
  financeQuery: URLSearchParams;
  patientOrders: OrderItem[];
  filterPackageOptions: Array<{ id: string; name: string }>;
  t: ReturnType<typeof useLang>["t"];
  onFinanceFiltersChange: (nextValue: SetStateAction<FinanceFilters>) => void;
  onFinanceError: (message: string) => void;
}) {
  return (
    <WritableScope>
      <AdminToolbar className="items-end gap-2 rounded-xl border border-border bg-card p-2.5 shadow-none">
        <Field
          label={t.patient_invoices_from}
          htmlFor="profitability-from"
          className="min-w-[150px] flex-[1_1_150px]"
        >
          <Input
            id="profitability-from"
            type="date"
            value={financeFilters.from}
            onChange={(event) =>
              onFinanceFiltersChange((current) => ({
                ...current,
                from: event.target.value,
              }))
            }
            className={inputClass}
            disabled={financeBusy}
          />
        </Field>
        <Field
          label={t.patient_invoices_to}
          htmlFor="profitability-to"
          className="min-w-[150px] flex-[1_1_150px]"
        >
          <Input
            id="profitability-to"
            type="date"
            value={financeFilters.to}
            onChange={(event) =>
              onFinanceFiltersChange((current) => ({
                ...current,
                to: event.target.value,
              }))
            }
            className={inputClass}
            disabled={financeBusy}
          />
        </Field>
        <Field
          label={t.patient_invoices_order}
          htmlFor="profitability-order"
          className="min-w-[190px] flex-[1.2_1_190px]"
        >
          <NativeComboboxSelect
            id="profitability-order"
            value={financeFilters.orderId || "__all__"}
            onChange={(event) =>
              onFinanceFiltersChange((current) => ({
                ...current,
                orderId: event.target.value === "__all__" ? "" : event.target.value,
              }))
            }
            className={selectClass}
            disabled={financeBusy}
          >
            <option value="__all__">{t.patient_invoices_all_orders}</option>
            {patientOrders.map((order) => (
              <option key={order.id} value={order.id}>
                {order.order_number}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field
          label={t.patient_invoices_package}
          htmlFor="profitability-package"
          className="min-w-[220px] flex-[1.4_1_220px]"
        >
          <NativeComboboxSelect
            id="profitability-package"
            value={financeFilters.packageId || "__all__"}
            onChange={(event) =>
              onFinanceFiltersChange((current) => ({
                ...current,
                packageId: event.target.value === "__all__" ? "" : event.target.value,
              }))
            }
            className={selectClass}
            disabled={financeBusy}
          >
            <option value="__all__">{t.patient_invoices_all_packages}</option>
            {filterPackageOptions.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <div className="ml-auto flex shrink-0 items-center gap-2">
          <Button
            type="button"
            variant="outline"
            className="h-9 rounded-lg gap-1.5"
            onClick={() => onFinanceFiltersChange({ from: "", to: "", orderId: "", packageId: "" })}
            disabled={financeBusy}
          >
            <RotateCcw className="size-3.5" />
            {t.patient_invoices_reset}
          </Button>
          <Button
            type="button"
            className="h-9 rounded-lg gap-1.5"
            onClick={() =>
              patientId
                ? void downloadPatientLedgerExport(patientId, financeQuery).catch((error) =>
                    onFinanceError(
                      error instanceof Error ? error.message : t.patient_invoices_error_export,
                    ),
                  )
                : undefined
            }
            disabled={!patientId || financeBusy}
          >
            <Download className="size-3.5" />
            {t.patient_invoices_export}
          </Button>
        </div>
      </AdminToolbar>
    </WritableScope>
  );
}
