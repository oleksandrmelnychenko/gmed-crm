import { Download, FileDown } from "lucide-react";

import { Banner, SuccessBanner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import { ComplianceSection } from "@/pages/admin/ui/compliance-section";

export interface PatientExportSectionProps {
  canExport: boolean;
  activePatientLabel: string;
  patientReady: boolean;
  exportResult: string | null;
  exportResultIsError: boolean;
  onExport: () => void;
}

export function PatientExportSection({
  canExport,
  activePatientLabel,
  patientReady,
  exportResult,
  exportResultIsError,
  onExport,
}: PatientExportSectionProps) {
  const { t } = useLang();

  return (
    <ComplianceSection icon={FileDown} title={t.compliance_export}>
      {canExport ? (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/70 bg-muted/20 p-3">
          <div className="min-w-0 space-y-0.5">
            <div className="text-xs text-muted-foreground">{t.orders_patient}</div>
            <div
              className="text-sm font-medium text-foreground"
              data-testid="compliance-export-patient"
            >
              {activePatientLabel}
            </div>
          </div>
          <Button
            type="button"
            className="min-h-10 rounded-lg px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
            disabled={!patientReady}
            onClick={onExport}
          >
            <Download className="mr-1 size-4" />
            {t.compliance_export}
          </Button>
        </div>
      ) : (
        <p
          className="rounded-xl border border-border/60 bg-card/60 px-3.5 py-3 text-sm text-muted-foreground"
          data-testid="compliance-export-not-available"
        >
          {t.uiText.compliance_export_ceo_pm_only}
        </p>
      )}
      {exportResult ? (
        exportResultIsError ? (
          <Banner tone="error">{exportResult}</Banner>
        ) : (
          <SuccessBanner>{exportResult}</SuccessBanner>
        )
      ) : null}
    </ComplianceSection>
  );
}
