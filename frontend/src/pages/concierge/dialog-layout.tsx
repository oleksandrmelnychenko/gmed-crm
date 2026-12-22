import { SectionHeading } from "@/components/ui/section-heading";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Section } from "@/components/ui-shell";
import { DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { cn } from "@/lib/utils";

export const conciergeDialogContentClassName =
  // One shrinkable column: without it a long file name makes the whole window wider than itself.
  "grid max-h-[calc(var(--vvh,100dvh)-1rem)] w-auto max-w-none grid-cols-[minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)] gap-0 overflow-hidden rounded-xl p-0 motion-reduce:animate-none! [&_input]:!text-foreground [&_select]:!text-foreground [&_textarea]:!text-foreground [&_input:disabled]:!opacity-100 [&_select:disabled]:!opacity-100 [&_textarea:disabled]:!opacity-100 sm:max-h-[calc(var(--vvh,100dvh)-2rem)] sm:w-[calc(100vw-2rem)] sm:max-w-5xl";

export function ConciergeDialogHeader({
  icon,
  title,
  description,
  meta,
}: {
  icon: LucideIcon;
  title: string;
  description?: string;
  meta?: ReactNode;
}) {
  return (
    <DialogHeader className="border-b border-border/70 px-4 py-3 pr-12 sm:pr-14">
      <div className="flex min-w-0 items-start gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <DialogTitle className="text-base leading-tight"><SectionHeading icon={icon}>{title}</SectionHeading></DialogTitle>
            {meta}
          </div>
          {description ? (
            <DialogDescription className="mt-1 max-w-3xl text-xs leading-5">
              {description}
            </DialogDescription>
          ) : null}
        </div>
      </div>
    </DialogHeader>
  );
}

export function ConciergeDialogBody({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={cn("min-h-0 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]", className)}>
      {children}
    </div>
  );
}

export function ConciergeDialogFooter({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-col-reverse gap-2 border-t border-border/70 bg-card px-3 pt-2.5 pb-[max(0.625rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:flex-row sm:items-center sm:justify-end">
      {children}
    </div>
  );
}

export function ConciergeDialogSection({
  title,
  icon,
  className,
  children,
}: {
  title: string;
  icon: LucideIcon;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section className={cn("overflow-hidden rounded-lg bg-card", className)}>
      <div className="border-b border-border/60 px-3 py-2">
        <h3><SectionHeading icon={icon}>{title}</SectionHeading></h3>
      </div>
      <div className="p-3">{children}</div>
    </section>
  );
}

export function ConciergeProfileDialogSection({
  title,
  icon,
  className,
  children,
}: {
  title: string;
  icon: LucideIcon;
  className?: string;
  children: ReactNode;
}) {
  return (
    <Section
      title={title}
      icon={icon}
      className={cn(
        "!space-y-0 overflow-hidden rounded-lg bg-card",
        "[&>div:first-child]:border-b [&>div:first-child]:border-border/60 [&>div:first-child]:px-3 [&>div:first-child]:py-2",
        "[&>div:last-child]:space-y-2 [&>div:last-child]:p-3",
        className,
      )}
    >
      {children}
    </Section>
  );
}

export function ConciergeField({
  label,
  className,
  children,
}: {
  label: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <label className={cn("grid min-w-0 gap-1 text-xs font-normal text-muted-foreground", className)}>
      <span className="font-mono font-medium">{label}</span>
      {children}
    </label>
  );
}
