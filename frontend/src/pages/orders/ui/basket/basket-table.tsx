import { memo, useCallback, useDeferredValue, useMemo, useState } from "react";
import { Pencil, Search, Trash2 } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";

import {
  basketDateLabel,
  basketItemPartlyBilled,
  basketItemRemovable,
  outlayKindLabel,
  type BasketItem,
} from "../../model/order-basket";
import {
  DocumentLink,
  NUMBER,
  basketItemStatusLabel,
  type Tx,
} from "./basket-shared";

const DEFAULT_HIDDEN_COLUMNS = ["discount", "note"];
const MOBILE_DETAIL_COLUMNS = [
  "date",
  "status",
  "performer",
  "quantity",
  "unit_price",
  "gross",
  "note",
  "document",
];
const basketRowId = (item: BasketItem) => item.id;
const basketRowBackground = (item: BasketItem) =>
  item.patient_billable ? null : "bg-muted/35 text-muted-foreground";

function BasketStatusCell({ item, tx }: { item: BasketItem; tx: Tx }) {
  if (!item.patient_billable) {
    return (
      <div className="min-w-0 space-y-0.5">
        <StatusChip tone="neutral" className="py-0 text-[11px] leading-5">
          {tx("Не выставляется", "Nicht an Patient")}
        </StatusChip>
        {item.not_billable_reason ? (
          <div className="line-clamp-2 text-[11px] leading-4 text-muted-foreground" title={item.not_billable_reason}>
            {item.not_billable_reason}
          </div>
        ) : null}
      </div>
    );
  }
  if (basketItemPartlyBilled(item)) {
    return (
      <StatusChip tone="warning" className="py-0 text-[11px] leading-5">
        {tx("В счёте", "In Rechnung")}{" "}
        <span className={NUMBER}>
          {Number(item.billed_quantity ?? 0).toLocaleString("de-DE")}/{Number(item.quantity).toLocaleString("de-DE")}
        </span>
      </StatusChip>
    );
  }
  if (item.on_invoice) {
    return (
      <StatusChip tone="success" className="py-0 text-[11px] leading-5">
        {tx("В счёте", "In Rechnung")}
      </StatusChip>
    );
  }
  return (
    <StatusChip tone="warning" className="py-0 text-[11px] leading-5">
      {tx("К выставлению", "Offen")}
    </StatusChip>
  );
}

