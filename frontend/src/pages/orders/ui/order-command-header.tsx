import type { ReactNode } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ClipboardList,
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
import type { Lang } from "@/lib/i18n";
import { formatMoneyLabel } from "@/lib/money";
import { cn } from "@/lib/utils";
import { useOrderBudget } from "@/components/order-budget/order-budget-indicator";
import {
  orderBudgetSourceText,
  orderBudgetState,
  type OrderBudget,
} from "@/components/order-budget/order-budget";

import {
  orderPhaseTone,
  orderStatusTone,
} from "../appearance/status-appearance";
import { joinBlockingReasons } from "../model/blocking-reasons";
import { estimateOutdatedMessage } from "../model/estimate-outdated";
import type { OrderNextStep } from "../model/order-next-step";
import { currentStatusChange } from "../model/order-status-history";
import type {
  OrderDetail,
  OrderStatus,
  SupportingDocumentOption,
} from "../model/types";
import type { OrderSectionKey } from "../sections";
import { OrderExpiringDocuments } from "./order-expiring-documents";
import { ORDER_LIFECYCLE_PHASES, orderLifecyclePhaseIndex } from "./order-next-steps-card";
import { OrderOutdatedDocuments } from "./order-outdated-documents";

type FigureTone = "default" | "muted" | "warning" | "error";

/** «Анна Шмидт» → «АШ», as the patient card's circle. */
function initialsOf(name: string): string {
  return name
    .split(/\s+/)
    .filter((word) => /\p{L}/u.test(word))
    .slice(0, 2)
    .map((word) => word.match(/\p{L}/u)?.[0]?.toUpperCase() ?? "")
    .join("");
}

function sameAmount(left: unknown, right: number): boolean {
  const value = Number(String(left ?? "").trim());
  return Number.isFinite(value) && Math.abs(value - right) < 0.005;
}

/**
 * The contract budget as header figures: «По договору» and «Запланировано»
 * (each left out when it equals the order sum shown beside it) and «Остаток»
 * or «Превышение». A rest of 0 is the plan matching the contract: neutral.
 */
function orderBudgetFigures(
  budget: OrderBudget | null,
  orderTotal: unknown,
  lang: Lang,
): {
  state: string;
  items: Array<{ key: string; label: string; value: string; tone: FigureTone; money?: boolean }>;
} | null {
  if (!budget) return null;
  const de = lang === "de";
  const state = orderBudgetState(budget);
  if (state.kind === "unset") {
    return {
      state: state.kind,
      items: [{
        key: "contract",
        label: de ? "Laut Vertrag" : "По договору",
        value: de ? "nicht festgelegt" : "не задана",
        tone: "muted",
      }],
    };
  }
  const money = (value: number) => formatMoneyLabel(value, state.currency);
  const items: Array<{ key: string; label: string; value: string; tone: FigureTone; money?: boolean }> = [];
  // Each amount once: a contract or plan equal to the order sum beside it is not repeated.
  if (!sameAmount(orderTotal, state.contract)) {
    items.push({ key: "contract", label: de ? "Laut Vertrag" : "По договору", value: money(state.contract), tone: "default", money: true });
  }
  if (!sameAmount(orderTotal, state.current)) {
    items.push({ key: "planned", label: de ? "Geplant" : "Запланировано", value: money(state.current), tone: "default", money: true });
  }
  items.push(
    state.kind === "over"
      ? { key: "rest", label: de ? "Überschreitung" : "Превышение", value: money(state.overBy), tone: "error", money: true }
      : {
          key: "rest",
          label: de ? "Rest" : "Остаток",
          value: money(state.remaining),
          money: true,
          tone: state.kind === "near" && state.remaining > 0 ? "warning" : "default",
        },
  );
  return { state: state.kind, items };
}

