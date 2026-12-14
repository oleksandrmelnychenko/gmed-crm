import { useEffect, useState } from "react";
import { apiFetch } from "@/lib/api";
import type { PositionTaxProfile } from "../model/order-model";

export function usePositionTaxProfiles(enabled: boolean): PositionTaxProfile[] {
  const [profiles, setProfiles] = useState<PositionTaxProfile[]>([]);
  useEffect(() => {
    if (!enabled || profiles.length) return;
    let cancelled = false;
    apiFetch<PositionTaxProfile[] | { items?: PositionTaxProfile[] }>("/tax-profiles")
      .then((payload) => {
        if (cancelled) return;
        const items = Array.isArray(payload) ? payload : payload.items ?? [];
        setProfiles(items.filter((profile) => profile.is_active));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [enabled, profiles.length]);
  return profiles;
}
