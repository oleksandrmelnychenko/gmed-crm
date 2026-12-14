import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import { fetchLeadPayerDeclaration, saveLeadPayerDeclaration } from "../data/lead-payer-api";
import { runWithErrorHandling } from "./async-runner";
import {
  payerDeclarationPayload,
  type PayerDeclarationForm,
  type PayerDeclarationResponse,
} from "./lead-payer";

export function payerDeclarationChanged(change: unknown): boolean {
  return change === "payer" || change === "billing" || change === "enhanced_details";
}

type PayerDeclarationState = {
  leadId: string;
  data: PayerDeclarationResponse | null;
  loading: boolean;
  error: unknown;
};

export function useLeadPayerDeclaration(leadId: string | null | undefined, enabled?: boolean) {
  const isEnabled = enabled ?? true;
  const [state, setState] = useState<PayerDeclarationState | null>(null);
  const requestRef = useRef(0);
  const activeLeadIdRef = useRef(leadId);
  useLayoutEffect(() => {
    activeLeadIdRef.current = leadId;
  }, [leadId]);

  const reload = useCallback(async () => {
    if (activeLeadIdRef.current !== leadId) return null;
    if (!leadId || !isEnabled) {
      setState(null);
      return null;
    }
    const request = ++requestRef.current;
    setState((current) =>
      current && current.leadId === leadId
        ? { ...current, loading: true }
        : { leadId, data: null, loading: true, error: null },
    );
    return runWithErrorHandling(
      async () => {
        const next = await fetchLeadPayerDeclaration(leadId);
        if (request === requestRef.current && activeLeadIdRef.current === leadId) {
          setState({ leadId, data: next, loading: false, error: null });
        }
        return next;
      },
      (nextError) => {
        if (request === requestRef.current && activeLeadIdRef.current === leadId) {
          setState((current) => ({
            leadId,
            data: current?.leadId === leadId ? current.data : null,
            loading: false,
            error: nextError,
          }));
        }
        return null;
      },
      () => {
        if (request === requestRef.current && activeLeadIdRef.current === leadId) {
          setState((current) =>
            current && current.leadId === leadId && current.loading
              ? { ...current, loading: false }
              : current,
          );
        }
      },
    );
  }, [isEnabled, leadId]);

  const save = useCallback(async (form: PayerDeclarationForm) => {
    if (!leadId) return null;
    const request = activeLeadIdRef.current === leadId ? ++requestRef.current : null;
    const next = await saveLeadPayerDeclaration(leadId, payerDeclarationPayload(form));
    if (request !== null && request === requestRef.current && activeLeadIdRef.current === leadId) {
      setState({ leadId, data: next, loading: false, error: null });
    }
    return next;
  }, [leadId]);

  useEffect(() => {
    if (!leadId || !isEnabled) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadPayerDeclaration(leadId)
      .then((next) => {
        if (active && request === requestRef.current && activeLeadIdRef.current === leadId) {
          setState({ leadId, data: next, loading: false, error: null });
        }
      })
      .catch((nextError: unknown) => {
        if (active && request === requestRef.current && activeLeadIdRef.current === leadId) {
          setState((current) => ({
            leadId,
            data: current?.leadId === leadId ? current.data : null,
            loading: false,
            error: nextError,
          }));
        }
      });
    return () => {
      active = false;
    };
  }, [isEnabled, leadId]);

  useRealtimeSubscription(["lead.portal_updated"], (event) => {
    if (!isEnabled || !leadId || event.entity_id !== leadId) return;
    if (payerDeclarationChanged(event.payload?.change)) void reload();
  });

  const activeState = leadId && isEnabled && state?.leadId === leadId ? state : null;
  const data = activeState?.data ?? null;
  const loading = Boolean(leadId && isEnabled) && (activeState ? activeState.loading : true);
  const error = activeState?.error ?? null;

  return { data, loading, error, reload, save };
}
