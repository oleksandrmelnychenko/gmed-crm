import { useEffect, useRef } from "react";

import { useOverlayDirtyReset } from "@/components/ui/dismissal-guard";

/**
 * Rendered inside a sheet or dialog: whenever `version` changes, what the
 * fields show now becomes the unchanged state of the overlay. For an overlay
 * that stays open after a save, so closing it right after «Сохранить» does
 * not ask «Закрыть без сохранения?» for fields the saved form no longer shows
 * (QA F-C1, T7-09).
 */
export function OverlayDirtyBaseline({ version }: { version: unknown }) {
  const reset = useOverlayDirtyReset();
  const resetRef = useRef(reset);
  // A save counter above 0 already resets on mount, as before; another value only on a change.
  const versionRef = useRef(typeof version === "number" ? 0 : version);
  useEffect(() => {
    resetRef.current = reset;
  }, [reset]);
  useEffect(() => {
    if (Object.is(versionRef.current, version)) return;
    versionRef.current = version;
    resetRef.current();
  }, [version]);
  return null;
}
