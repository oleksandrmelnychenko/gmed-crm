import { createContext, useContext } from "react";
import { ArrowUpRight, Building2, ChevronDown, CornerDownRight } from "lucide-react";

import type { ColumnDef } from "@/components/data-table/types";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { compactDateTime } from "../../model/list-model";
import type { ProviderPeopleRow } from "../../model/people-types";
import {
  ContactLine,
  CountsInline,
  PersonIdentityCell,
  PersonTypeBadge,
  ProviderTypeBadge,
} from "./people-cells";
import {
  catalogRowIdentity,
  contactSummary,
  genderLabel,
  localizedFallback,
  personTypeLabel,
  primaryContactValue,
  providerCatalogLabel,
  readableCode,
  roleChipTone,
  roleLabel,
  specializationSummary,
  uiLabel,
  visibleCounts,
  type ProviderPeopleCatalogRow,
} from "./people-helpers";

const EMPTY_EXPANDED_DOCTORS: ReadonlySet<string> = new Set();

export const PeopleExpandedDoctorsContext =
  createContext<ReadonlySet<string>>(EMPTY_EXPANDED_DOCTORS);

function ExpandableDoctorProviderCell({
  row,
  lang,
  fallbackExpanded,
  onToggleExpanded,
}: {
  row: ProviderPeopleCatalogRow;
  lang: Lang;
  fallbackExpanded?: ReadonlySet<string>;
  onToggleExpanded: (row: ProviderPeopleCatalogRow) => void;
}) {
  const expandedFromContext = useContext(PeopleExpandedDoctorsContext);
  const expandedDoctors = fallbackExpanded ?? expandedFromContext;
  const expanded = expandedDoctors.has(catalogRowIdentity(row));
  return (
    <button
      type="button"
      className="flex w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 text-left text-xs font-medium text-foreground transition hover:bg-muted/40 hover:text-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
      aria-expanded={expanded}
      title={row.providerRows.map((providerRow) => providerRow.provider_name).join("\n")}
      onClick={(event) => {
        event.stopPropagation();
        onToggleExpanded(row);
      }}
    >
      <Building2 className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="truncate">
        {row.providerRows.length} {localizedFallback(lang, "Provider", "провайдера")}
      </span>
      <ChevronDown
        className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", expanded && "rotate-180")}
      />
    </button>
  );
}

