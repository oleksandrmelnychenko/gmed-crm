import { memo, type ReactNode, type RefObject } from "react";
import {
  Archive,
  ArrowRight,
  Check,
  CircleAlert,
  Clock3,
  ClipboardList,
  Eye,
  FileSignature,
  HeartPulse,
  RefreshCw,
  ShieldCheck,
  UserRound,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";

import type { Tx } from "../../model/lead-payer";
import {
  WIZARD_STEPS,
  wizardStepLabel,
  type OrderDocsSubtab,
  type WizardStepId,
} from "../../model/lead-wizard-steps";
import type { LeadNextAction, WizardStepStatus } from "../../model/lead-wizard-next-action";
import type { LeadVideoCallTarget } from "../../model/types";
import { LeadVideoCallButton } from "../lead-video-call-button";
import { preloadWizardStep } from "./wizard-step-loaders";

const STEP_ICONS: Record<WizardStepId, typeof UserRound> = {
  client: UserRound,
  request: HeartPulse,
  payer_compliance: ShieldCheck,
  order_docs: ClipboardList,
  signing_release: FileSignature,
};

export type WizardHeaderBadge = {
  key: string;
  label: string;
  tone?: "neutral" | "info" | "success" | "warning" | "error";
};

const EMPTY_BADGES: readonly WizardHeaderBadge[] = [];

export const LeadWizardHeader = memo(function LeadWizardHeader({
  title,
  subtitle,
  badges: badgesProp,
  retentionChip,
  leadId,
  videoCallTargets,
  canMarkNotQualified,
  canReopen,
  canArchive,
  canShowDetails,
  canRefresh,
  loading,
  disabled,
  tx,
  onNotQualified,
  onReopen,
  onArchive,
  onShowDetails,
  onRefresh,
}: {
  title: string;
  subtitle?: string | null;
  badges?: readonly WizardHeaderBadge[];
  retentionChip?: ReactNode;
  leadId?: string | null;
  videoCallTargets?: readonly LeadVideoCallTarget[] | null;
  canMarkNotQualified: boolean;
  canReopen: boolean;
  canArchive: boolean;
  canShowDetails: boolean;
  canRefresh: boolean;
  loading: boolean;
  disabled: boolean;
  tx: Tx;
  onNotQualified: () => void;
  onReopen: () => void;
  onArchive: () => void;
  onShowDetails: () => void;
  onRefresh: () => void;
}) {
  const badges = badgesProp ?? EMPTY_BADGES;
  return (
    <header className="flex min-h-14 shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border bg-card px-4 py-2.5 pr-14 sm:gap-3 sm:px-5 sm:pr-14">
      <div className="min-w-0">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <h2 className="max-w-full truncate text-base font-semibold text-foreground" title={title}>{title}</h2>
          {badges.map((badge) => (
            <StatusChip key={badge.key} tone={badge.tone ?? "neutral"} className="shrink-0">
              {badge.label}
            </StatusChip>
          ))}
          {retentionChip}
        </div>
        {subtitle ? (
          <p className="mt-0.5 text-xs text-muted-foreground">{subtitle}</p>
        ) : null}
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-1">
        {leadId ? (
          <LeadVideoCallButton
            leadId={leadId}
            videoCallTargets={videoCallTargets}
            disabled={loading || disabled}
            tx={tx}
            className="h-8 text-xs"
          />
        ) : null}
        {canMarkNotQualified ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-8 rounded-lg text-xs text-destructive hover:bg-destructive/10 hover:text-destructive"
            disabled={loading || disabled}
            onClick={onNotQualified}
          >
            {tx("Не подходит", "Nicht geeignet")}
          </Button>
        ) : null}
        {canReopen ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 text-xs"
            disabled={loading || disabled}
            onClick={onReopen}
          >
            {tx("Вернуть в работу", "Zurück in Bearbeitung")}
          </Button>
        ) : null}
        {canArchive ? (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="text-muted-foreground hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            title={tx("Архивировать обращение", "Lead archivieren")}
            aria-label={tx("Архивировать обращение", "Lead archivieren")}
            disabled={loading || disabled}
            onClick={onArchive}
          >
            <Archive aria-hidden="true" className="size-3.5" />
          </Button>
        ) : null}
        {canShowDetails ? (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            title={tx("Подробности обращения", "Lead-Details")}
            aria-label={tx("Подробности обращения", "Lead-Details")}
            disabled={loading || disabled}
            onClick={onShowDetails}
          >
            <Eye aria-hidden="true" className="size-3.5" />
          </Button>
        ) : null}
        {canRefresh ? (
          <Button
            type="button"
            variant="outline"
            size="icon-sm"
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            title={tx("Обновить", "Aktualisieren")}
            aria-label={tx("Обновить", "Aktualisieren")}
            disabled={loading || disabled}
            onClick={onRefresh}
          >
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
          </Button>
        ) : null}
      </div>
    </header>
  );
});

