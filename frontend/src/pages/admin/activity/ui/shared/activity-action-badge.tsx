import { AiMark } from "@/components/ui/ai-mark";
import { StatusChip } from "@/components/ui/status-chip";
import type { Translations } from "@/lib/i18n";

import { actionLabel, actionTone, isAiActivityAction } from "../../model/activity-model";

export function ActivityActionBadge({
  action,
  translations,
}: {
  action: string;
  translations: Translations;
}) {
  const tone = actionTone(action);
  return (
    <StatusChip
      tone={
        tone === "brand" ? "info" : (tone as "success" | "warning" | "error" | "neutral")
      }
      title={actionLabel(action, translations)}
    >
      {isAiActivityAction(action) ? <AiMark className="size-3" aria-hidden="true" /> : null}
      <span className="min-w-0 truncate [overflow-wrap:anywhere]">
        {actionLabel(action, translations)}
      </span>
    </StatusChip>
  );
}
