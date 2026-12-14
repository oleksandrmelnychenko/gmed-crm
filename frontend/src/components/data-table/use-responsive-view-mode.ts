import { useCallback, useSyncExternalStore } from "react";

import type { ViewMode } from "./types";
import { getMediaQueryMatches, subscribeMediaQuery } from "./use-mobile-card-view";

const DEFAULT_SPLIT_BREAKPOINT = 1280;

function getServerViewModeSnapshot(): ViewMode {
  return "overlay";
}

export function useResponsiveViewMode(breakpoint: number = DEFAULT_SPLIT_BREAKPOINT): ViewMode {
  const query = `(min-width: ${breakpoint}px)`;
  const subscribe = useCallback(
    (onChange: () => void) => subscribeMediaQuery(query, onChange),
    [query],
  );
  const getSnapshot = useCallback<() => ViewMode>(
    () => (getMediaQueryMatches(query) ? "split" : "overlay"),
    [query],
  );

  return useSyncExternalStore(subscribe, getSnapshot, getServerViewModeSnapshot);
}
