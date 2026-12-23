import { describe, expect, it } from "vitest";
import { t } from "@/lib/i18n";
import {
  isPatientFinanceHubTab,
  isPatientTeamHubTab,
  patientNavItemMatchesTab,
  patientWorkspaceNavigation,
} from "./patient-navigation";
import {
  canViewPatientFinanceSurface,
  normalizePatientDetailTab,
} from "./detail-model";

describe("patient navigation", () => {
  it.each(["ru", "de"] as const)(
    "consolidates the sidebar into 8 structured items across 3 groups (%s)",
    (lang) => {
      const items = patientWorkspaceNavigation("ceo", lang, t(lang));
      expect(items).toHaveLength(8);
      expect([...new Set(items.map((item) => item.group))]).toEqual([
        "work",
        "medical",
        "finance_team",
      ]);
      expect(new Set(items.map((item) => item.key)).size).toBe(items.length);
      expect(items.map((item) => item.key)).toEqual([
        "profile",
        "orders",
        "appointments",
        "clinical",
        "imaging",
        "documents",
        "invoices",
        "relations",
      ]);
      expect(items.every((item) => item.label && item.groupLabel)).toBe(true);
    },
  );

  it("shows the images to the CEO alone, above the documents", () => {
    for (const role of ["ceo_assistant", "patient_manager"]) {
      const keys = patientWorkspaceNavigation(role, "ru", t("ru")).map((item) => item.key);
      expect(keys).toContain("clinical");
      expect(keys).not.toContain("imaging");
    }
  });

  it("highlights the finance and team hubs for all consolidated sub-tabs", () => {
    const items = patientWorkspaceNavigation("ceo", "ru", t("ru"));
    const financeHub = items.find((item) => item.key === "invoices")!;
    const teamHub = items.find((item) => item.key === "relations")!;

    for (const tab of ["invoices", "billing", "finance", "contracts"]) {
      expect(isPatientFinanceHubTab(tab)).toBe(true);
      expect(patientNavItemMatchesTab(financeHub, tab)).toBe(true);
      expect(patientNavItemMatchesTab(teamHub, tab)).toBe(false);
    }

    for (const tab of ["relations", "curators", "workflow", "timeline"]) {
      expect(isPatientTeamHubTab(tab)).toBe(true);
      expect(patientNavItemMatchesTab(teamHub, tab)).toBe(true);
      expect(patientNavItemMatchesTab(financeHub, tab)).toBe(false);
    }
  });

  it.each([
    "ceo",
    "ceo_assistant",
    "patient_manager",
    "billing",
    "it_admin",
    "doctor",
    "lab",
    "partner",
    undefined,
  ])("matches financial API access for %s, including direct links", (role) => {
    const allowed = [
      "ceo",
      "ceo_assistant",
      "patient_manager",
      "billing",
    ].includes(role ?? "");
    expect(canViewPatientFinanceSurface(role)).toBe(allowed);
    const hasFinanceHub = patientWorkspaceNavigation(role, "ru", t("ru")).some(
      (item) => isPatientFinanceHubTab(item.key),
    );
    expect(hasFinanceHub).toBe(allowed);
    expect(
      normalizePatientDetailTab("finance", {
        canViewFinance: allowed,
        canViewInvoices: true,
        canViewDocuments: true,
        canViewContracts: true,
        canViewOperationalSurface: true,
      }),
    ).toBe(allowed ? "finance" : "profile");
    expect(
      normalizePatientDetailTab("billing", {
        canViewFinance: true,
        canViewInvoices: allowed,
        canViewDocuments: true,
        canViewContracts: true,
        canViewOperationalSurface: true,
      }),
    ).toBe(allowed ? "billing" : "profile");
  });

  it("lists appointments and orders for the concierge, no invoices", () => {
    const keys = patientWorkspaceNavigation("concierge", "ru", t("ru")).map(
      (item) => item.key,
    );
    expect(keys).toContain("appointments");
    expect(keys).toContain("orders");
    expect(keys).not.toContain("invoices");
  });
});
