import { appDateKey } from "@/lib/app-time-zone";
import { formatIntakeDate } from "@/pages/orders/model/order-intake";

export type OrderPeriodWarning = { key: "past" | "started"; ru: string; de: string };

export function orderPeriodWarnings(
  dateFrom: string | null | undefined,
  dateTo: string | null | undefined,
  today = appDateKey(),
): OrderPeriodWarning[] {
  const warnings: OrderPeriodWarning[] = [];
  if (dateTo && dateTo < today) {
    warnings.push({
      key: "past",
      ru: `Период заказа уже прошёл (${formatIntakeDate(dateFrom)} – ${formatIntakeDate(dateTo)}).`,
      de: `Der Auftragszeitraum liegt in der Vergangenheit (${formatIntakeDate(dateFrom)} – ${formatIntakeDate(dateTo)}).`,
    });
  } else if (dateFrom && dateFrom < today) {
    warnings.push({
      key: "started",
      ru: `Начало периода заказа уже прошло (${formatIntakeDate(dateFrom)}).`,
      de: `Der Auftragsbeginn liegt in der Vergangenheit (${formatIntakeDate(dateFrom)}).`,
    });
  }
  return warnings;
}
