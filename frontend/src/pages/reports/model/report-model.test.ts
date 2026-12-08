import { afterEach, describe, expect, it, vi } from "vitest";

import { getRevenueReportsText } from "@/lib/i18n/catalogs/revenue";

import {
  BLOB_URL_REVOKE_DELAY_MS,
  REPORTS_TABLE_MOBILE_DETAIL_COLUMNS,
  formatDays,
  formatHours,
  leadCountryLabel,
  triggerBlobDownload,
} from "./report-model";

describe("top lead countries (QA E3-06)", () => {
  it("names ISO codes in the UI language and translates 'not specified'", () => {
    expect(leadCountryLabel({ country: "DE" }, "ru", "Не указана")).toBe("Германия");
    expect(leadCountryLabel({ country: "DE" }, "de", "Nicht angegeben")).toBe("Deutschland");
    expect(leadCountryLabel({ country: null, label: null }, "ru", "Не указана")).toBe("Не указана");
    expect(leadCountryLabel({ country: null, label: "Atlantis" }, "de", "Nicht angegeben")).toBe("Atlantis");
  });

  it("counts countries with the right word form", () => {
    expect(getRevenueReportsText("ru").sales.leadCountries(1)).toBe("1 страна по лидам");
    expect(getRevenueReportsText("ru").sales.leadCountries(3)).toBe("3 страны по лидам");
    expect(getRevenueReportsText("ru").sales.leadCountries(5)).toBe("5 стран по лидам");
    expect(getRevenueReportsText("de").sales.leadCountries(1)).toBe("1 Lead-Land");
    expect(getRevenueReportsText("de").sales.countryNotSpecified).toBe("Nicht angegeben");
  });
});

describe("report durations (QA E-25)", () => {
  it("uses the UI language unit and a decimal comma", () => {
    expect(formatDays(2.34, "-", "ru")).toBe("2,3 дн.");
    expect(formatDays(2.34, "-", "de")).toBe("2,3 Tage");
    expect(formatHours(3.4, "-", "ru")).toBe("3,4 ч");
    expect(formatHours(3.4, "-", "de")).toBe("3,4 Std.");
  });

  it("keeps the empty label when there is no value", () => {
    expect(formatDays(null, "keine Basis", "de")).toBe("keine Basis");
    expect(formatHours(Number.NaN, "нет", "ru")).toBe("нет");
  });
});

describe("reports mobile detail columns", () => {
  it("exposes financial, cost, and capacity metrics on every report table", () => {
    expect(Object.keys(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS)).toHaveLength(9);
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.forecastQuotePipeline).toEqual(
      expect.arrayContaining(["gross", "weighted"]),
    );
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.forecastClinicCapacity).toEqual(
      expect.arrayContaining(["patients", "orders"]),
    );
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.clinics).toEqual(
      expect.arrayContaining(["gross", "appointments", "delivered", "feedback", "followup"]),
    );
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.serviceTypes).toContain("gross");
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.medicalProviders).toContain("gross");
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.providerCosts).toEqual(
      expect.arrayContaining(["latest_value", "avg", "change", "first", "last"]),
    );
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.nonMedicalProviders).toContain("gross");
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.countries).toContain("gross");
    expect(REPORTS_TABLE_MOBILE_DETAIL_COLUMNS.doctors).toEqual(
      expect.arrayContaining(["gross", "treatment", "response", "followup"]),
    );
  });
});

describe("triggerBlobDownload (iOS WebKit CSV export)", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("appends, clicks, removes the anchor and delays URL.revokeObjectURL by 60s", () => {
    vi.useFakeTimers();
    const calls: string[] = [];
    const anchor = {
      href: "",
      download: "",
      click: vi.fn(() => calls.push("click")),
      remove: vi.fn(() => calls.push("remove")),
    };
    const appendChild = vi.fn(() => {
      calls.push("append");
      return anchor;
    });
    vi.stubGlobal("document", {
      createElement: vi.fn(() => anchor),
      body: { appendChild },
    });
    const createObjectURL = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:report-csv");
    const revokeObjectURL = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);

    triggerBlobDownload(new Blob(["a;b"]), "report.csv");

    expect(createObjectURL).toHaveBeenCalledTimes(1);
    expect(anchor.href).toBe("blob:report-csv");
    expect(anchor.download).toBe("report.csv");
    expect(calls).toEqual(["append", "click", "remove"]);
    expect(revokeObjectURL).not.toHaveBeenCalled();

    vi.advanceTimersByTime(BLOB_URL_REVOKE_DELAY_MS - 1);
    expect(revokeObjectURL).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1);
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:report-csv");
  });
});
