import { useCallback, useEffect, useState } from "react";
import { RefreshCw, ShoppingBasket } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { Banner } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";

import {
  basketQueuePatientLabel,
  basketQueuePeriod,
  canReadBasketBillingQueue,
  orderBasketHref,
  patientBillingHref,
  type BasketBillingQueue as BasketBillingQueueData,
  type BasketBillingQueueItem,
} from "./model";

export function fetchBasketBillingQueue(patientId?: string) {
  const query = patientId ? `?patient_id=${encodeURIComponent(patientId)}` : "";
  return apiFetch<BasketBillingQueueData>(`/basket-billing-queue${query}`, { forceFresh: true });
}

/** Orders with unbilled basket items, for the tab badge; 0 without access. */
export function useBasketBillingQueueCount(reloadToken: number): number {
  const { user } = useAuth();
  const allowed = canReadBasketBillingQueue(user?.role);
  const [count, setCount] = useState(0);
  useEffect(() => {
    if (!allowed) return;
    let active = true;
    fetchBasketBillingQueue()
      .then((data) => {
        if (active) setCount(data.items.length);
      })
      .catch(() => {
        if (active) setCount(0);
      });
    return () => {
      active = false;
    };
  }, [allowed, reloadToken]);
  return allowed ? count : 0;
}

/** Billing work list: orders whose basket holds items no invoice bills yet. */
export function BasketBillingQueue({
  patientId = "",
  reloadToken = 0,
  onCount,
}: {
  patientId?: string;
  /** Changes when an invoice was created or changed on the page: the list is read again. */
  reloadToken?: number;
  onCount?: (count: number) => void;
}) {
  const { lang, t } = useLang();
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const allowed = canReadBasketBillingQueue(user?.role);
  const [rows, setRows] = useState<BasketBillingQueueItem[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const reload = useCallback(() => setRevision((value) => value + 1), []);
  const loadFailed = tx(
    "Не удалось загрузить корзины к выставлению счёта.",
    "Abzurechnende Leistungskörbe konnten nicht geladen werden.",
  );

  useEffect(() => {
    if (!allowed) return;
    let active = true;
    setBusy(true);
    fetchBasketBillingQueue(patientId || undefined)
      .then((data) => {
        if (!active) return;
        setRows(data.items);
        setTruncated(data.truncated);
        setError(null);
        if (!patientId) onCount?.(data.items.length);
      })
      .catch(() => {
        if (active) setError(loadFailed);
      })
      .finally(() => {
        if (active) setBusy(false);
      });
    return () => {
      active = false;
    };
  }, [allowed, patientId, revision, reloadToken, loadFailed, onCount]);

  if (!allowed) return null;

  const money = (value: string, currency: string) => formatMoneyAmount(value, currency || "EUR");
  const amount = (value: string, currency: string) => (
    <span className="block text-right font-mono tabular-nums">{Number(value) ? money(value, currency) : "—"}</span>
  );

  const columns: ColumnDef<BasketBillingQueueItem>[] = [
    {
      id: "patient",
      label: tx("Пациент", "Patient"),
      accessor: (row) => basketQueuePatientLabel(row),
      width: 220,
      // The row opens the order basket: the patient link must not reach it.
      render: (row) => (
        <span onClick={(event) => event.stopPropagation()}>
          <StaffLink className="hover:text-primary hover:underline" to={`/patients/${encodeURIComponent(row.patient_id)}`}>
            {basketQueuePatientLabel(row)}
          </StaffLink>
        </span>
      ),
    },
    {
      id: "order",
      label: tx("Заказ", "Auftrag"),
      accessor: (row) => row.order_number,
      width: 170,
      render: (row) => (
        <StaffLink className="font-mono text-xs hover:text-primary hover:underline" to={orderBasketHref(row.order_id)}>
          {row.order_number}
        </StaffLink>
      ),
    },
    {
      id: "period",
      label: tx("Период", "Zeitraum"),
      accessor: (row) => row.first_day ?? "",
      width: 190,
      render: (row) => basketQueuePeriod(row, (day) => formatAppDate(day) || day),
    },
    {
      id: "items",
      label: tx("Позиций", "Positionen"),
      accessor: (row) => row.open_items,
      width: 100,
      render: (row) => <span className="block text-right tabular-nums">{row.open_items}</span>,
    },
    {
      id: "services",
      label: tx("Услуги", "Leistungen"),
      accessor: (row) => Number(row.services_gross),
      width: 130,
      render: (row) => amount(row.services_gross, row.currency),
    },
    {
      id: "outlays",
      label: tx("Возмещение расходов", "Kostenübernahmen"),
      accessor: (row) => Number(row.outlays_gross),
      width: 170,
      render: (row) => amount(row.outlays_gross, row.currency),
    },
    {
      id: "total",
      label: tx("Итого брутто", "Gesamt brutto"),
      accessor: (row) => Number(row.total_gross),
      width: 140,
      render: (row) => <span className="block text-right font-mono font-medium tabular-nums">{money(row.total_gross, row.currency)}</span>,
    },
    {
      id: "action",
      label: tx("Действие", "Aktion"),
      accessor: () => "",
      width: 280,
      render: (row) => (
        <span className="flex flex-wrap items-center gap-x-3 gap-y-1" onClick={(event) => event.stopPropagation()}>
          <StaffLink className="text-sm font-medium text-primary hover:underline" to={orderBasketHref(row.order_id)}>
            {tx("Открыть корзину", "Korb öffnen")}
          </StaffLink>
          <StaffLink className="text-sm font-medium text-primary hover:underline" to={patientBillingHref(row.patient_id)}>
            {tx("Счёт пациенту", "Patientenabrechnung")}
          </StaffLink>
        </span>
      ),
    },
  ];

  return (
    <div className="space-y-3" data-testid="basket-billing-queue">
      {error ? <Banner tone="error">{error}</Banner> : null}
      {truncated ? (
        <Banner tone="warning">
          {tx("Показаны первые 500 заказов.", "Die ersten 500 Aufträge werden angezeigt.")}
        </Banner>
      ) : null}
      <DataTableSurface
        rows={rows}
        columns={columns}
        loading={busy}
        rowId={(row) => row.order_id}
        dictionary={t as unknown as Record<string, string>}
        defaultDensity="compact"
        rowsGrowWithContent
        storageKey="invoices-basket-billing-queue"
        toolbarClassName="items-center"
        onRowClick={(row) => staffGo(orderBasketHref(row.order_id))}
        mobilePrimaryColumnId="order"
        mobileDetailColumnIds={["patient", "period", "items", "total", "action"]}
        emptyState={tx("Нет корзин с невыставленными позициями.", "Keine Leistungskörbe mit offenen Positionen.")}
        toolbarStart={
          <>
            <span className="flex h-8 shrink-0 items-center">
              <AdminSectionTitle icon={ShoppingBasket}>
                {tx("Корзины к выставлению счёта", "Leistungskörbe zur Abrechnung")}
              </AdminSectionTitle>
            </span>
            <span aria-hidden="true" className="mx-1 hidden h-4 w-px shrink-0 bg-border sm:inline-block" />
            <Button type="button" variant="outline" size="sm" className="h-8" disabled={busy} onClick={reload}>
              <RefreshCw className={cn("size-3.5", busy && "animate-spin")} />
              {tx("Обновить", "Aktualisieren")}
            </Button>
          </>
        }
      />
    </div>
  );
}
