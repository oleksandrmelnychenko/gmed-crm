import { useMemo } from "react";
import { Pencil, Plus } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  seedTaxProfileText,
  taxProfileLabel,
  vatCategoryLabel,
} from "../../model/finance-catalog-model";
import type { TaxProfile } from "../../model/types";

export type TaxProfilesTableSectionProps = {
  loading: boolean;
  taxProfiles: TaxProfile[];
  canManageTaxProfiles: boolean;
  onCreateTaxProfile: () => void;
  onEditTaxProfile: (profile: TaxProfile) => void;
};

export function TaxProfilesTableSection({
  loading,
  taxProfiles,
  canManageTaxProfiles,
  onCreateTaxProfile,
  onEditTaxProfile,
}: TaxProfilesTableSectionProps) {
  const { t, lang } = useLang();

  const taxProfileColumns = useMemo<ColumnDef<TaxProfile>[]>(
    () => [
      {
        id: "name",
        label: t.finance_catalog_tax_profile_prefix,
        accessor: (profile) =>
          taxProfileLabel(profile.name, profile.profile_key, t, lang),
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 260,
        render: (profile) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="truncate font-mono text-xs text-foreground">
              {taxProfileLabel(profile.name, profile.profile_key, t, lang)}
            </span>
            {profile.is_default ? (
              <Badge
                variant="outline"
                className="shrink-0 rounded-full border-sky-200 bg-sky-50 text-sky-700"
              >
                {t.finance_catalog_default_badge}
              </Badge>
            ) : null}
          </div>
        ),
      },
      {
        id: "vat_rate",
        label: t.finance_catalog_vat_label,
        accessor: (profile) => Number(profile.vat_rate) || 0,
        filterType: "number",
        sortable: true,
        width: 100,
        render: (profile) => (
          <span className="tabular-nums text-foreground">
            {String(profile.vat_rate).replace(".", ",")} %
          </span>
        ),
      },
      {
        id: "category",
        label: t.finance_catalog_source,
        accessor: (profile) => vatCategoryLabel(profile.vat_category, t),
        filterType: "text",
        sortable: true,
        searchable: true,
        width: 220,
        render: (profile) => (
          <span className="truncate text-foreground">
            {vatCategoryLabel(profile.vat_category, t)}
          </span>
        ),
      },
      {
        id: "description",
        label: t.revenue_agency_service_description_label,
        accessor: (profile) =>
          seedTaxProfileText(
            profile.profile_key,
            profile.description,
            "description",
            lang,
          ) ??
          profile.description ??
          "",
        filterType: "text",
        searchable: true,
        width: 320,
        render: (profile) => {
          const description =
            seedTaxProfileText(
              profile.profile_key,
              profile.description,
              "description",
              lang,
            ) ?? profile.description;
          return (
            <span
              className="truncate text-foreground"
              title={description ?? undefined}
            >
              {description || "—"}
            </span>
          );
        },
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (profile) => (profile.is_active ? "active" : "inactive"),
        filterType: "enum",
        filterOptions: [
          { value: "active", label: t.common_active },
          { value: "inactive", label: t.finance_catalog_status_archived },
        ],
        sortable: true,
        width: 110,
        render: (profile) => (
          <Badge
            variant="outline"
            className={cn(
              "w-fit rounded-full",
              profile.is_active
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-slate-200 bg-slate-50 text-slate-600",
            )}
          >
            {profile.is_active
              ? t.common_active
              : t.finance_catalog_status_archived}
          </Badge>
        ),
      },
    ],
    [lang, t],
  );

  return (
    <DataTableSurface
      loading={loading}
      rows={taxProfiles}
      columns={taxProfileColumns}
      dictionary={t as unknown as Record<string, string>}
      rowId={(profile) => profile.id}
      mobilePrimaryColumnId="name"
      mobileDetailColumnIds={["vat_rate", "category", "status", "description"]}
      emptyState={<EmptyCell>{t.finance_catalog_empty_tax_profiles}</EmptyCell>}
      toolbarStart={
        <>
          <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
            <span
              aria-hidden
              className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]"
            />
            {t.finance_catalog_tax_profiles}
          </span>
          <span
            aria-hidden
            className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block"
          />
          {canManageTaxProfiles ? (
            <Button
              type="button"
              className="min-h-9 rounded-md px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={onCreateTaxProfile}
            >
              <Plus className="size-4" />
              {t.finance_catalog_new_tax_profile}
            </Button>
          ) : null}
        </>
      }
      rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
      rowActionsWidth={44}
      rowActions={
        canManageTaxProfiles
          ? (profile) => (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                onClick={() => onEditTaxProfile(profile)}
                aria-label={t.finance_catalog_edit}
                title={t.finance_catalog_edit}
              >
                <Pencil className="size-3.5" />
              </Button>
            )
          : undefined
      }
    />
  );
}
