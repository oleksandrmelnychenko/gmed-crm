import { useEffect, useState } from "react";

import { Banner } from "@/components/ui-shell";

import { fetchLeadPayerDeclaration } from "../data/lead-payer-api";
import { payerPapersPredateText } from "../model/lead-payer-paper";

export function LeadPayerPapersHint({
  leadId,
  tx,
  predate,
}: {
  leadId: string;
  tx: (ru: string, de: string) => string;
  predate?: boolean | null;
}) {
  const [shown, setShown] = useState<{ leadId: string; predate: boolean } | null>(null);

  useEffect(() => {
    if (predate !== undefined) return;
    let active = true;
    fetchLeadPayerDeclaration(leadId)
      .then((payer) => {
        if (active) setShown({ leadId, predate: payer?.status?.identification?.papers_predate_payer === true });
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [leadId, predate]);

  const isPredating = predate !== undefined
    ? predate === true
    : shown?.leadId === leadId && shown.predate;
  if (!isPredating) return null;
  return <Banner tone="warning" withIcon data-testid="lead-compliance-papers-predate">{payerPapersPredateText(tx)}</Banner>;
}
