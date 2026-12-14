import { createContext, createElement, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { apiFetch } from "./api";
import { appearanceStorageKey, BUILTIN_THEMES, DEFAULT_SELECTED_THEME_ID, DEFAULT_THEME, parseAppearancePreferences, type AppearancePreferences } from "./appearance-theme";

type Update = (current: AppearancePreferences) => AppearancePreferences;
const Context = createContext<{ preferences: AppearancePreferences; save: (update: Update) => Promise<void> } | null>(null);

function cached(key: string | null) {
  try { return key ? localStorage.getItem(key) : null; } catch { return null; }
}

function createAppearanceWriter(): {
  save: (update: Update) => Promise<void>;
  setWriter: (next: ((update: Update) => Promise<void>) | null) => void;
} {
  let active: ((update: Update) => Promise<void>) | null = null;
  return {
    save: (update) => active?.(update) ?? Promise.reject(new Error("Account required")),
    setWriter: (next) => { active = next; },
  };
}

export function AppearanceProvider({ userId, portalMode, children }: {
  userId: string | null; portalMode?: "lead" | "patient"; children: ReactNode;
}) {
  const key = userId ? appearanceStorageKey(userId) : null;
  const [preferences, setPreferences] = useState(() => parseAppearancePreferences(cached(key)));
  const [{ save, setWriter }] = useState(createAppearanceWriter);
  useEffect(() => {
    if (!key) return;
    const controller = new AbortController();
    const { signal } = controller;
    let current = parseAppearancePreferences(cached(key));
    let initialized = false;
    const publish = (value: AppearancePreferences | null, personal: boolean) => {
      signal.throwIfAborted();
      current = parseAppearancePreferences(JSON.stringify(value));
      setPreferences(current);
      try { if (personal && value !== null) localStorage.setItem(key, JSON.stringify(current)); } catch { void 0; }
    };
    const load = async () => {
      let value = await apiFetch<AppearancePreferences | null>("/me/appearance", { signal, cache: "no-store" });
      const legacy = cached(key);
      if (value === null && legacy) {
        signal.throwIfAborted();
        value = await apiFetch<AppearancePreferences>("/me/appearance?initialize=true", {
          method: "PUT", body: JSON.stringify(parseAppearancePreferences(legacy)), signal,
        });
      }
      if (value === null && portalMode) {
        publish(await apiFetch<AppearancePreferences>("/me/appearance?portal_default=true", { signal, cache: "no-store" }), false);
      } else {
        publish(value, true);
      }
      initialized = true;
    };
    let queue = load().catch(() => {  });
    setWriter((update) => {
      const write = queue.then(async () => {
        signal.throwIfAborted();
        if (!initialized) await load();
        const next = update(current);
        publish(await apiFetch<AppearancePreferences>("/me/appearance", {
          method: "PUT", signal, body: JSON.stringify(next),
        }), true);
      });
      queue = write.catch(() => {});
      return write;
    });
    const sync = (event: StorageEvent) => {
      if (event.key === key && event.newValue) {
        current = parseAppearancePreferences(event.newValue);
        setPreferences(current);
      }
    };
    window.addEventListener("storage", sync);
    return () => { controller.abort(); setWriter(null); window.removeEventListener("storage", sync); };
  }, [key, portalMode, setWriter]);
  const value = useMemo(() => ({ preferences, save }), [preferences, save]);
  return createElement(Context.Provider, { value }, children);
}

export function useAppearanceTheme() {
  const context = useContext(Context);
  if (!context) throw new Error("AppearanceProvider required");
  const { preferences, save } = context;
  const themes = useMemo(() => [...BUILTIN_THEMES, ...preferences.themes], [preferences.themes]);
  const theme = themes.find((item) => item.id === preferences.selectedId)
    ?? BUILTIN_THEMES.find((item) => item.id === DEFAULT_SELECTED_THEME_ID) ?? DEFAULT_THEME;
  return { theme, themes, preferences, contrast: preferences.contrast ?? "standard", controls: preferences.controls, save };
}
