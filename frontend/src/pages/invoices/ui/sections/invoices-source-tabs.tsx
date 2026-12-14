import { useEffect, useRef } from "react";
import {
  ConciergeBell,
  FileInput,
  FileOutput,
  FileWarning,
  Landmark,
  ShoppingBasket,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";

import { canReadBasketBillingQueue } from "../../basket-billing/model";
import { canReadConciergeBillingQueue } from "../../concierge-billing/model";

type InvoicesSourceTabsProps = {
  activeSource: string;
  userRole: string | undefined;
  datevActive: boolean;
  incomingActive: boolean;
  settlementsActive: boolean;
  conciergeActive: boolean;
  basketsActive: boolean;
  basketBadge: string | null;
  conciergeBadge: string | null;
  onSyncQuery: (
    patch: Record<string, string | null | undefined>,
    options?: { replace?: boolean },
  ) => void;
};

export function InvoicesSourceTabs({
  activeSource,
  userRole,
  datevActive,
  incomingActive,
  settlementsActive,
  conciergeActive,
  basketsActive,
  basketBadge,
  conciergeBadge,
  onSyncQuery,
}: InvoicesSourceTabsProps) {
  const { lang } = useLang();

  const sourceStripRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const active = sourceStripRef.current?.querySelector<HTMLElement>(
      '[data-workspace-tab][aria-current="page"]',
    );
    if (active && typeof active.scrollIntoView === "function") {
      active.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [activeSource]);

  return (
    <div
      ref={sourceStripRef}
      className="-mx-2.5 overflow-x-auto overflow-y-hidden overscroll-x-contain [-webkit-overflow-scrolling:touch] px-2.5 pb-1 sm:mx-0 sm:px-0"
    >
      <nav
        aria-label={lang === "de" ? "Rechnungsquelle" : "Источник счетов"}
        className="flex w-max min-w-full justify-center gap-1"
      >
        <Button
          type="button"
          size="sm"
          className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
          variant="ghost"
          data-workspace-tab
          aria-current={
            !datevActive &&
            !incomingActive &&
            !settlementsActive &&
            !conciergeActive &&
            !basketsActive
              ? "page"
              : undefined
          }
          onClick={() => onSyncQuery({ source: null, datev_mode: null }, { replace: false })}
        >
          <FileOutput className="size-4" aria-hidden />
          {lang === "de" ? "Ausgangsrechnungen" : "Исходящие"}
        </Button>
        <Button
          type="button"
          size="sm"
          className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
          variant="ghost"
          data-workspace-tab
          aria-current={incomingActive ? "page" : undefined}
          onClick={() =>
            onSyncQuery({ source: "incoming", invoice: null, datev_mode: null }, { replace: false })
          }
        >
          <FileInput className="size-4" aria-hidden />
          {lang === "de" ? "Eingangsrechnungen" : "Входящие"}
        </Button>
        <Button
          type="button"
          size="sm"
          className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
          variant="ghost"
          data-workspace-tab
          aria-current={datevActive ? "page" : undefined}
          onClick={() => onSyncQuery({ source: "datev", invoice: null }, { replace: false })}
        >
          <Landmark className="size-4" aria-hidden />
          {lang === "de" ? "Aus DATEV" : "Из DATEV"}
        </Button>
        <Button
          type="button"
          size="sm"
          className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
          variant="ghost"
          data-workspace-tab
          aria-current={settlementsActive ? "page" : undefined}
          onClick={() =>
            onSyncQuery(
              { source: "settlements", invoice: null, datev_mode: null },
              { replace: false },
            )
          }
        >
          <FileWarning className="size-4" aria-hidden />
          {lang === "de" ? "Abrechnung bei Kündigung" : "Расчёты при расторжении"}
        </Button>
        {canReadBasketBillingQueue(userRole) ? (
          <Button
            type="button"
            size="sm"
            className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
            variant="ghost"
            data-workspace-tab
            aria-current={basketsActive ? "page" : undefined}
            onClick={() =>
              onSyncQuery(
                { source: "baskets", invoice: null, datev_mode: null },
                { replace: false },
              )
            }
          >
            <ShoppingBasket className="size-4" aria-hidden />
            {lang === "de" ? "Körbe zur Abrechnung" : "Корзины к выставлению"}
            {basketBadge ? (
              <Badge
                variant="secondary"
                className="ml-1 rounded-full px-1.5 py-0 text-[11px] tabular-nums"
                data-testid="basket-billing-badge"
              >
                {basketBadge}
              </Badge>
            ) : null}
          </Button>
        ) : null}
        {canReadConciergeBillingQueue(userRole) ? (
          <Button
            type="button"
            size="sm"
            className="min-h-9 min-w-0 rounded-md px-3 text-xs pointer-coarse:min-h-11 sm:h-8 sm:min-h-0"
            variant="ghost"
            data-workspace-tab
            aria-current={conciergeActive ? "page" : undefined}
            onClick={() =>
              onSyncQuery(
                { source: "concierge", invoice: null, datev_mode: null },
                { replace: false },
              )
            }
          >
            <ConciergeBell className="size-4" aria-hidden />
            {lang === "de" ? "Concierge zur Abrechnung" : "Concierge к выставлению"}
            {conciergeBadge ? (
              <Badge
                variant="secondary"
                className="ml-1 rounded-full px-1.5 py-0 text-[11px] tabular-nums"
                data-testid="concierge-billing-badge"
              >
                {conciergeBadge}
              </Badge>
            ) : null}
          </Button>
        ) : null}
      </nav>
    </div>
  );
}
