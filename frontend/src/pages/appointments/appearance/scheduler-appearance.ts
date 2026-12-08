export const appointmentSchedulerToolbarShellClassName =
  "appointments-scheduler-divider relative z-30 w-full border-b border-border/70 bg-card px-3 py-2";
export const appointmentSchedulerToolbarRowClassName =
  "appointments-scheduler-toolbar flex w-full flex-nowrap items-end gap-1.5 overflow-x-auto";
export const appointmentSchedulerToolbarGroupClassName =
  "appointments-scheduler-search flex w-full items-end gap-1.5";
export const appointmentSchedulerToolbarIconButtonClassName =
  "size-8 shrink-0 rounded-lg";
export const appointmentSchedulerToolbarSearchButtonClassName =
  "h-8 w-full justify-start rounded-lg border-border bg-background px-3 text-[13px] font-normal text-muted-foreground lg:w-[18rem]";
export const appointmentSchedulerToolbarQueueButtonClassName =
  "h-8 shrink-0 rounded-lg px-3";
export const appointmentMobileAgendaCardClassName =
  "rounded-lg border border-border/70 bg-card p-4";
export const appointmentMobileAgendaSearchInputClassName =
  "h-10 rounded-xl bg-field text-base lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base";
export const appointmentMobileAgendaInfoBadgeClassName =
  "rounded-full border border-sky-200 bg-sky-50 px-2 py-1 text-[10px] font-semibold text-sky-700";
export const appointmentMobileAgendaNeutralBadgeClassName =
  "rounded-full border border-border bg-muted px-2 py-1 text-[10px] font-semibold text-muted-foreground";
export const appointmentMobileAgendaWarningBadgeClassName =
  "rounded-full border border-amber-200 bg-amber-50 px-2 py-1 text-[10px] font-semibold text-amber-700";

export function appointmentMobileAgendaStatToneClassName(
  tone: "sky" | "amber" | "slate",
) {
  switch (tone) {
    case "sky":
      return "bg-sky-100 text-sky-700";
    case "amber":
      return "bg-amber-100 text-amber-700";
    default:
      return "bg-muted text-muted-foreground";
  }
}
