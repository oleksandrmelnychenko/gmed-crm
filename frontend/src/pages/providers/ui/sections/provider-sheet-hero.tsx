import type { ReactNode } from "react";
import {
  Archive,
  BadgeCheck,
  CalendarClock,
  LoaderCircle,
  Mail,
  MapPin,
  Pencil,
  Phone,
  ShieldCheck,
  Star,
  Stethoscope,
} from "lucide-react";

import { StatusActionPill } from "@/components/status-action-pill";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  providerPrimaryActionButtonClassName,
  providerTypeBadgeClass,
} from "../../appearance/providers-page-appearance";
import {
  compactDateTime,
  formatWeeklyAvailabilityDisplayItems,
  useProviderListLabels,
} from "../../model/list-model";
import {
  formatProviderRating,
  insuranceTypeText,
  specializationText,
  useProvidersPageLanguageHelpers,
} from "../../model/providers-page-helpers";
import type { ProviderDetail, ProviderPermissions } from "../../model/types";
import { ProviderStatusPill } from "../provider-status-pill";
import {
  localizedProviderMeta,
  providerFullAddressLine,
  WeeklyAvailabilityBadgeList,
} from "../shared/provider-detail-primitives";

function HeroInfoTableRow({
  icon: Icon,
  label,
  children,
  className,
}: {
  icon: typeof MapPin;
  label: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "grid min-w-0 content-start gap-x-3 gap-y-1 py-1.5 sm:grid-cols-[10.25rem_minmax(0,1fr)]",
        className,
      )}
    >
      <div className="flex min-w-0 items-start gap-2 text-xs font-medium leading-5 text-foreground">
        <Icon className="mt-0.5 size-3.5 shrink-0 text-foreground/75" />
        <span className="min-w-0 break-words">{label}</span>
      </div>
      <div className="-mt-0.5 min-w-0 break-words text-sm font-semibold leading-5 text-foreground">
        {children}
      </div>
    </div>
  );
}

function HeroAvailabilityTable({
  value,
}: {
  value: string | null | undefined;
}) {
  const { t, lang } = useLang();
  const rows = formatWeeklyAvailabilityDisplayItems(value, lang);
  if (rows.length === 0) return <span>{t.common_not_set}</span>;

  return (
    <WeeklyAvailabilityBadgeList
      value={value}
      className="max-w-none gap-1.5 [&>span]:px-2 [&>span]:py-0.5 [&>span]:text-[10px]"
    />
  );
}

