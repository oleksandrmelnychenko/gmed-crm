import { useMemo, useState } from "react";
import { Copy, Plus, Trash2, X } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { checkboxClass } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import {
  availabilityTimeInputClassName,
  formSelectClassName,
} from "../../appearance/providers-page-appearance";
import {
  DOCTOR_TITLE_OPTIONS,
  formatWeeklyAvailabilityValue,
  joinDoctorTitleValue,
  normalizeAvailabilityEditorIntervals,
  normalizeDoctorTitleKey,
  normalizeWeeklyAvailabilitySchedule,
  splitDoctorTitleValue,
  weeklyAvailabilityDayLabel,
} from "../../model/list-model";
import {
  buildAvailabilityEditorSchedule,
  weeklyAvailabilityIntervalItems,
  type WeeklyAvailabilityRow,
  type WeeklyAvailabilitySchedule,
} from "../../model/providers-page-helpers";

export function DoctorTitleMultiSelect({
  value,
  disabled,
  onChange,
}: {
  value: string;
  disabled?: boolean;
  onChange: (value: string) => void;
}) {
  const { t } = useLang();
  const selected = useMemo(() => splitDoctorTitleValue(value), [value]);
  const selectedKeys = useMemo(
    () => new Set(selected.map(normalizeDoctorTitleKey)),
    [selected],
  );
  const availableOptions = DOCTOR_TITLE_OPTIONS.filter(
    (option) => !selectedKeys.has(normalizeDoctorTitleKey(option.value)),
  );
  const commit = (next: string[]) => onChange(joinDoctorTitleValue(next));
  const addTitle = (nextValue: string) => {
    const trimmed = nextValue.trim();
    if (!trimmed || selectedKeys.has(normalizeDoctorTitleKey(trimmed))) return;
    commit([...selected, trimmed]);
  };
  const removeTitle = (target: string) => {
    const targetKey = normalizeDoctorTitleKey(target);
    commit(selected.filter((item) => normalizeDoctorTitleKey(item) !== targetKey));
  };

  return (
    <div className="space-y-2">
      <NativeComboboxSelect
        value=""
        onChange={(event) => addTitle(event.target.value)}
        className={formSelectClassName}
        disabled={disabled || availableOptions.length === 0}
      >
        <option value="">{t.providers_doctor_title}</option>
        {availableOptions.map((option) => (
          <option key={option.value} value={option.value}>
            {option.value}
          </option>
        ))}
      </NativeComboboxSelect>
      {selected.length > 0 ? (
        <div className="flex min-h-8 flex-wrap gap-1.5 rounded-lg border border-border/70 bg-muted/20 p-1.5">
          {selected.map((title) => (
            <Badge
              key={title}
              variant="secondary"
              className="h-7 max-w-full gap-1.5 rounded-full px-2.5 text-[12px] font-medium"
            >
              <span className="min-w-0 truncate">{title}</span>
              {!disabled ? (
                <button
                  type="button"
                  onClick={() => removeTitle(title)}
                  className="inline-flex size-4 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-background hover:text-foreground"
                  aria-label={`${t.common_remove}: ${title}`}
                  title={`${t.common_remove}: ${title}`}
                >
                  <X className="size-3" />
                </button>
              ) : null}
            </Badge>
          ))}
        </div>
      ) : null}
    </div>
  );
}

