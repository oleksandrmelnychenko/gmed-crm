import { Suspense, lazy } from "react";

import type { Lead } from "@/lib/api/types";

import type { AmlEddSheetProps } from "./aml-edd-sheet";
import type { DocumentPreviewDialogProps } from "./document-preview-dialog";
import type { ServiceReportDialogProps } from "./service-report-dialog";
import type { TrustedContactEditorDialogProps } from "./trusted-contact-editor-dialog";
import type { WizardSecondaryDialogsProps } from "./wizard-secondary-dialogs";

const AmlEddSheet = lazy(() =>
  import("./aml-edd-sheet").then((module) => ({
    default: module.AmlEddSheet,
  })),
);
const TrustedContactEditorDialog = lazy(() =>
  import("./trusted-contact-editor-dialog").then((module) => ({
    default: module.TrustedContactEditorDialog,
  })),
);
const WizardPortalAccessDialog = lazy(() =>
  import("./wizard-portal-access-dialog").then((module) => ({
    default: module.WizardPortalAccessDialog,
  })),
);
const ServiceReportDialog = lazy(() =>
  import("./service-report-dialog").then((module) => ({
    default: module.ServiceReportDialog,
  })),
);
const DocumentPreviewDialog = lazy(() =>
  import("./document-preview-dialog").then((module) => ({
    default: module.DocumentPreviewDialog,
  })),
);
const WizardSecondaryDialogs = lazy(() =>
  import("./wizard-secondary-dialogs").then((module) => ({
    default: module.WizardSecondaryDialogs,
  })),
);

export type WizardOverlaysProps = {
  amlEddProps: AmlEddSheetProps | null;
  trustedContactEditorProps: TrustedContactEditorDialogProps | null;
  portalAccessProps: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    lead: Lead | null;
    lang: string;
    canIssue: boolean;
    refreshVersion: number;
    onChanged: () => void;
  } | null;
  serviceReportProps: ServiceReportDialogProps | null;
  documentPreviewProps: DocumentPreviewDialogProps | null;
  secondaryDialogsOpen: boolean;
  secondaryDialogsProps: WizardSecondaryDialogsProps;
};

export function WizardOverlays({
  amlEddProps,
  trustedContactEditorProps,
  portalAccessProps,
  serviceReportProps,
  documentPreviewProps,
  secondaryDialogsOpen,
  secondaryDialogsProps,
}: WizardOverlaysProps) {
  return (
    <>
      {amlEddProps ? (
        <Suspense fallback={null}>
          <AmlEddSheet {...amlEddProps} />
        </Suspense>
      ) : null}
      {trustedContactEditorProps ? (
        <Suspense fallback={null}>
          <TrustedContactEditorDialog {...trustedContactEditorProps} />
        </Suspense>
      ) : null}
      {portalAccessProps ? (
        <Suspense fallback={null}>
          <WizardPortalAccessDialog {...portalAccessProps} />
        </Suspense>
      ) : null}
      {serviceReportProps ? (
        <Suspense fallback={null}>
          <ServiceReportDialog {...serviceReportProps} />
        </Suspense>
      ) : null}
      {documentPreviewProps ? (
        <Suspense fallback={null}>
          <DocumentPreviewDialog {...documentPreviewProps} />
        </Suspense>
      ) : null}
      {secondaryDialogsOpen ? (
        <Suspense fallback={null}>
          <WizardSecondaryDialogs {...secondaryDialogsProps} />
        </Suspense>
      ) : null}
    </>
  );
}
