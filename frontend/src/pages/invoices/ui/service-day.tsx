import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { formatAppDate } from "@/lib/app-time-zone";

export function ServiceDay({ date, until }: { date?: string | null; until?: string | null }) {
  if (!date) return null;
  const start = formatAppDate(date) || date;
  const end = until && until > date ? formatAppDate(until) : "";
  return (
    <span data-testid="invoice-line-service-day" className="inline-flex shrink-0">
      <PortalDateChip>{end ? start + "–" + end : start}</PortalDateChip>
    </span>
  );
}
