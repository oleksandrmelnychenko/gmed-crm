import { SectionHeading } from "@/components/ui/section-heading";
import { useState, type Dispatch, type SetStateAction } from "react";
import { BellPlus, CalendarPlus, CalendarX2, CheckCircle2, LoaderCircle, PhoneCall } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { apiFetch } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { updateOrderFollowupFlow } from "../data/order-api";
import { FOLLOWUP_MILESTONES_ANCHOR_ID } from "../model/blocking-reasons";
import {
  FOLLOWUP_MILESTONES,
  followupMilestoneCompletionBlock,
  followupMilestoneKeys,
  followupMilestoneLabel,
  followupMilestoneNeedsDate,
  followupMilestoneTitle,
  followupReminderAt,
  recommendedFollowupDate,
  withFollowupMilestoneStatus,
  type FollowupMilestone,
} from "../model/order-followup-milestones";
import { formatDateOnly } from "../model/order-model";
import type { FollowupStatus, OrderFollowupFlow, OrderFollowupFormState } from "../model/types";

type Bilingual = (ru: string, de: string) => string;

/** DOM id of the milestone planner; the follow-up blockers open it directly. */
export const ORDER_FOLLOWUP_MILESTONES_ANCHOR = FOLLOWUP_MILESTONES_ANCHOR_ID;

type Notice = { milestone: FollowupMilestone; text: string; tone: "success" | "error" };

/**
 * The 1-week / 1-month / 6-month follow-up contacts of an order. Each one is
 * planned here with a status and a date (prefilled from the closure anchor);
 * "scheduled" with a date counts for the follow-up gate. A reminder (on the
 * order's appointment) or a follow-up visit can be created directly for the
 * date, with visible confirmation.
 *
 * "Completed" follows the milestone's visits: it is offered only once they
 * took place (or, without a visit, from the planned date on). A visit still
 * open for a contact marked not required keeps the order from completing, so
 * it can be cancelled from here.
 */
