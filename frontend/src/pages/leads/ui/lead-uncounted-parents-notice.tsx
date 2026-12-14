import { useCallback, useEffect, useState } from "react";

import { acknowledgeUncountedParent, fetchLeadRiskAssessment } from "../data/lead-risk-api";
import { runWithErrorHandling } from "../model/async-runner";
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
  const [parentsState, setParentsState] = useState<{
    leadId: string;
    items: UncountedParentNotice[];
  } | null>(null);
  const load = useCallback(async () => {
    await runWithErrorHandling(
      async () => {
        const assessment = await fetchLeadRiskAssessment(leadId);
        setParentsState({ leadId, items: assessment?.uncounted_parents ?? [] });
      },
      () => {
        setParentsState({ leadId, items: [] });
      },
    );
  }, [leadId]);
  useEffect(() => {
    let active = true;
    void fetchLeadRiskAssessment(leadId)
      .then((assessment) => {
        if (active) {
          setParentsState({ leadId, items: assessment?.uncounted_parents ?? [] });
        }
      })
      .catch(() => {
        if (active) setParentsState({ leadId, items: [] });
      });
    return () => {
      active = false;
    };
  }, [leadId]);
  const parents = parentsState?.leadId === leadId ? parentsState.items : [];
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
            if (assessment) setParentsState({ leadId, items: assessment.uncounted_parents });
            else await load();
            onAcknowledged?.();
          }}
        />
      ))}
    </div>
  );
}
