import { useCallback, useEffect, useRef, useState } from "react";

import { ApiRequestError } from "@/lib/api";
import { useRealtimeSubscription } from "@/lib/realtime";

import {
  fetchLeadPayerLink,
  revokeLeadPayerLink,
  sendLeadPayerLink,
  type LeadPayerLinkState,
  type PayerLinkSendInput,
} from "../data/lead-payer-link-api";
import { runWithFinally } from "./async-runner";
import { payerLinkChanged } from "./lead-payer-link";

export type LeadPayerLinkController = {
  data: LeadPayerLinkState | null;
  loading: boolean;
  error: unknown;
  reload: () => Promise<LeadPayerLinkState | null>;
  send: (input: PayerLinkSendInput) => Promise<LeadPayerLinkState | null>;
  revoke: () => Promise<LeadPayerLinkState | null>;
};

type PayerLinkLoadState = {
  leadId: string;
  data: LeadPayerLinkState | null;
  loading: boolean;
  error: unknown;
};

export function useLeadPayerLink(leadId: string | null | undefined, enabled?: boolean): LeadPayerLinkController {
  const isEnabled = enabled ?? true;
  const [state, setState] = useState<PayerLinkLoadState | null>(null);
  const requestRef = useRef(0);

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
          const next = await fetchLeadPayerLink(leadId);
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
    async (action: (id: string) => Promise<LeadPayerLinkState | null>) => {
      if (!leadId) return null;
      const request = ++requestRef.current;
      const next = await runWithFinally(
        () => action(leadId),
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

  const send = useCallback((input: PayerLinkSendInput) => write((id) => sendLeadPayerLink(id, input)), [write]);
  const revoke = useCallback(() => write((id) => revokeLeadPayerLink(id)), [write]);

  useEffect(() => {
    if (!leadId || !isEnabled) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadPayerLink(leadId)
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
  }, [isEnabled, leadId]);

  useRealtimeSubscription(["lead.portal_updated"], (event) => {
    if (!isEnabled || !leadId || event.entity_id !== leadId) return;
    if (payerLinkChanged(event.payload?.change)) void reload();
  });

  const activeState = leadId && isEnabled && state?.leadId === leadId ? state : null;
  const data = activeState?.data ?? null;
  const loading = Boolean(leadId && isEnabled) && (activeState ? activeState.loading : true);
  const error = activeState?.error ?? null;

  return { data, loading, error, reload, send, revoke };
}
