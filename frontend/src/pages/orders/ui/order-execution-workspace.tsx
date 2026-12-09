import { useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  ArrowUpRight,
  CalendarDays,
  CheckCircle2,
  FileText,
  LoaderCircle,
  Lock,
  Play,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { interpreterReportsTile } from "../model/order-after-visits";
import type { OrderDetail, OrderExecutionFormState } from "../model/types";
import { OrderAfterVisits, type VisitClinicInvoiceTarget } from "./order-after-visits";
import { OrderConciergeServicesList } from "./order-concierge-services";

export type OrderExecutionWorkspaceProps = {
  orderDetail: OrderDetail;
  lang: Lang;
  reloadNonce: number;
  executionReadinessApplicable: boolean;
  canManagePhase: boolean;
  canEditAfterVisits: boolean;
  canCompleteVisits: boolean;
  orderStepsLocked: boolean;
  phaseSaving?: boolean;
  nextPhase?: string | null;
  nextPhaseBlocked?: boolean;
  nextPhaseBlockingReasons?: string[];
  detailPatientId: string | null;
  detailAppointmentsHref: string;
  detailDocumentsHref: string;
  executionForm: OrderExecutionFormState;
  executionBusy: boolean;
  executionDirty: boolean;
  executionError: string | null;
  selectClassName: string;
  textareaClassName: string;
  l: (key: string, values?: Record<string, string | number>) => string;
  arrivalStatusLabel: (status: string) => string;
  executionStatusLabel: (status: string) => string;
  issueStatusLabel: (status: string) => string;
  localizedBlockingReason: (reason: string) => string;
  formatDateTimeLabel: (value: string | null | undefined) => string;
  onExecutionFormChange: (
    updater: (current: OrderExecutionFormState) => OrderExecutionFormState,
  ) => void;
  onSaveExecutionFlow: () => void;
  onAdvancePhase?: () => void;
  onOpenPlanning?: () => void;
  onOpenOverview?: () => void;
  onOpenExecutionChecklist?: () => void;
  onUploadClinicInvoice?: (visit: VisitClinicInvoiceTarget) => void;
  onReload: () => void;
};

export function OrderExecutionWorkspace({
  orderDetail,
  lang,
  reloadNonce,
  executionReadinessApplicable,
  canManagePhase,
  canEditAfterVisits,
  canCompleteVisits,
  orderStepsLocked,
  phaseSaving = false,
  nextPhase = null,
  nextPhaseBlocked = false,
  nextPhaseBlockingReasons = [],
  detailPatientId,
  detailAppointmentsHref,
  detailDocumentsHref,
  executionForm,
  executionBusy,
  executionDirty,
  executionError,
  textareaClassName,
  l,
  issueStatusLabel,
  localizedBlockingReason,
  onExecutionFormChange,
  onSaveExecutionFlow,
  onAdvancePhase,
  onOpenPlanning,
  onOpenOverview,
  onOpenExecutionChecklist,
  onUploadClinicInvoice,
  onReload,
}: OrderExecutionWorkspaceProps) {
  const [deviationOpen, setDeviationOpen] = useState(false);
  const flow = orderDetail.execution_flow;
  if (!flow) return null;

  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const canStartExecutionNow =
    !executionReadinessApplicable &&
    nextPhase === "execution" &&
    !nextPhaseBlocked &&
    canManagePhase &&
    !orderStepsLocked &&
    Boolean(onAdvancePhase);
  const canAdvanceToClosureNow =
    executionReadinessApplicable &&
    flow.closure_ready &&
    nextPhase === "closure" &&
    !nextPhaseBlocked &&
    canManagePhase &&
    !orderStepsLocked &&
    Boolean(onAdvancePhase);

  const medicalOpen = flow.medical_open ?? 0;
  const medicalTotal = (flow.medical_completed ?? 0) + medicalOpen;
  const nonMedicalOpen = (flow.non_medical_open ?? 0) + (flow.concierge_open ?? 0);
  const interpreterReports = interpreterReportsTile(flow);
  const nonMedicalCompleted = flow.non_medical_completed + flow.concierge_completed;
  // The server leaves the medical visit counts out for roles without medical
  // access (billing): no «null» in the tile (QA T2-17).
  const medicalCountsHidden = flow.medical_completed == null;
  const hasActiveDeviation =
    flow.issue_status === "monitoring" || executionForm.issueStatus === "monitoring";
  const showDeviationPanel =
    deviationOpen || hasActiveDeviation || executionDirty || Boolean(executionError);
  const effectiveIssuePill: "not_required" | "monitoring" | "resolved" =
    executionForm.issueStatus === "monitoring"
      ? "monitoring"
      : executionForm.issueStatus === "resolved"
        ? "resolved"
        : "not_required";

  return (
    <div data-testid="order-execution-workspace" className="space-y-3">
      {/* Phase-entry guide when the order has not entered execution yet (explains the lock) */}
      {!executionReadinessApplicable ? (
        <section
          data-testid="order-execution-locked-guide"
          className={cn(
            "rounded-xl border p-4",
            canStartExecutionNow
              ? "border-emerald-200 bg-emerald-50/60 dark:border-emerald-900 dark:bg-emerald-950/30"
              : "border-amber-200 bg-amber-50/50 dark:border-amber-900 dark:bg-amber-950/25",
          )}
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="min-w-0 space-y-1">
              <div className="flex items-center gap-2 text-sm font-semibold text-foreground">
                <Lock aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                {canStartExecutionNow
                  ? tx(
                      "Планирование готово — можно открыть этап «Исполнение»",
                      "Planung abgeschlossen – Phase „Durchführung“ kann gestartet werden",
                    )
                  : tx(
                      "Этап «Исполнение» ещё не открыт",
                      "Phase „Durchführung“ ist noch nicht geöffnet",
                    )}
              </div>
              <p className="text-xs leading-5 text-muted-foreground">
                {canStartExecutionNow
                  ? tx(
                      "Все условия планирования выполнены. Нажмите «Начать исполнение», чтобы разблокировать отметку визитов и контроль исполнения.",
                      "Alle Planungsvoraussetzungen sind erfüllt. Starten Sie die Durchführung, um Termine abzuschließen und die Ausführung zu steuern.",
                    )
                  : orderDetail.phase === "discovery"
                    ? tx(
                        "Заказ ещё на этапе «Уточнение потребности». Завершите базовые условия заказа и планирование приёмов.",
                        "Der Auftrag befindet sich noch in der Phase „Bedarfsklärung“. Schließen Sie zuerst die Grundbedingungen und die Terminplanung ab.",
                      )
                    : tx(
                        "Завершите оставшиеся пункты подготовки, после чего откроется этап «Исполнение»:",
                        "Schließen Sie die offenen Vorbereitungspunkte ab, um die Phase „Durchführung“ freizuschalten:",
                      )}
              </p>
              {!canStartExecutionNow && nextPhaseBlockingReasons.length > 0 ? (
                <ul className="mt-1.5 space-y-0.5 text-xs text-amber-900 dark:text-amber-200">
                  {nextPhaseBlockingReasons.map((reason) => (
                    <li key={reason}>• {localizedBlockingReason(reason)}</li>
                  ))}
                </ul>
              ) : null}
            </div>
            <div className="flex shrink-0 flex-wrap items-center gap-2">
              {canStartExecutionNow ? (
                <Button
                  type="button"
                  size="sm"
                  data-testid="order-execution-start-phase"
                  disabled={phaseSaving}
                  onClick={onAdvancePhase}
                >
                  {phaseSaving ? (
                    <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                  ) : (
                    <Play className="mr-1.5 size-3.5" />
                  )}
                  {tx("Начать исполнение", "Durchführung starten")}
                  <ArrowRight className="ml-1 size-3.5" />
                </Button>
              ) : orderDetail.phase === "discovery" && onOpenOverview ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={onOpenOverview}
                >
                  {tx("Обзор и условия", "Übersicht & Konditionen")}
                  <ArrowRight className="ml-1 size-3.5" />
                </Button>
              ) : onOpenPlanning ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={onOpenPlanning}
                >
                  {tx("Перейти в «План и приёмы»", "Zu „Plan & Termine“")}
                  <ArrowRight className="ml-1 size-3.5" />
                </Button>
              ) : null}
            </div>
          </div>
        </section>
      ) : null}

      {/* Header & live counters */}
      <section className="rounded-xl border border-border/70 bg-card p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-sm font-semibold text-foreground">
              <SectionHeading icon={Play}>
                {tx("Визиты и исполнение", "Termine & Durchführung")}
              </SectionHeading>
            </h2>
            <Badge
              variant="outline"
              className={cn(
                "rounded-full",
                !executionReadinessApplicable
                  ? "border-border bg-muted/50 text-muted-foreground"
                  : flow.closure_ready
                    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                    : "border-amber-200 bg-amber-50 text-amber-700",
              )}
            >
              {!executionReadinessApplicable
                ? tx("Ожидает старта этапа", "Wartet auf Phasenstart")
                : flow.closure_ready
                  ? l("orders_bereit")
                  : l("orders_blockiert")}
            </Badge>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {canManagePhase && !orderStepsLocked ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                data-testid="order-execution-deviation-toggle"
                onClick={() => setDeviationOpen((current) => !current)}
                className={cn(
                  hasActiveDeviation
                    ? "border-amber-300 bg-amber-50 text-amber-900 hover:bg-amber-100 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200"
                    : "",
                )}
              >
                <AlertTriangle className="size-3.5" />
                {hasActiveDeviation
                  ? tx("Отклонение на контроле", "Abweichung aktiv")
                  : executionForm.deviationNote.trim()
                    ? tx("Отклонение и заметка", "Abweichung & Notiz")
                    : tx("Зафиксировать отклонение", "Abweichung melden")}
              </Button>
            ) : null}
            {detailAppointmentsHref ? (
              <StaffLink
                to={detailAppointmentsHref}
                data-slot="button"
                data-variant="outline"
                data-size="sm"
                className={buttonVariants({ variant: "outline", size: "sm" })}
              >
                <CalendarDays className="size-3.5" />
                {tx("Календарь заказа", "Auftragskalender")}
                <ArrowUpRight className="size-3.5" />
              </StaffLink>
            ) : null}
            {detailDocumentsHref ? (
              <StaffLink
                to={detailDocumentsHref}
                data-slot="button"
                data-variant="outline"
                data-size="sm"
                className={buttonVariants({ variant: "outline", size: "sm" })}
              >
                <FileText className="size-3.5" />
                {l("orders_dokumente")}
              </StaffLink>
            ) : null}
          </div>
        </div>

        {/* Live execution counters tied to real appointments, services & checklist */}
        <dl className="mt-3 grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {tx("Медицинские приёмы", "Medizinische Termine")}
            </dt>
            <dd className="mt-0.5 flex items-center justify-between gap-2 font-mono text-sm font-semibold text-foreground">
              <span>
                {medicalCountsHidden
                  ? "—"
                  : flow.medical_required === false && medicalTotal === 0
                  ? l("orders_nicht_erforderlich")
                  : medicalTotal > 0
                    ? `${flow.medical_completed} / ${medicalTotal}`
                    : `${flow.medical_completed} (${flow.delivered_leistungen})`}
              </span>
              {flow.medical_execution_ready ? (
                <CheckCircle2 aria-hidden="true" className="size-4 text-emerald-600" />
              ) : null}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {tx("Немедицинские и консьерж", "Nicht-med. & Concierge")}
            </dt>
            <dd className="mt-0.5 flex items-center justify-between gap-2 text-sm font-semibold text-foreground">
              <span className="min-w-0 break-words font-mono">
                {!flow.non_medical_required && nonMedicalCompleted === 0 && nonMedicalOpen === 0
                  ? l("orders_nicht_erforderlich")
                  : `${nonMedicalCompleted} / ${nonMedicalCompleted + nonMedicalOpen}`}
              </span>
              {flow.non_medical_execution_ready ? (
                <CheckCircle2 aria-hidden="true" className="size-4 shrink-0 text-emerald-600" />
              ) : null}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {tx("Отчёты переводчика", "Dolmetscherberichte")}
            </dt>
            <dd className="mt-0.5 flex items-center justify-between gap-2 font-mono text-sm font-semibold text-foreground">
              <span>
                {interpreterReports.kind === "not_required"
                  ? l("orders_nicht_erforderlich")
                  : interpreterReports.visits != null
                    ? `${interpreterReports.approved} / ${interpreterReports.visits}`
                    : String(interpreterReports.approved)}
              </span>
              {flow.interpreter_execution_ready ? (
                <CheckCircle2 aria-hidden="true" className="size-4 text-emerald-600" />
              ) : null}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="flex items-start justify-between gap-1 text-[11px] font-medium text-muted-foreground">
              <span className="min-w-0 break-words">{l("orders_offene_durchfuhrungspunkte")}</span>
              {onOpenExecutionChecklist ? (
                <button
                  type="button"
                  data-testid="order-execution-open-checklist"
                  onClick={onOpenExecutionChecklist}
                  className="inline-flex shrink-0 items-center gap-0.5 text-[11px] font-medium text-primary hover:underline"
                >
                  {tx("Задачи", "Aufgaben")}
                  <ArrowUpRight className="size-3" />
                </button>
              ) : null}
            </dt>
            <dd className="mt-0.5 flex items-center justify-between gap-2 font-mono text-sm font-semibold text-foreground">
              <span>{flow.open_execution_checklist_count}</span>
              {flow.execution_checklist_ready ? (
                <CheckCircle2 aria-hidden="true" className="size-4 text-emerald-600" />
              ) : null}
            </dd>
          </div>
        </dl>

        {executionReadinessApplicable ? (
          flow.blocking_reasons.length > 0 ? (
            <div className="mt-3 flex flex-wrap items-start justify-between gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-xs text-amber-900">
              <div className="min-w-0">
                <div className="font-semibold">
                  {l("orders_blocker_aus_der_durchfuhrung")}
                </div>
                <ul className="mt-1 space-y-0.5">
                  {flow.blocking_reasons.map((reason) => (
                    <li key={reason}>• {localizedBlockingReason(reason)}</li>
                  ))}
                </ul>
              </div>
              {flow.open_execution_checklist_count > 0 && onOpenExecutionChecklist ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 shrink-0 bg-background text-xs"
                  onClick={onOpenExecutionChecklist}
                >
                  {tx("Открыть чеклист", "Checkliste öffnen")}
                  <ArrowRight className="ml-1 size-3.5" />
                </Button>
              ) : null}
            </div>
          ) : (
            <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-800">
              <span className="flex items-center gap-2">
                <CheckCircle2 className="size-4 shrink-0" />
                {l("orders_durchfuhrungsnachweise_und_operative_ubergabe_sind_fur_d")}
              </span>
              {canAdvanceToClosureNow ? (
                <Button
                  type="button"
                  size="sm"
                  data-testid="order-execution-advance-closure"
                  disabled={phaseSaving}
                  onClick={onAdvancePhase}
                  className="h-7 text-xs"
                >
                  {phaseSaving ? (
                    <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                  ) : null}
                  {tx("Перейти к закрытию", "Zum Abschluss")}
                  <ArrowRight className="ml-1 size-3.5" />
                </Button>
              ) : null}
            </div>
          )
        ) : null}

        {showDeviationPanel ? (
          <fieldset
            disabled={!canManagePhase || orderStepsLocked}
            data-testid="order-execution-deviation-panel"
            className="mt-3 space-y-2.5 rounded-lg border border-border/70 bg-muted/20 p-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-semibold text-foreground">
                {l("orders_abweichungen")}
              </span>
              <div
                className="inline-flex rounded-lg border border-border/70 bg-background p-0.5"
                role="group"
              >
                {(
                  [
                    ["not_required", tx("Без отклонений", "Keine Abweichungen")],
                    ["monitoring", issueStatusLabel("monitoring")],
                    ["resolved", issueStatusLabel("resolved")],
                  ] as const
                ).map(([status, label]) => (
                  <button
                    key={status}
                    type="button"
                    aria-pressed={effectiveIssuePill === status}
                    onClick={() =>
                      onExecutionFormChange((current) => {
                        if (status === "not_required" && current.issueStatus === "pending") {
                          return current;
                        }
                        return { ...current, issueStatus: status };
                      })
                    }
                    className={cn(
                      "rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                      effectiveIssuePill === status
                        ? status === "monitoring"
                          ? "bg-amber-100 text-amber-900 shadow-xs"
                          : "bg-muted text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>

            {executionError ? <Banner tone="error">{executionError}</Banner> : null}

            <textarea
              value={executionForm.deviationNote}
              onChange={(event) =>
                onExecutionFormChange((current) => ({
                  ...current,
                  deviationNote: event.target.value,
                }))
              }
              className={cn(textareaClassName, "min-h-16")}
              placeholder={l("orders_notiz_zu_abweichung_oder_offenem_operativen_detail")}
            />

            <div className="flex flex-wrap items-center justify-end gap-2">
              {executionDirty ? (
                <span className="text-xs font-medium text-amber-700 dark:text-amber-400">
                  {tx("Есть несохранённые изменения", "Ungespeicherte Änderungen")}
                </span>
              ) : null}
              {!hasActiveDeviation && !executionDirty ? (
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  onClick={() => setDeviationOpen(false)}
                >
                  {tx("Свернуть", "Schließen")}
                </Button>
              ) : null}
              <Button
                type="button"
                size="sm"
                onClick={onSaveExecutionFlow}
                disabled={executionBusy || !executionDirty || orderStepsLocked}
              >
                {executionBusy ? (
                  <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                ) : null}
                {tx("Сохранить", "Speichern")}
              </Button>
            </div>
          </fieldset>
        ) : null}
      </section>

      {/* PRIMARY LIVE VISITS BOARD */}
      {detailPatientId ? (
        <OrderAfterVisits
          key={orderDetail.id}
          orderId={orderDetail.id}
          patientId={detailPatientId}
          lang={lang}
          reloadNonce={reloadNonce}
          canEdit={canEditAfterVisits}
          includeUpcoming
          canCompleteVisits={canCompleteVisits && !orderStepsLocked}
          appointmentsHref={detailAppointmentsHref}
          orderRequiresInterpreter={
            orderDetail.planning_preparation?.interpreter_required ??
            flow.interpreter_required
          }
          onUploadClinicInvoice={onUploadClinicInvoice}
          onChanged={onReload}
        />
      ) : (
        <section className="rounded-xl border border-dashed border-border bg-muted/20 px-4 py-4 text-xs text-muted-foreground">
          {tx(
            "Список визитов станет доступен после конвертации лида в пациента.",
            "Die Terminübersicht ist nach der Konvertierung des Leads zum Patienten verfügbar.",
          )}
        </section>
      )}

      {/* Concierge services & Work Center tasks block */}
      {detailPatientId ? (
        <section className="rounded-xl border border-border/70 bg-card p-4">
          <OrderConciergeServicesList
            orderId={orderDetail.id}
            patientId={detailPatientId}
            lang={lang}
            reloadNonce={reloadNonce}
          />
        </section>
      ) : null}
    </div>
  );
}
