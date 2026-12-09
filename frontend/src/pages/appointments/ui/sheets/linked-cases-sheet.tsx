import { BriefcaseMedical } from "lucide-react";
import { memo, useCallback, useState } from "react";

import {
  CasesRosterSection,
  type CaseRosterItem,
} from "@/components/cases-roster-section";
import { CaseWorkspaceModal } from "@/components/case-workspace-modal";
import { Banner, EmptyCell } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { AppointmentPreviewSheet } from "@/pages/appointments/ui/shared/workspace-primitives";

export type LinkedCasesSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  loading: boolean;
  error: string;
  items: CaseRosterItem[];
  patientId: string | null;
  formatDateTimeLabel: (value?: string | null) => string;
};

const RECORD_COUNT_WORDS: PluralWords = {
  ru: ["запись", "записи", "записей"],
  de: ["Eintrag", "Einträge"],
};

function LinkedCasesSheet({
  open,
  onOpenChange,
  loading,
  error,
  items,
  patientId,
  formatDateTimeLabel,
}: LinkedCasesSheetProps) {
  const { appointmentText } = useAppointmentLabels();
  const { lang, t } = useLang();
  const recordsCount = formatCount(lang, items.length, RECORD_COUNT_WORDS);
  const [previewCaseId, setPreviewCaseId] = useState("");
  const [previewOpen, setPreviewOpen] = useState(false);

  const handlePreviewOpenChange = useCallback((nextOpen: boolean) => {
    setPreviewOpen(nextOpen);
    if (!nextOpen) {
      setPreviewCaseId("");
    }
  }, []);

  return (
    <>
      <AppointmentPreviewSheet
        icon={BriefcaseMedical}
        open={open}
        onOpenChange={onOpenChange}
        title={t.cases_roster}
        description={
          loading
            ? `${t.cases_subtitle} · ${t.patients_syncing}`
            : `${t.cases_subtitle} · ${recordsCount}`
        }
        maxWidthClassName="sm:max-w-[980px]"
      >
        <CasesRosterSection
          title={t.cases_roster}
          subtitle={t.cases_subtitle}
          counterLabel={loading ? t.patients_syncing : recordsCount}
          loading={loading}
          loadingLabel={appointmentText("appointments_loading_cases")}
          error={error}
          renderError={(message) => <Banner tone="error" withIcon>{message}</Banner>}
          items={items}
          onCaseClick={(item) => {
            if (!item.id) return;
            setPreviewCaseId(item.id);
            setPreviewOpen(true);
          }}
          emptyState={
            <EmptyCell>
              {appointmentText("appointments_no_cases_for_this_patient")}
            </EmptyCell>
          }
          reasonLabel={t.cases_reason}
          createdLabel={t.users_created}
          notSetLabel={t.common_not_set}
          formatDateTimeLabel={formatDateTimeLabel}
          showHeader={false}
        />
      </AppointmentPreviewSheet>

      <CaseWorkspaceModal
        caseId={previewCaseId || null}
        patientId={patientId}
        open={previewOpen}
        onOpenChange={handlePreviewOpenChange}
      />
    </>
  );
}

export const MemoizedLinkedCasesSheet = memo(LinkedCasesSheet);