export function OrderFollowupMilestones({
  orderId,
  patientId,
  flow,
  form,
  onFormChange,
  canManage,
  currentUserId,
  lang,
  statusLabel,
  onCreated,
}: {
  orderId: string;
  patientId: string | null;
  flow: OrderFollowupFlow;
  form: OrderFollowupFormState;
  onFormChange: Dispatch<SetStateAction<OrderFollowupFormState>>;
  canManage: boolean;
  currentUserId: string | null;
  lang: Lang;
  statusLabel: (status: FollowupStatus) => string;
  onCreated: () => void;
}) {
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [confirmCancel, setConfirmCancel] = useState<FollowupMilestone | null>(null);

  /** Marks the milestone not required and cancels its open visits in one step. */
  async function cancelOpenVisits(milestone: FollowupMilestone) {
    const keys = followupMilestoneKeys(milestone);
    setBusy(`${milestone}:cancel`);
    setNotice(null);
    try {
      await updateOrderFollowupFlow(orderId, {
        [keys.apiStatus]: "not_required",
        cancel_open_visits_for: [milestone],
      });
      onFormChange((current) => ({ ...current, [keys.statusField]: "not_required" }));
      const text = tx("Визит отменён.", "Termin abgesagt.");
      setNotice({ milestone, text, tone: "success" });
      toast.success(text);
      onCreated();
    } catch (error) {
      const text =
        error instanceof Error && error.message
          ? error.message
          : tx("Не удалось отменить визит.", "Der Termin konnte nicht abgesagt werden.");
      setNotice({ milestone, text, tone: "error" });
    } finally {
      setConfirmCancel(null);
      setBusy(null);
    }
  }

  async function create(milestone: FollowupMilestone, kind: "reminder" | "visit") {
    const keys = followupMilestoneKeys(milestone);
    const date = form[keys.dateField] || recommendedFollowupDate(flow, milestone);
    const title = followupMilestoneTitle(milestone, tx);
    setBusy(`${milestone}:${kind}`);
    setNotice(null);
    try {
      if (kind === "reminder") {
        const anchor = flow.reminder_anchor_appointment_id;
        const remindAt = followupReminderAt(date);
        if (!anchor || !currentUserId || !remindAt) {
          throw new Error(
            tx(
              "У заказа нет приёма, к которому можно привязать напоминание. Запланируйте визит.",
              "Der Auftrag hat keinen Termin für die Erinnerung. Planen Sie einen Nachsorgetermin.",
            ),
          );
        }
        await apiFetch(`/appointments/${anchor}/reminders`, {
          method: "POST",
          body: JSON.stringify({
            user_id: currentUserId,
            remind_at: remindAt,
            title,
            description: tx("Запланировано из заказа.", "Aus dem Auftrag geplant."),
          }),
        });
      } else {
        if (!patientId) {
          throw new Error(tx("Заказ не привязан к пациенту.", "Der Auftrag hat keinen Patienten."));
        }
        await apiFetch("/appointments", {
          method: "POST",
          body: JSON.stringify({
            patient_id: patientId,
            order_id: orderId,
            owner_user_id: currentUserId,
            appointment_type: "medical",
            care_path_kind: "followup",
            followup_milestone: milestone,
            skip_medical_provider_binding: true,
            title,
            date,
            time_start: null,
            time_end: null,
          }),
        });
      }
      await updateOrderFollowupFlow(orderId, {
        [keys.apiStatus]: "scheduled",
        [keys.apiDate]: date,
      });
      onFormChange((current) => ({
        ...current,
        [keys.statusField]: "scheduled",
        [keys.dateField]: date,
      }));
      const dateLabel = formatDateOnly(date, "de-DE", date);
      const text =
        kind === "reminder"
          ? tx(`Напоминание на ${dateLabel} создано.`, `Erinnerung für ${dateLabel} erstellt.`)
          : tx(`Визит на ${dateLabel} запланирован.`, `Termin am ${dateLabel} geplant.`);
      setNotice({ milestone, text, tone: "success" });
      toast.success(text);
      onCreated();
    } catch (error) {
      const text =
        error instanceof Error && error.message
          ? error.message
          : tx("Не удалось создать.", "Konnte nicht erstellt werden.");
      setNotice({ milestone, text, tone: "error" });
    } finally {
      setBusy(null);
    }
  }

  return (
    <div
      id={ORDER_FOLLOWUP_MILESTONES_ANCHOR}
      className="scroll-mt-4 space-y-2"
      data-testid="order-followup-milestones"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-xs font-semibold text-foreground">
          <SectionHeading icon={PhoneCall}>
            {tx("Контрольные контакты после лечения", "Nachsorgekontakte nach der Behandlung")}
          </SectionHeading>
        </h3>
      </div>
      <div className="grid gap-2.5 xl:grid-cols-3">
        {FOLLOWUP_MILESTONES.map((milestone) => {
          const keys = followupMilestoneKeys(milestone);
          const ready = Boolean(flow[keys.ready]);
          const needsDate = followupMilestoneNeedsDate(form, milestone);
          const rowNotice = notice?.milestone === milestone ? notice : null;
          const label = followupMilestoneLabel(milestone, tx);
          const status = form[keys.statusField];
          const completionBlock = followupMilestoneCompletionBlock(flow, form, milestone);
          const openVisits = flow[keys.openVisits] ?? 0;
          const openVisitLabel = formatDateOnly(
            flow[keys.openVisitDate] ?? "",
            "de-DE",
            flow[keys.openVisitDate] ?? "",
          );
          const recommendedDate = recommendedFollowupDate(flow, milestone);
          const recommendedLabel = recommendedDate
            ? formatDateOnly(recommendedDate, "de-DE", recommendedDate)
            : "";
          return (
            <div
              key={milestone}
              className="flex min-w-0 flex-col justify-between gap-2 rounded-xl border border-border/80 bg-muted/15 p-3"
              data-testid={`followup-milestone-${milestone}`}
            >
              <div className="space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="text-[13px] font-semibold text-foreground">{label}</span>
                  <Badge
                    variant="outline"
                    className={cn(
                      "rounded-full px-2 py-0 text-[11px] leading-5",
                      ready
                        ? "border-border bg-background text-muted-foreground"
                        : "border-amber-200 bg-amber-50 text-amber-700",
                    )}
                  >
                    {ready ? (
                      <span className="inline-flex items-center gap-1">
                        <CheckCircle2 aria-hidden className="size-3 text-emerald-600 dark:text-emerald-400" />
                        {tx("Учтено", "Berücksichtigt")}
                      </span>
                    ) : (
                      tx("Не запланировано", "Nicht geplant")
                    )}
                  </Badge>
                </div>
                {recommendedLabel ? (
                  <p className="text-[11px] text-muted-foreground">
                    {tx("Ориентир", "Ziel")}:{" "}
                    <span className="font-mono text-foreground">{recommendedLabel}</span>
                  </p>
                ) : null}
                <div className="grid gap-1.5 sm:grid-cols-[minmax(0,1fr)_9.25rem] xl:grid-cols-1 2xl:grid-cols-[minmax(0,1fr)_9.25rem]">
                  <NativeComboboxSelect
                    aria-label={`${label}: ${tx("статус", "Status")}`}
                    disabled={!canManage}
                    value={form[keys.statusField]}
                    onChange={(event) =>
                      onFormChange((current) =>
                        withFollowupMilestoneStatus(
                          current,
                          milestone,
                          event.target.value as FollowupStatus,
                          flow,
                        ),
                      )
                    }
                    className="h-8 w-full rounded-md bg-background text-xs"
                  >
                    {(["pending", "scheduled", "completed", "not_required"] as const).map((option) => (
                      <option
                        key={option}
                        value={option}
                        disabled={option === "completed" && completionBlock !== null && status !== "completed"}
                      >
                        {statusLabel(option)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                  <Input
                    type="date"
                    aria-label={`${label}: ${tx("дата", "Datum")}`}
                    disabled={!canManage}
                    value={form[keys.dateField]}
                    aria-invalid={needsDate || undefined}
                    onChange={(event) =>
                      onFormChange((current) => ({ ...current, [keys.dateField]: event.target.value }))
                    }
                    className="h-8 bg-background text-xs"
                  />
                </div>
                {needsDate ? (
                  <p className="text-[11px] text-amber-700">
                    {tx(
                      "Укажите дату — без неё запланированный контакт не засчитывается.",
                      "Datum angeben – ohne Datum zählt der geplante Kontakt nicht.",
                    )}
                  </p>
                ) : null}
                {completionBlock && status !== "not_required" ? (
                  <p
                    className={cn(
                      "text-[11px] leading-4",
                      status === "completed" ? "text-amber-700" : "text-muted-foreground",
                    )}
                    data-testid={`followup-milestone-${milestone}-completion-block`}
                  >
                    {completionBlock.kind === "open_visit"
                      ? tx(
                          `«${statusLabel("completed")}» — после визита ${openVisitLabel}: сначала отметьте визит проведённым или отмените его.`,
                          `„${statusLabel("completed")}“ erst nach dem Termin am ${openVisitLabel}: den Termin zuerst als durchgeführt markieren oder absagen.`,
                        )
                      : tx(
                          `«${statusLabel("completed")}» можно отметить не раньше ${formatDateOnly(completionBlock.date, "de-DE", completionBlock.date)}.`,
                          `„${statusLabel("completed")}“ ist frühestens am ${formatDateOnly(completionBlock.date, "de-DE", completionBlock.date)} möglich.`,
                        )}
                  </p>
                ) : null}
                {status === "not_required" && openVisits > 0 ? (
                  <div
                    className="flex flex-wrap items-center gap-1.5 text-[11px] text-amber-700"
                    data-testid={`followup-milestone-${milestone}-open-visit`}
                  >
                    <span>
                      {tx(
                        `Визит ${openVisitLabel} по этому контакту ещё запланирован — пока он не отменён, заказ нельзя завершить.`,
                        `Der Termin am ${openVisitLabel} für diesen Kontakt ist noch geplant – solange er nicht abgesagt ist, kann der Auftrag nicht abgeschlossen werden.`,
                      )}
                    </span>
                    {canManage && confirmCancel !== milestone ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-7 rounded-md px-2 text-xs"
                        disabled={busy !== null}
                        onClick={() => setConfirmCancel(milestone)}
                      >
                        <CalendarX2 className="size-3.5" />
                        {openVisits > 1
                          ? tx(`Отменить визиты (${openVisits})`, `Termine absagen (${openVisits})`)
                          : tx("Отменить визит", "Termin absagen")}
                      </Button>
                    ) : null}
                    {canManage && confirmCancel === milestone ? (
                      <>
                        <span className="font-medium">
                          {tx(
                            "Отменённый визит нельзя вернуть. Отменить?",
                            "Ein abgesagter Termin lässt sich nicht wiederherstellen. Absagen?",
                          )}
                        </span>
                        <Button
                          type="button"
                          variant="destructive"
                          size="sm"
                          className="h-7 rounded-md px-2 text-xs"
                          disabled={busy !== null}
                          onClick={() => void cancelOpenVisits(milestone)}
                        >
                          {busy === `${milestone}:cancel` ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : (
                            <CalendarX2 className="size-3.5" />
                          )}
                          {tx("Да, отменить", "Ja, absagen")}
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 rounded-md px-2 text-xs"
                          disabled={busy !== null}
                          onClick={() => setConfirmCancel(null)}
                        >
                          {tx("Нет", "Nein")}
                        </Button>
                      </>
                    ) : null}
                  </div>
                ) : null}
              </div>

              <div className="space-y-1.5 border-t border-border/60 pt-2">
                <div className="text-[11px] tabular-nums text-muted-foreground">
                  {tx("Визиты", "Termine")}: <span className="font-medium text-foreground">{flow[keys.visits]}</span>
                  {" · "}
                  {tx("Напоминания", "Erinnerungen")}: <span className="font-medium text-foreground">{flow[keys.reminders]}</span>
                </div>
                {canManage ? (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-7 rounded-md bg-background px-2 text-xs"
                      disabled={busy !== null || !flow.reminder_anchor_appointment_id}
                      title={
                        flow.reminder_anchor_appointment_id
                          ? undefined
                          : tx(
                              "Нет приёма заказа для напоминания — запланируйте визит.",
                              "Kein Auftragstermin für die Erinnerung – planen Sie einen Termin.",
                            )
                      }
                      onClick={() => void create(milestone, "reminder")}
                    >
                      {busy === `${milestone}:reminder` ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <BellPlus className="size-3.5" />
                      )}
                      {tx("Создать напоминание", "Erinnerung anlegen")}
                    </Button>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-7 rounded-md bg-background px-2 text-xs"
                      disabled={busy !== null || !patientId}
                      onClick={() => void create(milestone, "visit")}
                    >
                      {busy === `${milestone}:visit` ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <CalendarPlus className="size-3.5" />
                      )}
                      {tx("Запланировать визит", "Termin planen")}
                    </Button>
                  </div>
                ) : null}
                {rowNotice ? (
                  <p
                    role={rowNotice.tone === "error" ? "alert" : "status"}
                    className={cn(
                      "flex items-center gap-1.5 text-xs",
                      rowNotice.tone === "error" ? "text-destructive" : "text-emerald-700",
                    )}
                  >
                    {rowNotice.tone === "success" ? <CheckCircle2 className="size-3.5" /> : null}
                    {rowNotice.text}
                  </p>
                ) : null}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
