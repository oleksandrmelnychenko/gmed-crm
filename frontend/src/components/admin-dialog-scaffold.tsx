import { type LucideIcon } from "lucide-react";
import type { FormEvent, ReactNode } from "react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { SectionHeading } from "@/components/ui/section-heading";
import { DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { cn } from "@/lib/utils";

/** Opt-in form layout matching the clinical dialogs in the lead wizard. */
export function AdminDialogScaffold({
  title,
  icon,
  description,
  children,
  footer,
  onSubmit,
  noValidate,
  maxWidthClassName = "sm:max-w-[720px]",
  bodyClassName,
  testId,
  closeLabel,
}: {
  title: ReactNode;
  icon?: LucideIcon;
  description?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  onSubmit?: (event: FormEvent<HTMLFormElement>) => void;
  noValidate?: boolean;
  maxWidthClassName?: string;
  bodyClassName?: string;
  testId?: string;
  closeLabel?: string;
}) {
  const content = (
    <>
      <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
        <DialogTitle className="text-[15px] font-semibold">{icon ? <SectionHeading icon={icon}>{title}</SectionHeading> : title}</DialogTitle>
        {description ? <DialogDescription className="text-xs">{description}</DialogDescription> : null}
      </DialogHeader>
      <div className={cn("min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted px-3 py-3 sm:px-4", bodyClassName)}>
        {children}
      </div>
      {footer ? <div className="shrink-0 border-t border-border/50 bg-card">{footer}</div> : null}
    </>
  );

  return (
    <DialogContent
      overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
      className={cn(
        "flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:w-[calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))]",
        maxWidthClassName,
      )}
      data-testid={testId}
      closeLabel={closeLabel}
    >
      {onSubmit ? <form onSubmit={onSubmit} noValidate={noValidate} className="flex min-h-0 flex-1 flex-col">{content}</form> : content}
    </DialogContent>
  );
}

export function AdminFormSection({ icon, title, children, className }: {
  title: ReactNode;
  icon?: LucideIcon;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("min-w-0 space-y-2.5 rounded-xl border border-border/50 bg-card p-3", className)}>
      <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
      {children}
    </section>
  );
}
