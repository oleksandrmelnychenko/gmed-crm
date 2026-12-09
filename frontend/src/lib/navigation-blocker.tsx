import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { UNSAFE_DataRouterContext, useBlocker } from "react-router-dom";

import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { useLang } from "@/lib/i18n";

/**
 * Auth-enforcement and sign-out destinations that must never be trapped by a
 * stale unsaved-changes guard (explicit logout, 401 session expiration, idle
 * logout, forced password change or 2FA enrolment).
 */
const AUTH_BYPASS_PATHS = new Set([
  "/login",
  "/account/password-required",
  "/account/two-factor-required",
]);

export function isAuthBypassPath(pathname: string): boolean {
  return AUTH_BYPASS_PATHS.has(pathname);
}

export type NavigationLocationLike = {
  pathname: string;
  search: string;
};

/**
 * Pure decision rule for in-app navigation blocking:
 * - ignores clean state;
 * - never traps forced auth/logout redirects;
 * - ignores no-op same-URL navigations (including hash-only changes).
 */
export function shouldBlockInAppNavigation({
  currentLocation,
  nextLocation,
  hasUnsavedChanges,
}: {
  currentLocation: NavigationLocationLike;
  nextLocation: NavigationLocationLike;
  hasUnsavedChanges: boolean;
}): boolean {
  if (!hasUnsavedChanges) return false;
  if (isAuthBypassPath(nextLocation.pathname)) return false;
  return (
    currentLocation.pathname + currentLocation.search
    !== nextLocation.pathname + nextLocation.search
  );
}

type BlockerEntry = {
  isDirty: () => boolean;
  onBeforeProceed?: () => void;
};

export type InAppNavigationBlockerRegistry = {
  register: (entry: BlockerEntry) => () => void;
  hasDirty: () => boolean;
  runBeforeProceed: () => void;
  notify: () => void;
  subscribe: (listener: () => void) => () => void;
};

/**
 * Coordinates every active unsaved-changes guard under one React Router
 * `useBlocker` instance so simultaneous dirty overlays/forms never stack
 * multiple confirmation dialogs.
 */
export function createInAppNavigationBlockerRegistry(): InAppNavigationBlockerRegistry {
  const entries = new Set<BlockerEntry>();
  const listeners = new Set<() => void>();

  const notify = () => {
    listeners.forEach((listener) => listener());
  };

  const hasDirty = () => {
    for (const entry of entries) {
      if (entry.isDirty()) return true;
    }
    return false;
  };

  const runBeforeProceed = () => {
    for (const entry of entries) {
      if (entry.isDirty()) entry.onBeforeProceed?.();
    }
  };

  const register = (entry: BlockerEntry) => {
    entries.add(entry);
    notify();
    return () => {
      entries.delete(entry);
      notify();
    };
  };

  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  };

  return { register, hasDirty, runBeforeProceed, notify, subscribe };
}

const InAppNavigationBlockerContext = createContext<InAppNavigationBlockerRegistry | null>(null);

const NAVIGATION_BLOCKER_COPY = {
  de: {
    title: "Seite ohne Speichern verlassen?",
    message: "Nicht gespeicherte Änderungen gehen verloren, wenn Sie diese Seite verlassen.",
    confirm: "Seite verlassen",
  },
  ru: {
    title: "Покинуть страницу без сохранения?",
    message: "Несохранённые изменения будут потеряны, если перейти на другую страницу.",
    confirm: "Покинуть страницу",
  },
} as const;

function DataRouterBlockerBridge({ registry }: { registry: InAppNavigationBlockerRegistry }) {
  const { lang, t } = useLang();
  const hasDirty = useSyncExternalStore(registry.subscribe, registry.hasDirty, () => false);
  const blocker = useBlocker(
    useCallback(
      ({ currentLocation, nextLocation }) =>
        shouldBlockInAppNavigation({
          currentLocation,
          nextLocation,
          hasUnsavedChanges: registry.hasDirty(),
        }),
      [registry],
    ),
  );

  // If a form/overlay saved and closed in the same synchronous tick as a post-save
  // navigation (e.g. `setCreateOpen(false); showInvoice(...)`), proceed automatically
  // once React commits the clean state instead of showing a false prompt.
  useEffect(() => {
    if (blocker.state === "blocked" && !hasDirty) {
      blocker.proceed();
    }
  }, [blocker, hasDirty]);

  const handleCancel = useCallback(() => {
    if (blocker.state === "blocked") blocker.reset();
  }, [blocker]);

  const handleConfirm = useCallback(() => {
    if (blocker.state !== "blocked") return;
    registry.runBeforeProceed();
    blocker.proceed();
  }, [blocker, registry]);

  const copy = NAVIGATION_BLOCKER_COPY[lang === "de" ? "de" : "ru"];

  return (
    <DirtyDismissConfirmDialog
      open={blocker.state === "blocked" && hasDirty}
      title={copy.title}
      message={copy.message}
      cancelLabel={t.common_cancel}
      confirmLabel={copy.confirm}
      onCancel={handleCancel}
      onConfirm={handleConfirm}
    />
  );
}

/**
 * Mounts a single React Router v7 Data Router navigation blocker for the subtree.
 * Gracefully no-ops when rendered outside a Data Router (e.g. `<MemoryRouter>` in unit tests).
 */
export function InAppNavigationBlockerProvider({ children }: { children: ReactNode }) {
  const [registry] = useState(createInAppNavigationBlockerRegistry);
  const inDataRouter = Boolean(useContext(UNSAFE_DataRouterContext));

  return (
    <InAppNavigationBlockerContext.Provider value={registry}>
      {children}
      {inDataRouter ? <DataRouterBlockerBridge registry={registry} /> : null}
    </InAppNavigationBlockerContext.Provider>
  );
}

export type InAppNavigationBlockerOptions = {
  /** Optional reactive value that notifies the blocker host when ref-backed dirty state changes. */
  signal?: unknown;
  /** Optional cleanup run right before a user-confirmed navigation proceeds. */
  onBeforeProceed?: () => void;
};

/**
 * Registers an unsaved-changes guard with the app's Data Router navigation blocker.
 * Safe to call anywhere — gracefully no-ops when no Data Router / provider is mounted.
 */
export function useInAppNavigationBlocker(
  when: boolean | (() => boolean),
  options?: InAppNavigationBlockerOptions,
) {
  const registry = useContext(InAppNavigationBlockerContext);
  const entryRef = useRef<BlockerEntry | null>(null);
  const signal = options?.signal;
  const onBeforeProceed = options?.onBeforeProceed;

  useEffect(() => {
    if (!registry) return;
    const entry: BlockerEntry = {
      isDirty: () => false,
    };
    entryRef.current = entry;
    const unregister = registry.register(entry);
    return () => {
      entryRef.current = null;
      unregister();
    };
  }, [registry]);

  useEffect(() => {
    if (!registry || !entryRef.current) return;
    entryRef.current.isDirty = typeof when === "function" ? when : () => when;
    entryRef.current.onBeforeProceed = onBeforeProceed;
    registry.notify();
  }, [registry, when, signal, onBeforeProceed]);
}

/** Returns a stable callback to re-evaluate ref-backed dirty guards after async saves settle. */
export function useNavigationBlockerNotifier(): () => void {
  const registry = useContext(InAppNavigationBlockerContext);
  return useCallback(() => {
    registry?.notify();
  }, [registry]);
}
