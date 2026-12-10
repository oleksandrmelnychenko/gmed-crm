import { AlertTriangle, KeyRound, Mail } from "lucide-react";
import type { ReactNode } from "react";

import {
  functionalLabelChipClass,
  humanizeFunctionalLabel,
  normalizeFunctionalLabel,
} from "./shared/patient-form-primitives";
import type { ColumnDef, FilterOption } from "@/components/data-table/types";
import { RowExpandButton } from "@/components/data-table/row-expand-button";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { languageName } from "@/components/ui/language-multi-select";
import {
  appDateKey,
  appDateKeyOf,
  daysBetweenDateKeys,
  formatAppDate,
  formatAppDateTime,
} from "@/lib/app-time-zone";
import { PortalRequestPill } from "@/components/portal-request-pill";
import { formatUiText, getLang, useLanguageBound } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";

import { patientListBalance } from "../model/account-balance";
import { computeAge, patientDisplayName, patientSortName, type PatientSummary } from "../model/list-model";
import { nationalityNameForDisplay } from "../model/nationalities";
import { patientBirthdayChip } from "./list/patient-birthday-chip";

function formatShortDate(value?: string | null): string {
  if (!value) return "";
  return formatAppDate(value) || value;
}

type PatientColumnTranslations = Record<string, string> & {
  uiText?: Record<string, string>;
};

function patientColumnText(
  tr: PatientColumnTranslations,
  key: string,
  values?: Record<string, string | number | boolean | null | undefined>,
) {
  return formatUiText(tr.uiText?.[key] ?? tr[key] ?? key, values);
}

function translatedOrUiText(
  tr: PatientColumnTranslations,
  key: string,
  fallbackKey = key,
) {
  return tr[key] ?? patientColumnText(tr, fallbackKey);
}

function formatRelativeDate(
  value: string | null | undefined,
  tr: PatientColumnTranslations,
  now: Date = new Date(),
): string {
  if (!value) return "";
  // Calendar days in German time: "today" means since Berlin midnight.
  const day = appDateKeyOf(value);
  if (!day) return value;
  const days = daysBetweenDateKeys(day, appDateKey(now));
  if (days < 0) return formatShortDate(value);
  if (days === 0) return patientColumnText(tr, "relative_time_today");
  if (days < 7) return patientColumnText(tr, "relative_time_days_ago", { count: days });
  if (days < 30) return patientColumnText(tr, "relative_time_weeks_ago", { count: Math.floor(days / 7) });
  if (days < 365) return patientColumnText(tr, "relative_time_months_ago", { count: Math.floor(days / 30) });
  return patientColumnText(tr, "relative_time_years_ago", { count: Math.floor(days / 365) });
}

function genderText(value: string | null | undefined, tr: PatientColumnTranslations): string {
  switch (value) {
    case "male":
      return translatedOrUiText(tr, "gender_male", "patients_gender_male");
    case "female":
      return translatedOrUiText(tr, "gender_female", "patients_gender_female");
    case "diverse":
      return translatedOrUiText(tr, "gender_diverse", "patients_gender_diverse");
    default:
      return tr.common_not_set ?? "—";
  }
}

function insuranceText(value: string | null | undefined, tr: PatientColumnTranslations): string {
  switch (value) {
    case "private":
      return translatedOrUiText(tr, "insurance_private", "patients_insurance_private");
    case "public":
      return translatedOrUiText(tr, "insurance_public", "patients_insurance_public");
    case "self_pay":
      return translatedOrUiText(tr, "insurance_self_pay", "patients_insurance_self_pay");
    case "foreign":
      return translatedOrUiText(tr, "insurance_foreign", "patients_insurance_foreign");
    default:
      return tr.common_not_set ?? "—";
  }
}

type DynamicOptions = {
  insuranceProviders: FilterOption[];
  nationalities: FilterOption[];
  languages: FilterOption[];
  labels: FilterOption[];
};

