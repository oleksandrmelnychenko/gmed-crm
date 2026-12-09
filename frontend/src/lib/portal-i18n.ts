import { useCallback, useEffect, useSyncExternalStore } from "react";

import { apiFetch, clearApiCache } from "@/lib/api";
import * as authModule from "@/lib/auth";
import { ensureLangLoaded, getLang, useLang } from "@/lib/i18n";

export type PortalLang = "de" | "ru" | "en" | "es";

export const PORTAL_LANGUAGES: readonly PortalLang[] = ["de", "ru", "en", "es"] as const;

export const PORTAL_LANGUAGE_LABELS: Record<
  PortalLang,
  { short: string; native: string }
> = {
  de: { short: "DE", native: "Deutsch" },
  ru: { short: "RU", native: "Русский" },
  en: { short: "EN", native: "English" },
  es: { short: "ES", native: "Español" },
};

const PORTAL_LANG_KEY = "gmed_portal_lang";
const STAFF_LANG_KEY = "gmed_lang";
const PORTAL_LANG_EVENT = "gmed-portal-lang-change";
const STAFF_LANG_EVENT = "gmed-lang-change";

let memoryPortalLang: PortalLang | null = null;
let syncingStaffLang = false;

// Some isolated component tests mock `@/lib/auth` with only `useAuth`.
const useSafeOptionalAuthUser: () => ReturnType<typeof authModule.useOptionalAuthUser> =
  Object.prototype.hasOwnProperty.call(authModule, "useOptionalAuthUser")
    ? authModule.useOptionalAuthUser
    : () => {
        try {
          return authModule.useAuth().user;
        } catch {
          return null;
        }
      };

function syncStaffLangStorage(next: "de" | "ru"): void {
  if (typeof window === "undefined") return;
  const apply = () => {
    syncingStaffLang = true;
    try {
      window.localStorage.setItem(STAFF_LANG_KEY, next);
      window.dispatchEvent(new Event(STAFF_LANG_EVENT));
    } catch {
      // Ignore storage errors.
    } finally {
      syncingStaffLang = false;
    }
  };
  apply();
  void ensureLangLoaded(next).then(apply).catch(() => undefined);
}

function parseExplicitPortalLang(value: string | null | undefined): PortalLang | null {
  if (!value) return null;
  const normalized = value.trim().toLowerCase();
  if (!normalized) return null;
  if (
    normalized === "de" ||
    normalized === "deu" ||
    normalized === "ger" ||
    normalized === "german" ||
    normalized === "deutsch" ||
    normalized.startsWith("de-") ||
    normalized.startsWith("de_")
  ) {
    return "de";
  }
  if (
    normalized === "ru" ||
    normalized === "rus" ||
    normalized === "russian" ||
    normalized === "русский" ||
    normalized.startsWith("ru-") ||
    normalized.startsWith("ru_")
  ) {
    return "ru";
  }
  if (
    normalized === "en" ||
    normalized === "eng" ||
    normalized === "english" ||
    normalized.startsWith("en-") ||
    normalized.startsWith("en_")
  ) {
    return "en";
  }
  if (
    normalized === "es" ||
    normalized === "spa" ||
    normalized === "spanish" ||
    normalized === "español" ||
    normalized === "espanol" ||
    normalized.startsWith("es-") ||
    normalized.startsWith("es_")
  ) {
    return "es";
  }
  return null;
}

export function normalizePortalLang(
  value: string | null | undefined,
  fallback: PortalLang = "ru",
): PortalLang {
  return parseExplicitPortalLang(value) ?? fallback;
}

export function portalText<T = string>(
  lang: PortalLang | string,
  copy: Record<PortalLang, T>,
): T {
  return copy[normalizePortalLang(lang, "ru")];
}

export function portalLocale(lang: PortalLang | string): string {
  switch (normalizePortalLang(lang, "ru")) {
    case "de":
      return "de-DE";
    case "ru":
      return "ru-RU";
    case "en":
      return "en-GB";
    case "es":
      return "es-ES";
  }
}

function readStoredPortalLang(): PortalLang | null {
  if (typeof window !== "undefined") {
    try {
      const stored = parseExplicitPortalLang(window.localStorage.getItem(PORTAL_LANG_KEY));
      if (stored) return stored;
    } catch {
      // Fall back to in-memory selection when localStorage is unavailable.
    }
  }
  return memoryPortalLang;
}

export function getPortalLang(): PortalLang {
  return readStoredPortalLang() ?? getLang();
}

