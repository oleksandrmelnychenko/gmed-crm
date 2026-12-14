import type { ReactNode } from "react";
import { LoaderCircle, type LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { tokens } from "@/components/ui-shell";
import { cn } from "@/lib/utils";

export function InvoiceSubAmount({
  label,
  leadingAmount,
  amount,
  title,
  className,
}: {
  label: string;
  leadingAmount?: string;
  amount: string;
  title?: string;
  className?: string;
}) {
  return (
    <span
      className={cn("block whitespace-normal font-sans break-words text-xs text-muted-foreground", className)}
      title={title ?? (leadingAmount ? `${leadingAmount} ${label} ${amount}` : `${label} ${amount}`)}
      data-testid="invoice-sub-amount"
    >
      {leadingAmount ? (
        <>
          <span className="money whitespace-nowrap">{leadingAmount}</span>{" "}
        </>
      ) : null}
      {label}{" "}
      <span className="money whitespace-nowrap">{amount}</span>
    </span>
  );
}

export function SectionCard({
  icon,
  title,
  description,
  action,
  children,
}: {
  icon: LucideIcon;
  title: string;
  description?: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="overflow-hidden rounded-xl border border-border bg-card">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
        <div>
          <h2 className={tokens.text.sectionTitle}>
            <SectionHeading icon={icon}>{title}</SectionHeading>
          </h2>
          {description ? <p className={tokens.text.muted}>{description}</p> : null}
        </div>
        {action ? <div className="min-w-0 max-w-full">{action}</div> : null}
      </div>
      <div className="p-4">{children}</div>
    </section>
  );
}

export function MiniMetric({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-1 items-center justify-between gap-3 rounded-full border border-border bg-muted/20 px-4 py-2 sm:min-w-[210px]">
      <span className="min-w-0 truncate text-xs font-medium text-muted-foreground" title={label}>
        {label}
      </span>
      <span className="min-w-0 text-right text-sm font-semibold leading-tight text-foreground [overflow-wrap:anywhere]">
        {value}
      </span>
    </div>
  );
}

export function SummaryLine(props: {
  label: string;
  value: ReactNode;
  wide?: boolean;
}) {
  const { label, value } = props;
  const wide = props.wide ?? false;
  return (
    <div
      className={cn(
        "grid min-w-0 items-start gap-3 border-b border-border/60 py-2.5",
        wide
          ? "grid-cols-[minmax(0,1fr)_minmax(0,2fr)] sm:col-span-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,3fr)]"
          : "grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]",
      )}
    >
      <span className="text-xs leading-5 text-muted-foreground">{label}</span>
      <span
        className={cn(
          "min-w-0 break-words text-right text-sm font-medium leading-5 text-foreground",
          typeof value === "string" && value.includes("€") && "whitespace-nowrap font-mono tabular-nums",
        )}
      >
        {value}
      </span>
    </div>
  );
}

export function Field({
  label,
  className,
  children,
}: {
  label: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className={tokens.text.label}>{label}</span>
      {children}
    </label>
  );
}

export function LoadingState({ label }: { label: string }) {
  return (
    <div className={cn("rounded-xl px-6 py-12 text-center text-sm text-muted-foreground", tokens.surface.card)}>
      <LoaderCircle className="mx-auto mb-3 size-5 animate-spin" />
      {label}
    </div>
  );
}

export function EmptyState({
  title,
  description,
  action,
}: {
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className={cn("rounded-xl px-6 py-12 text-center", tokens.surface.dashed)}>
      <h3 className="text-lg font-semibold text-foreground">{title}</h3>
      <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">{description}</p>
      {action ? <div className="mt-5 flex justify-center">{action}</div> : null}
    </div>
  );
}
