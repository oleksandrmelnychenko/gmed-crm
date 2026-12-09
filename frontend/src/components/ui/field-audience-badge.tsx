import type { ReactNode } from "react";
import { Eye, Lock } from "lucide-react";

import { cn } from "@/lib/utils";

export type FieldAudience = "internal" | "patient";

export function fieldAudienceMeta(
  audience: FieldAudience,
  lang: string,
): { label: string; tooltip: string } {
  const de = lang === "de";
  if (audience === "patient") {
    return {
      label: de ? "Für Patient sichtbar" : "Видно пациенту",
      tooltip: de
        ? "Für den Patienten im Portal oder in Kundendokumenten sichtbar"
        : "Отображается пациенту в портале или печатных документах для клиента",
    };
  }
  return {
    label: de ? "Nur intern" : "Только GMED",
    tooltip: de
      ? "Für den Patienten im Portal und in Kundendokumenten nicht sichtbar"
      : "Пациент не видит это поле в портале и клиентских документах",
  };
}

/**
 * Subtle surface tint for inputs/textareas paired with `<FieldAudienceBadge>`
 * so staff can tell at a glance while typing whether the field stays internal
 * to GMED or is shown to the patient.
 */
export function fieldAudienceInputClass(audience: FieldAudience): string {
  if (audience === "patient") {
    return "bg-sky-50/55 border-sky-200/80 focus-visible:border-sky-400/80 dark:bg-sky-950/25 dark:border-sky-800/60";
  }
  return "bg-muted/45 border-border/80 dark:bg-muted/25";
}

/**
 * Compact visibility chip placed beside staff form labels so staff immediately
 * see whether a field stays internal to GMED or is shown to the patient.
 */
export function FieldAudienceBadge({
  audience,
  lang,
  className,
}: {
  audience: FieldAudience;
  lang: string;
  className?: string;
}) {
  const meta = fieldAudienceMeta(audience, lang);
  const Icon = audience === "patient" ? Eye : Lock;

  return (
    <span
      data-testid={`field-audience-badge-${audience}`}
      data-audience={audience}
      title={meta.tooltip}
      aria-label={`${meta.label}: ${meta.tooltip}`}
      className={cn(
        "inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 py-0.5 font-sans text-[10px] font-medium leading-3.5 tracking-normal normal-case",
        audience === "patient"
          ? "border-sky-200 bg-sky-50 text-sky-800 dark:border-sky-800/70 dark:bg-sky-950/40 dark:text-sky-200"
          : "border-border/80 bg-muted/70 text-muted-foreground",
        className,
      )}
    >
      <Icon aria-hidden="true" className="size-2.5 shrink-0" />
      <span>{meta.label}</span>
    </span>
  );
}

/** Inline field label paired with a `<FieldAudienceBadge>` for `<Field label={...}>`. */
export function FieldLabelWithAudience({
  children,
  audience,
  lang,
  className,
}: {
  children: ReactNode;
  audience: FieldAudience;
  lang: string;
  className?: string;
}) {
  return (
    <span className={cn("inline-flex flex-wrap items-center gap-1.5", className)}>
      <span>{children}</span>
      <FieldAudienceBadge audience={audience} lang={lang} />
    </span>
  );
}