const NEXT_ACTION_TONE_CLASSES: Record<LeadNextAction["tone"], string> = {
  brand: "border-orange-200/80 bg-orange-50/75 text-orange-950 dark:border-orange-900/50 dark:bg-orange-950/30 dark:text-orange-100",
  info: "border-sky-200/80 bg-sky-50/75 text-sky-950 dark:border-sky-900/50 dark:bg-sky-950/30 dark:text-sky-100",
  warning: "border-amber-200/80 bg-amber-50/80 text-amber-950 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-100",
  error: "border-destructive/30 bg-destructive/10 text-destructive",
  success: "border-emerald-200/80 bg-emerald-50/75 text-emerald-950 dark:border-emerald-900/50 dark:bg-emerald-950/30 dark:text-emerald-100",
};

export const LeadWizardNextActionBar = memo(function LeadWizardNextActionBar({
  action,
  currentStep,
  disabled,
  onJump,
}: {
  action: LeadNextAction | null;
  currentStep: WizardStepId;
  disabled: boolean;
  onJump: (step: WizardStepId, subtab?: OrderDocsSubtab, fieldId?: string) => void;
}) {
  if (!action) return null;
  const showCta = Boolean(
    action.ctaLabel
    && action.targetStep
    && (action.targetStep !== currentStep || action.targetFieldId || action.targetSubtab),
  );
  return (
    <div
      role="status"
      data-testid="lead-wizard-next-action"
      data-tone={action.tone}
      data-actor={action.actor}
      className={cn(
        "flex shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-1.5 border-b px-4 py-2 text-xs leading-5 sm:px-5",
        NEXT_ACTION_TONE_CLASSES[action.tone],
      )}
    >
      <div className="flex min-w-0 flex-1 items-start gap-2">
        {action.tone === "error" || action.tone === "warning" ? (
          <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
        ) : action.tone === "info" ? (
          <Clock3 aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
        ) : action.tone === "success" ? (
          <Check aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
        ) : (
          <span aria-hidden="true" className="mt-1.5 size-2 shrink-0 rounded-full bg-[var(--brand)]" />
        )}
        <p className="min-w-0 break-words">
          <span className="font-semibold">{action.actorLabel}:</span>{" "}
          <span>{action.message}</span>
        </p>
      </div>
      {showCta && action.targetStep ? (
        <Button
          type="button"
          variant="outline"
          size="xs"
          className="h-7 shrink-0 border-current/20 bg-card/85 text-foreground hover:bg-card pointer-coarse:min-h-11"
          disabled={disabled}
          data-testid="lead-wizard-next-action-cta"
          onClick={() => onJump(action.targetStep!, action.targetSubtab, action.targetFieldId)}
        >
          {action.ctaLabel}
          <ArrowRight aria-hidden="true" className="size-3" />
        </Button>
      ) : null}
    </div>
  );
});

