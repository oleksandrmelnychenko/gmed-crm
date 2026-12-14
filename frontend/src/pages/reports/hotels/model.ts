import { hasCapability, type Actor } from "@/lib/permissions";

export const breakfastModes = ["unknown", "included", "hotel_extra", "self", "none"] as const;
export type BreakfastMode = typeof breakfastModes[number];
export type BreakfastDetails = {
  breakfast_mode: BreakfastMode; breakfast_count: number | null; breakfast_total: string | null;
  breakfast_currency: string | null; breakfast_payer: "unknown" | "patient" | "company" | "split"; breakfast_notes: string | null;
};
export const emptyBreakfast: BreakfastDetails = { breakfast_mode: "unknown", breakfast_count: null, breakfast_total: null, breakfast_currency: null, breakfast_payer: "unknown", breakfast_notes: null };
export type HotelBreakfastTerms = {
  mode: "unknown" | "included" | "extra" | "unavailable";
  price_per_person: string | null;
  currency: string | null;
  notes: string | null;
  updated_at?: string | null;
};
export const emptyHotelBreakfastTerms: HotelBreakfastTerms = { mode: "unknown", price_per_person: null, currency: null, notes: null };
export type HotelStay = BreakfastDetails & {
  id: string; source: "service" | "task"; task_id: string | null; patient_id: string;
  patient_name: string | null; patient_number: string | null; booking_reference: string | null;
  provider_id: string | null; hotel_name: string | null; city: string | null;
  status: string; check_in: string | null; check_out: string | null;
  room_count: number | null; details_updated_at: string | null; currency: string;
  actual_cost: string | null; cost_estimate: string | null;
  posted_cost: string; posted_count: number; direct_paid: string; company_paid: string;
  provider_due: string; pending_cost: string; pending_count: number;
};
export type HotelWorkspace = { rows: HotelStay[]; from: string; to: string; timezone: string; generated_at: string };
export type HotelDirectoryItem = {
  id: string;
  name: string;
  city: string | null;
  country: string | null;
  breakfast_terms?: Partial<HotelBreakfastTerms> | null;
};
export type HotelFilters = { hotel: string; city: string; currency: string; status: string; search: string; breakfast: string };
export const initialFilters: HotelFilters = { hotel: "all", city: "all", currency: "EUR", status: "committed", search: "", breakfast: "all" };
export type HotelPermissions = { canViewPage: boolean; canEdit: boolean; canCreate: boolean };
export function hotelPermissions(actor?: Actor): HotelPermissions {
  const canEdit = hasCapability(actor, "hotels.edit");
  return { canViewPage: hasCapability(actor, "hotels.view"), canEdit, canCreate: canEdit };
}

const MONEY_CENTS_RE = /^\d+(\.\d{1,2})?$/;
const CURRENCY_CODE_RE = /^[A-Z]{3}$/;
const DATE_KEY_RE = /^\d{4}-\d{2}-\d{2}$/;
const COMMITTED_HOTEL_STATUSES = new Set(["confirmed", "in_service", "completed"]);
const YEAR_SUFFIX_RE = /\s+\d{4}$/;
const CSV_THOUSANDS_RE = /\B(?=(\d{3})+(?!\d))/g;
const CSV_DATE_RE = /^(\d{4})-(\d{2})-(\d{2})/;
const CSV_FORMULA_RE = /^[\s]*[=+\-@\t\r]/;

export const MAX_HOTEL_MONEY_CENTS = 999999999999n;

