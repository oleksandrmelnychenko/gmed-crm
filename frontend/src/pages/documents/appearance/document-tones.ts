import {
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  type StatusTone,
} from "@/components/ui-shell";

export const documentSelectClassName = shellSelectClassName;

export const documentFilterControlClassName =
  "h-10 rounded-lg border-input bg-field text-base shadow-none md:h-8 lg:text-[13px] pointer-coarse:h-11 pointer-coarse:text-base";

export const documentTextareaClassName = shellTextareaClass;

export const documentSectionClassName = "border-0 bg-transparent p-0 shadow-none";

export const documentPageActionClassName =
  "h-8 gap-1.5 rounded-lg max-lg:h-auto max-lg:whitespace-normal max-lg:py-1.5";

export function documentStatusTone(status: string): StatusTone {
  if (status === "active") return "success";
  if (status === "archived") return "neutral";
  return "warning";
}

export function documentVisibilityTone(visibility: string): StatusTone {
  if (visibility === "patient_visible") return "success";
  if (visibility === "released_external") return "brand";
  if (visibility === "released_internal") return "info";
  return "neutral";
}

export function documentSensitivityTone(value: string): StatusTone {
  const normalized = value.toLowerCase();
  if (normalized === "medical") return "error";
  if (normalized === "financial") return "warning";
  return "info";
}

export function translationRequestChevronTone(status: string) {
  switch (status) {
    case "completed":
      return "text-emerald-600";
    case "in_progress":
      return "text-sky-600";
    case "cancelled":
      return "text-rose-500";
    default:
      return "text-amber-600";
  }
}
