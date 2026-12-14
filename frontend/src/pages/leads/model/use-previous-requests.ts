import { useEffect, useState } from "react";
import { apiFetch } from "@/lib/api";

export type PreviousRequest = {
  id: string;
  created_at: string;
  concern: string | null;
  specialties: string[];
  order_number: string | null;
  date_from: string | null;
  date_to: string | null;
};

const EMPTY_REQUESTS: PreviousRequest[] = [];

export function usePreviousRequests(patientId: string | null, currentLeadId: string | null) {
  const requestKey = patientId ? `${patientId}:${currentLeadId ?? ""}` : null;
  const [state, setState] = useState<{
    key: string;
    requests: PreviousRequest[];
    loading: boolean;
  } | null>(null);

  useEffect(() => {
    if (!patientId || !requestKey) return;
    let cancelled = false;
    const query = currentLeadId ? `?exclude_lead_id=${encodeURIComponent(currentLeadId)}` : "";
    void apiFetch<PreviousRequest[]>(`/patients/${encodeURIComponent(patientId)}/previous-requests${query}`)
      .then((rows) => {
        if (!cancelled) {
          setState({ key: requestKey, requests: Array.isArray(rows) ? rows : [], loading: false });
        }
      })
      .catch(() => {
        if (!cancelled) {
          setState({ key: requestKey, requests: EMPTY_REQUESTS, loading: false });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [patientId, currentLeadId, requestKey]);

  const active = requestKey && state?.key === requestKey ? state : null;
  return {
    requests: active?.requests ?? EMPTY_REQUESTS,
    loading: Boolean(requestKey) && (active ? active.loading : true),
  };
}