function deriveDynamicOptions(rows: readonly PatientSummary[]): DynamicOptions {
  const providers = new Set<string>();
  const nationalities = new Set<string>();
  const languages = new Set<string>();
  const labels = new Set<string>();
  for (const row of rows) {
    if (row.insurance_provider) providers.add(row.insurance_provider);
    if (row.nationality) nationalities.add(row.nationality);
    if (row.residence_country) nationalities.add(row.residence_country);
    for (const lang of row.languages ?? []) languages.add(lang);
    for (const label of row.functional_labels ?? []) labels.add(label);
  }
  const toOpts = (values: Iterable<string>) =>
    Array.from(values)
      .sort((a, b) => a.localeCompare(b))
      .map((value) => ({ value, label: value }));
  return {
    insuranceProviders: toOpts(providers),
    nationalities: toOpts(nationalities),
    languages: Array.from(languages)
      .map((value) => ({ value, label: languageName(value, getLang()) }))
      .sort((a, b) => a.label.localeCompare(b.label)),
    labels: Array.from(labels)
      .sort((a, b) => a.localeCompare(b))
      .map((value) => ({ value, label: humanizeFunctionalLabel(value) })),
  };
}

export const DEFAULT_PATIENT_HIDDEN_COLUMNS: string[] = [
  "birth_date",
  "email",
  "phone_secondary",
  "gender",
  "nationality",
  "residence_country",
  "languages",
  "assigned_provider",
  "address_city",
];

export const DEFAULT_PATIENT_FROZEN_COLUMNS: string[] = ["no", "patient"];
export const MAX_PATIENT_FROZEN_COLUMNS = 4;

const PATIENT_COLUMN_GROUP_KEYS: Record<string, string> = {
  identity: "patients_column_group_identity",
  contact: "patients_column_group_contact",
  insurance: "patients_column_group_insurance",
  financial: "patients_column_group_financial",
  metadata: "patients_column_group_metadata",
  relations: "patients_column_group_relations",
  audit: "patients_column_group_audit",
};

export function patientColumnGroupLabels(
  tr: PatientColumnTranslations,
): Record<string, string> {
  return Object.fromEntries(
    Object.entries(PATIENT_COLUMN_GROUP_KEYS).map(([group, key]) => [
      group,
      patientColumnText(tr, key),
    ]),
  );
}

/** The chevron that opens a patient's login row (like the leads table). */
export type PatientRowExpansion = {
  isExpanded: (patientId: string) => boolean;
  toggle: (patientId: string) => void;
  lang: string;
  /** The viewer's role: where the «Новый запрос» chip leads. */
  role?: string;
};

const PORTAL_STATUS_DOT: Record<string, string> = {
  disabled: "bg-rose-500",
  never_logged_in: "bg-amber-400",
  active: "bg-emerald-500",
};

function portalDotState(patient: PatientSummary): string | null {
  const account = patient.portal_account;
  if (!account) return null;
  if (!account.is_active) return "disabled";
  return account.last_login_at ? "active" : "never_logged_in";
}

