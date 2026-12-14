import { useCallback, useEffect, useRef, useState } from "react";

import { ApiRequestError } from "@/lib/api";
import { useRealtimeSubscription } from "@/lib/realtime";

import {
  fetchLeadPayerPackage,
  prepareLeadPayerPackage,
  sendLeadPayerPackage,
  type LeadPayerPackageState,
  type PayerPackageSendInput,
} from "../data/lead-payer-package-api";
import { payerPackageChanged } from "./lead-payer-package";

export type LeadPayerPackageController = {
  data: LeadPayerPackageState | null;
  loading: boolean;
  error: unknown;
  reload: () => Promise<LeadPayerPackageState | null>;
  prepare: () => Promise<LeadPayerPackageState | null>;
  send: (input: PayerPackageSendInput) => Promise<LeadPayerPackageState | null>;
};

function packageFingerprint(state: LeadPayerPackageState | null): string {
  const pkg = state?.package;
  if (!pkg) return `none:${state?.blocked_reason ?? ""}`;
  return [
    pkg.id,
    pkg.status,
    pkg.outdated_reasons.join(","),
    pkg.request_id ?? "",
    pkg.signed_at ?? "",
    pkg.documents.map((item) => `${item.document_id}:${item.signed_at ?? ""}`).join(","),
  ].join("|");
}

export function useLeadPayerPackage(
  leadId: string | null | undefined,
  enabled = true,
  onChanged?: () => void,
  refreshKey?: string,
): LeadPayerPackageController {
  const [data, setData] = useState<LeadPayerPackageState | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const requestRef = useRef(0);
  const onChangedRef = useRef(onChanged);
  const fingerprintRef = useRef<string | null>(null);
  const refreshKeyRef = useRef(refreshKey);

  useEffect(() => {
    onChangedRef.current = onChanged;
  }, [onChanged]);

  const reload = useCallback(async () => {
    if (!leadId || !enabled) {
      setData(null);
      return null;
    }
    const request = ++requestRef.current;
    setLoading(true);
    try {
      const next = await fetchLeadPayerPackage(leadId);
      if (request === requestRef.current) {
        setData(next);
        setError(null);
      }
      return next;
    } catch (nextError) {
      if (request === requestRef.current) {
        const olderServer = nextError instanceof ApiRequestError && nextError.status === 404;
        if (olderServer) setData(null);
        setError(olderServer ? null : nextError);
      }
      return null;
    } finally {
      if (request === requestRef.current) setLoading(false);
    }
  }, [enabled, leadId]);

  const write = useCallback(
    async (action: (id: string) => Promise<LeadPayerPackageState | null>) => {
      if (!leadId) return null;
      const request = ++requestRef.current;
      let next: LeadPayerPackageState | null;
      try {
        next = await action(leadId);
      } catch (cause) {
        void reload();
        throw cause;
      } finally {
        if (request === requestRef.current) setLoading(false);
      }
      if (!next) return reload();
      if (request === requestRef.current) {
        setData(next);
        setError(null);
      }
      return next;
    },
    [leadId, reload],
  );

  const prepare = useCallback(() => write((id) => prepareLeadPayerPackage(id)), [write]);
  const send = useCallback((input: PayerPackageSendInput) => write((id) => sendLeadPayerPackage(id, input)), [write]);

  useEffect(() => {
    setData(null);
    fingerprintRef.current = null;
    void reload();
  }, [reload]);

  useEffect(() => {
    if (refreshKeyRef.current === refreshKey) return;
    refreshKeyRef.current = refreshKey;
    if (!leadId || !enabled) return;
    void reload();
  }, [enabled, leadId, refreshKey, reload]);

  useEffect(() => {
    if (!leadId || !enabled) return;
    const onFocus = () => void reload();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [enabled, leadId, reload]);

  useRealtimeSubscription(["lead.portal_updated"], (event) => {
    if (!enabled || !leadId || event.entity_id !== leadId) return;
    if (payerPackageChanged(event.payload?.change)) void reload();
  });

  useEffect(() => {
    if (!data) return;
    const next = packageFingerprint(data);
    const previous = fingerprintRef.current;
    fingerprintRef.current = next;
    if (previous !== null && previous !== next) onChangedRef.current?.();
  }, [data]);

  return { data, loading, error, reload, prepare, send };
}
