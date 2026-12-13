import { SectionHeading } from "@/components/ui/section-heading";
import { Children, cloneElement, isValidElement, type ReactNode } from "react";
import { LoaderCircle, type LucideIcon } from "lucide-react";

import { CountBadge } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import {
  SheetHeader,
  SheetTitle,
  useSheetDismissalGuard,
} from "@/components/ui/sheet";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { useOverlaySaveDisabled } from "@/components/ui/dismissal-guard";

type MetricTone = "sky" | "emerald" | "amber" | "slate" | "rose";

const SHEET_BODY_WRAPPER_BASE_CLASS = "space-y-3 rounded-xl";

function resolveSheetBodyWrapperClassName({
  bodyWrapperClassName,
}: {
  bodyWrapperClassName?: string;
}) {
  return bodyWrapperClassName ?? SHEET_BODY_WRAPPER_BASE_CLASS;
}

function getSheetBodyWrapperElement(children: ReactNode) {
  const nodes = Children.toArray(children);

  if (nodes.length !== 1) return null;

  const [node] = nodes;

  if (!isValidElement<{ className?: unknown }>(node) || node.type !== "div") {
    return null;
  }

  const { className } = node.props;

  if (typeof className !== "string") return null;

  const hasSpacing = /\bspace-y-[234568]\b/.test(className);
  const hasWrapperShape = /\brounded-xl\b/.test(className);
  const hasFrame = /\b(border|shadow|ring)\b/.test(className);

  return hasSpacing && hasWrapperShape && !hasFrame ? node : null;
}

function SheetBodyContent({
  children,
  className,
}: {
  children: ReactNode;
  className: string;
}) {
  const wrapper = getSheetBodyWrapperElement(children);

  if (wrapper) {
    return cloneElement(wrapper, { className });
  }

  return <div className={className}>{children}</div>;
}

function SheetFooterError({ error }: { error?: ReactNode }) {
  return error ? (
    <div
      role="alert"
      className="border-t border-rose-200 bg-rose-50 px-4 py-2 text-xs font-medium text-rose-800"
    >
      {error}
    </div>
  ) : null;
}

function SheetFooterHint({ hint }: { hint?: ReactNode }) {
  return hint ? (
    <div
      role="status"
      className="border-t border-border px-4 pt-2 text-xs text-muted-foreground"
    >
      {hint}
    </div>
  ) : null;
}

/**
 * A sheet that saves only changes (`requireChanges`) disables Save while the
 * form is unchanged. Say so next to the button instead of a silent, dead
 * Save (QA 2026-10-11, catalogue item sheet).
 */
function useNoChangesHint(enabled: boolean) {
  const { t } = useLang();
  const saveDisabled = useOverlaySaveDisabled();
  return enabled && saveDisabled ? t.common_save_no_changes : null;
}

function normalizeMetricValue(value: ReactNode) {
  return typeof value === "number" && !Number.isFinite(value) ? "-" : value;
}

export function AdminToolbar({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "relative z-30 flex w-full min-w-0 flex-wrap items-center gap-1.5 rounded-lg border border-border bg-card p-2",
        "[&_[data-slot=input]]:bg-field lg:pointer-fine:[&_[data-slot=input]]:text-[13px]",
        "[&_[data-slot=select-trigger]]:bg-field lg:pointer-fine:[&_[data-slot=select-trigger]]:text-[13px]",
        className,
      )}
    >
      {children}
    </div>
  );
}

/**
 * Grid of `AdminInlineMetric` cards: one column on the narrowest phones, two
 * from 360 px, all in one row from `xl`. A fixed column count squeezed four
 * cards into 82 px columns at 375 px and their texts overlapped (QA E-32).
 */
export const ADMIN_INLINE_METRICS_GRID =
  "grid grid-cols-1 gap-y-2 overflow-hidden rounded-xl border border-border bg-card px-2 py-2.5 min-[360px]:grid-cols-2 xl:grid-flow-col xl:grid-cols-none xl:auto-cols-fr [&>article:not(:last-child)_.admin-inline-metric-separator]:xl:block";