export function buildPatientColumns(
  tr: PatientColumnTranslations,
  rows: readonly PatientSummary[] = [],
  options: { showBalance?: boolean; expansion?: PatientRowExpansion } = {},
): ColumnDef<PatientSummary>[] {
  const dyn = deriveDynamicOptions(rows);

  const cols: ColumnDef<PatientSummary>[] = [
    {
      id: "no",
      label: translatedOrUiText(tr, "patients_col_no"),
      accessor: (p: PatientSummary) => p.patient_id,
      filterType: "text",
      sortable: true,
      searchable: true,
      required: true,
      pinned: "left",
      width: 128,
      group: "identity",
      render: (p: PatientSummary) => (
        <span className="truncate font-mono text-[11px] tabular-nums text-muted-foreground">
          {p.patient_id}
        </span>
      ),
    },
    {
      id: "status",
      label: translatedOrUiText(tr, "patients_col_status"),
      accessor: (p: PatientSummary) => (p.is_active ? "active" : "inactive"),
      filterType: "enum",
      filterOptions: [
        { value: "active", label: translatedOrUiText(tr, "common_active") },
        { value: "inactive", label: translatedOrUiText(tr, "common_inactive") },
      ],
      sortable: true,
      defaultVisible: true,
      width: 112,
      group: "identity",
      render: (p: PatientSummary) => <StatusPill active={p.is_active} tr={tr} />,
    },
    {
      id: "patient",
      label: translatedOrUiText(tr, "patients_col_patient"),
      accessor: (p: PatientSummary) => patientDisplayName(p),
      sortAccessor: (p: PatientSummary) => patientSortName(p),
      filterType: "text",
      sortable: true,
      searchable: true,
      required: true,
      pinned: "left",
      width: 240,
      align: "left",
      cellClassName: "min-w-0 whitespace-normal text-left",
      group: "identity",
      render: (p: PatientSummary) => {
        // The login row is offered to the roles that receive the login state.
        const expansion = p.portal_account !== undefined ? options.expansion : undefined;
        const expanded = expansion?.isExpanded(p.id) ?? false;
        const de = expansion?.lang === "de";
        const dot = portalDotState(p);
        return (
          <div className="flex h-full min-w-0 items-center justify-start gap-2 overflow-hidden">
            {expansion ? (
              <RowExpandButton
                expanded={expanded}
                label={
                  de
                    ? expanded ? "Portalzugang ausblenden" : "Portalzugang anzeigen"
                    : expanded ? "Скрыть доступ пациента" : "Показать доступ пациента"
                }
                testId={`patient-expand-${p.id}`}
                onToggle={() => expansion.toggle(p.id)}
              />
            ) : null}
            <div className="line-clamp-2 min-w-0 break-words text-left text-[13px] font-medium text-foreground">
              {patientDisplayName(p)}
            </div>
            {dot ? (
              <span aria-hidden="true" className={cn("size-1.5 shrink-0 rounded-full", PORTAL_STATUS_DOT[dot])} />
            ) : null}
          </div>
        );
      },
    },
    {
      id: "functional_labels",
      label: translatedOrUiText(tr, "patients_functional_labels"),
      accessor: (p: PatientSummary) => p.functional_labels,
      filterType: "tag_array",
      filterOptions: dyn.labels,
      searchable: true,
      width: 420,
      group: "identity",
      render: (p: PatientSummary) => (
        <TagListCell
          renderId="functional_labels"
          values={p.functional_labels ?? []}
          format={humanizeFunctionalLabel}
          classNameForValue={functionalLabelChipClass}
          dataValueAttribute={normalizeFunctionalLabel}
          emptyLabel={tr.common_not_set}
          maxVisible={4}
          birthday={patientBirthdayChip(
            p.birth_date,
            (options.expansion?.lang ?? getLang()) === "de" ? "de" : "ru",
          )}
          leading={
            p.portal_account?.access_requested_at || p.open_portal_requests?.length ? (
              <>
                <PortalRequestPill
                  requests={p.open_portal_requests}
                  subject={{ kind: "patient", id: p.id }}
                  role={options.expansion?.role}
                  lang={(options.expansion?.lang ?? getLang()) === "de" ? "de" : "ru"}
                />
                {p.portal_account?.access_requested_at ? (
                  <AccessRequestPill
                    requestedAt={p.portal_account.access_requested_at}
                    de={(options.expansion?.lang ?? getLang()) === "de"}
                  />
                ) : null}
              </>
            ) : null
          }
        />
      ),
    },
    {
      id: "age",
      label: translatedOrUiText(tr, "patients_col_age"),
      accessor: (p: PatientSummary) => computeAge(p.birth_date),
      filterType: "number",
      sortable: true,
      defaultVisible: true,
      width: 96,
      group: "identity",
      render: (p: PatientSummary) => {
        const age = computeAge(p.birth_date);
        return (
          <span className="font-mono tabular-nums text-xs text-foreground">
            {age != null ? age : "—"}
          </span>
        );
      },
    },
    {
      id: "insurance",
      label: translatedOrUiText(tr, "patients_insurance_type"),
      accessor: (p: PatientSummary) => p.insurance_type,
      filterType: "enum",
      filterOptions: [
        { value: "private", label: translatedOrUiText(tr, "insurance_private", "patients_insurance_private") },
        { value: "public", label: translatedOrUiText(tr, "insurance_public", "patients_insurance_public") },
        { value: "self_pay", label: translatedOrUiText(tr, "insurance_self_pay", "patients_insurance_self_pay") },
        { value: "foreign", label: translatedOrUiText(tr, "insurance_foreign", "patients_insurance_foreign") },
      ],
      sortable: true,
      searchable: true,
      defaultVisible: true,
      width: 220,
      group: "insurance",
      render: (p: PatientSummary) => (
        <span className="block min-w-0 truncate text-xs text-foreground">
          {insuranceText(p.insurance_type, tr)}
        </span>
      ),
    },
    {
      id: "insurance_provider",
      label: translatedOrUiText(tr, "patients_insurance_provider"),
      accessor: (p: PatientSummary) => p.insurance_provider,
      filterType: "enum",
      filterOptions: dyn.insuranceProviders,
      sortable: true,
      searchable: true,
      width: 180,
      group: "insurance",
      render: (p: PatientSummary) => (
        <TextCell
          renderId="insurance_provider"
          value={p.insurance_provider}
          emptyLabel={tr.common_not_set}
        />
      ),
    },
    {
      id: "phone_primary",
      label: translatedOrUiText(tr, "patients_phone_primary"),
      accessor: (p: PatientSummary) => p.phone_primary,
      filterType: "text",
      sortable: true,
      searchable: true,
      defaultVisible: true,
      width: 144,
      group: "contact",
      render: (p: PatientSummary) => (
        <span className="truncate font-mono text-[11px] text-muted-foreground tabular-nums">
          {p.phone_primary ?? "—"}
        </span>
      ),
    },
    {
      id: "email",
      label: translatedOrUiText(tr, "patients_email"),
      accessor: (p: PatientSummary) => p.email,
      filterType: "text",
      sortable: true,
      searchable: true,
      width: 220,
      group: "contact",
      render: (p: PatientSummary) => (
        <TextCell
          renderId="email"
          value={p.email}
          icon={<Mail className="size-3" />}
          mono
          emptyLabel={tr.common_not_set}
        />
      ),
    },
    {
      id: "birth_date",
      label: translatedOrUiText(tr, "patients_birth_date"),
      accessor: (p: PatientSummary) => p.birth_date,
      filterType: "date",
      sortable: true,
      width: 128,
      group: "identity",
      render: (p: PatientSummary) => (
        <span className="tabular-nums text-xs text-muted-foreground">
          {formatShortDate(p.birth_date)}
        </span>
      ),
    },
    {
      id: "gender",
      label: translatedOrUiText(tr, "patients_gender"),
      accessor: (p: PatientSummary) => p.gender,
      filterType: "enum",
      filterOptions: [
        { value: "male", label: translatedOrUiText(tr, "gender_male", "patients_gender_male") },
        { value: "female", label: translatedOrUiText(tr, "gender_female", "patients_gender_female") },
        { value: "diverse", label: translatedOrUiText(tr, "gender_diverse", "patients_gender_diverse") },
      ],
      sortable: true,
      width: 100,
      group: "identity",
      render: (p: PatientSummary) => (
        <TextCell
          renderId="gender"
          value={genderText(p.gender, tr)}
          emptyLabel={tr.common_not_set}
        />
      ),
    },
    {
      id: "nationality",
      label: translatedOrUiText(tr, "patients_nationality"),
      accessor: (p: PatientSummary) => p.nationality,
      filterType: "multi_enum",
      filterOptions: dyn.nationalities,
      sortable: true,
      searchable: true,
      width: 128,
      group: "metadata",
      render: (p: PatientSummary) => (
        <PillCell
          renderId="nationality"
          value={nationalityNameForDisplay(p.nationality, getLang())}
          emptyLabel={tr.common_not_set}
        />
      ),
    },
    {
      id: "residence_country",
      label: translatedOrUiText(tr, "patients_residence_country"),
      accessor: (p: PatientSummary) => p.residence_country,
      filterType: "multi_enum",
      filterOptions: dyn.nationalities,
      sortable: true,
      searchable: true,
      width: 128,
      group: "metadata",
      render: (p: PatientSummary) => (
        <PillCell
          renderId="residence_country"
          value={countryNameForDisplay(p.residence_country, getLang())}
          emptyLabel={tr.common_not_set}
        />
      ),
    },
    {
      id: "languages",
      label: translatedOrUiText(tr, "patients_languages"),
      accessor: (p: PatientSummary) => p.languages,
      filterType: "tag_array",
      filterOptions: dyn.languages,
      searchable: true,
      width: 160,
      group: "metadata",
      render: (p: PatientSummary) => (
        <TagListCell
          renderId="languages"
          values={p.languages ?? []}
          // Named as on the card («Немецкий»), not as codes «de / en» (QA T6-15).
          format={(code) => languageName(code, getLang())}
          emptyLabel={tr.common_not_set}
        />
      ),
    },
    {
      id: "created_at",
      label: translatedOrUiText(tr, "patients_created_at"),
      accessor: (p: PatientSummary) => p.created_at,
      filterType: "date",
      sortable: true,
      defaultVisible: true,
      width: 96,
      group: "audit",
      render: (p: PatientSummary) => (
        <span className="tabular-nums text-[11px] text-muted-foreground">
          {formatRelativeDate(p.created_at, tr)}
        </span>
      ),
    },
  ];
  if (options.showBalance) {
    const balanceColumn: ColumnDef<PatientSummary> = {
      id: "account_balance",
      label: translatedOrUiText(tr, "invoices_workspace_balance"),
      accessor: (patient) => {
        const shown = patientListBalance(patient.account_balance_summary, getLang());
        const value = shown ? shown.amount : Number(patient.account_balance);
        return Number.isFinite(value) ? value : null;
      },
      filterType: "number",
      sortable: true,
      defaultVisible: true,
      width: 190,
      group: "financial",
      render: (patient) => {
        // The figure and word of the card header (QA verify2 B-3).
        const shown = patientListBalance(patient.account_balance_summary, getLang());
        const side = shown?.side ?? patient.account_balance_side;
        const rawValue = shown ? shown.amount : Number(patient.account_balance);
        if (!side || !Number.isFinite(rawValue)) {
          return <span className="text-xs text-muted-foreground/60">—</span>;
        }
        if (side === "reconciliation_required") {
          return (
            <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-amber-700">
              <AlertTriangle className="size-3.5" />
              {patientColumnText(tr, "patients_balance_reconciliation_required")}
            </span>
          );
        }

        const isDebt = side === "debit" && rawValue > 0;
        const isCredit = side === "credit" && rawValue < 0;
        return (
          <span
            className={cn(
              "inline-flex items-center gap-1.5 whitespace-nowrap font-mono text-xs font-semibold tabular-nums",
              isDebt
                ? "text-red-600"
                : isCredit
                  ? "text-emerald-600"
                  : "text-foreground",
            )}
          >
            {formatMoneyAmount(Math.abs(rawValue), patient.account_balance_currency ?? "EUR")}
            {isDebt ? (
              <span className="font-sans text-[10px] font-medium">
                {patientColumnText(tr, "patients_balance_debt")}
              </span>
            ) : null}
            {isCredit ? (
              <span className="font-sans text-[10px] font-medium">
                {shown?.creditLabel ?? patientColumnText(tr, "patients_balance_credit")}
              </span>
            ) : null}
          </span>
        );
      },
    };
    const labelsIndex = cols.findIndex((column) => column.id === "functional_labels");
    cols.splice(labelsIndex >= 0 ? labelsIndex + 1 : 0, 0, balanceColumn);
  }
  return cols;
}

