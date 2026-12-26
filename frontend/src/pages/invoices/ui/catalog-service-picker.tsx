import { useEffect, useState } from "react";
import { ListPlus } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SectionHeading } from "@/components/ui/section-heading";
import { selectClass } from "@/components/ui-shell";
import { formatMoneyAmount } from "@/lib/money";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import { listAgencyServicePriceChoices } from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import {
  germanDateLabel,
  parseServicePriceOptionValue,
  serviceBillingUnitLabel,
  servicePriceOptionValue,
} from "@/pages/orders/model/order-service-presentation";

import type { CatalogServicePick } from "../model/catalog-service-line";

/** The company's own services with their prices; the pick becomes a line of the invoice. */
export function CatalogServicePicker({ de, currency, effectiveOn, disabled, onPick }: {
  de: boolean;
  currency: string;
  /** Prices of that day are recommended; without it, today's. */
  effectiveOn?: string;
  disabled?: boolean;
  onPick: (pick: CatalogServicePick) => void;
}) {
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [services, setServices] = useState<AgencyServiceItem[]>([]);
  useEffect(() => {
    let cancelled = false;
    fetchAgencyServices("/agency-services?active_only=true")
      .then((items) => {
        if (!cancelled) setServices(items);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);
  if (services.length === 0) return null;

  const choicesOf = (service: AgencyServiceItem) => listAgencyServicePriceChoices(service, effectiveOn || undefined);
  return (
    <div className="space-y-1.5">
      <label htmlFor="invoice-catalog-service" className="flex items-center gap-2 text-xs font-semibold text-foreground">
        <SectionHeading icon={ListPlus}>{tx("Добавить услугу из каталога", "Leistung aus dem Katalog hinzufügen")}</SectionHeading>
      </label>
      <NativeComboboxSelect
        id="invoice-catalog-service"
        className={selectClass}
        value=""
        hidePlaceholderOption
        disabled={disabled}
        onChange={(event) => {
          const chosen = parseServicePriceOptionValue(event.target.value);
          const service = services.find((item) => item.id === chosen?.serviceId);
          const price = service && choicesOf(service).find((item) => item.id === chosen?.priceVersionId);
          if (service && price) onPick({ service, unitPrice: price.unit_price, vatRate: price.vat_rate });
        }}
      >
        <option value="">{tx("Выберите услугу и цену", "Leistung und Preis auswählen")}</option>
        {services.map((service) => (
          <optgroup key={service.id} label={(!de && service.name_ru?.trim()) || service.service_name} data-variant="pill">
            {choicesOf(service).map((price) => (
              <option
                key={price.id || "catalog"}
                value={servicePriceOptionValue(service.id, price.id)}
                data-variant="catalog-price"
                disabled={price.currency.toUpperCase() !== currency.toUpperCase()}
              >
                {formatMoneyAmount(price.unit_price, price.currency)} / {serviceBillingUnitLabel(service.unit_label, tx)} · {price.name || germanDateLabel(price.valid_from)}{price.is_effective ? ` · ${tx("Рекомендуемая", "Empfohlen")}` : ""}
              </option>
            ))}
          </optgroup>
        ))}
      </NativeComboboxSelect>
    </div>
  );
}
