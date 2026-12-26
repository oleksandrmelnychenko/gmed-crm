import { describe, expect, it } from "vitest";

import type { AgencyServiceItem } from "@/pages/contracts/model/types";

import { catalogServiceLine } from "./catalog-service-line";
import type { TaxProfileOption } from "./types";

const service = { id: "s", service_key: "k", service_name: "Concierge Service Plus", name_ru: "Консьерж Плюс", unit_label: "day" } as AgencyServiceItem;
const profile = (id: string, vat_rate: string, vat_category: string) => ({ id, vat_rate, vat_category, is_active: true }) as TaxProfileOption;
const profiles = [profile("costs", "0", "pass_through"), profile("free", "0", "exempt"), profile("full", "19", "standard")];

describe("a service of the catalogue on a free invoice", () => {
  it("brings its price, unit and tax", () => {
    expect(catalogServiceLine("line-1", { service, unitPrice: "300", vatRate: "19.00" }, profiles, "de"))
      .toMatchObject({ description: "Concierge Service Plus", unit: "Tag", unitPriceNet: "300,00", quantity: "1", taxProfileId: "full" });
  });

  it("speaks the language of the document and is no passed-through cost at 0 %", () => {
    expect(catalogServiceLine("line-1", { service, unitPrice: 450, vatRate: 0 }, profiles, "ru"))
      .toMatchObject({ description: "Консьерж Плюс", unit: "день", taxProfileId: "free" });
  });

  it("keeps the rate when no tax profile fits", () => {
    expect(catalogServiceLine("line-1", { service, unitPrice: 450, vatRate: 7 }, [], "de"))
      .toMatchObject({ taxProfileId: "", vatRate: "7", vatCategory: "reduced" });
  });
});
