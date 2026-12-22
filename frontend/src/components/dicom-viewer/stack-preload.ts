import type { DicomRuntime } from "./cornerstone-runtime";

const PARALLEL = 4;

/** The image nearest to `from` that is not loaded yet; those ahead come first. */
export function nextToLoad(from: number, count: number, done: ReadonlySet<number>): number | null {
  for (let distance = 0; distance < count; distance += 1) {
    if (from + distance < count && !done.has(from + distance)) return from + distance;
    // One image back for every two ahead: people mostly read on.
    const back = from - Math.ceil(distance / 2);
    if (back >= 0 && !done.has(back)) return back;
  }
  for (let index = 0; index < count; index += 1) if (!done.has(index)) return index;
  return null;
}

/**
 * Fetches the rest of a series in the background, always nearest to the image on the
 * screen, so that turning pages does not wait for the network. Returns the stop.
 */
export function preloadStack(
  core: DicomRuntime["core"],
  imageIds: readonly string[],
  current: () => number,
  onLoaded: (count: number) => void,
): () => void {
  let stopped = false;
  let loaded = 0;
  const started = new Set<number>();
  const run = async () => {
    while (!stopped) {
      const index = nextToLoad(current(), imageIds.length, started);
      if (index === null) return;
      started.add(index);
      try {
        await core.imageLoader.loadAndCacheImage(imageIds[index], { priority: 0, requestType: core.Enums.RequestType.Prefetch });
      } catch {
        // A broken image is reported once it is on the screen.
      }
      loaded += 1;
      if (!stopped) onLoaded(loaded);
    }
  };
  for (let worker = 0; worker < PARALLEL; worker += 1) void run();
  return () => {
    stopped = true;
  };
}
