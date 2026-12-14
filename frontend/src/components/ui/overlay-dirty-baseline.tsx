import { useEffect, useRef } from "react";

import { useOverlayDirtyReset } from "@/components/ui/dismissal-guard";

export function OverlayDirtyBaseline({ version }: { version: unknown }) {
  const reset = useOverlayDirtyReset();
  const resetRef = useRef(reset);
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
