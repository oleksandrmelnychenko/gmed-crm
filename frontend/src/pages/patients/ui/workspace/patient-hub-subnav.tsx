import { memo } from "react";
import {
  BadgeCheck,
  FilePlus2,
  FileSignature,
  History,
  ReceiptText,
  ShieldCheck,
  UsersRound,
  Wallet,
  type LucideIcon,
} from "lucide-react";

import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  isPatientFinanceHubTab,
  isPatientTeamHubTab,
} from "../../model/patient-navigation";

type HubSubNavItem = {
  key: string;
  label: string;
  icon: LucideIcon;
  visible: boolean;
};

export const PatientHubSubNav = memo(function PatientHubSubNav({
  activeTab,
  lang,
  t,
  canViewInvoices,
  canViewFinance,
  canViewContracts,
  canViewOperationalSurface,
  canViewAssignments,
  canViewCareHistory,
  onSelectTab,
  onPreloadTab,
}: {
  activeTab: string;
  lang: Lang;
  t: Translations;
  canViewInvoices: boolean;
  canViewFinance: boolean;
  canViewContracts: boolean;
  canViewOperationalSurface: boolean;
  canViewAssignments: boolean;
  canViewCareHistory: boolean;
  onSelectTab: (tab: string) => void;
  onPreloadTab?: (tab: string) => void;
}) {
  const de = lang === "de";

  let ariaLabel = "";
  let testId = "";
  let rawItems: HubSubNavItem[] | null = null;

  if (isPatientFinanceHubTab(activeTab)) {
    ariaLabel = de ? "Finanzen & Verträge" : "Финансы и договоры";
    testId = "patient-finance-hub-subnav";
    rawItems = [
      {
        key: "invoices",
        label: de ? "Patientenrechnungen" : "Счета пациента",
        icon: ReceiptText,
        visible: canViewInvoices,
      },
      {
        key: "billing",
        label: de ? "Zur Abrechnung" : "К выставлению",
        icon: FilePlus2,
        visible: canViewInvoices,
      },
      {
        key: "finance",
        label: de ? "Saldo & Zeiträume" : "Баланс и периоды",
        icon: Wallet,
        visible: canViewFinance,
      },
      {
        key: "contracts",
        label: de ? "Verträge & Pakete" : "Договоры и пакеты",
        icon: FileSignature,
        visible: canViewContracts,
      },
    ];
  } else if (isPatientTeamHubTab(activeTab)) {
    ariaLabel = de ? "Kontakte, Team & Verlauf" : "Связи, команда и история";
    testId = "patient-team-hub-subnav";
    rawItems = [
      {
        key: "relations",
        label: de ? "Familie & Zahler" : "Семья и плательщики",
        icon: UsersRound,
        visible: canViewOperationalSurface,
      },
      {
        key: "curators",
        label: t.patients_assign_owner,
        icon: ShieldCheck,
        visible: canViewAssignments,
      },
      {
        key: "workflow",
        label: t.patients_workflow,
        icon: BadgeCheck,
        visible: canViewOperationalSurface,
      },
      {
        key: "timeline",
        label: t.patients_timeline,
        icon: History,
        visible: canViewCareHistory,
      },
    ];
  }

  if (!rawItems) return null;

  const items = rawItems.filter((item) => item.visible);
  if (items.length <= 1) return null;

  return (
    <nav
      role="tablist"
      aria-label={ariaLabel}
      data-testid={testId}
      className="flex flex-wrap gap-1.5 rounded-xl border border-border/70 bg-card p-1.5"
    >
      {items.map((item) => {
        const isActive = activeTab === item.key;
        const Icon = item.icon;
        return (
          <button
            key={item.key}
            type="button"
            role="tab"
            aria-selected={isActive}
            data-testid={`patient-hub-subtab-${item.key}`}
            onMouseEnter={onPreloadTab ? () => onPreloadTab(item.key) : undefined}
            onFocus={onPreloadTab ? () => onPreloadTab(item.key) : undefined}
            onClick={() => onSelectTab(item.key)}
            className={cn(
              "inline-flex min-h-9 items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              isActive
                ? "bg-primary text-primary-foreground shadow-xs"
                : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
            )}
          >
            <Icon className="size-3.5 shrink-0" />
            <span>{item.label}</span>
          </button>
        );
      })}
    </nav>
  );
});