type TextCellProps = {
  emptyLabel?: string;
  icon?: ReactNode;
  mono?: boolean;
  renderId: string;
  value?: ReactNode;
};

function TextCell({ emptyLabel = "—", icon, mono = false, renderId, value }: TextCellProps) {
  const isEmpty =
    value == null ||
    value === "" ||
    (Array.isArray(value) && value.length === 0);
  return (
    <div data-patient-cell-render={renderId} className="flex min-w-0 items-center gap-1.5">
      {icon ? (
        <span className="shrink-0 text-muted-foreground/70">{icon}</span>
      ) : null}
      <span
        className={cn(
          "min-w-0 truncate text-xs",
          mono && "font-mono text-[11px] tabular-nums",
          isEmpty ? "text-muted-foreground/60" : "text-muted-foreground",
        )}
      >
        {isEmpty ? emptyLabel || "—" : value}
      </span>
    </div>
  );
}

type PillCellProps = {
  emptyLabel?: string;
  renderId: string;
  value?: string | null;
};

function PillCell({ emptyLabel = "—", renderId, value }: PillCellProps) {
  if (!value) {
    return <TextCell renderId={renderId} value={null} emptyLabel={emptyLabel} />;
  }
  return (
    <div data-patient-cell-render={renderId} className="flex min-w-0 items-center">
      <span className="min-w-0 truncate rounded-md bg-muted px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground">
        {value}
      </span>
    </div>
  );
}

