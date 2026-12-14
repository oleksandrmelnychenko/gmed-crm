import { useCallback, useEffect, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import { fetchLeadEnhancedCheck } from "../data/lead-enhanced-check-api";
import type { LeadEnhancedCheck } from "./enhanced-check";

export function useLeadEnhancedCheck(leadId: string | null | undefined, version?: unknown) {
  const [check, setCheck] = useState<LeadEnhancedCheck | null>(null);
  const requestRef = useRef(0);

  const reload = useCallback(async () => {
    const request = ++requestRef.current;
    if (!leadId) {
      setCheck(null);
      return null;
    }
    try {
      const next = await fetchLeadEnhancedCheck(leadId);
      if (request === requestRef.current) setCheck(next);
      return next;
    } catch {
      return null;
    }
  }, [leadId]);

  useEffect(() => {
    setCheck(null);
  }, [leadId]);

  useEffect(() => {
    void reload();
  }, [reload, version]);

  useRealtimeSubscription(["lead.updated", "lead.portal_updated"], (event) => {
    if (leadId && event.entity_id === leadId) void reload();
  });

  return { check, reload };
}
