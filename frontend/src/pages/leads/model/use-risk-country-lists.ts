import { useEffect, useState } from "react";

import { fetchRiskCountryLists } from "../data/risk-country-lists-api";
import { EMPTY_RISK_COUNTRY_LISTS, type RiskCountryLists } from "./enhanced-check";

export function useRiskCountryLists(enabled = true): RiskCountryLists {
  const [lists, setLists] = useState<RiskCountryLists>(EMPTY_RISK_COUNTRY_LISTS);

  useEffect(() => {
    if (!enabled) return undefined;
    let active = true;
    fetchRiskCountryLists()
      .then((next) => {
        if (active && next) setLists(next);
      })
      .catch(() => {
      });
    return () => {
      active = false;
    };
  }, [enabled]);

  return lists;
}