export function AdminInlineMetric({
  icon: Icon,
  label,
  value,
  description,
  tone = "slate",
}: {
  icon: LucideIcon;
  label: ReactNode;
  value: ReactNode;
  description?: ReactNode;
  tone?: MetricTone;
}) {
  void tone;
  const hasLabel = Boolean(label);
  const hasDescription = Boolean(description);
  const hasTwoLabels = hasLabel && hasDescription;
  const singleLabel = hasLabel ? label : description;
  const displayValue = normalizeMetricValue(value);

  return (
    <article
      className={cn(
        "relative min-w-[130px] flex-1 px-2.5 py-0.5",
        hasTwoLabels ? "min-h-[52px]" : "min-h-[36px]",
      )}
    >
      <div className="flex items-baseline gap-1.5">
        <Icon className="size-4 shrink-0 text-foreground" />
        <p className="font-mono text-lg font-semibold leading-none tabular-nums text-foreground">
          {displayValue}
        </p>
      </div>
      {hasTwoLabels ? (
        <>
          <p className="mt-[4px] break-words text-[11px] leading-tight text-muted-foreground">
            {description}
          </p>
          <p className="mt-0.5 break-words text-xs font-medium leading-tight text-muted-foreground">
            {label}
          </p>
        </>
      ) : singleLabel ? (
        <p className="mt-0.5 break-words text-xs font-medium leading-tight text-muted-foreground">
          {singleLabel}
        </p>
      ) : null}
    </article>
  );
}

