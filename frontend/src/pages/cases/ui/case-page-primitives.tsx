import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { cn } from "@/lib/utils";

import { cardClass } from "../model/case-page-helpers";

type PanelProps = {
  icon?: LucideIcon;
  title: string;
  description?: string;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
};

type FieldProps = {
  label: string;
  children: ReactNode;
  required?: boolean;
  hint?: string;
  error?: string;
};

type BannerProps = {
  tone: "error" | "success";
  children: ReactNode;
};

type EmptyPanelProps = {
  title: string;
  text: string;
  action?: ReactNode;
};

export function Panel({
  icon,
  title,
  description,
  action,
  children,
  className,
}: PanelProps) {
  return (
    <section className={cardClass(cn("p-6", className))}>
      <header className="flex items-start justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <h3 className="text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={icon}>{title}</SectionHeading>
            </h3>
          </div>
          {description ? (
            <p className="mt-1.5 text-[13px] leading-relaxed text-muted-foreground">
              {description}
            </p>
          ) : null}
        </div>
        {action ? (
          <div className="flex shrink-0 items-center gap-2">{action}</div>
        ) : null}
      </header>
      <div className="mt-5 border-t border-border pt-5">{children}</div>
    </section>
  );
}

export function Field(props: FieldProps) {
  const { label, children, hint } = props;
  const required = props.required ?? false;
  const error = props.error ?? "";
  return (
    <label className="block space-y-1.5">
      <span className="block text-[11.5px] font-medium leading-tight text-muted-foreground">
        {label}
        {required ? (
          <span aria-hidden="true" className="ml-1 text-rose-500">
            *
          </span>
        ) : null}
      </span>
      {children}
      {error ? (
        <span className="text-xs leading-snug text-rose-600">{error}</span>
      ) : hint ? (
        <span className="text-xs leading-snug text-muted-foreground">
          {hint}
        </span>
      ) : null}
    </label>
  );
}

export function Banner({ tone, children }: BannerProps) {
  return (
    <div
      className={cn(
        "rounded-xl border px-4 py-3 text-sm",
        tone === "error"
          ? "border-rose-200 bg-rose-50 text-rose-700"
          : "border-emerald-200 bg-emerald-50 text-emerald-700",
      )}
    >
      {children}
    </div>
  );
}

export function EmptyPanel({ title, text, action }: EmptyPanelProps) {
  return (
    <div className="rounded-xl border border-dashed border-border bg-muted/20 px-5 py-8 text-center">
      <div className="mx-auto max-w-md">
        <h3 className="text-base font-semibold text-foreground">{title}</h3>
        <p className="mt-2 text-sm leading-6 text-muted-foreground">{text}</p>
        {action ? <div className="mt-4 flex justify-center">{action}</div> : null}
      </div>
    </div>
  );
}
