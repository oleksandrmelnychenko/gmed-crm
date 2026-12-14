import { ChartNoAxesCombined } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { useLang, type Lang } from "@/lib/i18n";
import { economicsServiceName } from "../model/order-economics-names";
import type { OrderEconomics, OrderServiceEconomics } from "../model/types";

const ECONOMICS_ROW_HEIGHT_OVERRIDES = { compact: 44 } as const;
const ECONOMICS_MOBILE_COLS_WITH_MARGIN = [
  "planned_revenue_net",
  "actual_revenue_net",
  "planned_partner_cost_net",
  "actual_partner_cost_net",
  "margin_net",
];
const ECONOMICS_MOBILE_COLS_BASIC = [
  "planned_revenue_net",
  "actual_revenue_net",
];

export function OrderEconomicsTable({ economics, lang, formatMoney }: {
  economics: OrderEconomics;
  lang: Lang;
  formatMoney: (value: unknown, currency: string) => string;
}) {
  const { t } = useLang();
  const de = lang === "de";
  const serviceName = (service: OrderServiceEconomics) => economicsServiceName(service, t, lang);
  const moneyColumn = (id: keyof OrderServiceEconomics, label: string, width: number, strong = false): ColumnDef<OrderServiceEconomics> => ({
    id, label, width, filterType: "number",
    accessor: service => {
      const value = service[id];
      return value === null || value === "" || !Number.isFinite(Number(value)) ? null : Number(value);
    },
    render: service => <span className={`whitespace-nowrap font-mono tabular-nums ${strong ? "font-semibold" : ""}`}>{service.cancelled && (service[id] === null || service[id] === "") ? "—" : formatMoney(service[id], economics.currency)}</span>,
  });
  const passthroughLabel = de ? "Durchlaufposten" : "Транзит";
  const passthroughHint = de
    ? "Durchlaufposten: zum Einstandspreis weiterberechnet, nicht in der Agenturmarge."
    : "Транзитная позиция: перевыставляется по себестоимости и не входит в агентскую маржу.";
  const moneyMarginColumn = moneyColumn("margin_net", de ? "Marge ohne Mehrwertsteuer" : "Маржа без налога", 195, true);
  const marginColumn: ColumnDef<OrderServiceEconomics> = {
    ...moneyMarginColumn,
    render: service => service.is_cost_passthrough
      ? <span className="whitespace-nowrap text-xs text-muted-foreground" title={passthroughHint} data-testid="order-economics-passthrough">{passthroughLabel}</span>
      : moneyMarginColumn.render?.(service),
  };
  const columns: ColumnDef<OrderServiceEconomics>[] = [
    {
      id: "name",
      label: de ? "Leistung" : "Услуга",
      accessor: (service) => serviceName(service),
      required: true,
      minWidth: 280,
      render: (service) => {
        const name = serviceName(service);
        return (
          <span className="flex min-w-0 items-center gap-2">
            <span
              className={`min-w-0 truncate font-medium ${service.cancelled ? "text-muted-foreground line-through" : ""}`}
              title={name}
            >
              {name}
            </span>
            {service.cancelled ? (
              <Badge
                variant="outline"
                data-testid="order-economics-cancelled"
                className="shrink-0 rounded-full border-rose-200 bg-rose-50 text-rose-700"
              >
                {de ? "Storniert" : "Отменена"}
              </Badge>
            ) : null}
          </span>
        );
      },
    },
    moneyColumn("planned_revenue_net", de ? "Geplanter Erlös" : "Плановый доход", 165),
    moneyColumn("actual_revenue_net", de ? "Abgerechneter Erlös" : "Выставленный доход", 180),
    ...(economics.margin_visible ? [
      moneyColumn("planned_partner_cost_net", de ? "Geplante Partnerkosten" : "Плановые затраты на партнёра", 245),
      moneyColumn("actual_partner_cost_net", de ? "Tatsächliche Partnerkosten" : "Фактические затраты на партнёра", 260),
      marginColumn,
    ] : []),
  ];
  const mobileDetailColumnIds = economics.margin_visible
    ? ECONOMICS_MOBILE_COLS_WITH_MARGIN
    : ECONOMICS_MOBILE_COLS_BASIC;
  return <section data-testid="order-economics-table" className="min-w-0">
    <DataTableSurface key={`${economics.order_id}:${economics.margin_visible}`} rows={economics.services} columns={columns} rowId={service => service.order_leistung_id}
      storageKey="orders:service-economics" defaultDensity="compact" rowHeightOverrides={ECONOMICS_ROW_HEIGHT_OVERRIDES}
      pagination={{ pageSize: 10, resetKey: economics.order_id }} mobilePrimaryColumnId="name"
      mobileDetailColumnIds={mobileDetailColumnIds}
      rowBackground={service => (service.cancelled ? "bg-muted/35 text-muted-foreground" : null)}
      toolbarStart={<h3 className="flex shrink-0 items-center gap-2 self-center text-sm font-semibold"><SectionHeading icon={ChartNoAxesCombined}>{de ? "Leistungsübersicht" : "Экономика услуг"}</SectionHeading></h3>}
      emptyState={<p className="px-4 py-6 text-center text-xs text-muted-foreground">{economics.services.length ? de ? "Keine Leistungen entsprechen den Filtern." : "Нет услуг, соответствующих фильтрам." : de ? "Noch keine Leistungen hinzugefügt" : "Услуги ещё не добавлены"}</p>}
    />
  </section>;
}