export function moneyCents(value: string | null): bigint | null {
  if (value === null || !MONEY_CENTS_RE.test(value)) return null;
  const [whole, fraction = ""] = value.split(".");
  return BigInt(whole) * 100n + BigInt(fraction.padEnd(2, "0"));
}
export function decimal(cents: bigint) {
  return `${cents / 100n}.${String(cents % 100n).padStart(2, "0")}`;
}
export function hotelKey(stay: HotelStay) {
  return stay.provider_id ?? `vendor:${stay.hotel_name?.trim().toLocaleLowerCase() || "unknown"}`;
}
export function normalizeHotelBreakfastTerms(value?: Partial<HotelBreakfastTerms> | null): HotelBreakfastTerms {
  const storedMode = value?.mode;
  const mode: HotelBreakfastTerms["mode"] = storedMode === "included" || storedMode === "extra" || storedMode === "unavailable" ? storedMode : "unknown";
  const price = typeof value?.price_per_person === "string" && moneyCents(value.price_per_person) !== null ? value.price_per_person : null;
  const currency = typeof value?.currency === "string" && CURRENCY_CODE_RE.test(value.currency) ? value.currency : null;
  return {
    mode,
    price_per_person: mode === "extra" && price && currency ? price : null,
    currency: mode === "extra" && price && currency ? currency : null,
    notes: typeof value?.notes === "string" && value.notes.trim() ? value.notes : null,
    updated_at: typeof value?.updated_at === "string" ? value.updated_at : null,
  };
}
export function matchesStaySearch(stay: HotelStay, query: string) {
  const needle = query.trim().toLocaleLowerCase();
  return !needle || [stay.patient_name, stay.patient_number, stay.booking_reference]
    .some(value => value?.toLocaleLowerCase().includes(needle));
}
function dateNumber(value: string | null) {
  if (!value || !DATE_KEY_RE.test(value)) return null;
  const parsed = Date.parse(`${value}T00:00:00Z`);
  return Number.isFinite(parsed) && new Date(parsed).toISOString().slice(0, 10) === value ? parsed : null;
}
export function stayNights(stay: HotelStay): number | null {
  const start = dateNumber(stay.check_in), end = dateNumber(stay.check_out);
  return start !== null && end !== null && end > start ? (end - start) / 86400000 : null;
}
export function stayCost(stay: HotelStay) {
  const actual = moneyCents(stay.actual_cost);
  if (actual !== null) return { cents: actual, estimated: false };
  const estimate = stay.status === "cancelled" ? null : moneyCents(stay.cost_estimate);
  return estimate === null ? null : { cents: estimate, estimated: true };
}
export function filterHotelStays(rows: HotelStay[], filters: HotelFilters, today: string) {
  const search = filters.search.trim().toLocaleLowerCase();
  return rows.filter(row => row.currency === filters.currency
    && (filters.hotel === "all" || hotelKey(row) === filters.hotel)
    && (filters.city === "all" || row.city === filters.city)
    && (filters.breakfast === "all" || (row.breakfast_mode ?? "unknown") === filters.breakfast)
    && (!search || `${row.hotel_name ?? ""} ${row.city ?? ""}`.toLocaleLowerCase().includes(search))
    && (filters.status === "all"
      || (filters.status === "committed" && COMMITTED_HOTEL_STATUSES.has(row.status))
      || (filters.status === "future" && row.status === "confirmed" && row.check_in !== null && row.check_in > today)
      || row.status === filters.status));
}
export function summarizeStays(rows: HotelStay[], today: string) {
  let nights = 0, roomNights = 0, roomsKnown = 0, datesMissing = 0, costsMissing = 0, future = 0;
  let actual = 0n, estimated = 0n, direct = 0n, company = 0n, due = 0n, pending = 0n;
  let pricedRoomNights = 0, pricedRoomCost = 0n;
  let pricedStays = 0, estimatedStays = 0, pricedRoomBookings = 0;
  const patientIds = new Set<string>();
  for (const row of rows) {
    patientIds.add(row.patient_id);
    const duration = stayNights(row);
    const cost = stayCost(row);
    if (row.status !== "cancelled") {
      if (duration === null) datesMissing++;
      else {
        nights += duration;
        if (row.room_count !== null && Number.isInteger(row.room_count) && row.room_count > 0) {
          roomNights += duration * row.room_count;
          roomsKnown++;
          if (cost) { pricedRoomCost += cost.cents; pricedRoomNights += duration * row.room_count; pricedRoomBookings++; }
        }
      }
    }
    if (cost) {
      pricedStays++;
      if (cost.estimated) { estimated += cost.cents; estimatedStays++; }
      else actual += cost.cents;
    } else costsMissing++;
    if (row.status === "confirmed" && row.check_in && row.check_in > today) future++;
    direct += moneyCents(row.direct_paid) ?? 0n;
    company += moneyCents(row.company_paid) ?? 0n;
    due += moneyCents(row.provider_due) ?? 0n;
    pending += moneyCents(row.pending_cost) ?? 0n;
  }
  return {
    bookings: rows.length, patients: patientIds.size,
    nights, roomNights, roomsKnown, datesMissing, costsMissing, future, pricedStays, estimatedStays,
    actual, estimated, total: actual + estimated, direct, company, due, pending, pricedRoomBookings,
    breakfast: summarizeBreakfast(rows),
    averageRoomNight: pricedRoomNights ? (pricedRoomCost + BigInt(Math.floor(pricedRoomNights / 2))) / BigInt(pricedRoomNights) : null,
  };
}
export function summarizeBreakfast(rows: HotelStay[]) {
  const counts: Record<BreakfastMode, number> = { unknown: 0, included: 0, hotel_extra: 0, self: 0, none: 0 };
  let meals = 0, mealsKnown = 0, hotelCost = 0n, selfCost = 0n, hotelPriced = 0, selfPriced = 0, otherCurrency = 0;
  for (const row of rows) {
    if (row.status === "cancelled") continue;
    const mode = row.breakfast_mode ?? "unknown";
    counts[mode]++;
    if (row.breakfast_count != null) { meals += row.breakfast_count; mealsKnown++; }
    if (mode !== "hotel_extra" && mode !== "self") continue;
    const amount = moneyCents(row.breakfast_total ?? null);
    if (amount === null) continue;
    if (row.breakfast_currency !== row.currency) { otherCurrency++; continue; }
    if (mode === "hotel_extra") { hotelCost += amount; hotelPriced++; }
    else { selfCost += amount; selfPriced++; }
  }
  return { counts, meals, mealsKnown, hotelCost, selfCost, hotelPriced, selfPriced, otherCurrency };
}
export type HotelSummary = ReturnType<typeof summarizeStays>;
export function groupHotels(rows: HotelStay[], today: string, directory: HotelDirectoryItem[] = []) {
  const grouped = new Map<string, HotelStay[]>();
  const directoryById = new Map(directory.map(hotel => [hotel.id, hotel]));
  for (const row of rows) {
    const key = hotelKey(row);
    const bucket = grouped.get(key);
    if (bucket) bucket.push(row);
    else grouped.set(key, [row]);
  }
  return [...grouped].map(([key, stays]) => ({
    key, name: stays[0].hotel_name, city: stays[0].city, providerId: stays[0].provider_id,
    breakfastTerms: normalizeHotelBreakfastTerms(directoryById.get(key)?.breakfast_terms),
    stays, ...summarizeStays(stays, today),
  }));
}
export function emptyHotelGroup(hotel: HotelDirectoryItem, today: string) {
  return { key: hotel.id, name: hotel.name, city: hotel.city, providerId: hotel.id, breakfastTerms: normalizeHotelBreakfastTerms(hotel.breakfast_terms), stays: [] as HotelStay[], ...summarizeStays([], today) };
}
export function monthlyCosts(rows: HotelStay[], from: string, to: string) {
  const staysByMonth = new Map<string, HotelStay[]>();
  for (const row of rows) {
    if (!row.check_in || row.check_in.length < 7) continue;
    const monthKey = row.check_in.slice(0, 7);
    const bucket = staysByMonth.get(monthKey);
    if (bucket) bucket.push(row);
    else staysByMonth.set(monthKey, [row]);
  }
  const months: { month: string; actual: bigint; estimated: bigint; known: number; bookings: number }[] = [];
  const cursor = new Date(`${from.slice(0, 7)}-01T00:00:00Z`);
  const endMonth = to.slice(0, 7);
  while (Number.isFinite(cursor.getTime()) && cursor.toISOString().slice(0, 7) <= endMonth) {
    const month = cursor.toISOString().slice(0, 7);
    const stays = staysByMonth.get(month) ?? [];
    const summary = summarizeStays(stays, to);
    months.push({ month, actual: summary.actual, estimated: summary.estimated, known: summary.pricedStays, bookings: stays.length });
    cursor.setUTCMonth(cursor.getUTCMonth() + 1);
  }
  return months;
}
const MONTH_AXIS_NAMES = {
  ru: ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"],
  de: ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"],
} as const;

