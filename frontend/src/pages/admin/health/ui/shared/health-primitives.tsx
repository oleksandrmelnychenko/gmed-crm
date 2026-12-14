import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";

export function HealthSection({
  icon,
  title,
  children,
  actions,
}: {
  icon: LucideIcon;
  title: string;
  children: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <section className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-3 py-2.5">
        <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
        {actions}
      </header>
      <div className="min-w-0 space-y-3 p-3">{children}</div>
    </section>
  );
}

export function HealthMetric({
  label,
  value,
  description,
  icon: Icon,
}: {
  label: string;
  value: ReactNode;
  description?: ReactNode;
  icon?: LucideIcon;
}) {
  return (
    <article className="min-w-0 rounded-xl border border-border/60 bg-card p-3">
      <div className="flex items-start justify-between gap-2">
        <p className="min-w-0 font-mono text-[10.5px] font-medium leading-4 text-muted-foreground">
          {label}
        </p>
        {Icon ? <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden /> : null}
      </div>
      <div className="mt-2 break-words font-mono text-lg font-semibold tabular-nums">{value}</div>
      {description ? (
        <p className="mt-1.5 break-words text-xs leading-5 text-muted-foreground">{description}</p>
      ) : null}
    </article>
  );
}
