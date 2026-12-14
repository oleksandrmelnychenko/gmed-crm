import { useMemo } from "react";
import { ClipboardCheck, ListChecks, ShieldAlert } from "lucide-react";

import { AdminSectionTitle, AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";
import { uiText, useLang } from "@/lib/i18n";
import {
  openBusinessHoldReasonText,
  patientTextLanguage,
  patientTextLanguageName,
  retentionHoldReasonText,
} from "@/lib/privacy-decision-texts";
import { PrivacyRequestSteps } from "@/pages/admin/ui/privacy-request-steps";
import { offersOpenBusinessHold } from "@/pages/admin-compliance.helpers";

import {
  buildReviewSheetImpactSummary,
  canExecutePrivacyRequest,
  compactDt,
  patientLabel,
  privacyRecordStatusLabel,
  privacyRequestTypeLabel,
  privacyStatusTone,
  type PrivacyRequestRecord,
  type PrivacyReviewAction,
} from "../../model/compliance-model";

export interface ReviewPrivacyRequestDialogProps {
  open: boolean;
  record: PrivacyRequestRecord;
  latestRecord: PrivacyRequestRecord;
  readOnly: boolean;
  userRole: string | null | undefined;
  actionError: string;
  privacyActionBusy: string | null;
  decisionReason: string;
  reviewNote: string;
  restrictDuringBusinessHold: boolean;
  onOpenChange: (open: boolean) => void;
  onClose: () => void;
  onDecisionReasonChange: (value: string) => void;
  onReviewNoteChange: (value: string) => void;
  onRestrictDuringBusinessHoldChange: (checked: boolean) => void;
  onRecordedStep: () => void;
  onReview: (
    requestId: string,
    patientId: string,
    action: PrivacyReviewAction,
  ) => Promise<boolean>;
  onExecute: (
    requestId: string,
    patientId: string,
    requestType: string,
  ) => Promise<boolean>;
}

export function ReviewPrivacyRequestDialog({
  open,
  record,
  latestRecord,
  readOnly,
  userRole,
  actionError,
  privacyActionBusy,
  decisionReason,
  reviewNote,
  restrictDuringBusinessHold,
  onOpenChange,
  onClose,
  onDecisionReasonChange,
  onReviewNoteChange,
  onRestrictDuringBusinessHoldChange,
  onRecordedStep,
  onReview,
  onExecute,
}: ReviewPrivacyRequestDialogProps) {
  const { lang, t } = useLang();

  const canDecide =
    !readOnly &&
    (record.status === "requested" ||
      record.status === "retention_hold" ||
      (record.status === "approved" && (userRole === "ceo" || userRole === "it_admin")));
  const reasonGiven = decisionReason.trim().length >= 10;
  const identityMissing = Boolean(
    latestRecord.identity_verification_required && !latestRecord.identity_verification,
  );
  const retentionBlocksErasure = Boolean(
    latestRecord.erasure_blocked_by_retention && latestRecord.patient_retention_until,
  );
  const retentionDate = compactDt(latestRecord.patient_retention_until);
  const patientReasonLanguage = patientTextLanguage(latestRecord.patient_languages);
  const holdLabel = retentionBlocksErasure
    ? uiText("privacy_hold_restrict", lang, { date: retentionDate })
    : t.compliance_hold;

  const impactSummary = useMemo(
    () => buildReviewSheetImpactSummary(latestRecord, t, lang),
    [lang, latestRecord, t],
  );

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
        className="flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] min-w-0 flex-col overflow-hidden p-0 pb-[var(--safe-area-bottom)] pl-[var(--safe-area-left)] pr-[var(--safe-area-right)] sm:w-[calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-[720px] sm:pb-0 sm:pl-0 sm:pr-0"
      >
        <AdminSheetScaffold
          icon={ClipboardCheck}
          headerClassName="border-b border-border bg-card py-3"
          bodyClassName="bg-muted/35 p-4 pb-[max(1rem,var(--safe-area-bottom))]"
          title={t.compliance_privacy_review_queue}
          description={patientLabel(record.patient_pid, record.patient_name)}
        >
          <section className="space-y-3 rounded-xl border border-border bg-card p-4">
            <AdminSectionTitle icon={ListChecks}>
              {t.compliance_privacy_review_queue}
            </AdminSectionTitle>
            <div className="flex flex-wrap items-center gap-2">
              <StatusChip tone={privacyStatusTone(record.status)}>
                {privacyRecordStatusLabel(record, t, lang)}
              </StatusChip>
              <StatusChip>{privacyRequestTypeLabel(record.request_type, t)}</StatusChip>
              {record.is_overdue ? (
                <StatusChip tone="error">{t.compliance_stat_overdue}</StatusChip>
              ) : null}
            </div>

            <div className="space-y-1.5 rounded-lg border border-border/60 bg-card p-3">
              <p className="text-xs font-medium text-foreground">
                {t.compliance_impact_summary}
              </p>
              {impactSummary.map((line) => (
                <p key={line} className="text-xs text-muted-foreground">
                  {line}
                </p>
              ))}
            </div>

            <PrivacyRequestSteps
              key={record.id}
              requestId={record.id}
              status={record.status}
              facts={record}
              t={t}
              readOnly={readOnly}
              onRecorded={onRecordedStep}
            />

            {actionError ? <Banner tone="error">{actionError}</Banner> : null}

            {retentionBlocksErasure ? (
              <Banner tone="warning" withIcon>
                <div className="space-y-1" data-testid="privacy-retention-block">
                  <p>
                    {uiText("privacy_erasure_blocked_by_retention", lang, {
                      date: retentionDate,
                    })}
                  </p>
                  <p className="text-xs">{uiText("privacy_hold_restrict_hint", lang)}</p>
                </div>
              </Banner>
            ) : record.request_type === "erasure" ? (
              <Banner tone="warning" withIcon>
                {t.compliance_anonymize_confirm}
              </Banner>
            ) : null}

            {canDecide ? (
              <div className="space-y-2">
                <Field
                  label={uiText("privacy_decision_reason", lang)}
                  htmlFor="privacy-decision-reason"
                >
                  <textarea
                    id="privacy-decision-reason"
                    value={decisionReason}
                    onChange={(event) => onDecisionReasonChange(event.target.value)}
                    rows={3}
                    maxLength={2000}
                    className={textareaClass}
                  />
                </Field>
                {retentionBlocksErasure ? (
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-8 rounded-lg"
                      data-testid="privacy-insert-retention-reason"
                      onClick={() =>
                        onDecisionReasonChange(
                          retentionHoldReasonText(patientReasonLanguage, retentionDate),
                        )
                      }
                    >
                      {uiText("privacy_retention_reason_insert", lang)}
                    </Button>
                    <span className="text-xs text-muted-foreground">
                      {uiText("privacy_reason_patient_language", lang, {
                        language: patientTextLanguageName(patientReasonLanguage, lang),
                      })}
                    </span>
                  </div>
                ) : offersOpenBusinessHold(latestRecord) ? (
                  <div className="space-y-2" data-testid="privacy-open-business-hold">
                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-8 rounded-lg"
                        data-testid="privacy-insert-open-business-reason"
                        onClick={() =>
                          onDecisionReasonChange(openBusinessHoldReasonText(patientReasonLanguage))
                        }
                      >
                        {uiText("privacy_open_business_reason_insert", lang)}
                      </Button>
                      <span className="text-xs text-muted-foreground">
                        {uiText("privacy_reason_patient_language", lang, {
                          language: patientTextLanguageName(patientReasonLanguage, lang),
                        })}
                      </span>
                    </div>
                    <label className="flex min-h-10 items-start gap-2.5 text-xs text-foreground pointer-coarse:min-h-11 lg:pointer-fine:min-h-0">
                      <input
                        type="checkbox"
                        className="mt-0.5 size-4 shrink-0 accent-primary"
                        checked={restrictDuringBusinessHold}
                        onChange={(event) =>
                          onRestrictDuringBusinessHoldChange(event.target.checked)
                        }
                      />
                      <span>{uiText("privacy_open_business_restrict", lang)}</span>
                    </label>
                  </div>
                ) : null}
                <Field label={uiText("privacy_internal_note", lang)} htmlFor="privacy-review-note">
                  <textarea
                    id="privacy-review-note"
                    value={reviewNote}
                    onChange={(event) => onReviewNoteChange(event.target.value)}
                    rows={2}
                    maxLength={2000}
                    className={textareaClass}
                  />
                </Field>
              </div>
            ) : null}

            {record.status === "approved" && canDecide ? (
              <div className="flex flex-wrap gap-2">
                {(["hold", "reject"] as const).map((action) => (
                  <Button
                    key={action}
                    type="button"
                    variant="outline"
                    className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                    disabled={privacyActionBusy !== null || !reasonGiven}
                    onClick={async () => {
                      const ok = await onReview(record.id, record.patient_id, action);
                      if (ok) {
                        onClose();
                      }
                    }}
                  >
                    {privacyActionBusy === `${record.id}:${action}`
                      ? t.compliance_saving
                      : action === "hold"
                        ? holdLabel
                        : t.compliance_reject}
                  </Button>
                ))}
              </div>
            ) : null}

            {!readOnly && record.status !== "approved" && identityMissing ? (
              <Banner tone="warning">{uiText("privacy_approve_identity_open", lang)}</Banner>
            ) : null}
            {!readOnly &&
            record.status !== "approved" &&
            latestRecord.request_type === "restriction" &&
            latestRecord.source === "patient_request" &&
            !latestRecord.identity_verification ? (
              <Banner tone="warning">
                {uiText("privacy_approve_restriction_identity_open", lang)}
              </Banner>
            ) : null}
            {!readOnly &&
            record.status === "requested" &&
            record.request_type === "erasure" &&
            latestRecord.patient_open_business ? (
              <Banner tone="warning">{uiText("privacy_approve_business_open", lang)}</Banner>
            ) : null}

            {!readOnly &&
            (record.status === "requested" || record.status === "retention_hold") ? (
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                  disabled={privacyActionBusy !== null || retentionBlocksErasure}
                  onClick={async () => {
                    const ok = await onReview(record.id, record.patient_id, "approve");
                    if (ok) {
                      onClose();
                    }
                  }}
                >
                  {privacyActionBusy === `${record.id}:approve`
                    ? t.compliance_saving
                    : t.compliance_approve}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                  disabled={privacyActionBusy !== null}
                  onClick={async () => {
                    const ok = await onReview(record.id, record.patient_id, "hold");
                    if (ok) {
                      onClose();
                    }
                  }}
                >
                  {privacyActionBusy === `${record.id}:hold` ? t.compliance_saving : holdLabel}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                  disabled={privacyActionBusy !== null || !reasonGiven}
                  onClick={async () => {
                    const ok = await onReview(record.id, record.patient_id, "reject");
                    if (ok) {
                      onClose();
                    }
                  }}
                >
                  {privacyActionBusy === `${record.id}:reject`
                    ? t.compliance_saving
                    : t.compliance_reject}
                </Button>
              </div>
            ) : null}

            {record.status === "approved" && identityMissing ? (
              <Banner tone="warning">{uiText("privacy_identity_required", lang)}</Banner>
            ) : null}

            {record.status === "approved" &&
            canExecutePrivacyRequest(userRole, record.request_type) ? (
              <Button
                type="button"
                variant={record.request_type === "erasure" ? "destructive" : "outline"}
                className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                disabled={
                  privacyActionBusy !== null || identityMissing || retentionBlocksErasure
                }
                onClick={async () => {
                  const ok = await onExecute(record.id, record.patient_id, record.request_type);
                  if (ok) {
                    onClose();
                  }
                }}
              >
                {record.request_type === "erasure" ? (
                  <ShieldAlert className="mr-1 size-4" />
                ) : null}
                {privacyActionBusy === `${record.id}:execute`
                  ? t.compliance_executing
                  : t.compliance_execute}
              </Button>
            ) : null}
          </section>
        </AdminSheetScaffold>
      </DialogContent>
    </Dialog>
  );
}