export function buildPeopleColumns(
  labels: Record<string, string>,
  uiText: Record<string, string>,
  lang: Lang,
  forceNonMedical: boolean,
  onOpenProvider: (providerId: string, row: ProviderPeopleRow) => void,
  expandedDoctors: ReadonlySet<string> | undefined,
  onToggleExpanded: (row: ProviderPeopleCatalogRow) => void,
  personCodes: ReadonlyMap<string, string> = new Map(),
): ColumnDef<ProviderPeopleCatalogRow>[] {
  const notSet = labels.common_not_set ?? "-";
  const providerLabel = providerCatalogLabel(labels, lang, forceNonMedical);
  const personCode = (row: ProviderPeopleCatalogRow) =>
    personCodes.get(row.person_id) ?? row.person_id.slice(0, 8).toUpperCase();

  const columns: ColumnDef<ProviderPeopleCatalogRow>[] = [
    {
      id: "person_code",
      label: uiLabel(uiText, "providers_people_person_code", "ID"),
      accessor: (row) => (row.isProviderChild ? "" : personCode(row)),
      filterType: "text",
      searchable: true,
      sortable: true,
      pinned: "left",
      width: 110,
      group: "identity",
      render: (row) =>
        row.isProviderChild ? null : (
          <span className="font-mono text-xs text-foreground">
            {personCode(row)}
          </span>
        ),
    },
    {
      id: "person",
      label: uiLabel(uiText, "providers_people_person", localizedFallback(lang, "Person", "Человек")),
      accessor: (row) => row.name,
      filterType: "text",
      searchable: true,
      sortable: true,
      required: true,
      pinned: "left",
      width: 300,
      group: "identity",
      render: (row) => {
        if (row.isProviderChild) {
          return (
            <button
              type="button"
              className="group/provider flex w-full min-w-0 items-center gap-1.5 pl-7 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
              onClick={(event) => {
                event.stopPropagation();
                onOpenProvider(row.provider_id, row);
              }}
            >
              <CornerDownRight className="size-3 shrink-0 text-muted-foreground/60" />
              <Building2 className="size-3.5 shrink-0 text-muted-foreground" />
              <span className="truncate font-mono text-xs text-muted-foreground group-hover/provider:text-[var(--brand)]">
                {row.provider_name}
              </span>
            </button>
          );
        }
        return <PersonIdentityCell forceNonMedical={forceNonMedical} row={row} />;
      },
    },
    {
      id: "role",
      label: uiLabel(uiText, "providers_people_role", localizedFallback(lang, "Funktion", "Должность")),
      accessor: (row) => roleLabel(row, labels, uiText, lang),
      filterType: "text",
      searchable: true,
      sortable: true,
      width: 240,
      group: "identity",
      render: (row) => (
        <div className="flex min-w-0 items-center gap-1.5">
          <span
            className={cn(
              "shrink-0 whitespace-nowrap rounded-md border px-1.5 py-0.5 font-mono text-[11px] font-medium",
              roleChipTone(row.role_code),
            )}
          >
            {roleLabel(row, labels, uiText, lang)}
          </span>
          {row.subrole ? (
            <span className="truncate font-mono text-[10px] text-foreground">
              {readableCode(row.subrole, "")}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: "person_type",
      label: uiLabel(uiText, "providers_people_type", localizedFallback(lang, "Personentyp", "Тип человека")),
      accessor: (row) =>
        personTypeLabel(row.person_type, labels, uiText, lang, row.provider_type, forceNonMedical),
      filterType: "enum",
      filterOptions: [
        { value: "doctor", label: personTypeLabel("doctor", labels, uiText, lang, "", forceNonMedical) },
        { value: "staff", label: personTypeLabel("staff", labels, uiText, lang) },
      ],
      sortable: true,
      width: 130,
      group: "identity",
      render: (row) => (
        <PersonTypeBadge
          forceNonMedical={forceNonMedical}
          labels={labels}
          lang={lang}
          row={row}
          uiText={uiText}
        />
      ),
    },
    {
      id: "provider",
      label: providerLabel,
      accessor: (row) => row.provider_name,
      filterType: "text",
      searchable: true,
      sortable: true,
      width: 260,
      group: "provider",
      render: (row) => {
        if (row.isProviderChild) {
          return (
            <span className="px-1.5">
              <ProviderTypeBadge labels={labels} providerType={row.provider_type} />
            </span>
          );
        }

        if (row.providerRows.length > 1) {
          return (
            <ExpandableDoctorProviderCell
              row={row}
              lang={lang}
              fallbackExpanded={expandedDoctors}
              onToggleExpanded={onToggleExpanded}
            />
          );
        }

        const primary = row.providerRows[0] ?? row;
        return (
          <button
            type="button"
            className="group/provider flex w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 text-left transition hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
            onClick={(event) => {
              event.stopPropagation();
              onOpenProvider(primary.provider_id, primary);
            }}
          >
            <Building2 className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="truncate text-xs font-medium text-foreground group-hover/provider:text-[var(--brand)]">
              {primary.provider_name}
            </span>
            <ArrowUpRight className="size-3 shrink-0 text-muted-foreground transition group-hover/provider:-translate-y-0.5 group-hover/provider:translate-x-0.5 group-hover/provider:text-[var(--brand)]" />
            <span className="shrink-0">
              <ProviderTypeBadge labels={labels} providerType={primary.provider_type} />
            </span>
          </button>
        );
      },
    },
    {
      id: "gender",
      label: uiLabel(uiText, "patients_gender", labels.patients_gender ?? localizedFallback(lang, "Geschlecht", "Пол")),
      accessor: (row) => genderLabel(row.gender, labels),
      filterType: "enum",
      filterOptions: [
        { value: "male", label: genderLabel("male", labels) },
        { value: "female", label: genderLabel("female", labels) },
        { value: "unknown", label: genderLabel("unknown", labels) },
      ],
      sortable: true,
      width: 120,
      group: "identity",
      render: (row) => (
        <span className="truncate text-xs text-foreground">
          {genderLabel(row.gender, labels)}
        </span>
      ),
    },
    {
      id: "specializations",
      label: uiLabel(uiText, "providers_doctor_specializations", localizedFallback(lang, "Spezialisierungen", "Специализации")),
      accessor: (row) => specializationSummary(row, lang, ""),
      filterType: "text",
      searchable: true,
      sortable: true,
      width: 220,
      group: "clinical",
      render: (row) => (
        <span className="truncate text-xs text-foreground">
          {specializationSummary(row, lang, notSet)}
        </span>
      ),
    },
    {
      id: "contacts",
      label: uiLabel(uiText, "providers_contacts", localizedFallback(lang, "Kontakte", "Контакты")),
      accessor: (row) => contactSummary(row, ""),
      filterType: "text",
      searchable: true,
      sortable: false,
      width: 240,
      group: "contact",
      render: (row) => {
        const phone = primaryContactValue(row, "phone");
        const email = primaryContactValue(row, "email");
        if (!phone && !email) {
          return <span className="text-xs text-foreground">{notSet}</span>;
        }
        return (
          <div className="flex min-w-0 items-center gap-2.5 text-xs text-foreground">
            {phone ? <ContactLine icon="phone" value={phone} /> : null}
            {email ? <ContactLine icon="email" value={email} /> : null}
          </div>
        );
      },
    },
    {
      id: "counts",
      label: uiLabel(uiText, "providers_people_counts", localizedFallback(lang, "Kennzahlen", "Показатели")),
      accessor: (row) => visibleCounts(row).map((count) => count.value).join(" "),
      filterType: "number",
      sortable: false,
      width: 210,
      group: "activity",
      render: (row) => <CountsInline labels={labels} row={row} uiText={uiText} />,
    },
    {
      id: "last_interaction_at",
      label: labels.providers_last_activity ?? localizedFallback(lang, "Letzte Aktivität", "Последняя активность"),
      accessor: (row) => row.last_interaction_at,
      filterType: "date",
      sortable: true,
      width: 160,
      group: "activity",
      render: (row) => (
        <span className="truncate text-xs text-foreground">
          {compactDateTime(row.last_interaction_at, notSet)}
        </span>
      ),
    },
  ];

  return forceNonMedical ? columns.filter((column) => column.group !== "clinical") : columns;
}
