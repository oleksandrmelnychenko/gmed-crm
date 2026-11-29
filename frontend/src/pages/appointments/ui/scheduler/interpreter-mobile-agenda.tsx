import { useState } from "react";
import {
  CalendarClock,
  CalendarDays,
  CalendarRange,
  ClipboardList,
  Clock3,
  MapPin,
  UsersRound,
  type LucideIcon,
} from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";
import {
  appointmentMobileAgendaCardClassName,
  appointmentMobileAgendaInfoBadgeClassName,
  appointmentMobileAgendaNeutralBadgeClassName,
  appointmentMobileAgendaSearchInputClassName,
  appointmentMobileAgendaStatToneClassName,
  appointmentMobileAgendaWarningBadgeClassName,
} from "@/pages/appointments/appearance/scheduler-appearance";
import { appointmentSectionCardClassName } from "@/pages/appointments/appearance/surface-appearance";
import { appointmentStatusBadgeClassName } from "@/pages/appointments/appearance/status-appearance";
import {
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import { visibleInterpreterResponse } from "@/pages/appointments/model/completion-rules";
import { useRecurrenceLabels } from "@/pages/appointments/model/recurrence";
import { useAppointmentFormatters } from "@/pages/appointments/model/runtime-formatters";
import type {
  AppointmentListItem,
  OperationalScope,
} from "@/pages/appointments/model/types";
import {
  EmptyState,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";

type MobileAgendaSection = {
  date: string;
  label: string;
  itemCount: number;
  pendingResponseCount: number;
  items: AppointmentListItem[];
};

type InterpreterMobileAgendaProps = {
  todayLabel: string;
  pendingLabel: string;
  weekLabel: string;
  searchLabel: string;
  searchPlaceholder: string;
  resetLabel: string;
  todayScopeLabel: string;
  weekScopeLabel: string;
  mineScopeLabel: string;
  todayAppointments: number;
  mobileAgendaPendingCount: number;
  mobileAgendaWeekCount: number;
  searchValue: string;
  onSearchChange: (value: string) => void;
  todayScopeActive: boolean;
  weekScopeActive: boolean;
  mineScopeActive: boolean;
  showMineScope?: boolean;
  onApplyTodayScope: () => void;
  onApplyWeekScope: () => void;
  onApplyMineScope: () => void;
  scopeOptions: Array<{ id: OperationalScope; label: string }>;
  activeOperationalScope: OperationalScope;
  onApplyOperationalScope: (scope: OperationalScope) => void;
  onResetQuickScopes: () => void;
  queueLabel?: string;
  onOpenQueue?: () => void;
  sections: MobileAgendaSection[];
  emptyText: string;
  onOpenDetail: (id: string) => void;
};

/** Days with visits shown at once on the phone agenda, and per «Показать ещё». */
const MOBILE_AGENDA_DAY_PAGE = 8;

/** "1 приём", "2 приёма", "5 приёмов" in the day header (QA D-17). */
const APPOINTMENT_COUNT_WORDS: PluralWords = {
  ru: ["приём", "приёма", "приёмов"],
  de: ["Termin", "Termine"],
};

const PENDING_RESPONSE_WORDS: PluralWords = {
  ru: ["ждёт ответа", "ждут ответа", "ждут ответа"],
  de: ["wartet auf Antwort", "warten auf Antwort"],
};

function withEllipsis(value: string | null | undefined) {
  const normalized = String(value ?? "").trim();
  if (!normalized) return "";
  return normalized.endsWith("...") ? normalized : `${normalized}...`;
}

function StatsCell({
  icon: Icon,
  label,
  value,
  tone,
}: {
  icon: LucideIcon;
  label: string;
  value: string;
  tone: "sky" | "amber" | "slate";
}) {
  return (
    <div className="flex min-w-0 flex-col justify-between gap-1 px-3 py-2.5">
      <div className="flex items-center gap-1.5 min-w-0">
        <span
          className={cn(
            "inline-flex shrink-0 rounded p-1",
            appointmentMobileAgendaStatToneClassName(tone),
          )}
        >
          <Icon className="size-3" />
        </span>
        <span className="truncate text-[11px] font-medium leading-tight text-muted-foreground">
          {label}
        </span>
      </div>
      <p className="text-lg font-semibold leading-tight tracking-tight tabular-nums text-foreground">
        {value}
      </p>
    </div>
  );
}

function QuickScopeButton({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: string;
}) {
  return (
    <Button
      type="button"
      variant="ghost"
      data-workspace-tab
      aria-pressed={active}
      size="sm"
      className="h-8 px-3 text-xs"
      onClick={onClick}
    >
      {children}
    </Button>
  );
}

function MobileAgendaCard({
  item,
  day,
  onOpen,
}: {
  item: AppointmentListItem;
  /** The day the card stands under: a later day of a longer visit shows its end. */
  day: string;
  onOpen: () => void;
}) {
  const { appointmentText, responseLabel, statusLabel } = useAppointmentLabels();
  const { formatAppointmentDaySlotLabel: daySlotLabel } = useAppointmentFormatters();
  const { recurrenceCadenceLabel } = useRecurrenceLabels();
  const summary =
    item.doctor_name ||
    item.provider_name ||
    item.location ||
    item.owner_name ||
    appointmentText("appointments_operational_slot");
  const interpreterResponse = visibleInterpreterResponse(
    item.status,
    item.interpreter_response,
  );

  return (
    <button
      type="button"
      onClick={onOpen}
      className={cn(
        appointmentMobileAgendaCardClassName,
        "group block w-full cursor-pointer text-left transition-colors hover:border-foreground/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
      )}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <span className="block min-w-0 max-w-full break-words text-left text-sm font-semibold text-foreground transition-colors group-hover:text-[var(--brand)]">
            {item.title}
          </span>
          <p className="mt-1 break-words text-xs text-muted-foreground">
            {item.patient_pid} - {item.patient_name}
          </p>
        </div>
        <span
          className={cn(
            "shrink-0 rounded-full border px-2 py-1 text-[10px] font-semibold",
            appointmentStatusBadgeClassName(item.status),
          )}
        >
          {statusLabel(item.status)}
        </span>
      </div>

      <div className="mt-2.5 flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
        <span className="inline-flex items-center gap-1">
          <Clock3 className="size-3.5" />
          {daySlotLabel(item, day)}
        </span>
        {item.location ? (
          <span className="inline-flex items-center gap-1">
            <MapPin className="size-3.5" />
            {item.location}
          </span>
        ) : null}
      </div>

      <p className="mt-2.5 text-xs font-medium text-muted-foreground">{summary}</p>

      {interpreterResponse || item.recurrence_frequency || item.is_blocked ? (
        <div className="mt-2.5 flex flex-wrap gap-1.5">
          {interpreterResponse ? (
            <span className={appointmentMobileAgendaInfoBadgeClassName}>
              {appointmentText("appointments_interpreter")} {responseLabel(interpreterResponse)}
            </span>
          ) : null}
          {item.recurrence_frequency ? (
            <span className={appointmentMobileAgendaNeutralBadgeClassName}>
              {recurrenceCadenceLabel(item)}
            </span>
          ) : null}
          {item.is_blocked ? (
            <span className={appointmentMobileAgendaWarningBadgeClassName}>
              {appointmentText("appointments_blocked_visibility")}
            </span>
          ) : null}
        </div>
      ) : null}
    </button>
  );
}

export function InterpreterMobileAgenda({
  todayLabel,
  pendingLabel,
  weekLabel,
  searchLabel,
  searchPlaceholder,
  resetLabel,
  todayScopeLabel,
  weekScopeLabel,
  mineScopeLabel,
  todayAppointments,
  mobileAgendaPendingCount,
  mobileAgendaWeekCount,
  searchValue,
  onSearchChange,
  todayScopeActive,
  weekScopeActive,
  mineScopeActive,
  showMineScope = true,
  onApplyTodayScope,
  onApplyWeekScope,
  onApplyMineScope,
  scopeOptions,
  activeOperationalScope,
  onApplyOperationalScope,
  onResetQuickScopes,
  queueLabel,
  onOpenQueue,
  sections,
  emptyText,
  onOpenDetail,
}: InterpreterMobileAgendaProps) {
  const { lang } = useLang();
  const { appointmentText } = useAppointmentLabels();
  // Days are shown in pages of 8 with «Показать ещё», never cut silently
  // (concierge QA 2026-11-12, E F3). A new scope starts at the first page.
  const sectionsKey = sections.map((section) => section.date).join("|");
  const [paging, setPaging] = useState({ key: sectionsKey, count: MOBILE_AGENDA_DAY_PAGE });
  const visibleDayCount =
    paging.key === sectionsKey ? paging.count : MOBILE_AGENDA_DAY_PAGE;
  const visibleSections = sections.slice(0, visibleDayCount);
  const hiddenDayCount = sections.length - visibleSections.length;
  return (
    <div className="space-y-4">
      <section className={appointmentSectionCardClassName("overflow-hidden p-0")}>
        <div className="grid grid-cols-3 divide-x divide-border/60">
          <StatsCell
            icon={CalendarDays}
            label={todayLabel}
            value={String(todayAppointments)}
            tone="sky"
          />
          <StatsCell
            icon={UsersRound}
            label={pendingLabel}
            value={String(mobileAgendaPendingCount)}
            tone="amber"
          />
          <StatsCell
            icon={CalendarClock}
            label={weekLabel}
            value={String(mobileAgendaWeekCount)}
            tone="slate"
          />
        </div>
      </section>

      <section className={appointmentSectionCardClassName("p-4")}>
        <div className="space-y-4">
          <Field label={searchLabel}>
            <Input
              data-readonly="exempt"
              value={searchValue}
              onChange={(event) => onSearchChange(event.target.value)}
              placeholder={withEllipsis(searchPlaceholder)}
              className={appointmentMobileAgendaSearchInputClassName}
            />
          </Field>
          <div className="flex flex-wrap items-center gap-2">
            <QuickScopeButton
              active={todayScopeActive}
              onClick={onApplyTodayScope}
            >
              {todayScopeLabel}
            </QuickScopeButton>
            <QuickScopeButton active={weekScopeActive} onClick={onApplyWeekScope}>
              {weekScopeLabel}
            </QuickScopeButton>
            {showMineScope ? (
              <QuickScopeButton active={mineScopeActive} onClick={onApplyMineScope}>
                {mineScopeLabel}
              </QuickScopeButton>
            ) : null}
            {scopeOptions.length > 1
              ? scopeOptions.map((option) => (
                  <QuickScopeButton
                    key={option.id}
                    active={activeOperationalScope === option.id}
                    onClick={() => onApplyOperationalScope(option.id)}
                  >
                    {option.label}
                  </QuickScopeButton>
                ))
              : null}
            {queueLabel && onOpenQueue ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="rounded-full px-3"
                onClick={onOpenQueue}
              >
                <ClipboardList className="size-3.5" />
                {queueLabel}
              </Button>
            ) : null}
            <Button
              variant="ghost"
              size="sm"
              className="rounded-full px-3"
              onClick={onResetQuickScopes}
            >
              {resetLabel}
            </Button>
          </div>
        </div>
      </section>

      {sections.length === 0 ? (
        <section className={appointmentSectionCardClassName("p-5")}>
          <EmptyState text={emptyText} />
        </section>
      ) : (
        visibleSections.map((section) => (
          <section
            key={section.date}
            className={appointmentSectionCardClassName("p-4 md:p-5")}
          >
            <div className="mb-3 flex items-start justify-between gap-3">
              <div>
                <h2 className="text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={CalendarRange}>{section.label}</SectionHeading>
                </h2>
                <p className="text-xs text-muted-foreground">
                  {formatCount(lang, section.itemCount, APPOINTMENT_COUNT_WORDS)}
                  {section.pendingResponseCount > 0
                    ? ` - ${formatCount(lang, section.pendingResponseCount, PENDING_RESPONSE_WORDS)}`
                    : ""}
                </p>
              </div>
              <span className="rounded-full border border-border bg-muted px-2.5 py-1 text-[11px] font-semibold text-muted-foreground">
                {section.itemCount}
              </span>
            </div>
            <div className="space-y-2.5">
              {section.items.map((item) => (
                <MobileAgendaCard
                  key={item.id}
                  item={item}
                  day={section.date}
                  onOpen={() => onOpenDetail(item.id)}
                />
              ))}
            </div>
          </section>
        ))
      )}
      {hiddenDayCount > 0 ? (
        <div className="flex justify-center">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="rounded-lg"
            onClick={() =>
              setPaging({
                key: sectionsKey,
                count: visibleDayCount + MOBILE_AGENDA_DAY_PAGE,
              })
            }
          >
            {appointmentText("appointments_mobile_agenda_show_more", {
              count: hiddenDayCount,
            })}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
