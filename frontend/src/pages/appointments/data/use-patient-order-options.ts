import { useEffect, useState } from "react";

import { apiFetch } from "@/lib/api";

export type PatientOrderOption = {
  id: string;
  order_number: string;
  phase: string;
  status: string;
  date_from?: string | null;
  date_to?: string | null;
};

type PatientOrderOptionsState = {
  patientId: string;
  orders: PatientOrderOption[];
};

const NO_ORDERS: PatientOrderOption[] = [];

export function usePatientOrderOptionsState(patientId: string) {
  const [state, setState] = useState<PatientOrderOptionsState>({
    patientId: "",
    orders: NO_ORDERS,
  });

  useEffect(() => {
    if (!patientId) return;
    let cancelled = false;
    void apiFetch<PatientOrderOption[]>(`/patients/${patientId}/orders`)
      .then((rows) => {
        if (cancelled) return;
        setState({
          patientId,
          orders: (Array.isArray(rows) ? rows : []).filter(
            (order) => order.status !== "cancelled",
          ),
        });
      })
      .catch(() => {
        if (!cancelled) setState({ patientId, orders: NO_ORDERS });
      });
    return () => {
      cancelled = true;
    };
  }, [patientId]);

  if (!patientId) return { orders: NO_ORDERS, loaded: true };
  const loaded = state.patientId === patientId;
  return { orders: loaded ? state.orders : NO_ORDERS, loaded };
}

export function usePatientOrderOptions(patientId: string) {
  return usePatientOrderOptionsState(patientId).orders;
}

export function defaultOrderIdFor(orders: PatientOrderOption[]) {
  const open = orders.filter((order) => order.status === "active");
  return open.length === 1 ? open[0].id : "";
}

export function reconcileCreateOrderId(
  orderId: string,
  orders: PatientOrderOption[],
  loaded: boolean,
) {
  if (!loaded) return orderId;
  if (orderId && orders.some((order) => order.id === orderId)) return orderId;
  return defaultOrderIdFor(orders);
}
