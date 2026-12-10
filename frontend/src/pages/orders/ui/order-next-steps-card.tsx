import {
  Check,
  CheckCircle2,
  ChevronRight,
  ClipboardList,
  HeartPulse,
  ListChecks,
  Receipt,
  SearchCheck,
  Stethoscope,
  type LucideIcon,
} from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { OrderNextStep } from "../model/order-next-step";
import type { OrderDetail } from "../model/types";
import type { OrderSectionKey } from "../sections";

export const ORDER_LIFECYCLE_PHASES = [
  "discovery",
  "intake",
  "execution",
  "closure",
  "followup",
] as const;

/** The card's anchor: the header's «Сейчас сделать» scrolls here. */
export const ORDER_NEXT_STEPS_ANCHOR_ID = "order-next-steps";

const PHASE_TARGET_SECTION: Record<(typeof ORDER_LIFECYCLE_PHASES)[number], OrderSectionKey> = {
  discovery: "overview",
  intake: "planning",
  execution: "execution",
  closure: "commercial",
  followup: "followup",
};

const PHASE_ICONS: Record<(typeof ORDER_LIFECYCLE_PHASES)[number], LucideIcon> = {
  discovery: SearchCheck,
  intake: ClipboardList,
  execution: Stethoscope,
  closure: Receipt,
  followup: HeartPulse,
};

export function orderLifecyclePhaseIndex(phase: string): number {
  return ORDER_LIFECYCLE_PHASES.indexOf(phase as (typeof ORDER_LIFECYCLE_PHASES)[number]);
}

export type OrderNextStepsCardProps = {
  orderDetail: OrderDetail;
  lang: Lang;
  orderNextStep: OrderNextStep | null;
  orderNextStepReasons: string[];
  orderNextStepBlocked: boolean;
  phaseLabel: (phase: string) => string;
  localizedBlockingReason: (reason: string) => string;
  onOpenSection: (section: OrderSectionKey) => void;
  onOpenBlocker: (reason: string) => void;
};

/**
 * «Что нужно сделать»: the five phases and every open item of the next step,
 * once, in the overview (owner 2026-10-12, again 2026-12-10, QA T8-28). The
 * header above every section keeps only the count and the phase button.
 */
