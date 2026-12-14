import {
  cloneElement,
  isValidElement,
  useId,
  type ReactElement,
  type ReactNode,
} from "react";
import { ArrowUpRight, CircleAlert, LoaderCircle, type LucideIcon } from "lucide-react";

import { tokens } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Label } from "@/components/ui/label";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { documentSelectClassName } from "../../appearance/document-tones";
import {
  documentCategoryOptionLabel,
  type DocumentsPageText,
  type DocumentsPageTranslations,
} from "../../model/document-page-helpers";
import { medicalSpecialties } from "../../model/medical-specialty";
import type { CategoryOption, DocumentShare, ProviderOption } from "../../model/types";

export function SpecialtySelect({
  value,
  categories,
  lang,
  onChange,
}: {
  value: string;
  categories: readonly CategoryOption[];
  lang: "de" | "ru";
  onChange: (value: string) => void;
}) {
  const specialties = medicalSpecialties(categories);
  return (
    <Field label={lang === "de" ? "Fachgebiet" : "Специализация"}>
      <NativeComboboxSelect
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className={documentSelectClassName}
      >
        <option value="">{lang === "de" ? "Nicht angegeben" : "Не указана"}</option>
        {value && !specialties.some((item) => item.key === value) ? (
          <option value={value}>{value}</option>
        ) : null}
        {specialties.map((specialty) => (
          <option key={specialty.key} value={specialty.key}>
            {documentCategoryOptionLabel(specialty, lang, false)}
          </option>
        ))}
      </NativeComboboxSelect>
    </Field>
  );
}

export function DocumentDetailState({
  busy,
  error,
  loadingLabel,
  errorContent,
  children,
}: {
  busy: boolean;
  error: string;
  loadingLabel: string;
  errorContent?: ReactNode;
  children: ReactNode;
}) {
  if (busy) {
    return (
      <div className="flex min-h-[280px] items-center justify-center text-sm text-muted-foreground">
        <LoaderCircle className="mr-2 size-4 animate-spin" />
        {loadingLabel}
      </div>
    );
  }

  if (error) {
    return <>{errorContent ?? null}</>;
  }

  return <>{children}</>;
}

export function Banner({
  tone,
  children,
}: {
  tone: "error" | "success" | "warning";
  children: ReactNode;
}) {
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      aria-live={tone === "error" ? "assertive" : "polite"}
      className={cn(
        "rounded-lg border px-4 py-3 text-sm",
        tone === "error"
          ? "border-rose-200 bg-rose-50 text-rose-700"
          : tone === "warning"
            ? "border-amber-200 bg-amber-50 text-amber-700"
            : "border-emerald-200 bg-emerald-50 text-emerald-700",
      )}
    >
      {children}
    </div>
  );
}

