import {
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
} from "@/components/ui-shell";
import { cn } from "@/lib/utils";

export const selectClassName = shellSelectClassName;

export const formSelectClassName = cn(
  shellInputClassName,
  "w-full border border-input px-2.5 py-1 text-base lg:text-sm pointer-coarse:text-base font-normal text-foreground hover:bg-card focus-visible:ring-2 focus-visible:ring-ring/25",
);

export const availabilityTimeInputClassName = cn(
  shellInputClassName,
  "h-9 min-w-0 px-2 text-base lg:text-sm pointer-coarse:text-base tabular-nums [color-scheme:light] [&::-webkit-calendar-picker-indicator]:cursor-pointer [&::-webkit-calendar-picker-indicator]:opacity-70",
);

export const providerDetailSectionClassName = "bg-card p-3";

export const providerDetailPanelClassName = cn(
  "space-y-2 rounded-xl",
  providerDetailSectionClassName,
);

export const providerPrimaryActionButtonClassName =
  "h-7 rounded-lg bg-primary px-2.5 text-primary-foreground hover:bg-primary/90 focus-visible:ring-ring/30";

export const contactAddButtonClassName = providerPrimaryActionButtonClassName;

export const textareaClassName = shellTextareaClass;

export function cardClass(extra?: string) {
  return cn("rounded-xl bg-card", extra);
}

export function weeklyAvailabilityBadgeClass(closed: boolean) {
  return closed
    ? "border-orange-200 bg-orange-50 text-orange-800"
    : "border-border/60 bg-muted/30 text-foreground";
}

export function providerTypeBadgeClass(isMedical: boolean) {
  return isMedical
    ? "border-sky-200 bg-sky-50 text-sky-700"
    : "border-violet-200 bg-violet-50 text-violet-700";
}

export function activeBadgeClass(active: boolean) {
  return active
    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
    : "border-slate-200 bg-slate-50 text-slate-600";
}
