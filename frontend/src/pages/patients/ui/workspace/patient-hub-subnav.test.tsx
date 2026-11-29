import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { t as getTranslations } from "@/lib/i18n";

import { PatientHubSubNav } from "./patient-hub-subnav";

function renderSubNav(
  overrides: Partial<Parameters<typeof PatientHubSubNav>[0]> = {},
) {
  const lang = overrides.lang ?? "ru";
  return renderToStaticMarkup(
    <PatientHubSubNav
      activeTab="invoices"
      lang={lang}
      t={getTranslations(lang)}
      canViewInvoices={true}
      canViewFinance={true}
      canViewContracts={true}
      canViewOperationalSurface={true}
      canViewAssignments={true}
      canViewCareHistory={true}
      onSelectTab={() => {}}
      {...overrides}
    />,
  );
}

describe("PatientHubSubNav", () => {
  it("renders Finance Hub sub-tabs with Patient Invoices first and active state", () => {
    const html = renderSubNav({ activeTab: "invoices" });
    expect(html).toContain('data-testid="patient-finance-hub-subnav"');

    const keys = [...html.matchAll(/data-testid="patient-hub-subtab-([^"]+)"/g)].map(
      (match) => match[1],
    );
    expect(keys).toEqual(["invoices", "billing", "finance", "contracts"]);
    expect(html).toContain('data-testid="patient-hub-subtab-invoices"');
    expect(html).toContain("Счета пациента");
    expect(html).toContain('aria-selected="true"');
  });

  it("respects RBAC flags inside Finance Hub (e.g. concierge without billing/finance)", () => {
    const html = renderSubNav({
      activeTab: "contracts",
      canViewInvoices: false,
      canViewFinance: false,
      canViewContracts: true,
    });
    // Only 1 visible sub-tab -> bar is omitted to avoid redundant single-tab chrome
    expect(html).toBe("");
  });

  it("renders Team Hub sub-tabs in order and filters by permissions", () => {
    const fullHtml = renderSubNav({ activeTab: "relations", lang: "de" });
    expect(fullHtml).toContain('data-testid="patient-team-hub-subnav"');
    const fullKeys = [...fullHtml.matchAll(/data-testid="patient-hub-subtab-([^"]+)"/g)].map(
      (match) => match[1],
    );
    expect(fullKeys).toEqual(["relations", "curators", "workflow", "timeline"]);
    expect(fullHtml).toContain("Familie &amp; Zahler");

    const restrictedHtml = renderSubNav({
      activeTab: "relations",
      canViewAssignments: false,
      canViewCareHistory: false,
    });
    const restrictedKeys = [
      ...restrictedHtml.matchAll(/data-testid="patient-hub-subtab-([^"]+)"/g),
    ].map((match) => match[1]);
    expect(restrictedKeys).toEqual(["relations", "workflow"]);
  });

  it("renders nothing for non-hub primary tabs", () => {
    expect(renderSubNav({ activeTab: "profile" })).toBe("");
    expect(renderSubNav({ activeTab: "orders" })).toBe("");
    expect(renderSubNav({ activeTab: "appointments" })).toBe("");
    expect(renderSubNav({ activeTab: "clinical" })).toBe("");
    expect(renderSubNav({ activeTab: "documents" })).toBe("");
  });
});
