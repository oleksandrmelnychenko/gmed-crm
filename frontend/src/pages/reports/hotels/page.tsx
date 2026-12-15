import { Suspense, lazy, memo, useCallback, useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { ArrowUpRight, BedDouble, Building2, Check, CircleAlert, Coffee, Download, Info, LoaderCircle, Plus, RefreshCw, Search, SlidersHorizontal, WalletCards, X } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { PageHeader } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { type Lang, useLang } from "@/lib/i18n";
import { cachedNumberFormat } from "@/lib/intl-cache";
import { formatMoneyAmount } from "@/lib/money";
import { runWithFinally } from "../model/async-helpers";
import { triggerBlobDownload } from "../model/report-model";
import { hotelCopy, createHotelCopy } from "./copy";
import { breakfastCopy } from "./breakfast-copy";
import { BreakfastEditor } from "./breakfast-editor";
import { HotelDocuments } from "./hotel-documents";
import { HotelTable } from "./hotel-table";
import { HotelBreakfastTermsEditor } from "./hotel-breakfast-terms";
import {
  breakfastModes,
  csvAmount,
  csvDate,
  decimal,
  emptyHotelGroup,
  filterHotelStays,
  groupHotels,
  hasActiveHotelDirtyRows,
  hotelKey,
  hotelPermissions,
  hotelRoomDirtyKey,
  hotelsCsv,
  initialFilters,
  matchesStaySearch,
  monthAxisLabel,
  monthlyCosts,
  stayCost,
  stayNights,
  summarizeStays,
  type HotelDirectoryItem,
  type HotelFilters,
  type HotelStay,
  type HotelWorkspace,
} from "./model";

const LazyHotelCharts = lazy(() => import("./hotel-charts"));
const LazyCreateHotelSheet = lazy(() => import("./create-hotel-sheet"));

const ROOM_COUNT_INT_RE = /^\d+$/;
const COMPACT_CHART_QUERY = "(max-width: 639px)";
const panelClass = "min-w-0 rounded-xl border border-border/70 bg-card";
const statusOptions = ["committed", "completed", "in_service", "future", "confirmed", "booked", "planned", "cancelled", "all"] as const;

type HotelPeriod = { from: string; to: string };
type HotelGroup = ReturnType<typeof groupHotels>[number];

function subscribeCompactChartViewport(onChange: () => void) {
  const query = typeof window === "undefined" ? undefined : window.matchMedia?.(COMPACT_CHART_QUERY);
  query?.addEventListener?.("change", onChange);
  return () => query?.removeEventListener?.("change", onChange);
}

function getCompactChartViewportSnapshot() {
  return typeof window !== "undefined" && Boolean(window.matchMedia?.(COMPACT_CHART_QUERY).matches);
}

function berlinToday() {
  return appDateKey();
}

function defaultPeriod(): HotelPeriod {
  const year = berlinToday().slice(0, 4);
  return { from: `${year}-01-01`, to: `${year}-12-31` };
}

function dateLabel(value: string | null) {
  return value ? formatAppDate(value) || value : "—";
}

function RoomEditor({
  stay,
  lang,
  editable,
  onSaved,
  onDirty,
}: {
  stay: HotelStay;
  lang: Lang;
  editable: boolean;
  onSaved: () => void;
  onDirty: (id: string, dirty: boolean) => void;
}) {
  const labels = hotelCopy[lang];
  const baseline = stay.room_count?.toString() ?? "";
  const [rooms, setRooms] = useState(() => baseline);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const changed = rooms !== baseline;
  const dirtyKey = hotelRoomDirtyKey(stay);

  async function save() {
    if (busy || !changed) return;
    if (rooms && (!ROOM_COUNT_INT_RE.test(rooms) || Number(rooms) < 1 || Number(rooms) > 1000)) {
      setError(labels.invalidRooms);
      return;
    }
    setBusy(true);
    setError("");
    onDirty(dirtyKey, true);
    let savedOk = false;
    const nextRoomCount = rooms ? Number(rooms) : null;
    await runWithFinally(
      async () => {
        try {
          await apiFetch(`/stats/reports/hotels/${stay.source}/${stay.id}/rooms`, {
            method: "PUT",
            body: JSON.stringify({ room_count: nextRoomCount }),
          });
          savedOk = true;
          clearApiCache("/stats/reports/hotels");
          onDirty(dirtyKey, false);
          onSaved();
        } catch {
          setError(labels.saveError);
        }
      },
      () => {
        setBusy(false);
        if (!savedOk) {
          onDirty(dirtyKey, changed);
        }
      },
    );
  }

  return (
    <div className="max-w-44 space-y-1">
      <div className="flex items-center gap-1.5">
        <Input
          aria-label={[labels.rooms, stay.booking_reference || stay.patient_name].filter(Boolean).join(" · ")}
          title={rooms ? labels.rooms : labels.clear}
          type="number"
          min={1}
          max={1000}
          step={1}
          placeholder="—"
          value={rooms}
          disabled={!editable || busy}
          onChange={(event) => {
            const nextValue = event.target.value;
            setRooms(nextValue);
            setError("");
            onDirty(dirtyKey, nextValue !== baseline || busy);
          }}
          className="h-8 w-20 font-mono text-base lg:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base"
        />
        {editable && changed ? (
          <Button
            size="icon-sm"
            className="shrink-0 pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            aria-label={labels.save}
            title={labels.save}
            disabled={busy}
            onClick={() => void save()}
          >
            <Check className="size-4" />
          </Button>
        ) : null}
      </div>
      {error ? (
        <p role="alert" className="text-xs text-red-600">
          {error}
        </p>
      ) : null}
    </div>
  );
}

const HotelFiltersBar = memo(function HotelFiltersBar({
  lang,
  period,
  filters,
  hotels,
  cities,
  currencies,
  onApplyPeriod,
  onChangeFilter,
  onResetFilters,
}: {
  lang: Lang;
  period: HotelPeriod;
  filters: HotelFilters;
  hotels: readonly (readonly [string, string])[];
  cities: readonly string[];
  currencies: readonly string[];
  onApplyPeriod: (draft: HotelPeriod) => void;
  onChangeFilter: <K extends keyof HotelFilters>(key: K, value: HotelFilters[K]) => void;
  onResetFilters: () => void;
}) {
  const labels = hotelCopy[lang];
  const breakfastLabels = breakfastCopy[lang];
  const [draftPeriod, setDraftPeriod] = useState<HotelPeriod>(() => period);

  return (
    <section
      aria-labelledby="hotel-filter-heading"
      data-testid="hotel-filters"
      className={`${panelClass} flex flex-wrap items-end gap-x-2 gap-y-2 px-3 py-2`}
    >
      <h2 id="hotel-filter-heading" className="flex shrink-0 basis-full items-center self-center lg:basis-auto">
        <SectionHeading icon={SlidersHorizontal}>{labels.filters}</SectionHeading>
      </h2>
      <label className="min-w-36 flex-1 basis-36 space-y-1 text-xs text-muted-foreground">
        {labels.from}
        <Input
          aria-label={labels.from}
          type="date"
          data-readonly="exempt"
          className="pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={draftPeriod.from}
          onChange={(event) => setDraftPeriod((current) => ({ ...current, from: event.target.value }))}
        />
      </label>
      <label className="min-w-36 flex-1 basis-36 space-y-1 text-xs text-muted-foreground">
        {labels.to}
        <Input
          aria-label={labels.to}
          type="date"
          data-readonly="exempt"
          className="pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={draftPeriod.to}
          onChange={(event) => setDraftPeriod((current) => ({ ...current, to: event.target.value }))}
        />
      </label>
      <Button
        size="icon-sm"
        className="shrink-0 max-sm:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        title={labels.apply}
        aria-label={labels.apply}
        onClick={() => onApplyPeriod(draftPeriod)}
      >
        <Check className="size-4" />
      </Button>
      <div className="min-w-40 flex-1 basis-40 space-y-1">
        <p className="text-xs text-muted-foreground">{labels.hotel}</p>
        <NativeComboboxSelect
          aria-label={labels.hotel}
          data-readonly="exempt"
          className="h-11 w-full min-w-0 text-base sm:h-8 sm:text-sm pointer-coarse:h-11 pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={filters.hotel}
          onChange={(event) => onChangeFilter("hotel", event.target.value)}
        >
          <option value="all">{labels.allHotels}</option>
          {hotels.map(([key, name]) => (
            <option key={key} value={key}>
              {name}
            </option>
          ))}
        </NativeComboboxSelect>
      </div>
      <div className="min-w-28 flex-1 basis-28 space-y-1">
        <p className="text-xs text-muted-foreground">{labels.city}</p>
        <NativeComboboxSelect
          aria-label={labels.city}
          data-readonly="exempt"
          className="h-11 w-full min-w-0 text-base sm:h-8 sm:text-sm pointer-coarse:h-11 pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={filters.city}
          onChange={(event) => onChangeFilter("city", event.target.value)}
        >
          <option value="all">{labels.allCities}</option>
          {cities.map((city) => (
            <option key={city}>{city}</option>
          ))}
        </NativeComboboxSelect>
      </div>
      <div className="w-24 shrink-0 space-y-1 sm:w-20">
        <p className="text-xs text-muted-foreground">{labels.currency}</p>
        <NativeComboboxSelect
          aria-label={labels.currency}
          data-readonly="exempt"
          className="h-11 w-full min-w-0 text-base sm:h-8 sm:text-sm pointer-coarse:h-11 pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={filters.currency}
          onChange={(event) => onChangeFilter("currency", event.target.value)}
        >
          {currencies.map((currency) => (
            <option key={currency}>{currency}</option>
          ))}
        </NativeComboboxSelect>
      </div>
      <div className="min-w-40 flex-[1.25_1_10rem] space-y-1">
        <p className="text-xs text-muted-foreground">{labels.status}</p>
        <NativeComboboxSelect
          aria-label={labels.status}
          data-readonly="exempt"
          className="h-11 w-full min-w-0 text-base sm:h-8 sm:text-sm pointer-coarse:h-11 pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={filters.status}
          onChange={(event) => onChangeFilter("status", event.target.value)}
        >
          {statusOptions.map((status) => (
            <option key={status} value={status}>
              {labels[status]}
            </option>
          ))}
        </NativeComboboxSelect>
      </div>
      <div className="min-w-40 flex-[1.25_1_10rem] space-y-1">
        <p className="text-xs text-muted-foreground">{breakfastLabels.title}</p>
        <NativeComboboxSelect
          aria-label={breakfastLabels.title}
          data-readonly="exempt"
          className="h-11 w-full min-w-0 text-base sm:h-8 sm:text-sm pointer-coarse:h-11 pointer-coarse:min-h-11 pointer-coarse:text-base"
          value={filters.breakfast}
          onChange={(event) => onChangeFilter("breakfast", event.target.value)}
        >
          <option value="all">{breakfastLabels.all}</option>
          {breakfastModes.map((mode) => (
            <option key={mode} value={mode}>
              {breakfastLabels[mode]}
            </option>
          ))}
        </NativeComboboxSelect>
      </div>
      <div className="relative min-w-40 flex-[1.5_1_10rem]">
        <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
        <Input
          className="h-11 pl-8 text-base sm:h-8 lg:text-sm pointer-coarse:h-11 pointer-coarse:min-h-11 pointer-coarse:text-base"
          aria-label={labels.search}
          data-readonly="exempt"
          placeholder={labels.search}
          value={filters.search}
          onChange={(event) => onChangeFilter("search", event.target.value)}
        />
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        className="shrink-0 max-sm:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        title={labels.reset}
        aria-label={labels.reset}
        onClick={onResetFilters}
      >
        <X className="size-4" />
      </Button>
    </section>
  );
});

function HotelDetailDialog({
  selectedHotel,
  selectedDirectoryCountry,
  period,
  currency,
  lang,
  role,
  editable,
  loading,
  error,
  onClose,
  onRefresh,
}: {
  selectedHotel: HotelGroup;
  selectedDirectoryCountry: string | null | undefined;
  period: HotelPeriod;
  currency: string;
  lang: Lang;
  role: string;
  editable: boolean;
  loading: boolean;
  error: string;
  onClose: () => void;
  onRefresh: () => void;
}) {
  const labels = hotelCopy[lang];
  const breakfastLabels = breakfastCopy[lang];
  const [staySearch, setStaySearch] = useState("");
  const [dirtyRows, setDirtyRows] = useState<Set<string>>(() => new Set());

  const onRoomDirty = useCallback((id: string, dirty: boolean) => {
    setDirtyRows((current) => {
      if (current.has(id) === dirty) return current;
      const next = new Set(current);
      if (dirty) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);

  const stayEntries = useMemo(
    () =>
      selectedHotel.stays.map((stay) => ({
        stay,
        cost: stayCost(stay),
        matched: matchesStaySearch(stay, staySearch),
      })),
    [selectedHotel.stays, staySearch],
  );
  const detailStays = useMemo(
    () => stayEntries.filter((entry) => entry.matched).map((entry) => entry.stay),
    [stayEntries],
  );

  const hasDirtyRows = useMemo(
    () => hasActiveHotelDirtyRows(dirtyRows, selectedHotel.providerId, selectedHotel.stays),
    [dirtyRows, selectedHotel.providerId, selectedHotel.stays],
  );

  const money = (cents: bigint) => formatMoneyAmount(decimal(cents), currency);

  const stayHeaders = [
    { key: "patient", label: labels.patient, alignRight: false },
    { key: "checkIn", label: labels.checkIn, alignRight: false },
    { key: "checkOut", label: labels.checkOut, alignRight: false },
    { key: "rooms", label: labels.rooms, alignRight: false },
    { key: "volume", label: labels.volume, alignRight: true },
    { key: "status", label: labels.status, alignRight: false },
    { key: "breakfast", label: breakfastLabels.title, alignRight: false },
    { key: "actions", label: "", alignRight: false },
  ] as const;

  function exportStays() {
    const headers = [
      labels.hotel,
      labels.patient,
      labels.reference,
      labels.checkIn,
      labels.checkOut,
      labels.nights,
      labels.rooms,
      labels.status,
      labels.currency,
      labels.volume,
      labels.actual,
      labels.estimated,
      breakfastLabels.title,
      breakfastLabels.count,
      breakfastLabels.amount,
      labels.currency,
      breakfastLabels.payer,
      breakfastLabels.notes,
    ];
    const contents = hotelsCsv(
      headers,
      detailStays.map((stay) => {
        const cost = stayCost(stay);
        return [
          stay.hotel_name ?? "",
          [stay.patient_name, stay.patient_number].filter(Boolean).join(" · "),
          stay.booking_reference ?? "",
          csvDate(stay.check_in),
          csvDate(stay.check_out),
          stayNights(stay) ?? "",
          stay.room_count ?? "",
          labels[stay.status as keyof typeof labels] || stay.status,
          stay.currency,
          cost ? csvAmount(cost.cents) : "",
          csvAmount(stay.actual_cost),
          csvAmount(stay.cost_estimate),
          breakfastLabels[stay.breakfast_mode],
          stay.breakfast_count ?? "",
          csvAmount(stay.breakfast_total),
          stay.breakfast_currency ?? "",
          breakfastLabels[stay.breakfast_payer],
          stay.breakfast_notes ?? "",
        ];
      }),
    );
    triggerBlobDownload(
      new Blob([contents], { type: "text/csv;charset=utf-8" }),
      `hotel-stays-${period.from}-${period.to}.csv`,
    );
  }

  return (
    <Dialog
      open
      dirty={hasDirtyRows}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        data-testid="hotel-detail-dialog"
        className="left-1/2 right-auto top-1/2 bottom-auto flex max-h-[calc(var(--vvh,100dvh)-16px)] w-[calc(100vw-16px)] -translate-x-1/2 -translate-y-1/2 flex-col gap-0 overflow-hidden rounded-xl border-border/70 bg-card p-0 pb-0 shadow-2xl sm:max-h-[calc(var(--vvh,100dvh)-2rem)] sm:w-[calc(100vw-2rem)] sm:max-w-[1480px] sm:pb-0"
      >
        <DialogHeader className="shrink-0 gap-1.5 border-b border-border/70 bg-card px-3 py-2.5 pr-14">
          <DialogTitle className="flex items-center gap-2">
            <SectionHeading icon={Building2}>{selectedHotel.name || labels.noHotel}</SectionHeading>
          </DialogTitle>
          <DialogDescription>
            {labels.details} · {dateLabel(period.from)} — {dateLabel(period.to)}
          </DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted/10 p-3">
          <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-sm">
            <span className="font-medium">{selectedHotel.city || selectedDirectoryCountry || "—"}</span>
            <span className="text-muted-foreground">
              {labels.patients}: {selectedHotel.patients}
            </span>
            <span className="text-muted-foreground">
              {labels.bookings}: {selectedHotel.bookings}
            </span>
            <span className="text-muted-foreground">
              {labels.nights}: {selectedHotel.nights}
            </span>
          </div>
          <div className="grid items-start gap-3 lg:grid-cols-2">
            <HotelBreakfastTermsEditor
              key={`terms:${selectedHotel.key}`}
              providerId={selectedHotel.providerId}
              role={role}
              lang={lang}
              onDirty={onRoomDirty}
              onSaved={onRefresh}
            />
            <HotelDocuments
              key={selectedHotel.key}
              providerId={selectedHotel.providerId}
              role={role}
              lang={lang}
              onDirty={onRoomDirty}
            />
          </div>
          <section className={`${panelClass} overflow-hidden`}>
            <header className="flex flex-wrap items-center gap-3 border-b border-border/70 bg-card px-3 py-2">
              <h3 className="flex items-center gap-2 text-sm font-semibold">
                <SectionHeading icon={BedDouble}>{labels.details}</SectionHeading>
                <span className="rounded-full border border-border/70 bg-card px-2 py-0.5 font-mono text-xs font-normal text-muted-foreground">
                  {selectedHotel.stays.length}
                </span>
              </h3>
              <div className="flex flex-wrap items-center gap-3 sm:ml-auto">
                {selectedHotel.providerId ? (
                  <StaffLink
                    className="inline-flex items-center gap-1 text-xs text-primary hover:underline"
                    to={`/providers/${selectedHotel.providerId}`}
                  >
                    {labels.hotelProfile}
                    <ArrowUpRight className="size-3.5" />
                  </StaffLink>
                ) : null}
                <Button size="sm" className="pointer-coarse:min-h-11" disabled={!detailStays.length} onClick={exportStays}>
                  <Download className="size-3.5" />
                  {labels.exportStays}
                </Button>
              </div>
            </header>
            <div className="flex flex-wrap items-center gap-3 border-b border-border/70 px-3 py-2">
              <div className="relative min-w-0 flex-1 basis-60">
                <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
                <Input
                  data-readonly="exempt"
                  aria-label={labels.staySearch}
                  placeholder={labels.staySearch}
                  className="pl-9 text-base lg:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base"
                  value={staySearch}
                  onChange={(event) => setStaySearch(event.target.value)}
                />
              </div>
              <span className="text-xs text-muted-foreground">
                {labels.shown}: {detailStays.length}/{selectedHotel.stays.length}
              </span>
            </div>
            <div className="overflow-x-auto">
              <table data-testid="hotel-stays-table" className="block w-full text-sm md:table md:min-w-[1060px]">
                <thead className="hidden bg-muted/20 md:table-header-group">
                  <tr>
                    {stayHeaders.map((header) => (
                      <th
                        key={header.key}
                        className={`px-3 py-2.5 text-left text-xs font-medium text-muted-foreground ${header.alignRight ? "text-right" : ""}`}
                      >
                        {header.label}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="block md:table-row-group">
                  {stayEntries.map(({ stay, cost, matched }) => (
                    <tr
                      key={`${stay.source}:${stay.id}`}
                      hidden={!matched}
                      className={`${matched ? "grid md:table-row" : "hidden"} grid-cols-2 gap-x-3 border-t border-border/60 px-3 py-2 align-middle odd:bg-muted/10 hover:bg-muted/25 md:px-0 md:py-0`}
                    >
                      <td className="col-span-2 block py-2 md:table-cell md:max-w-52 md:px-3 md:py-2.5">
                        <StaffLink to={`/patients/${stay.patient_id}`} className="font-medium text-primary hover:underline">
                          {stay.patient_name || stay.patient_number || labels.patient}
                        </StaffLink>
                        <p className="mt-0.5 font-mono text-xs text-muted-foreground">{stay.patient_number}</p>
                        {stay.booking_reference ? (
                          <p className="break-all text-xs text-muted-foreground">
                            {labels.reference}: {stay.booking_reference}
                          </p>
                        ) : null}
                      </td>
                      <td className="block py-2 md:table-cell md:whitespace-nowrap md:px-3 md:py-2.5">
                        <span className="block text-xs text-muted-foreground md:hidden">{labels.checkIn}</span>
                        {dateLabel(stay.check_in)}
                      </td>
                      <td className="block py-2 md:table-cell md:whitespace-nowrap md:px-3 md:py-2.5">
                        <span className="block text-xs text-muted-foreground md:hidden">{labels.checkOut}</span>
                        {dateLabel(stay.check_out)}
                        <p className="mt-0.5 text-xs text-muted-foreground">
                          {labels.nights}: {stayNights(stay) ?? "—"}
                        </p>
                      </td>
                      <td className="block py-2 md:table-cell md:px-3 md:py-2.5">
                        <span className="mb-1 block text-xs text-muted-foreground md:hidden">{labels.rooms}</span>
                        <RoomEditor
                          key={hotelRoomDirtyKey(stay)}
                          stay={stay}
                          lang={lang}
                          editable={editable}
                          onDirty={onRoomDirty}
                          onSaved={onRefresh}
                        />
                      </td>
                      <td className="block py-2 md:table-cell md:whitespace-nowrap md:px-3 md:py-2.5 md:text-right">
                        <span className="block text-xs text-muted-foreground md:hidden">{labels.volume}</span>
                        <span className="font-mono font-medium">{cost ? money(cost.cents) : "—"}</span>
                        {cost?.estimated ? (
                          <p className="mt-1">
                            <span className="inline-flex rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 text-xs text-amber-800">
                              {labels.estimated}
                            </span>
                          </p>
                        ) : null}
                      </td>
                      <td className="block py-2 text-xs md:table-cell md:px-3 md:py-2.5">
                        <span className="mb-1 block text-xs text-muted-foreground md:hidden">{labels.status}</span>
                        <Badge
                          variant="outline"
                          className={
                            stay.status === "cancelled"
                              ? "border-rose-200 bg-rose-50 text-rose-700"
                              : stay.status === "completed" || stay.status === "confirmed"
                                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                                : "border-sky-200 bg-sky-50 text-sky-700"
                          }
                        >
                          {labels[stay.status as keyof typeof labels] || stay.status}
                        </Badge>
                      </td>
                      <td className="col-span-2 block min-w-0 py-2 md:table-cell md:max-w-72 md:px-3 md:py-2.5">
                        <span className="mb-1 block text-xs text-muted-foreground md:hidden">{breakfastLabels.title}</span>
                        <BreakfastEditor
                          stay={stay}
                          lang={lang}
                          editable={editable}
                          onDirty={onRoomDirty}
                          onSaved={onRefresh}
                        />
                      </td>
                      <td className="block py-2 md:table-cell md:px-3 md:py-2.5">
                        {stay.task_id ? (
                          <StaffLink
                            className="inline-flex items-center gap-1 text-xs text-primary hover:underline"
                            to={"/task-manager?task=" + stay.task_id}
                          >
                            {labels.task}
                            <ArrowUpRight className="size-3" />
                          </StaffLink>
                        ) : null}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {!detailStays.length ? (
              <p className="py-3 text-center text-sm text-muted-foreground">{labels.noStays}</p>
            ) : null}
          </section>
        </div>
        <footer className="shrink-0 space-y-3 border-t border-border/70 bg-muted/20 px-5 pt-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
          {error ? (
            <div
              role="alert"
              className="flex flex-wrap items-center gap-3 rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs text-destructive"
            >
              {error}
              <Button size="sm" variant="outline" className="pointer-coarse:min-h-11" disabled={loading} onClick={onRefresh}>
                {labels.refresh}
              </Button>
            </div>
          ) : null}
          <div className="flex justify-end">
            <DialogClose render={<Button variant="outline" className="pointer-coarse:min-h-11" />}>
              <X className="size-4" />
              {labels.close}
            </DialogClose>
          </div>
        </footer>
      </DialogContent>
    </Dialog>
  );
}

function HotelStatisticsPageContent() {
  const { lang } = useLang();
  const { user } = useAuth();
  const compactChart = useSyncExternalStore(
    subscribeCompactChartViewport,
    getCompactChartViewportSnapshot,
    () => false,
  );
  const labels = hotelCopy[lang];
  const breakfastLabels = breakfastCopy[lang];
  const [period, setPeriod] = useState<HotelPeriod>(defaultPeriod);
  const [filters, setFilters] = useState<HotelFilters>(initialFilters);
  const [version, setVersion] = useState(0);
  const [creating, setCreating] = useState(false);
  const [invalidDatesError, setInvalidDatesError] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [selectedStayKeys, setSelectedStayKeys] = useState<string[]>([]);

  const { canViewPage: allowed, canEdit: editable, canCreate } = hotelPermissions(user);
  const today = berlinToday();
  const fetchKey = allowed ? `${period.from}:${period.to}:${version}` : "";

  const [workspaceState, setWorkspaceState] = useState<{
    key: string;
    workspace: HotelWorkspace | null;
    failed: boolean;
  }>({ key: "", workspace: null, failed: false });
  const [directoryState, setDirectoryState] = useState<{
    key: string;
    items: HotelDirectoryItem[];
    failed: boolean;
  }>({ key: "", items: [], failed: false });

  const loading = Boolean(fetchKey) && workspaceState.key !== fetchKey;
  const workspace = workspaceState.workspace;
  const directory = directoryState.items;
  const directoryError = directoryState.key === fetchKey && directoryState.failed;
  const loadFailed = workspaceState.key === fetchKey && workspaceState.failed;
  const error = invalidDatesError ? labels.invalidDates : loadFailed ? labels.loadError : "";

  useEffect(() => {
    if (!allowed || !fetchKey) return;
    const controller = new AbortController();
    void apiFetch<HotelDirectoryItem[]>("/stats/reports/hotels/directory", {
      forceFresh: true,
      signal: controller.signal,
    })
      .then((data) => {
        if (!controller.signal.aborted) {
          setDirectoryState({ key: fetchKey, items: data, failed: false });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setDirectoryState((current) => ({ key: fetchKey, items: current.items, failed: true }));
        }
      });
    void apiFetch<HotelWorkspace>(`/stats/reports/hotels?from=${period.from}&to=${period.to}`, {
      forceFresh: true,
      signal: controller.signal,
    })
      .then((data) => {
        if (!controller.signal.aborted) {
          setWorkspaceState({ key: fetchKey, workspace: data, failed: false });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setWorkspaceState((current) => ({
            key: fetchKey,
            workspace: current.workspace,
            failed: true,
          }));
        }
      });
    return () => {
      controller.abort();
    };
  }, [allowed, fetchKey, period.from, period.to]);

  const scoped = useMemo(
    () => filterHotelStays(workspace?.rows ?? [], filters, today),
    [workspace, filters, today],
  );
  const { rows, undated, eligible, missingRooms } = useMemo(() => {
    const inPeriod: HotelStay[] = [];
    let undatedCount = 0;
    let eligibleCount = 0;
    let missingRoomsCount = 0;
    for (const row of scoped) {
      if (!row.check_in) {
        undatedCount += 1;
        continue;
      }
      if (row.check_in >= period.from && row.check_in <= period.to) {
        inPeriod.push(row);
        if (row.status !== "cancelled") {
          eligibleCount += 1;
          if (row.room_count === null) missingRoomsCount += 1;
        }
      }
    }
    return {
      rows: inPeriod,
      undated: undatedCount,
      eligible: eligibleCount,
      missingRooms: missingRoomsCount,
    };
  }, [period.from, period.to, scoped]);

  const summary = useMemo(() => summarizeStays(rows, today), [rows, today]);
  const reportGroups = useMemo(() => groupHotels(rows, today, directory), [directory, rows, today]);
  const groups = useMemo(() => {
    const reportGroupKeys = new Set(reportGroups.map((group) => group.key));
    const searchNeedle = filters.search.trim().toLocaleLowerCase();
    const statusAllowsUnbooked = filters.status === "all" || filters.status === "committed";
    const unbookedHotels =
      filters.breakfast === "all" && statusAllowsUnbooked
        ? directory.filter(
            (hotel) =>
              !reportGroupKeys.has(hotel.id) &&
              (filters.hotel === "all" || filters.hotel === hotel.id) &&
              (filters.city === "all" || filters.city === hotel.city) &&
              (!searchNeedle || `${hotel.name} ${hotel.city ?? ""}`.toLocaleLowerCase().includes(searchNeedle)),
          )
        : [];
    return [...reportGroups, ...unbookedHotels.map((hotel) => emptyHotelGroup(hotel, today))];
  }, [directory, filters.breakfast, filters.city, filters.hotel, filters.search, filters.status, reportGroups, today]);

  const selectedDirectoryHotel = useMemo(
    () => (selected ? directory.find((hotel) => hotel.id === selected) : undefined),
    [directory, selected],
  );
  const selectedHotel = useMemo(() => {
    if (!selected) return undefined;
    const selectedStayKeySet = new Set(selectedStayKeys);
    const matchingRows = (workspace?.rows ?? []).filter((row) =>
      selectedStayKeySet.has(`${row.source}:${row.id}`),
    );
    return (
      groupHotels(matchingRows, today, directory).find((group) => group.key === selected) ??
      (selectedDirectoryHotel ? emptyHotelGroup(selectedDirectoryHotel, today) : undefined)
    );
  }, [directory, selected, selectedDirectoryHotel, selectedStayKeys, today, workspace?.rows]);

  const openHotel = useCallback(
    (key: string) => {
      setSelectedStayKeys(
        groups.find((group) => group.key === key)?.stays.map((row) => `${row.source}:${row.id}`) ?? [],
      );
      setSelected(key);
    },
    [groups],
  );

  const hotels = useMemo(
    () =>
      [
        ...new Map([
          ...directory.map((hotel) => [hotel.id, hotel.name] as const),
          ...(workspace?.rows ?? []).map((row) => [hotelKey(row), row.hotel_name || labels.noHotel] as const),
        ]).entries(),
      ].sort((a, b) => a[1].localeCompare(b[1])),
    [directory, labels.noHotel, workspace?.rows],
  );
  const cities = useMemo(
    () =>
      [
        ...new Set([
          ...directory.flatMap((hotel) => (hotel.city ? [hotel.city] : [])),
          ...(workspace?.rows ?? []).flatMap((row) => (row.city ? [row.city] : [])),
        ]),
      ].sort(),
    [directory, workspace?.rows],
  );
  const currencies = useMemo(
    () => [...new Set([filters.currency, ...(workspace?.rows ?? []).map((row) => row.currency)])].sort(),
    [filters.currency, workspace?.rows],
  );

  const money = (cents: bigint) => formatMoneyAmount(decimal(cents), filters.currency);
  const roomNightsFormatted = summary.roomsKnown
    ? cachedNumberFormat(lang === "ru" ? "ru-RU" : "de-DE").format(summary.roomNights)
    : "—";

  const monthly = useMemo(
    () =>
      monthlyCosts(rows, period.from, period.to).map((row) => ({
        ...row,
        label: monthAxisLabel(row.month, lang === "ru" ? "ru" : "de"),
        actual: row.bookings && !row.known ? null : Number(row.actual) / 100,
        estimated: row.bookings && !row.known ? null : Number(row.estimated) / 100,
      })),
    [lang, period.from, period.to, rows],
  );
  const singleYearPeriod = period.from.slice(0, 4) === period.to.slice(0, 4);
  const ranking = useMemo(
    () =>
      [...groups]
        .sort((a, b) => b.nights - a.nights)
        .slice(0, 6)
        .map((group) => ({ key: group.key, name: group.name || labels.noHotel, nights: group.nights })),
    [groups, labels.noHotel],
  );
  const chartLabels = useMemo(
    () => ({
      trend: labels.trend,
      actual: labels.actual,
      estimated: labels.estimated,
      noMoney: labels.noMoney,
      ranking: labels.ranking,
      nights: labels.nights,
    }),
    [labels.actual, labels.estimated, labels.nights, labels.noMoney, labels.ranking, labels.trend],
  );
  const tableResetKey = useMemo(() => JSON.stringify([period, filters]), [filters, period]);

  const changeFilter = useCallback(<K extends keyof HotelFilters>(key: K, value: HotelFilters[K]) => {
    setFilters((current) => ({ ...current, [key]: value }));
  }, []);
  const resetFilters = useCallback(() => setFilters(initialFilters), []);
  const applyPeriod = useCallback((draft: HotelPeriod) => {
    const from = Date.parse(`${draft.from}T00:00:00Z`);
    const to = Date.parse(`${draft.to}T00:00:00Z`);
    if (!Number.isFinite(from) || !Number.isFinite(to) || to < from || to - from > 1096 * 86400000) {
      setInvalidDatesError(true);
      return;
    }
    setInvalidDatesError(false);
    setPeriod({ from: draft.from, to: draft.to });
    setVersion((value) => value + 1);
    setSelected(null);
  }, []);
  const handleRefresh = useCallback(() => {
    setInvalidDatesError(false);
    setVersion((value) => value + 1);
  }, []);
  const handleCloseDetail = useCallback(() => setSelected(null), []);
  const handleHotelCreated = useCallback((hotel: HotelDirectoryItem) => {
    setDirectoryState((current) => ({
      ...current,
      items: [...current.items.filter((item) => item.id !== hotel.id), hotel],
    }));
    setCreating(false);
    setFilters(initialFilters);
    setSelectedStayKeys([]);
    setSelected(hotel.id);
  }, []);

  if (!allowed) return <p className="p-6 text-muted-foreground">{labels.readOnly}</p>;

  return (
    <div className="space-y-4 pb-4" data-testid="hotel-statistics">
      <PageHeader
        title={labels.title}
        actions={
          canCreate ? (
            <Button size="sm" className="pointer-coarse:min-h-11" onClick={() => setCreating(true)}>
              <Plus className="size-4" />
              {createHotelCopy[lang].add}
            </Button>
          ) : undefined
        }
      />
      <HotelFiltersBar
        lang={lang}
        period={period}
        filters={filters}
        hotels={hotels}
        cities={cities}
        currencies={currencies}
        onApplyPeriod={applyPeriod}
        onChangeFilter={changeFilter}
        onResetFilters={resetFilters}
      />
      {error || directoryError ? (
        <div
          role="alert"
          className="flex flex-wrap items-center gap-3 rounded-xl border border-destructive/20 bg-destructive/5 px-4 py-3 text-sm text-destructive"
        >
          <CircleAlert className="size-5 shrink-0" />
          <div className="min-w-0 flex-1">
            {error ? <p>{error}</p> : null}
            {directoryError ? <p>{createHotelCopy[lang].directoryError}</p> : null}
          </div>
          {!invalidDatesError ? (
            <Button variant="outline" size="sm" className="pointer-coarse:min-h-11" disabled={loading} onClick={handleRefresh}>
              <RefreshCw className="size-4" />
              {labels.retry}
            </Button>
          ) : null}
        </div>
      ) : null}
      {loading ? (
        <div
          role="status"
          className={`${panelClass} flex min-h-40 items-center justify-center gap-2.5 p-5 text-sm text-muted-foreground`}
        >
          <LoaderCircle className="size-5 animate-spin text-primary" />
          {labels.loading}
        </div>
      ) : workspace && !error ? (
        <>
          {undated > 0 ? (
            <p className="rounded-lg bg-amber-50 px-4 py-3 text-sm text-amber-900">
              {labels.noDate}: {undated}
            </p>
          ) : null}
          {!rows.length ? (
            <div className={`${panelClass} flex min-h-40 flex-col items-center justify-center gap-2 p-3 text-center text-muted-foreground`}>
              <Building2 className="size-6 text-foreground" />
              <p>{groups.length ? createHotelCopy[lang].noPeriodStays : labels.noData}</p>
            </div>
          ) : null}
          {rows.length ? (
            <>
              <div className={`${panelClass} grid gap-x-4 gap-y-2 p-3 sm:grid-cols-2 xl:grid-cols-4`} data-testid="hotel-kpis">
                <Metric
                  label={labels.patients}
                  value={String(summary.patients)}
                  detail={`${labels.bookings}: ${summary.bookings} · ${labels.future}: ${summary.future}`}
                />
                <Metric
                  label={labels.roomNights}
                  value={roomNightsFormatted}
                  title={labels.roomDefinition}
                  detail={`${labels.known}: ${summary.roomsKnown} ${labels.outOf} ${eligible} · ${labels.nights}: ${summary.nights}`}
                />
                <Metric
                  label={labels.volume}
                  value={summary.pricedStays ? money(summary.total) : "—"}
                  title={labels.costDefinition}
                  detail={`${labels.estimated}: ${money(summary.estimated)} · ${labels.known}: ${summary.pricedStays}/${summary.bookings}`}
                />
                <Metric
                  label={labels.average}
                  value={summary.averageRoomNight === null ? "—" : money(summary.averageRoomNight)}
                  title={labels.averageDefinition}
                  detail={`${labels.known}: ${summary.pricedRoomBookings} ${labels.outOf} ${eligible}`}
                />
              </div>
              {summary.costsMissing || summary.roomsKnown < eligible || summary.datesMissing ? (
                <div className="flex flex-wrap gap-x-5 gap-y-1 rounded-lg border border-orange-200 bg-orange-50/70 px-4 py-3 text-xs text-orange-900">
                  <span className="inline-flex items-center gap-1.5 font-medium">
                    <Info className="size-3.5" />
                    {labels.missing}
                  </span>
                  <span>
                    {labels.missingRooms}: {missingRooms}
                  </span>
                  <span>
                    {labels.missingCost}: {summary.costsMissing}
                  </span>
                  <span>
                    {labels.missingDates}: {summary.datesMissing}
                  </span>
                </div>
              ) : null}
              <Suspense
                fallback={
                  <div className="grid gap-3 xl:grid-cols-[1.3fr_1fr]">
                    <div className={`${panelClass} h-80 p-3`} />
                    <div className={`${panelClass} h-80 p-3`} />
                  </div>
                }
              >
                <LazyHotelCharts
                  panelClass={panelClass}
                  lang={lang}
                  currency={filters.currency}
                  compactChart={compactChart}
                  singleYearPeriod={singleYearPeriod}
                  hasPricedStays={Boolean(summary.pricedStays)}
                  monthly={monthly}
                  ranking={ranking}
                  labels={chartLabels}
                />
              </Suspense>
              <section className={`${panelClass} p-3`}>
                <h2 className="flex items-center gap-2.5 text-sm font-semibold">
                  <SectionHeading icon={WalletCards}>{labels.payments}</SectionHeading>
                </h2>
                <div className="mt-3 grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
                  {(
                    [
                      [labels.direct, summary.direct],
                      [labels.company, summary.company],
                      [labels.due, summary.due],
                      [labels.pending, summary.pending],
                    ] as const
                  ).map(([label, value]) => (
                    <div key={label}>
                      <p className="text-xs text-muted-foreground">{label}</p>
                      <p className="money mt-1 text-lg font-semibold">{money(value)}</p>
                    </div>
                  ))}
                </div>
              </section>
              <section className={`${panelClass} p-3`} data-testid="breakfast-summary">
                <h2 className="flex items-center gap-2.5 text-sm font-semibold">
                  <SectionHeading icon={Coffee}>{breakfastLabels.title}</SectionHeading>
                </h2>
                <div className="mt-3 grid grid-cols-2 gap-3 lg:grid-cols-5">
                  {breakfastModes.map((mode) => (
                    <div key={mode} className="min-w-0">
                      <p className="text-xs text-muted-foreground">{breakfastLabels[mode]}</p>
                      <p className="mt-1 text-xl font-semibold tabular-nums">{summary.breakfast.counts[mode]}</p>
                      <p className="text-[10px] text-muted-foreground">{labels.bookings}</p>
                    </div>
                  ))}
                </div>
                <div className="mt-4 grid gap-4 sm:grid-cols-3">
                  <div>
                    <p className="text-xs text-muted-foreground">{breakfastLabels.meals}</p>
                    <p className="mt-1 font-semibold">{summary.breakfast.mealsKnown ? summary.breakfast.meals : "—"}</p>
                    <p className="text-xs text-muted-foreground">
                      {labels.known}: {summary.breakfast.mealsKnown}/{eligible}
                    </p>
                  </div>
                  {(
                    [
                      ["hotelCost", summary.breakfast.hotelCost, summary.breakfast.hotelPriced, summary.breakfast.counts.hotel_extra],
                      ["selfCost", summary.breakfast.selfCost, summary.breakfast.selfPriced, summary.breakfast.counts.self],
                    ] as const
                  ).map(([label, value, known, count]) => (
                    <div key={label}>
                      <p className="text-xs text-muted-foreground">{breakfastLabels[label]}</p>
                      <p className="money mt-1 font-semibold">{known ? money(value) : "—"}</p>
                      <p className="text-xs text-muted-foreground">
                        {breakfastLabels.known}: {known}/{count}
                      </p>
                    </div>
                  ))}
                </div>
                {summary.breakfast.otherCurrency ? (
                  <p className="mt-2 text-xs text-amber-800">
                    {breakfastLabels.otherCurrency}: {summary.breakfast.otherCurrency}
                  </p>
                ) : null}
              </section>
            </>
          ) : null}
          <HotelTable
            groups={groups}
            lang={lang}
            currency={filters.currency}
            resetKey={tableResetKey}
            onOpen={openHotel}
          />
        </>
      ) : null}
      {selectedHotel ? (
        <HotelDetailDialog
          key={selectedHotel.key}
          selectedHotel={selectedHotel}
          selectedDirectoryCountry={selectedDirectoryHotel?.country}
          period={period}
          currency={filters.currency}
          lang={lang}
          role={user?.role ?? ""}
          editable={editable}
          loading={loading}
          error={error}
          onClose={handleCloseDetail}
          onRefresh={handleRefresh}
        />
      ) : null}
      {creating ? (
        <Suspense fallback={null}>
          <LazyCreateHotelSheet
            lang={lang}
            onClose={() => setCreating(false)}
            onCreated={handleHotelCreated}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

function Metric({ label, value, detail, title }: { label: string; value: string; detail: string; title?: string }) {
  return (
    <div className="min-w-0" title={title}>
      <p className="text-xs font-medium text-muted-foreground">
        {label}
        {title ? <Info className="ml-1 inline size-3" /> : null}
      </p>
      <p className="mt-0.5 font-mono text-lg font-semibold tabular-nums">{value}</p>
      <p className="mt-0.5 text-xs leading-4 text-muted-foreground">{detail}</p>
    </div>
  );
}

export default function HotelStatisticsPage() {
  const { user } = useAuth();
  return (
    <ReadOnlyScope active={!hasCapability(user, "hotels.edit")}>
      <HotelStatisticsPageContent />
    </ReadOnlyScope>
  );
}