export function monthAxisLabel(month: string, lang: "de" | "ru") {
  const [year, monthNumber] = month.split("-");
  const name = MONTH_AXIS_NAMES[lang][Number(monthNumber) - 1];
  return name && year ? `${name} ${year}` : month;
}

export function trendAxisTickLabel(label: string, compact: boolean, singleYear: boolean) {
  return compact && singleYear ? label.replace(YEAR_SUFFIX_RE, "") : label;
}

export function rankingAxisTickLabel(name: string, compact: boolean) {
  const maxLength = compact ? 13 : 22;
  return name.length > maxLength ? `${name.slice(0, maxLength - 1)}…` : name;
}

export function csvAmount(value: bigint | string | null | undefined) {
  const cents = typeof value === "bigint" ? value : moneyCents(value ?? null);
  if (cents === null) return "";
  const negative = cents < 0n;
  const abs = negative ? -cents : cents;
  const whole = (abs / 100n).toString().replace(CSV_THOUSANDS_RE, ".");
  return `${negative ? "-" : ""}${whole},${String(abs % 100n).padStart(2, "0")}`;
}

export function csvDate(value: string | null | undefined) {
  const match = CSV_DATE_RE.exec(value ?? "");
  return match ? `${match[3]}.${match[2]}.${match[1]}` : value ?? "";
}