export function ShareProviderContextPanel({
  hasEligibleProviders,
  orderId,
  orderLabel,
  appointmentId,
  appointmentLabel,
  translations,
  onOpenOrderServices,
  onOpenAppointment,
}: {
  hasEligibleProviders: boolean;
  orderId: string;
  orderLabel: string;
  appointmentId: string;
  appointmentLabel: string;
  translations: DocumentsPageTranslations;
  onOpenOrderServices: () => void;
  onOpenAppointment: () => void;
}) {
  const hasDirectNavigation = Boolean(orderId || appointmentId);

  return (
    <div
      className={cn(
        "mt-3 rounded-lg border p-3 text-xs",
        hasEligibleProviders
          ? "border-sky-200 bg-sky-50/80 text-sky-900"
          : "border-amber-200 bg-amber-50/80 text-amber-950",
      )}
    >
      <div className="flex items-start gap-2">
        <CircleAlert
          className={cn(
            "mt-0.5 size-4 shrink-0",
            hasEligibleProviders ? "text-sky-600" : "text-amber-600",
          )}
        />
        <div className="min-w-0 flex-1 space-y-2">
          <div className="space-y-1">
            <p className="font-semibold">
              {hasEligibleProviders
                ? translations.documents_share_provider_repair_available_title
                : translations.documents_share_provider_repair_title}
            </p>
            <p className={hasEligibleProviders ? "text-sky-800" : "text-amber-900"}>
              {hasEligibleProviders
                ? translations.documents_share_provider_repair_available_description
                : translations.documents_share_provider_repair_description}
            </p>
          </div>

          {orderLabel || appointmentLabel ? (
            <div className="flex flex-wrap gap-1.5">
              {orderLabel ? (
                <Badge
                  variant="outline"
                  className="max-w-full rounded-full border-current/25 bg-white/70 text-[11px] font-medium text-current"
                >
                  <span className="truncate">
                    {translations.orders_title}: {orderLabel}
                  </span>
                </Badge>
              ) : null}
              {appointmentLabel ? (
                <Badge
                  variant="outline"
                  className="max-w-full rounded-full border-current/25 bg-white/70 text-[11px] font-medium text-current"
                >
                  <span className="truncate">
                    {translations.appointments_title}: {appointmentLabel}
                  </span>
                </Badge>
              ) : null}
            </div>
          ) : null}

          <div className="space-y-1.5">
            <p>{translations.documents_share_provider_repair_order_step}</p>
            <p>{translations.documents_share_provider_repair_appointment_step}</p>
            <p>{translations.documents_share_provider_repair_after_step}</p>
          </div>

          {hasDirectNavigation ? (
            <div className="flex flex-wrap gap-2 pt-1">
              {orderId ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg border-current/25 bg-card/80 text-current hover:bg-card"
                  onClick={onOpenOrderServices}
                >
                  <ArrowUpRight className="size-3.5" />
                  {translations.documents_share_open_order_services}
                </Button>
              ) : null}
              {appointmentId ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg border-current/25 bg-card/80 text-current hover:bg-card"
                  onClick={onOpenAppointment}
                >
                  <ArrowUpRight className="size-3.5" />
                  {translations.documents_share_open_appointment}
                </Button>
              ) : null}
            </div>
          ) : (
            <p className={hasEligibleProviders ? "text-sky-800" : "text-amber-900"}>
              {translations.documents_share_provider_no_single_context}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}

export function DocumentSheetSection({
  icon,
  title,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-lg border border-border bg-card p-5">
      <h2 className={tokens.text.sectionTitle}>
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </h2>
      <div className="mt-5">{children}</div>
    </section>
  );
}

export function DocumentProviderCombobox({
  value,
  providers,
  onValueChange,
}: {
  value: string;
  providers: ProviderOption[];
  onValueChange: (value: string) => void;
}) {
  const { t } = useLang();

  return (
    <NativeComboboxSelect
      value={value}
      onChange={(event) => onValueChange(event.target.value)}
      className={documentSelectClassName}
      searchPlaceholder={t.common_search_placeholder}
      emptyLabel={t.common_no_results}
      missingValueLabel={(missingValue) => missingValue}
    >
      <option value="">{t.documents_select_provider}</option>
      {providers.map((provider) => (
        <option
          key={provider.id}
          value={provider.name}
          data-search-text={[
            provider.name,
            provider.address_city,
            provider.address_country,
            provider.provider_type === "medical"
              ? t.providers_type_medical
              : t.providers_type_non_medical,
          ]
            .filter(Boolean)
            .join(" ")}
        >
          {provider.name}
          {provider.address_city ? ` · ${provider.address_city}` : ""}
          {` · ${
            provider.provider_type === "medical"
              ? t.providers_type_medical
              : t.providers_type_non_medical
          }`}
        </option>
      ))}
    </NativeComboboxSelect>
  );
}

export function SectionCard({
  title,
  accessory,
  children,
  icon,
}: {
  title: ReactNode;
  accessory?: ReactNode;
  children: ReactNode;
  icon: LucideIcon;
}) {
  return (
    <section className="overflow-hidden rounded-xl border border-border/60 bg-card shadow-sm">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-card px-4 py-3">
        <h3>
          <SectionHeading icon={icon}>{title}</SectionHeading>
        </h3>
        {accessory ? (
          <div className="min-w-0 max-w-full">{accessory}</div>
        ) : null}
      </div>
      <div className="space-y-2.5 p-3.5">{children}</div>
    </section>
  );
}

export function DocumentSection({
  accessory,
  children,
  className,
}: {
  accessory?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={cn(
        "space-y-3 rounded-xl border border-border/60 bg-card/70 p-3.5 shadow-sm",
        className,
      )}
    >
      {accessory ? (
        <div className="flex min-w-0 max-w-full justify-end">{accessory}</div>
      ) : null}
      <div className="space-y-3">{children}</div>
    </section>
  );
}

export function DetailField({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="grid min-w-0 grid-cols-[92px_minmax(0,1fr)] items-baseline gap-3">
      <span className="min-w-0 text-[11px] font-medium leading-4 text-muted-foreground">
        {label}
      </span>
      <span className="min-w-0 break-words text-[13px] font-semibold leading-5 text-foreground">
        {value}
      </span>
    </div>
  );
}

export function DocumentMetaPanel(props: {
  icon: LucideIcon;
  title: ReactNode;
  compact?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const { icon, title, className, children } = props;
  const compact = props.compact ?? false;
  return (
    <div className={cn("p-3", compact && "p-0", className)}>
      <div className={cn("flex items-center gap-2", compact ? "mb-1.5" : "mb-2")}>
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </div>
      <div className="space-y-1">{children}</div>
    </div>
  );
}

export function DocumentMetaHighlight({
  label,
  value,
  accessory,
  className,
  children,
}: {
  label: ReactNode;
  value: ReactNode;
  accessory?: ReactNode;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <div className={cn("py-1.5", className)}>
      <div className="flex min-w-0 items-start justify-between gap-4">
        <div className="min-w-0">
          <span className="text-[11px] font-medium leading-4 text-muted-foreground">
            {label}
          </span>
          <div className="mt-1 min-w-0 break-words text-[17px] font-semibold leading-6 tracking-tight text-foreground">
            {value}
          </div>
        </div>
        {accessory ? <div className="shrink-0 pt-1">{accessory}</div> : null}
      </div>
      {children}
    </div>
  );
}

export function DocumentMetaFact({
  label,
  value,
}: {
  label: ReactNode;
  value: ReactNode;
}) {
  return (
    <div className="grid min-w-0 grid-cols-[92px_minmax(24px,1fr)_minmax(0,auto)] items-baseline gap-3">
      <span className="min-w-0 text-[11px] font-medium leading-4 text-muted-foreground">
        {label}
      </span>
      <span aria-hidden className="h-px min-w-6 bg-accent/80" />
      <span className="min-w-0 max-w-full break-words text-right text-[13px] font-semibold leading-5 text-foreground">
        {value}
      </span>
    </div>
  );
}

export function DocumentShareStateBadge({
  share,
  t,
  text,
}: {
  share: DocumentShare;
  t: DocumentsPageTranslations;
  text: Pick<DocumentsPageText, "revokedBadge">;
}) {
  if (share.revoked_at) {
    return (
      <Badge
        variant="outline"
        className="rounded-full border-0 bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground"
      >
        {text.revokedBadge}
      </Badge>
    );
  }

  if (share.confirmed) {
    return (
      <Badge
        variant="outline"
        className="rounded-full border-0 bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-700"
      >
        {t.documents_confirmed}
      </Badge>
    );
  }

  if (share.requires_confirmation) {
    return (
      <Badge
        variant="outline"
        className="rounded-full border-0 bg-amber-50 px-2 py-0.5 text-[10px] font-medium text-amber-700"
      >
        {t.documents_waiting_confirmation}
      </Badge>
    );
  }

  return (
    <Badge
      variant="outline"
      className="rounded-full border-0 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700"
    >
      {t.documents_released}
    </Badge>
  );
}

export function Field(props: {
  label: string;
  children: ReactNode;
  required?: boolean;
  action?: ReactNode;
}) {
  const { label, children, action } = props;
  const required = props.required ?? false;
  const generatedId = useId();
  let htmlFor: string | undefined;
  let content = children;
  if (isValidElement(children) && !Array.isArray(children)) {
    const element = children as ReactElement<{ id?: string }>;
    const childProps = element.props as { id?: string };
    const nextId = childProps.id ?? generatedId;
    htmlFor = nextId;
    content = cloneElement(element, { id: nextId });
  }
  return (
    <div className="flex flex-col gap-1.5">
      <div
        className={cn(
          "flex items-center gap-3",
          action ? "min-h-7 justify-between" : "",
        )}
      >
        <Label htmlFor={htmlFor} className="text-[11.5px] font-medium text-muted-foreground leading-tight">
          {label}
          {required ? <span className="ml-1 text-rose-600">*</span> : null}
        </Label>
        {action}
      </div>
      {content}
    </div>
  );
}