type TagListCellProps = {
  classNameForValue?: (value: string) => string;
  dataValueAttribute?: (value: string) => string;
  emptyLabel?: string;
  format?: (value: string) => string;
  /** «День рождения» of a patient with a birthday today, first in the cell. */
  birthday?: ReactNode;
  /** Rendered before the tags (and instead of the empty label). */
  leading?: ReactNode;
  maxVisible?: number;
  renderId: string;
  values: readonly string[];
};

function TagListCell({
  birthday,
  classNameForValue,
  dataValueAttribute,
  emptyLabel = "—",
  format = (value) => value,
  leading,
  maxVisible = 3,
  renderId,
  values,
}: TagListCellProps) {
  const normalized = values.filter(Boolean);
  if (normalized.length === 0 && !leading && !birthday) {
    return <TextCell renderId={renderId} value={null} emptyLabel={emptyLabel} />;
  }

  const visible = normalized.slice(0, maxVisible);
  const hiddenCount = normalized.length - visible.length;

  return (
    <div data-patient-cell-render={renderId} className="flex min-w-0 items-center gap-1 overflow-hidden">
      {birthday}
      {leading}
      {visible.map((value) => (
        <span
          key={value}
          data-patient-functional-label={dataValueAttribute?.(value)}
          className={cn(
            "shrink-0 whitespace-nowrap rounded-md border px-1.5 py-0.5 font-mono text-[11px] font-medium",
            classNameForValue ? classNameForValue(value) : "border-transparent bg-muted text-muted-foreground",
          )}
        >
          {format(value)}
        </span>
      ))}
      {hiddenCount > 0 ? (
        <span className="shrink-0 rounded-md bg-muted/70 px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground">
          +{hiddenCount}
        </span>
      ) : null}
    </div>
  );
}

