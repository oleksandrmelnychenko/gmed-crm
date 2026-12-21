/**
 * Keeps the screen on while a call runs. The browser drops the lock whenever
 * the page is hidden, so it is asked for again when the page is seen again.
 * Without support (or refused, e.g. on a low battery) nothing happens.
 */
export function holdScreenAwake(): () => void {
  if (typeof navigator === "undefined" || typeof document === "undefined" || !navigator.wakeLock) {
    return () => undefined;
  }
  const { wakeLock } = navigator;
  let released = false;
  let asking = false;
  let lock: WakeLockSentinel | null = null;

  const ask = async () => {
    if (released || asking || document.visibilityState !== "visible" || (lock && !lock.released)) return;
    asking = true;
    try {
      const granted = await wakeLock.request("screen");
      if (released) void granted.release().catch(() => undefined);
      else lock = granted;
    } catch {
      /* Refused: the screen follows the device's own setting. */
    } finally {
      asking = false;
    }
  };
  const onVisible = () => void ask();

  document.addEventListener("visibilitychange", onVisible);
  void ask();
  return () => {
    released = true;
    document.removeEventListener("visibilitychange", onVisible);
    void lock?.release().catch(() => undefined);
    lock = null;
  };
}
