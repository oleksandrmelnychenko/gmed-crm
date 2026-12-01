import {
  ArrowRight,
  ArrowUpRight,
  CalendarDays,
  CheckCircle2,
  ClipboardCheck,
  FileText,
  LoaderCircle,
  Lock,
  Play,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Banner } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { OrderDetail, OrderExecutionFormState } from "../model/types";
import { OrderAfterVisits } from "./order-after-visits";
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
  selectClassName,
  textareaClassName,
  l,
  arrivalStatusLabel,
  executionStatusLabel,
  issueStatusLabel,
  localizedBlockingReason,
  formatDateTimeLabel,
  onExecutionFormChange,
  onSaveExecutionFlow,
  onAdvancePhase,
  onOpenPlanning,
  onOpenOverview,
  onOpenExecutionChecklist,
  onReload,
}: OrderExecutionWorkspaceProps) {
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
  const medicalTotal = flow.medical_completed + medicalOpen;
  const nonMedicalOpen = (flow.non_medical_open ?? 0) + (flow.concierge_open ?? 0);
  const nonMedicalCompleted = flow.non_medical_completed + flow.concierge_completed;
  const arrivalAutoBacked =
    flow.arrival_status === "pending" &&
    (flow.medical_completed > 0 || flow.non_medical_completed > 0);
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
                        "Заказ ещё на этапе «Выявление потребности». Завершите базовые условия заказа и планирование приёмов.",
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
                {flow.medical_required === false && medicalTotal === 0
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
              <span className="truncate font-mono">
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
                {flow.interpreter_required
                  ? String(flow.approved_interpreter_reports)
                  : l("orders_nicht_erforderlich")}
              </span>
              {flow.interpreter_execution_ready ? (
                <CheckCircle2 aria-hidden="true" className="size-4 text-emerald-600" />
              ) : null}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="flex items-center justify-between gap-1 text-[11px] font-medium text-muted-foreground">
              <span className="truncate">{l("orders_offene_durchfuhrungspunkte")}</span>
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

      {/* Rational Execution Control: arrival, incidents & summary (auto-derived steps need no manual clicks) */}
      <section className="rounded-xl border border-border/70 bg-card p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={ClipboardCheck}>
              {l("orders_steuerung_der_durchfuhrung")}
            </SectionHeading>
          </h3>
          <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted-foreground">
            {flow.arrival_recorded_at ? (
              <span>
                {l("orders_ankunft_erfasst")}:{" "}
                {formatDateTimeLabel(flow.arrival_recorded_at)}
              </span>
            ) : null}
            {flow.medical_completed_at ? (
              <span>
                {l("orders_medizinisch_abgeschlossen")}:{" "}
                {formatDateTimeLabel(flow.medical_completed_at)}
              </span>
            ) : null}
          </div>
        </div>

        <p className="mt-1 text-xs text-muted-foreground">
          {tx(
            "Медицинское, немедицинское и переводческое исполнение фиксируются автоматически по завершённым визитам, консьерж-услугам и отчётам. Вручную отмечайте только прибытие и отклонения.",
            "Medizinische, nicht-medizinische und Dolmetscher-Durchführung werden automatisch aus abgeschlossenen Terminen, Concierge-Services und Berichten ermittelt. Manuell sind nur Ankunft und Abweichungen nötig.",
          )}
        </p>

        {executionError ? (
          <div className="mt-3">
            <Banner tone="error">{executionError}</Banner>
          </div>
        ) : null}

        <fieldset
          disabled={!canManagePhase}
          className="mt-3 space-y-3"
        >
          <div className="grid gap-3 sm:grid-cols-2">
            {/* Arrival 1-click pills */}
            <div className="space-y-1.5">
              <div className="flex items-center justify-between gap-2 text-xs font-medium text-muted-foreground">
                <span>{l("orders_ankunft")}</span>
                {arrivalAutoBacked ? (
                  <span className="text-[11px] font-medium text-emerald-700">
                    {tx("подтверждено визитом", "durch Termin bestätigt")}
                  </span>
                ) : null}
              </div>
              <div className="inline-flex w-full rounded-lg border border-border/70 bg-muted/30 p-0.5" role="group">
                {(["pending", "arrived", "not_required"] as const).map((status) => (
                  <button
                    key={status}
                    type="button"
                    aria-pressed={executionForm.arrivalStatus === status}
                    onClick={() =>
                      onExecutionFormChange((current) => ({
                        ...current,
                        arrivalStatus: status,
                      }))
                    }
                    className={cn(
                      "flex-1 rounded-md px-2 py-1.5 text-xs font-medium transition-colors",
                      executionForm.arrivalStatus === status
                        ? "bg-background text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                  >
                    {arrivalStatusLabel(status)}
                  </button>
                ))}
              </div>
            </div>

            {/* Deviations / incidents 1-click pills (non-blocking unless "monitoring") */}
            <div className="space-y-1.5">
              <div className="text-xs font-medium text-muted-foreground">
                {l("orders_abweichungen")}
              </div>
              <div className="inline-flex w-full rounded-lg border border-border/70 bg-muted/30 p-0.5" role="group">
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
                      "flex-1 rounded-md px-2 py-1.5 text-xs font-medium transition-colors",
                      effectiveIssuePill === status
                        ? status === "monitoring"
                          ? "bg-amber-100 text-amber-900 shadow-xs"
                          : "bg-background text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="grid gap-2 lg:grid-cols-2">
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
            <textarea
              value={executionForm.executionSummary}
              onChange={(event) =>
                onExecutionFormChange((current) => ({
                  ...current,
                  executionSummary: event.target.value,
                }))
              }
              className={cn(textareaClassName, "min-h-16")}
              placeholder={l("orders_ankunft_leistungsumfang_kliniknotizen_ergebnis")}
            />
          </div>

          {/* Optional manual overrides for rare edge cases (e.g., non-medical-only order) */}
          <details className="rounded-lg border border-border/60 bg-muted/15 px-3 py-2">
            <summary className="cursor-pointer text-xs font-medium text-muted-foreground hover:text-foreground">
              {tx(
                "Ручная корректировка статусов исполнения (для нестандартных случаев)",
                "Manuelle Statuskorrektur (für Sonderfälle)",
              )}
            </summary>
            <div className="mt-2.5 grid gap-3 sm:grid-cols-3">
              <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
                <span>{l("orders_medizinische_durchfuhrung")}</span>
                <NativeComboboxSelect
                  aria-label={l("orders_medizinische_durchfuhrung")}
                  value={executionForm.medicalExecutionStatus}
                  onChange={(event) =>
                    onExecutionFormChange((current) => ({
                      ...current,
                      medicalExecutionStatus:
                        event.target.value as OrderExecutionFormState["medicalExecutionStatus"],
                    }))
                  }
                  className={selectClassName}
                >
                  <option value="pending">{executionStatusLabel("pending")}</option>
                  <option value="in_progress">{executionStatusLabel("in_progress")}</option>
                  <option value="completed">{executionStatusLabel("completed")}</option>
                  <option value="not_required">{executionStatusLabel("not_required")}</option>
                </NativeComboboxSelect>
              </label>

              <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
                <span>{l("orders_nicht_medizinische_durchfuhrung")}</span>
                <NativeComboboxSelect
                  aria-label={l("orders_nicht_medizinische_durchfuhrung")}
                  value={executionForm.nonMedicalExecutionStatus}
                  onChange={(event) =>
                    onExecutionFormChange((current) => ({
                      ...current,
                      nonMedicalExecutionStatus:
                        event.target.value as OrderExecutionFormState["nonMedicalExecutionStatus"],
                    }))
                  }
                  className={selectClassName}
                  disabled={!flow.non_medical_required}
                >
                  <option value="not_required">{executionStatusLabel("not_required")}</option>
                  <option value="pending">{executionStatusLabel("pending")}</option>
                  <option value="in_progress">{executionStatusLabel("in_progress")}</option>
                  <option value="completed">{executionStatusLabel("completed")}</option>
                </NativeComboboxSelect>
              </label>

              <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
                <span>{l("orders_dolmetscher_support")}</span>
                <NativeComboboxSelect
                  aria-label={l("orders_dolmetscher_support")}
                  value={executionForm.interpreterServiceStatus}
                  onChange={(event) =>
                    onExecutionFormChange((current) => ({
                      ...current,
                      interpreterServiceStatus:
                        event.target.value as OrderExecutionFormState["interpreterServiceStatus"],
                    }))
                  }
                  className={selectClassName}
                  disabled={!flow.interpreter_required}
                >
                  <option value="not_required">{executionStatusLabel("not_required")}</option>
                  <option value="pending">{executionStatusLabel("pending")}</option>
                  <option value="in_progress">{executionStatusLabel("in_progress")}</option>
                  <option value="completed">{executionStatusLabel("completed")}</option>
                </NativeComboboxSelect>
              </label>
            </div>
          </details>

          <div className="flex flex-wrap items-center justify-end gap-2">
            {executionDirty ? (
              <span className="text-xs font-medium text-amber-700 dark:text-amber-400">
                {tx("Есть несохранённые изменения", "Ungespeicherte Änderungen")}
              </span>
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
              {l("orders_durchfuhrungsstand_speichern")}
            </Button>
          </div>
        </fieldset>
      </section>
    </div>
  );
}
