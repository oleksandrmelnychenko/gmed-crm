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
import { runWithFinally, throwError } from "./async-runner";
import { payerPackageChanged } from "./lead-payer-package";

export type LeadPayerPackageController = {
  data: LeadPayerPackageState | null;
  loading: boolean;
  error: unknown;
  reload: () => Promise<LeadPayerPackageState | null>;
  prepare: () => Promise<LeadPayerPackageState | null>;
  send: (input: PayerPackageSendInput) => Promise<LeadPayerPackageState | null>;
};

type PayerPackageLoadState = {
  leadId: string;
  data: LeadPayerPackageState | null;
  loading: boolean;
  error: unknown;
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
  enabled?: boolean,
  onChanged?: () => void,
  refreshKey?: string,
): LeadPayerPackageController {
  const isEnabled = enabled ?? true;
  const [state, setState] = useState<PayerPackageLoadState | null>(null);
  const requestRef = useRef(0);
  const onChangedRef = useRef(onChanged);
  const fingerprintRef = useRef<{ leadId: string; value: string } | null>(null);

  useEffect(() => {
    onChangedRef.current = onChanged;
  }, [onChanged]);

  const reload = useCallback(async () => {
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
    return runWithFinally(
      async () => {
        try {
          const next = await fetchLeadPayerPackage(leadId);
          if (request === requestRef.current) {
            setState({ leadId, data: next, loading: false, error: null });
          }
          return next;
        } catch (nextError) {
          const caught = nextError;
          if (request === requestRef.current) {
            const olderServer = caught instanceof ApiRequestError && caught.status === 404;
            setState((current) => ({
              leadId,
              data: olderServer ? null : (current?.leadId === leadId ? current.data : null),
              loading: false,
              error: olderServer ? null : caught,
            }));
          }
          return null;
        }
      },
      () => {
        if (request === requestRef.current) {
          setState((current) =>
            current && current.leadId === leadId && current.loading
              ? { ...current, loading: false }
              : current,
          );
        }
      },
    );
  }, [isEnabled, leadId]);

  const write = useCallback(
    async (action: (id: string) => Promise<LeadPayerPackageState | null>) => {
      if (!leadId) return null;
      const request = ++requestRef.current;
      const next = await runWithFinally(
        async () => {
          try {
            return await action(leadId);
          } catch (cause) {
            void reload();
            return throwError(cause);
          }
        },
        () => {
          if (request === requestRef.current) {
            setState((current) =>
              current && current.leadId === leadId && current.loading
                ? { ...current, loading: false }
                : current,
            );
          }
        },
      );
      if (!next) return reload();
      if (request === requestRef.current) {
        setState({ leadId, data: next, loading: false, error: null });
      }
      return next;
    },
    [leadId, reload],
  );

  const prepare = useCallback(() => write((id) => prepareLeadPayerPackage(id)), [write]);
  const send = useCallback((input: PayerPackageSendInput) => write((id) => sendLeadPayerPackage(id, input)), [write]);

  useEffect(() => {
    if (!leadId || !isEnabled) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadPayerPackage(leadId)
      .then((next) => {
        if (active && request === requestRef.current) {
          setState({ leadId, data: next, loading: false, error: null });
        }
      })
      .catch((nextError: unknown) => {
        if (active && request === requestRef.current) {
          const olderServer = nextError instanceof ApiRequestError && nextError.status === 404;
          setState((current) => ({
            leadId,
            data: olderServer ? null : (current?.leadId === leadId ? current.data : null),
            loading: false,
            error: olderServer ? null : nextError,
          }));
        }
      });
    return () => {
      active = false;
    };
  }, [isEnabled, leadId, refreshKey]);

  useEffect(() => {
    if (!leadId || !isEnabled) return;
    const onFocus = () => void reload();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [isEnabled, leadId, reload]);

  useRealtimeSubscription(["lead.portal_updated"], (event) => {
    if (!isEnabled || !leadId || event.entity_id !== leadId) return;
    if (payerPackageChanged(event.payload?.change)) void reload();
  });

  const activeState = leadId && isEnabled && state?.leadId === leadId ? state : null;
  const data = activeState?.data ?? null;
  const loading = Boolean(leadId && isEnabled) && (activeState ? activeState.loading : true);
  const error = activeState?.error ?? null;

  useEffect(() => {
    if (!leadId || !data) return;
    const next = packageFingerprint(data);
    const previous = fingerprintRef.current?.leadId === leadId ? fingerprintRef.current.value : null;
    fingerprintRef.current = { leadId, value: next };
    if (previous !== null && previous !== next) onChangedRef.current?.();
  }, [data, leadId]);

  return { data, loading, error, reload, prepare, send };
}
