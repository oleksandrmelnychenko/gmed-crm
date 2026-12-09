import { afterEach, describe, expect, it, vi } from "vitest";

const apiMocks = vi.hoisted(() => ({
  apiFetch: vi.fn(),
  clearApiCache: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  apiFetch: apiMocks.apiFetch,
  clearApiCache: apiMocks.clearApiCache,
}));

import {
  getPortalLang,
  normalizePortalLang,
  persistPortalLanguage,
  PORTAL_LANGUAGE_LABELS,
  PORTAL_LANGUAGES,
  portalLocale,
  portalText,
  resetPortalLang,
  setPortalLang,
} from "./portal-i18n";

describe("portal-i18n", () => {
  afterEach(() => {
    resetPortalLang();
    apiMocks.apiFetch.mockReset();
    apiMocks.clearApiCache.mockReset();
  });

  it("exposes all four portal languages and labels", () => {
    expect(PORTAL_LANGUAGES).toEqual(["de", "ru", "en", "es"]);
    expect(PORTAL_LANGUAGE_LABELS.de).toEqual({ short: "DE", native: "Deutsch" });
    expect(PORTAL_LANGUAGE_LABELS.ru).toEqual({ short: "RU", native: "Русский" });
    expect(PORTAL_LANGUAGE_LABELS.en).toEqual({ short: "EN", native: "English" });
    expect(PORTAL_LANGUAGE_LABELS.es).toEqual({ short: "ES", native: "Español" });
  });

  it("normalizes language codes, variants, and unknown values cleanly", () => {
    expect(normalizePortalLang("DE")).toBe("de");
    expect(normalizePortalLang("de-DE")).toBe("de");
    expect(normalizePortalLang("ru_RU")).toBe("ru");
    expect(normalizePortalLang("en-US")).toBe("en");
    expect(normalizePortalLang("English")).toBe("en");
    expect(normalizePortalLang("es-ES")).toBe("es");
    expect(normalizePortalLang("Español")).toBe("es");
    expect(normalizePortalLang("fr", "en")).toBe("en");
    expect(normalizePortalLang(null, "de")).toBe("de");
  });

  it("selects localized copy via portalText and maps BCP-47 locales", () => {
    const copy = {
      de: "Dokumente",
      ru: "Документы",
      en: "Documents",
      es: "Documentos",
    };
    expect(portalText("de", copy)).toBe("Dokumente");
    expect(portalText("ru", copy)).toBe("Документы");
    expect(portalText("en", copy)).toBe("Documents");
    expect(portalText("es", copy)).toBe("Documentos");

    expect(portalLocale("de")).toBe("de-DE");
    expect(portalLocale("ru")).toBe("ru-RU");
    expect(portalLocale("en")).toBe("en-GB");
    expect(portalLocale("es")).toBe("es-ES");
  });

  it("stores and restores portal language overrides", () => {
    setPortalLang("en");
    expect(getPortalLang()).toBe("en");

    setPortalLang("es");
    expect(getPortalLang()).toBe("es");

    setPortalLang("de");
    expect(getPortalLang()).toBe("de");
  });

  it("persists preferred_language via PUT /me/profile and clears profile caches", async () => {
    apiMocks.apiFetch.mockResolvedValueOnce({ preferred_language: "es" });

    await persistPortalLanguage("es");

    expect(apiMocks.apiFetch).toHaveBeenCalledWith("/me/profile", {
      method: "PUT",
      body: JSON.stringify({ preferred_language: "es" }),
    });
    expect(apiMocks.clearApiCache).toHaveBeenCalledWith("/me/profile");
    expect(apiMocks.clearApiCache).toHaveBeenCalledWith("/auth/me");
  });
});
