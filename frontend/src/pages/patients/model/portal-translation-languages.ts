export const PORTAL_TRANSLATION_LANGUAGES = ["ru", "uk", "en", "es", "de"] as const;

export type PortalTranslationLanguage = (typeof PORTAL_TRANSLATION_LANGUAGES)[number];

function asTranslationLanguage(value: string | null | undefined): PortalTranslationLanguage | null {
  const code = (value ?? "").trim().toLowerCase().split(/[-_]/)[0];
  const normalized = code === "ua" ? "uk" : code;
  return (PORTAL_TRANSLATION_LANGUAGES as readonly string[]).includes(normalized)
    ? (normalized as PortalTranslationLanguage)
    : null;
}

export function portalTranslationDefaultLanguage(
  accountLanguage: string | null | undefined,
  portalLanguage: string,
): PortalTranslationLanguage {
  return asTranslationLanguage(accountLanguage) ?? asTranslationLanguage(portalLanguage) ?? "ru";
}

export const PORTAL_TRANSLATION_LANGUAGE_KEYS: Record<PortalTranslationLanguage, string> = {
  ru: "portal_translation_language_ru",
  uk: "portal_translation_language_uk",
  en: "portal_translation_language_en",
  es: "portal_translation_language_es",
  de: "portal_translation_language_de",
};
