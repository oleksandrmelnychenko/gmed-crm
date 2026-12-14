import { memo, startTransition, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  CalendarClock,
  ClipboardList,
  Clock3,
  Plus,
  Sparkles,
  Wallet,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { apiFetch } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { localizeBlockedAppointmentTitle } from "@/lib/blocked-appointment";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import { appointmentStatusBadgeClassName } from "@/pages/appointments/appearance/status-appearance";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import type { AppointmentStatus } from "@/pages/appointments/model/types";

import { PATIENT_DETAIL_TAB_CACHE_TTL_MS } from "../../data/use-patient-detail-tab-data";
import type { AppointmentItem, OrderItem } from "../../model/detail-tab-types";

const PHASE_STEPS = ["discovery", "intake", "execution", "closure", "followup"] as const;
const PHASE_STEP_INDEX = new Map<string, number>(
  PHASE_STEPS.map((step, index) => [step, index]),
);
const ORDER_METADATA_LINE_RE = /^[^:]{1,40}:/;

function orderAmountText(order: OrderItem): string | null {
  if (order.read_scope) return null;
  const raw = order.total_actual ?? order.total_estimated;
  if (raw == null || raw === "") return null;
  const numeric = Number(raw);
  if (!Number.isFinite(numeric)) return null;
  return formatMoneyAmount(numeric, order.currency || "EUR");
}

function orderConcernLine(order: OrderItem): string | null {
  if (order.read_scope || !order.needs_description) return null;
  const lines = order.needs_description.split("\n");
  let firstLine: string | null = null;
  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (!trimmed) continue;
    if (!firstLine) firstLine = trimmed;
    if (!ORDER_METADATA_LINE_RE.test(trimmed)) return trimmed;
  }
  return firstLine;
}

