import { useEffect, useState } from "react";

import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";

import { canReadBasketBillingQueue, type BasketBillingQueue } from "./model";

export function fetchBasketBillingQueue(patientId?: string) {
  const query = patientId ? `?patient_id=${encodeURIComponent(patientId)}` : "";
  return apiFetch<BasketBillingQueue>(`/basket-billing-queue${query}`, { forceFresh: true });
}

export function useBasketBillingQueueCount(reloadToken: number): number {
  const { user } = useAuth();
  const allowed = canReadBasketBillingQueue(user?.role);
  const [count, setCount] = useState(0);
  useEffect(() => {
    if (!allowed) return;
    let active = true;
    fetchBasketBillingQueue()
      .then((data) => {
        if (active) setCount(data.items.length);
      })
      .catch(() => {
        if (active) setCount(0);
      });
    return () => {
      active = false;
    };
  }, [allowed, reloadToken]);
  return allowed ? count : 0;
}