function HeaderFigure({
  label,
  tone = "default",
  children,
}: {
  label: string;
  tone?: FigureTone;
  children: ReactNode;
}) {
  return (
    <dl className="shrink-0 px-1">
      <dt className="text-[10px] font-medium text-muted-foreground">{label}</dt>
      <dd
        className={cn(
          "text-sm font-semibold tabular-nums",
          tone === "muted" && "font-medium text-muted-foreground",
          tone === "warning" && "text-amber-700 dark:text-amber-300",
          tone === "error" && "text-destructive",
          tone === "default" && "text-foreground",
        )}
      >
        {children}
      </dd>
    </dl>
  );
}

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
  /** Opens «Что нужно сделать»: the phases and the open items live only there. */
  onOpenNextSteps: () => void;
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
  onOpenNextSteps,
  onDocumentsChanged,
}: OrderCommandHeaderProps) {
  const budget = useOrderBudget(
    readsOnlyOrderPart ? null : orderDetail.id,
    `${reloadNonce}:${orderDetail.updated_at}`,
  );
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const currentPhaseIndex = orderLifecyclePhaseIndex(orderDetail.phase);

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

  const subjectInitials = initialsOf(detailSubjectName);
  const budgetFigures = readsOnlyOrderPart ? null : orderBudgetFigures(budget, orderDetail.total_estimated, lang);
  const accentStatus = orderDetail.status === "paused" || orderDetail.status === "cancelled";
  // Who paused, completed or cancelled the order, when, and the pause reason (QA T2-33).
  const statusChange = currentStatusChange(orderDetail.status, orderDetail.lifecycle?.status_history);

  return (
    <section
      data-testid="order-command-header"
      className="relative rounded-xl border border-border/70 bg-card shadow-[0_1px_2px_rgba(15,23,42,0.03)]"
    >
      <div className="relative px-4 pt-3">
        {accentStatus ? (
          <span
            className={cn(
              "absolute bottom-3 left-0 top-3 w-1 rounded-r-full",
              orderDetail.status === "cancelled" ? "bg-rose-500" : "bg-amber-500",
            )}
          />
        ) : null}
        <div className={cn("flex min-w-0 flex-wrap items-center gap-3", accentStatus && "pl-2")}>
          <div
            aria-hidden
            className="flex size-10 shrink-0 items-center justify-center rounded-full bg-[var(--brand)] text-[12px] font-semibold text-primary-foreground"
          >
            {subjectInitials || <ClipboardList className="size-4" />}
          </div>
          <div data-testid="order-header-name" className="min-w-[180px] flex-1 sm:min-w-[220px] lg:min-w-[20rem]">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <h1
                className="min-w-0 max-w-full break-words text-xl font-semibold leading-tight tracking-tight text-foreground"
                title={detailSubjectName}
              >
                {detailSubjectName}
              </h1>
              <StatusBadge tone={orderStatusTone(orderDetail.status)}>
                {orderStatusLabel(orderDetail.status)}
              </StatusBadge>
              <StatusBadge tone={orderPhaseTone(orderDetail.phase)}>
                {phaseLabel(orderDetail.phase)}
              </StatusBadge>
            </div>
            <p className="mt-0.5 flex flex-wrap items-baseline gap-x-1.5 text-[12px] text-muted-foreground">
              <span>
                {tx("Заказ", "Auftrag")}{" "}
                <span className="font-mono font-semibold text-foreground">{orderDetail.order_number}</span>
              </span>
              {detailSubjectReference && detailSubjectReference !== detailSubjectLabel ? (
                <span>
                  {"· "}
                  {detailSubjectLabel}{" "}
                  <span className="font-mono text-foreground">{detailSubjectReference}</span>
                </span>
              ) : null}
              <span>
                {"· "}
                {tx("Обновлено", "Aktualisiert")} {formatDateTimeLabel(orderDetail.updated_at)}
              </span>
            </p>
            {statusChange ? (
              <p
                data-testid="order-status-change"
                className={cn(
                  "mt-0.5 break-words text-[12px]",
                  orderDetail.status === "paused"
                    ? "font-medium text-amber-800 dark:text-amber-300"
                    : "text-muted-foreground",
                )}
              >
                {orderDetail.status === "paused"
                  ? tx("На паузе с", "Pausiert seit")
                  : orderDetail.status === "completed"
                    ? tx("Завершён", "Abgeschlossen am")
                    : tx("Отменён", "Storniert am")}{" "}
                {formatDateTimeLabel(statusChange.created_at)}
                {statusChange.changed_by_name ? ` · ${statusChange.changed_by_name}` : ""}
                {orderDetail.status === "paused" && statusChange.note
                  ? ` · ${tx("Причина", "Grund")}: ${statusChange.note}`
                  : ""}
              </p>
            ) : null}
          </div>

          <div className="flex min-w-0 flex-wrap items-start gap-x-5 gap-y-2">
            <HeaderFigure label={tx("Сумма заказа", "Auftragssumme")}>
              <span className="money">{formatMoney(orderDetail.total_estimated)}</span>
            </HeaderFigure>
            <HeaderFigure label={tx("Услуги", "Leistungen")}>{totalServicesCount}</HeaderFigure>
            {budgetFigures ? (
              <div
                data-testid="order-budget-indicator"
                data-state={budgetFigures.state}
                role={budgetFigures.state === "over" ? "status" : undefined}
                title={budget ? orderBudgetSourceText(budget, lang) ?? undefined : undefined}
                className="flex flex-wrap items-start gap-x-5 gap-y-2"
              >
                {budgetFigures.items.map((item) => (
                  <HeaderFigure key={item.key} label={item.label} tone={item.tone}>
                    {item.money ? <span className="money">{item.value}</span> : item.value}
                  </HeaderFigure>
                ))}
              </div>
            ) : null}
          </div>

          <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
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
                        ? tx("Заблокировано", "Blockiert")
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

        {statusError ? (
          <div className="mt-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
            {statusError}
          </div>
        ) : null}
        <div className="pb-3" />
      </div>

      {!readsOnlyOrderPart ? (
        <div className="rounded-b-xl border-t border-border/70 bg-muted/15 px-4 py-2.5">
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2">
            <div className="flex min-w-0 flex-[1_1_16rem] flex-wrap items-center gap-x-2.5 gap-y-1.5">
              {orderNextStep?.kind === "terminal" ? (
                <span className="text-xs text-muted-foreground">
                  {orderNextStep.status === "completed"
                    ? tx("Заказ завершён. Изменение этапов заблокировано.", "Auftrag abgeschlossen. Phasenwechsel gesperrt.")
                    : tx("Заказ отменён.", "Auftrag storniert.")}
                </span>
              ) : (
                <>
                  {orderNextStepBlocked ? (
                    // The open items themselves are listed once, in «Что нужно
                    // сделать» (owner 2026-12-10, QA T8-28): this opens it.
                    <button
                      type="button"
                      data-testid="order-next-steps-open"
                      onClick={onOpenNextSteps}
                      className="group inline-flex min-h-8 max-w-full items-center gap-1.5 rounded-full border border-amber-300/90 bg-amber-50 px-2.5 py-1 text-left text-xs font-medium text-amber-950 transition-colors hover:border-amber-400 hover:bg-amber-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-500 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0 dark:border-amber-800 dark:bg-amber-950/50 dark:text-amber-200"
                    >
                      <AlertTriangle aria-hidden className="size-3.5 shrink-0" />
                      <span>
                        {orderNextStep?.kind === "completion"
                          ? tx(
                              `До завершения: ${orderNextStepReasons.length}`,
                              `Bis zum Abschluss: ${orderNextStepReasons.length}`,
                            )
                          : tx(
                              `Сейчас сделать: ${orderNextStepReasons.length}`,
                              `Jetzt erledigen: ${orderNextStepReasons.length}`,
                            )}
                      </span>
                      <ChevronRight
                        aria-hidden
                        className="size-3 shrink-0 text-amber-700 transition-transform group-hover:translate-x-0.5 dark:text-amber-300"
                      />
                    </button>
                  ) : (
                    <span className="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
                      <CheckCircle2 aria-hidden className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400" />
                      <span>
                        {orderNextStep?.kind === "completion"
                          ? tx("Готово к завершению заказа", "Bereit zum Abschließen")
                          : tx(
                              "Готово к переходу на следующий этап",
                              "Bereit für die nächste Phase",
                            )}
                      </span>
                    </span>
                  )}

                  {currentPhaseIndex >= 0 ? (
                    <span data-testid="order-phase-position" className="text-xs text-muted-foreground">
                      {tx("Этап", "Phase")} {currentPhaseIndex + 1} {tx("из", "von")} {ORDER_LIFECYCLE_PHASES.length}
                    </span>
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
