/**
 * Document views that belong to the signed-in session: preview tabs opened by
 * the app, the blob URLs behind them and in-app viewers that outlive a page.
 * A sign-out, an idle sign-out or a change of account in another tab
 * releases them all, so an identity scan does not stay on screen for the next
 * person at the browser.
 */
const windows = new Set<Window>();
const objectUrls = new Set<string>();
const cleanups = new Set<() => void>();

function isClosed(win: Window) {
  try {
    return win.closed;
  } catch {
    return true;
  }
}

/** A tab opened by the app for a document; closed when the session ends. */
export function trackSessionWindow(win: Window | null | undefined) {
  if (!win) return;
  for (const known of windows) {
    if (isClosed(known)) windows.delete(known);
  }
  windows.add(win);
}

/** A blob URL with session data; revoked when the session ends. */
export function trackSessionObjectUrl(url: string) {
  objectUrls.add(url);
}

/** The URL was revoked by its owner. */
export function untrackSessionObjectUrl(url: string) {
  objectUrls.delete(url);
}

/** Runs `cleanup` at every session end until the returned function is called. */
export function onSessionEnd(cleanup: () => void): () => void {
  cleanups.add(cleanup);
  return () => {
    cleanups.delete(cleanup);
  };
}

/** Closes the tracked tabs, revokes the tracked URLs and runs the cleanups. */
export function releaseSessionResources() {
  for (const win of windows) {
    try {
      if (!win.closed) win.close();
    } catch {
      /* A handle of a tab that is already gone. */
    }
  }
  windows.clear();
  for (const url of objectUrls) {
    try {
      URL.revokeObjectURL(url);
    } catch {
      /* Already revoked. */
    }
  }
  objectUrls.clear();
  for (const cleanup of [...cleanups]) {
    try {
      cleanup();
    } catch {
      /* One failing cleanup must not keep the others from running. */
    }
  }
}
