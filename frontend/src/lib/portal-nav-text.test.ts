import { describe, expect, it } from "vitest";

import { portalNavText } from "./portal-nav-text";
import { PATIENT_PORTAL_NAV_GROUPS, listPatientPortalNavItems } from "./staff-route-access";

describe("the menu of the cabinet", () => {
  it("has every entry in English and Spanish", () => {
    const keys = [...listPatientPortalNavItems(), ...PATIENT_PORTAL_NAV_GROUPS].map((item) => item.labelKey);
    expect(keys.length).toBeGreaterThan(10);
    for (const lang of ["en", "es"] as const) {
      const texts = portalNavText({}, lang);
      expect(keys.filter((key) => !texts[key]), lang).toEqual([]);
    }
    const german = { nav_chat: "Chat" };
    expect(portalNavText(german, "de")).toBe(german);
  });
});
