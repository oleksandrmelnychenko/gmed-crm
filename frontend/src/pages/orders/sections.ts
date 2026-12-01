import {
  Activity,
  CalendarClock,
  FileText,
  RefreshCw,
  Wallet,
  type LucideIcon,
} from "lucide-react";

import { uiText, type Lang } from "@/lib/i18n";

export type OrderSectionKey =
  | "overview"
  | "planning"
  | "execution"
  | "commercial"
  | "followup";

export type OrderPlanningStep = "appointments" | "plan" | "interpreters";

export type OrderCommercialSubTab = "basket" | "services" | "invoices" | "supplier-invoices";

export type OrderFollowupSubTab = "milestones" | "tasks";

export type OrderSectionGroup = "context" | "workflow" | "commercial";

export type OrderSectionDefinition = {
  key: OrderSectionKey;
  group: OrderSectionGroup;
  icon: LucideIcon;
  labelKey: string;
};

export const ORDER_WORKSPACE_SECTIONS: readonly OrderSectionDefinition[] = [
  {
    key: "overview",
    group: "context",
    icon: FileText,
    labelKey: "orders_section_overview",
  },
  {
    key: "planning",
    group: "workflow",
    icon: CalendarClock,
    labelKey: "orders_section_planning",
  },
  {
    key: "execution",
    group: "workflow",
    icon: Activity,
    labelKey: "orders_section_execution",
  },
  {
    key: "followup",
    group: "workflow",
    icon: RefreshCw,
    labelKey: "orders_section_followup",
  },
  {
    key: "commercial",
    group: "commercial",
    icon: Wallet,
    labelKey: "orders_section_commercial",
  },
];

const ORDER_SECTION_KEYS = new Set<OrderSectionKey>(
  ORDER_WORKSPACE_SECTIONS.map((item) => item.key),
);

const LEGACY_SECTION_MAP: Record<string, OrderSectionKey> = {
  pipeline: "overview",
  gates: "overview",
  phase: "overview",
  services: "commercial",
  invoices: "commercial",
  workflow: "followup",
};

export const DEFAULT_ORDER_SECTION: OrderSectionKey = "overview";

export function normalizeOrderSectionKey(
  value: string | null | undefined,
): OrderSectionKey {
  if (!value) return DEFAULT_ORDER_SECTION;
  if (value in LEGACY_SECTION_MAP) {
    return LEGACY_SECTION_MAP[value];
  }
  if (ORDER_SECTION_KEYS.has(value as OrderSectionKey)) {
    return value as OrderSectionKey;
  }
  return DEFAULT_ORDER_SECTION;
}

export function resolveOrderPlanningStep(
  rawStep: string | null | undefined,
): OrderPlanningStep {
  if (rawStep === "appointments" || rawStep === "plan" || rawStep === "interpreters") {
    return rawStep;
  }
  return "appointments";
}

export function resolveOrderCommercialSubTab(
  rawSection: string | null | undefined,
  rawSub: string | null | undefined,
): OrderCommercialSubTab {
  if (rawSub === "basket" || rawSub === "services" || rawSub === "invoices" || rawSub === "supplier-invoices") {
    return rawSub;
  }
  if (rawSection === "invoices") {
    return "supplier-invoices";
  }
  return "services";
}

export function resolveOrderFollowupSubTab(
  rawSection: string | null | undefined,
  rawSub: string | null | undefined,
): OrderFollowupSubTab {
  if (rawSub === "milestones" || rawSub === "tasks") {
    return rawSub;
  }
  if (rawSection === "workflow") {
    return "tasks";
  }
  return "milestones";
}

export function orderSectionLabel(
  section: OrderSectionDefinition,
  lang: Lang,
): string {
  return uiText(section.labelKey, lang);
}

export function orderSectionGroupLabel(
  group: OrderSectionGroup,
  lang: Lang,
): string {
  if (group === "context") {
    return uiText("orders_section_group_context", lang);
  }
  if (group === "workflow") {
    return uiText("orders_section_group_workflow", lang);
  }
  return uiText("orders_section_group_commercial", lang);
}
