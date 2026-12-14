import { useCallback, useEffect, useState } from "react";

import { acknowledgeUncountedParent, fetchLeadRiskAssessment } from "../data/lead-risk-api";
import { normalizeLeadRiskAssessment, type UncountedParentNotice } from "../model/lead-risk-assessment";
import type { Tx } from "../model/lead-payer";
import { UncountedParentRow } from "./lead-risk-assessment-panel";

export function LeadUncountedParentsNotice({
  leadId,
  tx,
  lang,
  onAcknowledged,
}: {
  leadId: string;
  tx: Tx;
  lang: string;
  onAcknowledged?: () => void;
}) {
  const [parents, setParents] = useState<UncountedParentNotice[]>([]);
  const load = useCallback(async () => {
    try {
      const assessment = await fetchLeadRiskAssessment(leadId);
      setParents(assessment?.uncounted_parents ?? []);
    } catch {
      setParents([]);
    }
  }, [leadId]);
  useEffect(() => {
    setParents([]);
    void load();
  }, [load]);
  if (parents.length === 0) return null;
  return (
    <div className="mt-3 space-y-2" data-testid="lead-detail-uncounted-parents">
      {parents.map((parent) => (
        <UncountedParentRow
          key={parent.representative_id}
          parent={parent}
          lang={lang}
          tx={tx}
          disabled={false}
          onAcknowledge={async () => {
            const next = await acknowledgeUncountedParent(leadId, parent.representative_id);
            const assessment = normalizeLeadRiskAssessment(next);
            if (assessment) setParents(assessment.uncounted_parents);
            else await load();
            onAcknowledged?.();
          }}
        />
      ))}
    </div>
  );
}
