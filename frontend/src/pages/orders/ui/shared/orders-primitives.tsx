import type { ReactNode } from "react";
import { ClipboardList, LoaderCircle, type LucideIcon } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { tokens } from "@/components/ui-shell";
import { cn } from "@/lib/utils";

export type SectionCardProps = {
  icon?: LucideIcon;
  title: string;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
};

export function SectionCard({
  icon,
  title,
  action,
  children,
  className,
}: SectionCardProps) {
  return (
    <section
      className={cn(
        "@container min-w-0 overflow-hidden rounded-lg border border-border/70 bg-card",
        className,
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-card px-3 py-2">
        <div className="min-w-0 flex-[1_1_12rem]">
          <h2 className={tokens.text.sectionTitle}>
            <SectionHeading icon={icon}>{title}</SectionHeading>
          </h2>
        </div>
        {action ? <div className="flex max-w-full flex-wrap gap-2">{action}</div> : null}
      </div>
      <div className="min-w-0 p-3">{children}</div>
    </section>
  );
}

export function OrderSheetSection({
  icon,
  title,
  children,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-lg border border-border/70 bg-card p-6">
      <h2 className={tokens.text.sectionTitle}>
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </h2>
      <div className="mt-5 space-y-4">{children}</div>
    </section>
  );
}

export function LineFact({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="break-words text-[11px] leading-4 text-muted-foreground">{label}</div>
      <div className="mt-0.5 min-w-0 break-words text-xs font-medium leading-snug text-foreground">
        {value}
      </div>
    </div>
  );
}

export function OrderFinancialMetric({
  label,
  value,
  emphasis = false,
}: {
  label: string;
  value: ReactNode;
  emphasis?: boolean;
}) {
  return (
    <div
      className={cn(
        "flex min-w-0 flex-col justify-between gap-1 rounded-lg border px-3 py-2",
        emphasis ? "border-border bg-muted/50" : "border-border/70 bg-card",
      )}
    >
      <dt className="text-xs font-medium leading-5 text-muted-foreground">{label}</dt>
      <dd
        className={cn(
          "min-w-0 font-mono text-base font-semibold leading-5 tabular-nums",
          "text-foreground",
        )}
      >
        {value}
      </dd>
    </div>
  );
}

export type EmptyStateProps = {
  title: string;
  description?: string;
  action?: ReactNode;
};

export function EmptyState({ title, description, action }: EmptyStateProps) {
  return (
    <div className={cn("flex flex-wrap items-center gap-3 rounded-lg p-3", tokens.surface.dashed)}>
      <ClipboardList className="size-5 shrink-0 text-muted-foreground" aria-hidden />
      <div className="min-w-0 flex-1 basis-48">
        <h3 className="text-[13px] font-semibold leading-5 text-foreground">{title}</h3>
        {description ? (
          <p className="mt-0.5 text-[13px] leading-5 text-muted-foreground">{description}</p>
        ) : null}
      </div>
      {action}
    </div>
  );
}

export function OrderSectionLoadingFallback({ label }: { label: string }) {
  return (
    <div
      className={cn(
        "rounded-xl px-6 py-10 text-center text-sm text-muted-foreground",
        tokens.surface.card,
      )}
    >
      <LoaderCircle className="mx-auto mb-2.5 size-5 animate-spin" />
      {label}
    </div>
  );
}
