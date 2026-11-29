import { useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  FileText,
  LoaderCircle,
  Pause,
  Play,
  UserRound,
  X,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { Button, buttonVariants } from "@/components/ui/button";
import { OverflowMenu } from "@/components/ui/overflow-menu";
import { StatusChip } from "@/components/ui/status-chip";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";

import {
  orderAccentClass,
  orderPhaseTone,
  orderStatusTone,
} from "../appearance/status-appearance";
import { joinBlockingReasons } from "../model/blocking-reasons";
import { estimateOutdatedMessage } from "../model/estimate-outdated";
import type { OrderNextStep } from "../model/order-next-step";
import type {
  OrderDetail,
  OrderStatus,
  SupportingDocumentOption,
} from "../model/types";
import type { OrderSectionKey } from "../sections";
import { OrderExpiringDocuments } from "./order-expiring-documents";
import { OrderOutdatedDocuments } from "./order-outdated-documents";

const LIFECYCLE_PHASES = [
  "discovery",
  "intake",
  "execution",
  "closure",
  "followup",
] as const;

const PHASE_TARGET_SECTION: Record<(typeof LIFECYCLE_PHASES)[number], OrderSectionKey> = {
  discovery: "overview",
  intake: "planning",
  execution: "execution",
  closure: "commercial",
  followup: "followup",
};

const INLINE_BLOCKER_LIMIT = 3;

export type OrderCommandHeaderProps = {
  orderDetail: OrderDetail;
  orderDocuments: SupportingDocumentOption[];
  lang: Lang;
  reloadNonce: number;
  readsOnlyOrderPart: boolean;
  canManagePhase: boolean;
  detailRequiresPatient: boolean;
  detailSubjectName: string;
  detailSubjectLabel: string;
  detailSubjectReference: string | null;
  detailSubjectHref: string;
  detailDocumentsHref: string;
  detailContractsHref: string;
  documentsLabel: string;
  totalServicesCount: number;
  orderNextStep: OrderNextStep | null;
  orderNextStepReasons: string[];
  orderNextStepBlocked: boolean;
  nextLifecycleTransitionBlocked: boolean;
  phaseSaving: boolean;
  statusSaving: OrderStatus | null;
  phaseError: string | null;
  statusError: string | null;
  orderStatusLabel: (status: string) => string;
  phaseLabel: (phase: string) => string;
  localizedBlockingReason: (reason: string) => string;
  formatMoney: (value: unknown, currency?: string) => string;
  formatDateTimeLabel: (value: string | null | undefined) => string;
  onAdvancePhase: () => void;
  onOrderStatusChange: (status: OrderStatus) => void;
  onOpenSection: (section: OrderSectionKey, sub?: string) => void;
  onOpenBlocker: (reason: string) => void;
  onDocumentsChanged: () => void;
};

export function OrderCommandHeader({
  orderDetail,
  orderDocuments,
  lang,
  reloadNonce,
  readsOnlyOrderPart,
  canManagePhase,
  detailRequiresPatient,
  detailSubjectName,
  detailSubjectLabel,
  detailSubjectReference,
  detailSubjectHref,
  detailDocumentsHref,
  detailContractsHref,
  documentsLabel,
  totalServicesCount,
  orderNextStep,
  orderNextStepReasons,
  orderNextStepBlocked,
  nextLifecycleTransitionBlocked,
  phaseSaving,
  statusSaving,
  phaseError,
  statusError,
  orderStatusLabel,
  phaseLabel,
  localizedBlockingReason,
  formatMoney,
  formatDateTimeLabel,
  onAdvancePhase,
  onOrderStatusChange,
  onOpenSection,
  onOpenBlocker,
  onDocumentsChanged,
}: OrderCommandHeaderProps) {
  const [blockersExpanded, setBlockersExpanded] = useState(false);
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const currentPhaseIndex = LIFECYCLE_PHASES.indexOf(
    orderDetail.phase as (typeof LIFECYCLE_PHASES)[number],
  );
  const visibleBlockers = blockersExpanded
    ? orderNextStepReasons
    : orderNextStepReasons.slice(0, INLINE_BLOCKER_LIMIT);
  const hiddenBlockerCount = Math.max(
    0,
    orderNextStepReasons.length - INLINE_BLOCKER_LIMIT,
  );

  const completionTransition = orderDetail.lifecycle?.allowed_status_transitions?.find(
    (transition) => transition.status === "completed",
  );
  const canCompleteNow = Boolean(
    canManagePhase &&
      !detailRequiresPatient &&
      orderNextStep?.kind === "completion" &&
      orderDetail.status === "active" &&
      !orderNextStepBlocked &&
      !completionTransition?.blocked,
  );

  return (
    <section
      data-testid="order-command-header"
      className="relative rounded-xl border border-border/70 bg-card shadow-[0_1px_2px_rgba(15,23,42,0.03)]"
    >
      <div className="relative px-4 py-3">
        <span
          className={cn(
            "absolute bottom-3 left-0 top-3 w-1 rounded-r-full",
            orderAccentClass(orderDetail.phase, orderDetail.status),
          )}
        />
        <div className="min-w-0 pl-2">
          <div className="flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1.5">
            <span className="text-[11px] font-semibold text-muted-foreground">
              {tx("Заказ", "Auftrag")}
            </span>
            <span className="font-mono text-xs font-semibold text-foreground">
              {orderDetail.order_number}
            </span>
            <StatusBadge tone={orderStatusTone(orderDetail.status)}>
              {orderStatusLabel(orderDetail.status)}
            </StatusBadge>
            <StatusBadge tone={orderPhaseTone(orderDetail.phase)}>
              {phaseLabel(orderDetail.phase)}
            </StatusBadge>
            <dl className="ml-auto flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
              <div className="flex items-baseline gap-1.5">
                <dt>{tx("Сумма заказа", "Auftragssumme")}</dt>
                <dd className="font-mono font-semibold tabular-nums text-foreground">
                  {formatMoney(orderDetail.total_estimated)}
                </dd>
              </div>
              <div className="flex items-baseline gap-1.5">
                <dt>{tx("Услуги", "Leistungen")}</dt>
                <dd className="font-semibold text-foreground">{totalServicesCount}</dd>
              </div>
              <div className="flex items-baseline gap-1.5">
                <dt>{tx("Обновлено", "Aktualisiert")}</dt>
                <dd className="font-medium text-foreground">
                  {formatDateTimeLabel(orderDetail.updated_at)}
                </dd>
              </div>
            </dl>
          </div>

          <div className="mt-2 flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2">
            <div className="min-w-0 flex-1 basis-64">
              <h1 className="min-w-0 max-w-full break-words text-lg font-semibold leading-tight tracking-tight text-foreground">
                {detailSubjectName}
              </h1>
              <p className="mt-0.5 text-xs text-muted-foreground">
                {detailSubjectLabel}
                {detailSubjectReference && detailSubjectReference !== detailSubjectLabel ? (
                  <span className="ml-1.5 font-mono text-foreground">
                    {detailSubjectReference}
                  </span>
                ) : null}
              </p>
              {readsOnlyOrderPart ? null : (
                <OrderBudgetIndicator
                  orderId={orderDetail.id}
                  lang={lang}
                  refreshKey={`${reloadNonce}:${orderDetail.updated_at}`}
                  className="mt-0.5"
                />
              )}
            </div>

            <div className="flex min-w-0 flex-wrap items-center gap-2">
              {detailSubjectHref ? (
                <StaffLink
                  to={detailSubjectHref}
                  data-slot="button"
                  data-size="sm"
                  data-variant="outline"
                  className={buttonVariants({ variant: "outline", size: "sm" })}
                >
                  <UserRound className="size-3.5" />
                  {detailSubjectLabel}
                </StaffLink>
              ) : (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 rounded-md"
                  disabled
                >
                  <UserRound className="size-3.5" />
                  {detailSubjectLabel}
                </Button>
              )}
              <StaffLink
                to={detailDocumentsHref}
                data-slot="button"
                data-size="sm"
                data-variant="outline"
                className={buttonVariants({ variant: "outline", size: "sm" })}
              >
                <FileText className="size-3.5" />
                {documentsLabel}
              </StaffLink>
              {canManagePhase &&
              (orderDetail.lifecycle?.allowed_status_transitions?.length ?? 0) > 0 ? (
                <OverflowMenu
                  label={tx("Управление заказом", "Auftrag verwalten")}
                  triggerClassName="h-8 rounded-md border-border bg-background px-3 text-xs text-foreground hover:bg-muted/60"
                  triggerContent={
                    <>
                      {tx("Ещё", "Mehr")}
                      <ChevronDown aria-hidden className="size-3.5" />
                    </>
                  }
                  items={(orderDetail.lifecycle?.allowed_status_transitions ?? []).map(
                    (transition) => {
                      const label =
                        transition.status === "active"
                          ? tx("Продолжить", "Fortsetzen")
                          : transition.status === "paused"
                            ? tx("Приостановить", "Pausieren")
                            : transition.status === "completed"
                              ? tx("Завершить заказ", "Auftrag abschließen")
                              : tx("Отменить заказ", "Auftrag stornieren");
                      const icon =
                        statusSaving === transition.status ? (
                          <LoaderCircle className="animate-spin" />
                        ) : transition.status === "active" ? (
                          <Play />
                        ) : transition.status === "paused" ? (
                          <Pause />
                        ) : transition.status === "completed" ? (
                          <CheckCircle2 />
                        ) : (
                          <X />
                        );
                      return {
                        key: transition.status,
                        label,
                        icon,
                        disabled:
                          statusSaving != null || phaseSaving || transition.blocked,
                        detail: transition.blocked
                          ? tx("заблокировано", "blockiert")
                          : undefined,
                        title:
                          transition.reasons
                            .map(localizedBlockingReason)
                            .join("\n") || undefined,
                        note: transition.blocked
                          ? joinBlockingReasons(
                              transition.reasons.map(localizedBlockingReason),
                            ) || undefined
                          : undefined,
                        className:
                          transition.status === "cancelled"
                            ? "text-destructive data-highlighted:text-destructive [&_svg]:text-destructive"
                            : undefined,
                        onSelect: () => onOrderStatusChange(transition.status),
                      };
                    },
                  )}
                />
              ) : null}
            </div>
          </div>

          {!readsOnlyOrderPart ? (
            <nav
              aria-label={tx("Этапы заказа", "Auftragsphasen")}
              data-testid="order-lifecycle-stepper"
              className="mt-3 grid grid-cols-2 gap-1.5 sm:grid-cols-5"
            >
              {LIFECYCLE_PHASES.map((phase, index) => {
                const isCurrent = phase === orderDetail.phase;
                const isCompleted =
                  orderDetail.status === "completed" ||
                  (currentPhaseIndex >= 0 && index < currentPhaseIndex);
                const targetSection = PHASE_TARGET_SECTION[phase];
                return (
                  <button
                    key={phase}
                    type="button"
                    aria-current={isCurrent ? "step" : undefined}
                    onClick={() => onOpenSection(targetSection)}
                    className={cn(
                      "flex min-w-0 items-center gap-2 rounded-lg border px-2.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      isCurrent
                        ? "border-primary/40 bg-primary/8 text-foreground shadow-[0_1px_2px_rgba(15,23,42,0.04)]"
                        : isCompleted
                          ? "border-emerald-200/80 bg-emerald-50/50 text-emerald-800 hover:bg-emerald-50 dark:border-emerald-900/60 dark:bg-emerald-950/30 dark:text-emerald-300"
                          : "border-border/60 bg-muted/20 text-muted-foreground hover:bg-muted/40",
                    )}
                  >
                    <span
                      className={cn(
                        "flex size-5 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold",
                        isCurrent
                          ? "bg-primary text-primary-foreground"
                          : isCompleted
                            ? "bg-emerald-600 text-white"
                            : "bg-muted text-muted-foreground",
                      )}
                    >
                      {isCompleted && !isCurrent ? (
                        <Check aria-hidden className="size-3" />
                      ) : (
                        index + 1
                      )}
                    </span>
                    <span className="min-w-0 truncate text-xs font-medium leading-4">
                      {phaseLabel(phase)}
                    </span>
                  </button>
                );
              })}
            </nav>
          ) : null}
        </div>

        {statusError ? (
          <div className="mt-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
            {statusError}
          </div>
        ) : null}
      </div>

      {!readsOnlyOrderPart ? (
        <div className="rounded-b-xl border-t border-border/70 bg-muted/15 px-4 py-2.5">
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2">
            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2.5 gap-y-1.5">
              {orderNextStep?.kind === "terminal" ? (
                <span className="text-xs text-muted-foreground">
                  {orderNextStep.status === "completed"
                    ? tx("Заказ завершён. Изменение этапов заблокировано.", "Auftrag abgeschlossen. Phasenwechsel gesperrt.")
                    : tx("Заказ отменён.", "Auftrag storniert.")}
                </span>
              ) : (
                <>
                  <StatusChip tone={orderNextStepBlocked ? "warning" : "success"}>
                    {orderNextStepBlocked ? (
                      <AlertTriangle className="size-3.5" />
                    ) : (
                      <CheckCircle2 className="size-3.5" />
                    )}
                    <span>
                      {orderNextStep?.kind === "completion"
                        ? orderNextStepBlocked
                          ? tx(
                              `До завершения: ${orderNextStepReasons.length}`,
                              `Bis zum Abschluss: ${orderNextStepReasons.length}`,
                            )
                          : tx("Готово к завершению заказа", "Bereit zum Abschließen")
                        : orderNextStepBlocked
                          ? tx(
                              `Сейчас сделать: ${orderNextStepReasons.length}`,
                              `Jetzt erledigen: ${orderNextStepReasons.length}`,
                            )
                          : tx(
                              "Готово к переходу на следующий этап",
                              "Bereit für die nächste Phase",
                            )}
                    </span>
                  </StatusChip>

                  {orderNextStepBlocked && visibleBlockers.length > 0 ? (
                    <div
                      data-testid="order-inline-blockers"
                      className="flex min-w-0 flex-wrap items-center gap-1.5"
                    >
                      {visibleBlockers.map((reason) => (
                        <button
                          key={reason}
                          type="button"
                          data-testid="order-inline-blocker-chip"
                          onClick={() => onOpenBlocker(reason)}
                          className="group inline-flex max-w-full items-center gap-1 rounded-full border border-amber-300/90 bg-amber-50 px-2.5 py-1 text-left text-xs font-medium text-amber-950 transition-colors hover:border-amber-400 hover:bg-amber-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-500 dark:border-amber-800 dark:bg-amber-950/50 dark:text-amber-200"
                        >
                          <span className="truncate">{localizedBlockingReason(reason)}</span>
                          <ChevronRight
                            aria-hidden
                            className="size-3 shrink-0 text-amber-700 transition-transform group-hover:translate-x-0.5 dark:text-amber-300"
                          />
                        </button>
                      ))}
                      {hiddenBlockerCount > 0 ? (
                        <button
                          type="button"
                          data-testid="order-inline-blockers-toggle"
                          onClick={() => setBlockersExpanded((current) => !current)}
                          className="inline-flex items-center gap-1 rounded-full border border-border bg-background px-2.5 py-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
                        >
                          {blockersExpanded ? (
                            <>
                              {tx("Свернуть", "Weniger")}
                              <ChevronUp aria-hidden className="size-3" />
                            </>
                          ) : (
                            <>
                              {tx(`Ещё ${hiddenBlockerCount}`, `+${hiddenBlockerCount} weitere`)}
                              <ChevronDown aria-hidden className="size-3" />
                            </>
                          )}
                        </button>
                      ) : null}
                    </div>
                  ) : null}
                </>
              )}
            </div>

            {canManagePhase && !detailRequiresPatient ? (
              orderNextStep?.kind === "phase" && orderDetail.lifecycle?.next_stage ? (
                <Button
                  type="button"
                  data-testid="order-advance-phase-cta"
                  variant={orderNextStepBlocked ? "outline" : "default"}
                  size="sm"
                  className="h-9 max-w-full shrink-0 rounded-lg whitespace-normal"
                  onClick={onAdvancePhase}
                  disabled={
                    phaseSaving ||
                    statusSaving != null ||
                    orderDetail.status !== "active" ||
                    nextLifecycleTransitionBlocked ||
                    orderNextStepBlocked
                  }
                >
                  {phaseSaving ? <LoaderCircle className="size-4 animate-spin" /> : null}
                  {tx("Перейти в", "Weiter zu")} «{phaseLabel(orderDetail.lifecycle.next_stage)}»
                  <ChevronRight className="size-4" />
                </Button>
              ) : orderNextStep?.kind === "completion" ? (
                <Button
                  type="button"
                  data-testid="order-complete-cta"
                  variant={canCompleteNow ? "default" : "outline"}
                  size="sm"
                  className="h-9 max-w-full shrink-0 rounded-lg whitespace-normal"
                  onClick={() => onOrderStatusChange("completed")}
                  disabled={statusSaving != null || phaseSaving || !canCompleteNow}
                  title={
                    orderNextStepBlocked
                      ? joinBlockingReasons(
                          orderNextStepReasons.map(localizedBlockingReason),
                        )
                      : undefined
                  }
                >
                  {statusSaving === "completed" ? (
                    <LoaderCircle className="size-4 animate-spin" />
                  ) : (
                    <CheckCircle2 className="size-4" />
                  )}
                  {tx("Завершить заказ", "Auftrag abschließen")}
                </Button>
              ) : null
            ) : null}
          </div>

          {phaseError ? (
            <div
              role="alert"
              className="mt-2.5 rounded-md border border-rose-200 bg-rose-50 px-3 py-2 text-xs leading-5 text-rose-700"
            >
              {phaseError}
            </div>
          ) : null}

          {orderDetail.status === "active" && orderDetail.process_gates?.estimate_outdated ? (
            <div className="mt-2.5">
              <Banner tone="warning" withIcon>
                <span data-testid="order-estimate-outdated">
                  {estimateOutdatedMessage(
                    orderDetail.process_gates.estimate_outdated,
                    lang === "de" ? "de" : "ru",
                    formatMoney,
                  )}{" "}
                  <button
                    type="button"
                    onClick={() => onOpenSection("commercial", "services")}
                    className="font-medium underline"
                  >
                    {tx("Открыть сметы заказа", "Angebote des Auftrags öffnen")}
                  </button>
                  {detailContractsHref ? (
                    <>
                      {" · "}
                      <StaffLink to={detailContractsHref} className="font-medium underline">
                        {tx("Все предложения", "Alle Angebote")}
                      </StaffLink>
                    </>
                  ) : null}
                </span>
              </Banner>
            </div>
          ) : null}

          {orderDetail.status !== "cancelled" ? (
            <div className="mt-2.5 empty:hidden">
              <OrderOutdatedDocuments
                orderId={orderDetail.id}
                documents={orderDocuments}
                lang={lang}
                onChanged={onDocumentsChanged}
              />
              <OrderExpiringDocuments
                orderId={orderDetail.id}
                patientId={orderDetail.patient_id}
                documents={orderDocuments}
                lang={lang}
                onChanged={onDocumentsChanged}
              />
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
