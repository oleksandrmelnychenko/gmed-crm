import {
  ArrowUpRight,
  CalendarDays,
  CheckCircle2,
  ClipboardCheck,
  FileText,
  LoaderCircle,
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
  onReload,
}: OrderExecutionWorkspaceProps) {
  const flow = orderDetail.execution_flow;
  if (!flow) return null;

  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <div data-testid="order-execution-workspace" className="space-y-3">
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
                ? l("orders_nicht_verfugbar")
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

        {/* Live execution counters tied to real appointments & services */}
        <dl className="mt-3 grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {tx("Завершено приёмов / услуг", "Abgeschlossene Termine / Leist.")}
            </dt>
            <dd className="mt-0.5 font-mono text-sm font-semibold text-foreground">
              {flow.medical_completed} / {flow.delivered_leistungen}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {tx("Утверждено отчётов переводчика", "Freigegebene Dolmetscherberichte")}
            </dt>
            <dd className="mt-0.5 font-mono text-sm font-semibold text-foreground">
              {flow.interpreter_required
                ? String(flow.approved_interpreter_reports)
                : l("orders_nicht_erforderlich")}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {l("orders_durchfuhrungsdokumente")}
            </dt>
            <dd className="mt-0.5 font-mono text-sm font-semibold text-foreground">
              {flow.execution_documents}
            </dd>
          </div>
          <div className="rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
            <dt className="text-[11px] font-medium text-muted-foreground">
              {l("orders_offene_durchfuhrungspunkte")}
            </dt>
            <dd className="mt-0.5 font-mono text-sm font-semibold text-foreground">
              {flow.open_execution_checklist_count}
            </dd>
          </div>
        </dl>

        {executionReadinessApplicable ? (
          flow.blocking_reasons.length > 0 ? (
            <div className="mt-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-xs text-amber-900">
              <div className="font-semibold">
                {l("orders_blocker_aus_der_durchfuhrung")}
              </div>
              <ul className="mt-1 space-y-0.5">
                {flow.blocking_reasons.map((reason) => (
                  <li key={reason}>• {localizedBlockingReason(reason)}</li>
                ))}
              </ul>
            </div>
          ) : (
            <div className="mt-3 flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-800">
              <CheckCircle2 className="size-4 shrink-0" />
              {l("orders_durchfuhrungsnachweise_und_operative_ubergabe_sind_fur_d")}
            </div>
          )
        ) : null}
      </section>

      {/* PRIMARY LIVE VISITS BOARD (moved out of Planning!) */}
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

      {/* Concierge services block */}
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

      {/* Compact Execution Confirmation & Incidents */}
      <section className="rounded-xl border border-border/70 bg-card p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={ClipboardCheck}>
              {l("orders_steuerung_der_durchfuhrung")}
            </SectionHeading>
          </h3>
          {flow.arrival_recorded_at || flow.medical_completed_at ? (
            <div className="flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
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
          ) : null}
        </div>

        {executionError ? (
          <div className="mt-3">
            <Banner tone="error">{executionError}</Banner>
          </div>
        ) : null}

        <fieldset
          disabled={!canManagePhase}
          className="mt-3 grid gap-3 sm:grid-cols-2 lg:grid-cols-3"
        >
          <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
            <span>{l("orders_ankunft")}</span>
            <NativeComboboxSelect
              aria-label={l("orders_ankunft")}
              value={executionForm.arrivalStatus}
              onChange={(event) =>
                onExecutionFormChange((current) => ({
                  ...current,
                  arrivalStatus:
                    event.target.value as OrderExecutionFormState["arrivalStatus"],
                }))
              }
              className={selectClassName}
            >
              <option value="pending">{arrivalStatusLabel("pending")}</option>
              <option value="arrived">{arrivalStatusLabel("arrived")}</option>
              <option value="not_required">{arrivalStatusLabel("not_required")}</option>
            </NativeComboboxSelect>
          </label>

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

          <label className="grid min-w-0 content-start gap-1 text-xs font-medium text-muted-foreground">
            <span>{l("orders_abweichungen")}</span>
            <NativeComboboxSelect
              aria-label={l("orders_abweichungen")}
              value={executionForm.issueStatus}
              onChange={(event) =>
                onExecutionFormChange((current) => ({
                  ...current,
                  issueStatus:
                    event.target.value as OrderExecutionFormState["issueStatus"],
                }))
              }
              className={selectClassName}
            >
              <option value="pending">{issueStatusLabel("pending")}</option>
              <option value="monitoring">{issueStatusLabel("monitoring")}</option>
              <option value="resolved">{issueStatusLabel("resolved")}</option>
              <option value="not_required">{issueStatusLabel("not_required")}</option>
            </NativeComboboxSelect>
          </label>

          <div className="grid gap-2 sm:col-span-2 lg:col-span-3 lg:grid-cols-2">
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

          <div className="flex justify-end sm:col-span-2 lg:col-span-3">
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
