import { useCallback, useEffect, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import { fetchLeadEnhancedCheck } from "../data/lead-enhanced-check-api";
import type { LeadEnhancedCheck } from "./enhanced-check";

export function useLeadEnhancedCheck(leadId: string | null | undefined, version?: unknown) {
  const [state, setState] = useState<{ leadId: string; check: LeadEnhancedCheck | null } | null>(null);
  const requestRef = useRef(0);

  const reload = useCallback(async () => {
    const request = ++requestRef.current;
    if (!leadId) {
      setState(null);
      return null;
    }
    try {
      const next = await fetchLeadEnhancedCheck(leadId);
      if (request === requestRef.current) setState({ leadId, check: next });
      return next;
    } catch {
      return null;
    }
  }, [leadId]);

  useEffect(() => {
    if (!leadId) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadEnhancedCheck(leadId)
      .then((next) => {
        if (active && request === requestRef.current) setState({ leadId, check: next });
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [leadId, version]);

  useRealtimeSubscription(["lead.updated", "lead.portal_updated"], (event) => {
    if (leadId && event.entity_id === leadId) void reload();
  });

  const check = leadId && state?.leadId === leadId ? state.check : null;
  return { check, reload };
}
