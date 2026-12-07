import { createContext, use, useCallback, useEffect, useState, type ReactNode } from "react";

interface NavStateValue {
  collapsed: boolean;
  compactViewport: boolean;
  toggle: () => void;
  close: () => void;
}

const NavStateContext = createContext<NavStateValue | null>(null);

const COMPACT_NAV_QUERY = "(max-width: 1023px)";

function matchesCompactViewport() {
  if (typeof window === "undefined") return false;
  return Boolean(window.matchMedia?.(COMPACT_NAV_QUERY).matches);
}

function readDesktopCollapsedPreference() {
  if (typeof window === "undefined") return false;
  try {
    return localStorage.getItem("gmed_nav_collapsed") === "true";
  } catch {
    return false;
  }
}

function readInitialCollapsedState() {
  if (matchesCompactViewport()) return true;
  return readDesktopCollapsedPreference();
}

export function useNavState() {
  const ctx = use(NavStateContext);
  if (!ctx) throw new Error("useNavState must be inside NavStateProvider");
  return ctx;
}

export function NavStateProvider({ children }: { children: ReactNode }) {
  const [compactViewport, setCompactViewport] = useState(matchesCompactViewport);
  const [collapsed, setCollapsed] = useState(readInitialCollapsedState);

  useEffect(() => {
    const mediaQuery = window.matchMedia?.(COMPACT_NAV_QUERY);
    if (!mediaQuery) return;

    const syncViewportState = () => {
      const compact = mediaQuery.matches;
      setCompactViewport(compact);
      setCollapsed(compact ? true : readDesktopCollapsedPreference());
    };
    syncViewportState();
    mediaQuery.addEventListener("change", syncViewportState);
    return () => mediaQuery.removeEventListener("change", syncViewportState);
  }, []);

  const toggle = useCallback(() => {
    setCollapsed((current) => {
      const next = !current;
      // Only persist the desktop sidebar rail state; opening/closing the mobile
      // slide-over drawer must not overwrite the desktop preference.
      if (!matchesCompactViewport()) {
        try {
          localStorage.setItem("gmed_nav_collapsed", String(next));
        } catch {
          // Ignore private-mode storage restrictions.
        }
      }
      return next;
    });
  }, []);

  const close = useCallback(() => {
    setCollapsed(true);
  }, []);

  return (
    <NavStateContext.Provider value={{ collapsed, compactViewport, toggle, close }}>
      {children}
    </NavStateContext.Provider>
  );
}
