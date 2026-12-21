import { useEffect, useState } from "react";
import { CalendarDays, LoaderCircle } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";

type OrderAppointment = {
  id: string;
  title: string | null;
  date: string | null;
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  all_day?: boolean;
  status: string;
  provider_name: string | null;
  doctor_name: string | null;
  location: string | null;
  interpreter_name: string | null;
};

const copy = {
  de: {
    title: "Termine zum Auftrag",
    empty: "Keine Termine",
    loadFailed: "Termine konnten nicht geladen werden",
    allDay: "Ganztägig",
    interpreter: "Dolmetscher",
  },
  ru: {
    title: "Приёмы по заказу",
    empty: "Приёмов нет",
    loadFailed: "Не удалось загрузить приёмы",
    allDay: "Весь день",
    interpreter: "Переводчик",
  },
} as const satisfies Record<Lang, Record<string, string>>;

function clock(value: string | null) {
  return value ? value.slice(0, 5) : "";
}

/** When and where: the visits of one order, without anything medical. */
export function ConciergeOrderAppointments({ orderId, lang }: { orderId: string; lang: Lang }) {
  const labels = copy[lang];
  const { statusLabel } = useAppointmentLabels();
  const [rows, setRows] = useState<OrderAppointment[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    setRows(null);
    setFailed(false);
    apiFetch<OrderAppointment[]>(`/appointments?order_id=${encodeURIComponent(orderId)}`, { cacheTtlMs: 10_000 })
      .then((items) => {
        if (!active) return;
        setRows([...items].sort((left, right) =>
          `${left.date ?? ""} ${left.time_start ?? ""}`.localeCompare(`${right.date ?? ""} ${right.time_start ?? ""}`)));
      })
      .catch(() => {
        if (active) setFailed(true);
      });
    return () => {
      active = false;
    };
  }, [orderId]);

  return (
    <section
      className="overflow-hidden rounded-xl border border-border/70 bg-card"
      data-testid="concierge-order-appointments"
    >
      <div className="border-b border-border/70 px-3 py-2">
        <h3 className="text-sm font-semibold tracking-tight text-foreground">
          <SectionHeading icon={CalendarDays}>{labels.title}</SectionHeading>
        </h3>
      </div>
      {failed ? (
        <p role="alert" className="px-3 py-3 text-sm text-destructive">{labels.loadFailed}</p>
      ) : rows === null ? (
        <div className="flex min-h-12 items-center justify-center text-muted-foreground">
          <LoaderCircle className="size-4 animate-spin" />
        </div>
      ) : rows.length === 0 ? (
        <p className="px-3 py-3 text-sm text-muted-foreground">{labels.empty}</p>
      ) : (
        <ul className="divide-y divide-border/60">
          {rows.map((row) => {
            const day = row.date ? formatAppDate(row.date) || row.date : "—";
            const lastDay = row.end_date && row.end_date !== row.date
              ? formatAppDate(row.end_date) || row.end_date
              : "";
            const time = row.all_day
              ? labels.allDay
              : [clock(row.time_start), clock(row.time_end)].filter(Boolean).join("–");
            const place = [row.provider_name, row.doctor_name, row.location].filter(Boolean).join(" · ");
            return (
              <li key={row.id} data-testid={`concierge-order-appointment-${row.id}`}>
                <StaffLink
                  to={`/appointments?appointment=${encodeURIComponent(row.id)}`}
                  className="flex flex-col gap-1 px-3 py-2 transition-colors hover:bg-muted/40 sm:flex-row sm:items-center sm:gap-4"
                >
                  <span className="shrink-0 font-mono text-xs tabular-nums text-foreground sm:w-44">
                    {lastDay ? `${day} – ${lastDay}` : day}
                    {time ? ` · ${time}` : ""}
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block break-words text-sm font-semibold text-foreground">{row.title || "—"}</span>
                    {place || row.interpreter_name ? (
                      <span className="block break-words text-xs text-muted-foreground">
                        {[place, row.interpreter_name ? `${labels.interpreter}: ${row.interpreter_name}` : ""]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                    ) : null}
                  </span>
                  <Badge variant="outline" className="shrink-0 self-start rounded-full text-[10px] sm:self-center">
                    {statusLabel(row.status)}
                  </Badge>
                </StaffLink>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
