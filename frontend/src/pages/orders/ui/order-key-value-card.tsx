import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { cn } from "@/lib/utils";

/**
 * A section card in the patient card's style («Личные данные», «Контакты»):
 * icon, title and marker in a header row, then full-width label/value rows.
 */
export function OrderKeyValueCard({
  icon,
  title,
  action,
  children,
  className,
  testId,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
  testId?: string;
}) {
  return (
    <section
      data-testid={testId}
      className={cn("min-w-0 overflow-hidden rounded-lg border border-border/70 bg-card", className)}
    >
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 border-b border-border/70 bg-muted/20 px-3.5 py-2.5">
        <h2 className="min-w-0 break-words text-[13px] font-semibold tracking-tight text-foreground">
          <SectionHeading icon={icon}>{title}</SectionHeading>
        </h2>
        {action ? <div className="flex max-w-full flex-wrap items-center gap-2">{action}</div> : null}
      </div>
      <div className="divide-y divide-border/60">{children}</div>
    </section>
  );
}

/** One row: the label in muted text on the left, the value at a fixed column. */
export function OrderKeyValueRow({
  label,
  children,
  className,
}: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "grid min-w-0 gap-1 px-3.5 py-2.5 sm:grid-cols-[minmax(10rem,0.4fr)_minmax(0,1fr)] sm:items-start sm:gap-3",
        className,
      )}
    >
      <span className="min-w-0 break-words text-xs font-medium text-muted-foreground empty:hidden sm:text-[13px] sm:empty:block">
        {label}
      </span>
      <div className="min-w-0 break-words text-sm font-medium leading-snug text-foreground">{children}</div>
    </div>
  );
}
