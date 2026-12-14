import { useMemo } from "react";
import { CheckCircle2, KeyRound, MessageSquare, Package, Plus } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, EmptyCell, TabLoader } from "@/components/ui-shell";
import { agencyServiceUnitCount } from "@/lib/agency-service-labels";
import type { Lang, useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { PatientServicePackageItem } from "../../../model/detail-tab-types";

import {
  moneyNumeric,
  packageChipTone,
  packageItemLabel,
  type DateFormatter,
  type MoneyFormatter,
  type StatusLabelFn,
} from "./helpers";
import { PackageActionsMenu } from "./row-menus";

export function ServicePackagesSection({
  tabLoading,
  patientId,
  effectiveServicePackages,
  filteredServicePackages,
  canManagePackages,
  canManageInvoices,
  canManagePortalAccount,
  portalAccountIsActive,
  portalAccountEmail,
  hasEligiblePortalPackage,
  canOpenPatientChat,
  portalAccountUserId,
  approvalBusyKey,
  overageDecisionError,
  commonNotSet,
  statusColors,
  statusLabel,
  formatDate,
  formatMoney,
  moneyValueNumber,
  lang,
  t,
  onOpenAssign,
  onOpenPortalAccount,
  onOpenChat,
  onDecision,
  onWithdrawApproved,
  onRecordConsumption,
}: {
  tabLoading: boolean;
  patientId: string;
  effectiveServicePackages: PatientServicePackageItem[];
  filteredServicePackages: PatientServicePackageItem[];
  canManagePackages: boolean;
  canManageInvoices: boolean;
  canManagePortalAccount: boolean;
  portalAccountIsActive: boolean;
  portalAccountEmail: string;
  hasEligiblePortalPackage: boolean;
  canOpenPatientChat: boolean;
  portalAccountUserId: string;
  approvalBusyKey: string;
  overageDecisionError: string;
  commonNotSet: string;
  statusColors: Record<string, string>;
  statusLabel: StatusLabelFn;
  formatDate: DateFormatter;
  formatMoney: MoneyFormatter;
  moneyValueNumber: (value?: string | null) => number;
  lang: Lang;
  t: ReturnType<typeof useLang>["t"];
  onOpenAssign: () => void;
  onOpenPortalAccount: () => void;
  onOpenChat: (peerId: string) => void;
  onDecision: (
    patientServicePackageId: string,
    packageItemId: string | null | undefined,
    approvalStatus: "approved" | "declined",
  ) => void;
  onWithdrawApproved: (item: PatientServicePackageItem) => void;
  onRecordConsumption: (item: PatientServicePackageItem) => void;
}) {
  const servicePackageColumns = useMemo<ColumnDef<PatientServicePackageItem>[]>(
    () => [
      {
        id: "package",
        label: t.patient_invoices_package,
        accessor: (item) => item.package_name,
        sortable: true,
        filterType: "text",
        required: true,
        width: 240,
        render: (item) => (
          <span className="flex min-w-0 items-center gap-1.5">
            <Badge
              variant="outline"
              className={cn(
                "max-w-full rounded-full",
                packageChipTone(item.package_id || item.package_name),
              )}
            >
              <span className="truncate" title={item.package_name}>
                {item.package_name}
              </span>
            </Badge>
          </span>
        ),
      },
      {
        id: "position",
        label: t.revenue_agency_service_catalog_items,
        accessor: (item) =>
          item.package_item_id
            ? packageItemLabel(item, t)
            : t.patient_invoices_package_summary,
        filterType: "text",
        width: 260,
        render: (item) => (
          <span className="block truncate text-xs text-foreground">
            {item.package_item_id
              ? packageItemLabel(item, t)
              : t.patient_invoices_package_summary}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (item) => statusLabel(item.status),
        sortable: true,
        filterType: "enum",
        filterOptions: [
          ...new Set(effectiveServicePackages.map((item) => statusLabel(item.status))),
        ].map((label) => ({ value: label, label })),
        width: 130,
        render: (item) => (
          <Badge
            variant="outline"
            className={cn("rounded-full text-[10px]", statusColors[item.status] ?? "")}
          >
            {statusLabel(item.status)}
          </Badge>
        ),
      },
      {
        id: "period",
        label: t.providers_date,
        accessor: (item) => item.starts_on ?? "",
        sortable: true,
        filterType: "date",
        width: 180,
        render: (item) => {
          const range = [
            item.starts_on ? formatDate(item.starts_on) : null,
            item.ends_on ? formatDate(item.ends_on) : null,
          ].filter(Boolean).join(" – ");
          return range ? (
            <span className="font-mono text-xs tabular-nums text-foreground">{range}</span>
          ) : (
            <span className="text-xs text-muted-foreground">{commonNotSet}</span>
          );
        },
      },
      {
        id: "included",
        label: t.patient_invoices_included,
        accessor: (item) => moneyNumeric(item.included_quantity),
        sortable: true,
        filterType: "number",
        width: 110,
        render: (item) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {agencyServiceUnitCount(item.included_quantity, item.unit_label, t, lang)}
          </span>
        ),
      },
      {
        id: "used",
        label: t.patient_invoices_used,
        accessor: (item) => moneyNumeric(item.used_quantity),
        sortable: true,
        filterType: "number",
        width: 110,
        render: (item) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {item.used_quantity}
          </span>
        ),
      },
      {
        id: "remaining",
        label: t.patient_invoices_remaining,
        accessor: (item) => moneyNumeric(item.remaining_quantity),
        sortable: true,
        filterType: "number",
        width: 110,
        render: (item) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {item.remaining_quantity}
          </span>
        ),
      },
      {
        id: "overage",
        label: t.patient_invoices_overage,
        accessor: (item) => moneyNumeric(item.overage_quantity),
        sortable: true,
        filterType: "number",
        width: 220,
        render: (item) => (
          <span className="flex flex-wrap items-center gap-1">
            {moneyValueNumber(item.overage_quantity) > 0 ? (
              <span className="rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-medium text-amber-700">
                {t.patient_invoices_overage}: {item.overage_quantity}
              </span>
            ) : null}
            {moneyNumeric(item.pending_overage_quantity) > 0 ? (
              <span className="rounded-full bg-orange-50 px-2 py-0.5 text-[10px] font-medium text-orange-700">
                {t.patient_invoices_pending}: {item.pending_overage_quantity}
                {moneyNumeric(item.pending_overage_gross) > 0
                  ? <> · <span className="money">{formatMoney(item.pending_overage_gross, item.currency_snapshot)}</span></>
                  : ""}
              </span>
            ) : null}
            {moneyNumeric(item.approved_overage_quantity) > 0 ? (
              <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-700">
                {t.patient_invoices_approved}: {item.approved_overage_quantity}
              </span>
            ) : null}
            {moneyNumeric(item.declined_overage_quantity) > 0 ? (
              <span className="rounded-full bg-rose-50 px-2 py-0.5 text-[10px] font-medium text-rose-700">
                {t.patient_invoices_declined}: {item.declined_overage_quantity}
              </span>
            ) : null}
            {item.requires_patient_approval ? (
              <span className="rounded-full bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700">
                {t.patient_invoices_patient_approval}
              </span>
            ) : null}
            {moneyValueNumber(item.overage_quantity) === 0 &&
            moneyNumeric(item.pending_overage_quantity) === 0 &&
            moneyNumeric(item.approved_overage_quantity) === 0 &&
            moneyNumeric(item.declined_overage_quantity) === 0 &&
            !item.requires_patient_approval ? (
              <span className="text-xs text-muted-foreground">—</span>
            ) : null}
          </span>
        ),
      },
      ...(canManagePackages
        ? [
            {
              id: "package_actions",
              label: t.table_actions,
              accessor: () => "",
              width: 44,
              render: (item: PatientServicePackageItem) => (
                <PackageActionsMenu
                  item={item}
                  t={t}
                  canDecide={canManageInvoices}
                  approvalBusyKey={approvalBusyKey}
                  onDecision={(approvalStatus) =>
                    onDecision(
                      item.patient_service_package_id,
                      item.package_item_id,
                      approvalStatus,
                    )
                  }
                  onWithdrawApproved={() => onWithdrawApproved(item)}
                  onRecordConsumption={() => onRecordConsumption(item)}
                />
              ),
            } satisfies ColumnDef<PatientServicePackageItem>,
          ]
        : []),
    ],
    [
      approvalBusyKey,
      canManageInvoices,
      canManagePackages,
      commonNotSet,
      effectiveServicePackages,
      formatDate,
      formatMoney,
      lang,
      moneyValueNumber,
      onDecision,
      onRecordConsumption,
      onWithdrawApproved,
      statusColors,
      statusLabel,
      t,
    ],
  );

  return (
    <>
      {tabLoading ? (
        <TabLoader />
      ) : (
        <DataTableSurface
          surfaceClassName="mt-3"
          rows={filteredServicePackages}
          columns={servicePackageColumns}
          rowId={(item) =>
            `${item.patient_service_package_id}:${item.package_item_id ?? "summary"}`
          }
          dictionary={t as unknown as Record<string, string>}
          emptyState={<EmptyCell>{t.patient_invoices_no_service_package}</EmptyCell>}
          toolbarStart={
            <>
              <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                <SectionHeading icon={Package}>{t.patient_invoices_service_packages}</SectionHeading>
              </span>
              {canManagePackages ? (
                <Button
                  type="button"
                  size="sm"
                  className="h-8 shrink-0 rounded-lg gap-1.5"
                  onClick={onOpenAssign}
                  disabled={!patientId}
                >
                  <Plus className="size-3.5" />
                  {t.patient_invoices_assign_package}
                </Button>
              ) : null}
              {canManagePortalAccount && portalAccountIsActive ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 max-w-72 shrink-0 gap-1.5 rounded-lg border-emerald-200 bg-emerald-50 px-2.5 text-emerald-800 hover:border-emerald-300 hover:bg-emerald-100 hover:text-emerald-900"
                  onClick={onOpenPortalAccount}
                  disabled={!patientId}
                  title={lang === "de" ? "Patientenkonto bearbeiten" : "Редактировать аккаунт пациента"}
                >
                  <CheckCircle2 className="size-3.5 shrink-0" />
                  <span className="truncate">
                    {lang === "de" ? "Konto aktiv" : "Аккаунт активен"}
                    {portalAccountEmail ? ` · ${portalAccountEmail}` : ""}
                  </span>
                </Button>
              ) : null}
              {canManagePortalAccount && hasEligiblePortalPackage && !portalAccountIsActive ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 shrink-0 rounded-lg gap-1.5"
                  onClick={onOpenPortalAccount}
                  disabled={!patientId}
                >
                  <KeyRound className="size-3.5" />
                  {lang === "de" ? "Konto aktivieren" : "Активировать аккаунт"}
                </Button>
              ) : null}
              {canOpenPatientChat ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 shrink-0 rounded-lg gap-1.5"
                  onClick={() => onOpenChat(portalAccountUserId)}
                >
                  <MessageSquare className="size-3.5" />
                  {lang === "de" ? "Chat öffnen" : "Открыть чат"}
                </Button>
              ) : null}
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
            </>
          }
          pagination={{
            resetKey: filteredServicePackages
              .map((item) => `${item.patient_service_package_id}:${item.package_item_id ?? "summary"}`)
              .join(":"),
          }}
        />
      )}
      {overageDecisionError ? (
        <div className="mt-3">
          <Banner tone="error" withIcon>
            {overageDecisionError}
          </Banner>
        </div>
      ) : null}
    </>
  );
}
