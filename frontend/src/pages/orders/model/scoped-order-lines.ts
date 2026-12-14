import {
  agencyServiceLineName,
  agencyServiceNameLabel,
  agencyServiceUnitCount,
} from "@/lib/agency-service-labels";
import type { Lang, Translations } from "@/lib/i18n";

import type { OrderDetail } from "./types";

type ScopedLine = OrderDetail["leistungen"][number];

export function scopedLineName(line: ScopedLine, translations: Translations): string {
  const description = line.description?.trim();
  if (description) {
    return agencyServiceLineName(line.agency_service_key, description, translations) || description;
  }
  return agencyServiceNameLabel(line.agency_service_key, line.agency_service_name, translations);
}

export function scopedLineQuantity(line: ScopedLine, translations: Translations, lang: Lang): string {
  const quantity = line.quantity;
  const value =
    typeof quantity === "number" || typeof quantity === "string" ? String(quantity) : "";
  return agencyServiceUnitCount(value, line.agency_service_unit_label, translations, lang);
}

export function canDeliverScopedLine(
  detail: Pick<OrderDetail, "read_scope">,
  line: Pick<ScopedLine, "delivered_at" | "status">,
  viewerRole: string | null | undefined,
): boolean {
  return (
    viewerRole === "concierge" &&
    detail.read_scope === "concierge_services" &&
    !line.delivered_at &&
    line.status !== "cancelled"
  );
}
