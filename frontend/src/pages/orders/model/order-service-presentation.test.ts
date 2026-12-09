import { describe, expect, it } from "vitest";

import {
  orderServiceDescriptionText,
  priceVersionDisplayName,
  serviceBillingUnitBadgeClass,
  serviceBillingUnitCountLabel,
  serviceBillingUnitLabel,
} from "./order-service-presentation";

describe("serviceBillingUnitCountLabel", () => {
  it("puts the unit in the form of its count (QA T3-21: «2 день»)", () => {
    expect(serviceBillingUnitCountLabel("day", 1, "ru")).toBe("день");
    expect(serviceBillingUnitCountLabel("Tag", 2, "ru")).toBe("дня");
    expect(serviceBillingUnitCountLabel("day", 5, "ru")).toBe("дней");
    expect(serviceBillingUnitCountLabel("hour", 2.5, "ru")).toBe("часа");
    expect(serviceBillingUnitCountLabel("day", 2, "de")).toBe("Tage");
    expect(serviceBillingUnitCountLabel("hour", 1, "de")).toBe("Stunde");
    expect(serviceBillingUnitCountLabel("Sitzung", 3, "de")).toBe("Sitzung");
  });
});

describe("priceVersionDisplayName", () => {
  it("drops the automatic name and writes other dates DD.MM.YYYY", () => {
    const price = { valid_from: "2026-04-13", unit_price: "550.00", currency: "EUR" };
    expect(priceVersionDisplayName({ ...price, name: "2026-04-13 · 550.00 EUR" })).toBeNull();
    expect(priceVersionDisplayName({ ...price, name: "2026-04-13 · 550 EUR" })).toBeNull();
    expect(priceVersionDisplayName({ ...price, name: "Tarif ab 2026-04-13" })).toBe("Tarif ab 13.04.2026");
    // Another date or price is a real name: kept, dates rewritten.
    expect(priceVersionDisplayName({ ...price, name: "2026-01-01 · 500.00 EUR" })).toBe("01.01.2026 · 500.00 EUR");
    expect(priceVersionDisplayName({ ...price, name: "  " })).toBeNull();
    expect(priceVersionDisplayName({ ...price, name: null })).toBeNull();
  });
});

const ru = (value: string) => value;
const de = (_ru: string, value: string) => value;

describe("serviceBillingUnitLabel", () => {
  it.each([
    ["item", "шт.", "Stk."],
    ["Items", "шт.", "Stk."],
    ["Stück", "шт.", "Stk."],
    ["ride", "поездка", "Fahrt"],
    ["Fahrt", "поездка", "Fahrt"],
    ["hour", "час", "Stunde"],
    ["Std.", "час", "Stunde"],
    ["day", "день", "Tag"],
    ["unit", "единица", "Einheit"],
    ["appointment", "приём", "Termin"],
    ["package", "пакет", "Paket"],
  ])("localizes the catalog unit %s", (unitLabel, expectedRu, expectedDe) => {
    expect(serviceBillingUnitLabel(unitLabel, ru)).toBe(expectedRu);
    expect(serviceBillingUnitLabel(unitLabel, de)).toBe(expectedDe);
  });

  it("keeps a custom unit as typed and falls back to a unit when empty", () => {
    expect(serviceBillingUnitLabel(" Pauschale ", de)).toBe("Pauschale");
    expect(serviceBillingUnitLabel("", ru)).toBe("единица");
    expect(serviceBillingUnitLabel(null, de)).toBe("Einheit");
  });

  it("styles counted items like units", () => {
    expect(serviceBillingUnitBadgeClass("item")).toBe(serviceBillingUnitBadgeClass("unit"));
    expect(serviceBillingUnitBadgeClass("ride")).toBe(serviceBillingUnitBadgeClass("Pauschale"));
  });
});

describe("orderServiceDescriptionText", () => {
  const template = "Organisation der Behandlung im Zeitraum [Datum Beginn] bis [Datum Ende] bei Fachärzten für [Fachrichtung 1], [Fachrichtung 2] und [Fachrichtung n].";

  it("fills the catalogue text with the order's period and specialties (release QA 2026-11-30)", () => {
    expect(orderServiceDescriptionText(template, {
      date_from: "2027-01-05",
      date_to: "2027-01-09",
      specialty_names: ["Endokrinologie und Diabetologie"],
    })).toBe("Organisation der Behandlung im Zeitraum 05.01.2027 bis 09.01.2027 bei Fachärzten für Endokrinologie und Diabetologie.");
  });

  it("keeps the specialty placeholders for a reader without the specialties", () => {
    expect(orderServiceDescriptionText(template, { date_from: "2027-01-05", date_to: null, specialty_names: undefined }))
      .toBe("Organisation der Behandlung im Zeitraum 05.01.2027 bis noch festzulegen bei Fachärzten für [Fachrichtung 1], [Fachrichtung 2] und [Fachrichtung n].");
    expect(orderServiceDescriptionText(null, {})).toBe("");
  });
});
