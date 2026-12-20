import { ImagingStudiesPanel } from "@/components/dicom-viewer/imaging-studies-panel";
import { imagingPanelText } from "@/components/dicom-viewer/imaging-text";
import { TabShell } from "@/components/ui-shell";
import { usePortalLang } from "@/lib/portal-i18n";

export function PatientImagingPage() {
  const { portalLang } = usePortalLang();
  return (
    <TabShell className="mt-0 min-h-0 w-full max-w-none space-y-3">
      <ImagingStudiesPanel canUpload text={imagingPanelText(portalLang)} />
    </TabShell>
  );
}
