import { ArrowRight, CircleAlert, UserRoundCheck } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner } from "@/components/ui-shell";
import { Button, buttonVariants } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { leadPurgedText, leadPurgedTitle } from "../../model/lead-time-events";
import { readinessStepLabel } from "../../model/lead-wizard-helpers";
import type { Tx, ValidationIssue } from "../../model/lead-wizard-types";

export function LeadWizardPurgedDialog({
  open,
  lang,
  tx,
  onClose,
}: {
  open: boolean;
  lang: Lang;
  tx: Tx;
  onClose: () => void;
}) {
  const purgedLang = lang === "de" ? "de" : "ru";
  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <DialogContent className="sm:max-w-md" data-testid="lead-wizard-purged">
        <DialogHeader>
          <DialogTitle>{leadPurgedTitle(purgedLang)}</DialogTitle>
          <DialogDescription>{leadPurgedText(purgedLang)}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button type="button" onClick={onClose}>
            {tx("Закрыть", "Schließen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function LeadConvertedBanner({
  convertedPatient,
  convertedPatientId,
  tx,
  onCloseWizard,
}: {
  convertedPatient: { id: string; name: string; number: string } | null;
  convertedPatientId: string | null | undefined;
  tx: Tx;
  onCloseWizard: () => void;
}) {
  return (
    <div
      role="status"
      data-testid="lead-converted-banner"
      className="mb-2 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-violet-200 bg-violet-50 px-3 py-2 text-sm text-violet-950 dark:border-violet-900 dark:bg-violet-950/30 dark:text-violet-100"
    >
      <UserRoundCheck aria-hidden="true" className="size-4 shrink-0" />
      <span className="min-w-0 flex-1">
        <span className="font-medium">
          {tx("Пациент создан", "Patient angelegt")}
        </span>
        {convertedPatient && (convertedPatient.name || convertedPatient.number)
          ? `: ${[convertedPatient.name, convertedPatient.number].filter(Boolean).join(", ")}`
          : ""}
        {" — "}
        {tx(
          "данные обращения только для чтения; изменения вносятся в карточке пациента.",
          "die Angaben sind nur noch lesbar; Änderungen erfolgen in der Patientenakte.",
        )}
      </span>
      {convertedPatientId ? (
        <StaffLink
          to={`/patients/${encodeURIComponent(convertedPatientId)}`}
          className={cn(buttonVariants({ size: "sm" }), "shrink-0")}
          data-testid="lead-converted-open-patient"
          onClick={onCloseWizard}
        >
          {tx("Открыть карточку пациента", "Patientenakte öffnen")}
          <ArrowRight aria-hidden="true" className="size-3.5" />
        </StaffLink>
      ) : null}
    </div>
  );
}

export function WizardValidationBanner({
  validationIssues,
  isRepeatIntake,
  tx,
  onOpenValidationIssue,
}: {
  validationIssues: ValidationIssue[];
  isRepeatIntake: boolean;
  tx: Tx;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
}) {
  if (validationIssues.length === 0) return null;
  return (
    <div role="alert" aria-live="assertive" className="mb-2">
      <Banner tone="error">
        <div className="flex items-center gap-2 font-medium">
          <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
          {tx("Требуют внимания", "Bitte prüfen")}
        </div>
        <ul className="mt-2 space-y-1.5">
          {validationIssues.map((issue) => (
            <li key={issue.key}>
              <button
                type="button"
                className="w-full text-left text-xs leading-5 underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                onClick={() => onOpenValidationIssue(issue)}
              >
                <span className="font-medium">
                  {readinessStepLabel(issue.step, tx, isRepeatIntake)}:
                </span>{" "}
                {issue.message}
              </button>
            </li>
          ))}
        </ul>
      </Banner>
    </div>
  );
}

export function OrderPeriodWarningBanner({
  warnings,
  lang,
}: {
  warnings: readonly { key: string; ru: string; de: string }[];
  lang: Lang;
}) {
  if (warnings.length === 0) return null;
  return (
    <Banner tone="warning">
      <ul data-testid="order-period-warnings" className="space-y-1 text-xs leading-5">
        {warnings.map((item) => (
          <li key={item.key}>{lang === "de" ? item.de : item.ru}</li>
        ))}
      </ul>
    </Banner>
  );
}
