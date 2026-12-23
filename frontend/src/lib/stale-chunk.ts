const STALE_CHUNK_RELOAD_KEY = "gmed:stale-chunk-reload";
// A second release on the same day may reload the same page again; a file that
// stays missing must not reload it in a loop.
const RELOAD_AGAIN_AFTER_MS = 2 * 60_000;
const STALE_CHUNK_ERROR_PATTERNS = [
  /Failed to fetch dynamically imported module/i,
  /Importing a module script failed/i,
  /Failed to load module script/i,
  /MIME type.*module script/i,
  /ChunkLoadError/i,
  /Loading chunk/i,
  /Unable to preload CSS/i,
  /text\/html/i,
];

export function isStaleChunkLoadError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error ?? "");
  return STALE_CHUNK_ERROR_PATTERNS.some((pattern) => pattern.test(message));
}

const reloadBlockers = new Set<() => boolean>();

/** Consult the current state at the moment a failed import would reload the tab. */
export function blockStaleChunkReloadWhile(blocked: () => boolean) {
  reloadBlockers.add(blocked);
  return () => { reloadBlockers.delete(blocked); };
}

export function reloadOnceForStaleChunk(error: unknown): boolean {
  if (!isStaleChunkLoadError(error) || typeof window === "undefined") {
    return false;
  }

  for (const blocked of reloadBlockers) {
    if (blocked()) return false;
  }

  const routeKey = `${window.location.pathname}${window.location.search}`;
  try {
    const [at, ...route] = (window.sessionStorage.getItem(STALE_CHUNK_RELOAD_KEY) ?? "").split("|");
    if (route.join("|") === routeKey && Date.now() - Number(at) < RELOAD_AGAIN_AFTER_MS) {
      return false;
    }
    window.sessionStorage.setItem(STALE_CHUNK_RELOAD_KEY, `${Date.now()}|${routeKey}`);
  } catch {
    void 0;
  }

  window.location.reload();
  return true;
}

export function installStaleChunkRecovery() {
  if (typeof window === "undefined") return;
  window.addEventListener("vite:preloadError", (event) => {
    if (reloadOnceForStaleChunk((event as Event & { payload?: unknown }).payload)) {
      event.preventDefault();
    }
  });
  window.addEventListener("unhandledrejection", (event) => {
    if (reloadOnceForStaleChunk(event.reason)) {
      event.preventDefault();
    }
  });
}
