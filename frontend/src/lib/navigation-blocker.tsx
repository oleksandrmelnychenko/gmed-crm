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
  signal?: unknown;
  onBeforeProceed?: () => void;
};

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

export function useNavigationBlockerNotifier(): () => void {
  const registry = useContext(InAppNavigationBlockerContext);
  return useCallback(() => {
    registry?.notify();
  }, [registry]);
}