export function ProviderSheetHero({
  detail,
  providerActionBusy,
  permissions,
  onActivate,
  onDeactivate,
  onDelete,
  onEdit,
}: {
  detail: ProviderDetail;
  providerActionBusy: string | null;
  permissions: ProviderPermissions;
  onActivate: () => Promise<void>;
  onDeactivate: () => Promise<void>;
  onDelete: () => void;
  onEdit?: () => void;
}) {
  const { taxonomyLeafLabel } = useProvidersPageLanguageHelpers();
  const { providerOrganizationLevelLabel, providerTypeLabel } = useProviderListLabels();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const l = (key: string) => t.uiText[key] ?? key;
  const isMedical = detail.provider_type === "medical";
  const addressLine = providerFullAddressLine(detail, lang);
  const metaLine = [
    detail.legal_name && detail.legal_name !== detail.name ? detail.legal_name : null,
    localizedProviderMeta(detail, lang),
  ]
    .filter(Boolean)
    .join(" - ");
  const insuranceTypeLine = insuranceTypeText(detail.insurance_providers, t);
  const specializationLine = specializationText(detail.specializations, detail.fachbereich, lang);
  const taxonomyLine = taxonomyLeafLabel(detail.taxonomy_node, detail.taxonomy_path, lang);
  const internalRatingLabel = formatProviderRating(detail.internal_rating, t.common_not_set);

  return (
    <section className="rounded-xl bg-card p-3">
      <div className="space-y-2">
        <div className="flex flex-col gap-3 xl:flex-row xl:items-start xl:justify-between">
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-start gap-2">
              <h2 className="min-w-0 text-xl font-semibold leading-tight text-foreground [overflow-wrap:anywhere]">
                {detail.name}
              </h2>
              <span className="shrink-0">
                {permissions.canManageRegistry ? (
                  <StatusActionPill
                    isActive={detail.is_active}
                    activeLabel={t.common_active}
                    inactiveLabel={t.common_inactive}
                    toggleActiveLabel={l("providers_deactivate")}
                    toggleInactiveLabel={l("providers_activate")}
                    onToggle={() => (detail.is_active ? onDeactivate() : onActivate())}
                  />
                ) : (
                  <ProviderStatusPill active={detail.is_active} labels={tr} />
                )}
              </span>
            </div>
            <p className="mt-1.5 break-words text-sm text-muted-foreground">
              {metaLine || t.common_not_set}
            </p>
            <div className="mt-2 flex flex-wrap items-center gap-1.5">
              <Badge
                variant="outline"
                className={cn(
                  "rounded-full px-2 py-0.5 text-xs font-medium",
                  providerTypeBadgeClass(isMedical),
                )}
              >
                {providerTypeLabel(detail.provider_type, tr)}
              </Badge>
              <Badge
                variant="outline"
                className="rounded-full border-border bg-muted/30 px-2 py-0.5 text-xs font-medium text-muted-foreground"
              >
                {providerOrganizationLevelLabel(detail.organization_level)}
              </Badge>
              {taxonomyLine ? (
                <Badge
                  variant="outline"
                  className="max-w-full rounded-full border-border bg-muted/30 px-2 py-0.5 text-xs font-medium text-muted-foreground"
                >
                  <span className="truncate">{taxonomyLine}</span>
                </Badge>
              ) : null}
              {detail.parent_provider_name ? (
                <Badge
                  variant="outline"
                  className="rounded-full border-border bg-muted/30 px-2 py-0.5 text-xs font-medium text-muted-foreground"
                >
                  {detail.parent_provider_name}
                </Badge>
              ) : null}
              <Badge
                variant="outline"
                className="rounded-full border-border/60 bg-muted/30 px-2 py-0.5 text-[11px] font-normal text-muted-foreground/80"
              >
                {t.providers_created_at}: {compactDateTime(detail.created_at, t.common_not_set)}
              </Badge>
            </div>
          </div>
          <div className="flex shrink-0 text-left">
            {(Boolean(onEdit) && permissions.canEditProvider) || permissions.canManageRegistry ? (
              <div className="flex w-full flex-wrap items-center gap-1.5">
                {onEdit ? (
                  <Button
                    type="button"
                    variant="default"
                    size="sm"
                    className={cn(providerPrimaryActionButtonClassName, "justify-center gap-1.5")}
                    onClick={onEdit}
                  >
                    <Pencil className="size-3.5" />
                    {l("patients_edit")}
                  </Button>
                ) : null}
                {permissions.canManageRegistry ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 justify-center gap-1.5 text-destructive hover:text-destructive"
                    disabled={providerActionBusy === "delete"}
                    onClick={onDelete}
                  >
                    {providerActionBusy === "delete" ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : (
                      <Archive className="size-3.5" />
                    )}
                    {t.common_archive}
                  </Button>
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
        <div className="grid gap-x-6 border-t border-border/60 pt-2 md:grid-cols-2">
          <HeroInfoTableRow icon={MapPin} label={l("patients_address")}>
            {addressLine || localizedProviderMeta(detail, lang) || t.common_not_set}
          </HeroInfoTableRow>
          <HeroInfoTableRow icon={Phone} label={t.field_phone}>
            {detail.phone || t.common_not_set}
          </HeroInfoTableRow>
          <HeroInfoTableRow icon={Mail} label={t.field_email}>
            {detail.email || t.common_not_set}
          </HeroInfoTableRow>
          <HeroInfoTableRow icon={Star} label={t.providers_internal_rating}>
            <span className="break-words">
              <span>{internalRatingLabel}</span>
              {detail.internal_rating_note ? (
                <span className="font-medium"> · {detail.internal_rating_note}</span>
              ) : null}
            </span>
          </HeroInfoTableRow>
          <HeroInfoTableRow icon={BadgeCheck} label={l("providers_tax_id")}>
            {detail.tax_id || t.common_not_set}
          </HeroInfoTableRow>
          {isMedical ? (
            <HeroInfoTableRow icon={ShieldCheck} label={t.patients_insurance_type}>
              {insuranceTypeLine || t.common_not_set}
            </HeroInfoTableRow>
          ) : null}
          {isMedical ? (
            <HeroInfoTableRow icon={Stethoscope} label={t.providers_fachbereich}>
              {specializationLine || t.common_not_set}
            </HeroInfoTableRow>
          ) : null}
          <HeroInfoTableRow
            icon={CalendarClock}
            label={l("providers_opening_hours")}
            className="md:col-span-2"
          >
            <HeroAvailabilityTable value={detail.opening_hours} />
          </HeroInfoTableRow>
        </div>
      </div>
    </section>
  );
}