export function WeeklyAvailabilityEditor({
  value,
  disabled,
  onChange,
}: {
  value: string;
  disabled?: boolean;
  onChange: (value: string) => void;
}) {
  const { t, lang } = useLang();
  const [localScheduleState, setLocalScheduleState] = useState<{
    sourceValue: string;
    schedule: WeeklyAvailabilitySchedule;
  } | null>(null);
  const draftSchedule = useMemo(
    () =>
      localScheduleState && localScheduleState.sourceValue === value
        ? localScheduleState.schedule
        : buildAvailabilityEditorSchedule(value),
    [localScheduleState, value],
  );
  const closedLabel = lang === "de" ? "Geschlossen" : "Закрыто";
  const addIntervalLabel = lang === "de" ? "Zeit hinzufügen" : "Добавить время";
  const fromLabel = lang === "de" ? "Von" : "С";
  const toLabel = lang === "de" ? "Bis" : "До";
  const commentLabel = lang === "de" ? "Kommentar" : "Комментарий";
  const copyDayLabel = lang === "de" ? "Auf alle Tage kopieren" : "Скопировать на все дни";
  const everyDayLabel = lang === "de" ? "Alle Tage" : "Все дни";
  const weekdayRangeLabel = `${weeklyAvailabilityDayLabel("mon", lang)}-${weeklyAvailabilityDayLabel("fri", lang)}`;
  const quickPresets = [
    { label: `${weekdayRangeLabel} 08-16`, scope: "weekdays", start: "08:00", end: "16:00" },
    { label: `${weekdayRangeLabel} 09-18`, scope: "weekdays", start: "09:00", end: "18:00" },
    { label: `${everyDayLabel} 09-18`, scope: "all", start: "09:00", end: "18:00" },
    { label: "24/7", scope: "all", start: "00:00", end: "00:00" },
  ] as const;
  const defaultInterval = { start: "09:00", end: "17:00" };
  const addOneHour = (time: string) => {
    const [hourText, minuteText] = time.split(":");
    const hour = Number(hourText);
    const minute = Number(minuteText);
    if (!Number.isFinite(hour) || !Number.isFinite(minute) || hour >= 23) {
      return "23:59";
    }
    return `${(hour + 1).toString().padStart(2, "0")}:${minute.toString().padStart(2, "0")}`;
  };
  const nextInterval = (intervals: WeeklyAvailabilityRow["intervals"]) => {
    const previous = intervals.at(-1);
    if (!previous?.end) return defaultInterval;
    const end = addOneHour(previous.end);
    return previous.end < end ? { start: previous.end, end } : defaultInterval;
  };
  const commit = (nextSchedule: WeeklyAvailabilitySchedule) => {
    const normalized = normalizeWeeklyAvailabilitySchedule(nextSchedule);
    const nextValue = formatWeeklyAvailabilityValue(normalized);
    setLocalScheduleState({ sourceValue: nextValue, schedule: normalized });
    if (nextValue !== value) {
      onChange(nextValue);
    }
  };
  const updateDay = (
    day: WeeklyAvailabilityRow["day"],
    update: (current: WeeklyAvailabilityRow) => WeeklyAvailabilityRow,
  ) => {
    commit(draftSchedule.map((row) => (row.day === day ? update(row) : row)));
  };
  const commitCurrentDraft = () => {
    const normalized = normalizeWeeklyAvailabilitySchedule(draftSchedule);
    const nextValue = formatWeeklyAvailabilityValue(normalized);
    setLocalScheduleState({ sourceValue: nextValue, schedule: normalized });
    if (nextValue !== value) {
      onChange(nextValue);
    }
  };
  const toggleDay = (day: WeeklyAvailabilityRow["day"], enabled: boolean) => {
    updateDay(day, (row) => ({
      ...row,
      enabled,
      intervals: enabled
        ? row.intervals.length > 0
          ? row.intervals
          : [defaultInterval]
        : [],
    }));
  };
  const updateInterval = (
    day: WeeklyAvailabilityRow["day"],
    index: number,
    field: "start" | "end" | "comment",
    nextValue: string,
  ) => {
    commit(
      draftSchedule.map((row) =>
        row.day === day
          ? {
              ...row,
              intervals: row.intervals.map((interval, intervalIndex) =>
                intervalIndex === index ? { ...interval, [field]: nextValue } : interval,
              ),
            }
          : row,
      ),
    );
  };
  const addInterval = (day: WeeklyAvailabilityRow["day"]) => {
    updateDay(day, (row) => {
      const intervals = normalizeAvailabilityEditorIntervals([
        ...row.intervals,
        nextInterval(row.intervals),
      ]);
      return {
        ...row,
        enabled: intervals.length > 0,
        intervals,
      };
    });
  };
  const removeInterval = (day: WeeklyAvailabilityRow["day"], index: number) => {
    updateDay(day, (row) => {
      const intervals = row.intervals.filter((_, intervalIndex) => intervalIndex !== index);
      return {
        ...row,
        enabled: intervals.length > 0,
        intervals,
      };
    });
  };
  const applyPreset = (preset: (typeof quickPresets)[number]) => {
    commit(
      draftSchedule.map((row) => {
        const applies =
          preset.scope === "all" ||
          row.day === "mon" ||
          row.day === "tue" ||
          row.day === "wed" ||
          row.day === "thu" ||
          row.day === "fri";
        return applies
          ? {
              ...row,
              enabled: true,
              intervals: [{ start: preset.start, end: preset.end }],
            }
          : {
              ...row,
              enabled: false,
              intervals: [],
            };
      }),
    );
  };
  const copyDayToAll = (sourceRow: WeeklyAvailabilityRow) => {
    const sourceIntervals = sourceRow.intervals.map((interval) => ({ ...interval }));
    commit(
      draftSchedule.map((row) => ({
        ...row,
        enabled: sourceRow.enabled && sourceIntervals.length > 0,
        intervals: sourceRow.enabled
          ? sourceIntervals.map((interval) => ({ ...interval }))
          : [],
      })),
    );
  };

  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center gap-1.5 border-b border-border/60 pb-2">
        {quickPresets.map((preset) => (
          <Button
            key={`${preset.scope}-${preset.start}-${preset.end}`}
            type="button"
            variant="outline"
            size="sm"
            className="h-7 rounded-lg bg-background px-2 text-xs"
            onClick={() => applyPreset(preset)}
            disabled={disabled}
          >
            {preset.label}
          </Button>
        ))}
      </div>
      {draftSchedule.map((row) => (
        <div
          key={row.day}
          className="grid gap-2 border-b border-border/60 py-1.5 last:border-b-0 sm:grid-cols-[6.5rem_minmax(0,1fr)]"
        >
          <div className="flex h-9 items-center justify-between gap-2">
            <label className="flex min-w-0 items-center gap-2">
              <input
                type="checkbox"
                checked={row.enabled}
                onChange={(event) => toggleDay(row.day, event.target.checked)}
                className={checkboxClass}
                disabled={disabled}
                aria-label={weeklyAvailabilityDayLabel(row.day, lang)}
              />
              <span className="truncate text-sm font-medium text-foreground">
                {weeklyAvailabilityDayLabel(row.day, lang)}
              </span>
            </label>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="h-8 w-8 pointer-coarse:min-h-11 pointer-coarse:min-w-11"
              onClick={() => copyDayToAll(row)}
              disabled={disabled || !row.enabled || row.intervals.length === 0}
              title={copyDayLabel}
              aria-label={`${copyDayLabel}: ${weeklyAvailabilityDayLabel(row.day, lang)}`}
            >
              <Copy className="size-3.5" />
            </Button>
          </div>
          {row.enabled ? (
            <div className="flex min-w-0 flex-wrap items-end gap-2">
              {weeklyAvailabilityIntervalItems(row).map(({ interval, intervalIndex, key }) => {
                return (
                  <div key={key} className="grid w-full gap-1.5 sm:w-[18rem]">
                    <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] items-end gap-2">
                      <label className="flex min-w-0 flex-col gap-0.5 text-[10px] font-medium leading-tight text-muted-foreground">
                        {fromLabel}
                        <Input
                          type="time"
                          value={interval.start}
                          onChange={(event) =>
                            updateInterval(row.day, intervalIndex, "start", event.target.value)
                          }
                          onBlur={commitCurrentDraft}
                          className={availabilityTimeInputClassName}
                          disabled={disabled}
                          aria-label={`${weeklyAvailabilityDayLabel(row.day, lang)} ${fromLabel}`}
                        />
                      </label>
                      <label className="flex min-w-0 flex-col gap-0.5 text-[10px] font-medium leading-tight text-muted-foreground">
                        {toLabel}
                        <Input
                          type="time"
                          value={interval.end}
                          onChange={(event) =>
                            updateInterval(row.day, intervalIndex, "end", event.target.value)
                          }
                          onBlur={commitCurrentDraft}
                          className={availabilityTimeInputClassName}
                          disabled={disabled}
                          aria-label={`${weeklyAvailabilityDayLabel(row.day, lang)} ${toLabel}`}
                        />
                      </label>
                      <Button
                        type="button"
                        variant="outline"
                        size="icon-sm"
                        className="h-9 w-7 rounded-lg bg-background pointer-coarse:min-h-11 pointer-coarse:min-w-11"
                        onClick={() => removeInterval(row.day, intervalIndex)}
                        disabled={disabled}
                        title={t.common_remove}
                        aria-label={t.common_remove}
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    </div>
                    <Input
                      value={interval.comment ?? ""}
                      onChange={(event) =>
                        updateInterval(row.day, intervalIndex, "comment", event.target.value)
                      }
                      onBlur={commitCurrentDraft}
                      className="h-8 w-full rounded-lg bg-field px-2 text-base lg:text-xs pointer-coarse:text-base"
                      disabled={disabled}
                      placeholder={commentLabel}
                      aria-label={`${weeklyAvailabilityDayLabel(row.day, lang)} ${commentLabel}`}
                    />
                  </div>
                );
              })}
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-9 w-full justify-center rounded-lg bg-background px-2 text-xs sm:w-auto"
                onClick={() => addInterval(row.day)}
                disabled={disabled}
              >
                <Plus className="size-3.5 shrink-0" />
                {addIntervalLabel}
              </Button>
            </div>
          ) : (
            <div className="flex h-9 min-w-0 items-center justify-between gap-2 text-xs text-muted-foreground">
              <span>{closedLabel}</span>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg bg-background px-2 text-xs"
                onClick={() => addInterval(row.day)}
                disabled={disabled}
              >
                <Plus className="size-3.5 shrink-0" />
                {addIntervalLabel}
              </Button>
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
