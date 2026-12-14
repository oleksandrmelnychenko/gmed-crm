import { Building2, ClipboardList, ShoppingBasket, Wallet } from "lucide-react";

import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { OrderCommercialSubTab } from "../sections";

export function OrderCommercialSubNav({
  activeSubTab,
  servicesCount,
  externalInvoicesCount,
  lang,
  onSelect,
}: {
  activeSubTab: OrderCommercialSubTab;
  servicesCount: number;
  externalInvoicesCount: number;
  lang: Lang;
  onSelect: (sub: OrderCommercialSubTab) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const tabs: Array<{
    key: OrderCommercialSubTab;
    label: string;
    count?: number;
    icon: typeof Wallet;
  }> = [
    {
      key: "basket",
      label: tx("Корзина", "Leistungskorb"),
      icon: ShoppingBasket,
    },
    {
      key: "services",
      label: tx("Услуги и сметы", "Leistungen & KV"),
      count: servicesCount,
      icon: ClipboardList,
    },
    {
      key: "invoices",
      label: tx("Счета пациенту", "Patientenrechnungen"),
      icon: Wallet,
    },
    {
      key: "supplier-invoices",
      label: tx("Счета клиник и партнёров", "Klinik- & Partnerrechnungen"),
      count: externalInvoicesCount,
      icon: Building2,
    },
  ];

  return (
    <nav
      role="tablist"
      aria-label={tx("Разделы финансов заказа", "Finanzbereiche des Auftrags")}
      data-testid="order-commercial-subnav"
      className="flex flex-wrap gap-1.5 rounded-xl border border-border/70 bg-card p-1.5"
    >
      {tabs.map((tab) => {
        const isActive = activeSubTab === tab.key;
        const Icon = tab.icon;
        return (
          <button
            key={tab.key}
            type="button"
            role="tab"
            aria-selected={isActive}
            data-testid={`order-commercial-subtab-${tab.key}`}
            onClick={() => onSelect(tab.key)}
            className={cn(
              "inline-flex min-h-9 items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              isActive
                ? "bg-primary text-primary-foreground shadow-xs"
                : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
            )}
          >
            <Icon className="size-3.5 shrink-0" />
            <span>{tab.label}</span>
            {typeof tab.count === "number" ? (
              <span
                className={cn(
                  "rounded-full px-1.5 py-0.5 text-[10px] font-semibold tabular-nums",
                  isActive
                    ? "bg-primary-foreground/20 text-primary-foreground"
                    : "bg-muted text-muted-foreground",
                )}
              >
                {tab.count}
              </span>
            ) : null}
          </button>
        );
      })}
    </nav>
  );
}