export function setPortalLang(next: PortalLang): void {
  const normalized = normalizePortalLang(next, "ru");
  memoryPortalLang = normalized;
  if (typeof window !== "undefined") {
    try {
      window.localStorage.setItem(PORTAL_LANG_KEY, normalized);
    } catch {
      // Ignore storage quota / privacy-mode errors.
    }
  }
  if ((normalized === "de" || normalized === "ru") && getLang() !== normalized) {
    syncStaffLangStorage(normalized);
  }
  if (typeof document !== "undefined") {
    document.documentElement.lang = normalized;
  }
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(PORTAL_LANG_EVENT));
  }
}

/** Clears the local portal override (intended for isolated unit tests). */
export function resetPortalLang(): void {
  memoryPortalLang = null;
  if (typeof window !== "undefined") {
    try {
      window.localStorage.removeItem(PORTAL_LANG_KEY);
    } catch {
      // Ignore storage errors.
    }
    window.dispatchEvent(new CustomEvent(PORTAL_LANG_EVENT));
  }
}

export async function persistPortalLanguage(next: PortalLang): Promise<void> {
  const normalized = normalizePortalLang(next, "ru");
  try {
    await apiFetch("/me/profile", {
      method: "PUT",
      body: JSON.stringify({ preferred_language: normalized }),
    });
    clearApiCache("/me/profile");
    clearApiCache("/auth/me");
  } catch {
    // Local preference still takes effect immediately if offline or unauthenticated.
  }
}

function subscribePortalLang(onStoreChange: () => void) {
  if (typeof window === "undefined") {
    return () => {};
  }

  const handleStorage = (event: StorageEvent) => {
    if (!event.key || event.key === PORTAL_LANG_KEY || event.key === STAFF_LANG_KEY) {
      onStoreChange();
    }
  };

  const handleStaffLangChange = () => {
    if (syncingStaffLang) return;
    // Keep DE/RU in lockstep when staff language toggles directly; preserve EN/ES.
    const stored = readStoredPortalLang();
    if (stored === "de" || stored === "ru") {
      const staffLang = getLang();
      if (staffLang !== stored) {
        memoryPortalLang = staffLang;
        try {
          window.localStorage.setItem(PORTAL_LANG_KEY, staffLang);
        } catch {
          // Ignore storage errors.
        }
      }
    }
    onStoreChange();
  };

  window.addEventListener("storage", handleStorage);
  window.addEventListener(PORTAL_LANG_EVENT, onStoreChange);
  window.addEventListener(STAFF_LANG_EVENT, handleStaffLangChange);

  return () => {
    window.removeEventListener("storage", handleStorage);
    window.removeEventListener(PORTAL_LANG_EVENT, onStoreChange);
    window.removeEventListener(STAFF_LANG_EVENT, handleStaffLangChange);
  };
}

function getStoredPortalLangSnapshot(): PortalLang | null {
  return readStoredPortalLang();
}

function getServerStoredPortalLangSnapshot(): PortalLang | null {
  return memoryPortalLang;
}

export function usePortalLang(): {
  portalLang: PortalLang;
  setPortalLang: (next: PortalLang, options?: { persist?: boolean }) => void;
  ptx: <T = string>(copy: Record<PortalLang, T>) => T;
} {
  const { lang, setLang: setStaffLang } = useLang();
  const user = useSafeOptionalAuthUser();
  const storedOverride = useSyncExternalStore<PortalLang | null>(
    subscribePortalLang,
    getStoredPortalLangSnapshot,
    getServerStoredPortalLangSnapshot,
  );

  // If the patient has no explicit local override yet, honor EN/ES from their
  // saved account preference; DE/RU already sync through `useLang()`.
  const userPortalOnlyLang = parseExplicitPortalLang(user?.preferred_language);
  const portalLang: PortalLang =
    storedOverride ??
    (userPortalOnlyLang === "en" || userPortalOnlyLang === "es" ? userPortalOnlyLang : lang);

  useEffect(() => {
    if (typeof document !== "undefined" && user?.role === "patient") {
      document.documentElement.lang = portalLang;
    }
  }, [portalLang, user?.role]);

  const changePortalLang = useCallback(
    (next: PortalLang, options?: { persist?: boolean }) => {
      const normalized = normalizePortalLang(next, "ru");
      setPortalLang(normalized);
      if (normalized === "de" || normalized === "ru") {
        setStaffLang(normalized);
      }
      if (options?.persist && user) {
        void persistPortalLanguage(normalized);
      }
    },
    [setStaffLang, user],
  );

  const ptx = useCallback(
    <T = string>(copy: Record<PortalLang, T>): T => portalText(portalLang, copy),
    [portalLang],
  );

  return {
    portalLang,
    setPortalLang: changePortalLang,
    ptx,
  };
}
