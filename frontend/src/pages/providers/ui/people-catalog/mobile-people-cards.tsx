import { memo } from "react";
import { Building2, Stethoscope, UserRound } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useLanguageBound, type Lang } from "@/lib/i18n";
import type { ProviderPeopleRow } from "../../model/people-types";
import { CountsInline, PersonTypeBadge, ProviderTypeBadge } from "./people-cells";
import {
  contactSummary,
  genderLabel,
  isContactPersonType,
  localizedFallback,
  personDisplayName,
  roleLabel,
  specializationSummary,
  uiLabel,
  type ProviderPeopleCatalogRow,
} from "./people-helpers";

const MOBILE_CARDS_LANGUAGE_HELPERS = {
  roleLabel,
};

export const MobilePeopleCards = memo(function MobilePeopleCards({
  forceNonMedical,
  labels,
  lang,
  loading,
  rows,
  uiText,
  onOpenPerson,
  onOpenProvider,
}: {
  forceNonMedical: boolean;
  labels: Record<string, string>;
  lang: Lang;
  loading: boolean;
  rows: readonly ProviderPeopleCatalogRow[];
  uiText: Record<string, string>;
  onOpenPerson: (personId: string, row: ProviderPeopleRow) => void;
  onOpenProvider: (providerId: string, row: ProviderPeopleRow) => void;
}) {
  const { roleLabel: boundRoleLabel } = useLanguageBound(
    MOBILE_CARDS_LANGUAGE_HELPERS,
  );
  if (loading) {
    return (
      <div className="space-y-2 md:hidden">
        {Array.from({ length: 4 }).map((_, index) => (
          <div
            key={`provider-people-skeleton-${index + 1}`}
            className="h-32 animate-pulse rounded-lg border border-border bg-muted/35"
          />
        ))}
      </div>
    );
  }

  if (rows.length === 0) {
    return (
      <div className="py-3 text-sm text-muted-foreground md:hidden">
        {labels.common_no_results ?? localizedFallback(lang, "Keine Ergebnisse", "Нет результатов")}
      </div>
    );
  }

  return (
    <div className="space-y-2 md:hidden">
      {rows.map((row) => (
        <article
          key={`${row.person_type}:${row.shared_identity_id ?? row.person_id}`}
          className="rounded-lg bg-card p-3 [content-visibility:auto] [contain-intrinsic-size:auto_190px]"
        >
          <div className="flex items-start gap-2.5">
            <div className="flex size-5 shrink-0 items-center justify-center text-foreground">
              {row.person_type === "doctor" &&
              !isContactPersonType(row.person_type, row.provider_type, forceNonMedical) ? (
                <Stethoscope className="size-4" />
              ) : (
                <UserRound className="size-4" />
              )}
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                <h4 className="min-w-0 max-w-full break-words text-sm font-semibold text-foreground">
                  {personDisplayName(row, forceNonMedical)}
                </h4>
                <PersonTypeBadge
                  forceNonMedical={forceNonMedical}
                  labels={labels}
                  lang={lang}
                  row={row}
                  uiText={uiText}
                />
              </div>
              <p className="mt-1 break-words text-xs text-muted-foreground">
                {boundRoleLabel(row, labels, uiText, lang)}
              </p>
              {row.providerRows.length === 1 ? (
                <p className="mt-1.5 break-words text-xs text-muted-foreground">
                  {row.provider_name}
                </p>
              ) : (
                <details className="mt-1.5 text-xs text-muted-foreground">
                  <summary className="cursor-pointer select-none font-medium text-foreground/75">
                    {row.providerRows.length} {localizedFallback(lang, "Provider", "провайдера")}
                  </summary>
                  <div className="mt-1 space-y-1 border-l border-border pl-2">
                    {row.providerRows.map((providerRow) => (
                      <button
                        key={providerRow.provider_id}
                        type="button"
                        className="block max-w-full truncate text-left hover:text-[var(--brand)]"
                        onClick={() => onOpenProvider(providerRow.provider_id, providerRow)}
                      >
                        {providerRow.provider_name}
                      </button>
                    ))}
                  </div>
                </details>
              )}
              <div className="mt-1.5 flex flex-wrap gap-1.5">
                <ProviderTypeBadge labels={labels} providerType={row.provider_type} />
                <Badge
                  variant="outline"
                  className="rounded-full border-border bg-muted/30 text-[10px] text-muted-foreground"
                >
                  {genderLabel(row.gender, labels)}
                </Badge>
              </div>
            </div>
          </div>

          <div className="mt-2.5 space-y-1.5 text-xs text-muted-foreground">
            {!forceNonMedical ? (
              <p className="break-words">
                <span className="font-medium text-foreground/75">
                  {labels.providers_fachbereich ?? localizedFallback(lang, "Fachbereich", "Специализация")}:{" "}
                </span>
                {specializationSummary(row, lang, labels.common_not_set ?? "-")}
              </p>
            ) : null}
            <p className="break-words">
              <span className="font-medium text-foreground/75">
                {uiLabel(uiText, "providers_contacts", localizedFallback(lang, "Kontakte", "Контакты"))}:{" "}
              </span>
              {contactSummary(row, labels.common_not_set ?? "-")}
            </p>
          </div>

          <div className="mt-2.5">
            <CountsInline labels={labels} row={row} uiText={uiText} />
          </div>

          <div className="mt-2.5 grid grid-cols-2 gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 justify-center rounded-lg bg-muted/20"
              onClick={() => {
                const providerRow = row.providerRows[0] ?? row;
                onOpenPerson(providerRow.person_id, providerRow);
              }}
            >
              <UserRound className="size-3.5" />
              {uiLabel(uiText, "providers_people_open_person", localizedFallback(lang, "Person öffnen", "Открыть человека"))}
            </Button>
            {row.providerRows.length === 1 ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 justify-center rounded-lg bg-muted/20"
                onClick={() => onOpenProvider(row.provider_id, row)}
              >
                <Building2 className="size-3.5" />
                {uiLabel(uiText, "providers_open_provider", localizedFallback(lang, "Provider öffnen", "Открыть провайдера"))}
              </Button>
            ) : (
              <span />
            )}
          </div>
        </article>
      ))}
    </div>
  );
});
