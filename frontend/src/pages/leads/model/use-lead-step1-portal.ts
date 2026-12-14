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

export function useLeadStep1Portal({
  leadId,
  open,
  onPatientDataChanged,
}: {
  leadId: string | null | undefined;
  open: boolean;
  onPatientDataChanged?: () => void;
}) {
  const [mode, setModeState] = useState<Step1FillMode>("staff");
  const [modeFailed, setModeFailed] = useState(false);
  const modeRequestRef = useRef(0);
  const [patientUpdatedAt, setPatientUpdatedAt] = useState<string | null>(null);
  const pendingModeRef = useRef<Step1FillMode | null>(null);
  const onChangedRef = useRef(onPatientDataChanged);
  useEffect(() => {
    onChangedRef.current = onPatientDataChanged;
  }, [onPatientDataChanged]);

  const { intake, reload, setIntake, error } = useLeadPortalIntake(leadId, open && Boolean(leadId), (event) => {
    if (!patientEventChangesLeadData(event.payload?.change)) return;
    setPatientUpdatedAt(event.occurred_at ?? new Date().toISOString());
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
    setPatientUpdatedAt(null);
    setModeFailed(false);
    modeRequestRef.current += 1;
    if (!pendingModeRef.current) setModeState("staff");
  }, [leadId]);

  useEffect(() => {
    if (intake && intake.lead_id === leadId && !pendingModeRef.current) setModeState(intake.fill_mode);
  }, [intake, leadId]);

  useEffect(() => {
    const pending = pendingModeRef.current;
    if (!leadId || !pending) return;
    pendingModeRef.current = null;
    const request = ++modeRequestRef.current;
    void setLeadStep1FillMode(leadId, pending).then(
      () => reload(),
      () => {
        if (request !== modeRequestRef.current) return;
        setModeState("staff");
        setModeFailed(true);
        void reload();
      },
    );
  }, [leadId, reload]);

  const setMode = useCallback(
    (next: Step1FillMode) => {
      const previous = mode;
      setModeState(next);
      setModeFailed(false);
      if (!leadId) {
        pendingModeRef.current = next === "patient" ? next : null;
        return;
      }
      const request = ++modeRequestRef.current;
      void setLeadStep1FillMode(leadId, next).then(
        () => reload(),
        () => {
          if (request !== modeRequestRef.current) return;
          setModeState(previous);
          setModeFailed(true);
          void reload();
        },
      );
    },
    [leadId, mode, reload],
  );

  return {
    mode,
    modeFailed,
    setMode,
    intake,
    error,
    reload,
    applyRepresentation,
    patientUpdatedAt,
    dismissPatientUpdate: useCallback(() => setPatientUpdatedAt(null), []),
  };
}
