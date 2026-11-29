import {
  BadgeCheck,
  FilePlus2,
  FileSignature,
  History,
  ReceiptText,
  ShieldCheck,
  UsersRound,
  Wallet,
} from "lucide-react";

import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  isPatientFinanceHubTab,
  isPatientTeamHubTab,
} from "../../model/patient-navigation";

export function PatientHubSubNav({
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
}) {
  const de = lang === "de";

  if (isPatientFinanceHubTab(activeTab)) {
    const items = [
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
    ].filter((item) => item.visible);

    if (items.length <= 1) return null;

    return (
      <nav
        role="tablist"
        aria-label={de ? "Finanzen & Verträge" : "Финансы и договоры"}
        data-testid="patient-finance-hub-subnav"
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
  }

  if (isPatientTeamHubTab(activeTab)) {
    const items = [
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
    ].filter((item) => item.visible);

    if (items.length <= 1) return null;

    return (
      <nav
        role="tablist"
        aria-label={de ? "Kontakte, Team & Verlauf" : "Связи, команда и история"}
        data-testid="patient-team-hub-subnav"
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
  }

  return null;
}
