import { memo, useCallback, useEffect, useMemo, useState } from "react";

import { ArrowUpRight, CalendarCheck, Check, ChevronDown, ChevronUp, Clock3, LoaderCircle, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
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
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  ownBookingLabel,
  ownBookingsPath,
  ownBookingsWaiting,
  ownBookingTone,
  ownInterpreterBookings,
  type OwnBookingRow,
} from "@/pages/appointments/model/own-bookings";

const BOOKING_EVENTS = [
  "realtime.connected",
  "realtime.resync_required",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "notification.created",
] as const;

const BOOKING_ROLES = new Set(["interpreter", "teamlead_interpreter"]);
const DEFAULT_VISIBLE_BOOKINGS = 3;

export function OwnInterpreterBookingsPanel({
  onOpenAppointment,
  onChanged,
  reloadToken,
}: {
  onOpenAppointment: (appointmentId: string) => void;
  onChanged?: () => void;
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
  const [loadFailedState, setLoadFailedState] = useState<{
    nonce: number;
    reloadToken: unknown;
    userId: string | undefined;
    failed: boolean;
  }>({ nonce: -1, reloadToken: undefined, userId: undefined, failed: false });
  const [expanded, setExpanded] = useState(false);
  const [confirmDeclineId, setConfirmDeclineId] = useState<string | null>(null);
  const [declineNote, setDeclineNote] = useState("");
  const [nonce, setNonce] = useState(0);
  const loadFailed =
    loadFailedState.failed &&
    loadFailedState.nonce === nonce &&
    Object.is(loadFailedState.reloadToken, reloadToken) &&
    loadFailedState.userId === user?.id;
  const loadError = loadFailed
    ? de
      ? "Einsätze konnten nicht geladen werden."
      : "Не удалось загрузить список назначений."
    : "";

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    apiFetch<OwnBookingRow[]>(ownBookingsPath(new Date(), user?.id), {
      forceFresh: true,
    })
      .then((items) => {
        if (!cancelled) {
          setRows(Array.isArray(items) ? items : []);
          setLoadFailedState({
            nonce,
            reloadToken,
            userId: user?.id,
            failed: false,
          });
        }
      })
      .catch(() => {
        if (!cancelled) {
          setLoadFailedState({
            nonce,
            reloadToken,
            userId: user?.id,
            failed: true,
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [enabled, nonce, reloadToken, user?.id]);

  const refresh = useCallback(() => setNonce((current) => current + 1), []);
  useTaskRealtimeRefresh(refresh, { enabled, busy: Boolean(busy), eventTypes: BOOKING_EVENTS });

  const bookings = useMemo(() => ownInterpreterBookings(rows, user?.id), [rows, user?.id]);
  const waiting = ownBookingsWaiting(bookings);
  const hiddenCount = Math.max(bookings.length - DEFAULT_VISIBLE_BOOKINGS, 0);
  const visibleBookings = expanded ? bookings : bookings.slice(0, DEFAULT_VISIBLE_BOOKINGS);

  async function answer(
    appointmentId: string,
    response: "accepted" | "declined",
    comment?: string,
  ) {
    setBusy(`${appointmentId}:${response}`);
    setError("");
    await runWithErrorHandling(
      async () => {
        const trimmedComment = comment?.trim();
        await apiFetch<{ ok: boolean }>(
          `/appointments/${appointmentId}/interpreter-response`,
          {
            method: "POST",
            body: JSON.stringify({
              response,
              ...(response === "declined" && trimmedComment
                ? { comment: trimmedComment }
                : {}),
            }),
          },
        );
        setConfirmDeclineId(null);
        setDeclineNote("");
        refresh();
        onChanged?.();
      },
      (reason) => {
        setError(
          appointmentActionErrorMessage(
            reason,
            de ? "Die Antwort wurde nicht gespeichert" : "Ответ не сохранён",
          ),
        );
      },
      () => {
        setBusy("");
      },
    );
  }

  if (!enabled || (bookings.length === 0 && !loadError)) return null;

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
          ) : bookings.length > 0 ? (
            <CountBadge>{bookings.length}</CountBadge>
          ) : null
        }
      >
        {loadError ? <Banner tone="error">{loadError}</Banner> : null}
        {error ? <Banner tone="error">{error}</Banner> : null}
        {bookings.length > 0 ? (
          <>
            <ul className="divide-y divide-border/60 rounded-lg border border-border/60">
              {visibleBookings.map((booking) => {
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
                const confirmingDecline = confirmDeclineId === booking.id;
                return (
                  <li
                    key={booking.id}
                    data-testid="own-booking-row"
                    data-response={booking.response}
                    className="px-3 py-2.5 text-sm"
                  >
                    <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
                      <button
                        type="button"
                        data-testid="own-booking-open"
                        onClick={() => onOpenAppointment(booking.id)}
                        className="group flex min-w-[12rem] flex-1 flex-wrap items-center gap-x-2 gap-y-1 break-words rounded-md text-left transition-colors hover:text-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <PortalDateChip>
                          {multiDay
                            ? multiDayAppointmentLabel(span, (day) => formatAppDate(day) || day)
                            : formatAppDate(booking.date) || booking.date}
                        </PortalDateChip>
                        {time ? <PortalDateChip icon={Clock3}>{time}</PortalDateChip> : null}
                        <span className="font-medium text-foreground group-hover:text-[var(--brand)]">
                          {booking.title}
                        </span>
                        {booking.patientName ? (
                          <span className="text-xs text-muted-foreground">{booking.patientName}</span>
                        ) : null}
                        <ArrowUpRight
                          aria-hidden="true"
                          className="size-3.5 shrink-0 text-muted-foreground/60 transition-colors group-hover:text-[var(--brand)]"
                        />
                      </button>
                      <div className="ml-auto flex min-w-0 max-w-full flex-wrap items-center justify-end gap-1.5">
                        <StatusChip tone={ownBookingTone(booking.response)}>
                          {ownBookingLabel(booking.response, de)}
                        </StatusChip>
                        {open && !confirmingDecline ? (
                          <>
                            <Button
                              type="button"
                              size="sm"
                              variant="default"
                              className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                              data-testid="own-booking-accept"
                              disabled={Boolean(busy)}
                              onClick={() => void answer(booking.id, "accepted")}
                            >
                              {busy === `${booking.id}:accepted` ? (
                                <LoaderCircle className="size-3.5 animate-spin" />
                              ) : (
                                <Check aria-hidden="true" className="size-3.5" />
                              )}
                              {de ? "Annehmen" : "Принять"}
                            </Button>
                            <Button
                              type="button"
                              size="sm"
                              variant="outline"
                              className="min-h-10 rounded-lg text-muted-foreground hover:border-rose-200 hover:bg-rose-50 hover:text-rose-700 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                              data-testid="own-booking-decline"
                              disabled={Boolean(busy)}
                              onClick={() => {
                                setConfirmDeclineId(booking.id);
                                setDeclineNote("");
                                setError("");
                              }}
                            >
                              <X aria-hidden="true" className="size-3.5" />
                              {de ? "Ablehnen" : "Отклонить"}
                            </Button>
                          </>
                        ) : null}
                      </div>
                    </div>

                    {open && confirmingDecline ? (
                      <div className="mt-2.5 flex flex-wrap items-center gap-2 rounded-lg border border-rose-200/70 bg-rose-50/40 px-3 py-2">
                        <Input
                          data-readonly="exempt"
                          value={declineNote}
                          onChange={(event) => setDeclineNote(event.target.value)}
                          placeholder={
                            de
                              ? "Grund / Hinweis (optional)…"
                              : "Причина / комментарий (необязательно)…"
                          }
                          className="h-10 min-w-[12rem] flex-1 bg-background text-base lg:h-8 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
                          disabled={Boolean(busy)}
                        />
                        <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="min-h-10 rounded-lg border-rose-200 text-rose-700 hover:bg-rose-100 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                            data-testid="own-booking-decline-confirm"
                            disabled={Boolean(busy)}
                            onClick={() => void answer(booking.id, "declined", declineNote)}
                          >
                            {busy === `${booking.id}:declined` ? (
                              <LoaderCircle className="size-3.5 animate-spin" />
                            ) : (
                              <X aria-hidden="true" className="size-3.5" />
                            )}
                            {de ? "Ablehnung bestätigen" : "Подтвердить отказ"}
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                            disabled={Boolean(busy)}
                            onClick={() => {
                              setConfirmDeclineId(null);
                              setDeclineNote("");
                            }}
                          >
                            {de ? "Abbrechen" : "Отмена"}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
            {hiddenCount > 0 ? (
              <div className="flex justify-center pt-1">
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="min-h-10 gap-1 rounded-lg text-xs text-muted-foreground hover:text-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
                  onClick={() => setExpanded((current) => !current)}
                >
                  {expanded ? (
                    <>
                      <ChevronUp aria-hidden="true" className="size-3.5" />
                      {de ? "Weniger anzeigen" : "Свернуть"}
                    </>
                  ) : (
                    <>
                      <ChevronDown aria-hidden="true" className="size-3.5" />
                      {de ? `Mehr anzeigen (${hiddenCount})` : `Показать ещё (${hiddenCount})`}
                    </>
                  )}
                </Button>
              </div>
            ) : null}
          </>
        ) : null}
      </Section>
    </section>
  );
}

export const MemoizedOwnInterpreterBookingsPanel = memo(
  OwnInterpreterBookingsPanel,
);
