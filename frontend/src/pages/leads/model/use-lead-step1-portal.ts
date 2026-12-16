import { useCallback, useEffect, useRef, useState } from "react";

import {
  setLeadStep1FillMode,
  type LeadRepresentation,
  type Step1FillMode,
} from "../data/lead-portal-intake-api";
import { useLeadPortalIntake } from "./lead-portal-intake";

export function patientEventChangesLeadData(change: unknown): boolean {
  return change === "personal_data" || change === "representation" || change === "service_preferences";
}

type Step1PortalLocalState = {
  leadId: string | null | undefined;
  modeOverride: Step1FillMode | null;
  modeFailed: boolean;
  patientUpdatedAt: string | null;
};

export function useLeadStep1Portal({
  leadId,
  open,
  onPatientDataChanged,
}: {
  leadId: string | null | undefined;
  open: boolean;
  onPatientDataChanged?: () => void;
}) {
  const [localState, setLocalState] = useState<Step1PortalLocalState>({
    leadId,
    modeOverride: null,
    modeFailed: false,
    patientUpdatedAt: null,
  });
  const modeRequestRef = useRef(0);
  const pendingModeRef = useRef<Step1FillMode | null>(null);
  const onChangedRef = useRef(onPatientDataChanged);
  useEffect(() => {
    onChangedRef.current = onPatientDataChanged;
  }, [onPatientDataChanged]);

  const { intake, reload, setIntake, error } = useLeadPortalIntake(leadId, open && Boolean(leadId), (event) => {
    if (!patientEventChangesLeadData(event.payload?.change)) return;
    const occurredAt = event.occurred_at ?? new Date().toISOString();
    setLocalState((current) => ({
      leadId,
      modeOverride: current.leadId === leadId ? current.modeOverride : null,
      modeFailed: current.leadId === leadId ? current.modeFailed : false,
      patientUpdatedAt: occurredAt,
    }));
    onChangedRef.current?.();
  });

  const applyRepresentation = useCallback(
    (representation: LeadRepresentation | null) => {
      if (!representation) {
        void reload();
        return;
      }
      setIntake((current) => (current && current.lead_id === leadId ? { ...current, representation } : current));
    },
    [leadId, reload, setIntake],
  );

  useEffect(() => {
    modeRequestRef.current += 1;
  }, [leadId]);

  useEffect(() => {
    const pending = pendingModeRef.current;
    if (!leadId || !pending) return;
    pendingModeRef.current = null;
    const request = ++modeRequestRef.current;
    void setLeadStep1FillMode(leadId, pending).then(
      () => {
        if (request === modeRequestRef.current) {
          setIntake((current) => (current && current.lead_id === leadId ? { ...current, fill_mode: pending } : current));
          setLocalState((current) =>
            current.leadId === leadId ? { ...current, modeOverride: null, modeFailed: false } : current,
          );
        }
        return reload();
      },
      () => {
        if (request !== modeRequestRef.current) return;
        setLocalState((current) => ({
          leadId,
          modeOverride: "staff",
          modeFailed: true,
          patientUpdatedAt: current.leadId === leadId ? current.patientUpdatedAt : null,
        }));
        void reload();
      },
    );
  }, [leadId, reload, setIntake]);

  const activeLocal = localState.leadId === leadId ? localState : null;
  const intakeMode = intake && intake.lead_id === leadId ? intake.fill_mode : null;
  const mode: Step1FillMode = activeLocal?.modeOverride ?? intakeMode ?? "staff";
  const modeFailed = activeLocal?.modeFailed ?? false;
  const patientUpdatedAt = activeLocal?.patientUpdatedAt ?? null;

  const setMode = useCallback(
    (next: Step1FillMode) => {
      const previous = mode;
      setLocalState((current) => ({
        leadId,
        modeOverride: next,
        modeFailed: false,
        patientUpdatedAt: current.leadId === leadId ? current.patientUpdatedAt : null,
      }));
      if (!leadId) {
        pendingModeRef.current = next === "patient" ? next : null;
        return;
      }
      const request = ++modeRequestRef.current;
      void setLeadStep1FillMode(leadId, next).then(
        () => {
          if (request === modeRequestRef.current) {
            // The stored choice is known now: without it the switch shows the old one until the re-read.
            setIntake((current) => (current && current.lead_id === leadId ? { ...current, fill_mode: next } : current));
            setLocalState((current) =>
              current.leadId === leadId ? { ...current, modeOverride: null, modeFailed: false } : current,
            );
          }
          return reload();
        },
        () => {
          if (request !== modeRequestRef.current) return;
          setLocalState((current) => ({
            leadId,
            modeOverride: previous,
            modeFailed: true,
            patientUpdatedAt: current.leadId === leadId ? current.patientUpdatedAt : null,
          }));
          void reload();
        },
      );
    },
    [leadId, mode, reload, setIntake],
  );

  const dismissPatientUpdate = useCallback(() => {
    setLocalState((current) =>
      current.leadId === leadId ? { ...current, patientUpdatedAt: null } : current,
    );
  }, [leadId]);

  return {
    mode,
    modeFailed,
    setMode,
    intake,
    error,
    reload,
    applyRepresentation,
    patientUpdatedAt,
    dismissPatientUpdate,
  };
}