export function AdminTableCard({
  title,
  icon,
  count,
  accessory,
  children,
  className,
}: {
  title?: ReactNode;
  icon?: LucideIcon;
  description?: ReactNode;
  count?: ReactNode;
  accessory?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  const hasHeader = title !== undefined || count !== undefined || Boolean(accessory);
  return (
    <div className={cn("min-w-0 space-y-2", className)}>
      {hasHeader ? (
        <div className="flex flex-wrap items-start justify-between gap-3 px-1">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            {title !== undefined ? (
              <h3 className="text-[13px] font-semibold tracking-tight text-foreground">
                {icon ? <SectionHeading icon={icon}>{title}</SectionHeading> : title}
              </h3>
            ) : null}
            {count !== undefined ? <CountBadge>{count}</CountBadge> : null}
          </div>
          {accessory ? <div className="shrink-0">{accessory}</div> : null}
        </div>
      ) : null}
      {children}
    </div>
  );
}

export function AdminSectionTitle({
  children,
  icon,
  className,
  variant = "default",
}: {
  children: ReactNode;
  className?: string;
  variant?: "default" | "mono";
  icon?: LucideIcon;
}) {
  return (
    <h3
      className={cn(
        "inline-flex min-w-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground",
        variant === "mono" && "font-mono tracking-normal",
        className,
      )}
    >
      <SectionHeading icon={icon}>{children}</SectionHeading>
    </h3>
  );
}

export function AdminSheetScaffold({
  title,
  icon,
  description,
  children,
  footer,
  className,
  headerClassName,
  bodyClassName,
  bodyWrapperClassName,
  hideHeader = false,
}: {
  title: ReactNode;
  icon?: LucideIcon;
  description?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  className?: string;
  headerClassName?: string;
  bodyClassName?: string;
  bodyWrapperClassName?: string;
  hideHeader?: boolean;
}) {
  void description;
  const resolvedBodyWrapperClassName = resolveSheetBodyWrapperClassName({
    bodyWrapperClassName,
  });

  return (
    <div className={cn("flex flex-1 min-h-0 flex-col", className)}>
      {hideHeader ? null : (
        <SheetHeader className={cn("shrink-0 px-4 pt-3 pb-1", headerClassName, "pr-14")}>
          <SheetTitle>{icon ? <SectionHeading icon={icon}>{title}</SectionHeading> : title}</SheetTitle>
        </SheetHeader>
      )}
      <div
        data-slot="sheet-body"
        className={cn(
          "min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] space-y-3 px-4 py-3",
          !footer && "pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]",
          bodyClassName,
        )}
      >
        <SheetBodyContent className={resolvedBodyWrapperClassName}>
          {children}
        </SheetBodyContent>
      </div>
      {footer}
    </div>
  );
}

export function SheetFormFooter({
  cancelLabel,
  error,
  submitLabel,
  submittingLabel,
  submitting = false,
  submitDisabled = false,
  hint,
  onCancel,
  onSubmit,
  secondaryAction,
}: {
  cancelLabel: ReactNode;
  error?: ReactNode;
  /** An action on the left of the footer, e.g. removing the edited record. */
  secondaryAction?: ReactNode;
  submitLabel: ReactNode;
  submittingLabel?: ReactNode;
  submitting?: boolean;
  submitDisabled?: boolean;
  /** Neutral explanation shown next to the actions, e.g. why Save is disabled. */
  hint?: ReactNode;
  onCancel: () => void;
  onSubmit?: () => void;
}) {
  const handleCancel = useSheetDismissalGuard(onCancel);
  const saveDisabled = useOverlaySaveDisabled();
  const noChangesHint = useNoChangesHint(!submitting);

  return (
    <div data-slot="sheet-footer" className="shrink-0 bg-popover">
      <SheetFooterError error={error} />
      {error ? null : <SheetFooterHint hint={hint ?? noChangesHint} />}
      <div className="flex flex-wrap items-center justify-end gap-2 px-4 pt-2.5 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
        {secondaryAction ? <div className="mr-auto flex min-w-0 items-center">{secondaryAction}</div> : null}
        <Button
          type="button"
          variant="outline"
          className="h-auto min-h-11 whitespace-normal rounded-lg py-1.5 text-center sm:min-h-8 [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
          onClick={handleCancel}
          disabled={submitting}
        >
          {cancelLabel}
        </Button>
        <Button
          type={onSubmit ? "button" : "submit"}
          className="h-auto min-h-11 whitespace-normal rounded-lg py-1.5 text-center sm:min-h-8 [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
          disabled={submitting || submitDisabled || saveDisabled}
          onClick={onSubmit}
        >
          {submitting ? <LoaderCircle className="size-4 animate-spin" /> : null}
          {submitting ? (submittingLabel ?? submitLabel) : submitLabel}
        </Button>
      </div>
    </div>
  );
}

export function SheetActionsFooter({
  children,
  error,
  hint,
  noChangesHint = false,
}: {
  children: ReactNode;
  error?: ReactNode;
  /** Neutral explanation shown above the actions. */
  hint?: ReactNode;
  /**
   * The footer holds the sheet's Save: say "no changes" while a
   * `requireChanges` sheet is unchanged. Off by default because some footers
   * only close a read-only sheet.
   */
  noChangesHint?: boolean;
}) {
  const noChangesText = useNoChangesHint(noChangesHint);

  return (
    <div data-slot="sheet-footer" className="shrink-0 bg-popover">
      <SheetFooterError error={error} />
      {error ? null : <SheetFooterHint hint={hint ?? noChangesText} />}
      <div className="flex flex-wrap items-center justify-end gap-2 px-4 pt-2.5 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] max-sm:[&_:is(button,a)]:h-auto max-sm:[&_:is(button,a)]:min-h-11 max-sm:[&_:is(button,a)]:whitespace-normal max-sm:[&_:is(button,a)]:py-2 max-sm:[&_:is(button,a)]:text-center [@media(pointer:coarse)_and_(hover:none)]:[&_:is(button,a)]:h-auto [@media(pointer:coarse)_and_(hover:none)]:[&_:is(button,a)]:min-h-11 [@media(pointer:coarse)_and_(hover:none)]:[&_:is(button,a)]:whitespace-normal">{children}</div>
    </div>
  );
}
