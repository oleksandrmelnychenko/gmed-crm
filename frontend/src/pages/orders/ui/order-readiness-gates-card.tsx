import { useState } from "react";
import {
  ArrowUpRight,
  Banknote,
  FileSignature,
  LoaderCircle,
  PackageCheck,
  ShieldCheck,
  Wallet,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";
import { paymentStatusLabel } from "@/lib/payment-status";
import { cn } from "@/lib/utils";

import { statusClassName } from "../appearance/status-appearance";
import {
  prepaymentGateAmount,
  READINESS_GATES_ANCHOR_ID,
  SIGNATURE_RESET_REASON,
} from "../model/blocking-reasons";
import type { OrderDetail, OrderProcessGateFormState } from "../model/types";

export type OrderReadinessGatesCardProps = {
  orderDetail: OrderDetail;
  lang: Lang;
  processGateReadinessApplicable: boolean;
  signatureResetPending: boolean;
  detailRequiresPatient: boolean;
  detailDocumentsHref: string;
  canManageDebt: boolean;
  canManagePhase: boolean;
  processGateForm: OrderProcessGateFormState;
  processGateBusy: boolean;
  packageCoverageDirty: boolean;
  processGateError: string | null;
  selectClassName: string;
  textareaClassName: string;
  l: (key: string) => string;
  debtStatusLabel: (status: string) => string;
  packageCoverageLabel: (status: string) => string;
  localizedBlockingReason: (reason: string) => string;
  formatMoney: (value: unknown, currency?: string) => string;
  formatDateLabel: (value: string | null | undefined) => string;
  formatDateTimeLabel: (value: string | null | undefined) => string;
  onOpenDebtManagement: () => void;
  onOpenCommercialInvoices: () => void;
  onProcessGateFormChange: (
    updater: (current: OrderProcessGateFormState) => OrderProcessGateFormState,
  ) => void;
  onSavePackageCoverage: () => void;
};

export function OrderReadinessGatesCard({
  orderDetail,
  lang,
  processGateReadinessApplicable,
  signatureResetPending,
  detailRequiresPatient,
  detailDocumentsHref,
  canManageDebt,
  canManagePhase,
  processGateForm,
  processGateBusy,
  packageCoverageDirty,
  processGateError,
  selectClassName,
  textareaClassName,
  l,
  debtStatusLabel,
  packageCoverageLabel,
  localizedBlockingReason,
  formatMoney,
  formatDateLabel,
  formatDateTimeLabel,
  onOpenDebtManagement,
  onOpenCommercialInvoices,
  onProcessGateFormChange,
  onSavePackageCoverage,
}: OrderReadinessGatesCardProps) {
  const gates = orderDetail.process_gates;
  const [packageCoverageOpen, setPackageCoverageOpen] = useState(false);
  if (!gates) return null;

  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const debtStatus = gates.debt_management?.effective_status ?? "not_required";
  const paymentTracking = gates.payment_tracking;
  const needsAdvanceAction = Boolean(
    paymentTracking &&
      paymentTracking.status !== "paid" &&
      paymentTracking.status !== "not_required",
  );
  const activeBlockingReasons =
    processGateReadinessApplicable || signatureResetPending
      ? gates.blocking_reasons.filter(
          (reason) =>
            processGateReadinessApplicable || reason === SIGNATURE_RESET_REASON,
        )
      : [];
  // A cancelled order awaits no signatures: a neutral «not signed» (QA T2-37).
  const orderCancelled = orderDetail.status === "cancelled";
  const unsignedLabel = orderCancelled ? tx("не подписано", "nicht signiert") : tx("ожидается", "offen");
  const unsignedClassName = orderCancelled
    ? "text-muted-foreground"
    : "text-amber-700 dark:text-amber-400";

  return (
    <section
      id={READINESS_GATES_ANCHOR_ID}
      data-testid="order-readiness-gates"
      className="scroll-mt-4 rounded-xl border border-border/70 bg-card p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-foreground">
          <SectionHeading icon={ShieldCheck}>
            {tx("Условия допуска и готовность", "Freigaben & Voraussetzungen")}
          </SectionHeading>
        </h2>
        {/* No «Недоступен» beside a working section: outside its phase the
            badge is left out (QA T2-16). */}
        {processGateReadinessApplicable || signatureResetPending ? (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full",
              gates.execution_ready && !signatureResetPending
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-rose-200 bg-rose-50 text-rose-700",
            )}
          >
            {signatureResetPending
              ? l("orders_blockiert")
              : gates.execution_ready
                ? l("orders_bereit")
                : l("orders_blockiert")}
          </Badge>
        ) : null}
      </div>

      {/* 4 compact readiness tiles */}
      <div className="mt-3 grid gap-2.5 sm:grid-cols-2 xl:grid-cols-4">
        {/* 1. Signatures & Execution Gate */}
        <div className="flex flex-col justify-between gap-2 rounded-lg border border-border/70 bg-muted/15 p-3">
          <div className="space-y-1">
            <div className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <FileSignature className="size-3.5 shrink-0" />
              {tx("Подписи и допуск", "Unterschriften & Freigabe")}
            </div>
            <p className="text-xs font-semibold text-foreground">
              {tx("Пациент", "Patient")}:{" "}
              <span
                className={
                  orderDetail.signed_patient
                    ? "text-emerald-700 dark:text-emerald-400"
                    : unsignedClassName
                }
              >
                {orderDetail.signed_patient ? tx("подписано", "signiert") : unsignedLabel}
              </span>
              {" · GMED: "}
              <span
                className={
                  orderDetail.signed_agency
                    ? "text-emerald-700 dark:text-emerald-400"
                    : unsignedClassName
                }
              >
                {orderDetail.signed_agency ? tx("подписано", "signiert") : unsignedLabel}
              </span>
            </p>
          </div>
          {detailDocumentsHref ? (
            <StaffLink
              to={detailDocumentsHref}
              className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
            >
              {tx("Документы на подпись", "Dokumente öffnen")}
              <ArrowUpRight className="size-3" />
            </StaffLink>
          ) : null}
        </div>

        {/* 2. Prepayment / Advance invoice */}
        <div className="flex flex-col justify-between gap-2 rounded-lg border border-border/70 bg-muted/15 p-3">
          <div className="space-y-1">
            <div className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <Banknote className="size-3.5 shrink-0" />
              {tx("Предоплата", "Vorauszahlung")}
            </div>
            {paymentTracking ? (
              <p className="text-xs font-semibold text-foreground">
                {paymentStatusLabel(paymentTracking.status, lang)} ·{" "}
                <span className="font-mono tabular-nums">
                  {formatMoney(
                    prepaymentGateAmount(paymentTracking),
                    paymentTracking.currency,
                  )}
                </span>
                {paymentTracking.due_at ? (
                  <span className="block font-normal text-muted-foreground">
                    {tx("до", "bis")} {formatDateLabel(paymentTracking.due_at)}
                  </span>
                ) : null}
              </p>
            ) : (
              <p className="text-xs text-muted-foreground">
                {tx("Не предусмотрена", "Nicht erforderlich")}
              </p>
            )}
          </div>
          {needsAdvanceAction && !detailRequiresPatient ? (
            <button
              type="button"
              onClick={onOpenCommercialInvoices}
              className="inline-flex items-center gap-1 text-left text-xs font-medium text-primary hover:underline"
            >
              {tx("Счета и аванс по заказу", "Rechnungen & Anzahlung")}
              <ArrowUpRight className="size-3" />
            </button>
          ) : null}
        </div>

        {/* 3. Debt management */}
        <div className="flex flex-col justify-between gap-2 rounded-lg border border-border/70 bg-muted/15 p-3">
          <div className="space-y-1">
            <div className="flex items-center justify-between gap-1 text-xs font-medium text-muted-foreground">
              <span className="inline-flex items-center gap-1.5">
                <Wallet className="size-3.5 shrink-0" />
                {tx("Долги и оплаты", "Forderungen")}
              </span>
              <Badge
                variant="outline"
                className={cn(
                  "rounded-full px-2 py-0 text-[10px]",
                  statusClassName(debtStatus),
                )}
              >
                {debtStatusLabel(debtStatus)}
              </Badge>
            </div>
            <p className="text-xs text-foreground">
              {gates.debt_management?.attention_reason
                ? localizedBlockingReason(gates.debt_management.attention_reason)
                : gates.overdue_invoice_count > 0
                  ? <>
                      {l("orders_uberfallige_rechnung_en")}: {gates.overdue_invoice_count} ·{" "}
                      <span className="money">
                        {formatMoney(
                          gates.debt_management?.outstanding_balance ??
                            gates.outstanding_balance ??
                            0,
                        )}
                      </span>
                    </>
                  : l("orders_keine_uberfalligen_forderungen")}
            </p>
          </div>
          {canManageDebt && !detailRequiresPatient ? (
            <button
              type="button"
              onClick={onOpenDebtManagement}
              className="inline-flex items-center gap-1 text-left text-xs font-medium text-primary hover:underline"
            >
              {tx("Управлять контролем долгов", "Forderungsstatus bearbeiten")}
              <ArrowUpRight className="size-3" />
            </button>
          ) : null}
        </div>

        {/* 4. Package coverage */}
        <div className="flex flex-col justify-between gap-2 rounded-lg border border-border/70 bg-muted/15 p-3">
          <div className="space-y-1">
            <div className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <PackageCheck className="size-3.5 shrink-0" />
              {l("orders_paketdeckung")}
            </div>
            <p className="text-xs font-semibold text-foreground">
              {packageCoverageLabel(gates.package_coverage_status)}
            </p>
            {gates.package_coverage_note ? (
              <p className="line-clamp-2 text-[11px] text-muted-foreground">
                {gates.package_coverage_note}
              </p>
            ) : null}
          </div>
        </div>
      </div>

      {activeBlockingReasons.length > 0 ? (
        <div className="mt-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2.5 text-xs text-rose-800 dark:border-rose-900/60 dark:bg-rose-950/40 dark:text-rose-200">
          <div className="font-semibold">{l("orders_blockierende_grunde")}</div>
          <ul className="mt-1 space-y-1">
            {activeBlockingReasons.map((reason) => (
              <li key={reason}>
                {reason === "Order signatures are still incomplete" && detailDocumentsHref ? (
                  <StaffLink to={detailDocumentsHref} className="underline-offset-2 hover:underline">
                    • {localizedBlockingReason(reason)}
                  </StaffLink>
                ) : (
                  <>• {localizedBlockingReason(reason)}</>
                )}
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      {processGateError ? (
        <div className="mt-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
          {processGateError}
        </div>
      ) : null}

      {detailRequiresPatient ? (
        <div className="mt-3 rounded-lg border border-dashed border-border bg-muted/20 px-3 py-3 text-xs">
          <div className="font-semibold text-foreground">
            {tx("Пациент ещё не создан", "Patient wurde noch nicht angelegt")}
          </div>
          <p className="mt-1 text-muted-foreground">
            {tx(
              "Процессные статусы пациента станут доступны после конвертации лида.",
              "Patientenbezogene Prozessfreigaben werden nach der Konvertierung des Leads verfügbar.",
            )}
          </p>
        </div>
      ) : (
        <div className="mt-3 space-y-2.5">
          {/* Collapsible debt details when debt is active or has note */}
          {(gates.overdue_invoice_count > 0 ||
            debtStatus !== "not_required" ||
            gates.debt_management?.note) ? (
            <details className="rounded-lg border border-border/70 bg-background">
              <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-3 py-2 text-xs font-medium text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                <span>
                  {l("orders_debt_management")} · {debtStatusLabel(debtStatus)}
                </span>
                {canManageDebt ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-7 rounded-md px-2 text-xs"
                    onClick={(event) => {
                      event.preventDefault();
                      onOpenDebtManagement();
                    }}
                  >
                    {tx("Редактировать", "Bearbeiten")}
                  </Button>
                ) : null}
              </summary>
              <dl className="grid gap-x-4 gap-y-2 border-t border-border/60 px-3 py-2.5 text-xs sm:grid-cols-2 lg:grid-cols-4">
                <div>
                  <dt className="text-muted-foreground">{l("orders_owner")}</dt>
                  <dd className="font-medium text-foreground">
                    {gates.debt_management?.owner_name ?? l("orders_nicht_zugewiesen")}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">{l("orders_uberfallig_2")}</dt>
                  <dd className="font-mono font-semibold text-foreground">
                    {gates.overdue_invoice_count}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">{l("orders_open_balance")}</dt>
                  <dd className="font-mono font-semibold text-foreground">
                    {formatMoney(
                      gates.debt_management?.outstanding_balance ??
                        gates.outstanding_balance ??
                        0,
                    )}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">{l("orders_nachstes_review")}</dt>
                  <dd className="text-foreground">
                    {formatDateTimeLabel(gates.debt_management?.next_review_at)}
                  </dd>
                </div>
                {gates.debt_management?.note ? (
                  <div className="sm:col-span-2 lg:col-span-4">
                    <dt className="text-muted-foreground">{l("orders_debt_notiz")}</dt>
                    <dd className="text-foreground">{gates.debt_management.note}</dd>
                  </div>
                ) : null}
              </dl>
            </details>
          ) : null}

          {canManagePhase ? (
            <details
              open={packageCoverageOpen || packageCoverageDirty}
              onToggle={(event) => setPackageCoverageOpen(event.currentTarget.open)}
              className="rounded-lg border border-border/70 bg-background"
            >
              <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-3 py-2 text-xs font-medium text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                <span>
                  {tx("Изменить покрытие пакетом", "Paketdeckung bearbeiten")}
                </span>
              </summary>
              <div className="space-y-2.5 border-t border-border/60 p-3">
                <div className="grid gap-2.5 sm:grid-cols-2">
                  <NativeComboboxSelect
                    value={processGateForm.packageCoverageStatus}
                    onChange={(event) =>
                      onProcessGateFormChange((current) => ({
                        ...current,
                        packageCoverageStatus:
                          event.target.value as OrderProcessGateFormState["packageCoverageStatus"],
                      }))
                    }
                    className={selectClassName}
                  >
                    <option value="unknown">{packageCoverageLabel("unknown")}</option>
                    <option value="covered">{packageCoverageLabel("covered")}</option>
                    <option value="not_covered">{packageCoverageLabel("not_covered")}</option>
                  </NativeComboboxSelect>
                  <textarea
                    value={processGateForm.packageCoverageNote}
                    onChange={(event) =>
                      onProcessGateFormChange((current) => ({
                        ...current,
                        packageCoverageNote: event.target.value,
                      }))
                    }
                    className={cn(textareaClassName, "min-h-10")}
                    placeholder={l("orders_notiz_zur_paketdeckung")}
                  />
                </div>
                <div className="flex justify-end">
                  <Button
                    type="button"
                    size="sm"
                    onClick={onSavePackageCoverage}
                    disabled={processGateBusy || !packageCoverageDirty}
                  >
                    {processGateBusy ? (
                      <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                    ) : null}
                    {l("orders_paket_gate_speichern")}
                  </Button>
                </div>
              </div>
            </details>
          ) : null}
        </div>
      )}
    </section>
  );
}
