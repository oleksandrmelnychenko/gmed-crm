import { useCallback, useEffect, useMemo, useState } from "react";

import { ArrowUpRight, CalendarCheck, Check, Clock3, LoaderCircle, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { StatusChip } from "@/components/ui/status-chip";
import { Banner, CountBadge, Section } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useTaskRealtimeRefresh } from "@/pages/concierge/use-task-realtime";
import { appointmentSectionCardClassName } from "@/pages/appointments/appearance/surface-appearance";
import {
  isMultiDayAppointment,
  multiDayAppointmentLabel,
} from "@/pages/appointments/model/appointment-span";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  ownBookingLabel,
  ownBookingsPath,
  ownBookingsWaiting,
  ownBookingTone,
  ownInterpreterBookings,
  type OwnBookingRow,
} from "@/pages/appointments/model/own-bookings";

/** A booking or an answer reaches the interpreter as these events. */
const BOOKING_EVENTS = [
  "realtime.connected",
  "realtime.resync_required",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "notification.created",
] as const;

const BOOKING_ROLES = new Set(["interpreter", "teamlead_interpreter"]);

/**
 * The interpreter's own bookings of the next weeks with the answer to each,
 * those still waiting first, answered right in the row (owner 2026-11-28):
 * above the calendar, which shows one week, and in the work center, where an
 * interpreter has no other tasks.
 */
export function OwnInterpreterBookingsPanel({
  onOpenAppointment,
  onChanged,
  reloadToken,
}: {
  onOpenAppointment: (appointmentId: string) => void;
  /** After an answer given here, so the page around reloads its own list. */
  onChanged?: () => void;
  /** Changes whenever the page around reloaded its appointments. */
  reloadToken?: unknown;
}) {
  const { user } = useAuth();
  const { lang } = useLang();
  const de = lang === "de";
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const enabled = Boolean(user?.id && BOOKING_ROLES.has(user.role));
  const [rows, setRows] = useState<OwnBookingRow[]>([]);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    apiFetch<OwnBookingRow[]>(ownBookingsPath(new Date(), user?.id), { forceFresh: true })
      .then((items) => {
        if (!cancelled) setRows(Array.isArray(items) ? items : []);
      })
      .catch(() => {
        // The calendar below still lists the visits.
      });
    return () => {
      cancelled = true;
    };
  }, [enabled, nonce, reloadToken, user?.id]);

  const refresh = useCallback(() => setNonce((current) => current + 1), []);
  useTaskRealtimeRefresh(refresh, { enabled, busy: Boolean(busy), eventTypes: BOOKING_EVENTS });

  const bookings = useMemo(() => ownInterpreterBookings(rows, user?.id), [rows, user?.id]);
  const waiting = ownBookingsWaiting(bookings);

  async function answer(appointmentId: string, response: "accepted" | "declined") {
    setBusy(`${appointmentId}:${response}`);
    setError("");
    try {
      await apiFetch<{ ok: boolean }>(`/appointments/${appointmentId}/interpreter-response`, {
        method: "POST",
        body: JSON.stringify({ response }),
      });
      refresh();
      onChanged?.();
    } catch (reason) {
      setError(
        appointmentActionErrorMessage(
          reason,
          de ? "Die Antwort wurde nicht gespeichert" : "Ответ не сохранён",
        ),
      );
    } finally {
      setBusy("");
    }
  }

  if (!enabled || bookings.length === 0) return null;

  return (
    <section className={appointmentSectionCardClassName("p-4")} data-testid="own-bookings-panel">
      <Section
        icon={CalendarCheck}
        title={de ? "Meine Einsätze" : "Мои назначения"}
        accessory={
          waiting > 0 ? (
            <StatusChip tone="warning" data-testid="own-bookings-waiting">
              {de ? `Antwort offen: ${waiting}` : `Ждут ответа: ${waiting}`}
            </StatusChip>
          ) : (
            <CountBadge>{bookings.length}</CountBadge>
          )
        }
      >
        {error ? <Banner tone="error">{error}</Banner> : null}
        <ul className="divide-y divide-border/60 rounded-lg border border-border/60">
          {bookings.map((booking) => {
            // A visit over several days names both days in one chip.
            const span = {
              date: booking.date,
              end_date: booking.endDate,
              time_start: booking.timeStart,
              time_end: booking.timeEnd,
            };
            const multiDay = isMultiDayAppointment(span);
            const time = multiDay
              ? ""
              : [booking.timeStart, booking.timeEnd].filter(Boolean).join("–");
            const open = booking.response === "pending" || booking.response === "discussion_requested";
            return (
              <li
                key={booking.id}
                data-testid="own-booking-row"
                data-response={booking.response}
                className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2.5 text-sm"
              >
                <div className="flex min-w-[12rem] flex-1 flex-wrap items-center gap-x-2 gap-y-1 break-words">
                  <PortalDateChip>
                    {multiDay
                      ? multiDayAppointmentLabel(span, (day) => formatAppDate(day) || day)
                      : formatAppDate(booking.date) || booking.date}
                  </PortalDateChip>
                  {time ? <PortalDateChip icon={Clock3}>{time}</PortalDateChip> : null}
                  <span className="font-medium text-foreground">{booking.title}</span>
                  {booking.patientName ? (
                    <span className="text-xs text-muted-foreground">{booking.patientName}</span>
                  ) : null}
                </div>
                <div className="ml-auto flex shrink-0 flex-wrap items-center justify-end gap-2">
                  <StatusChip tone={ownBookingTone(booking.response)}>
                    {ownBookingLabel(booking.response, de)}
                  </StatusChip>
                  {open ? (
                    <>
                      <Button
                        type="button"
                        size="sm"
                        variant="secondary"
                        className="h-8 rounded-lg bg-emerald-600 text-white hover:bg-emerald-700 focus-visible:ring-emerald-600/30"
                        data-testid="own-booking-accept"
                        disabled={Boolean(busy)}
                        onClick={() => void answer(booking.id, "accepted")}
                      >
                        {busy === `${booking.id}:accepted` ? (
                          <LoaderCircle className="size-4 animate-spin" />
                        ) : (
                          <Check aria-hidden="true" className="size-4" />
                        )}
                        {de ? "Annehmen" : "Принять"}
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant="destructive"
                        className="h-8 rounded-lg"
                        data-testid="own-booking-decline"
                        disabled={Boolean(busy)}
                        onClick={() => void answer(booking.id, "declined")}
                      >
                        {busy === `${booking.id}:declined` ? (
                          <LoaderCircle className="size-4 animate-spin" />
                        ) : (
                          <X aria-hidden="true" className="size-4" />
                        )}
                        {de ? "Ablehnen" : "Отклонить"}
                      </Button>
                    </>
                  ) : null}
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg"
                    data-testid="own-booking-open"
                    onClick={() => onOpenAppointment(booking.id)}
                  >
                    <ArrowUpRight aria-hidden="true" className="size-4" />
                    {de ? "Öffnen" : "Открыть"}
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
      </Section>
    </section>
  );
}
