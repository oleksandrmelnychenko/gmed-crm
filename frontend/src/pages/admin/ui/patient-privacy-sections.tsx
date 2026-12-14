import { PatientConsentsSection } from "@/pages/admin/ui/patient-consents-section";
import { PatientRecipientsSection } from "@/pages/admin/ui/patient-recipients-section";

export function PatientPrivacySections({
  patientId,
  patientLabel = "",
  canManageConsents,
  canViewConsents = canManageConsents,
  actionsDisabled = false,
}: {
  patientId: string;
  patientLabel?: string;
  canManageConsents: boolean;
  canViewConsents?: boolean;
  actionsDisabled?: boolean;
}) {
  return (
    <>
      {canViewConsents ? (
        <PatientConsentsSection
          key={`consents:${patientId}`}
          patientId={patientId}
          patientLabel={patientLabel}
          canManage={canManageConsents}
          actionsDisabled={actionsDisabled}
        />
      ) : null}
      {patientId ? (
        <PatientRecipientsSection key={`recipients:${patientId}`} patientId={patientId} />
      ) : null}
    </>
  );
}
