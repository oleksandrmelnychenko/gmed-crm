import { describe, expect, it } from "vitest";

import {
  DEFAULT_ORDER_SECTION,
  ORDER_WORKSPACE_SECTIONS,
  normalizeOrderSectionKey,
  orderSectionLabel,
  resolveOrderCommercialSubTab,
  resolveOrderFollowupSubTab,
  resolveOrderPlanningStep,
} from "./sections";

describe("order workspace sections", () => {
  it("exposes exactly 5 canonical workspace sections in workflow order", () => {
    expect(ORDER_WORKSPACE_SECTIONS.map((s) => s.key)).toEqual([
      "overview",
      "planning",
      "execution",
      "followup",
      "commercial",
    ]);
    for (const section of ORDER_WORKSPACE_SECTIONS) {
      expect(orderSectionLabel(section, "ru").trim().length).toBeGreaterThan(0);
      expect(orderSectionLabel(section, "de").trim().length).toBeGreaterThan(0);
    }
  });

  it("maps legacy section URL keys to the consolidated 5 sections", () => {
    expect(normalizeOrderSectionKey("pipeline")).toBe("overview");
    expect(normalizeOrderSectionKey("gates")).toBe("overview");
    expect(normalizeOrderSectionKey("phase")).toBe("overview");
    expect(normalizeOrderSectionKey("services")).toBe("commercial");
    expect(normalizeOrderSectionKey("invoices")).toBe("commercial");
    expect(normalizeOrderSectionKey("workflow")).toBe("followup");
  });

  it("falls back to overview for missing or unknown sections", () => {
    expect(normalizeOrderSectionKey(null)).toBe(DEFAULT_ORDER_SECTION);
    expect(normalizeOrderSectionKey(undefined)).toBe(DEFAULT_ORDER_SECTION);
    expect(normalizeOrderSectionKey("")).toBe(DEFAULT_ORDER_SECTION);
    expect(normalizeOrderSectionKey("nonexistent")).toBe(DEFAULT_ORDER_SECTION);
  });

  it("resolves planning sub-steps with appointments default", () => {
    expect(resolveOrderPlanningStep(null)).toBe("appointments");
    expect(resolveOrderPlanningStep("unknown")).toBe("appointments");
    expect(resolveOrderPlanningStep("appointments")).toBe("appointments");
    expect(resolveOrderPlanningStep("plan")).toBe("plan");
    expect(resolveOrderPlanningStep("interpreters")).toBe("interpreters");
  });

  it("resolves commercial sub-tabs including legacy ?section=invoices deep-link", () => {
    expect(resolveOrderCommercialSubTab("commercial", null)).toBe("services");
    expect(resolveOrderCommercialSubTab("services", null)).toBe("services");
    expect(resolveOrderCommercialSubTab("invoices", null)).toBe("supplier-invoices");
    expect(resolveOrderCommercialSubTab("commercial", "invoices")).toBe("invoices");
    expect(resolveOrderCommercialSubTab("commercial", "supplier-invoices")).toBe("supplier-invoices");
    expect(resolveOrderCommercialSubTab("invoices", "services")).toBe("services");
    expect(resolveOrderCommercialSubTab("commercial", "basket")).toBe("basket");
  });

  it("resolves followup sub-tabs including legacy ?section=workflow deep-link", () => {
    expect(resolveOrderFollowupSubTab("followup", null)).toBe("milestones");
    expect(resolveOrderFollowupSubTab("workflow", null)).toBe("tasks");
    expect(resolveOrderFollowupSubTab("followup", "tasks")).toBe("tasks");
    expect(resolveOrderFollowupSubTab("workflow", "milestones")).toBe("milestones");
  });
});
