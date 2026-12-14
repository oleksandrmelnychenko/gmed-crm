import { useEffect, useState } from "react";

import { useAuth } from "@/lib/auth";
import { fetchConciergeBillingQueue } from "../../concierge-billing/api";
import { canReadConciergeBillingQueue } from "../../concierge-billing/model";

export function useConciergeQueueBadgeCount(reloadToken: number): number {
  const { user } = useAuth();
  const allowed = canReadConciergeBillingQueue(user?.role);
  const [count, setCount] = useState(0);

  useEffect(() => {
    if (!allowed) return;
    let active = true;
    fetchConciergeBillingQueue()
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
