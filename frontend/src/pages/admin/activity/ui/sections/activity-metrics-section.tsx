import { Activity, Database, KeyRound, Settings2, ShieldAlert, UsersRound } from "lucide-react";

import type { Lang, Translations } from "@/lib/i18n";
import type { formatAdminDateTime } from "@/pages/admin-pages.helpers";

import type { ActivityView, AdminActivityMetricsValue } from "../../model/activity-model";

const DAY_UNIT_FORMATTERS: Record<Lang, Intl.NumberFormat> = {
  ru: new Intl.NumberFormat("ru", {
    style: "unit",
    unit: "day",
    unitDisplay: "long",
  }),
  de: new Intl.NumberFormat("de", {
    style: "unit",
    unit: "day",
    unitDisplay: "long",
  }),
};

export function AdminActivityMetrics({
  metrics,
  t,
}: {
  metrics: AdminActivityMetricsValue;
  t: Translations;
}) {
  const cards = [
    {
      label: t.activity_metric_events_24h,
      value: metrics.activity24h,
      icon: Activity,
    },
    {
      label: t.activity_metric_users_24h,
      value: metrics.activeUsers24h,
      icon: UsersRound,
    },
    {
      label: t.activity_metric_changes_24h,
      value: metrics.changes24h,
      icon: Database,
    },
    {
      label: t.activity_metric_security_24h,
      value: metrics.security24h,
      icon: ShieldAlert,
    },
  ];
  return (
    <div
      data-testid="activity-metrics"
      className="grid min-w-0 grid-cols-1 gap-2 min-[360px]:grid-cols-2 xl:grid-cols-4"
    >
      {cards.map(({ label, value, icon: Icon }) => (
        <article
          key={label}
          className="min-w-0 rounded-xl border border-border/70 bg-card p-3"
        >
          <div className="flex items-start justify-between gap-2">
            <p className="font-mono text-[10.5px] font-medium leading-4 text-muted-foreground">
              {label}
            </p>
            <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden />
          </div>
          <p className="mt-1 font-mono text-xl font-semibold tabular-nums">{value}</p>
          <p className="mt-1 text-[11px] text-muted-foreground">
            {t.activity_metric_window_24h}
          </p>
        </article>
      ))}
    </div>
  );
}

export function AdminActivityViewSelector({
  view,
  retention,
  lang,
  t,
  onChange,
}: {
  view: ActivityView;
  retention: { technicalDays: number; meaningfulDays: number };
  lang: Parameters<typeof formatAdminDateTime>[1];
  t: Translations;
  onChange: (view: ActivityView) => void;
}) {
  const options: Array<{
    icon: typeof Activity;
    label: string;
    value: ActivityView;
  }> = [
    { icon: Activity, label: t.activity_view_activity, value: "activity" },
    { icon: ShieldAlert, label: t.activity_view_security, value: "security" },
    { icon: KeyRound, label: t.activity_view_access, value: "access" },
    { icon: Settings2, label: t.activity_view_technical, value: "technical" },
  ];
  return (
    <section className="flex flex-col gap-3 rounded-xl border border-border/60 bg-card px-3 py-2.5 lg:flex-row lg:items-center lg:justify-between">
      <div className="min-w-0">
        <div className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-muted p-1 sm:inline-flex sm:flex-wrap">
          {options.map((option) => {
            const Icon = option.icon;
            return (
              <button
                key={option.value}
                type="button"
                data-workspace-tab
                aria-pressed={view === option.value}
                onClick={() => onChange(option.value)}
                className="inline-flex min-h-10 min-w-0 items-center justify-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
              >
                <Icon className="size-3.5 shrink-0" />
                <span className="truncate">{option.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="min-w-0 rounded-lg border border-border/50 bg-muted/40 px-3 py-2 text-xs leading-5 text-muted-foreground lg:max-w-[300px]">
        <span className="font-medium text-foreground">{t.activity_retention}:</span>{" "}
        {t.activity_retention_technical}{" "}
        {DAY_UNIT_FORMATTERS[lang].format(retention.technicalDays)}{" "}
        · {t.activity_retention_meaningful}{" "}
        {DAY_UNIT_FORMATTERS[lang].format(retention.meaningfulDays)}
      </div>
    </section>
  );
}
