import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { formatAppDate } from "@/lib/app-time-zone";

/**
 * The day a position was rendered (owner 2026-11-28): the visit an
 * interpreter report or a medical visit stands for, the start of a Concierge
 * service. The printed invoice carries the same day in its «Datum» column.
 */
export function ServiceDay({ date }: { date?: string | null }) {
  if (!date) return null;
  return (
    <span data-testid="invoice-line-service-day" className="inline-flex shrink-0">
      <PortalDateChip>{formatAppDate(date) || date}</PortalDateChip>
    </span>
  );
}
