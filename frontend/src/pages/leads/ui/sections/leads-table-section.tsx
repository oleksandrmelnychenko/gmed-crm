import { createContext, memo, useCallback, useContext, useMemo, type SetStateAction } from "react";
import { RefreshCw, ScanText, Search, X } from "lucide-react";

import { AdminTableCard } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { RowExpandButton } from "@/components/data-table/row-expand-button";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { PortalRequestPill } from "@/components/portal-request-pill";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { countryCodeForDisplay, countryNameForDisplay } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  StatusBadge,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  tokens,
} from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import { uiText, type Lang, type Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { LeadSanctionsBadge, type useLeadSanctionsFlags } from "@/pages/sanctions/components";
import {
  complianceTone,
  daysInStatus,
  daysInStatusLabel,
  daysUntilRetentionDeadline,
  failedOutcomeTone,
  leadRowAccent,
  leadSourceTone,
  leadStatusTone,
  retentionCountdownHint,
  retentionCountdownLabel,
  retentionDeadlineNotice,
} from "../../appearance/status-appearance";
import { leadListName, leadSortName } from "../../model/lead-display-name";
import { leadFailureReasonLabel } from "../../model/lead-failure-reasons";
import { leadPortalStatus, leadPortalStatusLabel } from "../../model/lead-portal-access";
import {
  COMPLIANCE_OPTIONS,
  DEFAULT_FILTERS,
  LEAD_TYPE_OPTIONS,
  STATUS_OPTIONS,
  leadTypeFromLead,
  useLeadLabels,
  type LeadListPeriod,
} from "../../model/leads-model";
import {
  CONCIERGE_VISIBLE_LEAD_COLUMN_IDS,
  FAILED_OUTCOME_OPTIONS,
  LEAD_DEFAULT_FROZEN_COLUMNS,
  LEAD_MAX_FROZEN_COLUMNS,
  LEAD_PAGE_SIZE,
  PORTAL_STATUS_DOT,
  createLeadColumnGroupLabels,
  leadTypeTone,
  type LeadTranslator,
} from "../../model/leads-page-helpers";
import type { LeadFilters, LeadListItem, LeadPermissions } from "../../model/types";
import { LeadPortalAccessDetail } from "../lead-portal-access";

const getLeadRowId = (row: LeadListItem) => row.id;
const getLeadRowAccent = (row: LeadListItem) => leadRowAccent(row.qualification_status);

type LeadRowMetrics = {
  listName: string;
  sortName: string;
  leadType: ReturnType<typeof leadTypeFromLead>;
  daysInStatus: number | null;
  retentionDays: number | null;
  countryName: string;
  countryCode: string;
  failureReason: string | null;
  failedOutcomeLabel: string | null;
  failedSortKey: string;
};

type LeadsTableRowContextValue = {
  canExpandLeadRows: boolean;
  expandedLeadIds: ReadonlySet<string>;
  sanctionsFlags: ReturnType<typeof useLeadSanctionsFlags>;
  lang: Lang;
  userRole?: string | null;
  onToggleLeadExpanded: (leadId: string) => void;
};

const LeadsTableRowContext = createContext<LeadsTableRowContextValue | null>(null);

function LeadIdentityCell({
  row,
  displayName,
}: {
  row: LeadListItem;
  displayName: string;
}) {
  const ctx = useContext(LeadsTableRowContext);
  if (!ctx) return null;
  const {
    canExpandLeadRows,
    expandedLeadIds,
    sanctionsFlags,
    lang,
    userRole,
    onToggleLeadExpanded,
  } = ctx;
  const expanded = expandedLeadIds.has(row.id);
  const portalStatus = row.portal_account ? leadPortalStatus(row.portal_account) : null;

  return (
    <span className="flex min-w-0 items-center gap-2">
      {canExpandLeadRows ? (
        <RowExpandButton
          expanded={expanded}
          label={
            lang === "de"
              ? expanded
                ? "Portalzugang ausblenden"
                : "Portalzugang anzeigen"
              : expanded
                ? "Скрыть доступ пациента"
                : "Показать доступ пациента"
          }
          testId={`lead-expand-${row.id}`}
          onToggle={() => onToggleLeadExpanded(row.id)}
        />
      ) : null}
      <span className="truncate text-[13px] font-medium text-foreground">
        {displayName}
      </span>
      {portalStatus ? (
        <span
          aria-hidden="true"
          title={leadPortalStatusLabel(portalStatus, lang)}
          className={cn(
            "size-1.5 shrink-0 rounded-full",
            PORTAL_STATUS_DOT[portalStatus],
          )}
        />
      ) : null}
      <LeadSanctionsBadge flag={sanctionsFlags.get(row.id)} />
      <PortalRequestPill
        requests={row.open_portal_requests}
        subject={{ kind: "lead", id: row.id }}
        role={userRole ?? undefined}
        lang={lang === "de" ? "de" : "ru"}
      />
      {row.identity_data_missing ? (
        <span
          role="img"
          aria-label={lang === "de" ? "Ausweis-Scan da, Daten fehlen" : "Скан документа есть, данные не внесены"}
          title={
            lang === "de"
              ? "Ausweis-Scan da, Nummer oder Gültigkeit fehlen: Daten aus dem Scan eintragen"
              : "Скан документа есть, номер или срок действия не внесены: заполните по скану"
          }
          className="inline-flex size-5 shrink-0 items-center justify-center rounded-md bg-amber-50 text-amber-700 dark:bg-amber-950/50 dark:text-amber-300"
          data-testid={`lead-identity-data-missing-${row.id}`}
        >
          <ScanText aria-hidden="true" className="size-4" />
        </span>
      ) : null}
    </span>
  );
}

const LeadsToolbar = memo(function LeadsToolbar({
  filters,
  listPeriod,
  openRequestsOnly,
  anyQuickFilterActive,
  loading,
  lang,
  t,
  tx,
  statusLabel,
  leadTypeLabel,
  onSetFilters,
  onReload,
  onClearOpenRequestsFilter,
  onClearListPeriod,
}: {
  filters: LeadFilters;
  listPeriod: LeadListPeriod | null;
  openRequestsOnly: boolean;
  anyQuickFilterActive: boolean;
  loading: boolean;
  lang: Lang;
  t: Translations;
  tx: LeadTranslator;
  statusLabel: (status: string, translations?: Translations) => string;
  leadTypeLabel: (type: string, translations?: Translations) => string;
  onSetFilters: (value: SetStateAction<LeadFilters>) => void;
  onReload: () => void;
  onClearOpenRequestsFilter: () => void;
  onClearListPeriod: () => void;
}) {
  return (
    <>
      <ToolbarField label={t.common_search} className="w-full min-w-0 sm:min-w-[220px] sm:flex-1 sm:max-w-sm">
        <div className="relative">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            className={cn(shellInputClassName, "h-8 rounded-md bg-field pl-8 text-base lg:text-xs pointer-coarse:text-base")}
            placeholder={t.common_search}
            value={filters.search}
            data-readonly="exempt"
            onChange={(event) =>
              onSetFilters((current) => ({ ...current, search: event.target.value }))
            }
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                onSetFilters((current) => ({ ...current, search: "" }));
                (event.target as HTMLInputElement).blur();
              }
            }}
          />
        </div>
      </ToolbarField>

      <ToolbarField label={t.users_status} className="w-full sm:w-auto">
        <NativeComboboxSelect
          aria-label={t.users_status}
          value={filters.status || "__all__"}
          onChange={(event) => {
            const status = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
            onSetFilters((current) => ({
              ...current,
              status,
              includeArchived: status === "archived" || status === "deleted" ? "true" : current.includeArchived,
            }));
          }}
          className={cn(shellSelectClassName, "h-8 w-full rounded-md bg-field text-base sm:w-[190px] lg:text-xs pointer-coarse:text-base")}
        >
          <option value="__all__">{t.users_status}</option>
          {STATUS_OPTIONS.map((status) => (
            <option key={status} value={status}>
              {statusLabel(status, t)}
            </option>
          ))}
        </NativeComboboxSelect>
      </ToolbarField>

      <ToolbarField label={t.lead_type} className="w-full sm:w-auto">
        <NativeComboboxSelect
          aria-label={t.lead_type}
          value={filters.leadType || "__all__"}
          onChange={(event) => {
            const leadType = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
            onSetFilters((current) => ({ ...current, leadType }));
          }}
          className={cn(shellSelectClassName, "h-8 w-full rounded-md bg-field text-base sm:w-[170px] lg:text-xs pointer-coarse:text-base")}
        >
          <option value="__all__">{t.lead_type}</option>
          {LEAD_TYPE_OPTIONS.map((type) => (
            <option key={type} value={type}>
              {leadTypeLabel(type, t)}
            </option>
          ))}
        </NativeComboboxSelect>
      </ToolbarField>

      <ToolbarField label={tx("Архив", "Archiv")} className="w-full sm:w-auto">
        <NativeComboboxSelect
          aria-label={tx("Архив", "Archiv")}
          value={filters.includeArchived || "false"}
          onChange={(event) => {
            const includeArchived = event.target.value === "true" ? "true" : "false";
            onSetFilters((current) => ({
              ...current,
              includeArchived,
              status:
                includeArchived === "false" && current.status === "archived"
                  ? ""
                  : current.status,
            }));
          }}
          className={cn(shellSelectClassName, "h-8 w-full rounded-md bg-field text-base sm:w-[170px] lg:text-xs pointer-coarse:text-base")}
        >
          <option value="false">{t.lead_filter_active_leads}</option>
          <option value="true">{t.lead_filter_with_archive}</option>
        </NativeComboboxSelect>
      </ToolbarField>

      <div className="ml-auto flex items-center gap-1">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          title={t.common_refresh}
          aria-label={t.common_refresh}
          onClick={onReload}
        >
          <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
        </Button>
        {openRequestsOnly ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            data-testid="leads-open-requests-filter"
            title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
            onClick={onClearOpenRequestsFilter}
          >
            {lang === "de" ? "Nur mit neuen Anfragen" : "Только с новыми запросами"}
            <X className="size-3.5" />
          </Button>
        ) : null}
        {listPeriod ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            data-testid="leads-period-filter"
            title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
            onClick={onClearListPeriod}
          >
            {listPeriod.field === "created"
              ? lang === "de"
                ? `Erstellt in ${listPeriod.days} Tagen`
                : `Созданы за ${listPeriod.days} дн.`
              : lang === "de"
                ? `Status in ${listPeriod.days} Tagen erreicht`
                : `Статус получен за ${listPeriod.days} дн.`}
            <X className="size-3.5" />
          </Button>
        ) : null}
        {anyQuickFilterActive ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              onSetFilters(DEFAULT_FILTERS);
              if (listPeriod) onClearListPeriod();
            }}
          >
            <X className="size-3.5" />
            {t.common_reset}
          </Button>
        ) : null}
      </div>
    </>
  );
});