export function OrderNextStepsCard({
  orderDetail,
  lang,
  orderNextStep,
  orderNextStepReasons,
  orderNextStepBlocked,
  phaseLabel,
  localizedBlockingReason,
  onOpenSection,
  onOpenBlocker,
}: OrderNextStepsCardProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const currentPhaseIndex = orderLifecyclePhaseIndex(orderDetail.phase);
  const terminal = orderNextStep?.kind === "terminal";
  const blocked = orderNextStepBlocked && !terminal && orderNextStepReasons.length > 0;

  return (
    <section
      id={ORDER_NEXT_STEPS_ANCHOR_ID}
      data-testid="order-next-steps"
      className="scroll-mt-4 overflow-hidden rounded-xl border border-border/70 bg-card"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 px-4 pt-3">
        <h2 className="text-sm font-semibold text-foreground">
          <SectionHeading icon={ListChecks}>
            {tx("Что нужно сделать", "Was noch zu tun ist")}
          </SectionHeading>
        </h2>
        {blocked ? (
          <StatusChip tone="warning">
            {orderNextStep?.kind === "completion"
              ? tx(
                  `До завершения: ${orderNextStepReasons.length}`,
                  `Bis zum Abschluss: ${orderNextStepReasons.length}`,
                )
              : tx(
                  `Открыто: ${orderNextStepReasons.length}`,
                  `Offen: ${orderNextStepReasons.length}`,
                )}
          </StatusChip>
        ) : null}
      </div>

      <nav
        aria-label={tx("Этапы заказа", "Auftragsphasen")}
        data-testid="order-lifecycle-stepper"
        className="mt-2 overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] [scrollbar-width:thin] max-sm:[scrollbar-width:none] max-sm:[&::-webkit-scrollbar]:hidden"
      >
        <div className="flex w-max min-w-full justify-center px-3 pb-2 max-sm:w-full max-sm:px-2">
          <div className="t-tabs lead-wizard-step-tabs">
            {ORDER_LIFECYCLE_PHASES.map((phase, index) => {
              const isCurrent = phase === orderDetail.phase;
              const isCompleted =
                orderDetail.status === "completed" ||
                (currentPhaseIndex >= 0 && index < currentPhaseIndex);
              const isDone = isCompleted && !isCurrent;
              const blockerCount = isCurrent && blocked ? orderNextStepReasons.length : 0;
              const PhaseIcon = PHASE_ICONS[phase];
              const label = phaseLabel(phase);
              return (
                <button
                  key={phase}
                  type="button"
                  data-phase={phase}
                  data-phase-status={isDone ? "done" : isCurrent ? "current" : "pending"}
                  aria-current={isCurrent ? "step" : undefined}
                  title={label}
                  onClick={() => onOpenSection(PHASE_TARGET_SECTION[phase])}
                  className="t-tab lead-wizard-step-tab focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <PhaseIcon aria-hidden className="size-4 shrink-0" />
                  <span className="whitespace-nowrap max-sm:sr-only">{label}</span>
                  <span
                    aria-hidden
                    data-count
                    className={cn(
                      "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] leading-none",
                      isDone
                        ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300"
                        : blockerCount > 0
                          ? "bg-amber-100 font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-200"
                          : isCurrent
                            ? "bg-card text-foreground"
                            : "bg-muted text-muted-foreground",
                    )}
                  >
                    {isDone ? <Check aria-hidden className="size-3" /> : blockerCount > 0 ? blockerCount : index + 1}
                  </span>
                  <span className="sr-only">
                    {isDone
                      ? ` — ${tx("пройден", "erledigt")}`
                      : blockerCount > 0
                        ? ` — ${tx(`открыто: ${blockerCount}`, `offen: ${blockerCount}`)}`
                        : isCurrent
                          ? ` — ${tx("текущий этап", "aktuelle Phase")}`
                          : ""}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
        <p aria-hidden className="pb-2 text-center text-xs font-medium text-foreground sm:hidden">
          {phaseLabel(orderDetail.phase)}
        </p>
      </nav>

      <div className="border-t border-border/70">
        {terminal ? (
          <p className="px-4 py-3 text-sm text-muted-foreground">
            {orderNextStep.status === "completed"
              ? tx("Заказ завершён.", "Auftrag abgeschlossen.")
              : tx("Заказ отменён.", "Auftrag storniert.")}
          </p>
        ) : blocked ? (
          <ol data-testid="order-blockers" className="divide-y divide-border/60">
            {orderNextStepReasons.map((reason, index) => (
              <li key={reason}>
                <button
                  type="button"
                  data-testid="order-blocker-item"
                  onClick={() => onOpenBlocker(reason)}
                  className="group flex min-h-11 w-full min-w-0 items-center gap-3 px-4 py-2.5 text-left transition-colors hover:bg-amber-50/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-amber-500 dark:hover:bg-amber-950/30"
                >
                  <span className="flex size-6 shrink-0 items-center justify-center rounded-full bg-amber-100 font-mono text-xs font-semibold text-amber-900 dark:bg-amber-950/60 dark:text-amber-200">
                    {index + 1}
                  </span>
                  <span className="min-w-0 flex-1 break-words text-sm font-medium leading-5 text-foreground">
                    {localizedBlockingReason(reason)}
                  </span>
                  <span className="flex shrink-0 items-center gap-1 text-xs font-semibold text-amber-800 dark:text-amber-300">
                    <span className="max-sm:sr-only">{tx("Открыть", "Öffnen")}</span>
                    <ChevronRight aria-hidden className="size-3.5 transition-transform group-hover:translate-x-0.5" />
                  </span>
                </button>
              </li>
            ))}
          </ol>
        ) : orderNextStepBlocked ? (
          // Held without a listed item (the server named none): no «nothing open».
          <p className="px-4 py-3 text-sm text-muted-foreground">
            {tx("Переход пока заблокирован.", "Der Wechsel ist noch gesperrt.")}
          </p>
        ) : (
          <p className="flex items-center gap-2 px-4 py-3 text-sm text-emerald-800 dark:text-emerald-300">
            <CheckCircle2 aria-hidden className="size-4 shrink-0" />
            {orderNextStep?.kind === "completion"
              ? tx("Открытых пунктов нет: заказ можно завершить.", "Nichts offen: der Auftrag kann abgeschlossen werden.")
              : orderNextStep?.kind === "phase"
                ? tx(
                    `Открытых пунктов нет: можно переходить в «${phaseLabel(orderNextStep.nextPhase)}».`,
                    `Nichts offen: weiter zu „${phaseLabel(orderNextStep.nextPhase)}“.`,
                  )
                : tx("Открытых пунктов нет.", "Nichts offen.")}
          </p>
        )}
      </div>
    </section>
  );
}