export const LeadWizardStepNav = memo(function LeadWizardStepNav({
  step,
  statuses,
  isRepeatIntake,
  disabled,
  tx,
  stepNavRef,
  stepTabsRef,
  stepPillRef,
  onSelect,
}: {
  step: WizardStepId;
  statuses: Record<WizardStepId, WizardStepStatus>;
  isRepeatIntake: boolean;
  disabled: boolean;
  tx: Tx;
  stepNavRef: RefObject<HTMLElement | null>;
  stepTabsRef: RefObject<HTMLDivElement | null>;
  stepPillRef: RefObject<HTMLSpanElement | null>;
  onSelect: (step: WizardStepId) => void;
}) {
  return (
    <nav
      ref={stepNavRef}
      className="shrink-0 overflow-x-auto overscroll-x-contain border-b border-border bg-card [scrollbar-width:thin] max-sm:[scrollbar-width:none] max-sm:[&::-webkit-scrollbar]:hidden"
      aria-label={tx("Этапы оформления", "Schritte der Lead-Aufnahme")}
    >
      <div className="flex w-max min-w-full justify-center px-3 py-2 max-sm:w-full max-sm:px-2">
        <div ref={stepTabsRef} className="t-tabs lead-wizard-step-tabs" role="tablist">
          <span ref={stepPillRef} className="t-tabs-pill lead-wizard-step-pill" aria-hidden="true" />
          {WIZARD_STEPS.map((item, itemIndex) => {
            const selected = item.id === step;
            const status = statuses[item.id];
            const StepIcon = STEP_ICONS[item.id];
            const label = wizardStepLabel(item.id, tx, isRepeatIntake);
            return (
              <button
                key={item.id}
                type="button"
                role="tab"
                id={`lead-wizard-tab-${item.id}`}
                aria-controls="lead-wizard-step-panel"
                tabIndex={selected ? 0 : -1}
                data-step={item.id}
                data-step-status={status.kind}
                title={label}
                disabled={disabled}
                onMouseEnter={() => preloadWizardStep(item.id)}
                onFocus={() => preloadWizardStep(item.id)}
                onClick={() => onSelect(item.id)}
                onKeyDown={(event) => {
                  const targetIndex = event.key === "ArrowRight" ? (itemIndex + 1) % WIZARD_STEPS.length
                    : event.key === "ArrowLeft" ? (itemIndex + WIZARD_STEPS.length - 1) % WIZARD_STEPS.length
                      : event.key === "Home" ? 0
                        : event.key === "End" ? WIZARD_STEPS.length - 1
                          : null;
                  if (targetIndex === null) return;
                  event.preventDefault();
                  stepTabsRef.current?.querySelector<HTMLElement>(`[data-step="${WIZARD_STEPS[targetIndex].id}"]`)?.focus();
                }}
                aria-selected={selected}
                aria-current={selected ? "step" : undefined}
                className="t-tab lead-wizard-step-tab focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
              >
                <StepIcon aria-hidden="true" className="size-4 shrink-0" />
                <span className="whitespace-nowrap max-sm:sr-only">{label}</span>
                <span
                  aria-hidden="true"
                  data-count
                  className={cn(
                    "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] leading-none",
                    selected
                      ? "bg-white/20 text-white"
                      : status.kind === "done"
                        ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300"
                        : status.kind === "waiting"
                          ? "bg-sky-50 text-sky-700 dark:bg-sky-950/50 dark:text-sky-300"
                          : status.kind === "attention"
                            ? "bg-amber-100 font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-200"
                            : "bg-muted text-muted-foreground",
                  )}
                >
                  {status.kind === "done" ? (
                    <Check aria-hidden="true" className="size-3" />
                  ) : status.kind === "waiting" ? (
                    <Clock3 aria-hidden="true" className="size-3" />
                  ) : status.kind === "attention" && status.count ? (
                    status.count
                  ) : (
                    itemIndex + 1
                  )}
                </span>
                <span className="sr-only">{` — ${status.srLabel}`}</span>
              </button>
            );
          })}
        </div>
      </div>
      <p aria-hidden="true" className="pb-2 text-center text-xs font-medium text-foreground sm:hidden">
        {wizardStepLabel(step, tx, isRepeatIntake)}
      </p>
    </nav>
  );
});

export function leadWizardStepScroller(panel: HTMLElement): { scroller: HTMLElement; bottomInset: number } {
  const dialog = panel.closest<HTMLElement>(".lead-wizard-dialog");
  if (dialog && window.getComputedStyle(dialog).overflowY === "auto") {
    const footer = dialog.querySelector<HTMLElement>(":scope > .lead-wizard-footer");
    return { scroller: dialog, bottomInset: footer?.offsetHeight ?? 0 };
  }
  return { scroller: panel, bottomInset: 0 };
}

export function scrollLeadWizardStepTo(panel: HTMLElement, target: HTMLElement) {
  const { scroller, bottomInset } = leadWizardStepScroller(panel);
  const scrollerRect = scroller.getBoundingClientRect();
  const targetRect = target.getBoundingClientRect();
  const visibleHeight = scroller.clientHeight - bottomInset;
  scroller.scrollTo({
    top: scroller.scrollTop + targetRect.top - scrollerRect.top
      - Math.max(0, (visibleHeight - targetRect.height) / 2),
  });
}
