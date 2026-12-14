import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useRealtimeSubscription } from "@/lib/realtime";

import {
  confirmLeadRiskDecision,
  fetchLeadRiskAssessment,
  postLeadRiskDecision,
  restartLeadRiskAssessment,
  acknowledgeUncountedParent,
  withdrawLeadRiskDecision,
} from "../data/lead-risk-api";
import type { LeadRiskAssessment, RiskDecisionKind } from "./lead-risk-assessment";

export type LeadRiskController = {
  decide: (input: { decision: RiskDecisionKind; reason: string; blocks?: string[] }) => Promise<void>;
  confirm: (decisionId: string, reason: string) => Promise<void>;
  withdraw: (decisionId: string, reason: string) => Promise<void>;
  restart: () => Promise<void>;
  acknowledgeParent: (representativeId: string) => Promise<void>;
  reload: () => Promise<LeadRiskAssessment | null>;
};

type RiskLoadState = {
  leadId: string;
  assessment: LeadRiskAssessment | null;
  loaded: boolean;
  error: unknown;
};

export function useLeadRiskAssessment(leadId: string | null | undefined, version?: unknown) {
  const [state, setState] = useState<RiskLoadState | null>(null);
  const requestRef = useRef(0);

  const reload = useCallback(async () => {
    const request = ++requestRef.current;
    if (!leadId) {
      setState(null);
      return null;
    }
    try {
      const next = await fetchLeadRiskAssessment(leadId);
      if (request === requestRef.current) {
        setState({ leadId, assessment: next, error: null, loaded: true });
      }
      return next;
    } catch (cause) {
      const caught = cause;
      if (request === requestRef.current) {
        setState((current) => ({
          leadId,
          assessment: current?.leadId === leadId ? current.assessment : null,
          error: caught,
          loaded: true,
        }));
      }
      return null;
    }
  }, [leadId]);

  useEffect(() => {
    if (!leadId) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadRiskAssessment(leadId)
      .then((next) => {
        if (active && request === requestRef.current) {
          setState({ leadId, assessment: next, error: null, loaded: true });
        }
      })
      .catch((cause: unknown) => {
        if (active && request === requestRef.current) {
          setState((current) => ({
            leadId,
            assessment: current?.leadId === leadId ? current.assessment : null,
            error: cause,
            loaded: true,
          }));
        }
      });
    return () => {
      active = false;
    };
  }, [leadId, version]);

  useRealtimeSubscription(["lead.updated", "lead.portal_updated"], (event) => {
    if (leadId && event.entity_id === leadId) void reload();
  });

  const controller = useMemo<LeadRiskController>(
    () => ({
      reload,
      decide: async (input) => {
        if (!leadId) return;
        await postLeadRiskDecision(leadId, input);
        await reload();
      },
      confirm: async (decisionId, reason) => {
        if (!leadId) return;
        await confirmLeadRiskDecision(leadId, decisionId, reason);
        await reload();
      },
      withdraw: async (decisionId, reason) => {
        if (!leadId) return;
        await withdrawLeadRiskDecision(leadId, decisionId, reason);
        await reload();
      },
      restart: async () => {
        if (!leadId) return;
        await restartLeadRiskAssessment(leadId);
        await reload();
      },
      acknowledgeParent: async (representativeId) => {
        if (!leadId) return;
        await acknowledgeUncountedParent(leadId, representativeId);
        await reload();
      },
    }),
    [leadId, reload],
  );

  const activeState = leadId && state?.leadId === leadId ? state : null;
  const assessment = activeState?.assessment ?? null;
  const loaded = activeState?.loaded ?? false;
  const error = activeState?.error ?? null;

  return { assessment, loaded, error, controller };
}
