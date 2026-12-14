import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ConciergeBell, RefreshCw } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Banner } from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";

import { fetchConciergeBillingQueue } from "./api";
import { ConciergeBillDialog, ConciergeSetPriceDialog } from "./in-place-dialogs";
import {
  canReadConciergeBillingQueue,
  conciergeQueueAction,
  conciergeQueuePatients,
  filterConciergeQueue,
  mergeConciergeQueuePatients,
  patientBillingHref,
  patientLabel,
  type ConciergeBillingQueueItem,
  type ConciergeQueuePatientOption,
} from "./model";

export function useConciergeBillingQueueCount(reloadToken: number): number {
  const { user } = useAuth();
  const allowed = canReadConciergeBillingQueue(user?.role);
  const [count, setCount] = useState(0);
  useEffect(() => {
    if (!allowed) return;
    let active = true;
    fetchConciergeBillingQueue()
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

export function ConciergeBillingQueue(props: {
  initialPatientId?: string;
  reloadToken?: number;
  onCount?: (count: number) => void;
  onOpenInvoice?: (invoiceId: string) => void;
  onChanged?: () => void;
}) {
  const initialPatientId = props.initialPatientId ?? "";
  const reloadToken = props.reloadToken ?? 0;
  const { onCount, onOpenInvoice, onChanged } = props;
  const { lang, t } = useLang();
  const { user } = useAuth();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const allowed = canReadConciergeBillingQueue(user?.role);
  const canEditServices = hasCapability(user, "services.edit");
  const canCreateInvoice = hasCapability(user, "invoices.create") || hasCapability(user, "invoices.manage");
  const [rows, setRows] = useState<ConciergeBillingQueueItem[]>([]);
  const [unfilteredPatients, setUnfilteredPatients] = useState<ConciergeQueuePatientOption[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [patientId, setPatientId] = useState(initialPatientId);
  const [busy, setBusy] = useState(allowed);
  const [error, setError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const [pricingItem, setPricingItem] = useState<ConciergeBillingQueueItem | null>(null);
  const [billingItem, setBillingItem] = useState<ConciergeBillingQueueItem | null>(null);
  const reload = useCallback(() => {
    setBusy(true);
    setRevision((value) => value + 1);
  }, []);
  const loadFailed = tx(
    "Не удалось загрузить услуги Concierge к выставлению счёта.",
    "Abrechnungsbereite Concierge-Leistungen konnten nicht geladen werden.",
  );
  const loadFailedRef = useRef(loadFailed);
  const onCountRef = useRef(onCount);
  useEffect(() => {
    loadFailedRef.current = loadFailed;
    onCountRef.current = onCount;
  }, [loadFailed, onCount]);

  useEffect(() => {
    if (!allowed) return;
    let active = true;
    fetchConciergeBillingQueue(patientId || undefined)
      .then((data) => {
        if (!active) return;
        setRows(data.items);
        setTruncated(data.truncated);
        setError(null);
        if (!patientId) {
          setUnfilteredPatients(conciergeQueuePatients(data.items));
          onCountRef.current?.(data.items.length);
        }
      })
      .catch(() => {
        if (active) setError(loadFailedRef.current);
      })
      .finally(() => {
        if (active) setBusy(false);
      });
    return () => {
      active = false;
    };
  }, [allowed, patientId, revision, reloadToken]);

  const patients = useMemo(
    () => mergeConciergeQueuePatients(unfilteredPatients, conciergeQueuePatients(rows)),
    [unfilteredPatients, rows],
  );
  const visibleRows = useMemo(() => filterConciergeQueue(rows, patientId), [rows, patientId]);

  if (!allowed) return null;

  const dateLabel = (value: string | null) => (value ? formatAppDate(value) || "—" : "—");

  const runRowAction = (row: ConciergeBillingQueueItem) => {
    const action = conciergeQueueAction(row);
    if (action.kind === "billed_by_receipt" && row.receipt_invoice_id) {
      onOpenInvoice?.(row.receipt_invoice_id);
      return;
    }
    if (action.kind === "open_draft" && row.draft_invoice_id) {
      onOpenInvoice?.(row.draft_invoice_id);
      return;
    }
    if (action.kind === "set_price") {
      if (canEditServices) setPricingItem(row);
      return;
    }
    if (canCreateInvoice) {
      setBillingItem(row);
    }
  };

  const columns: ColumnDef<ConciergeBillingQueueItem>[] = [
    {
      id: "patient",
      label: tx("Пациент", "Patient"),
      accessor: (row) => patientLabel(row),
      width: 220,
      render: (row) => (
        <span onClick={(event) => event.stopPropagation()}>
          <StaffLink className="hover:text-primary hover:underline" to={patientBillingHref(row.patient_id)}>
            {patientLabel(row)}
          </StaffLink>
        </span>
      ),
    },
    {
      id: "order",
      label: tx("Заказ", "Auftrag"),
      accessor: (row) => row.order_number ?? "",
      width: 150,
      render: (row) =>
        row.order_id && row.order_number ? (
          <span onClick={(event) => event.stopPropagation()}>
            <StaffLink className="font-mono text-xs hover:text-primary hover:underline" to={`/orders/${encodeURIComponent(row.order_id)}`}>
              {row.order_number}
            </StaffLink>
          </span>
        ) : (
          <span className="text-muted-foreground">{tx("Без заказа", "Ohne Auftrag")}</span>
        ),
    },
    {
      id: "service",
      label: tx("Услуга", "Leistung"),
      accessor: (row) => row.title,
      minWidth: 220,
      render: (row) => <span className="block min-w-0 truncate font-medium" title={row.title}>{row.title}</span>,
    },
    {
      id: "date",
      label: tx("Дата", "Datum"),
      accessor: (row) => row.service_date ?? "",
      width: 120,
      render: (row) => dateLabel(row.service_date),
    },
    {
      id: "sale_price",
      label: tx("Цена продажи", "Verkaufspreis"),
      accessor: (row) => (row.sale_price === null ? null : Number(row.sale_price)),
      width: 140,
      render: (row) => (
        row.sale_price === null ? (
          <span className="block text-right text-xs font-medium text-amber-700 dark:text-amber-300" data-testid="concierge-queue-no-price">
            {tx("Нет цены продажи", "Kein Verkaufspreis")}
          </span>
        ) : (
          <span className="block text-right font-mono tabular-nums">
            {formatMoneyAmount(row.sale_price, row.currency || "EUR")}
          </span>
        )
      ),
    },
    {
      id: "action",
      label: tx("Действие", "Aktion"),
      accessor: () => "",
      width: 210,
      render: (row) => {
        const action = conciergeQueueAction(row);
        if (action.kind === "set_price") {
          if (!canEditServices) {
            return (
              <span className="text-xs text-muted-foreground">
                {tx("Ожидает цену от менеджера", "Preis durch PM erforderlich")}
              </span>
            );
          }
          return (
            <span onClick={(event) => event.stopPropagation()}>
              <Button
                type="button"
                size="xs"
                variant="outline"
                className="h-6 border-primary/35 bg-primary/10 px-2.5 text-xs font-medium text-primary hover:border-primary hover:bg-primary hover:text-primary-foreground"
                data-testid={`concierge-queue-set-price-${row.id}`}
                onClick={() => setPricingItem(row)}
              >
                {tx("Указать цену", "Preis festlegen")}
              </Button>
            </span>
          );
        }
        if (action.kind === "billed_by_receipt") {
          const label = [
            tx("По чеку", "Als Beleg"),
            action.invoiceNumber,
          ].filter(Boolean).join(" · ");
          return (
            <span onClick={(event) => event.stopPropagation()}>
              <Button
                type="button"
                size="xs"
                variant="outline"
                className="h-6 px-2.5 text-xs font-medium text-muted-foreground hover:text-foreground"
                onClick={() => row.receipt_invoice_id && onOpenInvoice?.(row.receipt_invoice_id)}
              >
                {label}
              </Button>
            </span>
          );
        }
        if (action.kind === "open_draft") {
          return (
            <span onClick={(event) => event.stopPropagation()}>
              <Button
                type="button"
                size="xs"
                variant="outline"
                className="h-6 px-2.5 text-xs font-medium"
                onClick={() => row.draft_invoice_id && onOpenInvoice?.(row.draft_invoice_id)}
              >
                {tx("Открыть черновик", "Entwurf öffnen")}
              </Button>
            </span>
          );
        }
        if (!canCreateInvoice) {
          return (
            <span className="text-xs text-muted-foreground">
              {tx("Готово к выставлению", "Bereit zur Abrechnung")}
            </span>
          );
        }
        return (
          <span onClick={(event) => event.stopPropagation()}>
            <Button
              type="button"
              size="xs"
              variant="outline"
              className="h-6 border-primary/35 bg-primary/10 px-2.5 text-xs font-medium text-primary hover:border-primary hover:bg-primary hover:text-primary-foreground"
              data-testid={`concierge-queue-bill-${row.id}`}
              onClick={() => setBillingItem(row)}
            >
              {tx("Выставить счёт", "Rechnung erstellen")}
            </Button>
          </span>
        );
      },
    },
  ];

  return (
    <div className="space-y-3" data-testid="concierge-billing-queue">
      {error ? <Banner tone="error">{error}</Banner> : null}
      {truncated ? (
        <Banner tone="warning">
          {patientId
            ? tx(
                "Показаны первые 500 услуг выбранного пациента.",
                "Die ersten 500 Leistungen des gewählten Patienten werden angezeigt.",
              )
            : tx(
                "Показаны первые 500 услуг. Выберите пациента, чтобы увидеть остальные.",
                "Die ersten 500 Leistungen werden angezeigt. Wählen Sie einen Patienten für die übrigen.",
              )}
        </Banner>
      ) : null}
      <DataTableSurface
        rows={visibleRows}
        columns={columns}
        loading={busy}
        rowId={(row) => row.id}
        dictionary={t as unknown as Record<string, string>}
        defaultDensity="compact"
        rowsGrowWithContent
        storageKey="invoices-concierge-billing-queue"
        toolbarClassName="items-center"
        onRowClick={runRowAction}
        mobilePrimaryColumnId="service"
        mobileDetailColumnIds={["patient", "order", "date", "sale_price", "action"]}
        emptyState={tx(
          "Нет услуг Concierge, готовых к выставлению счёта.",
          "Keine abrechnungsbereiten Concierge-Leistungen.",
        )}
        toolbarStart={
          <>
            <span className="flex h-8 shrink-0 items-center">
              <AdminSectionTitle icon={ConciergeBell}>
                {tx("Concierge: готово к выставлению счёта", "Concierge: bereit zur Abrechnung")}
              </AdminSectionTitle>
            </span>
            <span aria-hidden="true" className="mx-1 hidden h-4 w-px shrink-0 bg-border sm:inline-block" />
            <NativeComboboxSelect
              aria-label={tx("Пациент", "Patient")}
              className="h-8 w-52 rounded-md bg-field text-xs"
              value={patientId}
              onChange={(event) => {
                setBusy(true);
                setPatientId(event.target.value);
              }}
            >
              <option value="">{tx("Все пациенты", "Alle Patienten")}</option>
              {patientId && !patients.some((patient) => patient.id === patientId) ? (
                <option value={patientId}>{tx("Выбранный пациент", "Gewählter Patient")}</option>
              ) : null}
              {patients.map((patient) => (
                <option key={patient.id} value={patient.id}>{patient.label}</option>
              ))}
            </NativeComboboxSelect>
            <Button type="button" variant="outline" size="sm" className="h-8" disabled={busy} onClick={reload}>
              <RefreshCw className={cn("size-3.5", busy && "animate-spin")} />
              {tx("Обновить", "Aktualisieren")}
            </Button>
          </>
        }
      />
      <ConciergeSetPriceDialog
        item={pricingItem}
        onClose={() => setPricingItem(null)}
        onSaved={() => {
          reload();
          onChanged?.();
        }}
      />
      <ConciergeBillDialog
        item={billingItem}
        onClose={() => setBillingItem(null)}
        onCreated={(invoiceId) => {
          reload();
          onChanged?.();
          onOpenInvoice?.(invoiceId);
        }}
      />
    </div>
  );
}
