import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { formatAppDate } from "@/lib/app-time-zone";

export function ServiceDay({ date }: { date?: string | null }) {
  if (!date) return null;
  return (
    <span data-testid="invoice-line-service-day" className="inline-flex shrink-0">
      <PortalDateChip>{formatAppDate(date) || date}</PortalDateChip>
    </span>
  );
}
