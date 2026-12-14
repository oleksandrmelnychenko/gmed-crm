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

export function trackSessionWindow(win: Window | null | undefined) {
  if (!win) return;
  for (const known of windows) {
    if (isClosed(known)) windows.delete(known);
  }
  windows.add(win);
}

export function trackSessionObjectUrl(url: string) {
  objectUrls.add(url);
}

export function untrackSessionObjectUrl(url: string) {
  objectUrls.delete(url);
}

export function onSessionEnd(cleanup: () => void): () => void {
  cleanups.add(cleanup);
  return () => {
    cleanups.delete(cleanup);
  };
}

export function releaseSessionResources() {
  for (const win of windows) {
    try {
      if (!win.closed) win.close();
    } catch {
      void 0;
    }
  }
  windows.clear();
  for (const url of objectUrls) {
    try {
      URL.revokeObjectURL(url);
    } catch {
      void 0;
    }
  }
  objectUrls.clear();
  for (const cleanup of [...cleanups]) {
    try {
      cleanup();
    } catch {
      void 0;
    }
  }
}