export const PatientOperationalSpotlight = memo(function PatientOperationalSpotlight(props: {
  patientId: string;
  lang: Lang;
  reloadKey?: number;
  canViewOrders: boolean;
  canViewAppointments: boolean;
  canCreateOrders: boolean;
  orderPhaseLabel: (phase: string) => string;
  statusLabel: (status: string) => string;
  onOpenOrder: (order: OrderItem) => void;
  onOpenAppointment: (appointmentId: string) => void;
  onOpenOrdersTab: () => void;
  onOpenAppointmentsTab: () => void;
  onStartNewOrder?: () => void;
}) {
  const {
    patientId,
    lang,
    canViewOrders,
    canViewAppointments,
    canCreateOrders,
    orderPhaseLabel,
    statusLabel,
    onOpenOrder,
    onOpenAppointment,
    onOpenOrdersTab,
    onOpenAppointmentsTab,
    onStartNewOrder,
  } = props;
  const reloadKey = props.reloadKey ?? 0;
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { statusLabel: appointmentStatusLabel } = useAppointmentLabels();

  const [loaded, setLoaded] = useState<{
    patientId: string;
    orders: OrderItem[];
    appointments: AppointmentItem[];
  } | null>(null);
  const lastFetchedReloadRef = useRef<{ patientId: string; reloadKey: number }>({
    patientId: "",
    reloadKey: 0,
  });

  useEffect(() => {
    if (!patientId || (!canViewOrders && !canViewAppointments)) return;
    const controller = new AbortController();
    const { signal } = controller;
    const prev = lastFetchedReloadRef.current;
    const isExplicitReload = prev.patientId === patientId && reloadKey > prev.reloadKey;
    lastFetchedReloadRef.current = { patientId, reloadKey };
    const fetchInit = {
      cacheTtlMs: PATIENT_DETAIL_TAB_CACHE_TTL_MS,
      forceFresh: isExplicitReload,
      signal,
    };
    Promise.all([
      canViewOrders
        ? apiFetch<OrderItem[]>(`/patients/${patientId}/orders`, fetchInit).catch(() => [])
        : Promise.resolve([]),
      canViewAppointments
        ? apiFetch<AppointmentItem[]>(`/patients/${patientId}/appointments`, fetchInit)
            .then((rows) =>
              Array.isArray(rows)
                ? rows.map((item) => localizeBlockedAppointmentTitle(item))
                : [],
            )
            .catch(() => [])
        : Promise.resolve([]),
    ]).then(([loadedOrders, loadedAppointments]) => {
      if (signal.aborted) return;
      startTransition(() => {
        setLoaded({
          patientId,
          orders: Array.isArray(loadedOrders) ? loadedOrders : [],
          appointments: Array.isArray(loadedAppointments) ? loadedAppointments : [],
        });
      });
    });
    return () => {
      controller.abort();
    };
  }, [canViewAppointments, canViewOrders, patientId, reloadKey]);

  const currentLoaded = loaded && loaded.patientId === patientId ? loaded : null;
  const { activeOrdersCount, primaryOrder, upcomingAppointments } = useMemo(() => {
    if (!currentLoaded) {
      return {
        activeOrdersCount: 0,
        primaryOrder: null as OrderItem | null,
        upcomingAppointments: [] as AppointmentItem[],
      };
    }
    let activeCount = 0;
    let firstActive: OrderItem | null = null;
    for (const order of currentLoaded.orders) {
      if (
        order.status === "active" ||
        order.status === "paused" ||
        order.intake_state === "draft"
      ) {
        activeCount += 1;
        if (!firstActive) firstActive = order;
      }
    }
    const today = appDateKey();
    const upcoming: AppointmentItem[] = [];
    for (const item of currentLoaded.appointments) {
      if (
        item.status !== "cancelled" &&
        item.status !== "completed" &&
        (item.end_date ?? item.date) >= today
      ) {
        upcoming.push(item);
      }
    }
    upcoming.sort((a, b) =>
      `${a.date} ${a.time_start ?? ""}`.localeCompare(`${b.date} ${b.time_start ?? ""}`),
    );
    return {
      activeOrdersCount: activeCount,
      primaryOrder: firstActive,
      upcomingAppointments: upcoming.slice(0, 3),
    };
  }, [currentLoaded]);

  if (!canViewOrders && !canViewAppointments) return null;
  if (!currentLoaded) return null;
  const { orders } = currentLoaded;

  const primaryPhaseIndex = primaryOrder
    ? (PHASE_STEP_INDEX.get(primaryOrder.phase) ?? -1)
    : -1;
  const primaryAmount = primaryOrder ? orderAmountText(primaryOrder) : null;
  const primaryConcern = primaryOrder ? orderConcernLine(primaryOrder) : null;
  const primaryPeriod = primaryOrder
    ? [
        primaryOrder.date_from ? formatAppDate(primaryOrder.date_from) : "",
        primaryOrder.date_to ? formatAppDate(primaryOrder.date_to) : "",
      ]
        .filter(Boolean)
        .join(" – ")
    : "";

  return (
    <section
      data-testid="patient-operational-spotlight"
      className="rounded-xl border border-primary/20 bg-gradient-to-br from-primary/[0.03] via-card to-card p-4 shadow-[0_1px_2px_rgba(15,23,42,0.03)]"
    >
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Sparkles className="size-4 text-primary" />
          <h2 className="text-xs font-semibold uppercase tracking-wide text-foreground">
            {tx("Сейчас в работе", "Aktuell in Arbeit")}
          </h2>
          {activeOrdersCount > 1 ? (
            <button
              type="button"
              onClick={onOpenOrdersTab}
              className="rounded-full bg-primary/10 px-2 py-0.5 text-[11px] font-semibold text-primary hover:bg-primary/15"
            >
              {tx(`Всего активных заказов: ${activeOrdersCount}`, `Aktive Aufträge: ${activeOrdersCount}`)}
            </button>
          ) : null}
        </div>
        {canViewOrders ? (
          <button
            type="button"
            onClick={onOpenOrdersTab}
            className="text-xs font-medium text-muted-foreground hover:text-foreground hover:underline"
          >
            {tx(`Все заказы (${(orders ?? []).length})`, `Alle Aufträge (${(orders ?? []).length})`)}
          </button>
        ) : null}
      </div>

      <div className={cn("grid grid-cols-1 gap-3", canViewOrders && canViewAppointments && "lg:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]")}>
        {canViewOrders ? (
          primaryOrder ? (
            <div className="flex min-w-0 flex-col justify-between gap-3 rounded-xl border border-border/70 bg-card p-3.5">
              <div className="space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2">
                    <ClipboardList className="size-4 text-primary" />
                    <span className="font-mono text-xs font-semibold text-foreground">
                      {primaryOrder.order_number}
                    </span>
                    <Badge variant="outline" className="rounded-full text-[10px]">
                      {primaryOrder.intake_state === "draft" && primaryOrder.status !== "cancelled"
                        ? tx("Черновик", "Entwurf")
                        : statusLabel(primaryOrder.status)}
                    </Badge>
                    <Badge variant="secondary" className="rounded-full text-[10px]">
                      {primaryPhaseIndex >= 0
                        ? `${primaryPhaseIndex + 1}/5 · ${orderPhaseLabel(primaryOrder.phase)}`
                        : orderPhaseLabel(primaryOrder.phase)}
                    </Badge>
                  </div>
                  {primaryAmount ? (
                    <span className="font-mono text-xs font-semibold tabular-nums text-foreground">
                      {primaryAmount}
                    </span>
                  ) : null}
                </div>

                {primaryPhaseIndex >= 0 ? (
                  <div className="grid grid-cols-5 gap-1" aria-hidden>
                    {PHASE_STEPS.map((step, index) => (
                      <div
                        key={step}
                        className={cn(
                          "h-1.5 rounded-full",
                          index < primaryPhaseIndex
                            ? "bg-emerald-500"
                            : index === primaryPhaseIndex
                              ? "bg-primary"
                              : "bg-muted",
                        )}
                      />
                    ))}
                  </div>
                ) : null}

                {primaryConcern ? (
                  <p className="line-clamp-2 text-xs text-foreground">{primaryConcern}</p>
                ) : null}
                {primaryPeriod ? (
                  <p className="text-[11px] text-muted-foreground">
                    {tx("Период", "Zeitraum")}:{" "}
                    <span className="font-mono text-foreground">{primaryPeriod}</span>
                  </p>
                ) : null}
              </div>

              <div className="flex flex-wrap items-center gap-1.5">
                <Button
                  type="button"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg text-xs"
                  onClick={() => onOpenOrder(primaryOrder)}
                >
                  {primaryOrder.intake_state === "draft" && primaryOrder.status !== "cancelled"
                    ? tx("Продолжить черновик", "Entwurf fortsetzen")
                    : tx("Открыть заказ", "Auftrag öffnen")}
                  <ArrowRight className="size-3.5" />
                </Button>
                {primaryOrder.intake_state !== "draft" && !primaryOrder.read_scope ? (
                  <>
                    <StaffLink
                      to={`/orders/${primaryOrder.id}?patient=${encodeURIComponent(patientId)}&section=planning`}
                      className={buttonVariants({ variant: "outline", size: "sm" })}
                    >
                      <CalendarClock className="size-3.5" />
                      {tx("План", "Planung")}
                    </StaffLink>
                    <StaffLink
                      to={`/orders/${primaryOrder.id}?patient=${encodeURIComponent(patientId)}&section=commercial`}
                      className={buttonVariants({ variant: "outline", size: "sm" })}
                    >
                      <Wallet className="size-3.5" />
                      {tx("Смета и счета", "KV & Rechnungen")}
                    </StaffLink>
                  </>
                ) : null}
              </div>
            </div>
          ) : (
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-3 rounded-xl border border-dashed border-border bg-muted/15 p-3.5">
              <div className="space-y-0.5">
                <div className="text-xs font-semibold text-foreground">
                  {tx("Нет активного заказа", "Kein aktiver Auftrag")}
                </div>
                <p className="text-xs text-muted-foreground">
                  {tx(
                    "Создайте новое обращение / заказ, чтобы начать планирование.",
                    "Starten Sie eine neue Anfrage / einen Auftrag für die Planung.",
                  )}
                </p>
              </div>
              {canCreateOrders && onStartNewOrder ? (
                <Button
                  type="button"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg text-xs"
                  onClick={onStartNewOrder}
                >
                  <Plus className="size-3.5" />
                  {tx("Создать заказ", "Auftrag anlegen")}
                </Button>
              ) : null}
            </div>
          )
        ) : null}

        {canViewAppointments ? (
          <div className="flex min-w-0 flex-col justify-between gap-2 rounded-xl border border-border/70 bg-card p-3.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-foreground">
                <CalendarClock className="size-3.5 text-muted-foreground" />
                {tx("Ближайшие приёмы", "Nächste Termine")}
              </div>
              <button
                type="button"
                onClick={onOpenAppointmentsTab}
                className="text-[11px] font-medium text-primary hover:underline"
              >
                {tx("Все приёмы", "Alle Termine")}
              </button>
            </div>

            {upcomingAppointments.length === 0 ? (
              <p className="py-2 text-xs text-muted-foreground">
                {tx("Предстоящих приёмов пока нет.", "Keine kommenden Termine geplant.")}
              </p>
            ) : (
              <ul className="divide-y divide-border/60">
                {upcomingAppointments.map((apt) => (
                  <li key={apt.id}>
                    <button
                      type="button"
                      onClick={() => onOpenAppointment(apt.id)}
                      className="flex w-full items-center justify-between gap-2 py-1.5 text-left transition-colors hover:text-primary"
                    >
                      <div className="min-w-0">
                        <div className="truncate text-xs font-medium text-foreground">
                          {apt.title}
                        </div>
                        <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted-foreground">
                          <span className="inline-flex items-center gap-1 font-mono tabular-nums">
                            <Clock3 className="size-3" />
                            {formatAppDate(apt.date)}
                            {apt.time_start ? ` · ${apt.time_start}` : ""}
                          </span>
                          {apt.provider_name ? (
                            <span className="truncate">· {apt.provider_name}</span>
                          ) : null}
                        </div>
                      </div>
                      <Badge
                        variant="outline"
                        className={cn(
                          "shrink-0 rounded-full text-[10px]",
                          appointmentStatusBadgeClassName(apt.status as AppointmentStatus),
                        )}
                      >
                        {appointmentStatusLabel(apt.status)}
                      </Badge>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : null}
      </div>
    </section>
  );
});