export function csvCell(value: string | number) {
  let text = String(value);
  if (CSV_FORMULA_RE.test(text)) text = `'${text}`;
  return `"${text.replace(/"/g, '""')}"`;
}
export function hotelsCsv(headers: string[], rows: (string | number)[][]) {
  return "\uFEFF" + [headers, ...rows].map(row => row.map(csvCell).join(";")).join("\r\n");
}

export function hotelRoomDirtyKey(stay: Pick<HotelStay, "source" | "id" | "room_count">) {
  return `rooms:${stay.source}:${stay.id}:${stay.room_count ?? ""}`;
}

export function hotelBreakfastVersionKey(
  stay: Pick<
    HotelStay,
    | "source"
    | "id"
    | "breakfast_mode"
    | "breakfast_count"
    | "breakfast_total"
    | "breakfast_currency"
    | "currency"
    | "breakfast_payer"
    | "breakfast_notes"
  >,
) {
  return [
    stay.source,
    stay.id,
    stay.breakfast_mode ?? "unknown",
    stay.breakfast_count ?? "",
    stay.breakfast_total ?? "",
    stay.breakfast_currency ?? stay.currency,
    stay.breakfast_payer ?? "unknown",
    stay.breakfast_notes ?? "",
  ].join("|");
}

export function hotelBreakfastDirtyKey(
  stay: Parameters<typeof hotelBreakfastVersionKey>[0],
) {
  return `breakfast:${hotelBreakfastVersionKey(stay)}`;
}

export function hasActiveHotelDirtyRows(
  dirtyRows: ReadonlySet<string>,
  providerId: string | null | undefined,
  stays: readonly HotelStay[],
) {
  if (dirtyRows.size === 0) return false;
  if (
    dirtyRows.has(`hotel-breakfast-terms:${providerId}`) ||
    dirtyRows.has(`documents:${providerId}`)
  ) {
    return true;
  }
  for (const stay of stays) {
    if (dirtyRows.has(hotelRoomDirtyKey(stay)) || dirtyRows.has(hotelBreakfastDirtyKey(stay))) {
      return true;
    }
  }
  return false;
}
