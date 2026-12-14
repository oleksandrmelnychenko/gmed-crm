import { useEffect, useState } from "react";
import { ArrowUpRight, UserRound } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { apiFetch } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  isConciergeServiceNonAccounting,
  isSecuredConciergeService,
  orderConciergeServices,
  type OrderConciergeService,
} from "@/pages/orders/model/order-concierge-services";

const STATUS_LABELS: Record<string, { ru: string; de: string }> = {
  planned: { ru: "Запланировано", de: "Geplant" },
  booked: { ru: "Забронировано", de: "Gebucht" },
  confirmed: { ru: "Подтверждено", de: "Bestätigt" },
  in_service: { ru: "Выполняется", de: "In Durchführung" },
  completed: { ru: "Завершено", de: "Abgeschlossen" },
  cancelled: { ru: "Отменено", de: "Storniert" },
};

const TASK_STATUS_LABELS: Record<string, { ru: string; de: string }> = {
  open: { ru: "К выполнению", de: "Offen" },
  todo: { ru: "К выполнению", de: "Offen" },
  pending: { ru: "К выполнению", de: "Offen" },
  in_progress: { ru: "В работе", de: "In Arbeit" },
  on_hold: { ru: "На паузе", de: "Pausiert" },
  review: { ru: "На проверке", de: "Zur Prüfung" },
  done: { ru: "Выполнено", de: "Erledigt" },
  completed: { ru: "Выполнено", de: "Erledigt" },
  cancelled: { ru: "Отменено", de: "Storniert" },
};

const COPY = {
  ru: {
    title: "Консьерж-сервисы заказа",
    empty: "К заказу не привязаны консьерж-сервисы.",
    confirmed: (done: number, total: number) => `${done} из ${total} подтверждено или выполнено`,
  },
  de: {
    title: "Concierge-Services des Auftrags",
    empty: "Mit dem Auftrag sind keine Concierge-Services verknüpft.",
    confirmed: (done: number, total: number) => `${done} von ${total} bestätigt oder erledigt`,
  },
} as const;

export function OrderConciergeServiceRow({
  service,
  lang,
}: {
  service: OrderConciergeService;
  lang: Lang;
}) {
  const de = lang === "de";
  const locale = de ? "de" : "ru";
  const nonAccounting = isConciergeServiceNonAccounting(service);
  const taskStatus = service.linked_task_status ?? null;
  const taskInReview = taskStatus === "review";
  const taskLabel = taskStatus
    ? (TASK_STATUS_LABELS[taskStatus]?.[locale] ?? taskStatus)
    : de
      ? "Aufgabe"
      : "Задача";

  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
      <div className="min-w-0 flex flex-wrap items-center gap-x-2 gap-y-1">
        <StaffLink
          to={`/services?service=${encodeURIComponent(service.id)}`}
          className="min-w-0 truncate text-sm font-medium text-foreground hover:text-primary hover:underline"
        >
          {service.title_redacted ? "—" : service.title}
        </StaffLink>
        {service.assigned_concierge_name ? (
          <span
            data-testid="order-concierge-service-assignee"
            className="inline-flex items-center gap-1 text-xs text-muted-foreground"
          >
            <UserRound aria-hidden="true" className="size-3 shrink-0" />
            <span className="truncate">{service.assigned_concierge_name}</span>
          </span>
        ) : null}
      </div>
      <span className="flex flex-wrap items-center gap-1.5">
        {service.starts_at ? <PortalDateChip timestamp={service.starts_at} /> : null}
        {service.billing_status ? (
          <Badge
            variant="outline"
            data-testid="order-concierge-service-billing"
            className={cn(
              "rounded-full text-[10px]",
              nonAccounting
                ? "border-border/80 bg-muted/40 text-muted-foreground"
                : "border-emerald-200 bg-emerald-50/70 text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/30 dark:text-emerald-300",
            )}
          >
            {nonAccounting
              ? de
                ? "Ohne Abr."
                : "Не бух"
              : de
                ? "Abrechnung"
                : "Бух"}
          </Badge>
        ) : null}
        <Badge variant="outline" className="rounded-full text-[10px]">
          {STATUS_LABELS[service.status]?.[locale] ?? service.status}
        </Badge>
        {service.linked_task_id ? (
          <StaffLink
            to={`/task-manager?task=${encodeURIComponent(service.linked_task_id)}`}
            data-testid="order-concierge-service-task"
            className={cn(
              "inline-flex items-center gap-0.5 rounded-full border px-2 py-0.5 text-[10px] font-medium transition-colors hover:underline",
              taskInReview
                ? "border-amber-300 bg-amber-50 text-amber-900 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200"
                : "border-border/80 bg-muted/30 text-muted-foreground hover:text-foreground",
            )}
          >
            <span>{taskLabel}</span>
            <ArrowUpRight aria-hidden="true" className="size-2.5 shrink-0" />
          </StaffLink>
        ) : null}
      </span>
    </li>
  );
}

const EMPTY_CONCIERGE_SERVICES: OrderConciergeService[] = [];

export function OrderConciergeServicesList({
  orderId,
  patientId,
  lang,
  reloadNonce = 0,
}: {
  orderId: string;
  patientId: string | null;
  lang: Lang;
  reloadNonce?: number;
}) {
  const copy = COPY[lang === "de" ? "de" : "ru"];
  const scopeKey = `${orderId}:${patientId ?? ""}`;
  const [loadState, setLoadState] = useState<{
    key: string;
    items: OrderConciergeService[];
    failed: boolean;
  } | null>(null);

  useEffect(() => {
    if (!patientId) return;
    const controller = new AbortController();
    apiFetch<OrderConciergeService[]>(
      `/concierge-services?patient_id=${encodeURIComponent(patientId)}`,
      { forceFresh: reloadNonce > 0, signal: controller.signal },
    )
      .then((rows) => {
        if (!controller.signal.aborted) {
          setLoadState({
            key: scopeKey,
            items: orderConciergeServices(Array.isArray(rows) ? rows : [], orderId),
            failed: false,
          });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setLoadState({ key: scopeKey, items: [], failed: true });
        }
      });
    return () => {
      controller.abort();
    };
  }, [orderId, patientId, reloadNonce, scopeKey]);

  const services = !patientId
    ? EMPTY_CONCIERGE_SERVICES
    : loadState?.key === scopeKey
      ? loadState.items
      : null;
  const failed = Boolean(patientId && loadState?.key === scopeKey && loadState.failed);

  if (services === null || failed) return null;
  let activeCount = 0;
  let securedCount = 0;
  for (const service of services) {
    if (service.status === "cancelled") continue;
    activeCount += 1;
    if (isSecuredConciergeService(service)) securedCount += 1;
  }

  return (
    <div className="md:col-span-2" data-testid="order-concierge-services">
      <div className="flex flex-wrap items-baseline justify-between gap-2 py-2">
        <span className="text-sm text-muted-foreground">{copy.title}</span>
        {activeCount > 0 ? (
          <span className="text-sm font-semibold text-foreground">
            {copy.confirmed(securedCount, activeCount)}
          </span>
        ) : null}
      </div>
      {services.length === 0 ? (
        <p className="text-xs text-muted-foreground">{copy.empty}</p>
      ) : (
        <ul className="divide-y divide-border/70 rounded-lg border border-border/70">
          {services.map((service) => (
            <OrderConciergeServiceRow key={service.id} service={service} lang={lang} />
          ))}
        </ul>
      )}
    </div>
  );
}