/** Open «Passwort vergessen?» request of the patient's login, visible without expanding the row. */
function AccessRequestPill({ requestedAt, de }: { requestedAt: string; de: boolean }) {
  const label = de ? "Neuer Zugang angefragt" : "Просит новый доступ";
  return (
    <span
      data-testid="patient-access-request"
      title={`${label} · ${formatAppDateTime(requestedAt)}`}
      className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full border border-rose-500/25 bg-rose-500/10 px-2 py-0.5 text-[10px] font-semibold leading-4 text-rose-700 dark:border-rose-400/25 dark:bg-rose-400/10 dark:text-rose-300"
    >
      <KeyRound aria-hidden="true" className="size-3 shrink-0" />
      {label}
    </span>
  );
}

type StatusPillProps = { active: boolean; tr: Record<string, string> };

function StatusPill({ active, tr }: StatusPillProps) {
  const status = active ? "active" : "inactive";
  return (
    <span
      data-patient-cell-render="status"
      data-patient-status-pill={status}
      className={cn(
        "inline-flex max-w-full items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10px] font-semibold leading-4",
        active
          ? "border-emerald-500/25 bg-emerald-500/10 text-emerald-700 dark:border-emerald-400/25 dark:bg-emerald-400/10 dark:text-emerald-300"
          : "border-rose-500/25 bg-rose-500/10 text-rose-700 dark:border-rose-400/25 dark:bg-rose-400/10 dark:text-rose-300",
      )}
    >
      <span
        className={cn(
          "size-1.5 rounded-full",
          active ? "bg-emerald-500" : "bg-rose-500",
        )}
      />
      {active ? translatedOrUiText(tr, "common_active") : translatedOrUiText(tr, "common_inactive")}
    </span>
  );
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `usePatientColumnLabels()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const PATIENT_COLUMN_LANGUAGE_HELPERS = {
  buildPatientColumns,
};

export function usePatientColumnLabels() {
  return useLanguageBound(PATIENT_COLUMN_LANGUAGE_HELPERS);
}
