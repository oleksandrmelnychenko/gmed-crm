import type { PortalConciergeServiceItem } from "./portal-shared";

type ContextItem = Pick<
  PortalConciergeServiceItem,
  "title" | "provider_name" | "assigned_concierge_name" | "appointment_title"
> & { vendor_name?: string | null };

export function portalServiceContext(
  item: ContextItem,
  { vendorShownSeparately = false }: { vendorShownSeparately?: boolean } = {},
): string {
  const vendor = item.vendor_name?.trim() ?? "";
  const supplier = vendor ? (vendorShownSeparately ? "" : vendor) : item.provider_name;
  const seen = new Set([item.title.trim().toLocaleLowerCase()]);
  return [supplier, item.assigned_concierge_name, item.appointment_title]
    .map((value) => value?.trim() ?? "")
    .filter((value) => {
      const key = value.toLocaleLowerCase();
      if (!value || seen.has(key)) return false;
      seen.add(key);
      return true;
    })
    .join(" / ");
}
