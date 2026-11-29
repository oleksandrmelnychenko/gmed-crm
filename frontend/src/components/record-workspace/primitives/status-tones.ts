export const STATUS_TONE = {
  success: "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-200",
  warning: "border-amber-200 bg-amber-50 text-amber-700 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200",
  error: "border-rose-200 bg-rose-50 text-rose-700 dark:border-rose-900/50 dark:bg-rose-950/40 dark:text-rose-200",
  info: "border-sky-200 bg-sky-50 text-sky-700 dark:border-sky-900/50 dark:bg-sky-950/40 dark:text-sky-200",
  neutral: "border-border/60 bg-muted/25 text-muted-foreground",
  brand: "border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-900/50 dark:bg-violet-950/40 dark:text-violet-200",
} as const;

export type StatusTone = keyof typeof STATUS_TONE;

const STATUS_TONE_MAP: Record<string, StatusTone> = {
  active: "success",
  completed: "success",
  paid: "success",
  signed: "success",
  closed: "success",
  approved: "success",
  ready: "success",
  passed: "success",
  stamped: "success",
  in_progress: "warning",
  partially_paid: "warning",
  pending: "warning",
  sent: "info",
  planned: "info",
  confirmed: "info",
  open: "info",
  running: "info",
  draft: "neutral",
  expired: "neutral",
  archived: "neutral",
  disabled: "neutral",
  cancelled: "error",
  terminated: "error",
  overdue: "error",
  rejected: "error",
  revoked: "error",
  failed: "error",
};

export function toneForStatus(status: string | null | undefined): StatusTone {
  if (!status) return "neutral";
  return STATUS_TONE_MAP[status] ?? "neutral";
}
