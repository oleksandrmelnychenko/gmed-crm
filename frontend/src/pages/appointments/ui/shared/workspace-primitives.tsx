import { useId, type ComponentProps, type FormEvent, type ReactNode } from "react";
import { LoaderCircle, Tag, type LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import {
  AdminSheetScaffold,
  SheetActionsFooter,
} from "@/components/admin-page-patterns";
import { EmptyCell, checkboxClass, tokens } from "@/components/ui-shell";
import {
  Sheet,
  SheetContent,
} from "@/components/ui/sheet";
import { cn } from "@/lib/utils";
import { appointmentPreviewInfoCardClassName } from "@/pages/appointments/appearance/surface-appearance";

export type AppointmentEditorSheetOpenChangeDetails = Parameters<
  NonNullable<ComponentProps<typeof Sheet>["onOpenChange"]>
>[1];

export function AppointmentWorkspaceSectionIntro({
  title,
  description,
  accessory,
}: {
  title: ReactNode;
  description: ReactNode;
  accessory?: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-2.5 rounded-2xl border border-border/60 bg-muted/20 p-3.5 sm:flex-row sm:items-start sm:justify-between">
      <div className="space-y-1">
        <h2 className="text-[13px] font-semibold tracking-tight text-foreground">{title}</h2>
        <p className="max-w-3xl text-xs text-muted-foreground">{description}</p>
      </div>
      {accessory ? <div className="shrink-0">{accessory}</div> : null}
    </div>
  );
}

export function AppointmentClinicalToggleCard({
  checked,
  disabled: disabledProp,
  title,
  onChange,
}: {
  checked: boolean;
  disabled?: boolean;
  title: string;
  onChange: (checked: boolean) => void;
}) {
  const disabled = disabledProp ?? false;
  const id = useId();
  return (
    <label
      htmlFor={id}
      aria-label={title}
      className={cn(
        "flex items-start gap-2.5",
        appointmentPreviewInfoCardClassName,
        disabled && "opacity-60",
      )}
    >
      <input
        id={id}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
        className={cn(checkboxClass, "mt-0.5")}
      />
      <span className="min-w-0">
        <span className="block text-sm font-medium text-foreground">{title}</span>
      </span>
    </label>
  );
}

export function AppointmentEditorSheet({
  open,
  onOpenChange,
  allowImplicitDismissal,
  dirty,
  icon,
  title,
  description,
  maxWidthClassName: maxWidthClassNameProp,
  onSubmit,
  noValidate,
  children,
  footerError,
  footer,
}: {
  open: boolean;
  onOpenChange: (
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) => void;
  allowImplicitDismissal?: boolean;
  dirty?: boolean;
  icon?: LucideIcon;
  title: ReactNode;
  description?: ReactNode;
  maxWidthClassName?: string;
  onSubmit?: (event: FormEvent<HTMLFormElement>) => void;
  noValidate?: boolean;
  children: ReactNode;
  footerError?: ReactNode;
  footer: ReactNode;
}) {
  const maxWidthClassName = maxWidthClassNameProp ?? "sm:max-w-[560px]";
  const content = (
    <AdminSheetScaffold
      icon={icon}
      title={title}
      description={description}
      headerClassName="px-4 py-3"
      bodyClassName="@container min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
      footer={
        <SheetActionsFooter error={footerError}>{footer}</SheetActionsFooter>
      }
    >
      {children}
    </AdminSheetScaffold>
  );

  return (
    <Sheet
      open={open}
      onOpenChange={onOpenChange}
      allowImplicitDismissal={allowImplicitDismissal}
      dirty={dirty}
    >
      <SheetContent
        side="right"
        className={cn("w-full border-l border-border p-0", maxWidthClassName)}
      >
        {onSubmit ? (
          <form
            className="flex min-h-0 flex-1 flex-col"
            onSubmit={onSubmit}
            noValidate={noValidate}
          >
            {content}
          </form>
        ) : (
          <div className="flex min-h-0 flex-1 flex-col">{content}</div>
        )}
      </SheetContent>
    </Sheet>
  );
}

export function AppointmentPreviewSheet({
  open,
  onOpenChange,
  dirty,
  icon,
  title,
  description,
  maxWidthClassName: maxWidthClassNameProp,
  headerClassName,
  bodyClassName,
  children,
}: {
  open: boolean;
  onOpenChange: (
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) => void;
  dirty?: boolean;
  icon?: LucideIcon;
  title: ReactNode;
  description?: ReactNode;
  maxWidthClassName?: string;
  headerClassName?: string;
  bodyClassName?: string;
  children: ReactNode;
}) {
  const maxWidthClassName = maxWidthClassNameProp ?? "sm:max-w-[560px]";
  return (
    <Sheet open={open} onOpenChange={onOpenChange} dirty={dirty}>
      <SheetContent
        side="right"
        className={cn("w-full border-l border-border p-0", maxWidthClassName)}
      >
        <AdminSheetScaffold
          icon={icon}
          title={title}
          description={description}
          headerClassName={cn("px-4 py-3", headerClassName)}
          bodyClassName={cn(
            "min-h-0 overscroll-y-contain [-webkit-overflow-scrolling:touch]",
            bodyClassName,
            "space-y-4 px-5 pt-4 pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]",
          )}
        >
          {children}
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}

export function AppointmentPreviewSheetLoadingState({
  open,
  onOpenChange,
  icon,
  title,
  description,
  maxWidthClassName: maxWidthClassNameProp,
  bodyClassName,
  loadingLabel,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  icon?: LucideIcon;
  title: ReactNode;
  description?: ReactNode;
  maxWidthClassName?: string;
  bodyClassName?: string;
  loadingLabel: ReactNode;
}) {
  const maxWidthClassName = maxWidthClassNameProp ?? "sm:max-w-[560px]";
  return (
    <AppointmentPreviewSheet
      icon={icon}
      open={open}
      onOpenChange={onOpenChange}
      title={title}
      description={description}
      maxWidthClassName={maxWidthClassName}
      bodyClassName={bodyClassName}
    >
      <div className="flex min-h-[220px] items-center justify-center text-sm text-muted-foreground">
        <LoaderCircle className="mr-2 size-4 animate-spin" />
        {loadingLabel}
      </div>
    </AppointmentPreviewSheet>
  );
}

export function Field({
  label,
  labelAccessory,
  children,
  className,
  required: requiredProp,
}: {
  label: string;
  labelAccessory?: ReactNode;
  children: ReactNode;
  compact?: boolean;
  className?: string;
  required?: boolean;
}) {
  const required = requiredProp ?? false;
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className={cn(tokens.text.label, labelAccessory && "flex flex-wrap items-center gap-1.5")}>
        <span>
          {label}
          {required ? (
            <span aria-hidden="true" className="ml-1 text-[var(--brand)]">
              *
            </span>
          ) : null}
        </span>
        {labelAccessory}
      </span>
      {children}
    </label>
  );
}

export function AppointmentSectionHeading({
  icon,
  title,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  description?: ReactNode;
}) {
  return (
    <div className="min-w-0">
      <div className="flex min-w-0 items-center gap-2">
        <h3 className={cn(tokens.text.sectionTitle, "min-w-0 break-words")}><SectionHeading icon={icon}>{title}</SectionHeading></h3>
      </div>
    </div>
  );
}

export function AppointmentDotLabel({ children }: { children: ReactNode }) {
  return (
    <div className="flex min-w-0 items-center gap-2">
      <p className={cn(tokens.text.eyebrow, "min-w-0 break-words")}><SectionHeading icon={Tag}>{children}</SectionHeading></p>
    </div>
  );
}

export function EmptyState({ text }: { text: string }) {
  return <EmptyCell>{text}</EmptyCell>;
}
