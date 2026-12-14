import type { ReactNode } from "react";

import { inputClass } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Label } from "@/components/ui/label";
import { formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { Translate } from "../model/specializations-catalog";

export const sheetInputClass = cn(
  inputClass,
  "h-10 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm",
);

export const sheetSelectClass =
  "h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm";

export function WorkTypeUpdatedAt({ value, lang }: { value?: string | null; lang: Lang }) {
  const date = value ? new Date(value) : null;
  const validDate = date && Number.isFinite(date.getTime()) ? date : null;
  return (
    <p className="text-xs leading-5 text-muted-foreground">
      <span className="block">
        {lang === "ru" ? "Последнее обновление" : "Zuletzt aktualisiert"}
      </span>
      <Badge
        variant="outline"
        className="rounded-full border-orange-200 bg-orange-50 px-2 py-0.5 text-orange-700"
      >
        {validDate ? (
          <time dateTime={validDate.toISOString()} className="tabular-nums">
            {formatAppDateTime(validDate)}
          </time>
        ) : (
          <span>{lang === "ru" ? "Нет данных" : "Keine Angabe"}</span>
        )}
      </Badge>
    </p>
  );
}

export function activeBadge(active: boolean, tx: Translate) {
  return (
    <Badge
      variant="outline"
      className={cn(
        "rounded-full px-2 py-0.5 text-[11px]",
        active
          ? "border-emerald-200 bg-emerald-50 text-emerald-700"
          : "border-slate-200 bg-slate-50 text-slate-600",
      )}
    >
      {active ? tx("Активно", "Aktiv") : tx("Неактивно", "Inaktiv")}
    </Badge>
  );
}

export function FormField({
  label,
  required = false,
  children,
}: {
  label: string;
  required?: boolean;
  children: ReactNode;
}) {
  return (
    <div className="space-y-1.5">
      <Label className="text-xs text-muted-foreground">
        {label}
        {required ? <span className="text-destructive">*</span> : null}
      </Label>
      {children}
    </div>
  );
}