export const LeadsTableSection = memo(function LeadsTableSection({
  leads,
  loading,
  filters,
  listPeriod,
  openRequestsOnly,
  anyQuickFilterActive,
  paginationResetKey,
  permissions,
  canExpandLeadRows,
  canIssuePortalPassword,
  expandedLeadIds,
  sanctionsFlags,
  activeRowId,
  refreshVersion,
  userRole,
  lang,
  locale,
  t,
  tx,
  onSetFilters,
  onToggleLeadExpanded,
  onReload,
  onClearOpenRequestsFilter,
  onClearListPeriod,
  onRowClick,
}: {
  leads: LeadListItem[];
  loading: boolean;
  filters: LeadFilters;
  listPeriod: LeadListPeriod | null;
  openRequestsOnly: boolean;
  anyQuickFilterActive: boolean;
  paginationResetKey: string;
  permissions: LeadPermissions;
  canExpandLeadRows: boolean;
  canIssuePortalPassword: boolean;
  expandedLeadIds: ReadonlySet<string>;
  sanctionsFlags: ReturnType<typeof useLeadSanctionsFlags>;
  activeRowId: string | null;
  refreshVersion: number;
  userRole?: string | null;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onSetFilters: (value: SetStateAction<LeadFilters>) => void;
  onToggleLeadExpanded: (leadId: string) => void;
  onReload: () => void;
  onClearOpenRequestsFilter: () => void;
  onClearListPeriod: () => void;
  onRowClick?: (lead: LeadListItem) => void;
}) {
  const {
    complianceStatusLabel,
    failedOutcomeLabel,
    formatDateTime,
    leadSourceLabel,
    leadTypeLabel,
    statusLabel,
  } = useLeadLabels();

  const leadColumnGroupLabels = useMemo(() => createLeadColumnGroupLabels(t), [t]);
  const leadColumnGroupLabelsByName = useMemo(
    () => Object.fromEntries(Object.values(leadColumnGroupLabels).map((label) => [label, label])),
    [leadColumnGroupLabels],
  );

  const rowMetricsById = useMemo(() => {
    // Capture `now` once per list/refresh update so sort comparisons and cell
    // renders do O(1) map lookups instead of repeating `new Date()` + Intl calls.
    void refreshVersion;
    const now = new Date();
    const map = new Map<string, LeadRowMetrics>();
    for (const row of leads) {
      const outcomeStatus = row.failed_outcome?.status;
      const outcome = outcomeStatus && outcomeStatus !== "none" ? failedOutcomeLabel(outcomeStatus, t) : null;
      const reason = leadFailureReasonLabel(row.failed_outcome?.reason, tx);
      map.set(row.id, {
        listName: leadListName(row, tx),
        sortName: leadSortName(row, tx),
        leadType: leadTypeFromLead(row),
        daysInStatus: daysInStatus(row.status_changed_at, now),
        retentionDays: daysUntilRetentionDeadline(row.retention_deadline_at, now),
        countryName: countryNameForDisplay(row.country, lang),
        countryCode: countryCodeForDisplay(row.country),
        failureReason: reason,
        failedOutcomeLabel: outcome,
        failedSortKey: reason ?? outcome ?? "",
      });
    }
    return map;
  }, [failedOutcomeLabel, lang, leads, refreshVersion, t, tx]);

  const rowContextValue = useMemo<LeadsTableRowContextValue>(
    () => ({
      canExpandLeadRows,
      expandedLeadIds,
      sanctionsFlags,
      lang,
      userRole,
      onToggleLeadExpanded,
    }),
    [canExpandLeadRows, expandedLeadIds, lang, onToggleLeadExpanded, sanctionsFlags, userRole],
  );

  const renderLeadRowDetail = useCallback(
    (row: LeadListItem) =>
      canExpandLeadRows && expandedLeadIds.has(row.id) ? (
        <LeadPortalAccessDetail
          lead={row}
          lang={lang}
          canIssue={canIssuePortalPassword}
          refreshVersion={refreshVersion}
          onChanged={onReload}
        />
      ) : null,
    [canExpandLeadRows, canIssuePortalPassword, expandedLeadIds, lang, onReload, refreshVersion],
  );

  const leadColumns = useMemo<ColumnDef<LeadListItem>[]>(() => {
    const keyedColumns: ColumnDef<LeadListItem>[] = [
      {
        id: "lead",
        label: t.leads_title,
        accessor: (row) => rowMetricsById.get(row.id)?.listName ?? leadListName(row, tx),
        sortAccessor: (row) => rowMetricsById.get(row.id)?.sortName ?? leadSortName(row, tx),
        filterType: "text",
        group: "identity",
        sortable: true,
        width: 260,
        pinned: "left",
        render: (row) => (
          <LeadIdentityCell
            row={row}
            displayName={rowMetricsById.get(row.id)?.listName ?? leadListName(row, tx)}
          />
        ),
      },
      {
        id: "lead_type",
        label: t.lead_type,
        accessor: (row) => rowMetricsById.get(row.id)?.leadType ?? leadTypeFromLead(row),
        filterType: "enum",
        filterOptions: LEAD_TYPE_OPTIONS.map((type) => ({
          value: type,
          label: leadTypeLabel(type, t),
        })),
        group: "origin",
        sortable: true,
        width: 170,
        render: (row) => {
          const type = rowMetricsById.get(row.id)?.leadType ?? leadTypeFromLead(row);
          return <StatusBadge tone={leadTypeTone(type)}>{leadTypeLabel(type, t)}</StatusBadge>;
        },
      },
      {
        id: "repeat_intake",
        label: uiText("patients_repeat_intake", lang),
        accessor: (row) => (row.repeat_patient_id ? "repeat" : "first"),
        filterType: "enum",
        filterOptions: [
          { value: "repeat", label: uiText("patients_repeat_intake", lang) },
          { value: "first", label: uiText("patients_first_intake", lang) },
        ],
        group: "origin",
        sortable: true,
        width: 170,
        render: (row) =>
          row.repeat_patient_id ? (
            <StatusBadge tone="success">{uiText("patients_repeat_intake", lang)}</StatusBadge>
          ) : (
            <span className="text-xs text-muted-foreground">{uiText("patients_first_intake", lang)}</span>
          ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.qualification_status,
        filterType: "enum",
        filterOptions: STATUS_OPTIONS.map((status) => ({
          value: status,
          label: statusLabel(status, t),
        })),
        group: "qualification",
        sortable: true,
        width: 170,
        render: (row) => (
          <StatusBadge tone={leadStatusTone(row.qualification_status)}>
            {statusLabel(row.qualification_status, t)}
          </StatusBadge>
        ),
      },
      {
        id: "days_in_status",
        label: lang === "de" ? "Tage im Status" : "Дней в статусе",
        accessor: (row) => rowMetricsById.get(row.id)?.daysInStatus ?? 0,
        filterType: "number",
        group: "qualification",
        sortable: true,
        width: 130,
        render: (row) => {
          const days = rowMetricsById.get(row.id)?.daysInStatus ?? null;
          return days != null ? (
            <span className="whitespace-nowrap font-mono text-xs tabular-nums text-foreground">
              {daysInStatusLabel(days, lang)}
            </span>
          ) : (
            <span className="text-xs text-foreground">—</span>
          );
        },
      },
      {
        id: "retention_deadline",
        label: lang === "de" ? "Automatische Löschung" : "Автоудаление",
        accessor: (row) => row.retention_deadline_at,
        sortAccessor: (row) =>
          rowMetricsById.get(row.id)?.retentionDays ?? Number.MAX_SAFE_INTEGER,
        filterType: "date",
        group: "qualification",
        sortable: true,
        width: 190,
        render: (row) => {
          const days = rowMetricsById.get(row.id)?.retentionDays ?? null;
          return days != null && row.retention_deadline_at ? (
            <span
              data-lead-retention-countdown
              title={`${retentionDeadlineNotice(row.retention_deadline_at, days, lang)}. ${retentionCountdownHint(lang)}`}
              className={cn(
                "whitespace-nowrap text-xs font-medium",
                days <= 3 ? "text-destructive" : "text-amber-700",
              )}
            >
              {formatAppDate(row.retention_deadline_at)} · {retentionCountdownLabel(days, lang)}
            </span>
          ) : (
            <span className="text-xs text-foreground">—</span>
          );
        },
      },
      {
        id: "received_at",
        label: t.lead_received_at,
        accessor: (row) => row.created_at,
        filterType: "date",
        group: "lifecycle",
        sortable: true,
        width: 170,
        render: (row) => (
          <time
            dateTime={row.created_at}
            className="whitespace-nowrap text-xs tabular-nums text-foreground"
          >
            {formatDateTime(row.created_at, locale, t.common_not_set)}
          </time>
        ),
      },
      {
        id: "compliance",
        label: t.lead_compliance_status,
        accessor: (row) => row.compliance_status ?? "",
        filterType: "enum",
        filterOptions: COMPLIANCE_OPTIONS.map((status) => ({
          value: status,
          label: complianceStatusLabel(status, t),
        })),
        group: "qualification",
        width: 170,
        render: (row) => (
          <StatusBadge tone={complianceTone(row.compliance_status)}>
            {complianceStatusLabel(row.compliance_status, t)}
          </StatusBadge>
        ),
      },
      {
        id: "email",
        label: t.patients_email,
        accessor: (row) => row.email ?? "",
        filterType: "text",
        group: "contact",
        width: 240,
        render: (row) => <span className="text-xs text-foreground">{row.email || t.common_not_set}</span>,
      },
      {
        id: "phone",
        label: t.field_phone,
        accessor: (row) => row.phone ?? "",
        filterType: "text",
        group: "contact",
        width: 180,
        render: (row) => <span className="text-xs text-foreground">{row.phone || t.common_not_set}</span>,
      },
      {
        id: "source",
        label: t.leads_source,
        accessor: (row) => row.source ?? "",
        filterType: "text",
        group: "origin",
        width: 180,
        render: (row) => (
          <StatusBadge tone={leadSourceTone(row.source)}>
            {leadSourceLabel(row.source, t)}
          </StatusBadge>
        ),
      },
      {
        id: "country",
        label: t.providers_country,
        accessor: (row) => rowMetricsById.get(row.id)?.countryName ?? countryNameForDisplay(row.country, lang),
        filterType: "text",
        group: "origin",
        width: 180,
        render: (row) => (
          <span className="text-xs text-foreground">
            {(rowMetricsById.get(row.id)?.countryName ?? countryNameForDisplay(row.country, lang)) || t.common_not_set}
          </span>
        ),
      },
      {
        id: "country_code",
        label: lang === "de" ? "Ländercode" : "Код страны",
        accessor: (row) => rowMetricsById.get(row.id)?.countryCode ?? countryCodeForDisplay(row.country),
        filterType: "text",
        group: "origin",
        width: 120,
        render: (row) => (
          <span className="font-mono text-xs text-foreground">
            {(rowMetricsById.get(row.id)?.countryCode ?? countryCodeForDisplay(row.country)) || t.common_not_set}
          </span>
        ),
      },
      {
        id: "failed",
        label: t.lead_failed_outcome,
        accessor: (row) => row.failed_outcome?.status ?? "",
        filterType: "enum",
        filterOptions: FAILED_OUTCOME_OPTIONS.map((status) => ({
          value: status,
          label: failedOutcomeLabel(status, t),
        })),
        sortAccessor: (row) => rowMetricsById.get(row.id)?.failedSortKey ?? "",
        group: "lifecycle",
        width: 170,
        render: (row) => {
          const metrics = rowMetricsById.get(row.id);
          const status = row.failed_outcome?.status;
          const outcome = metrics?.failedOutcomeLabel ?? null;
          const reason = metrics?.failureReason ?? null;
          if (reason) {
            return (
              <span
                className="block truncate text-xs text-foreground"
                title={outcome ? `${outcome} · ${reason}` : reason}
              >
                {reason}
              </span>
            );
          }
          return outcome && status ? (
            <StatusBadge tone={failedOutcomeTone(status)}>{outcome}</StatusBadge>
          ) : (
            <span className="text-xs text-foreground">{t.common_not_set}</span>
          );
        },
      },
    ];
    const columns = keyedColumns.map((column) => ({
      ...column,
      group: column.group
        ? leadColumnGroupLabels[column.group as keyof typeof leadColumnGroupLabels] ?? column.group
        : column.group,
    }));
    if (permissions.canOpen) return columns;
    return columns.filter((column) => CONCIERGE_VISIBLE_LEAD_COLUMN_IDS.has(column.id));
  }, [
    complianceStatusLabel,
    failedOutcomeLabel,
    formatDateTime,
    lang,
    leadColumnGroupLabels,
    leadSourceLabel,
    leadTypeLabel,
    locale,
    permissions.canOpen,
    rowMetricsById,
    statusLabel,
    t,
    tx,
  ]);

  const pagination = useMemo(
    () => ({
      pageSize: LEAD_PAGE_SIZE,
      resetKey: paginationResetKey,
      className: "border-b border-border/60 bg-field px-4 py-0.5",
    }),
    [paginationResetKey],
  );

  const emptyState = useMemo(
    () => (
      <div className={cn("rounded-xl px-6 py-10 text-center", tokens.surface.dashed)}>
        <div className="text-sm font-medium text-foreground">{t.lead_empty_title}</div>
        <p className="mt-2 text-xs text-muted-foreground">{t.lead_empty_description}</p>
      </div>
    ),
    [t.lead_empty_description, t.lead_empty_title],
  );

  return (
    <LeadsTableRowContext.Provider value={rowContextValue}>
      <AdminTableCard>
        <DataTableSurface
          rows={leads}
          pagination={pagination}
          columns={leadColumns}
          renderRowDetail={renderLeadRowDetail}
          rowId={getLeadRowId}
          defaultDensity="compact"
          defaultFrozenColumns={LEAD_DEFAULT_FROZEN_COLUMNS}
          dictionary={t as unknown as Record<string, string>}
          groupLabels={leadColumnGroupLabelsByName}
          loading={loading}
          maxFrozenColumns={LEAD_MAX_FROZEN_COLUMNS}
          toolbarStart={
            <LeadsToolbar
              filters={filters}
              listPeriod={listPeriod}
              openRequestsOnly={openRequestsOnly}
              anyQuickFilterActive={anyQuickFilterActive}
              loading={loading}
              lang={lang}
              t={t}
              tx={tx}
              statusLabel={statusLabel}
              leadTypeLabel={leadTypeLabel}
              onSetFilters={onSetFilters}
              onReload={onReload}
              onClearOpenRequestsFilter={onClearOpenRequestsFilter}
              onClearListPeriod={onClearListPeriod}
            />
          }
          activeRowId={activeRowId}
          onRowClick={onRowClick}
          rowAccent={getLeadRowAccent}
          emptyState={emptyState}
        />
      </AdminTableCard>
    </LeadsTableRowContext.Provider>
  );
});
