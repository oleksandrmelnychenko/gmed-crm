import type { LeistungBillingStatus, OrderSummary } from "../model/types";

export const LEISTUNG_PRIMARY_ACTION_CLASS =
  "h-7 rounded-md bg-emerald-600 px-2.5 text-xs text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500";

export function leistungBillingStatusClass(status: LeistungBillingStatus) {
  switch (status) {
    case "paid":
      return "border-emerald-200 bg-emerald-50 text-emerald-700";
    case "partially_paid":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "awaiting_payment":
      return "border-amber-200 bg-amber-50 text-amber-700";
    case "partially_invoiced":
      return "border-violet-200 bg-violet-50 text-violet-700";
    case "not_invoiced":
    case "not_billable":
      return "border-slate-200 bg-slate-50 text-slate-600";
    case "credited":
      return "border-rose-200 bg-rose-50 text-rose-700";
  }
}

export function orderListRowAccent(
  row: Pick<OrderSummary, "id" | "status" | "phase">,
  selectedOrderId: string | null,
) {
  if (row.id === selectedOrderId) return "bg-sky-500";
  if (row.status === "cancelled") return "bg-rose-500";
  if (row.status === "completed") return "bg-emerald-500";
  if (row.phase === "execution") return "bg-amber-500";
  return null;
}
