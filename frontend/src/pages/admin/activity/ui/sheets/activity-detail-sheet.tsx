import { FileText, History, ListTree } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { SheetActionsFooter } from "@/components/admin-page-patterns";
import { EmptyCell } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Translations } from "@/lib/i18n";
import { activityChangeEntries, activityContextEntries } from "@/pages/admin-activity-context";
import { formatAdminDateTime } from "@/pages/admin-pages.helpers";

import {
  actionLabel,
  actorLabel,
  entityDisplay,
  isRedactedContext,
  prettyContext,
  type ActivityRow,
} from "../../model/activity-model";
import { ActivityActionBadge } from "../shared/activity-action-badge";

function ActivityContextDetails({
  context,
  changes = [],
  t,
}: {
  context: Record<string, unknown> | null;
  changes?: ReturnType<typeof activityChangeEntries>;
  t: Translations;
}) {
  if (isRedactedContext(context)) {
    return (
      <p className="rounded-lg border border-border/50 bg-card/60 p-3 text-xs text-muted-foreground">
        {t.activity_context_redacted}
      </p>
    );
  }
  const entries = [...changes, ...activityContextEntries(context, t)];
  const hasRaw = Boolean(context && Object.keys(context).length > 0);
  return (
    <div className="space-y-2.5">
      {entries.length ? (
        <dl className="grid gap-x-4 gap-y-1.5 rounded-lg border border-border/50 bg-card/60 p-3 text-xs sm:grid-cols-[minmax(0,14rem)_minmax(0,1fr)]">
          {entries.map((entry) => (
            <div key={entry.key} className="contents">
              <dt className="text-muted-foreground">{entry.label}</dt>
              <dd className="break-words text-foreground">{entry.value}</dd>
            </div>
          ))}
        </dl>
      ) : (
        <p className="text-xs text-muted-foreground">{t.uiText.activity_context_empty}</p>
      )}
      {hasRaw ? (
        <details className="rounded-lg border border-border/50 bg-card/60">
          <summary className="cursor-pointer px-3 py-2 text-xs text-muted-foreground">
            {t.uiText.activity_technical_data}
          </summary>
          <pre className="overflow-x-auto border-t border-border/50 p-3 text-xs leading-6 text-muted-foreground">
            {prettyContext(context)}
          </pre>
        </details>
      ) : null}
    </div>
  );
}

export interface AdminActivityDetailSheetProps {
  detailOpen: boolean;
  lang: Parameters<typeof formatAdminDateTime>[1];
  selectedActivity: ActivityRow | null;
  t: Translations;
  onOpenChange: (open: boolean) => void;
}

export function AdminActivityDetailSheet({
  detailOpen,
  lang,
  selectedActivity,
  t,
  onOpenChange,
}: AdminActivityDetailSheetProps) {
  return (
    <Dialog open={detailOpen} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={History}
        maxWidthClassName="sm:w-[calc(100vw-2rem)] sm:max-w-[800px]"
        title={selectedActivity ? actionLabel(selectedActivity.action, t) : t.activity_details}
        description={
          selectedActivity
            ? `${actorLabel(selectedActivity, t)} · ${formatAdminDateTime(selectedActivity.created_at, lang)}`
            : t.activity_subtitle
        }
        footer={
          <SheetActionsFooter>
            <Button
              type="button"
              variant="outline"
              className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
              onClick={() => onOpenChange(false)}
            >
              {t.common_cancel}
            </Button>
          </SheetActionsFooter>
        }
      >
        {selectedActivity ? (
          <>
            <section className="min-w-0 space-y-3 rounded-xl border border-border/60 bg-card p-3">
              <h3>
                <SectionHeading icon={FileText}>{t.activity_details}</SectionHeading>
              </h3>

              <div className="grid min-w-0 gap-2.5 sm:grid-cols-2">
                <div className="rounded-lg border border-border/50 bg-card/60 px-3 py-2.5">
                  <p className="text-[11.5px] text-muted-foreground">{t.activity_user}</p>
                  <p className="mt-1 text-sm font-medium text-foreground">
                    {actorLabel(selectedActivity, t)}
                  </p>
                  <p className="mt-1 break-words text-xs text-muted-foreground">
                    {selectedActivity.user_email || "-"}
                  </p>
                </div>
                <div className="rounded-lg border border-border/50 bg-card/60 px-3 py-2.5">
                  <p className="text-[11.5px] text-muted-foreground">{t.activity_action}</p>
                  <div className="mt-1">
                    <ActivityActionBadge action={selectedActivity.action} translations={t} />
                  </div>
                </div>
                <div className="rounded-lg border border-border/50 bg-card/60 px-3 py-2.5">
                  <p className="text-[11.5px] text-muted-foreground">{t.activity_entity}</p>
                  <p className="mt-1 break-words text-sm font-medium text-foreground">
                    {entityDisplay(
                      selectedActivity.entity_type,
                      selectedActivity.entity_id,
                      t,
                      selectedActivity.entity_name,
                    ) || "-"}
                  </p>
                  {selectedActivity.entity_email ? (
                    <p className="mt-1 break-words text-xs text-muted-foreground">
                      {selectedActivity.entity_email}
                    </p>
                  ) : null}
                </div>
                <div className="rounded-lg border border-border/50 bg-card/60 px-3 py-2.5">
                  <p className="text-[11.5px] text-muted-foreground">{t.activity_time}</p>
                  <p className="mt-1 text-sm font-medium text-foreground">
                    {formatAdminDateTime(selectedActivity.created_at, lang) || "-"}
                  </p>
                </div>
              </div>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/60 bg-card p-3">
              <h3>
                <SectionHeading icon={ListTree}>{t.activity_details}</SectionHeading>
              </h3>
              <ActivityContextDetails
                context={selectedActivity.context}
                changes={activityChangeEntries(
                  selectedActivity.old_value,
                  selectedActivity.new_value,
                  t,
                )}
                t={t}
              />
            </section>
          </>
        ) : (
          <EmptyCell>{t.activity_subtitle}</EmptyCell>
        )}
      </AdminDialogScaffold>
    </Dialog>
  );
}
