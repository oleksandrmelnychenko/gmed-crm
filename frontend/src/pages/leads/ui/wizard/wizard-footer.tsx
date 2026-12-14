import { memo } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  CircleAlert,
  LoaderCircle,
  RefreshCw,
  ShieldCheck,
  UserRoundCheck,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner } from "@/components/ui-shell";
import { Button, buttonVariants } from "@/components/ui/button";
import type { LeadDetail } from "@/lib/api/types";
import { cn } from "@/lib/utils";

import {
  STEPS,
  type AutosaveStatus,
  type CommercialSaveFeedback,
  type StepId,
  type Tx,
  type ValidationIssue,
} from "../../model/lead-wizard-types";

export type WizardFooterProps = {
  hasDraft: boolean;
  error: string;
  autosaveStatus: AutosaveStatus;
  autosaveError: string;
  autosaveErrorDetail: string;
  existingParentPatientId: string | null;
  step: StepId;
  stepIndex: number;
  previousStep: (typeof STEPS)[number] | undefined;
  nextStep: (typeof STEPS)[number] | undefined;
  visibleCommercialSaveFeedback: CommercialSaveFeedback | null;
  lead: LeadDetail | null;
  leadId: string | null;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  loading: boolean;
  isBusy: boolean;
  busy: string | null;
  completionBlockerCount: number;
  conversionReady: boolean;
  conversionRunnable: boolean;
  conversionConfirmed: boolean;
  commercialFlagsBusyCount: number;
  commercialFlagsBackgroundCount: number;
  orderLinesUnsaved: boolean;
  prepaymentDeadlineUnsaved: boolean;
  validationIssues: ValidationIssue[];
  tx: Tx;
  onOpenChange: (open: boolean) => void;
  onSave: () => void;
  onNavigateToStep: (step: StepId) => void;
  onPrepareCommercial: () => void;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
  onConvert: () => void;
};

