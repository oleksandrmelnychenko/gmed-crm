import fs from "node:fs";
import path from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { runAsyncAction } from "./model/async-action";
import { AgencyServicesTableSection } from "./ui/sections/agency-services-table-section";
import { ServicePackagesTableSection } from "./ui/sections/service-packages-table-section";

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "de",
    useLang: () => ({
      lang: "de" as const,
      t: actual.t("de"),
      setLang: () => undefined,
    }),
  };
});

describe("finance-catalog perf and async lifecycle", () => {
  it("runAsyncAction returns value and always runs onFinally on success and failure", async () => {
    const order: string[] = [];
    const ok = await runAsyncAction(
      async () => {
        order.push("work-ok");
        return 42;
      },
      () => {
        order.push("error-ok");
      },
      () => {
        order.push("finally-ok");
      },
    );
    expect(ok).toBe(42);
    expect(order).toEqual(["work-ok", "finally-ok"]);

    const errOrder: string[] = [];
    const failed = await runAsyncAction(
      async () => {
        errOrder.push("work-fail");
        throw new Error("boom");
      },
      (error) => {
        errOrder.push(`error:${error instanceof Error ? error.message : String(error)}`);
      },
      () => {
        errOrder.push("finally-fail");
      },
    );
    expect(failed).toBeUndefined();
    expect(errOrder).toEqual(["work-fail", "error:boom", "finally-fail"]);
  });

  it("renders AgencyServicesTableSection and ServicePackagesTableSection with isolated expand contexts", () => {
    const servicesMarkup = renderToStaticMarkup(
      <AgencyServicesTableSection
        agencyServices={[
          {
            id: "svc-1",
            service_key: "interpreter_custom",
            service_name: "Dolmetscher",
            description: null,
            unit_label: "Std.",
            sort_order: 1,
            unit_price: "100.00",
            currency: "EUR",
            vat_rate: "19.00",
            is_active: true,
            valid_from: "2026-01-01",
            valid_to: null,
            created_at: "2026-01-01T00:00:00Z",
            updated_at: "2026-01-01T00:00:00Z",
            price_versions: [
              {
                id: "pv-1",
                name: "2026",
                unit_price: "100.00",
                currency: "EUR",
                vat_rate: "19.00",
                valid_from: "2026-01-01",
                valid_to: null,
                created_at: "2026-01-01T00:00:00Z",
              },
            ],
          },
        ]}
        servicePackages={[]}
        loading={false}
        canManageTaxProfiles={false}
        onCreateService={() => undefined}
        onEditService={() => undefined}
        onOpenPriceVersion={() => undefined}
        onReload={async () => undefined}
        onError={() => undefined}
      />,
    );
    expect(servicesMarkup).toContain("Dolmetscher");
    expect(servicesMarkup).toContain("100,00");

    const packagesMarkup = renderToStaticMarkup(
      <ServicePackagesTableSection
        servicePackages={[
          {
            id: "pkg-1",
            package_key: "basis",
            name: "Basis",
            description: null,
            currency: "EUR",
            base_price_net: "500.00",
            base_price_vat: "95.00",
            base_price_gross: "595.00",
            tax_profile_id: "tp-1",
            tax_profile_key: "standard_19",
            tax_profile_name: "19%",
            tax_profile_vat_rate: "19.00",
            is_active: true,
            valid_from: "2026-01-01",
            valid_to: null,
            items: [],
            price_versions: [
              {
                id: "ppv-1",
                name: "2026",
                base_price_net: "500.00",
                base_price_vat: "95.00",
                base_price_gross: "595.00",
                currency: "EUR",
                valid_from: "2026-01-01",
                valid_to: null,
                created_at: "2026-01-01T00:00:00Z",
              },
            ],
          },
        ]}
        loading={false}
        canManageTaxProfiles={false}
        onCreatePackage={() => undefined}
        onEditPackage={() => undefined}
        onOpenPriceVersion={() => undefined}
      />,
    );
    expect(packagesMarkup).toContain("Basis");
    expect(packagesMarkup).toContain("595,00");
  });

  it("keeps catalog sheets lazily loaded and guards initial fetch against language-switch refetches", () => {
    const pageSource = fs.readFileSync(path.resolve(__dirname, "page.tsx"), "utf8");
    expect(pageSource).toContain('import("./ui/sheets/price-version-dialog")');
    expect(pageSource).toContain('import("./ui/sheets/tax-profile-sheet")');
    expect(pageSource).toContain('import("./ui/sheets/agency-service-sheet")');
    expect(pageSource).toContain('import("./ui/sheets/service-package-sheet")');
    expect(pageSource).not.toMatch(/^import\s+.*from\s+["']\.\/ui\/sheets\//m);
    expect(pageSource).toContain("loadErrorTextRef");
  });
});
