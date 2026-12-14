import { useCallback, useEffect, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import { fetchLeadIdentificationStatus, setLeadOwnAccountPayment } from "../data/lead-identification-api";
import type { IdentificationSubject, LeadIdentificationStatus } from "./lead-identification";

export function identificationStatusChanged(event: { type: string; payload?: Record<string, unknown> }): boolean {
  if (event.type === "lead.updated") return event.payload?.identification_updated === true;
  if (event.type !== "lead.portal_updated") return false;
  return event.payload?.change === "payer" || event.payload?.change === "representation";
}

type IdentificationLoadState = {
  leadId: string;
  status: LeadIdentificationStatus | null;
  error: unknown;
  loaded: boolean;
};

export function useLeadIdentificationStatus(
  leadId: string | null | undefined,
  documents?: unknown,
  payerVersion?: string | null,
  representationVersion?: unknown,
) {
  const [state, setState] = useState<IdentificationLoadState | null>(null);
  const requestRef = useRef(0);

  const reload = useCallback(async () => {
    if (!leadId) {
      setState(null);
      return;
    }
    const request = ++requestRef.current;
    try {
      const next = await fetchLeadIdentificationStatus(leadId);
      if (request !== requestRef.current) return;
      setState({ leadId, status: next, error: null, loaded: true });
    } catch (nextError) {
      const caught = nextError;
      if (request !== requestRef.current) return;
      setState((current) => ({
        leadId,
        status: current?.leadId === leadId ? current.status : null,
        error: caught,
        loaded: true,
      }));
    }
  }, [leadId]);

  const setOwnAccountPayment = useCallback(async (subject: IdentificationSubject, confirmed: boolean) => {
    if (!leadId) return;
    const request = ++requestRef.current;
    const next = await setLeadOwnAccountPayment(leadId, subject, confirmed);
    if (request !== requestRef.current) return;
    setState({ leadId, status: next, error: null, loaded: true });
  }, [leadId]);

  useEffect(() => {
    if (!leadId) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadIdentificationStatus(leadId)
      .then((next) => {
        if (active && request === requestRef.current) {
          setState({ leadId, status: next, error: null, loaded: true });
        }
      })
      .catch((nextError: unknown) => {
        if (active && request === requestRef.current) {
          setState((current) => ({
            leadId,
            status: current?.leadId === leadId ? current.status : null,
            error: nextError,
            loaded: true,
          }));
        }
      });
    return () => {
      active = false;
    };
  }, [leadId, documents, payerVersion, representationVersion]);

  useRealtimeSubscription(["lead.updated", "lead.portal_updated"], (event) => {
    if (!leadId || event.entity_id !== leadId) return;
    if (identificationStatusChanged(event)) void reload();
  });

  const activeState = leadId && state?.leadId === leadId ? state : null;
  const status = activeState?.status ?? null;
  const error = activeState?.error ?? null;
  const loaded = activeState?.loaded ?? false;

  return { status, error, loaded, reload, setOwnAccountPayment };
}

export type LeadIdentificationStatusState = ReturnType<typeof useLeadIdentificationStatus>;