export const BasketTable = memo(function BasketTable({
  items,
  tx,
  de,
  money,
  canEdit,
  onEdit,
  onRemove,
}: {
  items: BasketItem[];
  tx: Tx;
  de: boolean;
  money: (value: unknown) => string;
  canEdit: boolean;
  onEdit: (item: BasketItem) => void;
  onRemove: (item: BasketItem) => void;
}) {
  const [search, setSearch] = useState("");
  const deferredSearch = useDeferredValue(search);

  const indexedItems = useMemo(
    () =>
      items.map((item) => ({
        item,
        haystack: [
          item.description,
          item.provider_name ?? "",
          item.performed_by_name ?? "",
          item.invoice_note ?? "",
          item.not_billable_reason ?? "",
          item.document_name ?? "",
          basketDateLabel(item),
          basketItemStatusLabel(item, tx),
        ]
          .join(" ")
          .toLowerCase(),
      })),
    [items, tx],
  );

  const visibleItems = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    if (!q) return items;
    return indexedItems.filter((entry) => entry.haystack.includes(q)).map((entry) => entry.item);
  }, [deferredSearch, indexedItems, items]);

  const columns: ColumnDef<BasketItem>[] = useMemo(
    () => [
      {
        id: "date",
        label: tx("Дата", "Datum"),
        accessor: (item) => item.service_date ?? "",
        filterType: "date",
        width: 108,
        render: (item) => <span className={cn(NUMBER, "whitespace-nowrap")}>{basketDateLabel(item)}</span>,
      },
      {
        id: "service",
        label: tx("Услуга", "Leistung"),
        accessor: (item) => item.description,
        required: true,
        pinned: "left",
        minWidth: 240,
        width: 300,
        render: (item) => (
          <div className="min-w-0 space-y-0.5">
            <div title={item.description} className="line-clamp-2 font-medium leading-snug text-foreground">
              {item.description}
            </div>
            {item.provider_id && item.provider_name ? (
              <StaffLink
                to={`/providers/${item.provider_id}`}
                title={item.provider_name}
                className="block truncate text-[11px] leading-4 text-sky-700 hover:underline dark:text-sky-400"
              >
                {item.provider_name}
              </StaffLink>
            ) : null}
            {item.source === "concierge_service" || item.is_cost_passthrough ? (
              <div className="flex flex-wrap gap-1">
                {item.source === "concierge_service" ? (
                  <StatusChip tone="info" className="py-0 text-[10px] leading-4">
                    {tx("Консьерж", "Concierge")}
                  </StatusChip>
                ) : null}
                {item.is_cost_passthrough ? (
                  <StatusChip tone="info" className="py-0 text-[10px] leading-4">
                    {outlayKindLabel(item.outlay_kind, de) || (de ? "Kostenübernahme" : "Возмещение расходов")}
                  </StatusChip>
                ) : null}
              </div>
            ) : null}
          </div>
        ),
      },
      {
        id: "status",
        label: tx("Статус", "Status"),
        accessor: (item) => basketItemStatusLabel(item, tx),
        filterType: "enum",
        width: 155,
        render: (item) => <BasketStatusCell item={item} tx={tx} />,
      },
      {
        id: "performer",
        label: tx("Исполнитель", "Ausgeführt von"),
        accessor: (item) => item.performed_by_name ?? "",
        width: 165,
        render: (item) => <span className="truncate">{item.performed_by_name || "—"}</span>,
      },
      {
        id: "quantity",
        label: tx("Кол-во", "Menge"),
        accessor: (item) => Number(item.quantity),
        filterType: "number",
        align: "right",
        width: 78,
        render: (item) => <span className={NUMBER}>{Number(item.quantity).toLocaleString("de-DE")}</span>,
      },
      {
        id: "unit_price",
        label: tx("Цена", "Einzelpreis"),
        accessor: (item) => Number(item.unit_price),
        filterType: "number",
        align: "right",
        width: 105,
        render: (item) => (
          <div className="text-right">
            <span className={NUMBER}>{money(item.unit_price)}</span>
            {Number(item.discount_percent) > 0 ? (
              <div className={cn(NUMBER, "text-[10.5px] text-muted-foreground")}>
                −{Number(item.discount_percent).toLocaleString("de-DE")} %
              </div>
            ) : null}
          </div>
        ),
      },
      {
        id: "discount",
        label: tx("Скидка", "Rabatt"),
        accessor: (item) => Number(item.discount_percent),
        filterType: "number",
        align: "right",
        width: 84,
        render: (item) => (
          <span className={NUMBER}>
            {Number(item.discount_percent) > 0 ? `${Number(item.discount_percent).toLocaleString("de-DE")} %` : "—"}
          </span>
        ),
      },
      {
        id: "gross",
        label: tx("Брутто", "Brutto"),
        accessor: (item) => Number(item.gross),
        filterType: "number",
        align: "right",
        width: 112,
        render: (item) => <span className={cn(NUMBER, "font-semibold")}>{money(item.gross)}</span>,
      },
      {
        id: "note",
        label: tx("Примечание", "Hinweis"),
        accessor: (item) => item.invoice_note ?? "",
        minWidth: 160,
        width: 180,
        render: (item) => <span className="line-clamp-2 text-xs">{item.invoice_note || "—"}</span>,
      },
      {
        id: "document",
        label: tx("Документ", "Beleg"),
        accessor: (item) => item.document_name ?? "",
        width: 96,
        render: (item) => <DocumentLink item={item} tx={tx} />,
      },
    ],
    [de, money, tx],
  );

  const renderRowActions = useCallback(
    (item: BasketItem) =>
      canEdit && item.editable ? (
        <div className="flex items-center gap-0.5">
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={tx("Изменить", "Bearbeiten")}
            title={tx("Изменить", "Bearbeiten")}
            onClick={() => onEdit(item)}
          >
            <Pencil className="size-3.5" />
          </Button>
          {basketItemRemovable(item, canEdit) ? (
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="text-destructive hover:bg-destructive/10 hover:text-destructive"
              aria-label={tx("Удалить", "Entfernen")}
              title={tx("Удалить", "Entfernen")}
              data-testid={`basket-table-remove-item-${item.id}`}
              onClick={() => onRemove(item)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          ) : null}
        </div>
      ) : null,
    [canEdit, onEdit, onRemove, tx],
  );

  return (
    <DataTableSurface
      rows={visibleItems}
      columns={columns}
      rowId={basketRowId}
      defaultDensity="compact"
      defaultHiddenColumns={DEFAULT_HIDDEN_COLUMNS}
      storageKey="orders:basket-v2"
      rowsGrowWithContent
      mobilePrimaryColumnId="service"
      mobileDetailColumnIds={MOBILE_DETAIL_COLUMNS}
      rowBackground={basketRowBackground}
      toolbarStart={
        <div className="relative w-full min-w-0 flex-1 sm:min-w-44 sm:max-w-xs">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            aria-label={tx("Поиск в корзине", "Im Leistungskorb suchen")}
            placeholder={tx("Поиск по услуге, исполнителю…", "Leistung, Mitarbeiter…")}
            className="h-9 pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs"
          />
        </div>
      }
      rowActionsAlwaysVisible
      rowActionsWidth={76}
      rowActionsLabel={<span className="sr-only">{tx("Действия", "Aktionen")}</span>}
      rowActions={renderRowActions}
      emptyState={
        <p className="px-4 py-6 text-center text-xs text-muted-foreground">
          {tx("Корзина пуста", "Der Leistungskorb ist leer")}
        </p>
      }
    />
  );
});
