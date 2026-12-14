import { useCallback, useEffect, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import { fetchLeadIdentificationStatus, setLeadOwnAccountPayment } from "../data/lead-identification-api";
import type { IdentificationSubject, LeadIdentificationStatus } from "./lead-identification";

export function identificationStatusChanged(event: { type: string; payload?: Record<string, unknown> }): boolean {
  if (event.type === "lead.updated") return event.payload?.identification_updated === true;
  if (event.type !== "lead.portal_updated") return false;
  return event.payload?.change === "payer" || event.payload?.change === "representation";
}

export function useLeadIdentificationStatus(
  leadId: string | null | undefined,
  documents?: unknown,
  payerVersion?: string | null,
  representationVersion?: unknown,
) {
  const [status, setStatus] = useState<LeadIdentificationStatus | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [loaded, setLoaded] = useState(false);
  const requestRef = useRef(0);

  const reload = useCallback(async () => {
    if (!leadId) {
      setStatus(null);
      setLoaded(false);
      return;
    }
    const request = ++requestRef.current;
    try {
      const next = await fetchLeadIdentificationStatus(leadId);
      if (request !== requestRef.current) return;
      setStatus(next);
      setError(null);
      setLoaded(true);
    } catch (nextError) {
      if (request !== requestRef.current) return;
      setError(nextError);
      setLoaded(true);
    }
  }, [leadId]);

  const setOwnAccountPayment = useCallback(async (subject: IdentificationSubject, confirmed: boolean) => {
    if (!leadId) return;
    const request = ++requestRef.current;
    const next = await setLeadOwnAccountPayment(leadId, subject, confirmed);
    if (request !== requestRef.current) return;
    setStatus(next);
    setError(null);
  }, [leadId]);

  useEffect(() => {
    setStatus(null);
    setError(null);
    setLoaded(false);
  }, [leadId]);

  useEffect(() => {
    void reload();
  }, [reload, documents, payerVersion, representationVersion]);

  useRealtimeSubscription(["lead.updated", "lead.portal_updated"], (event) => {
    if (!leadId || event.entity_id !== leadId) return;
    if (identificationStatusChanged(event)) void reload();
  });

  return { status, error, loaded, reload, setOwnAccountPayment };
}

export type LeadIdentificationStatusState = ReturnType<typeof useLeadIdentificationStatus>;
