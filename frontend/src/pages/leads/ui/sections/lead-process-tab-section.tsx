import { memo } from "react";
import {
  ArrowRight,
  ClipboardCheck,
  FileCheck2,
  LoaderCircle,
  ShieldCheck,
  UserPlus,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { StatusBadge } from "@/components/ui-shell";
import type { LeadDetail } from "@/lib/api/types";
import { formatUiText, type Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { leadLifecycleNoteLabel } from "../../model/lead-failure-reasons";
import { useLeadLabels } from "../../model/leads-model";
import type {
  LeadPaneTab,
  LeadTranslator,
  LeadWorkflowSummary,
} from "../../model/leads-page-helpers";
import type { LeadPermissions } from "../../model/types";
import {
  LeadDetailCard,
  LeadSectionTitle,
  LeadWorkflowActionCard,
  leadDetailCardClass,
} from "./lead-detail-primitives";

export const LeadProcessTabSection = memo(function LeadProcessTabSection({
  detail,
  leadWorkflow,
  detailIsConverted,
  permissions,
  actionBusy,
  locale,
  t,
  tx,
  onSetPaneTab,
  onUpdateStatus,
  onRequestConvert,
}: {
  detail: LeadDetail;
  leadWorkflow: LeadWorkflowSummary | null;
  detailIsConverted: boolean;
  permissions: LeadPermissions;
  actionBusy: string | null;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onSetPaneTab: (tab: LeadPaneTab) => void;
  onUpdateStatus: (leadId: string, status: string) => void;
  onRequestConvert: (lead: LeadDetail) => void;
}) {
  const {
    formatDate,
    leadReadinessCheckLabel,
    leadReadinessReasonLabel,
    leadStageLabel,
    leadTransitionKindLabel,
  } = useLeadLabels();

  return (
    <>
      {leadWorkflow ? (
        <section className={leadDetailCardClass("p-4")}>
          <div className="flex flex-wrap items-start justify-between gap-3">
            <LeadSectionTitle>{t.lead_workflow_title}</LeadSectionTitle>
            <div className="flex flex-wrap gap-2">
              <Badge variant="outline" className="rounded-full">
                {formatUiText(t.lead_workflow_progress, {
                  completed: String(leadWorkflow.completedCount),
                  total: String(leadWorkflow.totalCount),
                })}
              </Badge>
            </div>
          </div>

          <div className="mt-4 grid gap-2.5 xl:grid-cols-2">
            <LeadWorkflowActionCard
              icon={<ClipboardCheck className="size-4" />}
              title={t.lead_workflow_complete_gate_title}
              status={
                detail.readiness.qualification_ready
                  ? t.lead_workflow_done
                  : formatUiText(t.lead_workflow_progress, {
                      completed: String(leadWorkflow.readyQualificationChecks),
                      total: String(leadWorkflow.qualificationChecksTotal),
                    })
              }
              tone={detail.readiness.qualification_ready ? "success" : "warning"}
              action={
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => onSetPaneTab("qualification")}
                >
                  {t.lead_workflow_open_gate}
                  <ArrowRight className="size-3.5" />
                </Button>
              }
            />

            <LeadWorkflowActionCard
              icon={<ShieldCheck className="size-4" />}
              title={t.lead_workflow_qualify_title}
              status={
                leadWorkflow.leadQualified
                  ? t.lead_workflow_done
                  : detail.readiness.qualification_ready && !permissions.canEdit
                    ? t.read_only_scope_title
                    : detail.readiness.qualification_ready
                      ? t.lead_workflow_available
                      : t.lead_workflow_blocked
              }
              tone={
                leadWorkflow.leadQualified
                  ? "success"
                  : detail.readiness.qualification_ready
                    ? "info"
                    : "muted"
              }
              action={
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={
                    Boolean(actionBusy) ||
                    !permissions.canEdit ||
                    leadWorkflow.leadQualified ||
                    !detail.readiness.qualification_ready ||
                    detail.failed_outcome.status !== "none"
                  }
                  onClick={() => onUpdateStatus(detail.id, "qualified")}
                >
                  {actionBusy === `status:${detail.id}:qualified` ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : null}
                  {t.lead_workflow_mark_qualified}
                </Button>
              }
            />

            <LeadWorkflowActionCard
              icon={<UserPlus className="size-4" />}
              title={t.lead_workflow_convert_title}
              status={
                leadWorkflow.leadConverted
                  ? t.lead_workflow_done
                  : detail.readiness.conversion_ready && !permissions.canConvert
                    ? t.read_only_scope_title
                    : detail.readiness.conversion_ready
                      ? t.lead_workflow_available
                      : t.lead_workflow_blocked
              }
              tone={
                leadWorkflow.leadConverted
                  ? "success"
                  : detail.readiness.conversion_ready
                    ? "info"
                    : "muted"
              }
              action={
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={
                    Boolean(actionBusy) ||
                    !permissions.canConvert ||
                    leadWorkflow.leadConverted ||
                    !detail.readiness.conversion_ready ||
                    detail.failed_outcome.status !== "none"
                  }
                  onClick={() => onRequestConvert(detail)}
                >
                  {t.lead_convert_action}
                  <ArrowRight className="size-3.5" />
                </Button>
              }
            />

            <LeadWorkflowActionCard
              icon={<FileCheck2 className="size-4" />}
              title={t.lead_workflow_failed_title}
              status={
                leadWorkflow.failedResolved
                  ? t.lead_workflow_done
                  : leadWorkflow.leadConverted
                    ? t.lead_workflow_locked
                    :
                      !permissions.canEdit
                      ? t.read_only_scope_title
                      : t.lead_workflow_available
              }
              tone={
                leadWorkflow.failedResolved
                  ? "success"
                  : leadWorkflow.leadConverted || !permissions.canEdit
                    ? "muted"
                    : "warning"
              }
              action={
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={
                    !permissions.canEdit ||
                    leadWorkflow.failedResolved ||
                    leadWorkflow.leadConverted
                  }
                  onClick={() => onSetPaneTab("qualification")}
                >
                  {t.lead_workflow_open_failed}
                  <ArrowRight className="size-3.5" />
                </Button>
              }
            />
          </div>
        </section>
      ) : null}

      {detailIsConverted ? null : (
        <section className={leadDetailCardClass("p-4")}>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <LeadSectionTitle>{t.lead_section_process_readiness}</LeadSectionTitle>
            <div className="flex flex-wrap gap-2">
              <Badge
                variant="outline"
                className={cn(
                  "rounded-full",
                  detail.readiness.qualification_ready
                    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                    : "border-amber-200 bg-amber-50 text-amber-700",
                )}
              >
                {detail.readiness.qualification_ready
                  ? t.lead_qualification_ready
                  : t.lead_qualification_blocked}
              </Badge>
              <Badge
                variant="outline"
                className={cn(
                  "rounded-full",
                  detail.readiness.conversion_ready
                    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                    : "border-rose-200 bg-rose-50 text-rose-700",
                )}
              >
                {detail.readiness.conversion_ready
                  ? t.lead_conversion_ready
                  : t.lead_conversion_blocked}
              </Badge>
            </div>
          </div>

          <div className="mt-4 space-y-1.5">
            {detail.readiness.checks.map((check) => (
              <div
                key={check.key}
                className="flex min-w-0 items-center gap-3 rounded-lg px-2 py-1.5 [content-visibility:auto] [contain-intrinsic-size:auto_48px]"
              >
                <div className="min-w-0">
                  <p className="break-words text-sm font-medium text-foreground">
                    {leadReadinessCheckLabel(check, t)}
                  </p>
                  {check.blocking_for ? (
                    <p className="mt-0.5 text-xs text-muted-foreground">
                      {t.lead_blocks} {leadStageLabel(check.blocking_for, t)}
                    </p>
                  ) : null}
                </div>
                <span className="h-px min-w-6 flex-1 bg-border/70" />
                <Badge
                  variant="outline"
                  className={cn(
                    "shrink-0 rounded-full",
                    check.passed
                      ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                      : "border-rose-200 bg-rose-50 text-rose-700",
                  )}
                >
                  {check.passed ? t.lead_ok : t.lead_missing}
                </Badge>
              </div>
            ))}
          </div>

          {detail.readiness.blocking_reasons.length > 0 ? (
            <div className="mt-4 rounded-2xl border border-rose-200 bg-rose-50 px-4 py-3">
              <p className="text-sm font-semibold text-rose-700">
                {t.lead_blocking_reasons}
              </p>
              <ul className="mt-2 space-y-1 text-sm text-rose-700">
                {detail.readiness.blocking_reasons.map((reason) => (
                  <li key={reason}>- {leadReadinessReasonLabel(reason, t)}</li>
                ))}
              </ul>
            </div>
          ) : null}
        </section>
      )}

      <section className={leadDetailCardClass("p-4")}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <LeadSectionTitle>{t.lead_section_lifecycle}</LeadSectionTitle>
          <StatusBadge tone="neutral">
            {`${t.lead_current_stage}: ${leadStageLabel(detail.lifecycle.current_stage, t)}`}
          </StatusBadge>
        </div>

        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard
            label={t.lead_current_stage}
            value={leadStageLabel(detail.lifecycle.current_stage, t)}
          />
          <LeadDetailCard
            label={t.lead_entered_at}
            value={formatDate(detail.lifecycle.stage_entered_at, locale, t.common_not_set)}
          />
        </div>

        <div className="mt-4 space-y-2.5">
          {detail.lifecycle.history.map((event) => {
            const noteLabel = leadLifecycleNoteLabel(event.transition_kind, event.note, tx);
            return (
              <div
                key={[
                  event.created_at,
                  event.from_stage ?? "",
                  event.to_stage,
                  event.transition_kind,
                  event.note ?? "",
                ].join("|")}
                className="rounded-2xl border border-border bg-muted px-4 py-2.5 [content-visibility:auto] [contain-intrinsic-size:auto_76px]"
              >
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <p className="text-sm font-medium text-foreground">
                      {event.from_stage
                        ? `${leadStageLabel(event.from_stage, t)} -> ${leadStageLabel(event.to_stage, t)}`
                        : leadStageLabel(event.to_stage, t)}
                    </p>
                    <p className="mt-1 text-xs text-muted-foreground">
                      {leadTransitionKindLabel(event.transition_kind, t)}
                    </p>
                  </div>
                  <span className="text-xs text-muted-foreground">
                    {formatDate(event.created_at, locale, t.common_not_set)}
                  </span>
                </div>
                {noteLabel ? (
                  <p className="mt-2 text-sm text-muted-foreground">{noteLabel}</p>
                ) : null}
              </div>
            );
          })}
        </div>
      </section>
    </>
  );
});
