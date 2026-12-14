import { useState } from "react";
import { hasFormChanges } from "@/lib/form-changes";

export function useOpenedFormDirty<T>(open: boolean, draft: T) {
  const [snapshot, setSnapshot] = useState({ open, initial: draft });
  if (snapshot.open !== open) {
    setSnapshot({ open, initial: draft });
    return false;
  }
  return open && hasFormChanges(draft, snapshot.initial);
}
