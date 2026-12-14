import { ChevronRight, FileInput } from "lucide-react";

import { AiMark } from "@/components/ui/ai-mark";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";

import {
  aiEventTimestamp,
  aiQueueAge,
  aiReasonLabel,
  aiStatusLabel,
  healthStatusTone,
  type AiHealthCopy,
  type ClinicalImportHealthCopy,
  type HealthData,
  type HealthDetailPanel,
} from "../../model/health-model";
import { HealthMetric, HealthSection } from "../shared/health-primitives";

export function HealthAiAndImportsSections({
  data,
  aiCopy,
  importCopy,
  lang,
  detailsLabel,
  onOpenDetail,
}: {
  data: HealthData;
  aiCopy: AiHealthCopy;
  importCopy: ClinicalImportHealthCopy;
  lang: "ru" | "de";
  detailsLabel: string;
  onOpenDetail: (panel: HealthDetailPanel) => void;
}) {
  return (
    <>
      <HealthSection
        icon={AiMark}
        title={aiCopy.section}
        actions={
          <Button
            type="button"
            variant="outline"
            className="h-8 gap-1 text-xs"
            onClick={() => onOpenDetail("ai")}
          >
            {detailsLabel}
            <ChevronRight className="size-3.5" />
          </Button>
        }
      >
        <div className="mb-3 flex flex-wrap items-center gap-2 text-sm">
          <StatusChip tone={healthStatusTone(data.medication_ai.operational_status)}>
            {aiStatusLabel(data.medication_ai.operational_status, aiCopy)}
          </StatusChip>
        </div>
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          <HealthMetric
            label={aiCopy.provider}
            value={
              <StatusChip tone={healthStatusTone(data.medication_ai.provider.status)}>
                {aiStatusLabel(data.medication_ai.provider.status, aiCopy)}
              </StatusChip>
            }
            description={
              data.medication_ai.provider.status === "ready"
                ? (data.medication_ai.provider.model ?? aiCopy.noModel)
                : aiReasonLabel(data.medication_ai.provider.reason_code, aiCopy)
            }
          />
          <HealthMetric
            label={aiCopy.queue}
            value={data.medication_ai.queue.requested + data.medication_ai.queue.processing}
            description={`${aiCopy.requested}: ${data.medication_ai.queue.requested} · ${aiCopy.processing}: ${data.medication_ai.queue.processing}`}
          />
          <HealthMetric
            label={aiCopy.ready24h}
            value={data.medication_ai.queue.ready_last_24h}
            description={`${aiCopy.ready}: ${data.medication_ai.queue.ready}`}
          />
          <HealthMetric
            label={aiCopy.failed24h}
            value={data.medication_ai.queue.failed_last_24h}
            description={`${aiCopy.stale}: ${data.medication_ai.queue.stale_processing}`}
          />
          <HealthMetric
            label={aiCopy.leaseRecovered24h}
            value={data.medication_ai.queue.lease_recovered_last_24h}
            description={aiEventTimestamp(
              data.medication_ai.queue.last_lease_recovery_at,
              lang,
              aiCopy,
            )}
          />
          <HealthMetric
            label={aiCopy.leaseExhausted24h}
            value={data.medication_ai.queue.lease_exhausted_last_24h}
            description={aiEventTimestamp(
              data.medication_ai.queue.last_lease_exhausted_at,
              lang,
              aiCopy,
            )}
          />
        </div>
      </HealthSection>

      <HealthSection icon={FileInput} title={importCopy.section}>
        <StatusChip tone={healthStatusTone(data.clinical_imports.operational_status)}>
          {importCopy[data.clinical_imports.operational_status]}
        </StatusChip>
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          <HealthMetric
            label={importCopy.queue}
            value={data.clinical_imports.queued + data.clinical_imports.processing}
            description={`${importCopy.queued}: ${data.clinical_imports.queued} · ${importCopy.processing}: ${data.clinical_imports.processing} · ${importCopy.oldestQueued}: ${aiQueueAge(data.clinical_imports.oldest_queued_seconds, lang)}`}
          />
          <HealthMetric
            label={importCopy.stale}
            value={data.clinical_imports.stale_processing}
            description={`${importCopy.retried}: ${data.clinical_imports.retried_processing}`}
          />
          <HealthMetric
            label={importCopy.staleApplying}
            value={data.clinical_imports.stale_applying}
            description={importCopy.staleApplyingHint}
          />
          <HealthMetric
            label={importCopy.failed24h}
            value={data.clinical_imports.failed_last_24h}
            description={`${importCopy.exhausted24h}: ${data.clinical_imports.attempts_exhausted_last_24h} (${importCopy.exhaustedHint(data.clinical_imports.max_attempts)})`}
          />
        </div>
      </HealthSection>
    </>
  );
}
