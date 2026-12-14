import { useEffect } from "react";

import { useStaffNavigate } from "@/lib/use-staff-navigate";

export function CaseWorkspaceModal({
  open,
  caseId,
  patientId,
  onOpenChange,
}: {
  open: boolean;
  caseId: string | null;
  patientId?: string | null;
  onOpenChange: (open: boolean) => void;
}) {
  const { staffGo } = useStaffNavigate();

  useEffect(() => {
    if (!open || !caseId) return;
    const params = new URLSearchParams();
    if (patientId) params.set("patient", patientId);
    const query = params.toString();
    staffGo(`/cases/${caseId}${query ? `?${query}` : ""}`);
    onOpenChange(false);
  }, [caseId, onOpenChange, open, patientId, staffGo]);

  return null;
}
