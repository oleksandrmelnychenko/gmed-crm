import { useEffect, useRef, useState } from "react";
import { apiFetch } from "@/lib/api";
import type { PositionTaxProfile } from "../model/order-model";

const TAX_PROFILES_CACHE_TTL_MS = 60_000;

export function usePositionTaxProfiles(enabled: boolean): PositionTaxProfile[] {
  const [profiles, setProfiles] = useState<PositionTaxProfile[]>([]);
  const loadedRef = useRef(false);
  useEffect(() => {
    if (!enabled || loadedRef.current) return;
    const controller = new AbortController();
    apiFetch<PositionTaxProfile[] | { items?: PositionTaxProfile[] }>("/tax-profiles", {
      cacheTtlMs: TAX_PROFILES_CACHE_TTL_MS,
      signal: controller.signal,
    })
      .then((payload) => {
        if (controller.signal.aborted) return;
        loadedRef.current = true;
        const items = Array.isArray(payload) ? payload : payload.items ?? [];
        setProfiles(items.filter((profile) => profile.is_active));
      })
      .catch(() => undefined);
    return () => {
      controller.abort();
    };
  }, [enabled]);
  return profiles;
}
