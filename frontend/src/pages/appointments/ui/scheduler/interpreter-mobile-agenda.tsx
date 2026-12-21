import { Fragment, memo, useState, type ReactNode } from "react";
import {
  CalendarClock,
  CalendarDays,
  CalendarRange,
  ClipboardList,
  Clock3,
  MapPin,
  SlidersHorizontal,
  UsersRound,
  Video,
  type LucideIcon,
} from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { videoCallTexts } from "@/lib/video-call/texts";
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
import { isMaskedAppointment } from "@/pages/appointments/model/selectors";
import type {
  AppointmentListItem,
  OperationalScope,
} from "@/pages/appointments/model/types";
import {
  EmptyState,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";

/** Something else of the day (a concierge's task) in its place by the clock. */
export type MobileAgendaExtra = { key: string; time: string; node: ReactNode };

export type MobileAgendaSection = {
  date: string;
  label: string;
  itemCount: number;
  pendingResponseCount: number;
  items: AppointmentListItem[];
  extras?: MobileAgendaExtra[];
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
  filtersLabel?: string;
  activeFilterCount?: number;
  onOpenFilters?: () => void;
  queueLabel?: string;
  onOpenQueue?: () => void;
  sections: MobileAgendaSection[];
  emptyText: string;
  onOpenDetail: (id: string) => void;
};

const MOBILE_AGENDA_DAY_PAGE = 8;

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
      <div className="flex min-w-0 items-start gap-1.5">
        <span
          className={cn(
            "mt-0.5 inline-flex shrink-0 rounded p-1",
            appointmentMobileAgendaStatToneClassName(tone),
          )}
        >
          <Icon className="size-3" />
        </span>
        <span className="min-w-0 break-words text-[11px] font-medium leading-tight text-muted-foreground">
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
      className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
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
  day: string;
  onOpen: () => void;
}) {
  const { appointmentText, responseLabel, statusLabel } = useAppointmentLabels();
  const { lang } = useLang();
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
  const masked = isMaskedAppointment(item);

  return (
    <article
      className={cn(
        appointmentMobileAgendaCardClassName,
        "group relative transition-colors hover:border-foreground/25 focus-within:ring-2 focus-within:ring-ring [content-visibility:auto] [contain-intrinsic-size:auto_132px]",
      )}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <button
            type="button"
            onClick={onOpen}
            className="block min-w-0 max-w-full cursor-pointer break-words text-left text-sm font-semibold text-foreground transition-colors after:absolute after:inset-0 after:content-[''] group-hover:text-[var(--brand)] focus-visible:outline-none"
          >
            {item.title}
          </button>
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

      {item.is_online || interpreterResponse || item.recurrence_frequency || masked ? (
        <div className="mt-2.5 flex flex-wrap gap-1.5">
          {item.is_online ? (
            <span className={cn(appointmentMobileAgendaInfoBadgeClassName, "inline-flex items-center gap-1")}>
              <Video aria-hidden="true" className="size-3" />
              {videoCallTexts(lang).online}
            </span>
          ) : null}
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
          {masked ? (
            <span className={appointmentMobileAgendaWarningBadgeClassName}>
              {appointmentText("appointments_blocked_visibility")}
            </span>
          ) : null}
        </div>
      ) : null}
    </article>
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
  showMineScope: showMineScopeProp,
  onApplyTodayScope,
  onApplyWeekScope,
  onApplyMineScope,
  scopeOptions,
  activeOperationalScope,
  onApplyOperationalScope,
  onResetQuickScopes,
  filtersLabel,
  activeFilterCount: activeFilterCountProp,
  onOpenFilters,
  queueLabel,
  onOpenQueue,
  sections,
  emptyText,
  onOpenDetail,
}: InterpreterMobileAgendaProps) {
  const showMineScope = showMineScopeProp ?? true;
  const activeFilterCount = activeFilterCountProp ?? 0;
  const { lang } = useLang();
  const { appointmentText } = useAppointmentLabels();
  const sectionsKey = sections.map((section) => section.date).join("|");
  const [paging, setPaging] = useState({ key: sectionsKey, count: MOBILE_AGENDA_DAY_PAGE });
  const visibleDayCount =
    paging.key === sectionsKey ? paging.count : MOBILE_AGENDA_DAY_PAGE;
  const visibleSections = sections.slice(0, visibleDayCount);
  const hiddenDayCount = sections.length - visibleSections.length;
  return (
    <div className="space-y-4">
      <section className={appointmentSectionCardClassName("overflow-hidden p-0")}>
        <div className="grid grid-cols-1 divide-y divide-border/60 min-[380px]:grid-cols-3 min-[380px]:divide-x min-[380px]:divide-y-0">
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
          <div className="flex flex-wrap items-end gap-2">
            <Field label={searchLabel} className="min-w-0 flex-1">
              <Input
                data-readonly="exempt"
                value={searchValue}
                onChange={(event) => onSearchChange(event.target.value)}
                placeholder={withEllipsis(searchPlaceholder)}
                className={appointmentMobileAgendaSearchInputClassName}
              />
            </Field>
            {filtersLabel && onOpenFilters ? (
              <Button
                type="button"
                variant={activeFilterCount > 0 ? "default" : "outline"}
                size="sm"
                data-testid="mobile-agenda-filters-trigger"
                className="min-h-10 shrink-0 gap-1.5 rounded-xl px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-10"
                onClick={onOpenFilters}
              >
                <SlidersHorizontal aria-hidden="true" className="size-4" />
                <span>{filtersLabel}</span>
                {activeFilterCount > 0 ? (
                  <span className="inline-flex min-w-5 items-center justify-center rounded-full bg-background/20 px-1.5 text-[11px] font-semibold tabular-nums">
                    {activeFilterCount}
                  </span>
                ) : null}
              </Button>
            ) : null}
          </div>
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
                className="min-h-10 rounded-full px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={onOpenQueue}
              >
                <ClipboardList className="size-3.5" />
                {queueLabel}
              </Button>
            ) : null}
            <Button
              variant="ghost"
              size="sm"
              className="min-h-10 rounded-full px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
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
                <p className="text-xs text-muted-foreground" hidden={section.itemCount === 0 && Boolean(section.extras?.length)}>
                  {formatCount(lang, section.itemCount, APPOINTMENT_COUNT_WORDS)}
                  {section.pendingResponseCount > 0
                    ? ` - ${formatCount(lang, section.pendingResponseCount, PENDING_RESPONSE_WORDS)}`
                    : ""}
                </p>
              </div>
              <span className="rounded-full border border-border bg-muted px-2.5 py-1 text-[11px] font-semibold text-muted-foreground">
                {section.itemCount + (section.extras?.length ?? 0)}
              </span>
            </div>
            <div className="space-y-2.5">
              {[
                ...section.items.map((item) => ({
                  key: item.id,
                  time: item.date === section.date ? item.time_start ?? "23:59" : item.time_start ? "00:00" : "23:59",
                  node: (
                    <MobileAgendaCard
                      item={item}
                      day={section.date}
                      onOpen={() => onOpenDetail(item.id)}
                    />
                  ) as ReactNode,
                })),
                ...(section.extras ?? []),
              ]
                .sort((left, right) => left.time.localeCompare(right.time))
                .map((row) => <Fragment key={row.key}>{row.node}</Fragment>)}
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
            className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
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

export const MemoizedInterpreterMobileAgenda = memo(InterpreterMobileAgenda);
