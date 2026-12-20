import { ImagingStudiesPanel } from "@/components/dicom-viewer/imaging-studies-panel";
import { imagingPanelText } from "@/components/dicom-viewer/imaging-text";
import { useLang } from "@/lib/i18n";

export function PatientImagingTab({
  patientId,
  patientBirthDate,
  canManage,
}: {
  patientId: string;
  patientBirthDate?: string | null;
  canManage: boolean;
}) {
  const { lang } = useLang();
  return (
    <ImagingStudiesPanel
      key={patientId}
      patientId={patientId}
      patientBirthDate={patientBirthDate}
      canManage={canManage}
      canUpload={canManage}
      text={imagingPanelText(lang)}
    />
  );
}
