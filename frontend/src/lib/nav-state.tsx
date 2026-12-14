import { createContext, use, useCallback, useEffect, useRef, useState, type ReactNode } from "react";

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
  const collapsedRef = useRef(collapsed);

  useEffect(() => {
    const mediaQuery = window.matchMedia?.(COMPACT_NAV_QUERY);
    if (!mediaQuery) return;

    const syncViewportState = () => {
      const compact = mediaQuery.matches;
      const nextCollapsed = compact ? true : readDesktopCollapsedPreference();
      collapsedRef.current = nextCollapsed;
      setCompactViewport(compact);
      setCollapsed(nextCollapsed);
    };
    syncViewportState();
    mediaQuery.addEventListener("change", syncViewportState);
    return () => mediaQuery.removeEventListener("change", syncViewportState);
  }, []);

  const toggle = useCallback(() => {
    const next = !collapsedRef.current;
    collapsedRef.current = next;
    setCollapsed(next);
    if (!matchesCompactViewport()) {
      try {
        localStorage.setItem("gmed_nav_collapsed", String(next));
      } catch {
        void 0;
      }
    }
  }, []);

  const close = useCallback(() => {
    collapsedRef.current = true;
    setCollapsed(true);
  }, []);

  return (
    <NavStateContext.Provider value={{ collapsed, compactViewport, toggle, close }}>
      {children}
    </NavStateContext.Provider>
  );
}
