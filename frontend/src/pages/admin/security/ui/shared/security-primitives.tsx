import type { FormEvent, ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Dialog } from "@/components/ui/dialog";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";

export function SecuritySection({
  icon,
  id,
  title,
  description,
  count,
  actions,
  children,
}: {
  icon: LucideIcon;
  id?: string;
  title: string;
  description?: string;
  count?: number;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section
      id={id}
      className="min-w-0 scroll-mt-4 overflow-hidden rounded-xl border border-border/70 bg-card"
    >
      <header className="flex flex-wrap items-start justify-between gap-3 border-b border-border/60 px-3 py-2.5">
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
            {count != null ? (
              <StatusChip className="font-mono tabular-nums">{count}</StatusChip>
            ) : null}
          </div>
          {description ? (
            <p className="max-w-4xl text-xs leading-5 text-muted-foreground">{description}</p>
          ) : null}
        </div>
        {actions ? <div className="flex flex-wrap gap-2">{actions}</div> : null}
      </header>
      <div className="min-w-0 space-y-3 p-3">{children}</div>
    </section>
  );
}

export function SecurityMetric({
  label,
  value,
  description,
  icon: Icon,
  tone = "neutral",
}: {
  label: string;
  value: ReactNode;
  description?: string;
  icon?: LucideIcon;
  tone?: StatusChipTone;
}) {
  return (
    <article className="min-w-0 rounded-xl border border-border/70 bg-card p-3">
      <div className="flex items-start justify-between gap-2">
        <p className="min-w-0 break-words font-mono text-[10.5px] font-medium leading-4 text-muted-foreground">
          {label}
        </p>
        {Icon ? <Icon aria-hidden className="size-4 shrink-0 text-muted-foreground" /> : null}
      </div>
      <div className="mt-2 min-w-0">
        {typeof value === "number" ? (
          <span
            className={cn(
              "font-mono text-xl font-semibold tabular-nums",
              tone === "error"
                ? "text-destructive"
                : tone === "warning"
                  ? "text-amber-700"
                  : "text-foreground",
            )}
          >
            {value}
          </span>
        ) : (
          <StatusChip tone={tone}>{value}</StatusChip>
        )}
      </div>
      {description ? (
        <p className="mt-1.5 break-words text-[11px] leading-4 text-muted-foreground">
          {description}
        </p>
      ) : null}
    </article>
  );
}

export function SecurityDialog({
  open,
  icon,
  onOpenChange,
  title,
  description,
  children,
  footer,
  onSubmit,
}: {
  open: boolean;
  icon: LucideIcon;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  children: ReactNode;
  footer: ReactNode;
  onSubmit?: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={icon}
        title={title}
        description={description}
        onSubmit={onSubmit}
        maxWidthClassName="sm:w-[calc(100vw-2rem)] sm:max-w-[640px]"
        footer={<div className="flex flex-wrap justify-end gap-2 px-3 py-2.5">{footer}</div>}
      >
        {children}
      </AdminDialogScaffold>
    </Dialog>
  );
}