export const WizardFooter = memo(function WizardFooter({
  hasDraft,
  error,
  autosaveStatus,
  autosaveError,
  autosaveErrorDetail,
  existingParentPatientId,
  step,
  stepIndex,
  previousStep,
  nextStep,
  visibleCommercialSaveFeedback,
  lead,
  leadId,
  leadConverted,
  isRepeatIntake,
  loading,
  isBusy,
  busy,
  completionBlockerCount,
  conversionReady,
  conversionRunnable,
  conversionConfirmed,
  commercialFlagsBusyCount,
  commercialFlagsBackgroundCount,
  orderLinesUnsaved,
  prepaymentDeadlineUnsaved,
  validationIssues,
  tx,
  onOpenChange,
  onSave,
  onNavigateToStep,
  onPrepareCommercial,
  onOpenValidationIssue,
  onConvert,
}: WizardFooterProps) {
  if (!hasDraft) {
    return error
      ? <div role="alert" className="shrink-0 border-t border-border p-4"><Banner tone="error">{error}</Banner></div>
      : null;
  }

  return (
    <footer className="lead-wizard-footer shrink-0 border-t border-border bg-card px-4 py-2 sm:py-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:px-5">
      {error || autosaveStatus === "error" ? (
        <div role="alert" className="mb-2 flex max-h-20 items-start sm:mb-3 sm:max-h-28 gap-2 overflow-y-auto rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive">
          <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
          <div className="min-w-0 flex-1">
            {autosaveStatus === "error" ? (
              <>
                <p className="font-medium">{tx("Изменения не сохранены", "Änderungen nicht gespeichert")}</p>
                {autosaveError || error ? <p className="mt-0.5">{autosaveError || error}</p> : null}
                {autosaveErrorDetail ? (
                  <details data-testid="lead-autosave-error-detail" className="mt-1 text-[10px] opacity-70">
                    <summary className="cursor-pointer select-none">
                      {tx("Подробности для поддержки", "Details für den Support")}
                    </summary>
                    <p className="mt-0.5 break-all font-mono">{autosaveErrorDetail}</p>
                  </details>
                ) : null}
              </>
            ) : error}
            {existingParentPatientId ? (
              <StaffLink
                to={`/patients/${encodeURIComponent(existingParentPatientId)}`}
                className={cn(buttonVariants({ variant: "outline", size: "sm" }), "mt-2")}
                onClick={() => onOpenChange(false)}
              >
                {tx("Открыть пациента", "Patientenakte öffnen")}
              </StaffLink>
            ) : null}
          </div>
          {autosaveStatus === "error" ? (
            <Button type="button" variant="default" size="xs" disabled={isBusy || loading} onClick={onSave}>
              <RefreshCw aria-hidden="true" className="size-3" />
              {tx("Повторить", "Erneut versuchen")}
            </Button>
          ) : null}
        </div>
      ) : null}
      {step === "order_docs" && visibleCommercialSaveFeedback ? (
        <div role={visibleCommercialSaveFeedback.tone === "error" ? "alert" : "status"} className="mb-2 max-h-20 overflow-y-auto text-xs sm:mb-3 sm:max-h-28">
          <div className={cn("rounded-lg border px-3 py-2", visibleCommercialSaveFeedback.tone === "error" ? "border-destructive/30 bg-destructive/10 text-destructive" : visibleCommercialSaveFeedback.tone === "warning" ? "border-amber-200 bg-amber-50 text-amber-700" : "border-emerald-200 bg-emerald-50 text-emerald-700")}>
            {visibleCommercialSaveFeedback.message}
          </div>
        </div>
      ) : null}
      <div className="mb-1.5 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-[11px] text-muted-foreground sm:mb-2">
        <span className="inline-flex flex-wrap items-center gap-x-3">
          <span>{tx("Этап", "Schritt")} {stepIndex + 1} {tx("из", "von")} {STEPS.length}</span>
          {lead && !leadConverted && step !== "signing_release" && completionBlockerCount > 0 ? (
            <button
              type="button"
              data-testid="completion-blocker-count"
              className="font-medium text-amber-800 underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              disabled={loading || isBusy}
              onClick={() => onNavigateToStep("signing_release")}
            >
              {isRepeatIntake ? tx("До завершения обращения осталось", "Bis zum Abschluss offen") : tx("До создания пациента осталось", "Bis zur Patientenanlage offen")}: {completionBlockerCount}
            </button>
          ) : lead && !leadConverted && step !== "signing_release" && conversionReady ? (
            <span className="font-medium text-emerald-700">{isRepeatIntake ? tx("Обращение можно завершить", "Anfrage kann abgeschlossen werden") : tx("Пациента можно создать", "Patient kann angelegt werden")}</span>
          ) : null}
        </span>
        <span role="status" className="inline-flex items-center gap-1.5">
          {leadConverted ? tx("Только чтение: пациент создан", "Nur Lesen: Patient angelegt")
            : autosaveStatus === "error" ? null : autosaveStatus === "saving" || commercialFlagsBusyCount + commercialFlagsBackgroundCount > 0 ? (
              <><LoaderCircle aria-hidden="true" className="size-3 animate-spin" />{tx("Сохранение…", "Wird gespeichert…")}</>
            ) : !leadId ? tx("Обращение создастся при переходе далее", "Der Lead wird beim Weitergehen angelegt")
            : orderLinesUnsaved ? (
              <span data-testid="lead-order-lines-unsaved" className="inline-flex items-center gap-1.5">
                {tx("Позиции заказа не сохранены", "Auftragspositionen nicht gespeichert")}
                <button
                  type="button"
                  data-testid="lead-order-lines-save"
                  className="font-medium text-primary underline underline-offset-2 hover:no-underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
                  disabled={loading || isBusy}
                  onClick={onPrepareCommercial}
                >
                  {tx("Сохранить заказ", "Auftrag speichern")}
                </button>
              </span>
            )
            : autosaveStatus === "dirty" || prepaymentDeadlineUnsaved ? tx("Есть несохранённые изменения", "Ungespeicherte Änderungen")
              : autosaveStatus === "saved" ? (
                <><Check aria-hidden="true" className="size-3 text-emerald-700" />{tx("Данные сохранены", "Daten gespeichert")}</>
              ) : null}
        </span>
      </div>
      <div className="flex items-center justify-between gap-2 max-sm:flex-nowrap sm:flex-wrap">
        <Button type="button" variant="outline" className="h-9 shrink-0 max-sm:px-2.5" disabled={!previousStep || loading || isBusy} onClick={() => previousStep && onNavigateToStep(previousStep.id)}>
          <ArrowLeft aria-hidden="true" className="size-3.5" />
          <span className="max-sm:sr-only">{tx("Назад", "Zurück")}</span>
        </Button>
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          {validationIssues.length > 0 ? (
            <Button type="button" variant="link" size="sm" className="text-destructive max-sm:px-1" disabled={isBusy} onClick={() => onOpenValidationIssue(validationIssues[0])}>
              <CircleAlert aria-hidden="true" className="size-3.5 sm:hidden" />
              <span className="max-sm:sr-only">{tx("Требуют внимания", "Bitte prüfen")}: </span>
              {validationIssues.length}
            </Button>
          ) : null}
          {step === "order_docs" && !leadConverted ? (
            <Button type="button" variant={orderLinesUnsaved ? "default" : "outline"} className="h-9" aria-label={tx("Сохранить договор и заказ", "Vertrag und Auftrag speichern")} disabled={loading || isBusy} onClick={onPrepareCommercial}>
              {busy === "commercial" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <ShieldCheck aria-hidden="true" className="size-3.5" />}
              <span className="sm:hidden">{tx("Сохранить", "Speichern")}</span>
              <span className="hidden sm:inline">{tx("Сохранить договор и заказ", "Vertrag und Auftrag speichern")}</span>
            </Button>
          ) : null}
          {nextStep ? (
            <Button type="button" variant="default" className="h-9" aria-label={step === "order_docs" ? tx("К подписанию и готовности", "Zu Unterschrift & Abschluss") : undefined} disabled={loading || isBusy} onClick={() => onNavigateToStep(nextStep.id)}>
              {busy === "save" || busy === "intake" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {step === "order_docs" ? (
                <>
                  <span className="sm:hidden">{tx("К подписанию", "Zu Unterschrift")}</span>
                  <span className="hidden sm:inline">{tx("К подписанию и готовности", "Zu Unterschrift & Abschluss")}</span>
                </>
              ) : tx("Далее", "Weiter")}
              <ArrowRight aria-hidden="true" className="size-3.5" />
            </Button>
          ) : leadConverted && lead?.converted_patient_id ? (
            <StaffLink
              to={`/patients/${encodeURIComponent(lead.converted_patient_id)}`}
              className={cn(buttonVariants({ size: "sm" }), "h-9")}
              data-testid="lead-wizard-open-patient"
              onClick={() => onOpenChange(false)}
            >
              <UserRoundCheck aria-hidden="true" className="size-4" />
              {tx("Открыть карточку пациента", "Patientenakte öffnen")}
            </StaffLink>
          ) : (
            <Button type="button" className="h-9" disabled={loading || isBusy || !conversionRunnable || !conversionConfirmed} onClick={onConvert}>
              {busy === "convert" ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <UserRoundCheck aria-hidden="true" className="size-4" />}
              {isRepeatIntake ? tx("Завершить обращение", "Anfrage abschließen") : tx("Создать пациента", "Patient anlegen")}
            </Button>
          )}
        </div>
      </div>
    </footer>
  );
});
