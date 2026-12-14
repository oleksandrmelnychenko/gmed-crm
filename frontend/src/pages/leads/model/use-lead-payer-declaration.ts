import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import { fetchLeadPayerDeclaration, saveLeadPayerDeclaration } from "../data/lead-payer-api";
import {
  payerDeclarationPayload,
  type PayerDeclarationForm,
  type PayerDeclarationResponse,
} from "./lead-payer";

export function payerDeclarationChanged(change: unknown): boolean {
  return change === "payer" || change === "billing" || change === "enhanced_details";
}

export function useLeadPayerDeclaration(leadId: string | null | undefined, enabled = true) {
  const [data, setData] = useState<PayerDeclarationResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const requestRef = useRef(0);
  const activeLeadIdRef = useRef(leadId);
  useLayoutEffect(() => {
    activeLeadIdRef.current = leadId;
  }, [leadId]);

  const reload = useCallback(async () => {
    if (activeLeadIdRef.current !== leadId) return null;
    if (!leadId || !enabled) {
      setData(null);
      return null;
    }
    const request = ++requestRef.current;
    setLoading(true);
    try {
      const next = await fetchLeadPayerDeclaration(leadId);
      if (request === requestRef.current && activeLeadIdRef.current === leadId) {
        setData(next);
        setError(null);
      }
      return next;
    } catch (nextError) {
      if (request === requestRef.current && activeLeadIdRef.current === leadId) setError(nextError);
      return null;
    } finally {
      if (request === requestRef.current && activeLeadIdRef.current === leadId) setLoading(false);
    }
  }, [enabled, leadId]);

  const save = useCallback(async (form: PayerDeclarationForm) => {
    if (!leadId) return null;
    const request = activeLeadIdRef.current === leadId ? ++requestRef.current : null;
    const next = await saveLeadPayerDeclaration(leadId, payerDeclarationPayload(form));
    if (request !== null && request === requestRef.current && activeLeadIdRef.current === leadId) {
      setData(next);
      setError(null);
    }
    return next;
  }, [leadId]);

  useEffect(() => {
    setData(null);
    void reload();
  }, [reload]);

  useRealtimeSubscription(["lead.portal_updated"], (event) => {
    if (!enabled || !leadId || event.entity_id !== leadId) return;
    if (payerDeclarationChanged(event.payload?.change)) void reload();
  });

  return { data, loading, error, reload, save };
}
